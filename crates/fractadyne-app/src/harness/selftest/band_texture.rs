//! The self-test group `band-texture` (`--selftest-filter band-texture`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- trap-place: the orbit trap moved, turned and sized (coloring plan F4) ----
    // On a picture with structure, deep enough for BLA: corpus 07 at 1e30x, as the angle group's
    // nudge rule judges it (the aux-bla view, the seahorse at 1e30x, is 3 or 4 colors for every
    // trap: there the placed cases show only that the aggregates measure from the moved trap at
    // the orbit's nearest approach). Each trap renders as the app builds the export (BLA), with
    // neither BLA nor the series, and that nudged 0.001 px: the accelerated render may change no
    // more pixels than the nudge does, and a placed trap must change >= 5% of the pixels of the
    // same shape unmoved (else the placement never reached the frame). Anti-vacuity for a trap's
    // smooth field, not the angle group's chaotic one: > 50 colors and a nudge that moves >= 0.25%
    // (measured 2026-11-24: 78 to 176 colors, the nudge 0.7% (the square) to 6.5% (the hexagon),
    // BLA 0.4% to 3.4%; a flat picture, as at the aux-bla view, is 3 or 4 colors and 0%).
    // ---- the Smooth method's band texture (coloring plan E1) ----
    // A statistic of each orbit moves the band edges along its texture. At the study's view (the
    // seahorse valley, 0.008 wide): each texture changes the picture; at strength 0 the frame is
    // Smooth's to the bit with the same statistic accumulated (accumulating one changes the
    // iteration's route, the series off, so against plain Smooth it is not), the color pass
    // adding nothing; and
    // at 1e30x the stripe texture through BLA is every iteration's (the stripe lane's fold).
    pub(super) fn group_band_texture(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::coloring::BandTexture as B;
        let saved = (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.band_texture, self.coloring.band_texture_amount, self.coloring.stripe_freq, self.coloring.use_custom_palette),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        );
        let saved_near = self.coloring.band_texture_near;
        self.coloring.band_texture_near = 0.0;
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = None;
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
        // The study's view B: 0.008 wide, so its 200 rows span 0.005 (zoom 4 / 0.005).
        vp.set_center_mag(at("-0.7435"), at("0.1315"), 800.0);
        let shot = |app: &mut Self, vp: &Viewport, tex: B, amount: f32, bla: bool| -> Option<Vec<f32>> {
            app.coloring.band_texture = tex;
            app.coloring.band_texture_amount = amount;
            let mut r = app.current_export_request_for(vp, false);
            r.width = vp.width_px as u32;
            r.height = vp.height_px as u32;
            r.ss = 1;
            if !bla {
                r.bla_on = 0;
                r.sa_skip = 0;
            }
            match fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel) {
                Ok(x) => Some(x.pixels),
                Err(e) => {
                    crate::harness::selftest::gpu_error(&e, "render_export");
                    None
                }
            }
        };
        let bytes = |p: &[f32]| p.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect::<Vec<u8>>();
        let plain = shot(self, &vp, B::None, 2.0, true);
        for (tex, name) in [(B::Stripe, "stripe"), (B::Triangle, "triangle inequality")] {
            let on = shot(self, &vp, tex, 2.0, true);
            let zero = shot(self, &vp, tex, 0.0, true);
            // Plain Smooth with the texture's statistic accumulated beside the count.
            self.coloring.orbit_stats_override = tex.stat().map(crate::StatSet::of);
            let alike = shot(self, &vp, B::None, 2.0, true);
            self.coloring.orbit_stats_override = None;
            let moved = plain.as_ref().zip(on.as_ref()).map(|(a, b)| frame::distance(&bytes(a), &bytes(b)));
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "consistency",
                name: format!("the {name} band texture moves Smooth's bands"),
                params: "the seahorse valley, 0.008 wide, 320x200, strength 2".into(),
                result: format!("the mean difference from plain Smooth: {moved:.2?} levels"),
                threshold: "at least 2 levels",
                pass: moved.is_some_and(|d| d >= 2.0),
            });
            let same = alike.as_ref().zip(zero.as_ref()).map(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()));
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "consistency",
                name: format!("the {name} band texture at strength 0 is plain Smooth to the bit"),
                params: "the same view; plain Smooth with the same statistic accumulated beside the count".into(),
                result: format!("identical: {same:?}"),
                threshold: "every channel the same bits",
                pass: same == Some(true),
            });
        }
        // E2: only near the set, the texture moves less of the picture than everywhere, and still
        // some: near the filaments it is there, far from them the bands are plain.
        let everywhere = shot(self, &vp, B::Stripe, 2.0, true);
        self.coloring.band_texture_near = 8.0;
        let near = shot(self, &vp, B::Stripe, 2.0, true);
        self.coloring.band_texture_near = 0.0;
        let d = |x: &Option<Vec<f32>>| plain.as_ref().zip(x.as_ref()).map(|(a, b)| frame::distance(&bytes(a), &bytes(b)));
        let (d_all, d_near) = (d(&everywhere), d(&near));
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "the stripe band texture near the set moves less of the picture than everywhere".into(),
            params: "the same view, strength 2; near: 8 px".into(),
            result: format!("the mean difference from plain Smooth: everywhere {d_all:.2?}, near the set {d_near:.2?}"),
            threshold: "near the set at least 0.5 and at most 3/4 of everywhere",
            pass: matches!((d_all, d_near), (Some(a), Some(n)) if n >= 0.5 && n <= 0.75 * a),
        });
        // Through BLA at 1e30x (the aux-bla view): the stripe texture's frame against every
        // iteration's.
        let mut deep = Viewport::new(N as f64, N as f64);
        deep.center_x = fractadyne_core::parse_bf(SX).unwrap();
        deep.center_y = fractadyne_core::parse_bf(SY).unwrap();
        deep.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
        deep.precision = fractadyne_core::precision_for_magnification(1.0e30);
        self.render_cfg.series_approx = false;
        let (a, b) = (shot(self, &deep, B::Stripe, 2.0, true), shot(self, &deep, B::Stripe, 2.0, false));
        let (maxd, nd, chans) = match (&a, &b) {
            (Some(a), Some(b)) if a.len() == b.len() => {
                let maxd = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                (maxd, a.iter().zip(b).filter(|(x, y)| (*x - *y).abs() > 0.02).count(), a.len())
            }
            _ => (f32::INFINITY, usize::MAX, 0),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "BLA",
            name: "the stripe band texture through BLA == every iteration @1e30×".into(),
            params: format!("{N}x{N}, strength 2, series off; maxΔ {maxd:.4}"),
            result: format!("{nd}/{chans} channels >2%"),
            threshold: "maxΔ<0.1, <1% differ",
            pass: maxd < 0.1 && nd < chans / 100,
        });
        (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.band_texture, self.coloring.band_texture_amount, self.coloring.stripe_freq, self.coloring.use_custom_palette),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        ) = saved;
        self.coloring.band_texture_near = saved_near;
    }
}
