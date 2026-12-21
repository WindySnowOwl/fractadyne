//! The self-test `angle-colorings` (coloring plan D1): the colorings by the angle of the escaping
//! orbit's final z, over the Smooth method, and the rays.
//!
//! - **The angle turns as fast as its slope says.** `AngleForm::slope` takes it from the count's
//!   fraction and the distance; here, against the angle of the next pixels in the lanes the GPU
//!   writes, on every path (direct, df32, floatexp), at three degrees (one with its own escape
//!   radius), a Julia set and Phoenix.
//! - **Each coloring is its definition.** Binary decomposition, the rays (alone, and with the
//!   equipotential lines) and Angle phase, each export against the CPU's applied to the lanes and to
//!   the export without it, at each of those frames. A control each.
//! - **A frame without the angle keeps its colors.** The color pass over lanes whose angle is zero
//!   (a frame drawn before the angle was asked for, a strip) is the plain picture to the bit.
//! - **Angle phase is anti-aliased by its own part of the footprint**: with a palette that hardly
//!   moves along the count, closer to 8x8 samples than point sampled.
//! - **Normalized exports and zoom videos fit only Smooth.** They fit the palette to the range of the
//!   escape COUNT, which only Smooth colors by. Decomposition's value, an angle from 0 to 1, came out
//!   one flat color (D1 let it in, found by the user's question, 2026-11-29); Distance and Fringe
//!   lost their colors too, zoom videos of them with the default settings.
//! - **The corrected and the normalized exports carry the angle.** At a Julia view the corrector
//!   works on (it flags about 150 pixels and takes a dozen references there; the seahorse at 1e8x
//!   flags 8, none of them a pixel from the set), every pixel it replaces has its own angle (against
//!   a double-double orbit), and both exports darken by it.

use super::SelfCheck;
use crate::FractalKind;
use fractadyne_core::coloring::{angle_turn, binary_below, grid_weight, ray_weight, AngleForm, StatSet};
use fractadyne_core::Viewport;
use fractadyne_gpu::{AngleColoring, ExportRequest, GridLines};
use super::{push_check, Suite};

/// The frames' size.
const W: u32 = 160;
const H: u32 = 100;

/// One frame: its request, which carries the angle and draws none of it, and its lanes.
struct Frame {
    name: &'static str,
    req: Box<ExportRequest>,
    form: AngleForm,
    main: Vec<f32>,
    aux: Vec<f32>,
}

/// A texel's count, distance in pixels (`None` without one) and angle, where it escaped with an
/// angle.
fn texel(main: &[f32], aux: &[f32], i: usize) -> Option<(f64, Option<f64>, f64)> {
    let (mu, de) = (main[i * 4], main[i * 4 + 3]);
    let turn = angle_turn(f64::from(aux[i * 4 + 3]))?;
    (mu >= 0.0).then(|| (f64::from(mu), (de <= 1.0e20).then(|| f64::from(de.min(60.0)).exp2()), turn))
}

/// Pixels of `plain` (RGBA) under Binary decomposition at `strength`, by the planes' angle; `shift`
/// turns every angle first (the control's half a turn darkens the other half).
fn darkened(plain: &[f32], main: &[f32], aux: &[f32], form: &AngleForm, strength: f64, shift: f64) -> Vec<[f64; 3]> {
    plain
        .chunks_exact(4)
        .enumerate()
        .map(|(i, px)| {
            let rgb = [f64::from(px[0]), f64::from(px[1]), f64::from(px[2])];
            let Some((mu, d, turn)) = texel(main, aux, i) else { return rgb };
            let slope = d.map_or(0.0, |d| form.slope(mu, d));
            let dark = strength * binary_below((turn + shift).rem_euclid(1.0), slope);
            if dark <= 0.0 {
                return rgb;
            }
            let l = fractadyne_color::adjust::srgb_to_oklab(rgb)[0];
            fractadyne_color::adjust::with_lightness(rgb, l * (1.0 - dark))
        })
        .collect()
}

/// The share of pixels more than one 8-bit level from `want`, the largest gap in levels and its
/// pixel; all of them when the sizes differ.
fn apart(got: &[f32], want: &[[f64; 3]]) -> (f64, f64, usize) {
    if got.len() != want.len() * 4 || want.is_empty() {
        return (1.0, f64::INFINITY, 0);
    }
    let (mut bad, mut worst, mut at) = (0usize, 0.0f64, 0usize);
    for (i, (px, w)) in got.chunks_exact(4).zip(want).enumerate() {
        let d = (0..3).map(|k| (f64::from(px[k]) - w[k]).abs() * 255.0).fold(0.0, f64::max);
        if d > worst {
            (worst, at) = (d, i);
        }
        bad += usize::from(!(d <= 1.0));
    }
    (bad as f64 / want.len() as f64, worst, at)
}

/// The palette at `t` as the shader's `palette` fetches it.
fn palette(req: &ExportRequest, t: f64) -> [f64; 3] {
    let n = req.lut.len() as i64;
    let t = t.rem_euclid(1.0);
    let at = |i: i64| req.lut[i.rem_euclid(n) as usize];
    if !req.lut_smooth {
        let c = at(((t * n as f64) as i64).clamp(0, n - 1));
        return std::array::from_fn(|k| f64::from(c[k]));
    }
    let x = t * n as f64 - 0.5;
    let (a, b, f) = (at(x.floor() as i64), at(x.floor() as i64 + 1), x - x.floor());
    std::array::from_fn(|k| f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * f)
}

#[inline(never)]
fn export(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, req: &ExportRequest, change: impl Fn(&mut ExportRequest)) -> Vec<f32> {
    let mut r = Box::new(req.clone());
    change(&mut r);
    let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
    match fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel) {
        Ok(x) => x.pixels,
        Err(e) => {
            crate::harness::selftest::gpu_error(&e, "render_export");
            Vec::new()
        }
    }
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn angle_coloring_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved_spec = self.coloring_spec();
        let saved = (self.fractal, self.julia_mode, self.julia_c, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter);
        self.dual = false;
        self.render_cfg.auto_iter = false;
        self.effects.light = false;
        self.effects.de = false;
        self.effects.edge = false;
        self.effects.grid = false;
        self.coloring.hook.turn_off();
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("unity").unwrap_or(0);
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        self.coloring.normalize_live = false;
        self.coloring.normalize_fit = false;
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        self.coloring.wrap = fractadyne_core::coloring::Wrap::Repeat;
        self.coloring.steps = 0;
        self.coloring.iter_div = 1;
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        let mut checks = vec![self.angle_is_carried()];
        // The rays have every frame below carry the angle; nothing draws it unless a check does.
        self.coloring.rays = true;
        let frames = self.angle_frames(device, queue);
        checks.push(slopes(&frames));
        for k in 0..4 {
            checks.push(definition(device, queue, &frames, k));
        }
        checks.push(without_the_angle(device, queue, &frames));
        checks.push(phase_footprint(device, queue, &frames));
        checks.extend(self.angle_through_other_exports(device, queue));
        (self.fractal, self.julia_mode, self.julia_c, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved;
        self.apply_coloring_spec(&saved_spec);
        checks
    }

    /// Each option alone has a Smooth frame carry the final angle and nothing else, in every band; none
    /// on, or Binary decomposition on at strength 0, it carries nothing.
    #[inline(never)]
    fn angle_is_carried(&mut self) -> SelfCheck {
        let angle = StatSet::of(crate::Stat::Angle);
        // (name, phase, binary, its strength, rays, what the frame carries)
        let cases = [
            ("none", 0.0, false, 0.5, false, StatSet::NONE),
            ("Angle phase", -0.5, false, 0.5, false, angle),
            ("Binary decomposition", 0.0, true, 0.5, false, angle),
            ("Binary decomposition at strength 0", 0.0, true, 0.0, false, StatSet::NONE),
            ("the rays", 0.0, false, 0.5, true, angle),
        ];
        let mut wrong = Vec::new();
        for (name, phase, binary, strength, rays, want) in cases {
            self.coloring.angle_phase = phase;
            self.coloring.binary_decomposition = binary;
            self.coloring.binary_strength = strength;
            self.coloring.rays = rays;
            for mode in [crate::RenderMode::Df32Pert, crate::RenderMode::Direct, crate::RenderMode::Floatexp] {
                let got = self.coloring.orbit_stats(mode);
                if got != want {
                    wrong.push(format!("{name} in {mode:?}: {got}"));
                }
            }
        }
        self.coloring.angle_phase = 0.0;
        self.coloring.binary_decomposition = false;
        self.coloring.rays = false;
        SelfCheck {
            category: "consistency",
            name: "each angle coloring has the frame carry the final angle alone".into(),
            params: format!("a Smooth view with {}, in each precision mode", cases.map(|c| c.0).join(", ")),
            result: if wrong.is_empty() { "as expected in every case".into() } else { wrong.join("; ") },
            threshold: "the angle alone where one is on, nothing where none changes a color",
            pass: wrong.is_empty(),
        }
    }

    /// The frames the definitions are checked on, each with its lanes.
    #[inline(never)]
    fn angle_frames(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<Frame> {
        let tour = (crate::harness::corpus_view::CORPUS_07_RE, crate::harness::corpus_view::CORPUS_07_IM);
        // (name, formula, Julia c, center, magnification, iterations)
        type View = (&'static str, FractalKind, Option<(f64, f64)>, (&'static str, &'static str), f64, u32);
        let views: [View; 7] = [
            ("the overview, direct", FractalKind::Mandelbrot, None, ("-0.75", "0.01"), 1.0, 1_000),
            ("1e10x, df32", FractalKind::Mandelbrot, None, tour, 1e10, 8_000),
            ("1e30x, floatexp", FractalKind::Mandelbrot, None, tour, 1e30, 40_000),
            ("Multibrot 3", FractalKind::Multibrot3, None, ("0.01", "0.02"), 1.0, 500),
            ("Multibrot 8, escaping at 128", FractalKind::Multibrot8, None, ("0.01", "0.02"), 1.0, 500),
            ("a Julia set", FractalKind::Mandelbrot, Some((-0.8, 0.156)), ("0.01", "0.02"), 1.0, 1_000),
            ("Phoenix", FractalKind::Phoenix, None, ("0.01", "0.02"), 1.0, 500),
        ];
        let mut out = Vec::new();
        for (name, kind, julia, (re, im), mag, iter) in views {
            self.fractal = kind;
            self.julia_mode = julia.is_some();
            if let Some(c) = julia {
                self.julia_c = c;
            }
            self.render_cfg.max_iter = iter;
            let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("a view's coordinate");
            let mut vp = Viewport::new(f64::from(W), f64::from(H));
            vp.set_center_mag(at(re), at(im), mag);
            let mut req = Box::new(self.lanes_request_for(&vp, julia.is_some(), None));
            (req.width, req.height) = (W, H);
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            req.angle = AngleColoring::default();
            req.grid = GridLines::default();
            let lanes = fractadyne_gpu::render_lanes(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET);
            let (main, aux) = match lanes {
                Ok(l) => (l.pixels, l.aux),
                Err(e) => {
                    crate::harness::selftest::gpu_error(&e, "render_lanes");
                    (Vec::new(), Vec::new())
                }
            };
            let form = AngleForm::of(req.formula);
            out.push(Frame { name, req, form, main, aux });
        }
        out
    }

    /// The corrected and the normalized exports with the angle.
    #[inline(never)]
    fn angle_through_other_exports(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        const N: u32 = 220;
        const C: (f64, f64) = (-0.7269, 0.1889);
        const ITER: u32 = 3_000;
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = true;
        self.julia_c = C;
        self.render_cfg.max_iter = ITER;
        self.coloring.rays = false;
        self.coloring.binary_decomposition = true;
        self.coloring.binary_strength = 0.7;
        let mut vp = Viewport::new(f64::from(N), f64::from(N));
        let zero = || fractadyne_core::parse_bf_prec("0", 256).expect("the view's center");
        vp.set_center_mag(zero(), zero(), 1e6);
        let form = AngleForm::of(fractadyne_core::formula::MANDELBROT);
        let mut base = Box::new(self.current_export_request_for(&vp, true));
        (base.width, base.height, base.ss) = (N, N, 1);
        base.aa_palette = fractadyne_gpu::PaletteAa::Off;
        let mut checks = Vec::new();

        // The gather pass's angle against the tiled pass's, on pixels across the frame.
        let n = N as usize;
        let idx: Vec<usize> = (0..600).map(|k| (k * 7919) % (n * n)).collect();
        let coords: Vec<[u32; 2]> = idx.iter().map(|&i| [(i % n) as u32, (i / n) as u32]).collect();
        let budget = crate::tunables::CORRECT_WORK_BUDGET;
        let tiled = fractadyne_gpu::render_iter_tiled_aux(device, queue, &base, budget, None, None, None).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled_aux")).ok();
        let gathered = fractadyne_gpu::render_iter_gather(device, queue, &base, &coords, budget, None).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_gather")).ok();
        let (mut differ, mut with_angle) = (usize::MAX, 0usize);
        if let (Some(t), Some(g)) = (&tiled, &gathered) {
            if g.aux.len() == idx.len() * 4 && t.aux.len() == n * n * 4 {
                differ = 0;
                for (k, &i) in idx.iter().enumerate() {
                    differ += usize::from((0..4).any(|c| t.aux[i * 4 + c].to_bits() != g.aux[k * 4 + c].to_bits()));
                    with_angle += usize::from(g.aux[k * 4 + 3] != 0.0);
                }
            }
        }
        checks.push(SelfCheck {
            category: "Glitch",
            name: "the gather pass returns the tiled pass's angle to the bit".into(),
            params: format!("the Julia set of {C:?} at 1e6x, {N}x{N}, {ITER} iterations, Binary decomposition on; {} scattered pixels", idx.len()),
            result: format!("{differ} differ; {with_angle} have an angle"),
            threshold: "0 differ, 300 or more have an angle",
            pass: differ == 0 && with_angle >= 300,
        });

        // Every pixel the corrector replaced has its own angle, against a double-double orbit. They
        // lie between a hundredth of a pixel and 2^-72 of one from the Julia set, where the angle turns
        // faster than any pixel position is known (the GPU's agreed with the orbit's to 1.7e-5 px or
        // better at all 31, RTX 3080, 2026-11-28): judged up to 2,500 turns a pixel, where a twentieth
        // of a turn is 2e-5 px.
        const STEEPEST: f64 = 2_500.0;
        let mut flagging = base.clone();
        flagging.glitch_on = 1;
        let before = fractadyne_gpu::render_iter_tiled_aux(device, queue, &flagging, budget, None, None, None).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled_aux")).ok();
        let fixed = self.render_corrected_iter(device, queue, &vp, true, N, N, 40, Some(&base), crate::render::CorrectionBudget::UNBOUNDED);
        let (mut flagged, mut judged, mut right, mut before_right) = (0usize, 0usize, 0usize, 0usize);
        let mut missing = usize::MAX;
        if let (Some(b), Some(f)) = (&before, &fixed) {
            if f.aux.len() == f.pixels.len() && b.aux.len() == f.aux.len() {
                missing = 0;
                for i in 0..n * n {
                    missing += usize::from(f.pixels[i * 4] >= 0.0 && f.aux[i * 4 + 3] == 0.0);
                    if b.pixels[i * 4] >= -1.5 {
                        continue;
                    }
                    flagged += 1;
                    let Some((mu, Some(d), turn)) = texel(&f.pixels, &f.aux, i) else { continue };
                    if form.slope(mu, d) > STEEPEST {
                        continue;
                    }
                    if let Some(want) = dd_turn(&vp.pixel_to_complex((i % n) as f64 + 0.5, (i / n) as f64 + 0.5), C, ITER) {
                        let near = |t: f64| ((t - want + 0.5).rem_euclid(1.0) - 0.5).abs() < 0.05;
                        judged += 1;
                        right += usize::from(near(turn));
                        before_right += usize::from(angle_turn(f64::from(b.aux[i * 4 + 3])).is_some_and(near));
                    }
                }
            }
        }
        checks.push(SelfCheck {
            category: "Glitch",
            name: "every pixel the corrector replaces has its own angle".into(),
            params: "as above, the pixels the base pass flagged, where the angle turns at most 2,500 times a pixel, against a double-double orbit's angle; the same pixels' angles before the correction as the control".into(),
            result: format!("{flagged} flagged, {judged} judged, {right} within 0.05 of a turn ({before_right} before the correction); {missing} escaped pixels without an angle in the corrected frame"),
            threshold: "15 judged or more, 90% of them within 0.05, at most half before the correction; no escaped pixel without an angle",
            pass: judged >= 15 && right * 10 >= judged * 9 && before_right * 2 <= judged && missing == 0,
        });

        // Both exports against the same export without Binary decomposition, darkened by the planes.
        let strength = 0.7;
        let verdict = |got: Option<Vec<f32>>, plain: Option<Vec<f32>>, planes: Option<(&Vec<f32>, &Vec<f32>)>| -> (bool, String) {
            let (Some(got), Some(plain), Some((main, aux))) = (got, plain, planes) else {
                return (false, "no render".into());
            };
            if main.len() != plain.len() || aux.len() != plain.len() {
                return (false, format!("planes of {} and {} floats for {} of color", main.len(), aux.len(), plain.len()));
            }
            let (bad, worst, _) = apart(&got, &darkened(&plain, main, aux, &form, strength, 0.0));
            let (ctl, ..) = apart(&got, &darkened(&plain, main, aux, &form, strength, 0.5));
            (bad <= 0.005 && ctl >= 0.1, format!("{:.2}% apart (max {worst:.2} levels); the other half darkened, the control, {:.1}%", bad * 100.0, ctl * 100.0))
        };
        let mut plain_base = base.clone();
        plain_base.angle = AngleColoring::default();
        let unbounded = crate::render::CorrectionBudget::UNBOUNDED;
        let on = self.render_export_corrected(device, queue, &vp, true, N, N, Some(&base), unbounded).map(|r| r.pixels);
        let off = self.render_export_corrected(device, queue, &vp, true, N, N, Some(&plain_base), unbounded).map(|r| r.pixels);
        let (pass, result) = verdict(on, off, fixed.as_ref().map(|f| (&f.pixels, &f.aux)));
        checks.push(SelfCheck {
            category: "export",
            name: "a glitch-corrected export darkens by its own angle".into(),
            params: format!("the same Julia view, {N}x{N}, ss 1, Binary decomposition at {strength}, against the corrected export without it darkened by the corrected planes"),
            result,
            threshold: "at most 0.5% of the pixels more than 1 level apart; the control 10% or more",
            pass,
        });
        let normalized = |req: &ExportRequest| {
            self.render_export_normalized(device, queue, &vp, true, N, N, 1, crate::render::NormRange::OwnFrame, None, Some(req), budget).map(|(r, _)| r.pixels)
        };
        let (on, off) = (normalized(&base), normalized(&plain_base));
        let (pass, result) = verdict(on, off, tiled.as_ref().map(|t| (&t.pixels, &t.aux)));
        checks.push(SelfCheck {
            category: "export",
            name: "a normalized export darkens by its own angle".into(),
            params: "as above, the normalized export at its own range, against the one without Binary decomposition darkened by the tiled planes".into(),
            result,
            threshold: "at most 0.5% of the pixels more than 1 level apart; the control 10% or more",
            pass,
        });
        self.coloring.binary_decomposition = false;

        // Only Smooth is fitted (the caller renders the others' plain export): with Angle phase on,
        // so that it carries the angle, as every method here is drawn. And a zoom video fits the same
        // methods, here with "Normalize deep colors" on, as it is by default.
        let live = self.coloring.normalize_live;
        self.coloring.normalize_live = true;
        self.coloring.angle_phase = 1.0;
        let (mut exports, mut videos) = (Vec::new(), Vec::new());
        for method in crate::ColorMethod::ALL {
            self.coloring.color_method = method;
            let mut req = Box::new(self.current_export_request_for(&vp, true));
            (req.width, req.height, req.ss) = (N, N, 1);
            if self.render_export_normalized(device, queue, &vp, true, N, N, 1, crate::render::NormRange::OwnFrame, None, Some(&req), budget).is_some() {
                exports.push(method);
            }
            if self.assembly_normalizes() {
                videos.push(method);
            }
        }
        self.coloring.normalize_live = live;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.angle_phase = 0.0;
        let smooth = [crate::ColorMethod::Smooth];
        checks.push(SelfCheck {
            category: "export",
            name: "a normalized export and a zoom video fit only Smooth".into(),
            params: "the same Julia view in every method, Angle phase at 1; the zoom video's switch with Normalize deep colors on".into(),
            result: format!("fitted: exports {exports:?}, zoom videos {videos:?}"),
            threshold: "Smooth in both, and no other method",
            pass: exports == smooth && videos == smooth,
        });
        checks
    }
}

/// A double-double: about 32 digits.
#[derive(Clone, Copy)]
struct Dd(f64, f64);

impl Dd {
    fn sum(a: f64, b: f64) -> Dd {
        let s = a + b;
        let t = s - a;
        Dd(s, (a - (s - t)) + (b - t))
    }
    fn add(self, o: Dd) -> Dd {
        let (s, t) = (Dd::sum(self.0, o.0), Dd::sum(self.1, o.1));
        let v = Dd::sum(s.0, s.1 + t.0);
        Dd::sum(v.0, v.1 + t.1)
    }
    fn mul(self, o: Dd) -> Dd {
        let p = self.0 * o.0;
        Dd::sum(p, self.0.mul_add(o.0, -p) + (self.0 * o.1 + self.1 * o.0))
    }
}

/// The angle of the first iterate of z^2 + c past 256 from `z0`, in turns, in double-double. Not f64:
/// the corrector's pixels lie hundredths of a pixel from the Julia set and less, and this view is
/// centered on the critical point, where z0^2 is 1e-12 beside c: one f64 rounding of z0^2 + c is
/// the pixel moved by thousandths of a pixel, a quarter of a turn there.
fn dd_turn(z0: &(fractadyne_core::BigFloat, fractadyne_core::BigFloat), c: (f64, f64), max_iter: u32) -> Option<f64> {
    let dd = |v: &fractadyne_core::BigFloat| {
        let hi = fractadyne_core::to_f64(v);
        Dd(hi, fractadyne_core::to_f64(&fractadyne_core::add_f64(v, -hi, 256)))
    };
    let (mut x, mut y) = (dd(&z0.0), dd(&z0.1));
    let (cx, cy) = (Dd(c.0, 0.0), Dd(c.1, 0.0));
    for _ in 0..=max_iter {
        let (xx, yy) = (x.mul(x), y.mul(y));
        if xx.0 + yy.0 > 65_536.0 {
            return Some((y.0.atan2(x.0) / std::f64::consts::TAU).rem_euclid(1.0));
        }
        let xy = x.mul(y);
        (x, y) = (xx.add(Dd(-yy.0, -yy.1)).add(cx), xy.add(xy).add(cy));
    }
    None
}

/// The slope against the angle's difference to the next pixels, where a pixel is under a twentieth of
/// a turn: the median of their ratio at each frame. The control: the slope with half a count more on
/// nu's floor.
#[inline(never)]
fn slopes(frames: &[Frame]) -> SelfCheck {
    let (mut ok, mut off, mut lines) = (true, true, Vec::new());
    for f in frames {
        let (mut near, mut wrong) = (Vec::new(), Vec::new());
        let shifted = AngleForm { nu_floor: f.form.nu_floor + 0.5, ..f.form };
        if f.aux.len() == (W * H * 4) as usize {
            for y in 1..H as usize - 1 {
                for x in 1..W as usize - 1 {
                    let at = |x: usize, y: usize| texel(&f.main, &f.aux, y * W as usize + x);
                    let (Some((mu, Some(d), t)), Some(l), Some(r), Some(u), Some(b)) = (at(x, y), at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)) else { continue };
                    let slope = f.form.slope(mu, d);
                    // All five in one band (the angle jumps at a band's edge) and far from the set
                    // against the pixel.
                    if slope > 0.05 || d < 8.0 || [l.0, r.0, u.0, b.0].iter().any(|m| (m - mu).abs() > 0.4) {
                        continue;
                    }
                    let gap = |p: f64, q: f64| (p - q + 0.5).rem_euclid(1.0) - 0.5;
                    let g = (0.5 * gap(r.2, l.2)).hypot(0.5 * gap(b.2, u.2));
                    // ...and no band's edge between them.
                    if [l.2, r.2, u.2, b.2].iter().any(|p| gap(*p, t).abs() > 3.0 * slope) {
                        continue;
                    }
                    near.push(g / slope);
                    wrong.push(g / shifted.slope(mu, d));
                }
            }
        }
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        };
        let n = near.len();
        let (m, w) = (median(&mut near), median(&mut wrong));
        ok &= n >= 100 && (m - 1.0).abs() <= 0.03;
        off &= (w - 1.0).abs() > 0.05;
        lines.push(format!("{}: {m:.4} over {n} pixels ({w:.3})", f.name));
    }
    SelfCheck {
        category: "consistency",
        name: "the angle turns as fast as its slope says".into(),
        params: format!("{W}x{H} lanes of each frame; the angle's change to the next pixels over the slope from the count and the distance, the median over pixels 8 px or more from the set, away from band edges; nu's floor half a count off as the control"),
        result: lines.join("; "),
        threshold: "100 pixels or more and a median within 3% of 1 at every frame; the control more than 5% off at every one",
        pass: ok && off && !frames.is_empty(),
    }
}

/// One coloring (0 Binary decomposition, 1 the rays alone, 2 the rays and the equipotential lines, 3
/// Angle phase) against its definition on the lanes, at every frame.
#[inline(never)]
fn definition(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, frames: &[Frame], k: usize) -> SelfCheck {
    let (what, how) = [
        ("Binary decomposition", "at 0.7: `binary_below` of the angle and its slope, taken off the OKLab lightness; the other half as the control"),
        ("the rays alone", "12 px apart, 1.5 px wide, at full strength, white: `ray_weight`; a quarter turn off as the control"),
        ("the rays with the equipotential lines", "16 px apart, 1.5 px wide, at 0.6, black: the larger of `grid_weight` and `ray_weight`; the equipotential lines alone as the control"),
        ("Angle phase", "at 1 and at -0.25: the palette at the count's position plus the phase times the angle; the other way round as the control"),
    ][k];
    let (mut ok, mut lines) = (!frames.is_empty(), Vec::new());
    for f in frames {
        let plain = export(device, queue, &f.req, |_| {});
        if plain.len() != f.aux.len() || f.main.len() != f.aux.len() || plain.is_empty() {
            ok = false;
            lines.push(format!("{}: no render, or planes of another size", f.name));
            continue;
        }
        let cpu_lines = |g: &GridLines, shift: f64, rays: bool| -> Vec<[f64; 3]> {
            plain
                .chunks_exact(4)
                .enumerate()
                .map(|(i, px)| {
                    let (mu, de) = (f64::from(f.main[i * 4]), f.main[i * 4 + 3]);
                    let (spacing, width, strength) = (f64::from(g.spacing), f64::from(g.width), f64::from(g.strength));
                    let mut w = 0.0f64;
                    if mu >= 0.0 && de <= 1.0e20 {
                        let d = f64::from(de.min(60.0)).exp2();
                        if g.on {
                            w = grid_weight(mu, d, f.form.ln_p, spacing, width, strength, 1.0);
                        }
                        if let Some((_, _, turn)) = texel(&f.main, &f.aux, i).filter(|_| rays) {
                            w = w.max(ray_weight((turn + shift).rem_euclid(1.0), mu, d, &f.form, spacing, width, strength, 1.0));
                        }
                    }
                    std::array::from_fn(|c| f64::from(px[c]) + (f64::from(g.color[c]) - f64::from(px[c])) * w)
                })
                .collect()
        };
        let cpu_phase = |phase: f64| -> Vec<[f64; 3]> {
            plain
                .chunks_exact(4)
                .enumerate()
                .map(|(i, px)| match texel(&f.main, &f.aux, i) {
                    Some((mu, _, turn)) => palette(&f.req, mu * f64::from(f.req.cycle) + f64::from(f.req.offset) + phase * turn),
                    None => [f64::from(px[0]), f64::from(px[1]), f64::from(px[2])],
                })
                .collect()
        };
        // Each case's picture, what it should be, and the control.
        let cases: Vec<(Vec<f32>, Vec<[f64; 3]>, Vec<[f64; 3]>)> = match k {
            0 => vec![(
                export(device, queue, &f.req, |r| r.angle.binary = 0.7),
                darkened(&plain, &f.main, &f.aux, &f.form, 0.7, 0.0),
                darkened(&plain, &f.main, &f.aux, &f.form, 0.7, 0.5),
            )],
            1 => {
                let g = GridLines { on: false, rays: true, spacing: 12.0, width: 1.5, strength: 1.0, color: [1.0; 3] };
                // A quarter turn off moves every line but a level's of four or more a turn, so an
                // eighth of a line too: the control's own shift is not a whole number of lines.
                vec![(export(device, queue, &f.req, |r| r.grid = g), cpu_lines(&g, 0.0, true), cpu_lines(&g, 0.2371, true))]
            }
            2 => {
                let g = GridLines { on: true, rays: true, spacing: 16.0, width: 1.5, strength: 0.6, color: [0.0; 3] };
                vec![(export(device, queue, &f.req, |r| r.grid = g), cpu_lines(&g, 0.0, true), cpu_lines(&g, 0.0, false))]
            }
            _ => [1.0f32, -0.25]
                .into_iter()
                .map(|p| (export(device, queue, &f.req, |r| r.angle.phase = p), cpu_phase(f64::from(p)), cpu_phase(-f64::from(p))))
                .collect(),
        };
        // The phase's check needs the plain linear map.
        let mapped = k != 3 || (f.req.norm_mode == 0 && f.req.equalize.is_none());
        for (got, want, control) in &cases {
            let ((bad, worst, i), (ctl, ..)) = (apart(got, want), apart(got, control));
            ok &= mapped && bad <= 0.01 && ctl >= 0.02;
            // Where the worst pixel is, when it shows: the lane it read and the angle that gives.
            let at = if worst > 1.0 && i * 4 + 3 < f.aux.len() {
                format!(" at the lane {:e}, {:.7} of a turn", f.aux[i * 4 + 3], angle_turn(f64::from(f.aux[i * 4 + 3])).unwrap_or(-1.0))
            } else {
                String::new()
            };
            lines.push(format!("{}: {:.2}% apart (max {worst:.1} levels{at}), control {:.1}%", f.name, bad * 100.0, ctl * 100.0));
        }
    }
    SelfCheck {
        category: "export",
        name: format!("{what} is its definition"),
        params: format!("{W}x{H}, ss 1, point sampled, unity; {how}; on the lanes and the export without it"),
        result: lines.join("; "),
        threshold: "at most 1% of the pixels more than 1 level apart at every frame; the control 2% or more",
        pass: ok,
    }
}

/// The color pass over a frame's lanes with the angle zeroed, everything on, is the plain picture to
/// the bit; over the lanes as they are it is not (the control).
#[inline(never)]
fn without_the_angle(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, frames: &[Frame]) -> SelfCheck {
    let (mut ok, mut lines) = (!frames.is_empty(), Vec::new());
    for f in frames {
        let mut on = f.req.clone();
        on.angle = AngleColoring { phase: 0.75, binary: 0.8 };
        on.grid = GridLines { on: false, rays: true, spacing: 12.0, width: 1.5, strength: 1.0, color: [1.0; 3] };
        on.aa_palette = fractadyne_gpu::PaletteAa::Distance;
        let mut off = f.req.clone();
        off.aa_palette = fractadyne_gpu::PaletteAa::Distance;
        let zero = vec![0.0f32; f.aux.len()];
        let color = |r: &ExportRequest, aux: &[f32]| fractadyne_gpu::color_lanes(device, queue, r, &f.main, aux).ok().map(|x| x.pixels);
        let differ = |a: &Option<Vec<f32>>, b: &Option<Vec<f32>>| match (a, b) {
            (Some(a), Some(b)) if a.len() == b.len() && !a.is_empty() => a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count(),
            _ => usize::MAX,
        };
        let (none, plain, all) = if f.main.is_empty() { (None, None, None) } else { (color(&on, &zero), color(&off, &zero), color(&on, &f.aux)) };
        let (same, control) = (differ(&none, &plain), differ(&all, &plain));
        ok &= same == 0 && control > 1_000 && control != usize::MAX;
        lines.push(format!("{}: {same} values differ ({control} with the angle)", f.name));
    }
    SelfCheck {
        category: "consistency",
        name: "a frame without the angle keeps its colors".into(),
        params: "each frame's lanes colored with Angle phase, Binary decomposition and the rays on and the palette anti-aliased: with the angle lane zeroed against none of them on; with the angle as the control".into(),
        result: lines.join("; "),
        threshold: "0 values differ at every frame; the control more than 1,000",
        pass: ok,
    }
}

/// Angle phase's own footprint: at two palettes a turn over a palette that hardly moves along the
/// count, one sample a pixel anti-aliased is closer to 8x8 point samples than one point sample is. (With
/// the count's footprint alone the two would be the same picture.)
#[inline(never)]
fn phase_footprint(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, frames: &[Frame]) -> SelfCheck {
    let (mut ok, mut lines) = (true, Vec::new());
    let picked: Vec<&Frame> = frames.iter().filter(|f| f.name.starts_with("the overview") || f.name.starts_with("1e10x")).collect();
    for f in &picked {
        let render = |aa, ss| {
            export(device, queue, &f.req, |r| {
                r.angle.phase = 2.0;
                r.cycle = 1.0e-5;
                r.aa_palette = aa;
                r.ss = ss;
            })
        };
        let truth = render(fractadyne_gpu::PaletteAa::Off, 8);
        let mean = |p: &[f32]| {
            if p.len() != truth.len() || p.is_empty() {
                return f64::INFINITY;
            }
            p.iter().zip(&truth).map(|(a, b)| f64::from((a - b).abs())).sum::<f64>() / p.len() as f64
        };
        let point = mean(&render(fractadyne_gpu::PaletteAa::Off, 1));
        let (distance, neighbors) = (mean(&render(fractadyne_gpu::PaletteAa::Distance, 1)), mean(&render(fractadyne_gpu::PaletteAa::Neighbors, 1)));
        ok &= point.is_finite() && distance <= 0.9 * point && neighbors <= 0.95 * point;
        lines.push(format!("{}: point sampled {point:.5}, by the distance {distance:.5}, by the next pixels {neighbors:.5}", f.name));
    }
    SelfCheck {
        category: "export",
        name: "Angle phase is anti-aliased by its own footprint".into(),
        params: format!("{W}x{H}, two palette cycles a turn, a palette cycle every 100,000 counts (the count's own footprint near 0); the mean difference from 8x8 point samples"),
        result: lines.join("; "),
        threshold: "by the distance at most 0.9 of point sampled, by the next pixels at most 0.95, at both frames",
        pass: ok && picked.len() == 2,
    }
}

impl crate::FractadyneApp {
    // ---- the angle colorings and the rays (coloring plan D1): `angle_colorings` ----
    pub(super) fn group_angle_colorings(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.angle_coloring_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
