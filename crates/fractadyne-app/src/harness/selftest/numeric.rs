//! The self-test group `numeric` (`--selftest-filter numeric`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- numeric & render-path checks (local closures borrow self immutably) ----
    pub(super) fn group_numeric(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let render = |req: &fractadyne_gpu::ExportRequest| st_render_iter(device, queue, req);
        // (A) df32 perturbation vs an independent CPU f64 dwell @2e4× (f64 exact here).
        let mag = 2.0e4;
        let req = make(self, SX, SY, mag);
        if let Some(px) = render(&req) {
            let cx0 = fractadyne_core::to_f64(&fractadyne_core::parse_bf(SX).unwrap());
            let cy0 = fractadyne_core::to_f64(&fractadyne_core::parse_bf(SY).unwrap());
            let step = (3.0 / mag) / N as f64;
            let half = N as f64 / 2.0;
            let (mut n, mut big) = (0u64, 0u64);
            let mut k = 0usize;
            while k < (N as usize) * (N as usize) {
                let (i, j) = ((k % N as usize) as f64, (k / N as usize) as f64);
                let g = px[k * 4];
                if g >= 0.0 {
                    let cre = cx0 + ((i + 0.5) - half) * step;
                    let cim = cy0 + (half - (j + 0.5)) * step;
                    if let Some(cpu) = mandel_smooth_f64(cre, cim, req.max_iter) {
                        n += 1;
                        if (g - cpu).abs() > 1.0 {
                            big += 1;
                        }
                    }
                }
                k += 7;
            }
            let frac = if n == 0 { 1.0 } else { big as f64 / n as f64 };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Numeric",
                name: "df32 perturbation vs CPU f64 dwell".into(),
                params: format!("seahorse, 2e4×, {} iter, n={n}", req.max_iter),
                result: format!("{:.1}% agree within 1 iter", (1.0 - frac) * 100.0),
                threshold: "≥90% within 1 iter",
                pass: frac < 0.10,
            });
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Finiteness",
                name: "dwell finite (perturbation @2e4×)".into(),
                params: "all sampled pixels".into(),
                result: if finite(&px) { "all finite".into() } else { "NON-FINITE!".into() },
                threshold: "all finite",
                pass: finite(&px),
            });
        }

        // (B) floatexp vs df32 perturbation @1e10× — two representations, must agree.
        let mut a = make(self, SX, SY, 1.0e10);
        a.mode = 0;
        let mut b = a.clone();
        b.mode = 2;
        if let (Some(aa), Some(bb)) = (render(&a), render(&b)) {
            let (mean, frac) = compare(&aa, &bb);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Numeric",
                name: "floatexp vs df32 perturbation".into(),
                params: "seahorse, 1e10×".into(),
                result: format!("mean Δ={mean:.4} iter, >2iter {:.3}%", frac * 100.0),
                threshold: "mean<0.5, <2% differ",
                pass: mean < 0.5 && frac < 0.02,
            });
        }

        // (C) Independent bignum oracle across a DEPTH BATTERY — integer escape n, exact
        // on every non-boundary sample, testing whichever render mode the depth selector
        // actually uses (df32 perturbation through 9.3e27×, floatexp at ≥1.3e28×). This is
        // the only check that gives *independent* deep-zoom correctness (not internal
        // consistency). Full-precision deep coordinates use a 38-digit minibrot nucleus.
        const NX: &str = "-0.74364388703715887077806454349323251348";
        const NY: &str = "0.131825904205312292821097354874199108694";
        // ⚠MEASURED: at these depths the nucleus above fills the frame with the minibrot's
        // INTERIOR — at 9.3e27× all 48400 pixels reach max_iter without escaping. The oracle
        // still agrees there, but only on "never escapes"; it never compares an escape COUNT,
        // and a dwell comparison on that view has no pixels to average (n = 0). The crossover
        // three entries added below therefore use a structure-rich center — validation corpus location
        // 07, 43 digits, which at the same depth escapes on every pixel (maxiter = 0) and
        // takes ~986k rebases, so the oracle checks real dwell values (CRX/CRY, defined with
        // SX/SY at the top).
        let battery: &[(&str, &str, &str, f64)] = &[
            ("1e6x", SX, SY, 1.0e6),
            ("1e12x", SX, SY, 1.0e12),
            ("1e16x", NX, NY, 1.0e16),
            ("1e24x", NX, NY, 1.0e24),
            // The df32→floatexp crossover sits at 1e28×, and this battery used to step
            // 1e24 → 1e30, straight over it: nothing pinned mode 0 near its own ceiling,
            // where its δ limbs are most stressed, and nothing pinned mode 2 just after it
            // takes over. Both sides of the switch now carry an independent oracle, so a
            // regression in either representation — or in where the selector draws the line
            // — fails here rather than surviving to a user's zoom through the boundary.
            // These two are pre-scaled by 3/4 (see the note on `make`) so they land where
            // the labels say: 9.3e27× is the deepest mode 0 the selector will hand out.
            ("1.3e26x", CRX, CRY, 1.0e26),
            ("9.3e27x (mode 0 ceiling)", CRX, CRY, 7.0e27),
            ("1.3e28x (mode 2 floor)", CRX, CRY, 1.0e28),
            ("1e30x", NX, NY, 1.0e30),
        ];
        for (label, cx, cy, mag) in battery {
            let req = make(self, cx, cy, *mag); // mode chosen by the real depth selector
            if let Some(px) = render(&req) {
                let (checked, agree, boundary, mism) = oracle(cx, cy, *mag, req.max_iter, &px);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Bignum oracle",
                    name: format!("naive bignum dwell vs GPU @{label}"),
                    params: format!("mode {}, {} iter, {checked} samples", req.mode, req.max_iter),
                    result: format!("{agree} agree, {boundary} boundary, {mism} mismatch"),
                    threshold: "0 hard mismatches",
                    pass: mism == 0 && checked > 0,
                });
            } else {
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Bignum oracle",
                    name: format!("naive bignum dwell vs GPU @{label}"),
                    params: "render".into(),
                    result: "render failed".into(),
                    threshold: "0 hard mismatches",
                    pass: false,
                });
            }
        }

        // (C2) floatexp vs df32 AT THE TOP OF MODE 0's RANGE. Check (B) already compares the
        // two representations, but at 1e10× — eighteen decades below the ~1e28× crossover, so
        // it exercises df32 where nothing is close to a limit. This runs the same comparison
        // at 9.3e27×, the deepest point the depth selector still hands to mode 0, where δ is
        // ~1e-31 and the df32 limbs carry the least headroom they ever do. Mode 2 is the
        // reference: it is independently oracle-pinned at 1.3e28× and 1e30× just above.
        //
        // ⚠This does NOT validate df32's lo limbs on NVIDIA, where the error-free transforms
        // are compiler-folded and mode 0 is effectively f32 (see topic-gpu-arithmetic). It
        // validates the mode as shipped on this machine, which is the thing a user renders.
        {
            let mut a = make(self, CRX, CRY, 7.0e27); // 3/4-scaled → 9.3e27× actual
            let selector_mode = a.mode;
            a.mode = 0;
            let mut b = a.clone();
            b.mode = 2;
            // ⚠THE MEAN BOUND IS CROSS-GPU AWARE, and the reason matters more than the number.
            // On the blessed card this comparison is DEGENERATE: NVIDIA's shader compiler folds
            // mode 0's error-free transforms, so mode 0 is effectively f32 and the two paths
            // agree EXACTLY (measured mean Δ 0.0000). That agreement is not evidence of accuracy
            // — it is two similarly-degraded paths converging, and calibrating a tight bound on
            // it was calibrating on the degenerate case.
            //
            // On AMD (RX 6800 XT, which PRESERVES the transforms — `--gputest` shows df_add at
            // 3.35e-15) the two representations genuinely diverge at the extreme end of mode 0's
            // range: measured mean Δ 0.6564, 0.610% of pixels differing by >2 iterations. That is
            // precision, not a defect, and the independent arbiter says so — the bignum oracle
            // PASSES for BOTH modes at these exact depths (20 agree / 5 boundary / 0 mismatch at
            // 9.3e27× mode 0 and at 1.3e28× mode 2), and its per-sample tolerance is
            // |Δsmooth| < 0.75, which 0.66 sits inside.
            //
            // So the strict bound stays on the card it was calibrated on, exactly as the goldens
            // and bench-matrix already do. The >2-iteration FRACTION does NOT loosen: that is the
            // "no pixel is grossly wrong" gate and it held at 0.61% against a 2% allowance.
            // ⚠The real discriminator is EFT PRESERVATION, not vendor identity — an absent
            // BLESSED-GPU.txt therefore means STRICT, so a missing file can never silently
            // loosen a gate (the same safe direction the golden comparison takes).
            // (Since 2026-11-02 the renderer drops the add residuals on every card — WGSL
            // `EFT_ADD_RESIDUALS`, TODO PR-C2 — so the AMD measurements above describe the
            // builds before it; the cross-GPU bound stays for whatever else a card does.)
            let cross_gpu = std::fs::read_to_string(
                anchored("validation/golden").join("BLESSED-GPU.txt"),
            )
            .ok()
            .map(|g| g.trim().to_string())
            .is_some_and(|g| g != self.gpu_name.trim());
            let mean_cap = if cross_gpu { 1.0 } else { 0.5 };
            if let (Some(aa), Some(bb)) = (render(&a), render(&b)) {
                let (mean, frac) = compare(&aa, &bb);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Numeric",
                    name: "floatexp vs df32 at the df32 ceiling".into(),
                    params: format!(
                        "corpus loc 07, 9.3e27×, selector chose mode {selector_mode}{}",
                        if cross_gpu { " (cross-GPU: mean bound 1.0)" } else { "" }
                    ),
                    result: format!("mean Δ={mean:.4} iter, >2iter {:.3}%", frac * 100.0),
                    threshold: if cross_gpu {
                        "selector picks mode 0, mean<1.0 (cross-GPU), <2% differ"
                    } else {
                        "selector picks mode 0, mean<0.5, <2% differ"
                    },
                    pass: selector_mode == 0 && mean < mean_cap && frac < 0.02,
                });
            }
        }

        // (C3) Pin the crossover itself. The two checks above are only meaningful if the
        // selector still routes 9.3e27× to df32 and has switched to floatexp by 1.3e28×;
        // if the threshold ever moves, they would silently start comparing mode 2 to mode 2
        // (vacuously identical) and the oracle entries would stop covering both sides.
        {
            // Report the ACTUAL magnifications, not the 3/4-scaled arguments — reading a
            // nominal "7e27" in a crossover check is what made this land on the wrong side
            // of the switch the first time.
            let magof = |m: f64| -> f64 {
                let mut v = Viewport::new(N as f64, N as f64);
                v.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * m));
                v.magnification()
            };
            let below = make(self, CRX, CRY, 7.0e27).mode; // → 9.3e27×
            let above = make(self, CRX, CRY, 1.0e28).mode; // → 1.3e28×
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Numeric",
                name: "df32→floatexp crossover brackets ~1e28×".into(),
                params: format!(
                    "{:.2e}× vs {:.2e}×, threshold {:.0e}×",
                    magof(7.0e27),
                    magof(1.0e28),
                    crate::PERT_FE_THRESHOLD
                ),
                result: format!("mode {below} below, mode {above} above"),
                threshold: "0 below, 2 above",
                pass: below == 0 && above == 2,
            });
        }

        // (D3) Series approximation — at deep zoom (mode 2) the order-3 polynomial seed
        // must (a) actually engage (skip > 0) and (b) reproduce the full-iteration render.
        // Compare an SA-on render to the same view with the skip forced to 0. BLA is forced
        // OFF for the request build: since the SA⊂BLA gate, SA is only computed when no BLA
        // tree is built — this exercises the SA path exactly where it still runs (BLA off /
        // unavailable), rather than passing vacuously with skip 0.
        {
            let (saved_bla, saved_sa) = (self.render_cfg.use_bla, self.render_cfg.series_approx);
            let saved_method = self.coloring.color_method;
            self.render_cfg.use_bla = false;
            self.render_cfg.series_approx = true;
            // A blocking coloring method (stripe/TIA/trap/decomposition) gates SA off; the session
            // may have loaded one, so pin Smooth for the SA build (as the Multibrot SA checks do).
            self.coloring.color_method = crate::ColorMethod::Smooth;
            let on = make(self, NX, NY, 1.0e30);
            self.render_cfg.use_bla = saved_bla;
            self.render_cfg.series_approx = saved_sa;
            self.coloring.color_method = saved_method;
            let mut off = on.clone();
            off.sa_skip = 0;
            let skip = on.sa_skip;
            match (render(&on), render(&off)) {
                (Some(a), Some(b)) if skip > 0 => {
                    // Smooth-region max |Δ| (skip boundary/interior sentinels).
                    let mut maxd = 0.0f64;
                    for i in 0..(a.len() / 4) {
                        let (ra, rb) = (a[i * 4], b[i * 4]);
                        if ra >= 0.0 && rb >= 0.0 {
                            maxd = maxd.max((ra - rb).abs() as f64);
                        }
                    }
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Series approximation",
                        name: "SA seed vs full iteration @1e30×".into(),
                        params: format!("Mandelbrot, 1e30×, skip {skip} of {} iter", on.max_iter),
                        result: format!("max Δ {maxd:.4} smooth iter"),
                        threshold: "skip>0 and max Δ < 0.05",
                        pass: maxd < 0.05,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Series approximation",
                    name: "SA seed vs full iteration @1e30×".into(),
                    params: "Mandelbrot, 1e30×".into(),
                    result: if skip == 0 { "SA did not engage (skip=0)".into() } else { "render failed".into() },
                    threshold: "skip>0 and max Δ < 0.05",
                    pass: false,
                }),
            }
        }

        // (D3g) The SA⊂BLA gate — when a BLA tree is built for a floatexp Mandelbrot view,
        // the request must carry NO series seed (SA's bignum coefficient pass is the dominant
        // deep build cost, ~9.4 s at 1e1105×, for a skip BLA already provides) and an engaged
        // BLA. Guards against silently re-paying the SA build wherever BLA is active.
        {
            let (saved_bla, saved_sa) = (self.render_cfg.use_bla, self.render_cfg.series_approx);
            self.render_cfg.use_bla = true;
            self.render_cfg.series_approx = true;
            let req = make(self, NX, NY, 1.0e30);
            self.render_cfg.use_bla = saved_bla;
            self.render_cfg.series_approx = saved_sa;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Series approximation",
                name: "SA gated off when BLA active @1e30×".into(),
                params: format!("Mandelbrot mode {}, SA toggle on, BLA on", req.mode),
                result: format!("sa_skip {}, bla_on {}", req.sa_skip, req.bla_on),
                threshold: "sa_skip == 0 and bla_on == 1",
                pass: req.sa_skip == 0 && req.bla_on == 1,
            });
        }

        // (D3b) Series approximation on the df32 path (mode 0) — same engage + fidelity
        // check at a depth the depth-selector renders with mode 0 (< 1e28×). The seed is
        // computed in floatexp then collapsed to the absolute df32 δ this path carries.
        {
            let (saved_sa, saved_method) = (self.render_cfg.series_approx, self.coloring.color_method);
            self.render_cfg.series_approx = true;
            // A blocking coloring method (stripe/TIA/trap/decomposition) gates SA off; pin Smooth.
            self.coloring.color_method = crate::ColorMethod::Smooth;
            let on = make(self, NX, NY, 1.0e20);
            self.render_cfg.series_approx = saved_sa;
            self.coloring.color_method = saved_method;
            let mut off = on.clone();
            off.sa_skip = 0;
            let (skip, mode) = (on.sa_skip, on.mode);
            match (render(&on), render(&off)) {
                (Some(a), Some(b)) if skip > 0 && mode == 0 => {
                    let mut maxd = 0.0f64;
                    for i in 0..(a.len() / 4) {
                        let (ra, rb) = (a[i * 4], b[i * 4]);
                        if ra >= 0.0 && rb >= 0.0 {
                            maxd = maxd.max((ra - rb).abs() as f64);
                        }
                    }
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Series approximation",
                        name: "SA seed vs full iteration @1e20× (mode 0)".into(),
                        params: format!("Mandelbrot, 1e20×, mode {mode}, skip {skip} of {} iter", on.max_iter),
                        result: format!("max Δ {maxd:.4} smooth iter"),
                        threshold: "mode 0, skip>0, max Δ < 0.05",
                        pass: maxd < 0.05,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Series approximation",
                    name: "SA seed vs full iteration @1e20× (mode 0)".into(),
                    params: format!("Mandelbrot, 1e20×, mode {mode}"),
                    result: if skip == 0 { "SA did not engage (skip=0)".into() } else { "render failed / wrong mode".into() },
                    threshold: "mode 0, skip>0, max Δ < 0.05",
                    pass: false,
                }),
            }
        }

        // (D2) Reference independence — a correct perturbation render is invariant to the
        // chosen valid reference. Render with 3 distinct in-view references (the auto
        // `best_reference` plus two offset points), take the per-pixel majority dwell as
        // oracle-free truth, and assert the *auto* reference dissents from consensus on a
        // tiny, localized fraction (dissenters are exactly the glitched pixels). The
        // offset references are deliberately allowed to be poorer — they just provide
        // independent votes.
        {
            let mag = 1.0e8;
            let base = make(self, SX, SY, mag); // mode 0, best_reference
            let prec = fractadyne_core::precision_for_magnification(mag);
            let cxb = fractadyne_core::parse_bf(SX).unwrap();
            let cyb = fractadyne_core::parse_bf(SY).unwrap();
            // Actual complex span (shallow here): span_mantissa × 2^delta_exp.
            let span = base.span_mantissa.x * 2f64.powi(base.delta_exp);
            let span_fe = fractadyne_core::FloatExp::from_f64(span);
            let with_ref = |ox: f64, oy: f64| -> fractadyne_gpu::ExportRequest {
                let ref_pt = [
                    fractadyne_core::add_f64(&cxb, ox, prec),
                    fractadyne_core::add_f64(&cyb, oy, prec),
                ];
                let (orbit, len, rp, _) = self.compute_reference(
                    &[cxb.clone(), cyb.clone()], (span_fe, span_fe), base.max_iter, prec, false, Some(ref_pt),
                );
                let dx = fractadyne_core::ref_offset_mantissa(&cxb, &rp[0], base.delta_exp, prec);
                let dy = fractadyne_core::ref_offset_mantissa(&cyb, &rp[1], base.delta_exp, prec);
                let mut r = base.clone();
                r.orbit = orbit;
                r.orbit_len = len;
                r.ref_offset = fractadyne_gpu::RefOffset::from_df32(dx, dy);
                r
            };
            let altb = with_ref(0.25 * span, 0.20 * span);
            let altc = with_ref(-0.22 * span, -0.18 * span);
            if let (Some(pa), Some(pb), Some(pc)) =
                (render(&base), render(&altb), render(&altc))
            {
                let nn = N as usize;
                let eq = |x: f32, y: f32| ((x < 0.0) == (y < 0.0)) && (x < 0.0 || (x - y).abs() < 0.5);
                // Skip boundary pixels (dwell ill-conditioned there — a sub-ULP reference
                // difference legitimately flips n); count only smooth-region disagreement.
                let steep = |i: usize, j: usize| -> bool {
                    let g = pa[(j * nn + i) * 4];
                    for (di, dj) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                        let (ni, nj) = (i as isize + di, j as isize + dj);
                        if ni >= 0 && nj >= 0 && (ni as usize) < nn && (nj as usize) < nn {
                            let gn = pa[(nj as usize * nn + ni as usize) * 4];
                            if (g < 0.0) != (gn < 0.0) || (g >= 0.0 && gn >= 0.0 && (g - gn).abs() > 2.0) {
                                return true;
                            }
                        }
                    }
                    false
                };
                let (mut smooth, mut auto_dissent, mut no_majority) = (0u64, 0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (a, b, c) = (pa[k * 4], pb[k * 4], pc[k * 4]);
                        let (ab, ac, bc) = (eq(a, b), eq(a, c), eq(b, c));
                        smooth += 1;
                        if ab || ac {
                            // auto in the majority — clean
                        } else if bc {
                            auto_dissent += 1;
                        } else {
                            no_majority += 1;
                        }
                    }
                }
                let frac = (auto_dissent + no_majority) as f64 / smooth.max(1) as f64;
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Glitch",
                    name: "reference independence (3-ref majority)".into(),
                    params: "seahorse, 1e8×, auto vs 2 offset refs (smooth region)".into(),
                    result: format!(
                        "{} smooth px: auto dissent {auto_dissent}, no-majority {no_majority} ({:.4}%)",
                        smooth, frac * 100.0
                    ),
                    threshold: "<0.2% of smooth pixels",
                    pass: frac < 0.002,
                });
            }

            // (D2b) GPU glitch DETECTION (Pauldelbrot, `glitch_on`). A far-offset reference
            // makes pixels satisfy |z|² < tol²·|Z|² → flagged with the -2 sentinel; the auto
            // reference flags far fewer. Detection responding to reference quality is the
            // prerequisite for multi-reference correction (phase 2 GPU port).
            let mut g_auto = base.clone();
            g_auto.glitch_on = 1;
            let mut g_bad = with_ref(0.45 * span, 0.35 * span);
            g_bad.glitch_on = 1;
            if let (Some(pa), Some(pb)) = (render(&g_auto), render(&g_bad)) {
                let flagged = |px: &[f32]| px.iter().step_by(4).filter(|&&r| r < -1.5).count();
                let (auto_gl, bad_gl) = (flagged(&pa), flagged(&pb));
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Glitch",
                    name: "glitch detection responds to reference quality".into(),
                    params: "seahorse, 1e8×, auto vs far-offset reference".into(),
                    result: format!("auto-ref flagged {auto_gl}, far-ref flagged {bad_gl}"),
                    threshold: "detection fires (>0) and far-offset flags ≥ auto",
                    pass: auto_gl > 0 && bad_gl >= auto_gl,
                });
            }

            // (D2b2) Glitch detection SURVIVES CHUNKING (beta.124). The corrector's base pass
            // runs `glitch_on = 1` through `render_iter_tiled`, which since beta.124 splits
            // each tile's iterate into wall-priced iteration windows — so a glitched pixel
            // now settles as `ST_GLITCHED` mid-progression, is passed through every later
            // window, and is turned back into the -2 sentinel by `fs_resolve`. Compared
            // against the trusted single-dispatch `render_iter` on the SAME far-offset
            // reference, which flags plenty of pixels: bit-identity alone could pass
            // vacuously if detection silently stopped firing in BOTH, so the flagged count
            // is asserted non-zero too.
            {
                let mut g = with_ref(0.45 * span, 0.35 * span);
                g.glitch_on = 1;
                let tiled = fractadyne_gpu::render_iter_tiled(device, queue, &g, 2_000_000_000, None, None, None)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled"))
                    .ok();
                if let (Some(single), Some(t)) = (render(&g), &tiled) {
                    let flagged = |px: &[f32]| px.iter().step_by(4).filter(|&&r| r < -1.5).count();
                    let (gs, gt) = (flagged(&single), flagged(&t.pixels));
                    let diffs = single
                        .iter()
                        .zip(&t.pixels)
                        .filter(|(a, b)| a.to_bits() != b.to_bits())
                        .count();
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Glitch",
                        name: "chunked glitch detection is bit-identical".into(),
                        params: "seahorse, 1e8×, far-offset ref, tiled+chunked vs single".into(),
                        result: format!("{diffs} texels differ; flagged single {gs}, chunked {gt}"),
                        threshold: "0 texels differ, and detection actually fired (>0)",
                        pass: diffs == 0 && gs > 0 && gt == gs,
                    });
                }
            }

            // (D2b3) The scattered-GATHER pass is BIT-IDENTICAL to the full-frame pass.
            // This is the check the whole gather idea rests on: `fs_iterate_gather` renders a
            // tiny texture whose texel i takes its pixel coordinate from a list instead of from
            // the rasterizer, and shares the iteration kernel (`iterate_at`) verbatim with
            // `fs_iterate`. If that were even one ULP off, glitch correction would silently
            // start adopting different pixels than the renderer it is correcting. The sample is
            // deliberately SCATTERED (a coprime stride walks the whole frame, plus all four
            // corners and the last pixel) because a contiguous one would not exercise the
            // indirection at all, and the run asserts that the sample actually spans the
            // outcome classes — a comparison over 500 identical interior pixels would pass
            // vacuously. Repeated with a work budget small enough to force ~32 batches, which
            // is what exercises the batch loop's last-row padding and its scatter back.
            {
                let mut g = with_ref(0.45 * span, 0.35 * span);
                g.glitch_on = 1;
                let full = fractadyne_gpu::render_iter_tiled(device, queue, &g, 2_000_000_000, None, None, None)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled"))
                    .ok();
                let nn = N as usize;
                let npx = nn * nn;
                let mut idx: Vec<usize> = vec![0, nn - 1, npx - nn, npx - 1];
                idx.extend((0..500).map(|k: usize| (k * 7919) % npx));
                let coords: Vec<[u32; 2]> =
                    idx.iter().map(|&i| [(i % nn) as u32, (i / nn) as u32]).collect();
                let gather = |budget| {
                    fractadyne_gpu::render_iter_gather(device, queue, &g, &coords, budget, None)
                        .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_gather"))
                        .ok()
                };
                if let (Some(f), Some(one), Some(many)) = (&full, gather(2_000_000_000), gather(1)) {
                    let diff = |g: &fractadyne_gpu::GatherResult| {
                        idx.iter().enumerate().filter(|(k, &i)| {
                            (0..4).any(|c| {
                                f.pixels[i * 4 + c].to_bits() != g.pixels[k * 4 + c].to_bits()
                            })
                        }).count()
                    };
                    let (d1, dn) = (diff(&one), diff(&many));
                    let class = |p: f32| if p < -1.5 { 0 } else if p < 0.0 { 1 } else { 2 };
                    let mut seen = [0usize; 3];
                    for &i in &idx {
                        seen[class(f.pixels[i * 4])] += 1;
                    }
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Glitch",
                        name: "scattered-gather iterate is bit-identical".into(),
                        params: format!(
                            "seahorse, 1e8×, far-offset ref, {} scattered px, 1 batch vs {} batches",
                            idx.len(),
                            idx.len().div_ceil(16),
                        ),
                        result: format!(
                            "{d1} differ (1 batch), {dn} differ (batched); sample: {} glitched, {} interior, {} escaped",
                            seen[0], seen[1], seen[2]
                        ),
                        threshold: "0 texels differ either way, and the sample spans glitched + escaped",
                        pass: d1 == 0 && dn == 0 && seen[0] > 0 && seen[2] > 0,
                    });
                }
            }

            // (D2c) End-to-end multi-reference CORRECTION. Starting from the auto reference
            // (which flags a few glitches here), the corrector drops in extra references and
            // must resolve every flagged pixel — residual glitches → 0.
            {
                let mut vp = Viewport::new(N as f64, N as f64);
                vp.center_x = fractadyne_core::parse_bf(SX).unwrap();
                vp.center_y = fractadyne_core::parse_bf(SY).unwrap();
                vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
                vp.precision = fractadyne_core::precision_for_magnification(mag);
                if let Some(ci) = self.render_corrected_iter(
                    device, queue, &vp, false, N, N, 40, None,
                    crate::render::CorrectionBudget::UNBOUNDED,
                ) {
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Glitch",
                        name: "multi-reference correction resolves glitches".into(),
                        params: "seahorse, 1e8×, auto seed + correction".into(),
                        result: format!("{} references, {} residual glitches", ci.refs_used, ci.residual),
                        threshold: "0 residual glitches",
                        pass: ci.residual == 0,
                    });

                    // (D2e) The correction CUT is deterministic. The old wall-clock deadline
                    // cut the loop wherever machine load happened to put it — two runs of the
                    // same binary at e4000 differed by 3–101 bytes. Bounded in WORK, the same
                    // request must cut at the same pass every run: size the CPU budget to admit
                    // the front build plus exactly one correction pass, run twice, and require
                    // bit-identical buffers AND that the budget actually bound (fewer refs than
                    // the unbounded run above — a cut that never engages proves nothing).
                    let ask = self.export_eff_iter(&vp, false);
                    let price = crate::render::glitch_build_price(ask, vp.precision);
                    let bounded = crate::render::CorrectionBudget {
                        cpu_bits2: price.saturating_mul(5) / 2,
                        gpu_steps: u64::MAX,
                    };
                    let a = self.render_corrected_iter(
                        device, queue, &vp, false, N, N, 40, None, bounded,
                    );
                    let b = self.render_corrected_iter(
                        device, queue, &vp, false, N, N, 40, None, bounded,
                    );
                    let (pass, result) = match (&a, &b) {
                        (Some(x), Some(y)) => {
                            let identical = x.pixels.len() == y.pixels.len()
                                && x.pixels
                                    .iter()
                                    .zip(&y.pixels)
                                    .all(|(p, q)| p.to_bits() == q.to_bits());
                            let bound = x.refs_used < ci.refs_used;
                            (
                                identical && x.refs_used == y.refs_used && bound,
                                format!(
                                    "run A {} refs, run B {} refs, identical {identical}, bound engaged {bound} (unbounded used {})",
                                    x.refs_used, y.refs_used, ci.refs_used
                                ),
                            )
                        }
                        _ => (false, "a bounded run returned None".into()),
                    };
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Glitch",
                        name: "work-boxed correction cuts deterministically".into(),
                        params: "seahorse, 1e8×, CPU budget = front + 1 pass, run twice".into(),
                        result,
                        threshold: "bit-identical buffers, same refs, budget engaged",
                        pass,
                    });
                }

                // (D2d) Corrected → colored export. The merged buffer colors into a finite,
                // structured image (both interior and exterior present), and matches a normal
                // export on the smooth region (correction only touches the rare glitched px).
                // Pin Smooth so this check is session-independent (a blocking coloring method left
                // by the session — e.g. stripe — otherwise makes a render return None and the
                // whole check silently skip, dropping the total check count).
                let d2d_method = self.coloring.color_method;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                if let (Some(cor), Some(plain)) = (
                    self.render_export_corrected(
                        device, queue, &vp, false, N, N, None,
                        crate::render::CorrectionBudget::UNBOUNDED,
                    ),
                    render(&make(self, SX, SY, mag)),
                ) {
                    let n = (N * N) as usize;
                    let finite = cor.pixels.iter().all(|v| v.is_finite());
                    // `plain` is the raw iteration buffer (r<0 = interior); the corrected image
                    // is colored RGBA. Compare structure: both should have interior + exterior.
                    let cor_dark = (0..n).any(|i| cor.pixels[i * 4] < 0.05);
                    let cor_bright = (0..n).any(|i| cor.pixels[i * 4] > 0.2);
                    let interior_plain = (0..n).filter(|&i| plain[i * 4] < 0.0).count();
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Glitch",
                        name: "corrected buffer colors to a valid image".into(),
                        params: "seahorse, 1e8×, render_export_corrected".into(),
                        result: format!(
                            "finite {finite}, dark {cor_dark}, bright {cor_bright}, plain interior px {interior_plain}"
                        ),
                        threshold: "finite + structured (interior & exterior)",
                        pass: finite && cor_dark && cor_bright,
                    });
                }
                self.coloring.color_method = d2d_method;
            }
        }

        // (E) Real-axis symmetry + interior/exterior presence + finiteness @home.
        let req = make(self, "-0.5", "0.0", 1.0);
        if let Some(px) = render(&req) {
            let w = N as usize;
            let (mut sum, mut n) = (0.0f64, 0u64);
            for y in 0..(N as usize / 2) {
                for x in 0..w {
                    let (t, bm) = (px[(y * w + x) * 4], px[((N as usize - 1 - y) * w + x) * 4]);
                    if t >= 0.0 && bm >= 0.0 {
                        sum += (t - bm).abs() as f64;
                        n += 1;
                    }
                }
            }
            let mean = if n == 0 { f64::INFINITY } else { sum / n as f64 };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Invariant",
                name: "real-axis mirror symmetry".into(),
                params: "home view (-0.5, 0)".into(),
                result: format!("mean Δ={mean:.5} iter"),
                threshold: "mean<0.05",
                pass: mean < 0.05,
            });
            let interior = px.iter().step_by(4).any(|&r| r < 0.0);
            let exterior = px.iter().step_by(4).any(|&r| r >= 0.0);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Invariant",
                name: "home has interior + exterior".into(),
                params: "home view".into(),
                result: format!("interior={interior}, exterior={exterior}"),
                threshold: "both present",
                pass: interior && exterior,
            });
        }
    }
}
