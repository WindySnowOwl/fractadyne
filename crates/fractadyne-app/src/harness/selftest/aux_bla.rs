//! The self-test group `aux-bla` (`--selftest-filter aux-bla`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- aux⇄BLA fold (Phase 2): aux coloring must match with BLA skipping on vs off ----
    // The Phase-2 shader folds each skipped run's aux aggregate. render_iter forces aux off, so
    // compare the COLORED render (render_export) with BLA on vs off for the BLA-folded methods —
    // point orbit-trap (default min-|z| aggregate), triangle-inequality (cmag/power), and stripe
    // average (Σ stripe terms). They must agree except at the rare BLA escape-boundary pixels the
    // smooth BLA test tolerates. Stripe is tested at a NON-DEFAULT frequency so the BLA aggregate
    // must have been built with the live frequency (not the old hardcoded 1.0) to match.
    pub(super) fn group_aux_bla(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth; // Smooth so the BLA tree builds
        self.coloring.use_custom_palette = false;
        let saved_stripe_freq = self.coloring.stripe_freq;
        let saved_trap_type = self.coloring.trap_type;
        let saved_tail = (self.coloring.trap_tail, self.coloring.trap_tail_len);
        let saved_outline = (self.coloring.trap_outline.clone(), self.coloring.trap_outline_gpu.clone(), self.coloring.trap_outline_name.clone());
        self.coloring.set_outline(Some(selftest_outline()), "self-test".into());
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 5000;
        self.render_cfg.series_approx = false; // isolate BLA
        self.render_cfg.use_bla = true;
        let nn = N as usize;
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(SX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(SY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
        vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
        let prog = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let rex = |req: &fractadyne_gpu::ExportRequest| {
            match fractadyne_gpu::render_export(device, queue, req, &prog, &cancel) {
                Ok(r) => Some(r.pixels),
                Err(e) => {
                    crate::harness::selftest::gpu_error(&e, "render_export");
                    None
                }
            }
        };
        // Each case sets the live aux params BEFORE building the request, so the BLA aggregate is
        // baked for exactly the method / trap-type / frequency the render then reads (all three
        // trap types exercised; stripe at a non-default 5.0). Rebuilt per case for that reason.
        use crate::{ColorMethod as M, TrapPlace as P, TrapType as T};
        // The placed traps (F4): the aggregates must measure from the moved, turned or sized
        // trap as the frame's `trap_dist` does, or BLA and every iteration part. Each placed case
        // must also MOVE the picture (the same frame with the trap unmoved, BLA off): a placement
        // that never reached the GPU would pass the fold check on an unplaced picture. ⚠This view
        // is 3 or 4 colors for every trap (each orbit's nearest approach comes while it still
        // shadows the reference), so these compare the two at that approach only; `trap-place`
        // judges a picture with structure.
        let at = P::DEFAULT;
        for (m, tt, freq, place, label, tail) in [
            (M::OrbitTrap, T::Point, 1.0f32, at, "orbit-trap-point"),
            (M::OrbitTrap, T::Cross, 1.0, at, "orbit-trap-cross"),
            (M::OrbitTrap, T::Circle, 1.0, at, "orbit-trap-circle"),
            (M::OrbitTrap, T::Point, 1.0, P { center: [0.3, -0.2], ..at }, "orbit-trap-point-placed"),
            (M::OrbitTrap, T::Cross, 1.0, P { center: [-0.2, 0.15], rotation: 35.0, ..at }, "orbit-trap-cross-placed"),
            (M::OrbitTrap, T::Circle, 1.0, P { center: [0.1, 0.4], size: 0.3, ..at }, "orbit-trap-circle-placed"),
            // The shapes of F4 part 3: the shader's `trap_extra_dist` against core's `unit_dist`,
            // which the aggregates fold.
            (M::OrbitTrap, T::Line, 1.0, at, "orbit-trap-line"),
            (M::OrbitTrap, T::Square, 1.0, at, "orbit-trap-square"),
            (M::OrbitTrap, T::Hexagon, 1.0, at, "orbit-trap-hexagon"),
            (M::OrbitTrap, T::Star, 1.0, at, "orbit-trap-star"),
            (M::OrbitTrap, T::Sine, 1.0, at, "orbit-trap-sine"),
            (M::OrbitTrap, T::Sine, 1.0, P { phase: 75.0, ..at }, "orbit-trap-sine-phased"),
            (M::OrbitTrap, T::SCurve, 1.0, at, "orbit-trap-s-curve"),
            // The waves (user 2026-11-25), in pipelines of their own (`TRAP_WAVES`): the shader's
            // `trap_sinc` and `trap_square_wave` against core's, the square wave's count and phase
            // through the uniform.
            (M::OrbitTrap, T::Sinc, 1.0, at, "orbit-trap-sinc"),
            (M::OrbitTrap, T::SquareWave, 1.0, at, "orbit-trap-square-wave"),
            (M::OrbitTrap, T::SquareWave, 1.0, P { harmonics: 12, phase: 40.0, ..at }, "orbit-trap-square-wave-12-phased"),
            // The sine wave with four harmonics overlaid (the waves' pipelines), shifted.
            (M::OrbitTrap, T::Sine, 1.0, P { sine_harmonics: 4, phase: 30.0, ..at }, "orbit-trap-sine-4-overlaid"),
            // The vibrating ring (coloring plan §12): the shader's `trap_ring_wave` against core's
            // `ring_wave`, its lobes and amplitude through the uniform (`trap_wave`), the standing
            // wave's phase, and a running one's phase folded into its turn.
            (M::OrbitTrap, T::RingWave, 1.0, at, "orbit-trap-ring-wave"),
            (
                M::OrbitTrap,
                T::RingWave,
                1.0,
                P {
                    phase: 60.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        lobes: 9,
                        amplitude: 0.5,
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-ring-wave-9-phased",
            ),
            (
                M::OrbitTrap,
                T::RingWave,
                1.0,
                P {
                    phase: 45.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        wave: fractadyne_core::coloring::RingWave::Running,
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-ring-wave-running",
            ),
            // The ripples (coloring plan §12): `trap_ripples` against core's `ripples`, their rings
            // through the count and their last ring through the uniform, moved out by the phase.
            (M::OrbitTrap, T::Ripples, 1.0, at, "orbit-trap-ripples"),
            (
                M::OrbitTrap,
                T::Ripples,
                1.0,
                P {
                    phase: 120.0,
                    center: [0.2, -0.1],
                    size: 0.7,
                    waves: fractadyne_core::coloring::TrapWaves {
                        rings: 9,
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-ripples-9-placed",
            ),
            // The vibrating polygon (coloring plan §12): `trap_polygon_wave` against core's
            // `polygon_wave`, its sides, edge mode, motion and amplitude through the uniform.
            (M::OrbitTrap, T::PolygonWave, 1.0, at, "orbit-trap-polygon-wave"),
            (
                M::OrbitTrap,
                T::PolygonWave,
                1.0,
                P {
                    phase: 130.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        sides: 6,
                        edge_mode: 2,
                        edges: fractadyne_core::coloring::EdgeMotion::InTurn,
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-polygon-wave-6-in-turn",
            ),
            // The round drum (coloring plan §12): `trap_drum` against core's `drum_round`, its
            // diameters through the count and its circles through the words; turned by a phase.
            (M::OrbitTrap, T::Drum, 1.0, at, "orbit-trap-drum"),
            (
                M::OrbitTrap,
                T::Drum,
                1.0,
                P {
                    phase: 100.0,
                    center: [-0.3, 0.1],
                    size: 0.8,
                    waves: fractadyne_core::coloring::TrapWaves {
                        mode: [5, 4],
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-drum-5-4-turned",
            ),
            // The square plate (step 7): `trap_drum_square` against core's `drum_square`, one mode
            // mixed by its phase, then two blended.
            (
                M::OrbitTrap,
                T::Drum,
                1.0,
                P {
                    phase: 60.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        drum: fractadyne_core::coloring::DrumShape::Square,
                        mode: [2, 5],
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-plate-2-5",
            ),
            (
                M::OrbitTrap,
                T::Drum,
                1.0,
                P {
                    phase: -40.0,
                    rotation: 20.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        drum: fractadyne_core::coloring::DrumShape::Square,
                        mode: [1, 2],
                        mode2: Some([3, 7]),
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-plate-two-modes",
            ),
            // The round drum with two modes (step 8): `trap_drum_two` reading its radial table from
            // the reference buffer against core's `drum_round_two` over the same table.
            (
                M::OrbitTrap,
                T::Drum,
                1.0,
                P {
                    phase: 50.0,
                    center: [0.15, -0.1],
                    size: 0.9,
                    waves: fractadyne_core::coloring::TrapWaves {
                        mode: [3, 2],
                        mode2: Some([1, 3]),
                        ..at.waves
                    },
                    ..at
                },
                "orbit-trap-drum-two-modes",
            ),
            // F4 part 4: the outline's grid on the GPU against core's, which the aggregates fold.
            (M::OrbitTrap, T::Outline, 1.0, at, "orbit-trap-outline"),
            (M::TriangleIneq, T::Point, 1.0, at, "triangle-ineq"),
            (M::Stripe, T::Point, 5.0, at, "stripe"),
        ]
        .into_iter()
        .map(|(m, t, f, p, l)| (m, t, f, p, l, 0u32))
        .chain([
            // The trap's tail (F4 part 5): the nodes' aged lanes (`.z`, `.w`) against every
            // iteration aging its hits. The tail must also change the picture (the same frame
            // without it, BLA off): a tail that never reached the GPU would pass on an untailed one.
            (M::OrbitTrap, T::Point, 1.0f32, at, "orbit-trap-point-tail-64", 64u32),
            (M::OrbitTrap, T::Cross, 1.0, at, "orbit-trap-cross-tail-16", 16),
            (M::OrbitTrap, T::Circle, 1.0, P { center: [0.1, 0.4], size: 0.3, ..at }, "orbit-trap-circle-placed-tail-256", 256),
        ]) {
            self.coloring.trap_type = tt;
            self.coloring.trap_place = place;
            self.coloring.stripe_freq = freq;
            self.coloring.trap_tail = tail > 0;
            if tail > 0 {
                self.coloring.trap_tail_len = tail;
            }
            let mut on = self.current_export_request_for(&vp, false);
            on.width = N;
            on.height = N;
            on.ss = 1;
            on.color_method = m.gpu_id();
            on.trap_type = tt.gpu_id();
            on.sa_skip = 0; // isolate BLA (no SA prefix yet)
            let (bla_on, mode) = (on.bla_on, on.mode);
            let mut off = on.clone();
            off.bla_on = 0;
            // A placed case is judged against the same frame unmoved; a tail case against it
            // without the tail.
            let placed = !place.is_default() || tail > 0;
            let mut unmoved = off.clone();
            if tail > 0 {
                unmoved.trap_tail = 0;
            } else {
                unmoved.trap_place = P::DEFAULT;
            }
            let chans = (nn * nn * 4) as u64;
            let share = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(x, y)| (*x - *y).abs() > 0.02).count() as u64;
            match (rex(&on), rex(&off)) {
                (Some(a), Some(b)) if bla_on == 1 && mode == 2 && a.len() == b.len() => {
                    let (mut maxd, mut nd) = (0.0f32, 0u64);
                    for k in 0..a.len() {
                        let d = (a[k] - b[k]).abs();
                        maxd = maxd.max(d);
                        if d > 0.02 {
                            nd += 1;
                        }
                    }
                    // The placed cases' anti-vacuity: how much the move changed the picture.
                    let moved = if placed { rex(&unmoved).map(|u| share(&b, &u)) } else { None };
                    let moved_ok = !placed || moved.is_some_and(|n| n >= chans / 20);
                    let what = if tail > 0 { "the tail" } else { "the move" };
                    let moved_txt = moved.map_or(String::new(), |n| format!("; {what} changed {n}/{chans} channels >2%"));
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "BLA",
                        name: format!("{label}: BLA-fold == non-BLA @1e30×"),
                        params: format!("bla_on {bla_on}, maxΔ {maxd:.4}{moved_txt}"),
                        result: format!("{nd}/{chans} channels >2%"),
                        threshold: if tail > 0 {
                            "bla engaged, maxΔ<0.1, <1% differ; the tail changes ≥5% of the picture"
                        } else if placed {
                            "bla engaged, maxΔ<0.1, <1% differ; the move changes ≥5% of the picture"
                        } else {
                            "bla engaged, maxΔ<0.1, <1% differ"
                        },
                        pass: maxd < 0.1 && nd < chans / 100 && moved_ok,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name: format!("{label}: BLA-fold == non-BLA @1e30×"),
                    params: format!("bla_on {bla_on}, mode {mode}"),
                    result: "render failed / BLA not engaged".into(),
                    threshold: "bla engaged",
                    pass: false,
                }),
            }
        }
        self.render_cfg.use_bla = false;
        self.render_cfg.series_approx = true;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.stripe_freq = saved_stripe_freq;
        self.coloring.trap_type = saved_trap_type;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        (self.coloring.trap_tail, self.coloring.trap_tail_len) = saved_tail;
        (self.coloring.trap_outline, self.coloring.trap_outline_gpu, self.coloring.trap_outline_name) = saved_outline;
    }
}
