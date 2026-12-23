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

impl FractadyneApp {
    /// The stripe tail's α the BLA tree's stripe lane is built with (`fc::stripe_tail_alpha`): the
    /// live setting, 0 with the tail off. The orbit's shape's under its method (it takes the lane:
    /// [`crate::ColoringConfig::lane_tail`]).
    pub(crate) fn bla_tail_alpha(&self) -> f64 {
        let (on, len) = self.coloring.lane_tail(self.coloring.color_method);
        fractadyne_core::stripe_tail_alpha(on, len)
    }

    /// The stripe lane's parameter as BLA trees, their caches and the iteration's hash know it: the
    /// stripe density, or under the orbit-shape method, whose sums take the lane (coloring plan
    /// F3), −1 − its kind's number, which no density is ([`shape_of_lane_freq`] reads it back). So
    /// every comparison that rebuilds or patches the lanes for a new density does so for a new kind.
    pub(crate) fn bla_lane_freq(&self) -> f64 {
        if self.coloring.color_method == crate::ColorMethod::OrbitShape {
            -1.0 - f64::from(self.coloring.orbit_shape.gpu_id())
        } else {
            f64::from(self.coloring.stripe_freq)
        }
    }
}

/// The orbit's shape a stripe lane parameter names ([`FractadyneApp::bla_lane_freq`]), if any.
pub(crate) fn shape_of_lane_freq(freq: f64) -> Option<fractadyne_core::coloring::ShapeKind> {
    if freq < 0.0 {
        fractadyne_core::coloring::ShapeKind::ALL
            .get((-1.0 - freq).round() as usize)
            .copied()
    } else {
        None
    }
}

/// Aux coloring aggregates for the BLA tree, derived from a reference orbit and the coloring
/// settings. Triangle-inequality needs `cmag` (= |c_ref| = |Z_1|, since Z_0 = 0 ⇒ Z_1 = c) and the
/// formula's degree `power`, both fixed by the reference. The stripe and trap aggregates depend on
/// the stripe density and the trap shape, so a stripe or trap tree is rebuilt when either changes.
pub(crate) fn aux_agg_from_orbit(
    orbit: &[[f32; 4]],
    stripe_freq: f64,
    stripe_tail_alpha: f64,
    trap: crate::Trap,
    outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    power: u32,
) -> fractadyne_core::AuxAggParams {
    let cmag = orbit
        .get(1)
        .map(|z| {
            // `sample_xy` decodes extended-range dip samples (NaN-marked); orbit[1] = c is never
            // one in practice, but stay marker-safe.
            let (x, y) = fractadyne_core::sample_xy(z);
            (x * x + y * y).sqrt()
        })
        .unwrap_or(0.0);
    // `stripe_freq` and `trap` must be the LIVE values: the aux aggregates they select
    // (stripe's Σ(0.5+0.5·sin(freq·arg Z)); trap's running min of its distance from Z) are
    // parameter-specific, so a stripe/cross/circle-trap BLA tree rebuilds when its slider changes
    // (see the live rebuild in build_params). `power` is the formula's degree, the
    // triangle-inequality term's (BLA runs for every `z^d + c` family).
    fractadyne_core::AuxAggParams {
        trap_type: trap.shape,
        trap_place: trap.place,
        trap_in: trap.inside,
        outline,
        stripe_freq,
        cmag,
        power: f64::from(power),
        stripe_tail_alpha,
        trap_tail: trap.tail,
        // The orbit's shape takes the stripe's lanes, named by the lane parameter (F3).
        shape: shape_of_lane_freq(stripe_freq),
    }
}

/// Device-derived ceiling on the stored reference-orbit LENGTH (in samples), set once at startup
/// from `max_storage_buffer_binding_size`. The orbit and its BLA tree upload together as one storage
/// buffer of [`REF_SLOTS_PER_SAMPLE`] slots a sample (16 B each).
///
/// ⭐This is what keeps a reference within its buffer; the render crate has its own last resort
/// behind it. `ensure_orbit_capacity` (`fractadyne-gpu::lib`) clamps the BUFFER to the binding
/// limit, and the upload leaves out what a clamped buffer cannot hold (`slots_that_fit`): a tree
/// that does not fit whole is switched off, an orbit that does not is cut. Until 2026-12-22 the
/// upload was not clipped, so a reference past the budget wrote beyond its buffer and the app
/// closed: with the budget at 9 slots a sample against the tree's real 11, that was every live
/// reference of more than ~6.1M samples at 1 GiB (ladder scene 59). (Export's guard is
/// `check_orbit_binding`, which returns `OrbitTooLarge`.)
///
/// We cap the orbit BUILD: a reference the cap truncates is `partial`, and its pixels stop where it
/// does (`partial_ref_cap`), so what escapes later draws as interior. At 1 GiB every corpus
/// location's reference is well inside the cap; at the 128 MiB default (~758k samples) loc 15's
/// 918,516-sample orbit is not, and never fitted there with its whole tree.
/// Unset (tests / before device init) ⇒ `u32::MAX`, i.e. no cap.
static ORBIT_LEN_CAP: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

/// The most storage-binding (and buffer) size the app asks a device for: 1 GiB, ≈6.1M orbit samples
/// (`orbit_len_cap_for`). The window's device (main.rs) and the worker's (gpu_worker.rs) both ask
/// for this, and `--gputest` reports each adapter's full limit beside it (TODO PR-A4: wgpu's limit
/// is a u32, so an adapter can offer up to 4 GiB − 1).
pub(crate) const ORBIT_BINDING_WANT: u32 = 1 << 30;

/// The buffer slots (16 B each) one orbit sample takes: its own, and those of the BLA tree's nodes,
/// about two a sample. ⛔Taken from the node's size, never written out: the size went from 4 slots to
/// 5 on 2026-11-15 and the 9 that stood here did not follow.
const REF_SLOTS_PER_SAMPLE: u64 = 1 + 2 * fractadyne_core::BLA_NODE_VEC4S as u64;

/// The orbit-length budget a storage binding of `limit` bytes allows: orbit and BLA tree share the
/// binding at [`REF_SLOTS_PER_SAMPLE`], less a margin of 4,096 samples for the tree's odd levels and
/// for the small tables that follow it (a trap's outline, a drum's).
pub(crate) fn orbit_len_cap_for(limit: u64) -> u32 {
    (limit / 16 / REF_SLOTS_PER_SAMPLE).saturating_sub(4096).clamp(4096, u32::MAX as u64) as u32
}

/// Record the orbit-length ceiling from the GPU's storage-buffer binding limit (bytes)
/// (`orbit_len_cap_for`). Called once at startup from the render state. First value wins
/// (idempotent).
pub(crate) fn init_orbit_len_cap(max_storage_buffer_binding_size: u32) {
    let limit = max_storage_buffer_binding_size as u64;
    let device_cap = orbit_len_cap_for(limit);
    // `--set ORBIT_LEN_CAP=N` pins the cap (a render farm passes its smallest machine's, so every
    // machine truncates a deep reference at the same length). More than this GPU holds is refused:
    // lowering it quietly would bring back the per-machine difference the setting exists to remove.
    let requested = crate::tunables::cost().orbit_len_cap;
    let cap = match requested {
        0 => device_cap,
        n if n > device_cap as u64 => {
            eprintln!(
                "fractadyne: --set ORBIT_LEN_CAP={n} is more than this GPU can hold ({device_cap} samples, storage-binding limit {limit} B)."
            );
            crate::exit(2);
        }
        n => n as u32,
    };
    let _ = ORBIT_LEN_CAP.set(cap);
    crate::diag::log_line(
        "gpu",
        &if requested == 0 {
            format!("reference-orbit length cap = {cap} samples (storage-binding limit {limit} B)")
        } else {
            format!("reference-orbit length cap = {cap} samples (--set ORBIT_LEN_CAP; this GPU allows {device_cap})")
        },
    );
}

/// The orbit-build length ceiling — `u32::MAX` (no cap) when unset (tests / before device init).
pub(crate) fn orbit_len_cap() -> u32 {
    ORBIT_LEN_CAP.get().copied().unwrap_or(u32::MAX)
}

/// Reference-orbit length cap for a LIVE build.
///
/// While interacting, `LIVE_REF_CAP` — a short reference keeps every dive-refresh build cheap, and
/// any truncation blobs are transient motion frames. Settled, the cap follows the build's
/// iteration budget: the adaptive iteration boost now routinely raises the settled budget past
/// `LIVE_REF_CAP`, and a NON-ESCAPING reference truncated below the budget comes back
/// `partial=true`, which clamps pixels to the short orbit (`shader_iter` in `build_params`) — the
/// 6.3e63× Misiurewicz-spar "blobs": pixels had budget 351k against a 256k reference. Rebasing
/// past a partial reference is NOT an option (the pixel's δ would be absorbed into the O(1)
/// reference value at sample precision — only escaped-end rebases are sound), so the reference
/// itself must reach the budget. The device binding cap still bounds the build downstream
/// (`orbit_len_cap()`, orbit + BLA sized together), so GPU memory is safe at any value here.
/// `FRACTADYNE_NO_PREFETCH=1`: disable script-playback reference prefetching (both the dive
/// lookahead and the hold prefetch), so a tour exercises the REACTIVE rebuild path alone — the
/// path a GUI user at a deep view has. Diagnostic only; read once.
pub(crate) fn no_prefetch() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("FRACTADYNE_NO_PREFETCH").is_ok_and(|v| v != "0"))
}

/// ⭐`have_len` — the orbit ALREADY INSTALLED for this view — is a FLOOR on the motion cap, and it
/// is what stops a motion-time rebuild from TRUNCATING a deep reference. Measured at the 2e82×
/// hold (`validation/e72-handoff.toml` with `FRACTADYNE_NO_PREFETCH=1`): a rebuild during the glide
/// whose reuse was refused (the cached orbit's precision band ran out) fell back to a FRESH pick,
/// built it to `LIVE_REF_CAP`, and installed **256,001 samples over the installed 1,208,193** — the
/// view then arrived at the hold clamped to a quarter of the orbit it had a moment earlier and
/// rendered **100% black**. The cap exists so a dive's REFRESH builds stay cheap, not so a dive can
/// destroy the reference it is already rendering with; keeping the length we have costs nothing on
/// the reuse path (`extend_reference_orbit` returns the prefix) and costs a re-anchor exactly what
/// the reference on screen already cost.
///
/// It deliberately does NOT let the orbit GROW during motion: `needs_quality` mins the ask with
/// this cap, and at a deep view `min(ask, have_len) == have_len`, so the gate stays quiet and
/// growth still waits for the view to settle (the freeze-safety contract below is untouched).
pub(crate) fn live_orbit_cap(interacting: bool, ref_build_iter: u32, have_len: u32) -> u32 {
    if interacting {
        // ⚠The floor is `have_len` capped by THIS view's ask, not `have_len` outright. Zooming OUT
        // lowers the ask, and a bare floor would make every re-anchor on the way out rebuild the
        // deepest orbit the session ever held (up to the ~6.1M device cap ≈ 10 s of bignum) to
        // serve a view that needs a fraction of it. The truncation this guards against is always
        // `ask > have_len` (the view wants MORE than it has), so the min leaves it untouched.
        crate::LIVE_REF_CAP.max(have_len.min(ref_build_iter))
    } else {
        crate::LIVE_REF_CAP.max(ref_build_iter)
    }
}

/// A dive holding still for its truncated reference (`AutopilotState::ref_wait`, view 0): its
/// reference may GROW as a settled view's does (`live_orbit_cap` without the motion floor), though
/// the view still counts as moving. Holding is what the dive does instead of settling: a settled
/// render at the truncated reference showed its clamped interior, black over the picture, and one
/// abandoned at the resume left its unfinished texture to be reprojected (2026-11-01).
pub(crate) fn holding_for_reference(view: usize, autopilot_active: bool, ref_wait: bool) -> bool {
    view == 0 && autopilot_active && ref_wait
}

/// Is a reference computed off-thread still the right one for a frame wanting `(eff_iter,
/// precision)`? Both sides are the build's INPUTS, so this is satisfiable and the accepted result is
/// the one a synchronous build would have produced — `recompute_worker` is deterministic in its
/// inputs, so reusing it renders byte-identically.
///
/// ⚠**This used to read `r.prec == precision`, which could never be true.** `prec` is the precision
/// the orbit was BUILT at, and a fresh build is always `inp.precision + REF_PREC_HEADROOM` (128) —
/// so the test asked for `precision + 128 == precision`. Every caller silently took the synchronous
/// main-thread fallback: the tour pipeline that computes frame N+1's reference while frame N
/// renders, the normalized tour path, and the deep-export prep whose own comment says it "keeps the
/// UI alive during the (long) bignum reference build". The work was done twice and the second copy
/// won; nothing failed and nothing warned.
/// ⭐**A feature guarded by an impossible condition is indistinguishable from one that is merely
/// slow** — which is why this compares recorded INPUTS, never a derived value, and why
/// `precomputed_matches_a_fresh_build` exists to keep it that way.
///
/// Deliberately `==` and not `>=`: a reference built at a DIFFERENT precision is not always the same
/// df32 samples. A bounded orbit is; an orbit on a repelling cycle (a Misiurewicz point's) parts
/// where the lower precision's rounding has grown into it, and escapes at another iteration
/// (measured 2026-10-17: `precision_tail` in fractadyne-core), so "at least as precise" would not be
/// pixel-identical to the fresh build it replaces.
///
/// ⭐The BLA tree's aggregate lanes are inputs too ([`BlaAux`]): a tour whose trap's phase turns from
/// frame to frame (a keyframe `trap_phase`) builds frame N+1's reference while frame N renders, and a
/// tree folded for frame N's phase would skip frame N+1's orbits by the wrong trap distances.
///
/// ⭐So are a custom formula and its values (`custom`, [`FractadyneApp::custom_reference_key`]). Until
/// 2026-11-30 they were not compared, and a tour whose values changed from frame to frame drew each
/// deep frame about the reference of the values before it (the self-test `tour-formula-values`).
///
/// ⭐And a series skip only where this frame allows one (`skip_ok`: its own build's `do_sa`). A
/// coloring that reads the whole orbit (the stripe average, the trap, the orbit's shape) blocks the
/// skip, and an export takes the reference's skip as it is: until 2026-12-08 a tour whose keyframe
/// switched Smooth to the stripe average drew that frame about the reference built for Smooth, its
/// skipped iterations missing from every pixel's average (the self-test `tour-coloring`).
pub(crate) fn precomputed_matches(
    r: &RecomputeResult,
    eff_iter: u32,
    precision: usize,
    aux: BlaAux,
    custom: u64,
    skip_ok: bool,
) -> bool {
    r.iter == eff_iter
        && r.req_prec == precision
        && BlaAux::of(r) == aux
        && r.custom == custom
        && (skip_ok || r.sa.skip == 0)
}

/// What a reference's BLA tree folds into its aggregate lanes, as the app's coloring sets it: the
/// stripe density, the stripe tail's α and the trap. One function fills a build's inputs with it
/// ([`FractadyneApp::bla_aux`]), so [`precomputed_matches`] compares exactly what the build used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BlaAux {
    pub(crate) stripe_freq: f64,
    pub(crate) stripe_tail_alpha: f64,
    pub(crate) trap: crate::Trap,
}

impl BlaAux {
    /// The lanes a built reference's tree carries.
    fn of(r: &RecomputeResult) -> BlaAux {
        BlaAux { stripe_freq: r.bla_stripe_freq, stripe_tail_alpha: r.bla_stripe_tail, trap: r.bla_trap }
    }
}

/// Pick a reference (once) then build its orbit + series-approximation skip + BLA tree to
/// `inp.gpu_iter` — the slow arbitrary-precision work. Pure and `Send`, so it runs on a worker
/// thread; mirrors the synchronous `compute_reference` + `series_skip_for` + `build_bla`. The
/// progressive cold start (`recompute_worker_staged`) reuses the `pick`/`build` split below.
pub(crate) fn recompute_worker(inp: RecomputeInputs) -> RecomputeResult {
    // The bignum orbit build is the longest silent phase in the app — name it for the
    // watchdog/crash report before starting (D1.2).
    // Memory on the line: a deep reference build is the app's largest allocation by a wide margin
    // (millions of samples plus BLA levels at hundreds of bits), and it is what an out-of-memory
    // abort dies inside — 2026-08-08, `iter=10000000 prec=380` was the last thing the log held
    // before the process vanished. Without a size here the report can name the phase but not say
    // how close it was to the wall.
    crate::diag::build_crumb_start(
        format!(
            "building reference [{}]: iter={} prec={} ({})",
            inp.origin,
            inp.gpu_iter,
            inp.precision,
            crate::diag::memory_summary()
        ),
        u64::from(inp.gpu_iter),
        inp.precision,
    );
    if inp.custom.is_some() || inp.masses.is_some() {
        return center_reference(&inp);
    }
    // Deep-dive reuse: when the prior reference is still valid for this (deeper) frame, EXTEND its
    // orbit instead of recomputing every bignum step (the orbit build dominates a deep frame). Falls
    // back to a fresh pick + full build when there's no reusable orbit or it no longer qualifies.
    let key = orbit_key_for(&inp);
    if let Some(res) = try_reuse_reference(&inp) {
        offer_to_orbit_cache(&res, key, inp.origin);
        return res;
    }
    // ⭐⭐**The on-disk orbit cache, consulted BEFORE the pick.** A location visited in an earlier
    // session — or a view NEAR one — has its orbit on disk, keyed on the reference point, and
    // the lookup admits any entry whose point this view could reuse (the same test as above).
    // Before the pick, not after it, because the pick is not cheap where this matters: at
    // 2.37e4000× the candidate scoring cost 113.7 s against 32.8 s for the orbit itself, so a
    // cache that paid the pick to find its key would leave most of the saving on the table.
    let mut inp = inp;
    if let Some(reuse) = orbit_cache_lookup(&inp, key) {
        inp.reuse = Some(reuse);
        if let Some(mut res) = try_reuse_reference(&inp) {
            res.from_disk = true;
            offer_to_orbit_cache(&res, key, inp.origin);
            return res;
        }
        inp.reuse = None; // cannot happen (the lookup used the same test) — build fresh if it does
    }
    let res = pick_and_build(&inp, crate::tunables::cost().ref_overlap == 1);
    offer_to_orbit_cache(&res, key, inp.origin);
    res
}

/// A custom formula's reference, or one with masses: its orbit from the IR interpreter in bignum
/// (`ir::reference_orbit`), or the fractal's step with the masses' pull
/// (`reference_orbit_masses_t`), with none of the built-ins' machinery — no candidate pick
/// (`best_reference` iterates the built-in steps), no extension of a previous orbit, no disk cache
/// (keyed on the formula id), no series approximation (none is derived for a custom step or the
/// masses' pull; `do_sa` arrives off, and `finish_reference` runs none with masses), and BLA only for
/// masses, from their own 2×2 tree (design/masses.md §16; a custom formula's capabilities leave
/// `bla_dc_max` off). The reference is the view center; when the center
/// escapes early, a 3×3 grid of points a quarter-span apart is tried and the longest orbit kept (the
/// first to reach the cap wins). Pixels past a short reference's end rebase, so the choice is speed
/// and fewer rebases, not correctness.
fn center_reference(inp: &RecomputeInputs) -> RecomputeResult {
    use fractadyne_core as fc;
    let cap = build_cap(inp.gpu_iter, inp);
    let mut best = (inp.center_bf.clone(), build_orbit(&inp.center_bf, inp.gpu_iter, inp, false));
    if best.1.tail.escaped && best.1.len.saturating_mul(2) < cap {
        let prec = inp.precision + REF_PREC_HEADROOM;
        'grid: for (i, j) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            let p = [
                fc::add_floatexp(&inp.center_bf[0], inp.span.0.mul_f64(0.25 * i as f64), prec),
                fc::add_floatexp(&inp.center_bf[1], inp.span.1.mul_f64(0.25 * j as f64), prec),
            ];
            let b = build_orbit(&p, inp.gpu_iter, inp, false);
            let done = !b.tail.escaped;
            if b.len > best.1.len {
                best = (p, b);
            }
            if done {
                break 'grid;
            }
        }
    }
    let (rp, mut b) = best;
    // An explosive formula's escaping sample can be past what the GPU holds (`trim_reference`);
    // the momentum's V samples keep one beside each that stays, and the mirrors' and lenses' record
    // goes after them once the orbit is the length it will be (⛔cut with the V samples, it lost
    // every step past the orbit's length: a frame read them as zeros, 2026-12-14).
    let len = fractadyne_gpu::custom::trim_reference(&mut b.o);
    b.v.truncate(b.o.len());
    let v = after_orbit(&b.o, b.v, inp, &b.trace);
    finish_reference(
        rp,
        b.o,
        len,
        b.tail,
        b.orbit_prec,
        inp.gpu_iter,
        false,
        inp,
        b.ref_ms,
        None,
        v,
    )
}

/// Pick a reference and build it. With `overlap`, the CENTER's walks run beside the pick instead
/// of after it, and the pick takes its walks of the center off the center's build.
///
/// Why: the sequential order walks the same orbit up to four times. At 4.6e1105× (4K export,
/// the center is the pick) that was phase 2 scoring the center, the rescue re-scoring it, the
/// build walking it again, and the series walk re-iterating it — pick 2.8 s + orbit 1.3 s +
/// series 2.1 s of a 6.2 s reference window.
///
/// The center is candidate 0, deep-scored first, and the likeliest pick, so its build (at the
/// build precision and cap) and its series walk start on their own threads BEFORE the pick. When
/// the pick is the center, that build is the one `build_reference_from_point` would have made —
/// same point, same cap, same precision. The pick's phase 2 and its rescue walk the center at
/// that same precision, so both are read off the build (`centre_walk_from_build`; the build
/// records the extended-range samples phase 2 scores against when the pick would want them,
/// `pick_records_centre`) — before this the pick walked the center again beside the build: two
/// 100,000-bit walks of one orbit at 1e30000×. The series walk runs against an upper bound on
/// the orbit length and is kept under `series_skip_holds_for`, else walked again. Any other pick
/// cancels the series walk, drops the build, and builds as before. The result is therefore
/// byte-identical to `overlap = false`; only the wall-clock changes (`ref-overlap-identical`
/// selftest).
pub(crate) fn pick_and_build(inp: &RecomputeInputs, overlap: bool) -> RecomputeResult {
    use fractadyne_core as fc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // The rescue scores at the pick's precision + REF_RESCUE_EXTRA_BITS and the build runs at
    // + REF_PREC_HEADROOM: the same walk only while these agree.
    const _: () = assert!(crate::tunables::REF_PREC_HEADROOM == fc::REF_RESCUE_EXTRA_BITS);
    // pick_reference scores candidate orbits in bignum; at extreme depth (cold, no reusable
    // reference) this is the DOMINANT export cost — ~7 s of a ~15 s me148 render, far more
    // than the orbit build (~1 s) or BLA build (~0.8 s). Timed here so the lever is visible.
    let pick_trace = |t: Instant, how: &str| {
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "pick_reference (candidate scoring) took {:.0}ms{how}",
                    t.elapsed().as_secs_f64() * 1000.0
                ),
            );
        }
    };
    if !overlap {
        let t_pick = Instant::now();
        let rp = pick_reference(inp, None).0;
        pick_trace(t_pick, "");
        return build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, inp);
    }
    let centre = &inp.center_bf;
    // `finish_reference` runs SA for `do_sa`, or for a short escaper, which needs a BLA view.
    // (A BLA view may want SA back for a short escaper — only a formula that HAS one: the folds take
    // a BLA tree but have no series.)
    let sa_may_run = inp.do_sa
        || (inp.bla_dc_max.is_some() && fractadyne_core::formula::caps(inp.formula).series_approximation);
    let cancel_sa = AtomicBool::new(false);
    let record = fc::pick_records_centre(inp.formula, inp.julia, [inp.span.0, inp.span.1]);
    let standing = fractadyne_core::worker_priority::current();
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel();
        s.spawn(move || {
            standing.adopt();
            let _ = tx.send(build_orbit(centre, inp.gpu_iter, inp, record));
        });
        let cancel = &cancel_sa;
        let sa = sa_may_run.then(|| {
            s.spawn(move || {
                standing.adopt();
                let t = Instant::now();
                let log2_dc = sa_log2_max_dc(inp, centre);
                let skip = fc::series_skip_in_cancellable(
                    fc::selected_backend(),
                    &centre[0],
                    &centre[1],
                    log2_dc,
                    inp.gpu_iter,
                    // An UPPER BOUND on the orbit length: the build stores at most cap + 1 samples.
                    build_cap(inp.gpu_iter, inp).saturating_add(1),
                    inp.formula,
                    inp.precision,
                    Some(cancel),
                );
                SaPre { skip, max_iter: inp.gpu_iter, ms: t.elapsed().as_secs_f64() * 1000.0, log2_dc }
            })
        });
        let built: std::cell::RefCell<Option<BuiltOrbit>> = std::cell::RefCell::new(None);
        let take = || {
            if built.borrow().is_none() {
                *built.borrow_mut() = rx.recv().ok();
            }
        };
        let centre_walk = |want_samples: bool| {
            take();
            let mut b = built.borrow_mut();
            let b = b.as_mut()?;
            // The `c` the center's walks iterate with: the center itself, or Julia's constant.
            let (cx, cy) = if inp.julia {
                (
                    fc::BigFloat::from_f64(inp.julia_c.0, b.orbit_prec),
                    fc::BigFloat::from_f64(inp.julia_c.1, b.orbit_prec),
                )
            } else {
                (centre[0].clone(), centre[1].clone())
            };
            // Phase 2 asks for the samples once; they move to it.
            let fe = if want_samples { b.fe.take() } else { None };
            fc::centre_walk_from_build(
                b.len, &b.tail, fe, &cx, &cy, inp.formula, inp.gpu_iter, b.orbit_prec, want_samples,
            )
        };
        // Phase 2 waits for the build only when the build runs to the pick's own cap: then it holds
        // the whole of the center's walk whatever the orbit does. The live view caps its builds
        // short; there phase 2 walks the center beside phase 1 as before.
        let src = fc::CentreSource { walk: &centre_walk, whole: build_cap(inp.gpu_iter, inp) >= inp.gpu_iter };
        let t_pick = Instant::now();
        let (rp, pick_diag) = pick_reference(inp, Some(src));
        pick_trace(t_pick, " (overlapped with the center's build)");
        let is_centre = same_point(&rp, centre);
        if is_centre {
            take();
        }
        let mut built = built.into_inner();
        if let Some(b) = built.as_mut() {
            b.fe = None; // the pick is done with the recording
        }
        let spec_ms = built.as_ref().map_or(0.0, |b| b.ref_ms);
        let res = match built.filter(|_| is_centre) {
            Some(b) => {
                let sa_wanted = inp.do_sa || sa_short_escaper(inp, b.len, !b.tail.escaped);
                if !sa_wanted {
                    cancel_sa.store(true, Ordering::Relaxed);
                }
                let sa_pre = sa.and_then(|h| h.join().ok()).filter(|_| sa_wanted);
                let v = after_orbit(&b.o, b.v, inp, &b.trace);
                let mut res = finish_reference(
                    rp,
                    b.o,
                    b.len,
                    b.tail,
                    b.orbit_prec,
                    inp.gpu_iter,
                    inp.do_sa,
                    inp,
                    b.ref_ms,
                    sa_pre,
                    v,
                );
                res.spec_build = "centre";
                res.pick_centre_from_build = pick_diag.centre_from_build;
                res
            }
            None => {
                cancel_sa.store(true, Ordering::Relaxed);
                refwaste_log(inp.origin, "SPECULATIVE-DISCARDED", spec_ms);
                let mut res = build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, inp);
                res.spec_build = "discarded";
                res
            }
        };
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "[{}] overlap: center build {} ({spec_ms:.0}ms beside the pick), sa={}",
                    inp.origin,
                    if res.spec_build == "centre" { "USED" } else { "DISCARDED" },
                    if res.sa_from.is_empty() { "none" } else { res.sa_from },
                ),
            );
        }
        res
    })
}

/// Exact equality of two bignum points (the pick returns a clone of the center when it picks it).
pub(crate) fn same_point(a: &[fractadyne_core::BigFloat; 2], b: &[fractadyne_core::BigFloat; 2]) -> bool {
    let eq = |x: &fractadyne_core::BigFloat, y: &fractadyne_core::BigFloat| x.cmp(y).is_some_and(|o| o == 0);
    eq(&a[0], &b[0]) && eq(&a[1], &b[1])
}

/// A `--render`'s reference build, started by `main` before the window and GPU device exist
/// ([`FractadyneApp::start_early_cli_reference`]), with a second copy of the inputs it was
/// started from (built by the same call) for [`take_early_reference`]'s exact-match test.
struct EarlyRef {
    inputs: RecomputeInputs,
    handle: std::thread::JoinHandle<RecomputeResult>,
    started: Instant,
    /// The running build's cap, lowered when the device's turns out smaller (see
    /// `take_early_reference`).
    stop_at: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

static EARLY_REF: std::sync::Mutex<Option<EarlyRef>> = std::sync::Mutex::new(None);

/// The early `--render` reference, if one was started and it was started from exactly
/// `inputs`: then it is the build `recompute_worker(inputs)` would make now, and this waits for
/// it. One-shot. Anything else — no early build, a differing input, or a device orbit-length
/// cap that binds (the early build ran before the device reported it, with `orbit_len_cap()`
/// still unbounded) — returns `None` and the caller builds as always; a discard is logged with
/// the field that differed, since a silent miss would just look like a slower render.
/// Headroom to leave free beyond the references — in-flight encode buffers (~1 GB), GPU staging,
/// general slack. A tour's reference lookahead, and an orbit taken from the cache beside the build
/// it abandons, are skipped when they would eat into it.
pub(crate) const REF_MEM_MARGIN: u64 = 1_500_000_000;

/// Conservative peak-build footprint of one reference: the CPU bignum orbit (length ≈ max_iter,
/// ~prec bits/sample + Vec/enum overhead) plus its BLA table. Deliberately high — over-estimating
/// only costs a little overlap, under-estimating risks an out-of-memory abort.
pub(crate) fn est_ref_bytes(max_iter: u32, prec: usize) -> u64 {
    let per_sample = (prec as u64 / 8) * 4 + 128;
    (max_iter as u64).saturating_mul(per_sample)
}

/// How often a render waiting on a reference build looks in the orbit cache.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// A reference building on another thread, and the same request, kept to watch the orbit cache
/// with while it builds ([`wait_reference_watching`]). A tour's lookahead.
pub(crate) struct PendingReference {
    pub(crate) rx: std::sync::mpsc::Receiver<RecomputeResult>,
    pub(crate) watch: Option<RecomputeInputs>,
    /// What the cache held for the request when its build began ([`cache_best`]).
    pub(crate) known: Option<(std::path::PathBuf, u32)>,
}

impl PendingReference {
    /// Its result — or an admissible orbit that lands in the cache first. The build began a frame
    /// ago, so the cache is looked in at once.
    pub(crate) fn wait(self) -> Option<RecomputeResult> {
        wait_reference_watching(&self.rx, self.watch, self.known, Duration::ZERO)
    }
}

/// The cache's best entry for `inp` right now (path and orbit length), as the build's own lookup
/// would choose it — without reading the orbit.
pub(crate) fn cache_best(inp: &RecomputeInputs) -> Option<(std::path::PathBuf, u32)> {
    if !crate::refcache_persist::enabled() || inp.custom.is_some() {
        return None;
    }
    let fits = |h: &orbit_blob::Header| cache_fit(inp, h);
    crate::refcache_persist::find(&crate::refcache_persist::Query { key: orbit_key_for(inp), fits: &fits }).map(|h| (h.path, h.orbit_len))
}

/// The disk cache's admissibility test for `inp`, shared by every lookup: the entry's fitness for
/// the ask (`reuse_fit`; on disk a complete orbit is an escaped one) and its drift (`reuse_drift`).
fn cache_fit(inp: &RecomputeInputs, h: &orbit_blob::Header) -> Option<f64> {
    if !reuse_fit(inp.gpu_iter, h.orbit_len, !h.partial, crate::tunables::cost().reuse_max_wraps) {
        return None;
    }
    reuse_drift(inp, &h.point, h.prec)
}

/// What one look does with an orbit that arrived in the cache while its build runs.
#[derive(Debug, PartialEq, Eq)]
enum PickupLook {
    /// Read it and take it.
    Take,
    /// No room for it yet: look again at the next look, and `say` so the first time only.
    Short { say: bool },
}

/// Whether an orbit of `orbit_len` samples has room beside the build it would abandon (which keeps
/// its memory until it ends): a few times the orbit's own 16 bytes a sample, plus
/// [`REF_MEM_MARGIN`]; `available` unknown counts as room. Judged from the cache entry's length,
/// before the orbit is read. ⚠Not `est_ref_bytes` — that sizes a second BIGNUM build at `max_iter`:
/// 13.6 GB at the e4000 gate, whose build peaked at 0.47 GB, and it refused every pickup on a
/// machine with 1.9 GB free.
///
/// ⭐Asked at EVERY look, not once: memory is often short only while something else ends. On a render
/// farm at 9.98e60205× (2026-10-29) the controller's own pre-build was finishing as its orbit
/// arrived; the watch ended at that first refusal, the build went on for 100 s more until the stall
/// rule canceled it, and the next run took the same orbit at once.
fn pickup_look(orbit_len: u32, available: Option<u64>, short_said: bool) -> PickupLook {
    let need = (orbit_len as u64).saturating_mul(16 * 4);
    if available.is_none_or(|a| need.saturating_add(REF_MEM_MARGIN) < a) {
        PickupLook::Take
    } else {
        PickupLook::Short { say: !short_said }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/reference/pickup_tests.rs"]
mod pickup_tests;

/// Wait for a reference building on another thread, stamping liveness once a second (`diag::alive`):
/// a deep build takes minutes, and that is not a hang. ⚠Without the stamp, a tour render that waited
/// 46–90 s on a 2.37e4000× reference logged "possible hang" lines, and its log check turned a
/// successful render's exit 0 into 1 (measured 2026-10-04, in a render farm, whose client then
/// took the renders for crashes). And, with the orbit cache on, look in it
/// every [`WATCH_EVERY`] for an orbit that serves `watch`'s view (the test the lookup before a
/// build uses). ⭐A render farm drops other machines' orbits into a render's cache (design §8):
/// measured 2026-10-04 on the 2.37e4000× gate tour, PLUTO's orbit arrived 31 s into this
/// machine's 91 s build of a reference it would have served, and the build ran to its end. An
/// orbit taken here is a cache hit like any other (`from_disk`, `ref=cache`). The abandoned build
/// is not stopped — reference builds have no cooperative cancel — so it runs to its end on its
/// own, offers its orbit to the cache, and is discarded; and an orbit is taken only with room in
/// memory for it beside that build, asked again at every look ([`pickup_look`]).
fn wait_reference_watching(
    rx: &std::sync::mpsc::Receiver<RecomputeResult>,
    watch: Option<RecomputeInputs>,
    known: Option<(std::path::PathBuf, u32)>,
    first_look: Duration,
) -> Option<RecomputeResult> {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    // Only a request the cache could serve: a built-in formula (a custom one's orbit is never
    // cached), a fresh build (an extension is quick), the cache on.
    let mut watch = watch.filter(|w| w.custom.is_none() && w.reuse.is_none() && crate::refcache_persist::enabled());
    let key = watch.as_ref().map(orbit_key_for);
    let started = Instant::now();
    let mut next = started + first_look;
    // An orbit arrived with no room for it yet, and the log has said so.
    let mut short_said = false;
    loop {
        match rx.try_recv() {
            Ok(v) => return Some(v),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => {}
        }
        if let (Some(w), Some(key)) = (watch.as_mut(), key) {
            if Instant::now() >= next {
                next = Instant::now() + WATCH_EVERY;
                // ⚠Only an orbit that ARRIVED: one the cache already held when the build began is
                // the build's own cache hit, being prepared on the worker — taking it again here
                // did that work twice, side by side (frames of the e4000 gate went 6.7 → 10.5 s).
                let arrived = cache_best(w).filter(|now| known.as_ref() != Some(now));
                match arrived.map(|(_, len)| pickup_look(len, crate::sysinfo::available_memory(), short_said)) {
                    Some(PickupLook::Short { say }) => {
                        if say {
                            crate::diag::log_line("ref", "an orbit for this view arrived in the cache, but there is no memory for it beside the build yet — the build continues, and the orbit is taken once there is");
                            short_said = true;
                        }
                    }
                    Some(PickupLook::Take) => {
                        if let Some(reuse) = orbit_cache_lookup(w, key) {
                            w.reuse = Some(reuse);
                            match try_reuse_reference(w) {
                                Some(mut res) => {
                                    res.from_disk = true;
                                    crate::diag::log_line(
                                        "ref",
                                        &format!(
                                            "an orbit for this view arrived in the cache {:.1} s into the wait for its build{} — taken; the build is abandoned and finishes on its own",
                                            started.elapsed().as_secs_f64(),
                                            if short_said { ", once there was memory for it" } else { "" },
                                        ),
                                    );
                                    return Some(res);
                                }
                                None => w.reuse = None,
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(v) => return Some(v),
            Err(RecvTimeoutError::Timeout) => crate::diag::alive(),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Build `inputs`' reference on a worker thread and wait for it ([`wait_reference_watching`],
/// with `watch`, the same request). The worker's own lookup has just looked in the cache, so the
/// first look here is a [`WATCH_EVERY`] later.
pub(crate) fn build_reference_watching(name: &'static str, inputs: RecomputeInputs, watch: Option<RecomputeInputs>) -> RecomputeResult {
    let known = cache_best(&inputs);
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_named(name, move || {
        let _ = tx.send(recompute_worker(inputs));
    });
    wait_reference_watching(&rx, watch, known, WATCH_EVERY).unwrap_or_else(|| panic!("{name}: the reference worker died"))
}

pub(crate) fn take_early_reference(inputs: &RecomputeInputs) -> Option<RecomputeResult> {
    let early = EARLY_REF.lock().ok()?.take()?;
    let why = early_inputs_differ(&early.inputs, inputs);
    // The device's orbit cap was unknown when the early build started. If it binds, TELL the
    // running build (it stops after that many steps, exactly where a build capped there stops)
    // instead of discarding it: a periodic or escaping orbit usually ends long before either cap,
    // and a discard built the same reference twice (a 1e30000 minibrot: 220 s, twice, in
    // parallel). A build already past the cap, or a family the cap cannot reach (it is watched by
    // the Mandelbrot probe), still comes back too long, and is discarded below.
    let device_cap = build_cap(inputs.gpu_iter, inputs);
    let device_binds = device_cap != inputs.gpu_iter.min(inputs.orbit_len_cap);
    if why.is_none() && device_binds {
        early.stop_at.store(device_cap, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(what) = why {
        crate::diag::log_line(
            "ref",
            &format!("early reference DISCARDED — its {what} differs from the export's; building fresh"),
        );
        return None; // the early thread is left to finish on its own
    }
    let asked = early.started.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let res = early.handle.join().ok()?;
    if device_binds && res.orbit_len > device_cap.saturating_add(1) {
        crate::diag::log_line(
            "ref",
            &format!(
                "early reference DISCARDED — {} samples, past the device's orbit cap {device_cap}; building fresh",
                res.orbit_len
            ),
        );
        return None;
    }
    crate::diag::log_line(
        "ref",
        &format!(
            "early reference USED — started {asked:.0} ms before the export asked for it, which then waited {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        ),
    );
    Some(res)
}

/// The first input that differs between two reference requests, by name; `None` = the same
/// request (every field `recompute_worker` reads, and neither carries a reuse).
fn early_inputs_differ(a: &RecomputeInputs, b: &RecomputeInputs) -> Option<&'static str> {
    let custom = |i: &RecomputeInputs| i.custom.as_ref().map(|c| c.shader.picture);
    // Every setting's bits (`Masses::key`): at depth a bit apart is another picture.
    let masses = |i: &RecomputeInputs| i.masses.as_ref().map(fractadyne_core::masses::Masses::key);
    let fields: [(&'static str, bool); 19] = [
        ("center", !same_point(&a.center_bf, &b.center_bf)),
        ("span", a.span != b.span),
        ("span mantissa", a.span_mantissa != b.span_mantissa),
        ("delta exponent", a.delta_exp != b.delta_exp),
        ("iteration budget", a.gpu_iter != b.gpu_iter),
        ("orbit-length cap", a.orbit_len_cap != b.orbit_len_cap),
        ("precision", a.precision != b.precision),
        ("Julia flag", a.julia != b.julia),
        ("formula", a.formula != b.formula),
        ("custom formula", custom(a) != custom(b)),
        ("masses", masses(a) != masses(b)),
        ("Julia c", a.julia_c.0.to_bits() != b.julia_c.0.to_bits() || a.julia_c.1.to_bits() != b.julia_c.1.to_bits()),
        ("series approximation flag", a.do_sa != b.do_sa),
        ("BLA radius", a.bla_dc_max != b.bla_dc_max),
        ("stripe frequency", a.stripe_freq.to_bits() != b.stripe_freq.to_bits()),
        ("stripe tail", a.stripe_tail_alpha.to_bits() != b.stripe_tail_alpha.to_bits()),
        ("trap", a.trap != b.trap),
        ("reuse", a.reuse.is_some() || b.reuse.is_some()),
        ("nucleus pick", a.nucleus != b.nucleus),
    ];
    fields.iter().find(|(_, d)| *d).map(|(what, _)| *what)
}

impl FractadyneApp {
    /// The reference inputs a fresh single-view export of `vp` builds from — the prefix of
    /// `build_export_request`, which uses this too, so the two cannot drift. `None` for a
    /// direct-mode view (no reference).
    pub(crate) fn export_fresh_reference_inputs(&self, vp: &Viewport, julia: bool) -> Option<RecomputeInputs> {
        let eff_iter = self.export_eff_iter(vp, julia);
        let mode = self.render_mode(self.fractal, julia, vp.magnification());
        if mode.is_direct() {
            return None;
        }
        let scale = vp.gpu_scale();
        Some(self.export_reference_inputs(vp, julia, mode, eff_iter, vp.precision, scale.span_mantissa, scale.delta_exp))
    }

    /// ⭐Start a plain single-view `--render`'s reference build NOW, on its own thread — `main`
    /// calls this right after [`FractadyneApp::new_state`], before eframe creates the window and
    /// GPU device, which takes ~0.7 s the build would otherwise wait out. The export takes the
    /// result only if its own inputs match these exactly (`take_early_reference`), so a render
    /// that differs in any way just builds as before. Tours, dual views, iteration EXRs and
    /// glitch audits are left alone.
    pub(crate) fn start_early_cli_reference(&self) {
        let rc = &self.render_cli;
        if crate::tunables::cost().early_ref != 1
            || !rc.run
            || rc.iter_mode
            || rc.expmap.is_some()
            || rc.audit.is_some()
            || rc.tour.is_some()
            || self.dual
        {
            return;
        }
        let (vp, julia) = (&self.viewport, self.julia_mode);
        let (Some(mut inputs), Some(copy)) =
            (self.export_fresh_reference_inputs(vp, julia), self.export_fresh_reference_inputs(vp, julia))
        else {
            return;
        };
        let stop_at = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(u32::MAX));
        inputs.stop_at = Some(stop_at.clone());
        let spawned = std::thread::Builder::new()
            .name("early-reference".into())
            .spawn(move || recompute_worker(inputs));
        if let (Ok(handle), Ok(mut slot)) = (spawned, EARLY_REF.lock()) {
            *slot = Some(EarlyRef { inputs: copy, handle, started: Instant::now(), stop_at });
            crate::diag::log_line("ref", "early reference build started before the window and GPU (--render)");
        }
    }
}

/// The identity of the orbit `inp` would build: formula, Julia c, and the backend a fresh build
/// would run in. (An EXTENDED orbit keeps the backend of its tail; `offer_to_orbit_cache`
/// substitutes that.)
pub(crate) fn orbit_key_for(inp: &RecomputeInputs) -> orbit_blob::OrbitKey {
    orbit_blob::OrbitKey {
        formula_id: inp.formula,
        julia: inp.julia,
        julia_c: [inp.julia_c.0, inp.julia_c.1],
        backend: fractadyne_core::selected_backend().bit(),
    }
}

/// ⭐⭐**The ONE admissibility test for reusing a reference**, whether it comes from the live
/// view's memory (`inp.reuse`) or from the disk cache: built at a precision this depth can use,
/// and its point still inside the view. Returns the drift in spans (the larger axis) when the
/// reference may be reused.
///
/// The disk lookup calls THIS through `refcache_persist::Query::fits`, and `try_reuse_reference`
/// calls it on what the lookup returns — the producer is gated on the consumer's predicate, so a
/// cache entry can never be selected by one rule and refused by another.
fn reuse_drift(inp: &RecomputeInputs, point: &[fractadyne_core::BigFloat; 2], prec: usize) -> Option<f64> {
    use fractadyne_core as fc;
    if prec < inp.precision {
        return None;
    }
    let dx = fc::ref_offset_mantissa(&inp.center_bf[0], &point[0], inp.delta_exp, inp.precision)
        / inp.span_mantissa.x;
    let dy = fc::ref_offset_mantissa(&inp.center_bf[1], &point[1], inp.delta_exp, inp.precision)
        / inp.span_mantissa.y;
    if dx.abs() > REUSE_MAX_DRIFT || dy.abs() > REUSE_MAX_DRIFT {
        return None;
    }
    Some(dx.abs().max(dy.abs()))
}

/// Of `candidates`, the reference a build of `inp` should reuse: one the reuse test admits
/// ([`reuse_drift`]: its precision enough for this view, its point inside it), the nearest the
/// view's center; `None` when none is. A tour rendered deepest first offers each frame the deeper
/// frames' references it has seen (`scripting::RefChain`) and the tour's deepest frame's.
pub(crate) fn pick_reuse<'a>(inp: &RecomputeInputs, candidates: &[&'a ReuseRef]) -> Option<&'a ReuseRef> {
    candidates
        .iter()
        .filter(|r| !r.prefix.is_empty())
        .filter_map(|r| reuse_drift(inp, &r.point, r.prec).map(|d| (d, *r)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| r)
}

/// §5.8 REFERENCE FITNESS: may an orbit of `orbit_len` samples serve an iteration `ask`? An ESCAPED
/// orbit ends where the reference escaped, so every pixel the ask runs past it rebases off it again
/// and again; past `max_wraps` (`REUSE_MAX_WRAPS`, 0 = off) it is refused and a fresh pick replaces
/// it. A partial orbit is extended and a periodic one wraps by design, so neither is refused.
///
/// ⭐The live reuse passes `tail.escaped`; the disk cache passes `!partial`, which on disk means the
/// same thing because `orbit_blob::encode` never writes a periodic orbit (pinned by
/// `a_cached_complete_orbit_is_an_escaped_one`). One predicate for both, as `reuse_drift` is.
pub(crate) fn reuse_fit(ask: u32, orbit_len: u32, escaped: bool, max_wraps: f64) -> bool {
    max_wraps <= 0.0 || !escaped || ask as f64 <= max_wraps * orbit_len as f64
}

/// Look for an orbit on disk this build could reuse. `None` when the cache is off, holds nothing
/// admissible, or the chosen entry failed to verify (in which case it has been removed).
pub(crate) fn orbit_cache_lookup(inp: &RecomputeInputs, key: orbit_blob::OrbitKey) -> Option<ReuseRef> {
    if !crate::refcache_persist::enabled() {
        return None;
    }
    let t = Instant::now();
    let fits = |h: &orbit_blob::Header| cache_fit(inp, h);
    let hit = crate::refcache_persist::find(&crate::refcache_persist::Query { key, fits: &fits })?;
    let decoded = crate::refcache_persist::load(&hit.path);
    // The index said `len`/`prec`; the rest comes from the file itself, once it has verified.
    let on_disk = decoded
        .as_ref()
        .map(|d| format!(" (built for ask={} at req_prec={}, partial={})", d.header.iter, d.header.req_prec, d.header.partial))
        .unwrap_or_default();
    crate::diag::log_line(
        "cache",
        &format!(
            "orbit cache {} [{}]: {} len={} prec={}{on_disk} drift={:.3} spans ({} of this identity, {} admissible{}) for ask={} in {:.0} ms",
            if decoded.is_some() { "HIT" } else { "entry REFUSED" },
            inp.origin,
            hit.path.file_name().and_then(|f| f.to_str()).unwrap_or("?"),
            hit.orbit_len,
            hit.prec,
            hit.drift,
            hit.candidates,
            hit.admissible,
            hit.runner_up.as_ref().map_or(String::new(), |r| format!(
                "; next len={} partial={} built for ask={} drift={:.3}",
                r.orbit_len, r.partial, r.iter, r.drift
            )),
            inp.gpu_iter,
            t.elapsed().as_secs_f64() * 1000.0,
        ),
    );
    decoded.map(|d| d.reuse)
}

/// Hand a finished build to the on-disk cache, on a detached thread so the worker returns at once.
/// The store decides whether it is worth a file (build-time threshold for a new identity; only a
/// LONGER orbit replaces an existing one), and this checks that first so the common case — a
/// cheap shallow build — costs one lock and no clone.
fn offer_to_orbit_cache(res: &RecomputeResult, key: orbit_blob::OrbitKey, origin: &'static str) {
    if !crate::refcache_persist::enabled() || res.coarse_stage || res.orbit.is_empty() {
        return;
    }
    let Some(tail) = &res.orbit_tail else { return };
    let key = orbit_blob::OrbitKey { backend: tail.backend, ..key };
    let id = orbit_blob::key_id(&key, res.prec, &res.rp);
    if !crate::refcache_persist::wanted(id, res.orbit_len, res.ref_ms) {
        return;
    }
    crate::refcache_persist::offer_async(res.clone(), key, origin);
}

/// Set by `--pick-audit` to render a view with the plain pick, for comparison with the nucleus pick.
pub(crate) static NUCLEUS_PICK_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether an export's pick may take a nucleus as its reference: the tunable `NUCLEUS_REF`, unless
/// an audit has turned it off (`NUCLEUS_PICK_OFF`).
pub(crate) fn nucleus_pick_enabled() -> bool {
    crate::tunables::cost().nucleus_ref == 1 && !NUCLEUS_PICK_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the live view's pick may: as an export's, and `NUCLEUS_REF_LIVE` on. One answer for the
/// live, hold and tour-lookahead builds, since `nucleus` is part of what makes two builds the same
/// build ([`early_inputs_differ`]): a lookahead picked by another rule could never serve the frame.
pub(crate) fn nucleus_pick_live_enabled() -> bool {
    nucleus_pick_enabled() && crate::tunables::cost().nucleus_ref_live == 1
}

/// Choose the reference point for `inp`. The ranking scan is internally capped (`REF_SCORE_SCAN`),
/// so this is cheap and deterministic — the SAME point comes back for any iteration budget past the
/// cap, which is why a coarse and a full stage share it exactly. `centre`: the pick's walks of the
/// center, from a build of the center ([`pick_and_build`]); `None` walks them here.
fn pick_reference(
    inp: &RecomputeInputs,
    centre: Option<fractadyne_core::CentreSource<'_>>,
) -> ([fractadyne_core::BigFloat; 2], fractadyne_core::RefPickDiag) {
    let (center, span, julia_c) = (&inp.center_bf, [inp.span.0, inp.span.1], [inp.julia_c.0, inp.julia_c.1]);
    // The pick's scoring fans out across every core (fractadyne-core's scoped pool).
    let _pool = crate::blinken::registry::busy_n(
        crate::blinken::registry::Role::Pool,
        std::thread::available_parallelism().map_or(1, |n| n.get()) as u32,
    );
    let (point, diag) = match centre {
        _ if inp.nucleus => fractadyne_core::best_reference_diag_nucleus(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision, centre,
        ),
        Some(centre) => fractadyne_core::best_reference_diag_from_build(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision, centre,
        ),
        None => fractadyne_core::best_reference_diag(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision,
        ),
    };
    if crate::diag::trace_on("ref") {
        // Offset of the pick from the view center, in spans — the same normalization the reuse
        // drift gate uses, so a pick and its later reuse verdicts read in one unit.
        let dx = fractadyne_core::ref_offset_mantissa(
            &inp.center_bf[0],
            &point[0],
            inp.delta_exp,
            inp.precision,
        ) / inp.span_mantissa.x;
        let dy = fractadyne_core::ref_offset_mantissa(
            &inp.center_bf[1],
            &point[1],
            inp.delta_exp,
            inp.precision,
        ) / inp.span_mantissa.y;
        crate::diag::trace(
            "ref",
            format!(
                "pick [{}]: ask={} scored@{}bits survivors={} winner_len={}{}{}{} offset=({dx:.3},{dy:.3}) spans{}{}{}",
                inp.origin,
                inp.gpu_iter,
                diag.scoring_prec,
                diag.survivors,
                diag.winner_len,
                diag.rescued.map(|r| format!(" RESCUED={r}")).unwrap_or_default(),
                if diag.fallback_escaper { " FALLBACK-ESCAPER" } else { "" },
                if diag.centre_from_build { " centre=build" } else { "" },
                // The redesigned phase-2 engine, when it scored anyone (design/pick-redesign.md):
                // appended so every existing `pick [..]:` consumer keeps parsing unchanged.
                if diag.deep_perturb {
                    format!(
                        " deep=perturb(scored={} rb={} fb={})",
                        diag.deep_scored, diag.perturb_rebases, diag.perturb_fallbacks
                    )
                } else {
                    String::new()
                },
                // Phase 1 by perturbation (design/precision-schedule.md P0), likewise appended.
                if diag.scan_perturb { format!(" scan=perturb(rewalked={})", diag.scan_rewalked) } else { String::new() },
                // The nucleus pick, likewise appended.
                diag.nucleus.map(|n| format!(" nucleus={n}")).unwrap_or_default(),
            ),
        );
    }
    (point, diag)
}

/// Build the orbit (to `orbit_iter`, at reuse-headroom precision) + series-approximation skip + BLA
/// tree for a PRE-CHOSEN reference point `rp`. Split out of `recompute_worker` so a progressive cold
/// start builds a short (coarse) orbit and the full one from the SAME point (no pop on refine).
fn build_reference_from_point(
    rp: [fractadyne_core::BigFloat; 2],
    orbit_iter: u32,
    do_sa: bool,
    inp: &RecomputeInputs,
) -> RecomputeResult {
    let b = build_orbit(&rp, orbit_iter, inp, false);
    let v = after_orbit(&b.o, b.v, inp, &b.trace);
    finish_reference(
        rp,
        b.o,
        b.len,
        b.tail,
        b.orbit_prec,
        orbit_iter,
        do_sa,
        inp,
        b.ref_ms,
        None,
        v,
    )
}

/// What follows a built orbit in the reference buffer (`RecomputeResult::masses_v`): the momentum's V
/// samples, and with mirrors or lenses their record after them ([`fractadyne_gpu::masses_after_orbit`]).
fn after_orbit(
    o: &[[f32; 4]],
    v: Vec<[f32; 4]>,
    inp: &RecomputeInputs,
    trace: &fractadyne_core::optics::OpticsTrace,
) -> Vec<[f32; 4]> {
    match &inp.masses {
        Some(m) => fractadyne_gpu::masses_after_orbit(o, v, m, trace),
        None => v,
    }
}

/// A fresh orbit build of one point: what `finish_reference` takes, plus its cost.
struct BuiltOrbit {
    o: Vec<[f32; 4]>,
    /// The masses' momentum's V samples, one beside each of `o`'s; empty without momentum.
    v: Vec<[f32; 4]>,
    /// What each step's hop met, with mirrors or lenses (design/optics.md §13); empty without.
    trace: fractadyne_core::optics::OpticsTrace,
    len: u32,
    tail: fractadyne_core::OrbitTail,
    orbit_prec: usize,
    ref_ms: f64,
    /// The orbit recorded extended-range, when asked for: what the pick's phase 2 scores the
    /// other survivors against (`fractadyne_core::centre_walk_from_build`).
    fe: Option<Vec<fractadyne_core::CFloatExp>>,
}

/// The iteration cap a fresh build of `orbit_iter` walks to. Cap the stored orbit LENGTH to the
/// smaller of this build's cap (`inp.orbit_len_cap` — the LIVE path keeps the reference small for
/// freeze safety) and the GPU storage-binding limit (`orbit_len_cap()`). `orbit_iter` (the
/// render's iteration budget, passed unchanged to `finish_reference`) is untouched — pixels rebase
/// past the truncated orbit to reach the full count. An escaping reference shorter than the cap
/// builds identically (it stops at escape). The build stores at most `cap + 1` samples.
fn build_cap(orbit_iter: u32, inp: &RecomputeInputs) -> u32 {
    orbit_iter.min(inp.orbit_len_cap).min(orbit_len_cap())
}

/// log₂ of the view's larger extent — what a periodic reference is judged against
/// ([`fractadyne_core::OrbitPeriod::valid_for`]).
fn log2_view_span(inp: &RecomputeInputs) -> f64 {
    inp.span.0.log2().max(inp.span.1.log2())
}

/// Build the orbit of `rp` (to `build_cap`, at reuse-headroom precision). Everything the fresh
/// build path walks, in one place, so the speculative center build in [`pick_and_build`] is the
/// same build by construction. `record`: also record it extended-range for the pick (c-plane
/// builds only — a Julia pick never asks).
fn build_orbit(rp: &[fractadyne_core::BigFloat; 2], orbit_iter: u32, inp: &RecomputeInputs, record: bool) -> BuiltOrbit {
    use fractadyne_core as fc;
    let t = Instant::now();
    let orbit_prec = inp.precision + REF_PREC_HEADROOM;
    let zero = fc::BigFloat::from_f64(0.0, orbit_prec);
    let (z0x, z0y, cx0, cy0) = if inp.julia {
        (
            rp[0].clone(),
            rp[1].clone(),
            fc::BigFloat::from_f64(inp.julia_c.0, orbit_prec),
            fc::BigFloat::from_f64(inp.julia_c.1, orbit_prec),
        )
    } else {
        (zero.clone(), zero, rp[0].clone(), rp[1].clone())
    };
    let cap = build_cap(orbit_iter, inp);
    let mut fe = Vec::new();
    let mut v = Vec::new();
    let mut trace = fractadyne_core::optics::OpticsTrace::default();
    let (o, len, tail) = match &inp.custom {
        // Only a formula with a perturbed step reaches here, and those evaluate in bignum (no
        // division or functions) with every parameter supplied.
        Some(c) => {
            let offset = c.offset(inp.julia, orbit_prec);
            let offset = offset.as_ref().map(|[re, im]| [re, im]);
            fc::ir::reference_orbit_sliced(c.drawn(), &z0x, &z0y, &cx0, &cy0, &c.values(inp.julia), offset, cap, orbit_prec)
                .expect("a perturbable custom formula evaluates in bignum")
        }
        None => match &inp.masses {
            // With masses: every step at full precision, no periodic stop (design/masses.md step 4),
            // with their momentum the velocity beside each sample (§17), and with mirrors or lenses
            // what each step's hop met (design/optics.md §13), after them.
            Some(m) => {
                let (o, len, tail, mv, tr) = fc::reference_orbit_masses_ovt(
                    &z0x,
                    &z0y,
                    &cx0,
                    &cy0,
                    inp.formula,
                    m,
                    cap,
                    orbit_prec,
                    inp.julia,
                );
                v = mv;
                trace = tr;
                (o, len, tail)
            }
            None => plain_orbit(
                &z0x,
                &z0y,
                &cx0,
                &cy0,
                cap,
                orbit_prec,
                inp,
                record.then_some(&mut fe),
            ),
        },
    };
    let fe = (record && inp.custom.is_none() && inp.masses.is_none() && !inp.julia).then_some(fe);
    BuiltOrbit {
        o,
        v,
        trace,
        len,
        tail,
        orbit_prec,
        ref_ms: t.elapsed().as_secs_f64() * 1000.0,
        fe,
    }
}

/// [`build_orbit`]'s build of the fractal's own orbit: periodic in the c plane, scheduled for a
/// Julia view.
#[allow(clippy::too_many_arguments)]
fn plain_orbit(
    z0x: &fractadyne_core::BigFloat,
    z0y: &fractadyne_core::BigFloat,
    cx0: &fractadyne_core::BigFloat,
    cy0: &fractadyne_core::BigFloat,
    cap: u32,
    orbit_prec: usize,
    inp: &RecomputeInputs,
    fe: Option<&mut Vec<fractadyne_core::CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, fractadyne_core::OrbitTail) {
    use fractadyne_core as fc;
    if inp.julia {
        // A Julia view: the precision schedule follows dZ/dZ_0 (design/precision-schedule.md P2).
        fc::reference_orbit_julia_t(z0x, z0y, cx0, cy0, inp.formula, cap, orbit_prec)
    } else {
        // ⭐A minibrot-centered view's orbit closes on itself: the build stops at the period and
        // the shader wraps (see `OrbitPeriod`), instead of walking the whole cap — at 1e10000×,
        // 137,396 steps instead of 4.12 million. Julia's orbit starts at the center, not 0.
        fc::reference_orbit_periodic_until(
            z0x,
            z0y,
            cx0,
            cy0,
            inp.formula,
            cap,
            orbit_prec,
            log2_view_span(inp),
            inp.stop_at.as_deref(),
            fe,
        )
    }
}

/// THE CRITICAL ORBIT of a Julia view: the same map's orbit of the critical point,
/// `W_0 = 0, W_{k+1} = W_k² + c` (the family's own step), to the reference's own cap and at its
/// precision. The shader rebases a pixel onto it when that leaves a smaller δz than the reference's
/// start does (`crit_on` in mandelbrot.wgsl): `Z_0` is the reference pixel, and a δz of its size
/// lost the pixel in df32 — the straight-edged smooth patch in a dual-view Julia panel (2026-11-19).
///
/// Built by the Julia builder from `Z_0 = 0`, so it is the main reference's map by construction
/// (its `c`, and Phoenix's previous term — though Phoenix is left out, below). Its schedule then
/// keeps full precision throughout (`dZ/dZ_0` is 0 past the first step), as it must: nothing
/// shrinks a rounding error on its way back to a start that is exactly 0.
///
/// Empty — the rule before — for a Mandelbrot view, a custom formula (its module rebases in its
/// own code, `@@CUSTOM_REBASE`), Phoenix (a rebased δz_{n-1} is the full previous value onto either
/// start, so nothing is gained), and a build with a BLA tree (none for a Julia view, but the shader's
/// buffer layout has no room for both, `fractadyne_gpu::crit_span`). It depends only on the formula,
/// `c`, the cap and the precision, so the last few are kept: the Julia view's reference is rebuilt on
/// every pan, its `c` only when the main view moves.
fn critical_orbit(inp: &RecomputeInputs, orbit_iter: u32, orbit_prec: usize) -> std::sync::Arc<Vec<[f32; 4]>> {
    use fractadyne_core as fc;
    type Key = (u32, u64, u64, u32, usize);
    static KEPT: std::sync::Mutex<Vec<(Key, std::sync::Arc<Vec<[f32; 4]>>)>> = std::sync::Mutex::new(Vec::new());
    const KEEP: usize = 4;
    // Nor with masses: the critical orbit would be the fractal's own (the shader's `crit_on` agrees).
    if !inp.julia
        || inp.custom.is_some()
        || inp.masses.is_some()
        || inp.formula == fc::formula::PHOENIX
        || inp.bla_dc_max.is_some()
    {
        return std::sync::Arc::new(Vec::new());
    }
    let cap = build_cap(orbit_iter, inp);
    let key: Key = (inp.formula, inp.julia_c.0.to_bits(), inp.julia_c.1.to_bits(), cap, orbit_prec);
    if let Some((_, o)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key) {
        return o.clone();
    }
    let t = Instant::now();
    let zero = fc::BigFloat::from_f64(0.0, orbit_prec);
    let cx = fc::BigFloat::from_f64(inp.julia_c.0, orbit_prec);
    let cy = fc::BigFloat::from_f64(inp.julia_c.1, orbit_prec);
    let (o, len, tail) = fc::reference_orbit_julia_t(&zero, &zero, &cx, &cy, inp.formula, cap, orbit_prec);
    if crate::diag::trace_on("ref") {
        crate::diag::trace(
            "ref",
            format!(
                "[{}] critical orbit: len={len} escaped={} cap={cap} prec={orbit_prec} | {:.1}ms",
                inp.origin,
                tail.escaped,
                t.elapsed().as_secs_f64() * 1000.0
            ),
        );
    }
    let o = std::sync::Arc::new(o);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= KEEP {
        kept.remove(0);
    }
    kept.push((key, o.clone()));
    o
}

/// A series skip walked BEFORE the orbit length was known (beside the build, in
/// [`pick_and_build`]), against an upper bound on it. `finish_reference` keeps it only under
/// `series_skip_holds_for` and the same iteration budget.
struct SaPre {
    skip: fractadyne_core::SeriesSkip,
    max_iter: u32,
    ms: f64,
    /// The radius it was walked for ([`sa_log2_max_dc`] about the center).
    log2_dc: f64,
}

/// log₂ of the series approximation's worst-case |δc| for reference `rp`: its offset from the
/// view center plus the half-diagonal, in the view's delta exponent.
fn sa_log2_max_dc(inp: &RecomputeInputs, rp: &[fractadyne_core::BigFloat; 2]) -> f64 {
    series_log2_dc(&inp.center_bf, rp, inp.delta_exp, inp.precision, inp.span_mantissa)
}

/// log₂ of the worst-case |δc| a view asks of a series about reference `rp`: the reference's offset
/// from the view's `centre` plus the half-diagonal of a view `span_mantissa` × 2^`delta_exp` across.
/// What a build validates its series for ([`sa_log2_max_dc`]), and what each frame asks of it
/// ([`series_fits`]).
pub(crate) fn series_log2_dc(
    centre: &[fractadyne_core::BigFloat; 2],
    rp: &[fractadyne_core::BigFloat; 2],
    delta_exp: i32,
    precision: usize,
    span_mantissa: fractadyne_core::SpanMantissa,
) -> f64 {
    use fractadyne_core as fc;
    let dx = fc::ref_offset_mantissa(&centre[0], &rp[0], delta_exp, precision);
    let dy = fc::ref_offset_mantissa(&centre[1], &rp[1], delta_exp, precision);
    let roff = (dx * dx + dy * dy).sqrt();
    let half_diag = 0.5 * (span_mantissa.x * span_mantissa.x + span_mantissa.y * span_mantissa.y).sqrt();
    delta_exp as f64 + (roff + half_diag).max(1e-300).log2()
}

/// A SHORT ESCAPED reference (deep EXTERIOR): the orbit escapes early (e.g. ~3.3k iters at 1e261×)
/// and this orbit geometry has an EARLY-ITERATION perturbation glitch. A BLA view normally turns
/// SERIES APPROXIMATION off ("BLA subsumes SA") — which leaves that glitch EXPOSED and shatters the
/// view into "distorted overlapping tiles" (the e260 exterior artifact; confirmed headlessly:
/// independent of BLA eps / dc_max / max-skip-level — it was never the skip validity). SA masks the
/// glitch by seeding δz analytically PAST the early iterations, so `finish_reference` forces it
/// back on for one. The BLA is KEPT (SA seeds, the BLA skips from there): dropping it instead would
/// make a nearby MINIBROT's interior/late-escaping boundary pixels iterate to max_iter
/// un-accelerated (slow, and a capped stand-in gives a hard borderless minibrot). Surviving
/// references (partial: reached the cap without escaping) already run SA-or-BLA correctly. Gate on
/// the escape being well short of the budget so this only touches genuine short escapers.
/// ⚠Only for a formula with a series: since the power families' phase 4 the folds take a BLA tree
/// too, and none has a series (forcing one would walk z²'s for a Burning Ship reference).
fn sa_short_escaper(inp: &RecomputeInputs, len: u32, partial: bool) -> bool {
    inp.bla_dc_max.is_some()
        && inp.masses.is_none()
        && fractadyne_core::formula::caps(inp.formula).series_approximation
        && !partial
        && short_escaper_ask(len, inp.gpu_iter)
}

/// Assemble a `RecomputeResult` from an already-built (fresh or extended) orbit: derive the
/// truncated/`partial` flag + the extendable `orbit_tail`, then build the series-approximation skip
/// and the BLA tree. Shared by the fresh build and the reuse/extend path so both produce identical
/// downstream fields for a given orbit. `partial` (never escaped) marks a truncated reference — the
/// render caps iterations to it, and only such an orbit carries a tail worth extending.
#[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7c): fold into a reference-inputs struct
fn finish_reference(
    rp: [fractadyne_core::BigFloat; 2],
    o: Vec<[f32; 4]>,
    len: u32,
    tail: fractadyne_core::OrbitTail,
    orbit_prec: usize,
    orbit_iter: u32,
    do_sa: bool,
    inp: &RecomputeInputs,
    ref_ms: f64,
    sa_pre: Option<SaPre>,
    masses_v: Vec<[f32; 4]>,
) -> RecomputeResult {
    use fractadyne_core as fc;
    // A periodic orbit valid for this view is the WHOLE orbit: not partial, so pixels are not
    // clamped to its length — they wrap at its end, which the period makes exact.
    let period = tail.period.filter(|pp| pp.valid_for(log2_view_span(inp)));
    let partial = !tail.escaped && period.is_none();
    // ⚠The trace below used to print `orbit_tail.is_none() && !partial`, which has been
    // HARDCODED FALSE ever since the tail became unconditional (see `orbit_tail` below) — a dead
    // field that read as "this reference never escaped" for every reference in the log. It cost a
    // wrong root cause: `len=626 partial=false escaped=false` was read as a period-626 nucleus
    // when it is an orbit that ESCAPED at 626.
    let tail_escaped = tail.escaped;
    // SA is forced back on for a short escaper even in a BLA view — see `sa_short_escaper`.
    let short_escaper = sa_short_escaper(inp, len, !tail.escaped);
    // Keep the tail even for a COMPLETE (escaped) orbit: it can't be EXTENDED, but it can still be
    // REUSED as-is (same point + orbit) so a rebuild doesn't re-pick a fresh reference — which at
    // extreme depth renders a hair differently each time and makes the view "jump" on zoom.
    let orbit_tail = Some(tail);
    let orbit = std::sync::Arc::new(o);
    // Series approximation for the chosen reference (at the exact depth precision, not the headroom).
    // Forced on for a short escaper (see above) even though `do_sa` was cleared by BLA eligibility.
    // A skip walked beside the build (`sa_pre`, same point and inputs) stands when the bound rule
    // says the walk to this `len` would stop at the same index; its time is its own walk's.
    let t_sa = Instant::now();
    let shows = inp.blinken.0 != bl::NO_PANEL_ROLE;
    if shows && (do_sa || short_escaper) {
        bl::emit(inp.julia as usize, bl::Kind::Series, inp.blinken.0, inp.blinken.1, 0.0);
    }
    let mut sa_from = "";
    let mut pre_ms = None;
    // A periodic orbit repeats past its last sample, so the series may skip up to the period
    // itself (one more than a truncated orbit allows): the shader wraps a pixel seeded there
    // before its first step. Without it a nucleus view's skip came out one short (997 for period
    // 998) and every pixel past it differed from the full-length render.
    let sa_len = if period.is_some() { len + 1 } else { len };
    // The orbit's shape folds the series' prefix from the reference, which holds only while every
    // pixel stays within a BLA step's radius of it (coloring plan F3, `shape_series_cap`): its
    // series stops there.
    let (eps, power) = (
        crate::tunables::cost().bla_eps,
        fc::formula::power(inp.formula),
    );
    let sa_len = if (do_sa || short_escaper) && shape_of_lane_freq(inp.stripe_freq).is_some() {
        sa_len.min(
            fc::shape_series_cap(&orbit, sa_log2_max_dc(inp, &rp), eps, power).saturating_add(2),
        )
    } else {
        sa_len
    };
    // The radius the series is validated for travels with it (`RefCache::sa_log2_dc`).
    let (sa, sa_log2_dc) = if do_sa || short_escaper {
        match sa_pre.filter(|pre| pre.max_iter == orbit_iter && fc::series_skip_holds_for(&pre.skip, sa_len)) {
            Some(pre) => {
                sa_from = "overlap";
                pre_ms = Some(pre.ms);
                (pre.skip, pre.log2_dc)
            }
            None => {
                sa_from = "walk";
                let log2_max_dc = sa_log2_max_dc(inp, &rp);
                let skip = fc::series_skip(
                    &rp[0],
                    &rp[1],
                    log2_max_dc,
                    orbit_iter,
                    sa_len,
                    inp.formula,
                    inp.precision,
                );
                (skip, log2_max_dc)
            }
        }
    } else {
        (fc::SeriesSkip::NONE, f64::NEG_INFINITY)
    };
    let sa_shape_ok = fc::shape_series_holds(&orbit, sa.skip, sa_log2_dc, eps, power);
    let series_ms = pre_ms.unwrap_or_else(|| t_sa.elapsed().as_secs_f64() * 1000.0);
    if shows && (do_sa || short_escaper) {
        bl::emit(inp.julia as usize, bl::Kind::Series, inp.blinken.0, inp.blinken.1, series_ms.max(0.001) as f32);
    }
    // BLA tree (deep `z^d + c` only — `FormulaCaps::bla`; empty otherwise). Built with the same conservative dc_max the
    // live path uses so the main thread reuses it across pans.
    //
    // SKIP the BLA for a SHORT ESCAPED reference (deep EXTERIOR). At such a spot every candidate
    // orbit escapes early (e.g. ~3.3k iters at 1e261×) and most pixels escape in tens of iterations,
    // so the BLA saves almost nothing — but its linear skips accumulate df32 coefficient error at
    // this orbit geometry and shatter the view into "distorted overlapping tiles" (confirmed
    // headlessly: BLA on = blocks, BLA off = pristine, independent of eps / dc_max / max-skip-level).
    // A SURVIVING reference (`partial`: reached the iter cap without escaping — deep interior/
    // boundary) KEEPS its BLA: there it's both essential for speed and accurate. Gate on the escape
    // being well short of the budget so a rare long escaper (where the skip still pays for itself)
    // keeps its tree.
    let t_bla = Instant::now();
    // With masses, the 2×2 tree of their step (design/masses.md §16), never the fractal's own; none
    // with their momentum (§17: its state is four-dimensional, and its V samples go where a tree would).
    let (bla, bla_dc_max_log2) = match inp.bla_dc_max.filter(|_| masses_v.is_empty()) {
        Some(dc_max) => {
            let power = fc::formula::power(inp.formula);
            let aux = aux_agg_from_orbit(
                &orbit,
                inp.stripe_freq,
                inp.stripe_tail_alpha,
                inp.trap,
                inp.outline.clone(),
                power,
            );
            let eps = crate::tunables::cost().bla_eps;
            let tree = match inp.masses.as_ref() {
                Some(m) => fc::bla_tree_masses_gpu(&orbit, dc_max, eps, aux, inp.formula, m),
                None => fc::bla_tree_gpu(&orbit, dc_max, eps, aux, inp.formula),
            };
            (std::sync::Arc::new(tree), dc_max.log2())
        }
        _ => (std::sync::Arc::new(Vec::new()), f64::NEG_INFINITY),
    };
    let bla_ms = t_bla.elapsed().as_secs_f64() * 1000.0;
    // ⭐THE RENORMALIZED STEP (`fc::RenormStep`): near the minibrot a periodic reference is centered
    // on, a pixel takes a whole period (or its parent's) per step as u ↦ u² + c′. One pass over the
    // orbit in an extended-range accumulator; periodic orbits only, which bounds that pass.
    let t_rn = Instant::now();
    let rn = period
        .filter(|_| crate::tunables::cost().renorm == 1)
        .filter(|_| inp.formula == fc::formula::MANDELBROT && !inp.julia && inp.custom.is_none())
        .and_then(|_| fc::renorm_step(&orbit));
    // Its u-space BLA, under the same `dc_max` as the z-space tree (and only where there is one).
    let rn_bla = match (rn.as_ref(), inp.bla_dc_max) {
        (Some(step), Some(dc_max)) if crate::tunables::cost().renorm_bla == 1 => std::sync::Arc::new(
            fc::renorm_bla_gpu(&orbit, step, dc_max, crate::tunables::cost().bla_eps),
        ),
        _ => std::sync::Arc::new(Vec::new()),
    };
    let rn_ms = t_rn.elapsed().as_secs_f64() * 1000.0;
    // A Julia view's critical orbit, for the shader's rebase (`critical_orbit`); empty otherwise.
    let crit = if bla.is_empty() && rn_bla.is_empty() {
        critical_orbit(inp, orbit_iter, orbit_prec)
    } else {
        std::sync::Arc::new(Vec::new())
    };
    crate::diag::build_crumb_done(format!(
        "reference built [{}]: len={len} iter={orbit_iter} prec={orbit_prec}",
        inp.origin
    ));
    if shows {
        bl::emit(inp.julia as usize, bl::Kind::RefBuilt, inp.blinken.0, inp.blinken.1, 0.0);
    }
    if crate::diag::trace_on("ref") {
        // Timing is on the line now (design/diagnostics.md F14): the cold export reference
        // build dominates a deep render (~12 s of a ~15 s 2560×1440 me148 render, vs ~2.7 s
        // GPU), and this splits it into orbit / SA / BLA so the lever is visible. `ref_ms` is
        // the orbit build (fresh, or the reuse/extend time on that path).
        crate::diag::trace(
            "ref",
            format!(
                "[{}] len={len} iter={orbit_iter} prec={orbit_prec} partial={partial} \
                 escaped={}{}{} sa_skip={} bla_dc_max_log2={bla_dc_max_log2:.1} bla_nodes={} \
                 | orbit_ms={ref_ms:.0} sa_ms={series_ms:.0} bla_ms={bla_ms:.0} rn_ms={rn_ms:.0}",
                inp.origin,
                tail_escaped,
                period
                    .map(|pp| format!(" periodic={} (|Z|=2^{:.0}, |D|=2^{:.0})", pp.period, pp.log2_z, pp.log2_d))
                    .unwrap_or_default(),
                rn.map(|r| format!(
                    " renorm={} (R=2^{:.0}, |dc|<=2^{:.0}, |kappa|=2^{:.0}, u-bla nodes {})",
                    r.len, r.log2_r, r.log2_dc_max, r.log2_kappa, rn_bla.len() / fc::BLA_NODE_VEC4S,
                ))
                .unwrap_or_default(),
                sa.skip,
                bla.len(),
            ),
        );
    }
    RecomputeResult {
        orbit,
        orbit_len: len,
        crit,
        rp,
        sa,
        sa_log2_dc,
        sa_shape_ok,
        rn,
        rn_bla,
        bla,
        masses_v: std::sync::Arc::new(masses_v),
        bla_dc_max_log2,
        bla_stripe_freq: inp.stripe_freq,
        bla_stripe_tail: inp.stripe_tail_alpha,
        bla_trap: inp.trap,
        prec: orbit_prec,
        req_prec: inp.precision,
        iter: orbit_iter,
        ref_ms,
        series_ms,
        bla_ms,
        partial,
        coarse_stage: false,
        orbit_tail,
        spawn_orbit_id: inp.spawn_orbit_id,
        custom: reference_step_key(
            inp.custom.as_ref().map_or(0, |c| c.shader.picture),
            inp.masses.as_ref(),
        ),
        blinken: inp.blinken,
        // The reuse path sets this on the way out; every other caller of `finish_reference` built
        // the orbit from a fresh pick. `from_disk` likewise, by `recompute_worker`.
        reused: false,
        from_disk: false,
        spec_build: "",
        pick_centre_from_build: false,
        sa_from,
    }
}

/// Extend a cached reference (`inp.reuse`) to the current depth instead of rebuilding it from
/// scratch — the deep-dive win (the bignum orbit build dominates a deep frame). Returns `None`
/// (→ fresh build) when there's no reusable reference, it lacks the precision headroom for this
/// depth, or its point has drifted too far to remain a valid in-view reference. A COMPLETE (escaped)
/// orbit IS reusable — `extend_reference_orbit` returns it unchanged — which keeps the SAME reference
/// across rebuilds instead of re-picking a fresh one (at extreme depth, re-picking a different valid
/// reference every ~0.16 octave made the view "jump" on zoom, since the render isn't perfectly
/// invariant there). Perturbation is invariant to *which* valid in-view reference is used, so a
/// reused reference renders the same image as a fresh one — the drift gate keeps it valid.
pub(crate) fn try_reuse_reference(inp: &RecomputeInputs) -> Option<RecomputeResult> {
    try_reuse_within(inp, orbit_len_cap())
}

/// [`try_reuse_reference`] on a GPU whose buffer holds an orbit of `device_cap` (`orbit_len_cap`,
/// which is set once a process: a parameter here so a test can ask of another GPU).
fn try_reuse_within(inp: &RecomputeInputs, device_cap: u32) -> Option<RecomputeResult> {
    use fractadyne_core as fc;
    let reuse = inp.reuse.as_ref()?;
    if reuse.prefix.is_empty() {
        return None;
    }
    // Re-verify the point is still a good in-view reference at a usable precision (defense in
    // depth; the caller already gated on `!out_of_view`, but this snapshot could in principle
    // lag). ⭐The same test the disk lookup selects by — see `reuse_drift`.
    reuse_drift(inp, &reuse.point, reuse.prec)?;
    // §5.8: an escaped orbit the ask runs too many times past is refused, so a fresh pick replaces it
    // (off unless REUSE_MAX_WRAPS is set). The disk lookup applies the same `reuse_fit`.
    let wraps = crate::tunables::cost().reuse_max_wraps;
    if !reuse_fit(inp.gpu_iter, reuse.prefix.len() as u32, reuse.tail.escaped, wraps) {
        crate::diag::log_line(
            "ref",
            &format!(
                "reuse REFUSED [{}]: escaped orbit len={} against ask={} ({:.1} wraps, REUSE_MAX_WRAPS {wraps}) - a fresh pick replaces it",
                inp.origin,
                reuse.prefix.len(),
                inp.gpu_iter,
                inp.gpu_iter as f64 / reuse.prefix.len().max(1) as f64
            ),
        );
        return None;
    }
    let t = Instant::now();
    let (cx0, cy0) = if inp.julia {
        (
            fc::BigFloat::from_f64(inp.julia_c.0, reuse.prec),
            fc::BigFloat::from_f64(inp.julia_c.1, reuse.prec),
        )
    } else {
        (reuse.point[0].clone(), reuse.point[1].clone())
    };
    // Same caps as the fresh build (see `orbit_len_cap`): don't extend a reused orbit past this
    // build's length cap (LIVE freeze safety) or the GPU buffer. `inp.gpu_iter` (the render
    // budget) still flows to `finish_reference` below unchanged — only the stored length is bounded.
    let target = inp.gpu_iter.min(inp.orbit_len_cap).min(device_cap);
    // A period found for another view may not be exact enough for this one (a deeper view has
    // smaller pixels): then it is not the whole orbit here, and the true orbit continues from the
    // tail — which is the state at that step, so the extension is the fresh build's.
    let mut reuse_tail = reuse.tail.clone();
    if reuse_tail.period.is_some_and(|pp| !pp.valid_for(log2_view_span(inp))) {
        reuse_tail.period = None;
    }
    let (o, len, tail) = fc::extend_reference_orbit(
        &reuse.prefix,
        &reuse_tail,
        &cx0,
        &cy0,
        inp.formula,
        target,
        reuse.prec,
    );
    // ⭐Which of the three caps actually bound this extension, and whether it moved at all. Added
    // chasing the e72 deadlock (TODO.md), where the reactive rebuild returns EXACTLY the length it
    // already has while the ask climbs — the trace above reports the ask and the result but not
    // the target between them, which is the number that identifies the culprit.
    if crate::diag::trace_on("ref") {
        crate::diag::trace(
            "ref",
            format!(
                "reuse-extend [{}]: prefix={} → len={} (target {target} = min(gpu_iter {}, \
                 orbit_len_cap {}, device {})){}",
                inp.origin,
                reuse.prefix.len(),
                len,
                inp.gpu_iter,
                inp.orbit_len_cap,
                device_cap,
                if len <= reuse.prefix.len() as u32 { "  ⚠DID NOT GROW" } else { "" }
            ),
        );
    }
    let cut = cut_to_cap(o, tail, device_cap);
    let (o, tail, was_cut) = (cut.orbit, cut.tail, cut.was_cut);
    if was_cut {
        crate::diag::log_line(
            "ref",
            &format!(
                "reuse CUT [{}]: the cached orbit has {len} samples, this GPU's cap keeps {} - truncated, as a build here would be",
                inp.origin,
                o.len()
            ),
        );
    }
    let len = o.len() as u32;
    let ref_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut res = finish_reference(
        reuse.point.clone(),
        o,
        len,
        tail,
        reuse.prec,
        inp.gpu_iter,
        inp.do_sa,
        inp,
        ref_ms,
        None,
        // A reused orbit is never the masses' (their references are built afresh, `center_reference`).
        Vec::new(),
    );
    if was_cut {
        // The tail is the state at the orbit's old end, not at the cut: nothing may extend from it,
        // nor put this orbit on disk with it.
        res.orbit_tail = None;
    }
    res.reused = true;
    Some(res)
}

/// A reused orbit as the length cap leaves it ([`cut_to_cap`]).
struct CutOrbit {
    orbit: Vec<[f32; 4]>,
    tail: fractadyne_core::OrbitTail,
    was_cut: bool,
}

/// `orbit` cut to what a fresh build under `cap` would have stored: Z_0 to Z_cap, truncated, with no
/// period and no nucleus hints (they lie past its end). An orbit within the cap comes back as it was.
///
/// `extend_reference_orbit` never grows an orbit past its target but returns a longer one whole, and
/// a cached orbit can be longer than this run may hold: written before the cap was corrected, by a
/// run on a larger GPU, or under another `ORBIT_LEN_CAP` (a farm pins it so that every machine
/// truncates alike). ⛔The returned tail is good for `finish_reference` only: its state is the old end's.
fn cut_to_cap(mut orbit: Vec<[f32; 4]>, mut tail: fractadyne_core::OrbitTail, cap: u32) -> CutOrbit {
    let most = cap as usize + 1;
    let was_cut = orbit.len() > most;
    if was_cut {
        orbit.truncate(most);
        orbit.shrink_to_fit();
        tail.escaped = false;
        tail.period = None;
        tail.hints.clear();
    }
    CutOrbit { orbit, tail, was_cut }
}

#[cfg(test)]
#[path = "../../tests/unit/render/reference/cut_to_cap_tests.rs"]
mod cut_to_cap_tests;

/// Off-thread cold-start build with a PROGRESSIVE fast path. Picks the reference once, then — when
/// `progressive` and the full build is deep enough to be slow — sends a COARSE truncated orbit first
/// (so a real, if partial, image appears in ~1-2 s and panning has a frame to track), followed by
/// the FULL orbit for final detail, both from the SAME reference point so the refine doesn't shift.
/// A non-progressive call (a drift/dive refresh, which already draws real content) just sends the
/// single full build. The receiver installs each stage and keeps the channel open until this returns.
pub(crate) fn recompute_worker_staged(
    inp: RecomputeInputs,
    tx: std::sync::mpsc::Sender<RecomputeResult>,
    progressive: bool,
) {
    // Coarse-first only helps when the full orbit would run far past this cap; the render's own
    // `gpu_iter` is already below it at shallow depth (until ~1e17×), so this naturally no-ops for
    // normal views → a single full build.
    const COARSE_ITER: u32 = 16384;
    if progressive && COARSE_ITER < inp.gpu_iter && inp.custom.is_none() && inp.masses.is_none() {
        // ⭐A cold start at a location the on-disk cache holds is not cold: the full orbit is
        // there, and a coarse preview would only put a capped frame on screen for the instant
        // it takes to load. Same lookup as `recompute_worker`, and for the same reason it comes
        // before the pick. This is also how a restored session gets its deep view back.
        let key = orbit_key_for(&inp);
        let mut inp = inp;
        if let Some(reuse) = orbit_cache_lookup(&inp, key) {
            inp.reuse = Some(reuse);
            if let Some(mut res) = try_reuse_reference(&inp) {
                res.from_disk = true;
                offer_to_orbit_cache(&res, key, inp.origin);
                let _ = tx.send(res);
                return;
            }
            inp.reuse = None;
        }
        let rp = pick_reference(&inp, None).0;
        // Coarse stage skips series approximation: its `series_skip` is a bignum coefficient pass
        // that costs seconds at extreme depth (≈ as much as the whole reference), and this stage
        // exists only to put a fast, BLA-accelerated, iteration-capped preview on screen so panning
        // has a frame to track. SA travels with the FULL stage.
        let mut coarse = build_reference_from_point(rp.clone(), COARSE_ITER, false, &inp);
        // Report the FULL iteration budget so `needs_quality` doesn't re-fire every frame during the
        // refine (the full stage is pipelined via the kept channel, not that signal).
        coarse.iter = inp.gpu_iter;
        if !coarse.partial {
            let _ = tx.send(coarse); // escaped within the cap → already the complete reference
            return;
        }
        // Past the completeness check, so the flag never marks a coarse build that is actually
        // the final answer — only the truncated preview the receiver may decline to show.
        coarse.coarse_stage = true;
        if tx.send(coarse).is_err() {
            // Receiver dropped (view/formula changed) → abandon the full stage. The coarse preview
            // itself (~16384 iters) was cheap; the win is skipping the full build below.
            refwaste_log(inp.origin, "COARSE-DROPPED-full-skipped", 0.0);
            return; // receiver dropped (view/formula changed) → abandon the full stage
        }
        let full = build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, &inp);
        offer_to_orbit_cache(&full, key, inp.origin);
        let cost = full.ref_ms + full.series_ms + full.bla_ms;
        if tx.send(full).is_err() {
            // The full build finished, but by then nobody was listening: its whole cost was spent
            // on a reference that will never be displayed.
            refwaste_log(inp.origin, "DROPPED-full", cost);
            bl::emit(inp.julia as usize, bl::Kind::RefDropped, inp.blinken.0, inp.blinken.1, 0.0);
        }
    } else {
        let res = recompute_worker(inp);
        let cost = res.ref_ms + res.series_ms + res.bla_ms;
        if tx.send(res).is_err() {
            refwaste_log("shallow", "DROPPED", cost);
        }
    }
}

/// Reference-build waste accounting (see the `refwaste` trace category). One line per terminal
/// build outcome — `USED` / `SUPERSEDED` (installed vs discarded-stale) from the main thread,
/// `DROPPED` (receiver gone before the result could be sent) from the worker thread — each with the
/// build's CPU cost in ms, so a dive's log sums to useful-vs-wasted reference CPU. Pure diagnostics;
/// gated off unless `FRACTADYNE_TRACE=refwaste` (or `=1`).
pub(crate) fn refwaste_log(origin: &str, outcome: &str, cost_ms: f64) {
    if crate::diag::trace_on("refwaste") {
        crate::diag::trace("refwaste", format!("[{origin}] {outcome} cost={cost_ms:.0}ms"));
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/reference/series_radius_tests.rs"]
mod series_radius_tests;
