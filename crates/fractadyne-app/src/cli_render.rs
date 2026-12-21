//! Applying the parsed command line's render settings (`apply_cli_render`).

use super::*;

impl FractadyneApp {
    /// Configure the view from `--render` CLI options (fractal / center / zoom / size
    /// / iterations / julia / palette). The actual render happens on the first frame.
    pub(crate) fn apply_cli_render(&mut self, args: &[String]) {
        let val = |name: &str| -> Option<&String> {
            args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
        };
        let two = |name: &str| -> Option<(&String, &String)> {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| Some((args.get(i + 1)?, args.get(i + 2)?)))
        };
        if let Some(name) = val("--fractal") {
            match FractalKind::from_name(name) {
                Some(k) => self.fractal = k,
                None => {
                    eprintln!("fractadyne: --fractal: unknown family \"{name}\".");
                    crate::exit(2)
                }
            }
        }
        // `--formula "<step>"` [`--formula-params "re,im;re,im"`]: a custom formula, shown (implies
        // `--fractal Custom`). One that does not compile is an error, never a quiet fallback.
        if let Some(src) = val("--formula") {
            let params = match val("--formula-params") {
                None => Vec::new(),
                Some(p) => custom_formula::parse_params_line(p).unwrap_or_else(|| {
                    eprintln!("fractadyne: --formula-params: expected \"re,im;re,im;…\", got \"{p}\".");
                    crate::exit(2)
                }),
            };
            let slice = formula_slice::Slice::from_text(val("--formula-slice").map_or("", |s| s.as_str())).unwrap_or_else(|e| {
                eprintln!("fractadyne: --formula-slice: {e} (expected \"p1;slope re,im;anchor re,im\", or \"start;…;start re,im\").");
                crate::exit(2)
            });
            match custom_formula::CustomFormula::compile_sliced(src, &params, slice) {
                Ok(c) => {
                    calibration::set_custom_factor(c.shader.cost_factor);
                    self.custom = Some(std::sync::Arc::new(c));
                    self.fractal = FractalKind::Custom;
                }
                Err(e) => {
                    eprintln!("fractadyne: --formula: {e}");
                    crate::exit(2)
                }
            }
        } else if val("--formula-slice").is_some() {
            // Never ignored: without its formula it would draw something else.
            eprintln!("fractadyne: --formula-slice needs --formula \"<step>\".");
            crate::exit(2)
        } else if self.fractal == FractalKind::Custom && self.custom.is_none() {
            eprintln!("fractadyne: --fractal Custom needs --formula \"<step>\" (or a saved custom formula).");
            crate::exit(2)
        }
        self.julia_mode = self.fractal.supports_julia() && args.iter().any(|a| a == "--julia");
        if let Some((re, im)) = two("--julia-c") {
            self.julia_c = (
                arg_parse::<f64>("--julia-c", re, "a number"),
                arg_parse::<f64>("--julia-c", im, "a number"),
            );
        }
        // (The masses, `--mass` and `--mass-falloff`: `apply_cli_masses`, for every launch.)
        // --size: a bare width (`1920`) or `WIDTHxHEIGHT` (`5120x2160`). Set the viewport dimensions
        // *before* the center/zoom below — magnification is defined relative to the viewport height —
        // and drive the export width. A bare width keeps the current aspect.
        let (size_w, size_h) = val("--size").map(|s| arg_size("--size", s)).unwrap_or((None, None));
        if let Some(w) = size_w {
            let w = w.clamp(16, 16384);
            self.export.width = w;
            let h = size_h.map(|h| h.clamp(16, 16384)).unwrap_or_else(|| {
                ((w as f64) * self.viewport.height_px / self.viewport.width_px.max(1.0))
                    .round()
                    .clamp(16.0, 16384.0) as u32
            });
            self.viewport.width_px = w as f64;
            self.viewport.height_px = h as f64;
            // A HEIGHT given is the image's (`cli::cli_export_aspect`): the session's Export aspect
            // replaced it without a word (2026-12-03: a saved 16:9 turned `--size 640x400` into
            // 640x360). A CLI render never saves the session, so the user's own aspect is untouched.
            self.export.aspect = crate::cli::cli_export_aspect(size_h, &self.export.aspect);
        }
        // `--zoom-log2 L` sets magnification = 2^L directly. `--zoom` takes a magnification
        // string and goes through `parse_zoom_to_log2` — the SAME parser the go-to field uses,
        // which accepts grouped digits, a FRACTIONAL exponent ("1.0e23.9") and magnitudes past
        // f64 range. It used to be a bare `s.parse::<f64>().ok().unwrap_or(1.0)`, and both of
        // that line’s failure modes were silent: "1.0e23.9" does not parse as f64, so the run
        // fell back to 1× and rendered the WHOLE SET with exit status 0 (this is what the
        // benchmark kit’s zoom-sequence lane was measuring against), while "4.6e1105" parses
        // to +inf, which is the blank-frame class fixed in beta.125. A value we cannot read is
        // now FATAL: the alternative is a render that looks perfectly fine and is of somewhere
        // else entirely.
        // The zoom is read BEFORE the center: the center is parsed at the view's precision (see
        // `arg_center`).
        let log2mag: Option<f64> = if let Some(l) = val("--zoom-log2").map(|s| arg_parse::<f64>("--zoom-log2", s, "a number")) {
            Some(l)
        } else if let Some(z) = val("--zoom") {
            match parse_zoom_to_log2(z) {
                Some(l2) => Some(l2),
                None => {
                    eprintln!(
                        "fractadyne: --zoom: cannot read \"{z}\" as a magnification. Write \
                         it as a positive number, optionally in scientific notation — 7.9e23, \
                         1e1105, or 1.0e23.9 for a fractional exponent."
                    );
                    crate::exit(2);
                }
            }
        } else {
            None
        };
        // Center: explicit (at the view's precision) or the fractal's default.
        let center = two("--center").map(|(xs, ys)| arg_center("--center", xs, ys, log2mag.unwrap_or(0.0)));
        let (cx, cy) = center.unwrap_or_else(|| {
            let (dx, dy) = self.fractal.default_center();
            (
                fractadyne_core::BigFloat::from_f64(dx, 64),
                fractadyne_core::BigFloat::from_f64(dy, 64),
            )
        });
        match log2mag {
            Some(l2) => self.viewport.set_center_log2mag(cx, cy, l2),
            None => self.viewport.set_center_mag(cx, cy, 1.0),
        }
        // The view's rotation (design/view-rotation.md): the picture turned counterclockwise.
        if let Some(d) = val("--rotate").map(|s| arg_parse::<f64>("--rotate", s, "a number of degrees")) {
            self.viewport.rotation = fractadyne_core::wrap_rotation(d);
        }
        if let Some(ss) = val("--ss").map(|s| arg_parse::<u32>("--ss", s, "a whole number")) {
            self.export.ss = ss.clamp(1, 8);
        }
        if let Some(it) = val("--iter").map(|s| arg_parse::<u32>("--iter", s, "a whole number")) {
            // An explicit CLI count is honored (the validation corpus renders fixed-iteration
            // frames up to the millions); the ceiling only guards against absurd typos — the real
            // practical bound is the reference-build time, which is the caller's choice to spend.
            self.render_cfg.max_iter = it.clamp(16, 100_000_000);
            self.render_cfg.auto_iter = false;
        }
        // A palette's id, its name, or an older build's number for it. An unknown one is fatal, as
        // every option is (`arg_token`): it used to be clamped to the last preset, and a render then
        // came out in a palette nobody asked for.
        if let Some(p) = val("--palette").map(|s| {
            arg_token("--palette", s, fractadyne_color::preset_by_spec, "a palette such as lunar-new-year (or its number)")
        }) {
            self.coloring.palette_idx = p;
            // A preset overrides any persisted binary/duotone/custom palette.
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
            self.coloring.use_custom_palette = false;
        }
        // ⭐**`--palette-map` is what makes the import verifiable.** `design/palette-import.md` §7
        // sets the bar at "render through the imported palette and compare against the source
        // application's own render of the same palette" — which needs a headless render through a
        // `.map`, not a GUI click. `--palette-map-smooth` blends the same entries instead of
        // banding them, so both readings can be compared against the same fixture.
        if let Some(path) = val("--palette-map") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-map: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let m = fractadyne_color::import::parse_map(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-map: \"{path}\" is not a .map palette — {e}");
                crate::exit(2)
            });
            let n = m.colors.len();
            self.coloring.custom_palette = m
                .colors
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                    [pos, c[0], c[1], c[2]]
                })
                .collect();
            self.coloring.custom_palette_flat = !args.iter().any(|a| a == "--palette-map-smooth");
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // ⭐`--palette-ugr` needs a NAME as well as a file, because a `.ugr` holds many gradients.
        // Without one the first is used and the run SAYS so — silently picking one of dozens and
        // reporting nothing is how a scripted comparison ends up measuring the wrong palette.
        if let Some(path) = val("--palette-ugr") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ugr: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let gs = fractadyne_color::import::parse_ugr(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ugr: \"{path}\" is not a .ugr palette file — {e}");
                crate::exit(2)
            });
            let g = match val("--palette-ugr-name") {
                Some(want) => gs
                    .iter()
                    .find(|g| {
                        g.name.eq_ignore_ascii_case(want)
                            || g.title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(want))
                    })
                    .unwrap_or_else(|| {
                        let names: Vec<&str> = gs.iter().map(|g| g.name.as_str()).collect();
                        eprintln!(
                            "fractadyne: --palette-ugr-name: no gradient called \"{want}\" in \"{path}\". It contains: {}",
                            names.join(", ")
                        );
                        crate::exit(2)
                    }),
                None => {
                    if gs.len() > 1 {
                        eprintln!(
                            "fractadyne: --palette-ugr: \"{path}\" holds {} gradients; using \"{}\". Pass --palette-ugr-name to choose another.",
                            gs.len(),
                            gs[0].name
                        );
                    }
                    &gs[0]
                }
            };
            self.coloring.custom_palette = g
                .to_gradient()
                .to_stops()
                .into_iter()
                .map(|(pos, c)| [pos, c[0], c[1], c[2]])
                .collect();
            self.coloring.custom_palette_flat = false;
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // ⭐The lossless one: a `.ggr` segment IS a model segment, so this stores segments rather
        // than stops and no midpoint, blend curve or hue sweep is approximated on the way in.
        if let Some(path) = val("--palette-ggr") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ggr: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let g = fractadyne_color::import::parse_ggr(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ggr: \"{path}\" is not a .ggr gradient — {e}");
                crate::exit(2)
            });
            self.set_custom_segments(&g);
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // A swatch list: no positions, no interpolation semantics, so evenly spaced and linear.
        // ⚠BINARY — read as bytes; `read_to_string` would reject it as invalid UTF-8.
        if let Some(path) = val("--palette-ase") {
            let bytes = std::fs::read(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ase: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let colors = fractadyne_color::import::parse_ase(&bytes).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ase: \"{path}\" is not a .ase swatch list — {e}");
                crate::exit(2)
            });
            let used = fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
            let n = used.len();
            self.coloring.custom_palette = used
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                    [pos, c[0], c[1], c[2]]
                })
                .collect();
            self.coloring.custom_palette_flat = false;
            self.rebuild_segments_from_palette();
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        if args.iter().any(|a| a == "--binary") {
            self.coloring.use_binary = true;
            self.coloring.use_duotone = false;
            self.coloring.use_custom_palette = false;
        }
        if args.iter().any(|a| a == "--light") {
            self.effects.light = true;
        }
        if let Some(a) =
            val("--light-angle").map(|s| arg_parse::<f32>("--light-angle", s, "a number of degrees"))
        {
            // Degrees, as the panel shows them (user, 2026-11-28; radians before), into the panel's
            // turn, 0 to 360.
            if a.is_finite() {
                self.effects.light_angle = a.rem_euclid(360.0);
            }
        }
        if args.iter().any(|a| a == "--de") {
            self.effects.de = true;
        }
        // The panel's coloring sliders, each limited to its slider's range. A value outside it is
        // fatal, as for `--iter-div`: the app can never show it, so clamping it quietly would
        // render something other than what was asked for. A setting for an effect that is off
        // changes no pixel, so it says so.
        let ranged = |name: &str, range: std::ops::RangeInclusive<f32>| -> Option<f32> {
            val(name).map(|s| {
                let v = arg_parse::<f32>(name, s, "a number");
                if !range.contains(&v) {
                    eprintln!(
                        "fractadyne: {name}: {v} is out of range; use {} to {}.",
                        range.start(),
                        range.end()
                    );
                    crate::exit(2)
                }
                v
            })
        };
        if let Some(c) = ranged("--cycle", slider_range::CYCLE) {
            self.coloring.cycle = c;
        }
        if let Some(o) = ranged("--offset", slider_range::OFFSET) {
            self.coloring.offset = o;
        }
        let light_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --light (relief lighting is off).");
        let glow_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --de (the distance glow is off).");
        if val("--light-angle").is_some() && !self.effects.light {
            light_off("--light-angle");
        }
        if let Some(h) = ranged("--light-height", slider_range::LIGHT_HEIGHT) {
            self.effects.light_height = h;
            if !self.effects.light {
                light_off("--light-height");
            }
        }
        // The relief's surface and highlight (coloring plan C5).
        if args.iter().any(|a| a == "--light-steep") {
            self.effects.light_steep = true;
            if !self.effects.light {
                light_off("--light-steep");
            }
        }
        let steep_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --light-steep (the relief has one slope everywhere).");
        if let Some(v) = ranged("--light-steep-px", slider_range::RELIEF_STEEP_PX) {
            self.effects.light_steep_px = v;
            if !self.effects.light_steep {
                steep_off("--light-steep-px");
            }
        }
        if let Some(v) = ranged("--light-highlight", slider_range::RELIEF_HIGHLIGHT) {
            self.effects.light_highlight = v;
            if !self.effects.light_steep {
                steep_off("--light-highlight");
            }
        }
        if let Some(v) = ranged("--light-shininess", slider_range::RELIEF_SHININESS) {
            self.effects.light_shininess = v;
            if !self.effects.light_steep {
                steep_off("--light-shininess");
            }
        }
        if let Some(text) = val("--light-highlight-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.light_highlight_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --light-highlight-color: \"{text}\" is not three numbers from 0 to 1, such as 1,0.9,0.7.");
                    crate::exit(2)
                }
            }
            if !self.effects.light_steep {
                steep_off("--light-highlight-color");
            }
        }
        if let Some(s) = ranged("--glow-strength", slider_range::GLOW_STRENGTH) {
            self.effects.de_strength = s;
            if !self.effects.de {
                glow_off("--glow-strength");
            }
        }
        if let Some(w) = ranged("--glow-width", slider_range::GLOW_WIDTH) {
            self.effects.de_width = w;
            if !self.effects.de {
                glow_off("--glow-width");
            }
        }
        // Edge shading (coloring plan C3).
        if args.iter().any(|a| a == "--edge") {
            self.effects.edge = true;
        }
        if args.iter().any(|a| a == "--edge-inside") {
            self.effects.edge = true;
            self.effects.edge_inside = true;
        }
        let edge_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --edge (edge shading is off).");
        if let Some(w) = ranged("--edge-width", slider_range::EDGE_WIDTH) {
            self.effects.edge_width = w;
            if !self.effects.edge {
                edge_off("--edge-width");
            }
        }
        if let Some(s) = ranged("--edge-strength", slider_range::EDGE_STRENGTH) {
            self.effects.edge_strength = s;
            if !self.effects.edge {
                edge_off("--edge-strength");
            }
        }
        if let Some(c) = val("--edge-curve") {
            match fractadyne_core::coloring::EdgeCurve::parse_key(c) {
                Some(x) => self.effects.edge_curve = x,
                None => {
                    eprintln!("fractadyne: --edge-curve: unknown curve \"{c}\"; use linear, sqrt, square, smooth or hard.");
                    crate::exit(2)
                }
            }
            if !self.effects.edge {
                edge_off("--edge-curve");
            }
        }
        if let Some(text) = val("--edge-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.edge_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --edge-color: \"{text}\" is not three numbers from 0 to 1, such as 0.1,0.05,0.2.");
                    crate::exit(2)
                }
            }
            if !self.effects.edge {
                edge_off("--edge-color");
            } else if self.effects.edge_inside {
                eprintln!("fractadyne: --edge-color has no effect with --edge-inside (the edges take the inside's color).");
            }
        }
        // Equipotential lines (coloring plan C10), and the rays among them (D1).
        if args.iter().any(|a| a == "--equipotentials") {
            self.effects.grid = true;
        }
        if args.iter().any(|a| a == "--equipotential-rays") {
            self.coloring.rays = true;
        }
        let grid_drawn = self.effects.grid || self.coloring.rays;
        let grid_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --equipotentials or --equipotential-rays (neither is on).");
        if let Some(v) = ranged("--equipotential-spacing", slider_range::GRID_SPACING) {
            self.effects.grid_spacing = v;
            if !grid_drawn {
                grid_off("--equipotential-spacing");
            }
        }
        if let Some(v) = ranged("--equipotential-width", slider_range::GRID_WIDTH) {
            self.effects.grid_width = v;
            if !grid_drawn {
                grid_off("--equipotential-width");
            }
        }
        if let Some(v) = ranged("--equipotential-strength", slider_range::GRID_STRENGTH) {
            self.effects.grid_strength = v;
            if !grid_drawn {
                grid_off("--equipotential-strength");
            }
        }
        if let Some(text) = val("--equipotential-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.grid_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --equipotential-color: \"{text}\" is not three numbers from 0 to 1, such as 0.1,0.05,0.2.");
                    crate::exit(2)
                }
            }
            if !grid_drawn {
                grid_off("--equipotential-color");
            }
        }
        // `from_key` ends in `unwrap_or_default()`, so an unknown key silently colors Smooth.
        // Round-trip the key to tell "you asked for smooth" from "we could not read that".
        if let Some(m) = val("--method") {
            let picked = ColorMethod::from_key(m);
            if picked.key() != m.as_str() {
                eprintln!("fractadyne: --method: unknown coloring \"{m}\".");
                crate::exit(2)
            }
            self.coloring.color_method = picked;
        }
        if let Some(f) =
            val("--stripe-freq").map(|s| arg_parse::<f32>("--stripe-freq", s, "a number"))
        {
            self.coloring.stripe_freq = f.clamp(*slider_range::STRIPE_FREQ.start(), *slider_range::STRIPE_FREQ.end());
        }
        if let Some(n) =
            val("--stripe-tail").map(|s| arg_parse::<u32>("--stripe-tail", s, "a number of iterations"))
        {
            self.coloring.stripe_tail = true;
            self.coloring.stripe_tail_len = n.clamp(*slider_range::STRIPE_TAIL_LEN.start(), *slider_range::STRIPE_TAIL_LEN.end());
        }
        // The orbit-shape method's kind and its tail (coloring plan F3): 0 for the whole orbit.
        if let Some(k) = val("--orbit-shape") {
            let Some(kind) = fractadyne_core::coloring::ShapeKind::parse_key(k) else {
                eprintln!("fractadyne: --orbit-shape: unknown shape \"{k}\"; use spike, swirl, area, swept, modulus, step or path.");
                crate::exit(2)
            };
            self.coloring.orbit_shape = kind;
        }
        if let Some(n) = val("--shape-tail")
            .map(|s| arg_parse::<u32>("--shape-tail", s, "a number of iterations"))
        {
            self.coloring.shape_tail = n > 0;
            if n > 0 {
                self.coloring.shape_tail_len = n.clamp(
                    *slider_range::STRIPE_TAIL_LEN.start(),
                    *slider_range::STRIPE_TAIL_LEN.end(),
                );
            }
        }
        // The trap's tail (F4 part 5): on, at this length.
        if let Some(n) = val("--trap-tail").map(|s| arg_parse::<u32>("--trap-tail", s, "a number of iterations")) {
            self.coloring.trap_tail = true;
            self.coloring.trap_tail_len = n.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end());
        }
        if let Some(t) = val("--trap") {
            let picked = TrapType::from_key(t);
            if picked.key() != t.as_str() {
                eprintln!("fractadyne: --trap: unknown orbit trap \"{t}\".");
                crate::exit(2)
            }
            self.coloring.trap_type = picked;
        }
        // The trap's placement (coloring plan F4): its center, turn and size, each clamped into the
        // panel's range as a view file's are.
        if let Some(text) = val("--trap-center") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(x), Some(y)] => {
                    let r = slider_range::TRAP_CENTER;
                    self.coloring.trap_place.center = [x.clamp(*r.start(), *r.end()), y.clamp(*r.start(), *r.end())];
                }
                _ => {
                    eprintln!("fractadyne: --trap-center: \"{text}\" is not two numbers, such as 0.25,-0.5.");
                    crate::exit(2)
                }
            }
        }
        if let Some(d) = val("--trap-rotation").map(|s| arg_parse::<f32>("--trap-rotation", s, "a number of degrees")) {
            let r = slider_range::TRAP_ROTATION;
            self.coloring.trap_place.rotation = d.clamp(*r.start(), *r.end());
        }
        if let Some(v) = val("--trap-size").map(|s| arg_parse::<f32>("--trap-size", s, "a number")) {
            let r = slider_range::TRAP_SIZE;
            self.coloring.trap_place.size = v.clamp(*r.start(), *r.end());
        }
        if let Some(d) = val("--trap-phase").map(|s| arg_parse::<f32>("--trap-phase", s, "a number of degrees")) {
            self.coloring.trap_place.phase = fractadyne_core::coloring::wrap_degrees(d);
        }
        if let Some(n) = val("--trap-harmonics").map(|s| arg_parse::<u32>("--trap-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.trap_place.harmonics = n.clamp(*r.start(), *r.end());
        }
        if let Some(n) = val("--trap-sine-harmonics").map(|s| arg_parse::<u32>("--trap-sine-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.trap_place.sine_harmonics = n.clamp(*r.start(), *r.end());
        }
        // The vibrating ring's settings (coloring plan §12).
        self.coloring.trap_place.waves =
            cli_trap_waves(&val, "--trap", self.coloring.trap_place.waves);
        // The outline trap's drawing (coloring plan F4, part 4), as Load SVG... reads it.
        if let Some(path) = val("--trap-outline") {
            match crate::trap_outline::read_svg_outline(std::path::Path::new(path)) {
                (name, Ok(o)) => self.coloring.set_outline(Some(o), name),
                (name, Err(reason)) => {
                    eprintln!("fractadyne: --trap-outline: {name}: {reason}.");
                    crate::exit(2)
                }
            }
        }
        // ...or from text in a font, as Text... makes it: a font the app carries, or a font file.
        if let Some(text) = val("--trap-text") {
            let font = val("--trap-font").map_or_else(crate::trap_text::FontChoice::default, |s| {
                crate::trap_text::FontChoice::parse(s)
            });
            match crate::trap_text::text_outline_in(text, &font) {
                Ok((o, name)) => self.coloring.set_outline(Some(o), name),
                Err(reason) => {
                    eprintln!("fractadyne: --trap-text: {reason}.");
                    crate::exit(2)
                }
            }
        } else if val("--trap-font").is_some() {
            eprintln!(
                "fractadyne: --trap-font: it names the font of --trap-text, which is not given."
            );
            crate::exit(2)
        }
        // The inside's own trap (the trap method's inside colored by a trap of its own).
        if let Some(t) = val("--interior-trap") {
            match (t.as_str(), TrapType::parse_key(t)) {
                ("same", _) => self.coloring.interior_trap = None,
                (_, Some(k)) => self.coloring.interior_trap = Some(k),
                _ => {
                    let keys: Vec<&str> = TrapType::ALL.iter().map(|t| t.key()).collect();
                    eprintln!("fractadyne: --interior-trap: unknown orbit trap \"{t}\"; use {} or same.", keys.join(", "));
                    crate::exit(2)
                }
            }
        }
        if let Some(text) = val("--interior-trap-center") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(x), Some(y)] => {
                    let r = slider_range::TRAP_CENTER;
                    self.coloring.interior_trap_place.center = [x.clamp(*r.start(), *r.end()), y.clamp(*r.start(), *r.end())];
                }
                _ => {
                    eprintln!("fractadyne: --interior-trap-center: \"{text}\" is not two numbers, such as 0.25,-0.5.");
                    crate::exit(2)
                }
            }
        }
        // The point each trap turns around, an offset from its center (user 2026-12-08).
        for (flag, place) in [
            ("--trap-pivot", &mut self.coloring.trap_place),
            (
                "--interior-trap-pivot",
                &mut self.coloring.interior_trap_place,
            ),
        ] {
            if let Some(text) = val(flag) {
                let parts: Vec<Option<f32>> = text
                    .split(',')
                    .map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
                    .collect();
                match parts.as_slice() {
                    [Some(x), Some(y)] => place.pivot = trap_pivot_from(*x, *y),
                    _ => {
                        eprintln!(
                            "fractadyne: {flag}: \"{text}\" is not two numbers, such as 0.5,0."
                        );
                        crate::exit(2)
                    }
                }
            }
        }
        if let Some(d) = val("--interior-trap-rotation").map(|s| arg_parse::<f32>("--interior-trap-rotation", s, "a number of degrees")) {
            let r = slider_range::TRAP_ROTATION;
            self.coloring.interior_trap_place.rotation = d.clamp(*r.start(), *r.end());
        }
        if let Some(v) = val("--interior-trap-size").map(|s| arg_parse::<f32>("--interior-trap-size", s, "a number")) {
            let r = slider_range::TRAP_SIZE;
            self.coloring.interior_trap_place.size = v.clamp(*r.start(), *r.end());
        }
        if let Some(d) = val("--interior-trap-phase").map(|s| arg_parse::<f32>("--interior-trap-phase", s, "a number of degrees")) {
            self.coloring.interior_trap_place.phase = fractadyne_core::coloring::wrap_degrees(d);
        }
        if let Some(n) = val("--interior-trap-harmonics").map(|s| arg_parse::<u32>("--interior-trap-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.interior_trap_place.harmonics = n.clamp(*r.start(), *r.end());
        }
        if let Some(n) =
            val("--interior-trap-sine-harmonics").map(|s| arg_parse::<u32>("--interior-trap-sine-harmonics", s, "a whole number, 1 to 32"))
        {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.interior_trap_place.sine_harmonics = n.clamp(*r.start(), *r.end());
        }
        self.coloring.interior_trap_place.waves = cli_trap_waves(
            &val,
            "--interior-trap",
            self.coloring.interior_trap_place.waves,
        );
        // An outline trap needs a drawing: from --trap-outline, or the session's.
        let wants_outline = self.coloring.trap_type == TrapType::Outline || self.coloring.interior_trap == Some(TrapType::Outline);
        if wants_outline && self.coloring.trap_outline.is_none() && (val("--trap").is_some() || val("--interior-trap").is_some()) {
            eprintln!("fractadyne: an outline trap needs its drawing: add --trap-outline FILE.svg.");
            crate::exit(2)
        }
        // The inside (coloring plan B5, C1): what colors it, the trap's palette, a solid color.
        if let Some(m) = val("--interior") {
            match crate::InteriorMode::parse_key(m) {
                Some(i) => self.coloring.interior = Some(i),
                None => {
                    let keys: Vec<&str> =
                        crate::InteriorMode::ALL.iter().map(|m| m.key()).collect();
                    eprintln!(
                        "fractadyne: --interior: unknown inside \"{m}\"; use {}.",
                        keys.join(", ")
                    );
                    crate::exit(2)
                }
            }
        }
        if let Some(id) = val("--interior-palette") {
            match fractadyne_color::preset_by_id(id) {
                Some(i) => self.coloring.interior_palette = Some(i),
                None => {
                    eprintln!("fractadyne: --interior-palette: no palette \"{id}\" (a palette id, such as ember).");
                    crate::exit(2)
                }
            }
        }
        if let Some(text) = val("--interior-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.coloring.interior_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --interior-color: \"{text}\" is not three numbers from 0 to 1, such as 0.9,0.2,0.6.");
                    crate::exit(2)
                }
            }
        }
        if args.iter().any(|a| a == "--interior-fit") {
            self.coloring.interior_fit = true;
        }
        // The period's shading inside (coloring plan D3).
        if let Some(k) = val("--interior-period-shade") {
            match PeriodShade::parse_key(k) {
                Some(s) => self.coloring.period_shade = s,
                None => {
                    eprintln!("fractadyne: --interior-period-shade: unknown shading \"{k}\"; use multiplier or trap.");
                    crate::exit(2)
                }
            }
        }
        if let Some(s) = ranged("--interior-period-strength", slider_range::PERIOD_STRENGTH) {
            self.coloring.period_strength = s;
        }
        if args.iter().any(|a| a == "--palette-aa") {
            self.coloring.palette_aa = true;
        }
        if args.iter().any(|a| a == "--no-palette-aa") {
            self.coloring.palette_aa = false;
        }
        if let Some(v) = ranged("--palette-brightness", slider_range::PALETTE_BRIGHTNESS) {
            self.coloring.palette_adjust.brightness = v;
        }
        if let Some(v) = ranged("--palette-contrast", slider_range::PALETTE_CONTRAST) {
            self.coloring.palette_adjust.contrast = v;
        }
        if let Some(v) = ranged("--palette-saturation", slider_range::PALETTE_SATURATION) {
            self.coloring.palette_adjust.saturation = v;
        }
        // Blend in OKLab (C7).
        if args.iter().any(|a| a == "--palette-oklab") {
            self.coloring.palette_oklab = true;
        }
        // Equalize colors (C6): the share of histogram coloring in the fitted map.
        if let Some(v) = ranged("--equalize", slider_range::EQUALIZE) {
            self.coloring.equalize = v;
            if v > 0.0 && !(self.coloring.normalize || self.coloring.normalize_live || self.coloring.normalize_fit) {
                eprintln!("fractadyne: --equalize has no effect without normalization — add --normalize (or enable Color ▸ Normalize deep colors).");
            }
        }
        // The palette map's curve, how the palette continues past its end, and its steps (C2).
        if let Some(t) = val("--transfer") {
            match fractadyne_core::coloring::Transfer::parse_key(t) {
                Some(x) => self.coloring.transfer = x,
                None => {
                    eprintln!("fractadyne: --transfer: unknown curve \"{t}\"; use linear, sqrt, cbrt, root4, log, loglog or square.");
                    crate::exit(2)
                }
            }
            if self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear
                && !(self.coloring.normalize || self.coloring.normalize_live || self.coloring.normalize_fit)
            {
                eprintln!("fractadyne: --transfer has no effect without normalization — add --normalize (or enable Color ▸ Normalize deep colors).");
            }
        }
        // The Smooth method's band texture (coloring plan E1) and its strength.
        if let Some(t) = val("--band-texture") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.band_texture = x,
                None => {
                    eprintln!("fractadyne: --band-texture: unknown texture \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(a) = val("--band-texture-amount").map(|s| arg_parse::<f32>("--band-texture-amount", s, "a number")) {
            self.coloring.band_texture_amount = band_texture_amount_of(a);
        }
        if let Some(d) = val("--band-texture-near").map(|s| arg_parse::<f32>("--band-texture-near", s, "a number of pixels")) {
            self.coloring.band_texture_near = band_texture_near_of(d);
        }
        // The Smooth method's statistic layer (coloring plan E3): its statistic, blend, contrast and
        // opacity.
        if let Some(t) = val("--stat-layer") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_layer = x,
                None => {
                    eprintln!("fractadyne: --stat-layer: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(b) = val("--stat-layer-blend") {
            match fractadyne_core::coloring::BlendMode::parse_key(b) {
                Some(x) => self.coloring.stat_layer_blend = x,
                None => {
                    eprintln!(
                        "fractadyne: --stat-layer-blend: unknown blend \"{b}\"; use hard-light, soft-light, overlay, multiply or screen."
                    );
                    crate::exit(2)
                }
            }
        }
        if let Some(c) = val("--stat-layer-contrast").map(|s| arg_parse::<f32>("--stat-layer-contrast", s, "a number")) {
            self.coloring.stat_layer_contrast = stat_layer_contrast_of(c);
        }
        if let Some(o) = val("--stat-layer-opacity").map(|s| arg_parse::<f32>("--stat-layer-opacity", s, "a number from 0 to 1")) {
            self.coloring.stat_layer_opacity = stat_layer_opacity_of(o);
        }
        // ...and its statistic bump (coloring plan E4).
        if let Some(t) = val("--stat-bump") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_bump = x,
                None => {
                    eprintln!("fractadyne: --stat-bump: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(h) = val("--stat-bump-height").map(|s| arg_parse::<f32>("--stat-bump-height", s, "a number of pixels")) {
            self.coloring.stat_bump_height = stat_bump_height_of(h);
        }
        // ...and its gloss (coloring plan E5).
        if let Some(t) = val("--stat-gloss") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_gloss = x,
                None => {
                    eprintln!("fractadyne: --stat-gloss: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(a) = val("--stat-gloss-amount").map(|s| arg_parse::<f32>("--stat-gloss-amount", s, "a number from 0 to 1")) {
            self.coloring.stat_gloss_amount = stat_gloss_amount_of(a);
        }
        // The angle colorings, over any method (coloring plan D1).
        if let Some(p) = ranged("--angle-phase", slider_range::ANGLE_PHASE) {
            self.coloring.angle_phase = p;
        }
        if args.iter().any(|a| a == "--binary-decomposition") {
            self.coloring.binary_decomposition = true;
        }
        if let Some(s) = ranged("--binary-decomposition-strength", slider_range::BINARY_STRENGTH) {
            self.coloring.binary_strength = s;
            if !self.coloring.binary_decomposition {
                eprintln!("fractadyne: --binary-decomposition-strength has no effect without --binary-decomposition.");
            }
        }
        if let Some(w) = val("--wrap") {
            match fractadyne_core::coloring::Wrap::parse_key(w) {
                Some(x) => self.coloring.wrap = x,
                None => {
                    eprintln!("fractadyne: --wrap: unknown wrap \"{w}\"; use repeat, mirror or clamp.");
                    crate::exit(2)
                }
            }
        }
        if let Some(n) = val("--steps").map(|s| arg_parse::<u32>("--steps", s, "a whole number")) {
            self.coloring.steps = n.min(fractadyne_core::coloring::MAX_STEPS);
        }
        if args.iter().any(|a| a == "--julia-linked") {
            self.coloring.julia_linked = true;
            if self.coloring.color_method != ColorMethod::Smooth {
                eprintln!("fractadyne: --julia-linked has no effect: only the escape count (--method smooth) links the two views.");
            }
        }
        let inside = self.coloring.interior_of(self.coloring.color_method);
        // The orbit's shape colors the inside under its own method only (§15, `interior_of`).
        if self.coloring.interior == Some(crate::InteriorMode::Shape) && inside != crate::InteriorMode::Shape {
            eprintln!("fractadyne: --interior shape has no effect: it colors the inside by the orbit-shape method's measure (add --method orbit-shape); the inside is one color.");
        }
        if args.iter().any(|a| a == "--interior-fit") && inside != crate::InteriorMode::Trap {
            eprintln!("fractadyne: --interior-fit has no effect: the trap does not color the inside (add --interior trap).");
        }
        if val("--interior-palette").is_some() && !inside.paletted() {
            eprintln!("fractadyne: --interior-palette has no effect: the inside is one color (add --interior trap, basin, period, distance or shape).");
        }
        if (val("--interior-period-shade").is_some() || val("--interior-period-strength").is_some())
            && inside != crate::InteriorMode::Period
        {
            eprintln!("fractadyne: --interior-period-shade and --interior-period-strength have no effect: the period does not color the inside (add --interior period).");
        }
        if val("--interior-color").is_some() && inside != crate::InteriorMode::Solid {
            eprintln!("fractadyne: --interior-color has no effect: the inside is colored by the trap (add --interior solid).");
        } else if val("--interior-color").is_some() && (self.coloring.use_binary || self.coloring.use_duotone) {
            eprintln!("fractadyne: --interior-color has no effect: Duotone and Binary color the inside with their dark color.");
        }
        // A family without a derivative has no distance estimate (`FormulaCaps::distance_estimate`):
        // Distance colors its whole picture one color, and relief lighting and the glow change no
        // pixel. Said, as every supplied option that changes nothing is; the render still runs.
        if !self.fractal.caps().distance_estimate {
            let why = format!(
                "{} has no distance estimate (only Mandelbrot, Multibrot 3-8 and Phoenix do)",
                self.fractal.name()
            );
            if val("--method").is_some() && self.coloring.color_method.needs_distance_estimate() {
                eprintln!("fractadyne: --method distance: {why}, so the picture is one color.");
            }
            for flag in ["--light", "--de", "--edge", "--edge-inside", "--equipotentials", "--equipotential-rays"] {
                if args.iter().any(|a| a == flag) {
                    eprintln!("fractadyne: {flag} has no effect: {why}.");
                }
            }
        }
        // Newton records no orbit statistics (`FormulaCaps::orbit_statistics`): stripe, triangle,
        // the traps and decomposition color its whole picture one color.
        if !self.fractal.caps().orbit_statistics && val("--method").is_some() && self.coloring.color_method.reads_aux() {
            eprintln!(
                "fractadyne: --method {}: {} records no orbit statistics (its pixels converge to a root), so the picture is one color.",
                self.coloring.color_method.key(),
                self.fractal.name()
            );
        }
        // ...and no final angle for the angle colorings (coloring plan D1).
        if !self.fractal.caps().orbit_statistics {
            for flag in ["--angle-phase", "--binary-decomposition"] {
                if args.iter().any(|a| a == flag) {
                    eprintln!("fractadyne: {flag} has no effect: {} records no final angle (its pixels converge to a root).", self.fractal.name());
                }
            }
        }
        // `--iter-div N` ("Divide iterations"): fatal when unreadable or out of range, as every
        // option that steers a render is. After `--method`, so it can say when the method in force
        // ignores it — a supplied option that changes no pixel says so (`--log-palette` likewise).
        if let Some(d) = val("--iter-div").map(|s| arg_parse::<u32>("--iter-div", s, "a whole number")) {
            if !(1..=fractadyne_state::ITER_DIV_MAX).contains(&d) {
                eprintln!(
                    "fractadyne: --iter-div: {d} is out of range; use 1 to {}.",
                    fractadyne_state::ITER_DIV_MAX
                );
                crate::exit(2)
            }
            self.coloring.iter_div = d;
            if d > 1 && self.coloring.color_method != ColorMethod::Smooth {
                eprintln!(
                    "fractadyne: --iter-div has no effect with --method {}: only the smooth method colors the iteration count.",
                    self.coloring.color_method.key()
                );
            } else if d > 1 && args.iter().any(|a| a == "--normalize") {
                eprintln!(
                    "fractadyne: --iter-div has no effect with --normalize, which fits the palette to the frame's \
                     range however the count is divided."
                );
            }
        }
        // A normalized export fits the escape count, which only Smooth colors by. (A tour's own
        // coloring may differ from this one.)
        if args.iter().any(|a| a == "--normalize")
            && !args.iter().any(|a| a == "--render-tour")
            && !self.coloring.color_method.can(Capability::NormalizedExport)
        {
            eprintln!(
                "fractadyne: --normalize has no effect with --method {}: it fits the palette to the escape counts, and only the smooth method colors by them.",
                self.coloring.color_method.key()
            );
        }
        // Output format from the file extension.
        if let Some(out) = &self.render_cli.out {
            self.export.format = ExportFormat::from_ext(out.extension().and_then(|e| e.to_str()).unwrap_or(""));
        }
        // A JPG's quality and a GIF's palette, each limited to its slider's range; one given for
        // another format changes nothing, so it says so.
        let fmt = self.export.format;
        if let Some(q) = ranged("--jpeg-quality", 1.0..=100.0) {
            self.export.jpeg_quality = q.round() as u8;
            if fmt != ExportFormat::Jpeg {
                eprintln!("fractadyne: --jpeg-quality has no effect: the output is not a .jpg file.");
            }
        }
        if let Some(q) = ranged("--avif-quality", 1.0..=100.0) {
            self.export.avif_quality = q.round() as u8;
            if fmt != ExportFormat::Avif {
                eprintln!("fractadyne: --avif-quality has no effect: the output is not an .avif file.");
            }
        }
        if let Some(n) = ranged("--gif-colors", fractadyne_export::GIF_COLORS_MIN as f32..=fractadyne_export::GIF_COLORS_MAX as f32) {
            self.export.gif_colors = n.round() as u16;
            if fmt != ExportFormat::Gif {
                eprintln!("fractadyne: --gif-colors has no effect: the output is not a .gif file.");
            }
        }
        if args.iter().any(|a| a == "--gif-no-dither") {
            self.export.gif_dither = false;
            if fmt != ExportFormat::Gif {
                eprintln!("fractadyne: --gif-no-dither has no effect: the output is not a .gif file.");
            }
        }
    }
}
