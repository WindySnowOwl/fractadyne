//! The self-test group `view-coloring` (`--selftest-filter view-coloring`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- view-coloring: a view carries its coloring (coloring plan step A1) ----
    // The app's own writer and reader, on top of `view_coloring`'s unit tests (which cannot see
    // the app's fields): every coloring comes back onto a session set to something else, by the
    // keys a person would read; a default view carries none of the keys; an older view (none of
    // them, but `cycle=`) opens in the defaults with its preset; a bare location keeps the
    // session's coloring. And a saved view RENDERS the same after it is reloaded.
    pub(super) fn group_view_coloring(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::view_coloring::{TwoColor, ViewColoring, KEYS};
        use crate::{ColorMethod, TrapType};
        let was = (
            self.view_coloring(),
            self.coloring.use_custom_palette,
            self.coloring.palette_idx,
            self.coloring.cycle,
            self.coloring.offset,
            self.coloring.iter_div,
        );
        let saved_vp = self.viewport.clone();
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.anim.palette_anim = crate::PaletteAnim::Off;
        self.coloring.use_custom_palette = false;
        self.coloring.iter_div = 1;
        self.coloring.cycle = 0.27;
        self.coloring.offset = 0.1;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 2_000;
        self.render_cfg.aa = 1;
        let d = ViewColoring::default();
        // Every setting away from the default and from every coloring below.
        let scrambled = ViewColoring {
            method: ColorMethod::Distance,
            stripe_freq: 17.0,
            stripe_tail: true,
            stripe_tail_len: 900,
            orbit_shape: fractadyne_core::coloring::ShapeKind::Area,
            shape_tail: true,
            shape_tail_len: 900,
            trap: TrapType::Circle,
            trap_place: crate::TrapPlace { center: [0.3, -0.45], rotation: 25.0, size: 0.6, phase: 0.0, ..crate::TrapPlace::DEFAULT },
            interior_trap: Some(TrapType::Cross),
            interior_trap_place: crate::TrapPlace { center: [-0.15, 0.35], rotation: -20.0, size: 1.5, phase: 0.0, ..crate::TrapPlace::DEFAULT },
            trap_tail: true,
            trap_tail_len: 900,
            band_texture: fractadyne_core::coloring::BandTexture::Triangle,
            band_texture_amount: 5.0,
            band_texture_near: 40.0,
            stat_layer: fractadyne_core::coloring::BandTexture::Stripe,
            stat_layer_blend: fractadyne_core::coloring::BlendMode::Overlay,
            stat_layer_contrast: 9.0,
            stat_layer_opacity: 0.3,
            stat_bump: fractadyne_core::coloring::BandTexture::Triangle,
            stat_bump_height: 11.0,
            stat_gloss: fractadyne_core::coloring::BandTexture::Stripe,
            stat_gloss_amount: 0.45,
            angle_phase: 0.75,
            binary_decomposition: true,
            binary_decomposition_strength: 0.65,
            light: true,
            light_angle: -1.25,
            light_height: 3.5,
            light_steep: true,
            light_steep_px: 40.0,
            light_highlight: 0.3,
            light_shininess: 200.0,
            light_highlight_color: [0.8, 0.6, 0.4],
            glow: true,
            glow_strength: 0.15,
            glow_width: 3.25,
            edge: true,
            edge_inside: true,
            edge_width: 5.5,
            edge_strength: 0.35,
            edge_curve: fractadyne_core::coloring::EdgeCurve::Hard,
            edge_color: [0.2, 0.3, 0.4],
            equipotentials: true,
            equipotential_spacing: 28.0,
            equipotential_width: 3.5,
            equipotential_strength: 0.45,
            equipotential_color: [0.6, 0.5, 0.4],
            equipotential_rays: true,
            two_color: TwoColor::Binary,
            lo: [0.9, 0.1, 0.1],
            hi: [0.1, 0.9, 0.1],
            normalize_live: false,
            normalize_fit: true,
            log_scale: true,
            transfer: fractadyne_core::coloring::Transfer::Linear,
            wrap: fractadyne_core::coloring::Wrap::Clamp,
            steps: 5,
            interior: Some(crate::InteriorMode::Solid),
            interior_palette: "ice".into(),
            interior_color: [0.7, 0.1, 0.4],
            interior_fit: true,
            interior_period_shade: fractadyne_core::coloring::PeriodShade::Trap,
            interior_period_strength: 0.4,
            palette_aa: false,
            palette_brightness: 0.25,
            palette_contrast: -0.4,
            palette_saturation: 1.5,
            julia_linked: true,
            equalize: 0.6,
            palette_oklab: true,
        };
        // (coloring, lines its view must hold)
        let colorings = [
            (
                ViewColoring {
                    method: ColorMethod::Stripe,
                    stripe_freq: 9.5,
                    stripe_tail: true,
                    stripe_tail_len: 64,
                    light: true,
                    light_angle: 0.5,
                    light_height: 0.8,
                    ..d.clone()
                },
                &["method=stripe", "stripe_freq=9.5", "stripe_tail=1", "stripe_tail_len=64", "light=1", "light_angle=0.5", "light_height=0.8"][..],
            ),
            (
                ViewColoring {
                    method: ColorMethod::OrbitTrap,
                    trap: TrapType::Cross,
                    glow: true,
                    glow_strength: 0.4,
                    glow_width: 0.7,
                    two_color: TwoColor::Duotone,
                    lo: [0.2, 0.3, 0.4],
                    hi: [0.9, 0.8, 0.7],
                    normalize_fit: true,
                    ..d.clone()
                },
                &["method=trap", "trap=cross", "glow=1", "glow_strength=0.4", "glow_width=0.7", "palette_mode=duotone", "palette_lo=0.2,0.3,0.4", "palette_hi=0.9,0.8,0.7", "normalize_fit=1"][..],
            ),
            (
                ViewColoring { method: ColorMethod::TriangleIneq, two_color: TwoColor::Binary, hi: [1.0, 0.75, 0.0], ..d.clone() },
                &["method=triangle", "palette_mode=binary", "palette_hi=1,0.75,0"][..],
            ),
            (ViewColoring { normalize_live: false, log_scale: true, ..d.clone() }, &["normalize_live=0", "log_scale=1"][..]),
            (ViewColoring { method: ColorMethod::Decomposition, ..d.clone() }, &["method=decomposition"][..]),
            (
                ViewColoring {
                    method: ColorMethod::OrbitShape,
                    orbit_shape: fractadyne_core::coloring::ShapeKind::Swirl,
                    shape_tail: true,
                    shape_tail_len: 64,
                    ..d.clone()
                },
                &[
                    "method=orbit-shape",
                    "orbit_shape=swirl",
                    "shape_tail=1",
                    "shape_tail_len=64",
                ][..],
            ),
            // A placed trap (F4): the cross moved and turned, the circle moved and sized; each
            // writes only what its shape uses.
            (
                ViewColoring {
                    method: ColorMethod::OrbitTrap,
                    trap: TrapType::Cross,
                    trap_place: crate::TrapPlace { center: [0.25, -0.5], rotation: 30.0, size: 1.0, phase: 0.0, ..crate::TrapPlace::DEFAULT },
                    ..d.clone()
                },
                &["method=trap", "trap=cross", "trap_x=0.25", "trap_y=-0.5", "trap_rotation=30"][..],
            ),
            (
                ViewColoring {
                    method: ColorMethod::OrbitTrap,
                    trap: TrapType::Circle,
                    trap_place: crate::TrapPlace { center: [0.0, 0.125], rotation: 0.0, size: 0.5, phase: 0.0, ..crate::TrapPlace::DEFAULT },
                    ..d.clone()
                },
                &["method=trap", "trap=circle", "trap_y=0.125", "trap_size=0.5"][..],
            ),
            // The inside colored by the trap in a palette of its own, under Smooth (B5).
            (
                ViewColoring { interior: Some(crate::InteriorMode::Trap), trap: TrapType::Cross, interior_palette: "ember".into(), ..d.clone() },
                &["interior=trap", "interior_palette=ember", "trap=cross"][..],
            ),
            // ...fitted to its range (C4).
            (
                ViewColoring { interior: Some(crate::InteriorMode::Trap), interior_fit: true, ..d.clone() },
                &["interior=trap", "interior_fit=1"][..],
            ),
            // A solid inside in a color of its own (C1).
            (ViewColoring { interior_color: [0.9, 0.2, 0.6], ..d.clone() }, &["interior_color=0.9,0.2,0.6"][..]),
            // The palette point sampled (C8: anti-aliased by default).
            (ViewColoring { palette_aa: false, ..d.clone() }, &["palette_aa=0"][..]),
            // The dual view's Julia pane on the set's map (C11).
            (ViewColoring { julia_linked: true, ..d.clone() }, &["julia_linked=1"][..]),
        ];
        let mut bad: Vec<String> = Vec::new();
        for (v, want_lines) in &colorings {
            self.set_view_coloring(v);
            let blob = self.view_metadata();
            for l in *want_lines {
                if !blob.contains(&format!("\n{l}\n")) {
                    bad.push(format!("{} view lacks {l}", v.method.key()));
                }
            }
            self.set_view_coloring(&scrambled);
            self.coloring.use_custom_palette = true;
            let rt = self.load_view_metadata(&blob);
            if let Some(n) = rt.note() {
                bad.push(format!("{}: {n}", v.method.key()));
            }
            if self.view_coloring().lines() != v.lines() {
                bad.push(format!("{} came back as {:?}", v.method.key(), self.view_coloring().lines()));
            }
            if self.coloring.use_custom_palette {
                bad.push(format!("{}: the custom gradient stayed on over the view's preset", v.method.key()));
            }
        }
        self.set_view_coloring(&d);
        let plain = self.view_metadata();
        let keyless = !crate::export::view_field_pairs(&plain).iter().any(|(k, _)| KEYS.contains(k));
        self.set_view_coloring(&scrambled);
        self.load_view_metadata(&plain);
        let older_defaults = self.view_coloring().lines().is_empty();
        self.set_view_coloring(&scrambled);
        self.load_view_metadata("center_re=-0.75\ncenter_im=0.1\n");
        let bare_keeps = self.view_coloring() == scrambled;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "a view carries its coloring".into(),
            params: format!("{} colorings → a different session → load; a default view; an older view; a bare location", colorings.len()),
            result: if bad.is_empty() {
                format!("all came back; default view keyless {keyless}, older view → defaults {older_defaults}, bare location keeps {bare_keeps}")
            } else {
                bad.join("; ")
            },
            threshold: "every coloring restored, no note, custom gradient off; no coloring key at the defaults; an older view opens in the defaults; a bare location changes nothing",
            pass: bad.is_empty() && keyless && older_defaults && bare_keeps,
        });

        // The light's angle in degrees from view format 6 (user, 2026-11-28): a view written now
        // states it in degrees and says format 6; the same view as an older build wrote it (an
        // earlier format, the angle in radians) opens at the same angle.
        {
            // Not the default, 126, which no view writes.
            self.set_view_coloring(&ViewColoring { light: true, light_angle: 200.0, ..d.clone() });
            let blob = self.view_metadata();
            let written = blob.contains("\nformat_version=6\n") && blob.contains("\nlight_angle=200\n");
            let older = blob.replace("\nformat_version=6\n", "\nformat_version=1\n").replace("\nlight_angle=200\n", "\nlight_angle=3.4906585\n");
            self.set_view_coloring(&scrambled);
            self.load_view_metadata(&blob);
            let now = self.view_coloring().light_angle;
            self.set_view_coloring(&scrambled);
            self.load_view_metadata(&older);
            let then = self.view_coloring().light_angle;
            self.set_view_coloring(&d);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "the light's angle reads in degrees, an older view's in radians".into(),
                params: "the light at 200 degrees, saved; the same view as format 1 with light_angle=3.4906585 (radians)".into(),
                result: format!("format 6 and light_angle=200 written: {written}; read back {now}; the older view {then}"),
                threshold: "written in degrees as format 6; 200 back; the older view at 200 (3.4906585 radians)",
                pass: written && now == 200.0 && (then - 200.0).abs() < 1.0e-3,
            });
        }

        // The picture: a trap view with relief, glow and a Duotone ramp, saved, then rendered
        // after the session was set to the default coloring and the view reloaded.
        let (rw, rh) = (360u32, 200u32);
        let render = |app: &mut Self, dev: &eframe::wgpu::Device, q: &eframe::wgpu::Queue| -> Option<Vec<u8>> {
            let mut vp = Viewport::new(rw as f64, rh as f64);
            vp.set_center_mag(
                fractadyne_core::BigFloat::from_f64(-0.743_643_887_037_15, 64),
                fractadyne_core::BigFloat::from_f64(0.131_825_904_205_31, 64),
                2.0e3,
            );
            let req = app.current_export_request_for(&vp, false);
            let progress = std::sync::atomic::AtomicU32::new(0);
            let cancel = std::sync::atomic::AtomicBool::new(false);
            fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()
                .map(|r| fractadyne_export::to_srgb8_dithered(&r.pixels, r.width))
        };
        let shown = ViewColoring {
            method: ColorMethod::OrbitTrap,
            trap: TrapType::Cross,
            light: true,
            light_angle: 1.0,
            light_height: 0.8,
            glow: true,
            glow_strength: 0.4,
            glow_width: 0.7,
            two_color: TwoColor::Duotone,
            lo: [0.1, 0.05, 0.2],
            hi: [0.95, 0.7, 0.3],
            ..d.clone()
        };
        self.set_view_coloring(&shown);
        let saved = render(self, device, queue);
        let blob = self.view_metadata();
        self.set_view_coloring(&d);
        let other = render(self, device, queue);
        self.load_view_metadata(&blob);
        let reloaded = render(self, device, queue);
        let (same, apart, coherent) = match (&saved, &other, &reloaded) {
            (Some(a), Some(s), Some(b)) => (frame::distance(a, b), frame::distance(a, s), frame::coherent(a)),
            _ => (f64::INFINITY, 0.0, false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "a saved view renders the same after a reload".into(),
            params: format!("{rw}x{rh} seahorse 2e3×: orbit trap (cross), relief, glow, Duotone"),
            result: format!("saved vs reloaded meanΔ {same:.3}; saved vs the default coloring meanΔ {apart:.2}; coherent {coherent}"),
            threshold: "meanΔ ≤ 0.01 after the reload; ≥ 2 from the default coloring (else the check sees nothing)",
            pass: same <= 0.01 && apart >= 2.0 && coherent,
        });

        // The whole coloring through the app's one way in and one way out (coloring plan B4):
        // every field away from its default, the palette, the custom gradient and the two-color
        // pair included, applied and read back, then the session put back. Duotone and Binary
        // are one choice (the menu and the field table's `two_color`), so no one spec holds both
        // on: a second spec, the same but for Binary in Duotone's place, covers `use_binary`.
        let before = self.coloring_spec();
        let custom = fractadyne_state::ColoringSpec {
            palette_idx: 1,
            palette_id: "ice".into(),
            cycle: 0.61,
            iter_div: 4,
            offset: 0.33,
            // Log, in its one form (`log_palette`); the Binary spec below takes another curve,
            // so `transfer` is away from its default there.
            log_palette: true,
            transfer: "linear".into(),
            wrap: "mirror".into(),
            steps: 6,
            normalize_live: false,
            normalize_fit: true,
            light: true,
            light_angle: 1.25,
            light_height: 0.4,
            light_steep: true,
            light_steep_px: 12.0,
            light_highlight: 0.7,
            light_shininess: 96.0,
            light_highlight_color: [0.9, 0.85, 0.6],
            de: true,
            de_strength: 0.7,
            de_width: 2.5,
            edge: true,
            edge_inside: true,
            edge_width: 6.5,
            edge_strength: 0.45,
            edge_curve: "sqrt".into(),
            edge_color: [0.3, 0.2, 0.6],
            equipotentials: true,
            equipotential_spacing: 9.0,
            equipotential_width: 2.25,
            equipotential_strength: 0.8,
            equipotential_color: [0.95, 0.9, 0.2],
            equipotential_rays: true,
            color_method: ColorMethod::Stripe.key().into(),
            stripe_freq: 9.5,
            stripe_tail: true,
            stripe_tail_len: 64,
            orbit_shape: fractadyne_core::coloring::ShapeKind::Swept.key().into(),
            shape_tail: true,
            shape_tail_len: 300,
            trap_type: TrapType::Circle.key().into(),
            trap_x: 0.3,
            trap_y: -0.45,
            trap_rotation: 25.0,
            trap_size: 0.6,
            interior_trap: TrapType::Cross.key().into(),
            interior_trap_x: -0.15,
            interior_trap_y: 0.35,
            interior_trap_rotation: -20.0,
            interior_trap_size: 1.5,
            // The waves' phase and the square wave's harmonics, kept whatever the shape, as the
            // other placements.
            trap_phase: 30.0,
            interior_trap_phase: -45.0,
            trap_pivot_x: 0.25,
            trap_pivot_y: -0.5,
            interior_trap_pivot_x: -1.0,
            interior_trap_pivot_y: 0.5,
            trap_harmonics: 9,
            interior_trap_harmonics: 3,
            trap_sine_harmonics: 4,
            interior_trap_sine_harmonics: 2,
            // The vibrating ring's settings (coloring plan §12), every one off its default (the
            // check fails a field the test leaves at it: the inside's wave was, 2026-12-10).
            trap_wave: "running".into(),
            interior_trap_wave: "running".into(),
            trap_lobes: 5,
            interior_trap_lobes: 8,
            trap_amplitude: 0.6,
            interior_trap_amplitude: 0.25,
            trap_rings: 6,
            interior_trap_rings: 3,
            trap_sides: 7,
            interior_trap_sides: 4,
            trap_edge_mode: 2,
            interior_trap_edge_mode: 3,
            trap_edges: "in-turn".into(),
            interior_trap_edges: "alternate".into(),
            trap_mode_m: 4,
            trap_mode_n: 3,
            interior_trap_mode_m: 1,
            // Off its default, 2, as every field here must be.
            interior_trap_mode_n: 3,
            trap_drum: "square".into(),
            interior_trap_drum: "square".into(),
            trap_mode2: true,
            interior_trap_mode2: true,
            trap_mode2_m: 1,
            trap_mode2_n: 4,
            interior_trap_mode2_m: 3,
            interior_trap_mode2_n: 6,
            // A drawing's outline (F4 part 4), its canonical text, and the file it came from.
            trap_outline: "M -1 0 L 1 0 L 0 1 L -1 0".into(),
            trap_outline_name: "triangle.svg".into(),
            // The trap's tail (F4 part 5).
            trap_tail: true,
            trap_tail_len: 64,
            // The Smooth method's band texture (E1).
            band_texture: "triangle".into(),
            band_texture_amount: 3.0,
            band_texture_near: 12.0,
            // Its statistic layer (E3).
            stat_layer: "stripe".into(),
            stat_layer_blend: "multiply".into(),
            stat_layer_contrast: 2.5,
            stat_layer_opacity: 0.8,
            // Its statistic bump (E4).
            stat_bump: "triangle".into(),
            stat_bump_height: 3.5,
            // Its gloss (E5).
            stat_gloss: "stripe".into(),
            stat_gloss_amount: 0.55,
            // The angle colorings (D1).
            angle_phase: -1.5,
            binary_decomposition: true,
            binary_decomposition_strength: 0.3,
            custom_palette: vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]],
            custom_palette_flat: true,
            custom_segments: vec![fractadyne_state::PaletteSegment {
                left: 0.0,
                mid: 0.17,
                right: 1.0,
                left_color: [0.1, 0.2, 0.3, 1.0],
                right_color: [0.9, 0.8, 0.7, 0.5],
                blend: 2,
                space: 1,
                blend_params: [0.25, 0.9, 0.75, 0.1],
            }],
            use_custom_palette: true,
            use_duotone: true,
            use_binary: false,
            duotone_lo: [0.1, 0.2, 0.3],
            duotone_hi: [0.9, 0.8, 0.7],
            interior: crate::InteriorMode::Trap.key().into(),
            interior_palette: "ember".into(),
            interior_color: [0.9, 0.2, 0.6],
            interior_fit: true,
            interior_period_shade: "trap".into(),
            interior_period_strength: 0.4,
            palette_aa: false,
            palette_brightness: -0.3,
            palette_contrast: 0.6,
            palette_saturation: 0.5,
            julia_linked: true,
            equalize: 0.75,
            palette_oklab: true,
            // As the app keeps a hook's text: Unix line ends (`color_hook::build`), which a
            // Windows checkout's example does not have.
            coloring_hook: fractadyne_gpu::color_hook::EXAMPLES[1].1.replace("\r\n", "\n"),
            coloring_hook_params: vec![0.75, 0.25, 0.5, 1.0],
        };
        let fields = |s: &fractadyne_state::ColoringSpec| match serde_json::to_value(s) {
            Ok(serde_json::Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        };
        let binary = fractadyne_state::ColoringSpec {
            use_duotone: false,
            use_binary: true,
            log_palette: false,
            transfer: "sqrt".into(),
            ..custom.clone()
        };
        let specs = [&custom, &binary];
        let away: Vec<String> = {
            let d = fields(&fractadyne_state::ColoringSpec::default());
            let cs: Vec<_> = specs.iter().map(|s| fields(s)).collect();
            d.keys().filter(|k| cs.iter().all(|c| c.get(*k) == d.get(*k))).cloned().collect()
        };
        let mut lost: Vec<String> = Vec::new();
        for spec in specs {
            self.apply_coloring_spec(spec);
            let (c, b) = (fields(spec), fields(&self.coloring_spec()));
            for k in c.keys().filter(|k| c.get(*k) != b.get(*k)) {
                if !lost.contains(k) {
                    lost.push(k.clone());
                }
            }
        }
        self.apply_coloring_spec(&before);
        let restored = self.coloring_spec() == before;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "the whole coloring goes in and comes back out".into(),
            params: "every ColoringSpec field away from its default (two specs: Duotone, then Binary) → apply_coloring_spec → coloring_spec".into(),
            result: format!(
                "{} fields; came back different: {}; left at the default by the test: {}; the session put back: {restored}",
                fields(&custom).len(),
                if lost.is_empty() { "none".to_string() } else { lost.join(", ") },
                if away.is_empty() { "none".to_string() } else { away.join(", ") }
            ),
            threshold: "every field back as it went in, in both specs; none left at its default in both (else the check sees nothing)",
            pass: lost.is_empty() && away.is_empty() && restored,
        });

        // A tour's palette morph shows over a viewer's custom gradient (found in B4): the morph
        // sets the stop list, and the segments a custom gradient has had since P1 win over it
        // (`custom_gradient`), so the tour drew the viewer's own gradient instead of its morph.
        let before = self.coloring_spec();
        let green = [0.0, 1.0, 0.0, 1.0];
        self.coloring.custom_segments = vec![fractadyne_state::PaletteSegment {
            left: 0.0,
            mid: 0.5,
            right: 1.0,
            left_color: green,
            right_color: green,
            blend: 0,
            space: 0,
            blend_params: [0.0; 4],
        }];
        self.coloring.use_custom_palette = false;
        let red = vec![[0.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]];
        self.apply_script_palette(&crate::scripting::PaletteApply::Stops(red));
        let c = self.chosen_gradient().eval(0.5);
        let shows = c[0] > 0.9 && c[1] < 0.1 && c[2] < 0.1;
        self.apply_coloring_spec(&before);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "a tour's palette morph shows over a custom gradient".into(),
            params: "a green custom gradient's segments; a tour morph to red stops".into(),
            result: format!("the gradient shown at 0.5: [{:.2}, {:.2}, {:.2}]", c[0], c[1], c[2]),
            threshold: "the morph's red, not the viewer's green",
            pass: shows,
        });

        self.set_view_coloring(&was.0);
        (
            self.coloring.use_custom_palette,
            self.coloring.palette_idx,
            self.coloring.cycle,
            self.coloring.offset,
            self.coloring.iter_div,
        ) = (was.1, was.2, was.3, was.4, was.5);
        self.viewport = saved_vp;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa) = saved_cfg;
    }
}
