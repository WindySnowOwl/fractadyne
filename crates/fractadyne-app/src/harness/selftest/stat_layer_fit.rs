//! The self-test `stat-layer-fit` (TODO, 2026-12-09: the stripe layer drew a whole picture black or
//! white by place). The layer, the bump and the gloss now draw their statistic about the picture's
//! own median, stretched over its 1st to 99th percentiles (`layer_fit`). Checked at a star-shaped
//! target at 2^40, where the stripe average's median is about 0.75, and the fixed center (0.5) and
//! stretch (4) drew every escaped pixel white:
//!
//! - the GPU's histogram, which the live view reads, finds the frame's own median and spread
//!   against the exact ones from the same frame's lanes, once its range is set from a first reading
//!   (as the live view sets it from the last);
//! - an offline render fitted to its picture (`fit_layer_to_frame`) draws the layer where the
//!   fixed one is white;
//! - at the seahorse valley, where the fixed center and stretch were measured, the fit is about
//!   them, so a view the layer was tuned on looks as before.

use super::SelfCheck;
use crate::{ColorMethod, FractalKind};
use fractadyne_core::coloring::{BandTexture, StatFit, LAYER_CONTRAST_DEFAULT};
use fractadyne_core::Viewport;
use fractadyne_gpu::{StatHistRange, StatReading, CTR_STAT_HIST, STAT_HIST_BUCKETS};
use super::{push_check, Suite};

/// The frames' size.
const W: u32 = 320;
const H: u32 = 200;
/// The star target (a tour's, 2026-12-09) and its zoom, 2^40.
const STAR: [&str; 2] = [
    "-0.56220262152303721274496959626296",
    "0.64281714907277524889962465662783",
];
const STAR_MAG: f64 = 1_099_511_627_776.0;
const STAR_ITER: u32 = 9_056;
/// The inside in a color no escaped pixel has, so the escaped can be told apart.
const INSIDE_MARK: [f32; 4] = [0.123, 0.456, 0.789, 1.0];

/// The stripe histogram's reading of `req`'s frame binned over `range`. Never inlined: a render's
/// counters are inline in its result.
#[inline(never)]
fn gpu_reading(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
    range: (f32, f32),
) -> Option<StatReading> {
    let mut r = Box::new(req.clone());
    r.stat_hist = StatHistRange {
        lanes: [Some(range), None],
    };
    let (progress, cancel) = (
        std::sync::atomic::AtomicU32::new(0),
        std::sync::atomic::AtomicBool::new(false),
    );
    let out = fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()?;
    let hist: Vec<u32> = out.counters[CTR_STAT_HIST..CTR_STAT_HIST + STAT_HIST_BUCKETS]
        .iter()
        .map(|&n| n.min(u64::from(u32::MAX)) as u32)
        .collect();
    fractadyne_gpu::stat_reading(&hist, range)
}

/// The exact fit of the stripe average over `req`'s frame, from its lanes.
#[inline(never)]
fn exact_fit(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
) -> Option<StatFit> {
    let r = fractadyne_gpu::render_lanes(device, queue, req, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()?;
    crate::layer_fit::stat_fits_of_lanes(&r.pixels, &r.aux, [true, false])[0]
}

/// The share of `req`'s escaped pixels drawn white (every channel at 0.99 or more), and how many
/// escaped.
#[inline(never)]
fn white_share(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
) -> Option<(f64, usize)> {
    let (progress, cancel) = (
        std::sync::atomic::AtomicU32::new(0),
        std::sync::atomic::AtomicBool::new(false),
    );
    let out = fractadyne_gpu::render_export(device, queue, req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()?;
    let escaped: Vec<&[f32]> = out
        .pixels
        .chunks_exact(4)
        .filter(|p| (0..3).any(|c| (p[c] - INSIDE_MARK[c]).abs() > 1.0e-6))
        .collect();
    let white = escaped
        .iter()
        .filter(|p| (0..3).all(|c| p[c] >= 0.99))
        .count();
    Some((white as f64 / escaped.len().max(1) as f64, escaped.len()))
}

impl crate::FractadyneApp {
    /// The request for a frame of the view at `re`, `im` and `mag`: Smooth with the stripe layer
    /// (contrast 4, opacity 1, hard light), `iter` iterations, the inside marked, no fit.
    fn slf_request(
        &mut self,
        re: &str,
        im: &str,
        mag: f64,
        iter: u32,
    ) -> Box<fractadyne_gpu::ExportRequest> {
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 160).expect("the view's coordinate");
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = ColorMethod::Smooth;
        self.coloring.interior = None;
        self.coloring.band_texture = BandTexture::None;
        self.coloring.use_custom_palette = false;
        // The default density, at which the views were measured: a whole-orbit average depends on
        // it (at density 5 the star target's median is about 0.50, at 6 about 0.75).
        self.coloring.stripe_freq = 6.0;
        self.coloring.stat_layer = BandTexture::Stripe;
        self.coloring.stat_layer_blend = fractadyne_core::coloring::BlendMode::HardLight;
        self.coloring.stat_layer_contrast = LAYER_CONTRAST_DEFAULT;
        self.coloring.stat_layer_opacity = 1.0;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = iter;
        let mut vp = Viewport::new(f64::from(W), f64::from(H));
        vp.set_center_mag(at(re), at(im), mag);
        let mut r = Box::new(self.current_export_request_for(&vp, false));
        (r.width, r.height, r.ss) = (W, H, 1);
        r.interior_col = INSIDE_MARK;
        r.stat_fit = Default::default();
        r
    }

    pub(super) fn stat_layer_fit_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let saved = (
            (
                self.fractal,
                self.julia_mode,
                self.coloring.color_method,
                self.coloring.interior,
            ),
            (
                self.coloring.stat_layer,
                self.coloring.stat_layer_blend,
                self.coloring.stat_layer_contrast,
                self.coloring.stat_layer_opacity,
            ),
            (
                self.coloring.band_texture,
                self.coloring.stripe_freq,
                self.coloring.use_custom_palette,
            ),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        let mut checks = Vec::new();
        let star = self.slf_request(STAR[0], STAR[1], STAR_MAG, STAR_ITER);
        let params = format!("a star-shaped target at 2^40 ({}, {}), {STAR_ITER} iterations, {W}x{H}, the stripe layer", &STAR[0][..12], &STAR[1][..11]);

        // The GPU's reading against the frame's own values.
        let exact = exact_fit(device, queue, &star);
        let full = StatHistRange::full();
        let first = gpu_reading(device, queue, &star, full);
        let range = fractadyne_gpu::next_stat_range(first.as_ref(), full);
        let second = gpu_reading(device, queue, &star, range);
        let close = match (exact, second) {
            (Some(e), Some(g)) => {
                let got = StatFit::of_window(g.window());
                g.resolved
                    && (got.center - e.center).abs() <= 0.05 * e.width
                    && (got.width - e.width).abs() <= 0.1 * e.width
            }
            _ => false,
        };
        checks.push(SelfCheck {
            category: "consistency",
            name: "the GPU's histogram of the stripe average finds the frame's own median and spread".into(),
            params: format!("{params}; read over the whole range, then over the range that reading set, against every pixel's exact values from the lanes"),
            result: format!(
                "exact {exact:?}; first reading {:?}; second {:?} (resolved {:?})",
                first.map(|r| StatFit::of_window(r.window())),
                second.map(|r| StatFit::of_window(r.window())),
                second.map(|r| r.resolved)
            ),
            threshold: "the second reading resolved, its median within 5% of the spread and its spread within 10% (the GPU counts the 4x4 grid)",
            pass: close,
        });

        // Fixed, the frame is white; fitted, it draws.
        let fixed = white_share(device, queue, &star);
        let mut fitted = star.clone();
        let fit = self.fit_layer_to_frame(device, queue, &mut fitted);
        let drawn = white_share(device, queue, &fitted);
        checks.push(SelfCheck {
            category: "consistency",
            name: "an offline render fits the stripe layer to its picture where the fixed one is white".into(),
            params: params.clone(),
            result: format!("white: {fixed:?} (share, escaped pixels) at the fixed center and stretch, {drawn:?} fitted ({fit:?})"),
            threshold: "fixed: 90% or more white; fitted: under 20%",
            pass: fixed.is_some_and(|(s, n)| s >= 0.9 && n * 2 >= (W * H) as usize)
                && drawn.is_some_and(|(s, _)| s < 0.2)
                && fit.is_some_and(|f| f[0].is_some()),
        });

        // Where the fixed center and stretch were measured, the fit is about them.
        let mut seahorse = self.slf_request("-0.7435", "0.1315", 800.0, 6_000);
        let fit = self
            .fit_layer_to_frame(device, queue, &mut seahorse)
            .and_then(|f| f[0]);
        let contrast = fit.map(|f| f.contrast(LAYER_CONTRAST_DEFAULT));
        checks.push(SelfCheck {
            category: "consistency",
            name: "at the seahorse valley the stripe layer's fit is about its fixed center and stretch".into(),
            params: format!("the seahorse valley, 0.008 wide, 6,000 iterations, {W}x{H}, the stripe layer at contrast 4"),
            result: format!("fit {fit:?}: the gray's contrast {contrast:?}"),
            threshold: "the center 0.45 to 0.56 (fixed 0.5), the contrast 3 to 5.5 (fixed 4)",
            pass: fit.is_some_and(|f| (0.45..=0.56).contains(&f.center)) && contrast.is_some_and(|c| (3.0..=5.5).contains(&c)),
        });

        (
            (
                self.fractal,
                self.julia_mode,
                self.coloring.color_method,
                self.coloring.interior,
            ),
            (
                self.coloring.stat_layer,
                self.coloring.stat_layer_blend,
                self.coloring.stat_layer_contrast,
                self.coloring.stat_layer_opacity,
            ),
            (
                self.coloring.band_texture,
                self.coloring.stripe_freq,
                self.coloring.use_custom_palette,
            ),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        ) = saved;
        checks
    }
}

impl crate::FractadyneApp {
    // ---- The statistics layer fitted to each picture (2026-12-09) ----
    // A star-shaped target the fixed layer drew white: `stat_layer_fit`.
    pub(super) fn group_stat_layer_fit(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.stat_layer_fit_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
