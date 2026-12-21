//! The self-test group `stat-bump` (`--selftest-filter stat-bump`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- the Smooth method's statistic bump (coloring plan E4) ----
    // A statistic read as a height, its slope lit by the relief light. At the study's view: each
    // statistic's bump, lit alone (the relief light off), changes the picture; at height 0 the
    // frame is Smooth's to the bit with the same statistic accumulated, with the relief light off
    // and on (the relief's own path untouched); with the relief light the bump changes the relief;
    // and an export with a bump is the same picture however it is tiled, lit and unlit (the bump
    // reads the next pixels' statistic, which a tile's edge has from its apron).
    pub(super) fn group_stat_bump(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::coloring::BandTexture as B;
        let saved = (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.stat_bump, self.coloring.stat_bump_height, self.coloring.stat_layer, self.coloring.band_texture),
            (self.coloring.stripe_freq, self.coloring.use_custom_palette, self.effects.light),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        );
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = None;
        self.coloring.stat_layer = B::None;
        self.coloring.band_texture = B::None;
        self.coloring.use_custom_palette = false;
        self.coloring.stripe_freq = 5.0;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 6_000;
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        let (w, h) = (320u32, 200u32);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 128).expect("the view's coordinate");
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.set_center_mag(at("-0.7435"), at("0.1315"), 800.0);
        let shot = |app: &mut Self, vp: &Viewport, bump: B, height: f32, lit: bool, tile: Option<u32>| -> Option<Vec<f32>> {
            app.coloring.stat_bump = bump;
            app.coloring.stat_bump_height = height;
            app.effects.light = lit;
            let mut r = app.current_export_request_for(vp, false);
            r.width = vp.width_px as u32;
            r.height = vp.height_px as u32;
            r.ss = 1;
            r.tile_px_max = tile;
            match fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel) {
                Ok(x) => Some(x.pixels),
                Err(e) => {
                    crate::harness::selftest::gpu_error(&e, "render_export");
                    None
                }
            }
        };
        let bytes = |p: &[f32]| p.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect::<Vec<u8>>();
        let dist = |a: &Option<Vec<f32>>, b: &Option<Vec<f32>>| a.as_ref().zip(b.as_ref()).map(|(a, b)| frame::distance(&bytes(a), &bytes(b)));
        let bits = |a: &Option<Vec<f32>>, b: &Option<Vec<f32>>| a.as_ref().zip(b.as_ref()).map(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()));
        let plain = shot(self, &vp, B::None, 6.0, false, None);
        for (bump, name) in [(B::Stripe, "stripe"), (B::Triangle, "triangle inequality")] {
            let on = shot(self, &vp, bump, 6.0, false, None);
            let moved = dist(&plain, &on);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "consistency",
                name: format!("the {name} bump lit alone changes Smooth's picture"),
                params: "the seahorse valley, 0.008 wide, 320x200, height 6, the relief light off".into(),
                result: format!("the mean difference from plain Smooth: {moved:.2?} levels"),
                threshold: "at least 2 levels",
                pass: moved.is_some_and(|d| d >= 2.0),
            });
        }
        // Height 0, the relief light off and on, against Smooth with the stripe accumulated.
        let mut same = Vec::new();
        for lit in [false, true] {
            let zero = shot(self, &vp, B::Stripe, 0.0, lit, None);
            self.coloring.orbit_stats_override = Some(crate::StatSet::of(fractadyne_core::coloring::Stat::Stripe));
            let alike = shot(self, &vp, B::None, 6.0, lit, None);
            self.coloring.orbit_stats_override = None;
            same.push((lit, bits(&zero, &alike)));
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "the stripe bump at height 0 is plain Smooth to the bit, unlit and lit".into(),
            params: "the same view; plain Smooth with the stripe accumulated beside the count".into(),
            result: format!("identical (relief off, on): {same:?}"),
            threshold: "every channel the same bits, both",
            pass: same.iter().all(|(_, s)| *s == Some(true)),
        });
        let relief = shot(self, &vp, B::None, 6.0, true, None);
        let bumped = shot(self, &vp, B::Stripe, 6.0, true, None);
        let d = dist(&relief, &bumped);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "the stripe bump changes the relief light's surface".into(),
            params: "the same view, height 6, the relief light on at its settings".into(),
            result: format!("the mean difference from the relief alone: {d:.2?} levels"),
            threshold: "at least 1 level",
            pass: d.is_some_and(|d| d >= 1.0),
        });
        let mut seams = Vec::new();
        for lit in [false, true] {
            let (a, b) = (shot(self, &vp, B::Stripe, 6.0, lit, Some(16)), shot(self, &vp, B::Stripe, 6.0, lit, Some(40)));
            seams.push(match (&a, &b) {
                (Some(a), Some(b)) if a.len() == b.len() => {
                    let n = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| (x - y).abs() * 255.0 > 0.01)).count();
                    (lit, Some(n))
                }
                _ => (lit, None),
            });
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "export",
            name: "an export with a bump is the same picture however it is tiled".into(),
            params: format!("the same view, {w}x{h}, ss 1, the stripe bump at 6: tiles of at most 16 and of at most 40 px, the relief light off and on, pixel by pixel"),
            result: format!("pixels more than 0.01 levels apart (relief off, on): {seams:?}"),
            threshold: "none, both",
            pass: seams.iter().all(|(_, n)| *n == Some(0)),
        });
        (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.stat_bump, self.coloring.stat_bump_height, self.coloring.stat_layer, self.coloring.band_texture),
            (self.coloring.stripe_freq, self.coloring.use_custom_palette, self.effects.light),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        ) = saved;
    }
}
