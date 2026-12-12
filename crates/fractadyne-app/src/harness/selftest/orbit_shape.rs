//! The self-test `orbit-shape` (coloring plan F3): the orbit's shape as the GPU accumulates it, against
//! core's `ShapeSum` along each sampled pixel's own orbit, iterated in arbitrary precision, mapped by
//! `fractadyne_gpu::shape_value` as the lane holds it.
//!
//! A frame's spread (the 1-99% range of its escaped pixels' lane) is what the fitted palette spans, so
//! an error is judged as a share of it: a small absolute error is a large one in a deep view, whose
//! whole spread can be a hundredth of a unit. The views: the seahorse valley in the direct loop, the
//! star target at 1e20 (df32, step by step) and at 1e40 (floatexp) with BLA on and off, whole orbits
//! and a tail.

use super::SelfCheck;
use crate::FractalKind;
use fractadyne_core::coloring::{ShapeKind, ShapeSum};
use fractadyne_core::{add_floatexp, FloatExp, Viewport};

/// The frames' size, and the sampled pixels across and down.
const W: u32 = 160;
const H: u32 = 100;
const SX: u32 = 16;
const SY: u32 = 10;

/// What one frame measured: its lane's spread, and the sampled escaped pixels' errors against the
/// judge, as shares of it.
struct Judged {
    spread: f64,
    errors: Vec<f64>,
    sa_skip: u32,
    note: String,
    bla_used: bool,
}

/// A sorted list's `q` quantile.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

impl crate::FractadyneApp {
    pub(super) fn orbit_shape_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let saved_spec = self.coloring_spec();
        let saved = (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.use_bla,
            self.render_cfg.series_approx,
        );
        self.fractal = FractalKind::Mandelbrot;
        (self.julia_mode, self.dual) = (false, false);
        self.render_cfg.auto_iter = false;
        self.render_cfg.use_bla = true;
        self.coloring.hook.turn_off();
        self.coloring.color_method = crate::ColorMethod::OrbitShape;
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        let star = (
            "-5.622026215230372127449695962629619262323360586420008593321040710646480406519801170093680228640766652668e-1",
            "6.428171490727752488996246566278309414729973976652820564054957159323664187387551726148229936564715015413e-1",
        );
        let mb3 = (
            "-7.542988421659047012682575462407727648742957195599927956575e-2",
            "1.150837642332408274574812674609472971463521952952769779238e+0",
        );
        // (name, center, magnification, iterations, kind, tail, BLA: 0 off, 1 on, 2 on with the
        // series it may force on taken off again, as the aux-bla checks isolate BLA, the family)
        type Case = (
            &'static str,
            (&'static str, &'static str),
            f64,
            u32,
            ShapeKind,
            u32,
            u8,
            FractalKind,
        );
        let cases: [Case; 26] = [
            (
                "the seahorse valley at 800x, direct",
                ("-0.7435", "0.1315"),
                800.0,
                6_000,
                ShapeKind::Spike,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "the seahorse valley at 800x, direct",
                ("-0.7435", "0.1315"),
                800.0,
                6_000,
                ShapeKind::Swirl,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "the seahorse valley at 800x, direct",
                ("-0.7435", "0.1315"),
                800.0,
                6_000,
                ShapeKind::Area,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "the seahorse valley at 800x, direct",
                ("-0.7435", "0.1315"),
                800.0,
                6_000,
                ShapeKind::Swept,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "the seahorse valley at 800x, direct",
                ("-0.7435", "0.1315"),
                800.0,
                6_000,
                ShapeKind::Modulus,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e20x, df32",
                star,
                1e20,
                20_000,
                ShapeKind::Spike,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e20x, df32",
                star,
                1e20,
                20_000,
                ShapeKind::Area,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e20x, df32",
                star,
                1e20,
                20_000,
                ShapeKind::Modulus,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA, no series",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                0,
                2,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, no BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                0,
                0,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Area,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA, no series",
                star,
                1e40,
                20_000,
                ShapeKind::Area,
                0,
                2,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, no BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Area,
                0,
                0,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Modulus,
                0,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA, no series",
                star,
                1e40,
                20_000,
                ShapeKind::Modulus,
                0,
                2,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, no BLA",
                star,
                1e40,
                20_000,
                ShapeKind::Modulus,
                0,
                0,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA, tail 256",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                256,
                1,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, BLA, no series, tail 256",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                256,
                2,
                FractalKind::Mandelbrot,
            ),
            (
                "1e40x, floatexp, no BLA, tail 256",
                star,
                1e40,
                20_000,
                ShapeKind::Spike,
                256,
                0,
                FractalKind::Mandelbrot,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, BLA",
                mb3,
                1e30,
                25_000,
                ShapeKind::Spike,
                0,
                1,
                FractalKind::Multibrot3,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, BLA, no series",
                mb3,
                1e30,
                25_000,
                ShapeKind::Spike,
                0,
                2,
                FractalKind::Multibrot3,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, no BLA",
                mb3,
                1e30,
                25_000,
                ShapeKind::Spike,
                0,
                0,
                FractalKind::Multibrot3,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, BLA",
                mb3,
                1e30,
                25_000,
                ShapeKind::Swirl,
                0,
                1,
                FractalKind::Multibrot3,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, BLA, no series",
                mb3,
                1e30,
                25_000,
                ShapeKind::Swirl,
                0,
                2,
                FractalKind::Multibrot3,
            ),
            (
                "Multibrot 3 at 1e30x, floatexp, no BLA",
                mb3,
                1e30,
                25_000,
                ShapeKind::Swirl,
                0,
                0,
                FractalKind::Multibrot3,
            ),
        ];
        let mut checks = Vec::new();
        for (name, (re, im), mag, iter, kind, tail, bla, fractal) in cases {
            self.fractal = fractal;
            self.render_cfg.max_iter = iter;
            self.coloring.orbit_shape = kind;
            (self.coloring.shape_tail, self.coloring.shape_tail_len) = (tail > 0, tail.max(4));
            let label = format!(
                "{name}: {}{}",
                kind.key(),
                if tail > 0 {
                    format!(", tail {tail}")
                } else {
                    String::new()
                }
            );
            let (pass, result) = match self.orbit_shape_judge(
                device,
                queue,
                (re, im),
                mag,
                iter,
                kind,
                tail,
                bla,
            ) {
                Some(j) => {
                    let mut e = j.errors.clone();
                    e.sort_by(f64::total_cmp);
                    let (med, p90, worst) = (
                        quantile(&e, 0.5),
                        quantile(&e, 0.9),
                        e.last().copied().unwrap_or(f64::NAN),
                    );
                    // BLA is asked of the floatexp cases, the only ones that take it, and at the star
                    // target the reference is a short escaper's: the series it forces on must seed
                    // them, so its prefix fold is judged (`shape_series_cap`).
                    let bla_ok = !(bla > 0 && mag > 1e28) || j.bla_used;
                    let series_ok = !(bla == 1 && mag > 1e28 && fractal == FractalKind::Mandelbrot)
                        || j.sa_skip > 0;
                    let pass = e.len() >= 40
                        && j.spread > 1e-3
                        && med <= 0.01
                        && p90 <= 0.05
                        && bla_ok
                        && series_ok;
                    (
                        pass,
                        format!(
                            "{} pixels judged, the lane's spread {:.4}: off by {:.2}% of it at the median, {:.2}% at the 90th percentile, {:.1}% at worst; BLA {}; series skip {} ({})",
                            e.len(),
                            j.spread,
                            100.0 * med,
                            100.0 * p90,
                            100.0 * worst,
                            if j.bla_used { "used" } else { "not used" },
                            j.sa_skip,
                            j.note
                        ),
                    )
                }
                None => (false, "a render failed".into()),
            };
            checks.push(SelfCheck {
                category: "Coloring",
                name: format!("the orbit's shape is its definition along each orbit ({label})"),
                params: format!("{W}x{H}, {iter} iterations; {} escaped pixels sampled on a {SX}x{SY} grid, each against core's ShapeSum along its own orbit in arbitrary precision", SX * SY),
                result,
                threshold: "40 pixels or more judged, the frame's lane not flat; off by at most 1% of its spread at the median and 5% at the 90th percentile; BLA used where asked (floatexp), and the series with it unless taken off",
                pass,
            });
        }
        (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.use_bla,
            self.render_cfg.series_approx,
        ) = saved;
        self.apply_coloring_spec(&saved_spec);
        checks
    }

    /// One frame's lanes against the judge (see the module note).
    #[allow(clippy::too_many_arguments)]
    fn orbit_shape_judge(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        (re, im): (&str, &str),
        mag: f64,
        iter: u32,
        kind: ShapeKind,
        tail: u32,
        bla: u8,
    ) -> Option<Judged> {
        let p = fractadyne_core::precision_for_magnification(mag) + 64;
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, p).expect("a view's coordinate");
        let (cx, cy) = (at(re), at(im));
        let mut vp = Viewport::new(f64::from(W), f64::from(H));
        vp.set_center_mag(cx.clone(), cy.clone(), mag);
        vp.precision = fractadyne_core::precision_for_magnification(mag);
        // Off as a render with BLA off is: before the reference is built, which then takes no series
        // either (a BLA build may force one on, `sa_short_escaper`, and fold its prefix from the tree).
        self.render_cfg.use_bla = bla > 0;
        let mut req = self.lanes_request_for(&vp, false, None);
        (req.width, req.height) = (W, H);
        if bla == 2 {
            req.sa_skip = 0;
        }
        let bla_used = req.bla_on != 0 && req.mode == 2;
        let lanes = match fractadyne_gpu::render_lanes(
            device,
            queue,
            &req,
            crate::tunables::CORRECT_WORK_BUDGET,
        ) {
            Ok(l) if l.aux.len() == l.pixels.len() && l.pixels.len() == (W * H * 4) as usize => l,
            Ok(_) => return None,
            Err(e) => {
                eprintln!("[selftest] GPU ERROR (render_lanes): {e}");
                return None;
            }
        };
        let escaped = |i: usize| lanes.pixels[i * 4] >= 0.0;
        let mut seen: Vec<f64> = (0..(W * H) as usize)
            .filter(|&i| escaped(i))
            .map(|i| f64::from(lanes.aux[i * 4]))
            .collect();
        seen.sort_by(f64::total_cmp);
        let spread = (quantile(&seen, 0.99) - quantile(&seen, 0.01)).max(1e-9);
        // A pixel's c: the view's center and its offset (imaginary up), as `iterate_at` lays it out.
        let upp = FloatExp::from_f64(Viewport::REFERENCE_HEIGHT / f64::from(H)).mul_f64(1.0 / mag);
        let zero = fractadyne_core::BigFloat::from_f64(0.0, p);
        let mut errors = Vec::new();
        for sy in 0..SY {
            for sx in 0..SX {
                let (x, y) = ((sx * W) / SX + W / (2 * SX), (sy * H) / SY + H / (2 * SY));
                let i = (y * W + x) as usize;
                if !escaped(i) {
                    continue;
                }
                let dx = f64::from(x) + 0.5 - f64::from(W) / 2.0;
                let dy = f64::from(H) / 2.0 - (f64::from(y) + 0.5);
                let c = (
                    add_floatexp(&cx, upp.mul_f64(dx), p),
                    add_floatexp(&cy, upp.mul_f64(dy), p),
                );
                let (orbit, _) = fractadyne_core::reference_orbit(
                    &zero,
                    &zero,
                    &c.0,
                    &c.1,
                    self.fractal.formula_id(),
                    iter,
                    p,
                );
                let z0 = fractadyne_core::sample_xy(&orbit[0]);
                let mut s = ShapeSum::new(kind, [z0.0, z0.1]).with_tail(tail);
                for z in &orbit[1..] {
                    let z = fractadyne_core::sample_xy(z);
                    s.step([z.0, z.1]);
                }
                let want = fractadyne_gpu::shape_value(kind, s.mean());
                errors.push((f64::from(lanes.aux[i * 4]) - want).abs() / spread);
            }
        }
        let note = format!("reference {} samples", req.orbit_len);
        Some(Judged {
            spread,
            errors,
            bla_used,
            sa_skip: req.sa_skip,
            note,
        })
    }
}
