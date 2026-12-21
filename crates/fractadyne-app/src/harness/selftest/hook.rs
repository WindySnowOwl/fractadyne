//! The self-test group `hook` (`--selftest-filter hook`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- A coloring hook (coloring plan B10) ----
    // Exports at the coloring-method tour's point, point sampled, with and without a hook. The
    // Smooth hook (the example, written out) is the Smooth method bit for bit, in df32 and in
    // floatexp, and a CONTROL hook (darken near the set) is not, so the comparison cannot pass
    // on a hook that never ran. The fringe hook is the Fringe method within a level. A hook that
    // reads the stripe statistic gets it accumulated under Smooth: the Stripe method bit for bit.
    // And a view carries the hook: written as format 5, read back, a broken one refused.
    pub(super) fn group_hook(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_gpu::color_hook::EXAMPLES;
        let example = |name: &str| EXAMPLES.iter().find(|(n, _)| *n == name).map(|(_, t)| t.to_string()).unwrap_or_default();
        // The stripe statistic at a rate of its own (p1), as the Stripe method maps it: under
        // Smooth, `palette_map` would apply Smooth's rate, palettes per iteration.
        let stripe_hook = "// @param p1 \"Rate\" 0 8 1.5\nfn custom_color(l: Lanes) -> vec3<f32> {\n    if (l.inside) { return l.color; }\n    return palette(l.stripe * p1() + palette_offset());\n}\n".to_string();
        let saved_spec = self.coloring_spec();
        let saved_hook = std::mem::take(&mut self.coloring.hook);
        let saved = (self.fractal, self.julia_mode, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.effects.light, self.effects.de);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.render_cfg.auto_iter = false;
        self.effects.light = false;
        self.effects.de = false;
        self.coloring.use_custom_palette = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("unity").unwrap_or(0);
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        self.coloring.normalize_live = false;
        self.coloring.normalize_fit = false;
        let (w, h) = (160u32, 90u32);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the tour point's coordinate");
        let (re, im) = (at(crate::harness::corpus_view::CORPUS_07_RE), at(crate::harness::corpus_view::CORPUS_07_IM));
        // One request: `method` colored, through `hook` when given.
        let request = |app: &mut Self, method: crate::ColorMethod, mag: f64, iters: u32, hook: Option<(&str, Option<&[f32]>)>| -> Option<fractadyne_gpu::ExportRequest> {
            app.coloring.color_method = method;
            app.render_cfg.max_iter = iters;
            match hook {
                Some((t, params)) => app.coloring.hook.set_text(t, params, None).ok()?,
                None => app.coloring.hook.turn_off(),
            }
            let mut vp = Viewport::new(w as f64, h as f64);
            vp.set_center_mag(re.clone(), im.clone(), mag);
            let mut req = app.lanes_request_for(&vp, false, None);
            app.coloring.hook.turn_off();
            req.width = w;
            req.height = h;
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            Some(req)
        };
        let render = |req: &Option<fractadyne_gpu::ExportRequest>| -> Option<Vec<f32>> {
            let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
            fractadyne_gpu::render_export(device, queue, req.as_ref()?, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok().map(|r| r.pixels)
        };
        // (channels that differ, the largest difference in 8-bit levels)
        let diff = |a: &[f32], b: &[f32]| {
            let n = a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
            let max = a.iter().zip(b).map(|(x, y)| (x - y).abs() * 255.0).fold(0.0f32, f32::max);
            (n, max)
        };
        let band = |r: &Option<fractadyne_gpu::ExportRequest>| {
            r.as_ref().map_or("no request".to_string(), |r| format!("{} BLA {}", crate::export::lanes_band(r.mode), if r.bla_on != 0 { "on" } else { "off" }))
        };
        // Pinned, as the checks assume: Cycle 0.25 gives the Fringe method one sweep a turn (the
        // fringe hook's default) and the bounded methods a rate of 0.5 + 0.25 * 4 = 1.5 (the
        // stripe hook's p1); an Offset that is not 0, so `palette_offset` is seen to work; a
        // linear map, no divisor.
        self.coloring.cycle = 0.25;
        self.coloring.offset = 0.125;
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        self.coloring.iter_div = 1;
        debug_assert_eq!((crate::fringe_sweeps(0.25), self.color_cycle_for(crate::ColorMethod::Stripe)), (1.0, 1.5));
        let smooth_text = example("smooth.wgsl");
        let darken_text = example("darken-near-set.wgsl");
        let fringe_text = example("fringe.wgsl");
        for (mag, iters) in [(1e10, 8_000u32), (1e32, 25_000)] {
            let plain = request(self, crate::ColorMethod::Smooth, mag, iters, None);
            let hooked = request(self, crate::ColorMethod::Smooth, mag, iters, Some((smooth_text.as_str(), None)));
            let control = request(self, crate::ColorMethod::Smooth, mag, iters, Some((darken_text.as_str(), None)));
            let carried = hooked.as_ref().is_some_and(|r| r.color_hook.is_some()) && plain.as_ref().is_some_and(|r| r.color_hook.is_none());
            let (pass, result) = match (render(&plain), render(&hooked), render(&control)) {
                (Some(a), Some(b), Some(c)) if a.len() == b.len() && a.len() == c.len() => {
                    let (n, max) = diff(&a, &b);
                    let (cn, cmax) = diff(&a, &c);
                    (
                        carried && n == 0 && cn > a.len() / 20,
                        format!(
                            "{n} of {} channels differ (max {max:.2} levels); the control hook (darken near the set) differs on {cn} (max {cmax:.1}){}",
                            a.len(),
                            if carried { "" } else { "; the request did NOT carry the hook as asked" }
                        ),
                    )
                }
                _ => (false, "a hook did not build or a render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "export",
                name: format!("a Smooth hook is the Smooth method ({mag:.0e}x)"),
                params: format!("the coloring-method tour's point, {w}x{h}, ss 1, point sampled, {}; hooks/smooth.wgsl", band(&plain)),
                result,
                threshold: "every channel bit for bit; the control hook differs on > 1/20 of them",
                pass,
            });
        }
        {
            let method = request(self, crate::ColorMethod::Fringe, 1e32, 25_000, None);
            let hooked = request(self, crate::ColorMethod::Smooth, 1e32, 25_000, Some((fringe_text.as_str(), None)));
            let (pass, result) = match (render(&method), render(&hooked)) {
                (Some(a), Some(b)) if a.len() == b.len() => {
                    let (n, max) = diff(&a, &b);
                    (max <= 1.0, format!("{n} of {} channels differ, max {max:.2} levels", a.len()))
                }
                _ => (false, "the hook did not build or a render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "export",
                name: "the fringe hook is the Fringe method".into(),
                params: format!("the coloring-method tour's point at 1e32x, {w}x{h}, ss 1, point sampled, {}; hooks/fringe.wgsl under Smooth", band(&method)),
                result,
                threshold: "max 1 level (8-bit) on every channel",
                pass,
            });
        }
        {
            let method = request(self, crate::ColorMethod::Stripe, 1e10, 8_000, None);
            let hooked = request(self, crate::ColorMethod::Smooth, 1e10, 8_000, Some((stripe_hook.as_str(), Some(&[1.5, 0.0, 0.0, 0.0][..]))));
            let stats = hooked.as_ref().map(|r| r.iter_stats().to_string()).unwrap_or_default();
            let (pass, result) = match (render(&method), render(&hooked)) {
                (Some(a), Some(b)) if a.len() == b.len() => {
                    let (n, max) = diff(&a, &b);
                    (n == 0, format!("{n} of {} channels differ (max {max:.2} levels); the hooked frame accumulated {stats}", a.len()))
                }
                _ => (false, "the hook did not build or a render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "export",
                name: "a hook that reads the stripe statistic gets it, whatever the method".into(),
                params: format!("the tour's point at 1e10x, {w}x{h}, ss 1, point sampled, {}; palette(l.stripe * 1.5 + palette_offset()) under Smooth against the Stripe method at Cycle 0.25", band(&method)),
                result,
                threshold: "every channel bit for bit",
                pass,
            });
        }
        // A hook that reads the orbit's shape (`l.shape`) gets the chosen kind's own mean: mapped
        // back as the lane holds it, through the view's palette map, each kind is the Orbit shape
        // method within a level. Mean |z| first (the forum's item, 0.4.0-beta.2). And the Mean |z|
        // example under Smooth has the frame accumulate the shape, with that kind.
        {
            use fractadyne_core::coloring::{ShapeKind, Stat};
            let saved_kind = self.coloring.orbit_shape;
            let (mut all_ok, mut notes, mut band_seen) = (true, Vec::new(), String::new());
            for (kind, forward) in [
                (ShapeKind::Modulus, "-8.0 + 30.4 * m"),
                (ShapeKind::Spike, "-8.0 + 76.0 * m"),
                (ShapeKind::Swirl, "30.0 + 38.0 * m"),
                (ShapeKind::Area, "30.0 + 9.2 * asinh(30.0 * m)"),
                (ShapeKind::Swept, "-8.0 + 18.4 * asinh(30.0 * m)"),
            ] {
                self.coloring.orbit_shape = kind;
                let text = format!("fn custom_color(l: Lanes) -> vec3<f32> {{\n    if (l.inside) {{ return l.color; }}\n    let m = l.shape;\n    return palette(palette_map({forward}));\n}}\n");
                let method = request(self, crate::ColorMethod::OrbitShape, 1e10, 8_000, None);
                let hooked = request(
                    self,
                    crate::ColorMethod::OrbitShape,
                    1e10,
                    8_000,
                    Some((text.as_str(), None)),
                );
                let carried = hooked.as_ref().is_some_and(|r| r.color_hook.is_some());
                band_seen = band(&method);
                match (render(&method), render(&hooked)) {
                    (Some(a), Some(b)) if a.len() == b.len() && carried => {
                        let (n, max) = diff(&a, &b);
                        all_ok &= max <= 1.0;
                        notes.push(format!("{} {n} channels differ, max {max:.2}", kind.key()));
                    }
                    _ => {
                        all_ok = false;
                        notes.push(format!(
                            "{}: the hook did not build, was not carried, or a render failed",
                            kind.key()
                        ));
                    }
                }
            }
            self.coloring.orbit_shape = ShapeKind::Modulus;
            let mean_z = example("mean-z.wgsl");
            let under_smooth = request(
                self,
                crate::ColorMethod::Smooth,
                1e10,
                8_000,
                Some((mean_z.as_str(), None)),
            );
            let accumulates = under_smooth.as_ref().is_some_and(|r| {
                r.color_hook.is_some()
                    && r.iter_stats().has(Stat::Shape)
                    && r.shape_kind == ShapeKind::Modulus
            });
            // l.shape as a gray (no palette, no Offset, which the method sets): the same under Smooth,
            // where only the hook asks for the shape, as under Orbit shape, bit for bit.
            let gray = "fn custom_color(l: Lanes) -> vec3<f32> {\n    if (l.inside) { return vec3<f32>(0.0); }\n    return vec3<f32>(clamp(l.shape / 2.5, 0.0, 1.0));\n}\n";
            let gray_smooth = request(
                self,
                crate::ColorMethod::Smooth,
                1e10,
                8_000,
                Some((gray, None)),
            );
            let gray_shape = request(
                self,
                crate::ColorMethod::OrbitShape,
                1e10,
                8_000,
                Some((gray, None)),
            );
            let (drew, same, gray_note) = match (render(&gray_smooth), render(&gray_shape)) {
                (Some(a), Some(b)) if a.len() == b.len() => {
                    let (n, _) = diff(&a, &b);
                    // Not all one gray: the escaped samples' grays span more than 2 levels (a deep
                    // view's means differ little, a few hundredths at 1e10x).
                    let escaped = a.chunks_exact(4).map(|p| p[0]).filter(|g| *g > 0.0);
                    let (lo, hi) = escaped
                        .fold((f32::MAX, f32::MIN), |(lo, hi), g| (lo.min(g), hi.max(g)));
                    let varied = hi - lo > 2.0 / 255.0;
                    (true, n == 0 && varied, format!("l.shape in gray: {n} channels differ from Orbit shape's, its escaped samples span {:.1} levels", (hi - lo).max(0.0) * 255.0))
                }
                _ => (false, false, "l.shape in gray: a render failed".to_string()),
            };
            let drew = drew && render(&under_smooth).is_some();
            self.coloring.orbit_shape = saved_kind;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "export",
                name: "a hook that reads the orbit's shape gets each kind's own mean".into(),
                params: format!("the tour's point at 1e10x, {w}x{h}, ss 1, point sampled, {band_seen}; palette(palette_map(the kind's map of l.shape)) under Orbit shape against the method; mean-z.wgsl under Smooth"),
                result: format!(
                    "{}; mean-z.wgsl under Smooth {}; {gray_note}",
                    notes.join(", "),
                    if accumulates && drew { "accumulates the shape as Mean |z|" } else { "did NOT accumulate the shape as Mean |z|, or did not render" }
                ),
                threshold: "every kind within 1 level (8-bit) on every channel; the example under Smooth accumulates the shape, kind Mean |z|; l.shape as a gray under Smooth is Orbit shape's bit for bit, its escaped samples spanning more than 2 levels",
                pass: all_ok && accumulates && drew && same,
            });
        }
        // A view carries the hook: its text and parameters, as format 5.
        {
            let mut notes = Vec::new();
            let ok_set = self.coloring.hook.set_text(&darken_text, Some(&[3.0, 0.25, 0.5, 0.5]), None).is_ok();
            // The hook's own text (line ends normalized), which is what a view must give back.
            let want_text = self.coloring.hook.active.as_ref().map(|h| h.text.clone()).unwrap_or_default();
            let text = self.view_metadata();
            let format5 = text.lines().any(|l| l == "format_version=5");
            let carried = text.lines().any(|l| l.starts_with("coloring_hook=") && l.len() > 20) && text.lines().any(|l| l == "coloring_hook_params=3,0.25,0.5,0.5");
            self.coloring.hook.turn_off();
            let report = self.load_view_metadata(&text);
            let back = self.coloring.hook.active.as_ref().is_some_and(|h| h.text == want_text) && self.coloring.hook.params == [3.0, 0.25, 0.5, 0.5];
            // What came back instead, when it is not the hook as written.
            match self.coloring.hook.active.as_ref() {
                None => notes.push("no hook after reading the view back".into()),
                Some(h) if h.text != want_text => {
                    let at = h.text.chars().zip(want_text.chars()).take_while(|(a, b)| a == b).count();
                    let near = |s: &str| s.chars().skip(at.saturating_sub(12)).take(32).collect::<String>().escape_debug().to_string();
                    notes.push(format!(
                        "the text read back differs at character {at} ({} chars, written {}): read {:?}, written {:?}",
                        h.text.chars().count(),
                        want_text.chars().count(),
                        near(&h.text),
                        near(&want_text)
                    ));
                }
                Some(_) if self.coloring.hook.params != [3.0, 0.25, 0.5, 0.5] => {
                    notes.push(format!("the parameters read back as {:?}", self.coloring.hook.params));
                }
                Some(_) => {}
            }
            if !report.problems.is_empty() {
                notes.push(format!("problems: {}", report.problems.join("; ")));
            }
            // A hook that does not build is said, and the view shows its method's colors.
            let broken = text
                .lines()
                .map(|l| if l.starts_with("coloring_hook=") { "coloring_hook=fn custom_color(l: Lanes) -> vec3<f32> { oops }" } else { l })
                .collect::<Vec<_>>()
                .join("\n");
            let r2 = self.load_view_metadata(&broken);
            let refused = self.coloring.hook.active.is_none() && r2.problems.iter().any(|p| p.contains("does not build"));
            // A view that states its coloring and names no hook turns it off.
            self.coloring.hook.set_text(&darken_text, None, None).ok();
            let plain: String = text.lines().filter(|l| !l.starts_with("coloring_hook")).map(|l| format!("{l}\n")).collect();
            self.load_view_metadata(&plain);
            let off = self.coloring.hook.active.is_none();
            self.coloring.hook.turn_off();
            let pass = ok_set && format5 && carried && back && refused && off && notes.is_empty();
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "metadata",
                name: "a view carries its coloring hook".into(),
                params: "hooks/darken-near-set.wgsl with p1 = 3, p2 = 0.25; written, read back; a broken one; one without".into(),
                result: format!(
                    "format 5: {format5}; text and parameters written: {carried}; read back as written: {back}; a broken hook refused and said: {refused}; no hook named, none in use: {off}{}",
                    if notes.is_empty() { String::new() } else { format!("; {}", notes.join("; ")) }
                ),
                threshold: "all of them",
                pass,
            });
        }
        (self.fractal, self.julia_mode, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.effects.light, self.effects.de) = saved;
        self.apply_coloring_spec(&saved_spec);
        self.coloring.hook = saved_hook;
    }
}
