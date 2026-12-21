//! The self-test group `trap-place` (`--selftest-filter trap-place`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    pub(super) fn group_trap_place(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::{TrapPlace as P, TrapType as T};
        let saved = (
            self.fractal,
            self.julia_mode,
            self.coloring.color_method,
            self.coloring.trap_type,
            self.coloring.use_custom_palette,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.series_approx,
            self.render_cfg.use_bla,
        );
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 25_000;
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        let saved_outline = (self.coloring.trap_outline.clone(), self.coloring.trap_outline_gpu.clone(), self.coloring.trap_outline_name.clone());
        self.coloring.set_outline(Some(selftest_outline()), "self-test".into());
        let (w, h) = (320u32, 200u32);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.set_center_mag(at(CRX), at(CRY), 1.0e30);
        let px = |r: &fractadyne_gpu::ExportRequest| match fractadyne_gpu::render_export(device, queue, r, &progress, &cancel) {
            Ok(x) => Some(x.pixels),
            Err(e) => {
                crate::harness::selftest::gpu_error(&e, "render_export");
                None
            }
        };
        // The share of pixels of `x` with a channel more than 0.02 from `p`'s.
        let changed = |x: &[f32], p: &[f32]| {
            x.chunks_exact(4).zip(p.chunks_exact(4)).filter(|(u, v)| (0..3).any(|c| !((u[c] - v[c]).abs() <= 0.02))).count() as f64
                / (p.len() / 4).max(1) as f64
        };
        let d = P::DEFAULT;
        // The point's plain picture: each shape of F4 part 3 must make one of its own (the study's
        // rank correlations with the old shapes, 0.22-0.67).
        let mut point_plain: Option<Vec<f32>> = None;
        for (shape, place, label) in [
            (T::Point, d, "point"),
            (T::Point, P { center: [0.3, -0.2], ..d }, "point at 0.3,-0.2"),
            (T::Cross, P { center: [-0.2, 0.15], rotation: 35.0, ..d }, "cross at -0.2,0.15 turned 35"),
            (T::Circle, P { center: [0.1, 0.4], size: 0.3, ..d }, "circle at 0.1,0.4, radius 0.3"),
            (T::Line, d, "line"),
            (T::Square, d, "square"),
            (T::Hexagon, d, "hexagon"),
            (T::Star, d, "star"),
            (T::Sine, d, "sine wave"),
            // Shifted along itself (user 2026-11-25): the phase must reach the GPU and the aggregates.
            (T::Sine, P { phase: 75.0, ..d }, "sine wave at phase 75"),
            (T::SCurve, d, "S curve"),
            // The waves (user 2026-11-25): their own pipelines, and the square wave's count and
            // phase through the uniform and the aggregates.
            (T::Sinc, d, "sinc"),
            // ⚠Not at phase 0: there the wave crosses the origin nearly upright (slope 7.6 at five
            // harmonics), which the deep orbits here all come near, and the picture is too flat to
            // judge (47 colors, the nudge 0.2%; 2026-11-25). The default count is the same here.
            (T::SquareWave, P { phase: 90.0, ..d }, "square wave at phase 90"),
            (T::SquareWave, P { harmonics: 12, phase: 40.0, ..d }, "square wave of 12 harmonics at phase 40"),
            // The sine wave with its harmonics overlaid (user 2026-11-25): the count through the
            // uniform, the waves' pipelines and the aggregates.
            (T::Sine, P { sine_harmonics: 4, phase: 30.0, ..d }, "sine wave with 4 harmonics overlaid at phase 30"),
            // The vibrating ring (coloring plan §12): its lobes and amplitude through the uniform and
            // the aggregates, standing at a phase, and running (its phase a turn).
            (T::RingWave, d, "vibrating ring"),
            (
                T::RingWave,
                P {
                    phase: 60.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        lobes: 9,
                        amplitude: 0.5,
                        ..d.waves
                    },
                    ..d
                },
                "vibrating ring of 9 lobes at amplitude 0.5, phase 60",
            ),
            (
                T::RingWave,
                P {
                    phase: 45.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        wave: fractadyne_core::coloring::RingWave::Running,
                        ..d.waves
                    },
                    ..d
                },
                "running ring at phase 45",
            ),
            // The ripples (coloring plan §12): their rings, their last one from where the trap sits,
            // moved out by the phase.
            (T::Ripples, d, "ripples"),
            (
                T::Ripples,
                P {
                    phase: 120.0,
                    size: 0.6,
                    waves: fractadyne_core::coloring::TrapWaves {
                        rings: 7,
                        ..d.waves
                    },
                    ..d
                },
                "ripples of 7 rings at size 0.6, phase 120",
            ),
            // The vibrating polygon (coloring plan §12): together at its defaults, and a hexagon
            // alternately in its third mode, turned.
            (T::PolygonWave, d, "vibrating polygon"),
            (
                T::PolygonWave,
                P {
                    phase: 200.0,
                    rotation: 15.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        sides: 6,
                        edge_mode: 3,
                        edges: fractadyne_core::coloring::EdgeMotion::Alternate,
                        amplitude: 0.15,
                        ..d.waves
                    },
                    ..d
                },
                "hexagon alternately in mode 3, turned 15, phase 200",
            ),
            // The round drum (coloring plan §12): its default mode, and mode (2, 3) turned by a
            // phase.
            (T::Drum, d, "round drum"),
            (
                T::Drum,
                P {
                    phase: 70.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        mode: [2, 3],
                        ..d.waves
                    },
                    ..d
                },
                "round drum in mode (2, 3), phase 70",
            ),
            // The square plate (step 7), with a second mode.
            (
                T::Drum,
                P {
                    phase: 30.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        drum: fractadyne_core::coloring::DrumShape::Square,
                        mode: [3, 1],
                        mode2: Some([0, 4]),
                        ..d.waves
                    },
                    ..d
                },
                "square plate (3, 1) with (0, 4), phase 30",
            ),
            // The round drum with two modes (step 8).
            (
                T::Drum,
                P {
                    phase: 135.0,
                    waves: fractadyne_core::coloring::TrapWaves {
                        mode: [2, 1],
                        mode2: Some([4, 2]),
                        ..d.waves
                    },
                    ..d
                },
                "round drum (2, 1) with (4, 2), phase 135",
            ),
            (T::Outline, d, "outline (a triangle and a zigzag)"),
            // The Outline trap from text (0.4.0): "Fd" in the first font the app carries, the
            // outline the Text… window and `--trap-text` make, through the outline's pipelines.
            (T::Outline, d, "outline from the text \"Fd\""),
            // A pivot off the shape's center (user 2026-12-08), through BLA; the check after this
            // list holds the picture to the pivot's definition, bit for bit.
            (
                T::Star,
                P {
                    rotation: 40.0,
                    pivot: [0.3, 0.1],
                    ..d
                },
                "star turned 40 about a pivot 0.3,0.1 from its center",
            ),
        ] {
            if label.starts_with("outline from the text") {
                match crate::trap_text::text_outline_in(
                    "Fd",
                    &crate::trap_text::FontChoice::Builtin(0),
                ) {
                    Ok((o, n)) => self.coloring.set_outline(Some(o), n),
                    Err(e) => {
                        push_check(
                            &mut suite.checks,
                            &mut suite.last_check_t,
                            SelfCheck {
                                category: "Trap",
                                name: format!(
                                    "{label} at 1e30x: BLA moves no more pixels than a nudge"
                                ),
                                params: "the first font the app carries".into(),
                                result: format!("no outline: {e}"),
                                threshold: "an outline",
                                pass: false,
                            },
                        );
                        continue;
                    }
                }
            }
            self.coloring.trap_type = shape;
            self.coloring.trap_place = place;
            let mut req = self.current_export_request_for(&vp, false);
            req.width = w;
            req.height = h;
            req.ss = 1;
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            let (bla, skip, mode) = (req.bla_on == 1, req.sa_skip, req.mode);
            let mut plain = req.clone();
            plain.bla_on = 0;
            plain.sa_skip = 0;
            let mut nudged = plain.clone();
            nudged.jitter = [1.0e-3, 1.0e-3];
            let mut unmoved = plain.clone();
            unmoved.trap_place = P::DEFAULT;
            let placed = !req.trap_place.is_default();
            let name = format!("{label} at 1e30x: BLA moves no more pixels than a nudge");
            let params = format!("corpus07, {w}x{h}, 25000 iter, mode {mode}, BLA {}, series skip {skip}", if bla { "on" } else { "off" });
            match (px(&req), px(&plain), px(&nudged), if placed { px(&unmoved) } else { None }) {
                (Some(a), Some(p), Some(n), u) if a.len() == p.len() && n.len() == p.len() && !p.is_empty() => {
                    let (by_accel, by_nudge) = (changed(&a, &p), changed(&n, &p));
                    let by_move = u.as_deref().map(|u| changed(&p, u));
                    let new_shape = !matches!(shape, T::Point | T::Cross | T::Circle);
                    let vs_point = if new_shape { point_plain.as_deref().map(|q| changed(&p, q)) } else { None };
                    let mut colors: Vec<[u8; 3]> =
                        p.chunks_exact(4).map(|v| [0, 1, 2].map(|c| (v[c].clamp(0.0, 1.0) * 255.0) as u8)).collect();
                    colors.sort_unstable();
                    colors.dedup();
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Trap",
                        name,
                        params,
                        result: format!(
                            "{:.1}% of pixels changed by BLA, {:.1}% by the nudge{}; the plain render has {} colors",
                            by_accel * 100.0,
                            by_nudge * 100.0,
                            by_move.map_or(String::new(), |m| format!(", {:.1}% by the move", m * 100.0))
                                + &vs_point.map_or(String::new(), |v| format!(", {:.1}% from the point's picture", v * 100.0)),
                            colors.len()
                        ),
                        threshold: if placed {
                            "BLA engaged; BLA's share <= the nudge's; the nudge moves >= 0.25% of > 50 colors; the move changes >= 5%"
                        } else {
                            "BLA engaged; BLA's share <= the nudge's; the nudge moves >= 0.25% of > 50 colors; a new shape differs from the point on 20%+"
                        },
                        pass: bla
                            && by_accel <= by_nudge
                            && by_nudge >= 0.0025
                            && colors.len() > 50
                            && (!placed || by_move.is_some_and(|m| m >= 0.05))
                            && (!new_shape || vs_point.is_some_and(|v| v >= 0.2)),
                    });
                    if label == "point" {
                        point_plain = Some(p.clone());
                    }
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Trap",
                    name,
                    params,
                    result: "render failed".into(),
                    threshold: "every render",
                    pass: false,
                }),
            }
        }
        // ---- the pivot is the turn about it (user 2026-12-08) ----
        // A shape turned about a pivot off its center is, by the pivot's definition, the shape
        // turned as much in place with its center carried round the pivot: c + o − R(θ)·o, the
        // pivot being c + o. The export of the star placed with a pivot is held to the export of
        // that placement stated without one, bit for bit, at 1e30x through BLA; the CONTROL, the
        // same turn about the star's own center, must be another picture.
        {
            let (theta, offset, center) = (40.0f32, [0.3f32, 0.1f32], [0.05f32, -0.02f32]);
            let (s, c) = f64::from(theta).to_radians().sin_cos();
            let (ox, oy) = (f64::from(offset[0]), f64::from(offset[1]));
            let carried = [
                (f64::from(center[0]) + ox - (c * ox - s * oy)) as f32,
                (f64::from(center[1]) + oy - (s * ox + c * oy)) as f32,
            ];
            self.coloring.trap_type = T::Star;
            let mut shots = Vec::new();
            for place in [
                P {
                    center,
                    rotation: theta,
                    pivot: offset,
                    ..d
                },
                P {
                    center: carried,
                    rotation: theta,
                    ..d
                },
                P {
                    center,
                    rotation: theta,
                    ..d
                },
            ] {
                self.coloring.trap_place = place;
                let mut req = self.current_export_request_for(&vp, false);
                (req.width, req.height, req.ss) = (w, h, 1);
                req.aa_palette = fractadyne_gpu::PaletteAa::Off;
                shots.push(px(&req));
            }
            let params = format!(
                "corpus07 at 1e30x, {w}x{h}, 25000 iter, BLA on; the star at {center:?} turned {theta} about the point {offset:?} from its center"
            );
            let (pass, result) = match (&shots[0], &shots[1], &shots[2]) {
                (Some(a), Some(b), Some(k))
                    if a.len() == b.len() && a.len() == k.len() && !a.is_empty() =>
                {
                    let differ = a
                        .chunks_exact(4)
                        .zip(b.chunks_exact(4))
                        .filter(|(x, y)| x != y)
                        .count();
                    let control = changed(k, a);
                    (
                        differ == 0 && control >= 0.05,
                        format!(
                            "{differ} pixels differ from the placement stated without the pivot; the turn in place changes {:.1}%",
                            control * 100.0
                        ),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Trap",
                name: "a trap turned about a pivot is the shape turned in place, its center carried round the pivot".into(),
                params,
                result,
                threshold: "0 pixels differ (bit for bit); the control 5% or more",
                pass,
            });
        }
        // ---- the trap placed on the cycle (coloring plan F4, part 2) ----
        // At the trap-shape study's view U, the edge of the period-2 bulb (multiplier 0.976): the
        // app finds the closed form's cycle {z+, z−} from the view's center in f64, and three
        // presses walk z+, z−, z+; the point trap on z+ brings out the inside (the CLI measured
        // the picture's luma spread 5.7 at the origin, 13.2 on z+). A Julia view's cycle is its
        // c's; past 2^40x the cycle comes from view 0's reference (one built here at a center
        // inside the bulb, in the cache the app reads); Burning Ship has none to find, nor has a
        // center outside the set.
        {
            let saved_vp = self.viewport.clone();
            let saved_dual = self.dual;
            let saved_jc = self.julia_c;
            let saved_ref = (self.ref_cache[0].orbit.clone(), self.ref_cache[0].orbit_len, self.ref_cache[0].orbit_tail.clone());
            // z± = (−1 ± √(−3 − 4c)) / 2, the one nearer 0 first.
            let bulb2 = |c: [f64; 2]| {
                let w = [-3.0 - 4.0 * c[0], -4.0 * c[1]];
                let r = w[0].hypot(w[1]);
                let s = [((r + w[0]) / 2.0).sqrt(), ((r - w[0]) / 2.0).sqrt().copysign(w[1])];
                let (a, b) = ([(-1.0 + s[0]) / 2.0, s[1] / 2.0], [(-1.0 - s[0]) / 2.0, -s[1] / 2.0]);
                if a[0].hypot(a[1]) <= b[0].hypot(b[1]) { (a, b) } else { (b, a) }
            };
            let near32 = |p: [f32; 2], z: [f64; 2]| (f64::from(p[0]) - z[0]).hypot(f64::from(p[1]) - z[1]) < 1e-6;
            self.dual = false;
            self.julia_mode = false;
            self.fractal = FractalKind::Mandelbrot;
            self.coloring.trap_type = T::Point;
            self.coloring.trap_place = P::DEFAULT;
            self.render_cfg.max_iter = 3000;
            let (cu, wu) = ([-0.9173735445860097f64, 0.22966943698602013f64], 480u32);
            let hu = 300u32;
            let mag_u = 3.0 / (0.105 * f64::from(hu) / f64::from(wu));
            let at_f = |v: f64| fractadyne_core::BigFloat::from_f64(v, 128);
            let mut vu = Viewport::new(f64::from(wu), f64::from(hu));
            vu.set_center_mag(at_f(cu[0]), at_f(cu[1]), mag_u);
            self.viewport = vu.clone();
            let (zp, zm) = bulb2(cu);
            let walk: Vec<_> = (0..3).map(|_| (self.place_trap_on_cycle(), self.coloring.trap_place.center)).collect();
            let walked = matches!(walk[0].0, Ok((2, 1)))
                && matches!(walk[1].0, Ok((2, 2)))
                && matches!(walk[2].0, Ok((2, 1)))
                && near32(walk[0].1, zp)
                && near32(walk[1].1, zm)
                && near32(walk[2].1, zp);
            // The picture: the point at the origin, and on z+.
            let luma_std = |px: &[f32]| {
                let l: Vec<f64> = px.chunks_exact(4).map(|v| 0.2126 * f64::from(v[0]) + 0.7152 * f64::from(v[1]) + 0.0722 * f64::from(v[2])).collect();
                let m = l.iter().sum::<f64>() / l.len().max(1) as f64;
                (l.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / l.len().max(1) as f64).sqrt()
            };
            let render_u = |app: &mut Self, place: P| {
                app.coloring.trap_place = place;
                let mut req = app.current_export_request_for(&vu, false);
                req.width = wu;
                req.height = hu;
                req.ss = 1;
                req.aa_palette = fractadyne_gpu::PaletteAa::Off;
                px(&req).map(|p| luma_std(&p))
            };
            let on_zp = P { center: [zp[0] as f32, zp[1] as f32], ..P::DEFAULT };
            let (s0, s1) = (render_u(self, P::DEFAULT), render_u(self, on_zp));
            let brought_out = matches!((s0, s1), (Some(a), Some(b)) if b >= 1.5 * a && a > 0.0);
            // A Julia view: its c's cycle (c = −1 + 0.1i, multiplier 0.4).
            self.julia_mode = true;
            self.julia_c = (-1.0, 0.1);
            self.coloring.trap_place = P::DEFAULT;
            let jul = self.place_trap_on_cycle();
            let (jp, _) = bulb2([-1.0, 0.1]);
            let julia_ok = matches!(jul, Ok((2, 1))) && near32(self.coloring.trap_place.center, jp);
            self.julia_mode = false;
            // Past 2^40x: view 0's reference, built here inside the bulb (c = −1 + 0.1i).
            let mut deep_vp = Viewport::new(f64::from(wu), f64::from(hu));
            deep_vp.set_center_mag(at_f(-1.0), at_f(0.1), 2f64.powf(crate::trap_cycle::F64_LOG2_MAG + 4.0));
            self.viewport = deep_vp;
            let zero = fractadyne_core::BigFloat::from_f64(0.0, 192);
            let (orbit, len, tail) = fractadyne_core::reference_orbit_t(
                &zero,
                &zero,
                &fractadyne_core::BigFloat::from_f64(-1.0, 192),
                &fractadyne_core::BigFloat::from_f64(0.1, 192),
                0,
                20_000,
                192,
            );
            self.ref_cache[0].orbit = std::sync::Arc::new(orbit);
            self.ref_cache[0].orbit_len = len;
            self.ref_cache[0].orbit_tail = Some(tail);
            self.coloring.trap_place = P::DEFAULT;
            let deep = self.place_trap_on_cycle();
            let deep_ok = matches!(deep, Ok((2, 1))) && near32(self.coloring.trap_place.center, jp);
            (self.ref_cache[0].orbit, self.ref_cache[0].orbit_len, self.ref_cache[0].orbit_tail) = saved_ref;
            // None to find: Burning Ship; a center outside the set. The trap stays where it was.
            self.viewport = vu.clone();
            self.fractal = FractalKind::from_name("Burning Ship").unwrap_or(FractalKind::Mandelbrot);
            self.coloring.trap_place = P::DEFAULT;
            let ship = self.place_trap_on_cycle();
            self.fractal = FractalKind::Mandelbrot;
            let mut out_vp = Viewport::new(f64::from(wu), f64::from(hu));
            out_vp.set_center_mag(at_f(0.3), at_f(0.0), 4.0);
            self.viewport = out_vp;
            let outside = self.place_trap_on_cycle();
            let none_ok = ship == Err(crate::trap_cycle::NoCycle::Family)
                && outside == Err(crate::trap_cycle::NoCycle::Outside)
                && self.coloring.trap_place == P::DEFAULT;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Trap",
                name: "the trap placed on the cycle at the view's center".into(),
                params: format!(
                    "view U (period-2 bulb edge) f64; Julia c = -1+0.1i; 2^{}x from the reference; Burning Ship; c = 0.3",
                    crate::trap_cycle::F64_LOG2_MAG + 4.0
                ),
                result: format!(
                    "walk {:?}; luma spread {} at the origin, {} on z+; Julia {jul:?}; deep {deep:?}; Burning Ship {ship:?}; outside {outside:?}",
                    walk.iter().map(|w| w.0).collect::<Vec<_>>(),
                    s0.map_or("-".into(), |v| format!("{v:.4}")),
                    s1.map_or("-".into(), |v| format!("{v:.4}"))
                ),
                threshold: "the closed form's cycle, walked z+, z-, z+; the spread x1.5 on z+; Julia's and the reference's cycles; none for Burning Ship or outside",
                pass: walked && brought_out && julia_ok && deep_ok && none_ok,
            });
            self.viewport = saved_vp;
            self.dual = saved_dual;
            self.julia_c = saved_jc;
        }
        // ---- the inside's own trap (the trap method's inside colored by a trap of its own) ----
        // An exact claim on the raw lanes (`render_lanes`): with the inside's own trap on, an
        // escaped pixel's trap lane is the method's trap's, bit for bit (the same frame without
        // an inside trap), and an interior pixel's is the inside trap's (the frame with that trap
        // as the method's: the same walk, the same distance). At view U (direct, a bulb's edge)
        // and at the 9.3e78 minibrot (floatexp with BLA: the inside trap's aggregate lane, the
        // nodes' fifth vec4 .y, against the method trap's lane .y of the fourth). The inside's
        // lane must also differ from the method trap's inside, or the check proves nothing.
        {
            let saved_vp = self.viewport.clone();
            let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter);
            let saved_in = (self.coloring.interior, self.coloring.interior_trap, self.coloring.interior_trap_place);
            self.coloring.interior = None; // the trap method's own inside: its trap
            self.render_cfg.auto_iter = false;
            let cross = (T::Cross, P { center: [-0.2, 0.15], rotation: 35.0, ..P::DEFAULT });
            // A shape of F4 part 3 for the inside, so the raw lanes' pipeline must carry it (`TRAP_EXTRA`).
            let star = (T::Star, P { center: [0.1, 0.4], rotation: 15.0, size: 0.3, ..P::DEFAULT });
            const MRE: &str = "-9.5615882490732676063982994499490578147935343195074805633443741253353130261608583401177598055702619474609439701446982e-2";
            const MIM: &str = "9.2407201125877521262558092669605306283394020346180079142271967031202190501107148187554958943606565429410592657638281e-1";
            let at = |s: &str| fractadyne_core::parse_bf_prec(s, 512).expect("a coordinate");
            let (w, h) = (200u32, 125u32);
            let mut u = Viewport::new(f64::from(w), f64::from(h));
            u.set_center_mag(at("-0.9173735445860097"), at("0.22966943698602013"), 3.0 / (0.105 * f64::from(h) / f64::from(w)));
            let mut m = Viewport::new(f64::from(w), f64::from(h));
            m.set_center_mag(at(MRE), at(MIM), 3.0e79);
            // And the waves' pipelines (user 2026-11-25): a square wave of 3 harmonics outside and
            // one of 12, shifted, inside, so each trap's count reaches the shader by its own word.
            let wave3 = (T::SquareWave, P { center: [-0.1, 0.05], harmonics: 3, ..P::DEFAULT });
            let wave12 = (T::SquareWave, P { center: [0.1, 0.4], size: 0.5, phase: 40.0, harmonics: 12, ..P::DEFAULT });
            let pairs = [(cross, star, "a turned cross, the inside's a star", ""), (wave3, wave12, "a square wave of 3 harmonics, the inside's one of 12 at phase 40", " (the square waves)")];
            let views = [("view U, direct", u, 3000u32, false), ("the 9.3e78 minibrot at 3e79x, BLA", m, 200_000, true)];
            for (v, pair) in views.iter().flat_map(|v| pairs.iter().map(move |p| (v, p))) {
                let (label, vp, iters, deep) = (v.0, &v.1, v.2, v.3);
                let (outer_trap, inner_trap, what, tag) = *pair;
                self.render_cfg.max_iter = iters;
                let lanes = |app: &mut Self, main: (T, P), inside: Option<(T, P)>| {
                    app.coloring.trap_type = main.0;
                    app.coloring.trap_place = main.1;
                    app.coloring.interior_trap = inside.map(|i| i.0);
                    app.coloring.interior_trap_place = inside.map_or(P::DEFAULT, |i| i.1);
                    let mut req = app.lanes_request_for(vp, false, None);
                    req.width = w;
                    req.height = h;
                    let on = req.trap_in.is_some();
                    fractadyne_gpu::render_lanes(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
                        .map(|r| (r.pixels, r.aux, req.bla_on == 1 && req.mode == 2, on))
                };
                let both = lanes(self, outer_trap, Some(inner_trap));
                let outer = lanes(self, outer_trap, None);
                let inner = lanes(self, inner_trap, None);
                // What a pipeline without the shapes would measure the placed inside trap as: the
                // point at its center (the turn and size change only the rounding).
                let point = lanes(self, (T::Point, P { center: inner_trap.1.center, ..P::DEFAULT }), None);
                let name = format!("{label}: the inside's own trap colors the inside, the method's the outside{tag}");
                match (both, outer, inner) {
                    (Some((tm, ta, bla, on)), Some((_, oa, ..)), Some((_, ia, ..)))
                        if !tm.is_empty()
                            && ta.len() == tm.len()
                            && oa.len() == ta.len()
                            && ia.len() == ta.len()
                            && point.as_ref().is_some_and(|q| q.1.len() == ta.len()) =>
                    {
                        let pa = &point.as_ref().expect("the point's lanes").1;
                        // The inside trap is not that point: its lanes differ by more than 1e-3 on most
                        // pixels.
                        let not_point = (0..tm.len() / 4)
                            .filter(|&k| (ia[4 * k + 2] - pa[4 * k + 2]).abs() > 1.0e-3 * pa[4 * k + 2].abs().max(1.0e-30))
                            .count();
                        let n = tm.len() / 4;
                        let (mut inside, mut esc_bad, mut in_bad, mut moved) = (0usize, 0usize, 0usize, 0usize);
                        for k in 0..n {
                            let z = ta[4 * k + 2];
                            if tm[4 * k] == -1.0 {
                                inside += 1;
                                in_bad += usize::from(z.to_bits() != ia[4 * k + 2].to_bits());
                                moved += usize::from(z.to_bits() != oa[4 * k + 2].to_bits());
                            } else {
                                esc_bad += usize::from(z.to_bits() != oa[4 * k + 2].to_bits());
                            }
                        }
                        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                            category: "Trap",
                            name,
                            params: format!("{w}x{h}, {iters} iter, method's trap {what}; BLA {}", if bla { "engaged" } else { "off" }),
                            result: format!(
                                "{inside} of {n} pixels inside; {esc_bad} escaped and {in_bad} interior lanes off; the inside's own differs from the method trap's on {moved}; the inside trap from the point at its center on {not_point}"
                            ),
                            threshold: "the inside trap on; 0 lanes off; 500+ pixels inside and 500+ escaped; it differs on half the inside or more; the inside trap is not the point on half the frame; BLA engaged at depth",
                            pass: on
                                && esc_bad == 0
                                && in_bad == 0
                                && inside >= 500
                                && n - inside >= 500
                                && moved * 2 >= inside
                                && not_point * 2 >= tm.len() / 4
                                && (!deep || bla),
                        });
                    }
                    _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Trap",
                        name,
                        params: format!("{w}x{h}, {iters} iter"),
                        result: "render failed".into(),
                        threshold: "three renders",
                        pass: false,
                    }),
                }
            }
            self.viewport = saved_vp;
            (self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved_cfg;
            (self.coloring.interior, self.coloring.interior_trap, self.coloring.interior_trap_place) = saved_in;
        }
        (
            self.fractal,
            self.julia_mode,
            self.coloring.color_method,
            self.coloring.trap_type,
            self.coloring.use_custom_palette,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.series_approx,
            self.render_cfg.use_bla,
        ) = saved;
        self.coloring.trap_place = P::DEFAULT;
        (self.coloring.trap_outline, self.coloring.trap_outline_gpu, self.coloring.trap_outline_name) = saved_outline;
    }
}
