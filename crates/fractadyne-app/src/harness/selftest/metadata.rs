//! The self-test group `metadata` (`--selftest-filter metadata`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // The reloadable metadata (exports / .fdn / bookmarks) must round-trip a deep view
    // exactly, flag a newer format_version (so it can't be silently mis-read), and clamp
    // hostile/garbage fields rather than ballooning precision or the iteration count.
    pub(super) fn group_metadata(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.center_x = fractadyne_core::parse_bf("-0.743643887037151").unwrap();
        self.viewport.center_y = fractadyne_core::parse_bf("0.131825904205330").unwrap();
        self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-120.0);
        self.render_cfg.max_iter = 1234;
        self.render_cfg.auto_iter = false;
        self.render_cfg.aa = 3;
        // A palette with an id and a number, saved by id and read back by it.
        let pal = fractadyne_color::preset_by_id("matariki").unwrap_or(0);
        let pal_was = self.coloring.palette_idx;
        self.coloring.palette_idx = pal;
        let blob = self.view_metadata();
        // Scramble live state, then restore from the blob.
        self.render_cfg.max_iter = 7;
        self.render_cfg.aa = 1;
        self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0);
        self.coloring.palette_idx = 0;
        let rt = self.load_view_metadata(&blob);
        let pal_back = self.coloring.palette_idx;
        self.coloring.palette_idx = pal_was;
        let cx = fractadyne_core::to_f64(&self.viewport.center_x);
        let rt_ok = rt.note().is_none()
            && self.render_cfg.max_iter == 1234
            && self.render_cfg.aa == 3
            && (self.viewport.units_per_pixel.log2() + 120.0).abs() < 1.0e-6
            && (cx + 0.743643887037151).abs() < 1.0e-12
            && pal_back == pal
            && blob.contains("\npalette_id=matariki\n");
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "metadata round-trips a deep view".into(),
            params: "serialize → scramble → load".into(),
            result: format!(
                "iter {} aa {} upp_log2 {:.3} cx {:.15} palette {}",
                self.render_cfg.max_iter,
                self.render_cfg.aa,
                self.viewport.units_per_pixel.log2(),
                cx,
                fractadyne_color::PRESETS[pal_back.min(fractadyne_color::PRESETS.len() - 1)].id
            ),
            threshold: "clean load; fractal/iter/aa/zoom/center/palette (by id) preserved",
            pass: rt_ok,
        });

        // "Divide iterations" through the real writer and reader: it round-trips; a view that
        // does not divide is written exactly as before the key existed; a view that states its
        // coloring without the key (every older file) resets it to 1 rather than inheriting
        // this session's; a bare location leaves it alone; out of range is clamped and said.
        // And the rate the colorer gets is the slider's, divided.
        {
            let (div_was, method_was, fit_was) =
                (self.coloring.iter_div, self.coloring.color_method, self.coloring.normalize_fit);
            self.coloring.color_method = crate::ColorMethod::Smooth;
            self.coloring.normalize_fit = false;
            self.coloring.iter_div = 8;
            let divided = self.view_metadata();
            let rate8 = self.color_cycle();
            self.coloring.iter_div = 1;
            let plain = self.view_metadata();
            let rate1 = self.color_cycle();
            let rt = self.load_view_metadata(&divided);
            let round_trip = rt.note().is_none() && self.coloring.iter_div == 8 && divided.contains("\niter_div=8\n");
            let unwritten = !plain.contains("iter_div") && plain == divided.replace("iter_div=8\n", "");
            self.load_view_metadata(&plain);
            let older_resets = self.coloring.iter_div == 1;
            self.coloring.iter_div = 8;
            let bare = "center_re=-0.75\ncenter_im=0.1\nzoom=10\n";
            self.load_view_metadata(bare);
            let bare_keeps = self.coloring.iter_div == 8;
            let low = self.load_view_metadata(&plain.replace("\ncycle=", "\niter_div=0\ncycle="));
            let low_ok = self.coloring.iter_div == 1 && low.clamped.contains(&"divide iterations");
            let high = self.load_view_metadata(&plain.replace("\ncycle=", "\niter_div=99999\ncycle="));
            let high_ok = self.coloring.iter_div == fractadyne_state::ITER_DIV_MAX
                && high.clamped.contains(&"divide iterations");
            let rate_ok = (rate8 * 8.0 - rate1).abs() <= 1.0e-6 * rate1;
            (self.coloring.iter_div, self.coloring.color_method, self.coloring.normalize_fit) =
                (div_was, method_was, fit_was);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "a view carries its iteration divisor".into(),
                params: "iter_div 8 → scramble → load; 1; an older view; a bare location; 0 and 99999".into(),
                result: format!(
                    "round trip {round_trip}, unwritten at 1 {unwritten}, older view resets {older_resets}, \
                         bare location keeps {bare_keeps}, clamped low {low_ok} high {high_ok}, rate {rate1:.5}/{rate8:.6}"
                ),
                threshold: "8 restored; no key at 1; reset to 1 by a view with cycle=; kept by one without; clamped 1..=10000 and reported; rate ÷ 8",
                pass: round_trip && unwritten && older_resets && bare_keeps && low_ok && high_ok && rate_ok,
            });
        }

        // A Custom view carries its formula — a multi-line source with a comment, and its
        // parameters — through the real writer and reader; and a view whose formula no longer
        // compiles says so and is NOT shown under whatever formula happened to be loaded.
        {
            let src = "t = sqr(z)\nz = t + p1*conj(t) + c ; hybrid";
            let made = crate::custom_formula::CustomFormula::compile(src, &[(0.25, -0.125)]).expect("compiles");
            let key = made.shader.key;
            self.custom = Some(std::sync::Arc::new(made));
            self.fractal = FractalKind::Custom;
            let blob = self.view_metadata();
            // Scramble: another formula, another family.
            self.custom =
                Some(std::sync::Arc::new(crate::custom_formula::CustomFormula::compile("z^3 + c", &[]).expect("compiles")));
            self.fractal = FractalKind::Mandelbrot;
            let rt = self.load_view_metadata(&blob);
            let back = self.custom.as_ref().map(|c| (c.source.clone(), c.params[0], c.shader.key));
            let round_trip = rt.note().is_none()
                && self.fractal == FractalKind::Custom
                && back == Some((src.to_string(), (0.25, -0.125), key));
            let broken = blob
                .lines()
                .map(|l| if l.starts_with("formula=") { "formula=z = z^2 +" } else { l })
                .collect::<Vec<_>>()
                .join("\n");
            self.fractal = FractalKind::Mandelbrot;
            let rb = self.load_view_metadata(&broken);
            let refused = self.fractal == FractalKind::Mandelbrot
                && rb.problems.iter().any(|p| p.contains("does not compile"));
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "a_custom_view_round_trips_its_formula".into(),
                params: "Custom view → scramble → load; then a broken formula line".into(),
                result: format!("round trip {round_trip}, broken one refused {refused}"),
                threshold: "formula, parameters and shader key restored; broken formula reported, view not switched",
                pass: round_trip && refused,
            });
            self.fractal = FractalKind::Mandelbrot;
        }

        // A Life view carries its universe: the rule, every cell (Generations states and negative
        // coordinates included) at the generation it holds, and the generation to run on to.
        {
            let pattern = fractadyne_core::life::parse_rle("#CXRLE Pos=-70,-3\nA2.BC$3.A$CBA!").expect("parses");
            let opened = self.life_open_view(pattern, "B2/S345/C4", "round trip".into(), 37, 37, true);
            let want = self.life.loaded.cells();
            let blob = self.view_metadata();
            let format3 = blob.lines().any(|l| l == "format_version=3");
            // Scramble: another pattern and rule, another family.
            self.life_open_library("Glider");
            self.fractal = FractalKind::Mandelbrot;
            let rt = self.load_view_metadata(&blob);
            let round_trip = rt.note().is_none()
                && self.fractal == FractalKind::Life
                && self.life.loaded.cells() == want
                && self.life.loaded.generation() == 37
                && self.life.loaded.rule().canonical() == "B2/S345/C4"
                && self.life.pattern_name == "round trip";
            // A view asking for a later generation runs on to it.
            let later = blob.lines().map(|l| if l.starts_with("generation=") { "generation=500" } else { l }).collect::<Vec<_>>().join("\n");
            let rl = self.load_view_metadata(&later);
            let runs_on = rl.note().is_none() && self.life.target == 500 && self.life.loaded.generation() == 37;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "a_life_view_round_trips_its_universe".into(),
                params: "Life view (Star Wars, 3 states, x < 0) → scramble → load; then generation=500".into(),
                result: format!("opened {}, format 3 {format3}, round trip {round_trip}, runs on {runs_on}", opened.is_ok()),
                threshold: "rule, cells, generation and name restored; format 3; target generation 500",
                pass: opened.is_ok() && format3 && round_trip && runs_on,
            });
            // The session keeps the universe whichever family is on screen, and restoring it
            // does not switch to it.
            let saved = self.life_lines();
            self.life_open_library("Glider");
            self.fractal = FractalKind::Mandelbrot;
            let restored = self.apply_life_lines(&saved, false);
            let kept = restored.is_ok()
                && self.fractal == FractalKind::Mandelbrot
                && self.life.loaded.cells() == want
                && self.life.loaded.rule().canonical() == "B2/S345/C4";
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "the session keeps the Life universe".into(),
                params: "life_lines → scramble → apply (not shown)".into(),
                result: format!("restored {restored:?}, cells/rule kept and view not switched: {kept}"),
                threshold: "cells and rule restored; family unchanged",
                pass: kept,
            });
            self.fractal = FractalKind::Mandelbrot;
        }

        // An L-system view carries its system (text with every command, escaped onto one
        // line), the fixed order, the angle override, the line width and the coloring.
        {
            let text = "name Round trip\nangle /7\nheading 12.5\ndraw G\naxiom F[+G]@IQ2\\30C3\nF = F-G<2+F\nG = GG\n";
            let opened = self.lsystem_open_text(text, "unnamed");
            self.lsystem.fixed_order = Some(5);
            self.lsystem.set_angle(Some(61.5));
            self.lsystem.width = 2.5;
            self.lsystem.colour = Some(fractadyne_core::lsystem::Colouring::Heading);
            let want = self.lsystem.system.clone();
            let blob = self.view_metadata();
            let format4 = blob.lines().any(|l| l == "format_version=4");
            let one_line = blob.lines().filter(|l| l.starts_with("lsystem=")).count() == 1;
            // Scramble: another system and settings, another family.
            self.lsystem_open_library("Hilbert curve");
            self.lsystem.width = 1.0;
            self.fractal = FractalKind::Mandelbrot;
            let rt = self.load_view_metadata(&blob);
            let l = &self.lsystem;
            let round_trip = rt.note().is_none()
                && self.fractal == FractalKind::LSystem
                && l.system == want
                && l.fixed_order == Some(5)
                && l.angle == Some(61.5)
                && l.width == 2.5
                && l.colour == Some(fractadyne_core::lsystem::Colouring::Heading);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "an_lsystem_view_round_trips_its_system".into(),
                params: "L-system view (every command, order 5, angle 61.5°, width 2.5, heading colors) → scramble → load".into(),
                result: format!("opened {}, format 4 {format4}, one line {one_line}, round trip {round_trip}", opened.is_ok()),
                threshold: "system, order, angle, width, coloring restored; format 4",
                pass: opened.is_ok() && format4 && one_line && round_trip,
            });
            let saved = self.lsystem_lines();
            self.lsystem_open_library("Koch curve");
            self.fractal = FractalKind::Mandelbrot;
            let restored = self.apply_lsystem_lines(&saved, false);
            let kept = restored.is_ok() && self.fractal == FractalKind::Mandelbrot && self.lsystem.system == want;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "the session keeps the L-system".into(),
                params: "lsystem_lines → scramble → apply (not shown)".into(),
                result: format!("restored {restored:?}, system kept and view not switched: {kept}"),
                threshold: "system restored; family unchanged",
                pass: kept,
            });
            self.lsystem = Default::default();
            self.fractal = FractalKind::Mandelbrot;
        }

        // Review 2026-11-16, findings 4, 6 and 8, through the real writer and reader:
        // - a dual view carries its layout and the Julia pane's own camera, and a Separate
        //   export's `_julia` file describes the Julia picture it holds;
        // - an export embeds the view it was STARTED on, not the live one (a deep export's
        //   reference builds for minutes while the user explores);
        // - a zoom or a Julia constant that is not a number is refused, and never written.
        {
            let saved = (self.dual, self.julia_mode, self.julia_c, self.dual_split, self.viewport.clone(), self.julia_viewport.clone());
            self.fractal = FractalKind::Mandelbrot;
            self.dual = true;
            self.julia_mode = false;
            self.julia_c = (-0.4, 0.6);
            self.dual_split = 0.4;
            self.viewport.center_x = fractadyne_core::parse_bf("-0.75").unwrap();
            self.viewport.center_y = fractadyne_core::parse_bf("0.1").unwrap();
            self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-40.0);
            self.julia_viewport.center_x = fractadyne_core::parse_bf("0.125").unwrap();
            self.julia_viewport.center_y = fractadyne_core::parse_bf("-0.25").unwrap();
            self.julia_viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-30.0);
            let blob = self.view_metadata();
            // Scramble: single view, the pane at home, another split.
            self.dual = false;
            self.dual_split = 0.5;
            self.julia_viewport.reset_to(0.0, 0.0);
            let rt = self.load_view_metadata(&blob);
            let pane_ok = self.dual
                && !self.julia_mode
                && (self.dual_split - 0.4).abs() < 1e-6
                && (fractadyne_core::to_f64(&self.julia_viewport.center_x) - 0.125).abs() < 1e-15
                && (fractadyne_core::to_f64(&self.julia_viewport.center_y) + 0.25).abs() < 1e-15
                && (self.julia_viewport.units_per_pixel.log2() + 30.0).abs() < 1e-9;
            let dual_ok = rt.note().is_none() && blob.contains("\ndual=1\n") && pane_ok;
            // Separate export: the `_julia` file is the Julia picture, a single Julia view at the pane.
            let meta = self.export_meta(&self.viewport.clone(), false, Some(&self.julia_viewport.clone()), crate::DualExport::Separate);
            let jfile = meta.julia.clone().unwrap_or_default();
            let separate_ok = meta.main.contains("\ndual=1\n")
                && jfile.contains("\njulia=1\n")
                && !jfile.contains("dual=")
                && crate::meta_get(&jfile, "center_re").starts_with("1.25");
            // The view an export was started on: another viewport than the live one.
            let mut pressed = self.viewport.clone();
            pressed.center_x = fractadyne_core::parse_bf("-1.25").unwrap();
            let pm = self.export_meta(&pressed, false, None, crate::DualExport::SideBySide);
            let pressed_ok = crate::meta_get(&pm.main, "center_re").starts_with("-1.25")
                && fractadyne_core::to_f64(&self.viewport.center_x) == -0.75;
            // Not a number: refused on reading (the zoom and the constant stay), never written.
            let (upp_was, c_was) = (self.viewport.units_per_pixel, self.julia_c);
            let nan = blob
                .lines()
                .map(|l| {
                    if l.starts_with("upp_log2=") {
                        "upp_log2=NaN"
                    } else if l.starts_with("julia_c_re=") {
                        "julia_c_re=inf"
                    } else {
                        l
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let nr = self.load_view_metadata(&nan);
            let nan_refused = self.viewport.units_per_pixel.log2() == upp_was.log2()
                && self.julia_c == c_was
                && nr.clamped.contains(&"zoom depth")
                && nr.clamped.contains(&"Julia constant");
            self.julia_c = (f64::NAN, 0.0);
            let unwritten = !self.view_metadata().contains("julia_c_re=");
            self.julia_c = c_was;
            (self.dual, self.julia_mode, self.julia_c, self.dual_split, self.viewport, self.julia_viewport) = saved;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "a dual view carries both panes".into(),
                params: "dual view → scramble → load; Separate export; a pressed view; NaN zoom and inf constant".into(),
                result: format!(
                    "dual round trip {dual_ok}, separate julia file {separate_ok}, pressed view {pressed_ok}, \
                         not-a-number refused {nan_refused}, never written {unwritten}"
                ),
                threshold: "layout + pane camera restored; _julia file = the Julia view; export = pressed view; NaN/inf refused and not written",
                pass: dual_ok && separate_ok && pressed_ok && nan_refused && unwritten,
            });
        }

        // ⛔A location imported from another renderer keeps the iteration count it asks for. The
        // .kfr importer clamped it to 50,000 while the Imagina one did not, so the corpus's
        // 1.2e148 .kfr, which asks 800,000, rendered every pixel at the cap (near-black) — and
        // the release check that compares the standard and accelerated builds on it compared two
        // black images. Both importers, through their real file readers: a count above the old
        // cap is kept, and one below the floor of 64 is raised to it. 5,000,000 also passes the
        // parsers' old 1,000,000 cap, under the app's own 10,000,000.
        {
            let dir = std::env::temp_dir().join(format!("fd-selftest-imports-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let (kfr, imagina) = (dir.join("asked.kfr"), dir.join("asked.txt"));
            let mut seen = Vec::new();
            let mut pass = true;
            for (asked, want) in [(800_000u32, 800_000u32), (5_000_000, 5_000_000), (20, 64)] {
                let wrote = std::fs::write(&kfr, format!("Re: -0.75\r\nIm: 0.1\r\nZoom: 1E30\r\nIterations: {asked}\r\n")).is_ok()
                    && std::fs::write(&imagina, format!("Location:\n\tSize: 2e-30\n\tRe: -0.75\n\tIm: 0.1\n\tIterations: {asked}\n")).is_ok();
                for (name, path) in [(".kfr", &kfr), ("Imagina", &imagina)] {
                    // Scramble first, so a load that leaves the count alone cannot pass.
                    self.render_cfg.max_iter = 1234;
                    self.render_cfg.auto_iter = true;
                    let loaded = if name == ".kfr" { self.load_kfr_file(path) } else { self.load_imagina_file(path) };
                    let ok = wrote && loaded.is_ok() && self.render_cfg.max_iter == want && !self.render_cfg.auto_iter;
                    pass &= ok;
                    seen.push(format!("{name} {}→{}", crate::grouped_count(f64::from(asked)), if loaded.is_ok() { crate::grouped_count(f64::from(self.render_cfg.max_iter)) } else { "refused".into() }));
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "an imported location keeps its iteration count".into(),
                params: ".kfr and Imagina text files asking 800,000, 5,000,000 and 20 iterations".into(),
                result: seen.join(", "),
                threshold: "800,000 and 5,000,000 kept and 20 raised to 64 by both importers; automatic iterations off",
                pass,
            });
            self.fractal = FractalKind::Mandelbrot;
        }

        // ⭐A custom view travels in EVERY format that carries a view, with a comment past
        // Latin-1 in its formula: that made the PNG export FAIL and the EXR export PANIC (both
        // containers are Latin-1), and "Tour from current view" wrote a tour the parser refused.
        // The view text must be ASCII (the formula escaped), come back verbatim from the real
        // PNG and EXR writers, and the generated tour must show the same formula; a built-in
        // view still writes format 1, so older builds read it as they always did.
        {
            let src = "t = sqr(z)\nz = t + p1*conj(t) + c ; √ hybrid, café 😀";
            let params = (0.25, -0.125);
            let made = crate::custom_formula::CustomFormula::compile(src, &[params]).expect("compiles");
            self.custom = Some(std::sync::Arc::new(made));
            self.fractal = FractalKind::Custom;
            let blob = self.view_metadata();
            // The formula lines (the notes field may hold Latin-1, which both containers take).
            let ascii = blob
                .lines()
                .filter(|l| l.starts_with("formula"))
                .all(|l| l.chars().all(|c| c.is_ascii() && !c.is_ascii_control()));
            let format2 = blob.lines().any(|l| l == "format_version=2");
            let restores = |app: &mut Self, text: Option<String>| -> bool {
                let Some(text) = text else { return false };
                app.custom = None;
                app.fractal = FractalKind::Mandelbrot;
                let r = app.load_view_metadata(&text);
                r.note().is_none()
                    && app.fractal == FractalKind::Custom
                    && app.custom.as_ref().is_some_and(|c| c.source == src && c.params[0] == params)
            };
            let dir = std::env::temp_dir().join(format!("fd-selftest-formats-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let (png, exr) = (dir.join("custom.png"), dir.join("custom.exr"));
            let pixels = vec![0.5f32; 4 * 4 * 4];
            let png_ok = fractadyne_export::write_png(&png, 4, 4, &pixels, Some(&blob)).is_ok()
                && restores(self, fractadyne_export::read_png_metadata(&png).ok().flatten());
            let exr_ok = fractadyne_export::write_exr(&exr, 4, 4, &pixels, Some(&blob)).is_ok()
                && restores(self, fractadyne_export::read_exr_metadata(&exr).ok().flatten());
            let (jpg, gif, avif) = (dir.join("custom.jpg"), dir.join("custom.gif"), dir.join("custom.avif"));
            let jpg_ok = fractadyne_export::write_jpeg(&jpg, 4, 4, &pixels, Some(&blob), 90).is_ok()
                && restores(self, fractadyne_export::read_jpeg_metadata(&jpg).ok().flatten());
            let gif_ok = fractadyne_export::write_gif(&gif, 4, 4, &pixels, Some(&blob), 16, true).is_ok()
                && restores(self, fractadyne_export::read_gif_metadata(&gif).ok().flatten());
            let avif_ok = fractadyne_export::write_avif(&avif, 4, 4, &pixels, Some(&blob), 85).is_ok()
                && restores(self, fractadyne_export::read_avif_metadata(&avif).ok().flatten());
            let _ = std::fs::remove_dir_all(&dir);
            // The tour: "Tour from current view", parsed back by the tour reader.
            let tour_ok = restores(self, Some(blob.clone())) && {
                let text = self.build_dive_script("", 5.0);
                match crate::scripting::parse_tour_text(&text) {
                    Ok(pb) => {
                        let s = pb.sample(0.0);
                        s.fractal == FractalKind::Custom
                            && s.custom.as_ref().is_some_and(|c| c.source == src && c.params[0] == params)
                    }
                    Err(e) => {
                        eprintln!("[selftest] the generated tour does not parse: {e}");
                        false
                    }
                }
            };
            self.fractal = FractalKind::Mandelbrot;
            let plain1 = self.view_metadata().lines().any(|l| l == "format_version=1");
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "View format",
                name: "a_custom_view_travels_in_every_format".into(),
                params: "formula with a √ / é / emoji comment: view text, PNG, EXR, JPG, AVIF, GIF, tour".into(),
                result: format!(
                    "ASCII {ascii}, format 2 {format2}; PNG {png_ok}, EXR {exr_ok}, JPG {jpg_ok}, AVIF {avif_ok}, GIF {gif_ok}, tour {tour_ok}; built-in view format 1 {plain1}"
                ),
                threshold: "all true",
                pass: ascii && format2 && png_ok && exr_ok && jpg_ok && avif_ok && gif_ok && tour_ok && plain1,
            });
        }

        // ⭐A coordinate ENTERED AS AN EXPRESSION travels with the view and is re-derived on
        // load, so a reopened file can be zoomed deeper than it was saved without the center
        // freezing at the digits a plain decimal would carry. Round-tripped through the real
        // writer and reader; the center must come back as `1/3` to far more than the ~15 digits
        // a shallow decimal holds.
        self.center_expr = crate::CenterExpr::capture(
            "1/3", "0",
            fractadyne_core::parse_bf_prec("1/3", 300).unwrap(),
            fractadyne_core::parse_bf_prec("0", 300).unwrap(),
            300,
        );
        self.viewport.center_x = fractadyne_core::parse_bf_prec("1/3", 300).unwrap();
        self.viewport.center_y = fractadyne_core::parse_bf_prec("0", 300).unwrap();
        self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-200.0);
        self.viewport.precision = fractadyne_core::precision_for_octaves(200);
        let xblob = self.view_metadata();
        let has_expr_key = xblob.contains("center_re_expr=1/3");
        self.viewport.center_x = fractadyne_core::parse_bf("0.5").unwrap();
        self.center_expr = None;
        let xr = self.load_view_metadata(&xblob);
        let third = fractadyne_core::parse_bf_prec("1/3", 400).unwrap();
        let x_err = fractadyne_core::to_f64(&fractadyne_core::bf_sub(
            &self.viewport.center_x, &third, 400,
        )).abs();
        let expr_rt_ok =
            xr.note().is_none() && has_expr_key && self.center_expr.is_some() && x_err < 1.0e-30;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "coordinate expression round-trips".into(),
            params: "center_re_expr=1/3 → save → scramble → load".into(),
            result: format!("has key {has_expr_key}, kept {}, |c−1/3| {x_err:.2e}", self.center_expr.is_some()),
            threshold: "key written; expression kept; center re-derived (|c−1/3| < 1e-30)",
            pass: expr_rt_ok,
        });

        // ⭐The reader must re-derive the expression at the VIEW'S precision, not trust a short
        // decimal beside it: a deep file whose `center_re` holds only 10 digits but carries the
        // exact expression must reconstruct the center to the depth, and a saved offset must be
        // re-applied on top of the re-derived anchor.
        let deep_expr = "app=Fractadyne\nformat_version=1\ncenter_re=0.3333333333\ncenter_im=0\n\
                             center_re_expr=1/3\ncenter_im_expr=0\nupp_log2=-400\n";
        let _ = self.load_view_metadata(deep_expr);
        let third_deep = fractadyne_core::parse_bf_prec("1/3", 600).unwrap();
        let deep_err = fractadyne_core::to_f64(&fractadyne_core::bf_sub(
            &self.viewport.center_x, &third_deep, 600,
        )).abs();
        let off_blob = "app=Fractadyne\nformat_version=1\ncenter_re=0\ncenter_im=0\n\
                            center_re_expr=1/3\ncenter_im_expr=0\ncenter_re_offset=1e-40\n\
                            center_im_offset=0\nupp_log2=-200\n";
        let _ = self.load_view_metadata(off_blob);
        let want = fractadyne_core::bf_add(
            &fractadyne_core::parse_bf_prec("1/3", 400).unwrap(),
            &fractadyne_core::parse_bf_prec("1e-40", 400).unwrap(),
            400,
        );
        let off_err = fractadyne_core::to_f64(&fractadyne_core::bf_sub(
            &self.viewport.center_x, &want, 400,
        )).abs();
        // A shallow decimal center sits ~1e-10 from 1/3, and a dropped offset ~1e-40 away — both
        // far above these bars, so a regression to either shows up here.
        let deep_ok = deep_err < 1.0e-40 && off_err < 1.0e-60;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "expression re-derived at view precision + offset".into(),
            params: "deep view, 10-digit center_re, exact expr; anchor + 1e-40 offset".into(),
            result: format!("|c−1/3| {deep_err:.2e}; |c−(1/3+1e-40)| {off_err:.2e}"),
            threshold: "re-derived deep (< 1e-40) and offset applied (< 1e-60)",
            pass: deep_ok,
        });
        // ⭐The LIVE hook `update()` runs every frame: while the center still sits on the
        // expression's point, a deeper zoom re-derives it to the precision that depth needs;
        // once panned off, it neither re-derives nor drops (the offset is materialized at save
        // time). Drive `refresh_center_expr` directly — selftest has no frame loop.
        self.viewport.center_x = fractadyne_core::parse_bf_prec("1/3", 100).unwrap();
        self.viewport.center_y = fractadyne_core::parse_bf_prec("0", 100).unwrap();
        self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-400.0);
        self.viewport.precision = fractadyne_core::precision_for_octaves(400);
        self.center_expr = crate::CenterExpr::capture(
            "1/3", "0",
            self.viewport.center_x.clone(), self.viewport.center_y.clone(), 100,
        );
        self.refresh_center_expr(); // on-point, view now far deeper than 100 bits → re-derives
        let live_third = fractadyne_core::parse_bf_prec("1/3", 700).unwrap();
        let live_err = fractadyne_core::to_f64(&fractadyne_core::bf_sub(
            &self.viewport.center_x, &live_third, 700,
        )).abs();
        let grew = self.center_expr.as_ref().map(|c| c.prec).unwrap_or(0) > 400;
        // Pan off the point: the hook must NOT re-derive (center stays where the pan left it) and
        // must NOT drop the anchor (kept so the offset can be written at save time).
        self.viewport.center_x = fractadyne_core::bf_add(
            &self.viewport.center_x,
            &fractadyne_core::parse_bf_prec("0.01", 700).unwrap(),
            700,
        );
        let moved = self.viewport.center_x.clone();
        self.refresh_center_expr();
        let held = self.center_expr.is_some()
            && fractadyne_core::bf_sub(&self.viewport.center_x, &moved, 700).is_zero();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "live zoom re-derives on-point, holds off-point".into(),
            params: "on-point deep zoom, then pan; refresh_center_expr()".into(),
            result: format!("grew {grew}, |c−1/3| {live_err:.2e}, held-off-point {held}"),
            threshold: "re-derived deep on-point (< 1e-40); unchanged + kept off-point",
            pass: grew && live_err < 1.0e-40 && held,
        });

        // ⭐The exact-points menu (`EXPRESSION_POI`): the main-cardioid bulb roots, given as
        // transcendental expressions. Verify each evaluates to a point genuinely ON the cardioid
        // boundary — where the fixed point z=(1−√(1−4c))/2 has multiplier |2z|=1 — and that each
        // is kept as an expression (never a bare decimal). A typo in a formula moves the point
        // off the boundary and fails here rather than shipping a menu item that lands on nothing.
        let z0 = fractadyne_core::parse_bf("0").unwrap();
        let mut worst_mult = 0.0_f64;
        let mut poi_all_expr = true;
        for (_, re, im, _) in crate::EXPRESSION_POI {
            let cr = fractadyne_core::to_f64(&fractadyne_core::parse_bf_prec(re, 256).unwrap());
            let ci = fractadyne_core::to_f64(&fractadyne_core::parse_bf_prec(im, 256).unwrap());
            // w = 1 − 4c; principal complex √; multiplier μ = 2z = 1 − √w, and |μ| = 1 on the
            // cardioid boundary.
            let (wa, wb) = (1.0 - 4.0 * cr, -4.0 * ci);
            let r = wa.hypot(wb);
            let sr = ((r + wa) * 0.5).max(0.0).sqrt();
            let si = wb.signum() * ((r - wa) * 0.5).max(0.0).sqrt();
            worst_mult = worst_mult.max(((1.0 - sr).hypot(si) - 1.0).abs());
            poi_all_expr &=
                crate::CenterExpr::capture(re, im, z0.clone(), z0.clone(), 64).is_some();
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "exact bulb-root expressions land on the cardioid".into(),
            params: format!("{} EXPRESSION_POI entries; |2z| at each", crate::EXPRESSION_POI.len()),
            result: format!("worst ||μ|−1| {worst_mult:.2e}; all kept as expressions {poi_all_expr}"),
            threshold: "on the boundary (< 1e-9) and every point preserved as an expression",
            pass: worst_mult < 1.0e-9 && poi_all_expr,
        });
        self.center_expr = None;

        // A newer format_version must be detected (not silently consumed).
        let newer = "app=Fractadyne\nformat_version=999\ncenter_re=-0.5\ncenter_im=0\nupp_log2=-3\n";
        let nr = self.load_view_metadata(newer);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "newer format_version flagged".into(),
            params: "format_version=999".into(),
            result: nr.note().unwrap_or_else(|| "NOT flagged".into()),
            threshold: "newer == Some(999)",
            pass: nr.newer == Some(999),
        });

        // Hostile numeric fields must be clamped (DoS / runaway work) AND reported.
        let hostile = "app=Fractadyne\nformat_version=1\ncenter_re=-0.5\ncenter_im=0\n\
                           upp_log2=-1e30\nmax_iter=4000000000\naa=9999\ncycle=inf\noffset=NaN\n\
                           bogus_field=42\n";
        let hr = self.load_view_metadata(hostile);
        let clamped = (1..=10_000_000).contains(&self.render_cfg.max_iter)
            && (1..=16).contains(&self.render_cfg.aa)
            && self.viewport.units_per_pixel.log2().is_finite()
            && self.viewport.units_per_pixel.log2() >= -3.4e7 - 1.0
            && self.coloring.cycle.is_finite()
            && self.coloring.offset.is_finite()
            && hr.clamped.len() >= 4 // zoom depth, max_iter, aa, cycle, offset
            // ⭐The report now names the LINE too ("bogus_field (line 10)"), so match the
            // key rather than the whole rendered string.
            && hr.unknown.iter().any(|u| u.starts_with("bogus_field"));
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "hostile fields clamped + reported".into(),
            params: "upp_log2=-1e30, max_iter=4e9, aa=9999, cycle=inf, bogus_field".into(),
            result: format!(
                "iter {} aa {} upp_log2 {:.2e}; clamped [{}]; unknown [{}]",
                self.render_cfg.max_iter, self.render_cfg.aa, self.viewport.units_per_pixel.log2(),
                hr.clamped.join(", "), hr.unknown.join(", ")
            ),
            threshold: "clamped & finite; report lists clamped + unknown",
            pass: clamped,
        });

        // The custom gradient travels WITH the view. Before this field, a `.fdn` saved on a
        // hand-built gradient carried only `palette=<index>`, so reopening it landed on
        // whichever preset sat at that index: the geometry survived and the color did not.
        // Round-tripped through the real writer and reader, not just the codec.
        let palette_was = (
            self.coloring.custom_segments.clone(),
            self.coloring.custom_palette.clone(),
            self.coloring.use_custom_palette,
            self.coloring.custom_palette_flat,
        );
        let rich = vec![
            fractadyne_state::PaletteSegment {
                left: 0.0, mid: 0.113_712_3, right: 0.25,
                left_color: [0.0, 0.0, 0.0, 1.0],
                right_color: [0.937_254_9, 0.203_921_6, 0.101_960_8, 1.0],
                blend: 1, space: 1, blend_params: [0.0; 4],
            },
            fractadyne_state::PaletteSegment {
                left: 0.25, mid: 0.9, right: 1.0,
                left_color: [0.937_254_9, 0.203_921_6, 0.101_960_8, 1.0],
                right_color: [0.043_137_3, 0.180_392_2, 0.941_176_4, 1.0],
                blend: 5, space: 0, blend_params: [0.17, 0.67, 0.83, 0.33],
            },
        ];
        self.coloring.custom_segments = rich.clone();
        self.coloring.use_custom_palette = true;
        self.coloring.custom_palette_flat = false;
        let cblob = self.view_metadata();
        // Scramble: back to a preset, gradient forgotten — exactly the state a fresh launch
        // would be in when the file is opened.
        self.coloring.custom_segments.clear();
        self.coloring.use_custom_palette = false;
        let cr = self.load_view_metadata(&cblob);
        let back = self.coloring.custom_segments.clone();
        // ⭐Name the first field that differs. A bare "did not round-trip" sends the next
        // person back to a debugger for something the check already knows.
        let mut diff: Option<String> = None;
        for (i, (a, b)) in back.iter().zip(rich.iter()).enumerate() {
            for (f, ok) in [
                ("left", a.left == b.left),
                ("mid", a.mid == b.mid),
                ("right", a.right == b.right),
                ("left_color", a.left_color == b.left_color),
                ("right_color", a.right_color == b.right_color),
                ("blend", a.blend == b.blend),
                ("space", a.space == b.space),
                ("blend_params", b.blend != 5 || a.blend_params == b.blend_params),
            ] {
                if !ok && diff.is_none() {
                    diff = Some(format!("seg {i} {f}: {a:?} vs {b:?}"));
                }
            }
        }
        let same = back.len() == rich.len()
            && back.iter().zip(rich.iter()).all(|(a, b)| {
                a.left == b.left && a.mid == b.mid && a.right == b.right
                    && a.left_color == b.left_color && a.right_color == b.right_color
                    && a.blend == b.blend && a.space == b.space
                    // ⚠`blend_params` is meaningful ONLY for kind 5. Every other kind
                    // normalizes it to `BEZIER_IDENTITY` on the way through `Blend`, so
                    // demanding it round-trip on a Curved segment would be asserting that a
                    // field nothing reads keeps a value nothing wrote.
                    && (b.blend != 5 || a.blend_params == b.blend_params)
            });
        let embed_ok = cr.note().is_none() && same && self.coloring.use_custom_palette
            && !self.coloring.custom_palette.is_empty();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "custom gradient round-trips in the view".into(),
            params: "2 segments: off-center mid, Bézier blend, HSV space, alpha".into(),
            result: match diff.clone().or_else(|| cr.note().map(|n| format!("note: {n}"))) {
                Some(d) => format!("MISMATCH {d}"),
                None => format!(
                    "{} segments back, custom {}, {} derived stops",
                    back.len(),
                    self.coloring.use_custom_palette,
                    self.coloring.custom_palette.len()
                ),
            },
            threshold: "every field bit-identical; custom palette re-selected",
            pass: embed_ok,
        });

        // ⛔⭐⭐**Every key the WRITER emits must be one the READER knows.** `palette_custom`
        // was added to the writer and its own load branch, and both worked — but the key was
        // missing from `KNOWN_VIEW_KEYS`, so every load reported "ignored unknown field(s):
        // palette_custom" about a field it had just honored. Nothing else could see that: the
        // gradient arrived correctly and the warning was cosmetic-looking noise. This check
        // exists so the NEXT field added to the writer cannot repeat it.
        let unknown_emitted: Vec<String> = cblob
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, _)| k.to_string())
            .filter(|k| !crate::export::KNOWN_VIEW_KEYS.contains(&k.as_str()))
            .collect();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "every emitted key is a known key".into(),
            params: format!("{} keys written", cblob.lines().count()),
            result: if unknown_emitted.is_empty() {
                "all known".into()
            } else {
                format!("writer emits unknown: {}", unknown_emitted.join(", "))
            },
            threshold: "writer ⊆ KNOWN_VIEW_KEYS",
            pass: unknown_emitted.is_empty(),
        });

        // ⚠⚠And the field must be ABSENT on a preset view. A `palette_custom=` written for
        // every export would bloat every PNG's metadata and, worse, would pin a stale gradient
        // onto files whose author was using a preset.
        self.coloring.use_custom_palette = false;
        let preset_blob = self.view_metadata();
        let absent = !preset_blob.contains("palette_custom");
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "preset views carry no embedded gradient".into(),
            params: "use_custom_palette = false".into(),
            result: if absent { "absent".into() } else { "PRESENT".to_string() },
            threshold: "no palette_custom key",
            pass: absent,
        });

        // A corrupt gradient must leave the live palette ALONE and say so — not render a
        // color nobody chose. The shape here parses as numbers but does not cover 0..1.
        self.coloring.custom_segments = rich.clone();
        self.coloring.use_custom_palette = true;
        let bad = "app=Fractadyne\nformat_version=1\ncenter_re=-0.5\ncenter_im=0\n\
                       palette_custom=0.3,0.5,0.9,0,0,0,1,1,1,1,1,0,0,0,0,0,0\n";
        let br = self.load_view_metadata(bad);
        let kept = self.coloring.custom_segments == rich
            && br.clamped.contains(&"custom palette");
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "View format",
            name: "a corrupt gradient is refused, not applied".into(),
            params: "palette_custom spanning 0.3..0.9".into(),
            result: format!(
                "{} segments kept; clamped [{}]",
                self.coloring.custom_segments.len(), br.clamped.join(", ")
            ),
            threshold: "live gradient untouched + reported clamped",
            pass: kept,
        });

        // ⚠⚠Put the palette back. These checks install a gradient to prove it travels, and a
        // later check ("gradient-edit-changes-the-image") renders a preset and then edits ONE
        // stop — with our gradient still live it saw no change and failed, which is a leak in
        // this block, not a defect in that one.
        self.coloring.custom_segments = palette_was.0;
        self.coloring.custom_palette = palette_was.1;
        self.coloring.use_custom_palette = palette_was.2;
        self.coloring.custom_palette_flat = palette_was.3;
    }
}
