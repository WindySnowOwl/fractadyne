//! The self-test `mass-motion` (design/masses.md §18): the masses' motion in the window. The masses at
//! a time are the same bytes however the window reaches it (fresh, playing on, scrubbing back) and the
//! core's (`Masses::moved`); a frame at a time draws the masses where the motion has them, bit for bit
//! as a frame drawn with them standing there; a mirror added or the momentum changed at a time past 0
//! acts at once; the picture moves with the time; and a looping preset's picture comes back after its
//! period.

use super::SelfCheck;
use fractadyne_core::masses::motion::{Motion, Preset};
use fractadyne_core::masses::Masses;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The frames' size.
const W: u32 = 160;
const H: u32 = 100;

/// Every setting's bits, in order (a motion's aside).
fn bits(m: &Masses) -> Vec<u64> {
    m.list()
        .iter()
        .flat_map(|m| [m.x, m.y, m.pull, m.swirl, m.soft])
        .map(f64::to_bits)
        .chain([u64::from(m.falloff.power()), m.momentum().to_bits()])
        .collect()
}

/// `masses` with their motion at time `t`.
fn at(masses: &Masses, t: f64) -> Masses {
    masses.clone().with_motion(Motion {
        t,
        ..*masses.motion()
    })
}

impl crate::FractadyneApp {
    pub(super) fn mass_motion_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.masses.clone()),
            (self.coloring.interior, self.coloring.color_method),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.fractal = crate::FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        self.coloring.color_method = crate::ColorMethod::Smooth;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (300, false);
        let mut checks = Vec::new();
        let eight = Preset::Eight.setup();

        // The masses at a time, however the window reaches it: from a fresh track, playing on to it,
        // scrubbing back to it from later; the core's from the start, every bit; and the bytes every
        // machine computes (the key pinned on the RTX 3080 box).
        use fractadyne_core::masses::motion::{EIGHT_PIN_KEY, EIGHT_PIN_T};
        let want = at(&eight, EIGHT_PIN_T).moved();
        let mut got = Vec::new();
        *self.mass_track.borrow_mut() = None;
        for t in [EIGHT_PIN_T, 0.5, 3.0, 7.9, EIGHT_PIN_T, 20.0, EIGHT_PIN_T] {
            self.masses = Some(at(&eight, t));
            if t == EIGHT_PIN_T {
                got.push(self.masses_now());
            }
        }
        let same = got
            .iter()
            .filter(|m| m.as_ref().map(bits) == Some(bits(&want)))
            .count();
        let moved = want.list()[0].x != eight.list()[0].x;
        let key = want.key();
        checks.push(SelfCheck {
            category: "consistency",
            name: "the masses at a time are the same bytes however the window reaches it, and on every machine".into(),
            params: format!("the figure eight at {EIGHT_PIN_T}: fresh, playing on from 7.9, back from 20; against Masses::moved and the key pinned on the RTX 3080 box"),
            result: format!(
                "{same} of {} the core's, bit for bit; moved from the start: {moved}; a motion of their own: {}; the key {key:#018x}",
                got.len(),
                got.iter().flatten().any(Masses::moving)
            ),
            threshold: "3 of 3, moved, none, the key 0x64e60ee0092801cb",
            pass: same == got.len()
                && got.len() == 3
                && moved
                && !got.iter().flatten().any(Masses::moving)
                && key == EIGHT_PIN_KEY,
        });

        // GPU frames at a time.
        let mut vp = Viewport::new(f64::from(W), f64::from(H));
        let c = |v: &str| fractadyne_core::parse_bf_prec(v, 128).expect("a coordinate");
        vp.set_center_mag(c("-0.5"), c("0"), 1.0);
        let frame = |app: &mut Self, m: Masses| {
            app.masses = Some(m);
            let mut r = Box::new(app.lanes_request_for(&vp, false, None));
            (r.width, r.height, r.ss) = (W, H, 1);
            fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
                .map(|o| o.pixels)
        };
        // The fraction of pixels whose escape value differs by more than `tol` (inside and escaped
        // count as different).
        let apart = |a: &[f32], b: &[f32], tol: f32| {
            let n = a.len() / 4;
            let off = (0..n)
                .filter(|&i| {
                    let (x, y) = (a[i * 4], b[i * 4]);
                    (x < 0.0) != (y < 0.0) || (x >= 0.0 && (x - y).abs() > tol)
                })
                .count();
            off as f64 / n.max(1) as f64
        };

        // A frame at a time draws the masses there, bit for bit as one with them standing there.
        let moving = frame(self, at(&eight, 7.0));
        let standing = frame(self, at(&eight, 7.0).moved());
        let (pass, result) = match (&moving, &standing) {
            (Some(a), Some(b)) if !a.is_empty() => {
                let same = a
                    .iter()
                    .zip(b)
                    .filter(|(x, y)| x.to_bits() == y.to_bits())
                    .count();
                (
                    same == a.len() && a.len() == b.len(),
                    format!("{same} of {} values the same", a.len()),
                )
            }
            _ => (false, "a render failed".into()),
        };
        checks.push(SelfCheck {
            category: "consistency",
            name: "a frame at a time draws the masses where the motion has them".into(),
            params: format!("the figure eight at 7, {W}x{H} at 1x, 300 iterations; against the masses moved there, standing"),
            result,
            threshold: "every value, bit for bit",
            pass,
        });

        // A mirror added, then the momentum changed, while the masses stand at a time past 0 act at once
        // (the user, 2026-12-16: a parabola added to moving masses never acted). A frame at 7 fills the
        // track; the panel's own path (`set_optics`) adds a short hard mirror, a frame; the momentum
        // changes, a frame. Each frame is the one drawn with the settings set from the start, bit for
        // bit, and not the frame before the change.
        let mirror = fractadyne_core::optics::Optics::new(
            [fractadyne_core::optics::Element {
                shape: fractadyne_core::optics::Shape::Line {
                    ax: -0.9,
                    ay: 0.35,
                    bx: -0.1,
                    by: 0.35,
                },
                strength: 1.0,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            }],
            0.0,
        );
        let with = |m: &Masses, momentum: f64, optics: &fractadyne_core::optics::Optics| {
            Masses::new(m.list().to_vec(), m.falloff, momentum)
                .with_motion(*m.motion())
                .with_optics(optics.clone())
        };
        // The frame of the masses as they are set, the track kept.
        let drawn = |app: &mut Self| {
            let mut r = Box::new(app.lanes_request_for(&vp, false, None));
            (r.width, r.height, r.ss) = (W, H, 1);
            fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
                .map(|o| o.pixels)
        };
        let seven = at(&eight, 7.0);
        *self.mass_track.borrow_mut() = None;
        let plain = frame(self, seven.clone());
        self.set_optics(mirror.clone());
        let (now_mirror, mirrored) = (self.masses_now(), drawn(self));
        if let Some(m) = self.masses.take() {
            self.masses = Some(with(&m, 0.3, m.optics()));
        }
        let (now_momentum, pushed) = (self.masses_now(), drawn(self));
        let stages = [
            (
                "a mirror added",
                "a hard line mirror",
                0.0,
                now_mirror,
                &plain,
                mirrored.clone(),
            ),
            (
                "the momentum changed",
                "then momentum 0.3",
                0.3,
                now_momentum,
                &mirrored,
                pushed,
            ),
        ];
        for (what, set, momentum, now, before, after) in stages {
            let start = with(&seven, momentum, &mirror);
            let want_masses = start.moved();
            *self.mass_track.borrow_mut() = None;
            let want = frame(self, start);
            let (pass, result) = match (before, &after, &want) {
                (Some(b), Some(a), Some(w))
                    if a.len() == w.len() && a.len() == b.len() && !a.is_empty() =>
                {
                    let same = a
                        .iter()
                        .zip(w)
                        .filter(|(x, y)| x.to_bits() == y.to_bits())
                        .count();
                    let changed = apart(b, a, 1e-3);
                    let right = now.as_ref() == Some(&want_masses);
                    (
                        same == a.len() && changed > 0.01 && right,
                        format!(
                            "{same} of {} values as drawn with it from the start; {:.1}% of pixels changed by it; the masses iterated with {}",
                            a.len(),
                            changed * 100.0,
                            if right { "the core's, every setting" } else { "NOT the core's" }
                        ),
                    )
                }
                _ => (false, "a render failed".into()),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("{what} while the masses stand past time 0 acts at once"),
                params: format!("the figure eight at 7, drawn; {set} set; {W}x{H}"),
                result,
                threshold: "every value, over 1% of pixels changed, the core's masses",
                pass,
            });
        }

        // The picture moves with the time: the binary pair a quarter turn on.
        let binary = Preset::Binary.setup();
        let quarter = Preset::Binary.period().unwrap_or(0.0) / 4.0;
        let (start, later) = (
            frame(self, at(&binary, 0.0)),
            frame(self, at(&binary, quarter)),
        );
        let (pass, result) = match (&start, &later) {
            (Some(a), Some(b)) if a.len() == b.len() && !a.is_empty() => {
                let f = apart(a, b, 1e-3);
                (f > 0.05, format!("{:.1}% of pixels changed", f * 100.0))
            }
            _ => (false, "a render failed".into()),
        };
        checks.push(SelfCheck {
            category: "consistency",
            name: "the picture moves with the masses' time".into(),
            params: format!("the binary pair at 0 and a quarter period ({quarter:.3}), {W}x{H}"),
            result,
            threshold: "over 5% of pixels",
            pass,
        });

        // A looping preset's picture comes back after its period: the figure eight closes within
        // 1e-11 a period (masses::motion's unit tests), so almost every pixel is the same.
        let period = Preset::Eight.period().unwrap_or(0.0);
        let (start, back) = (
            frame(self, at(&eight, 0.0)),
            frame(self, at(&eight, period)),
        );
        let (pass, result) = match (&start, &back) {
            (Some(a), Some(b)) if a.len() == b.len() && !a.is_empty() => {
                let f = apart(a, b, 1e-4);
                (f <= 0.002, format!("{:.3}% of pixels differ", f * 100.0))
            }
            _ => (false, "a render failed".into()),
        };
        checks.push(SelfCheck {
            category: "consistency",
            name: "a looping preset's picture comes back after its period".into(),
            params: format!("the figure eight at 0 and at its period {period:.4}, {W}x{H}"),
            result,
            threshold: "at most 0.2% of pixels differ",
            pass,
        });

        let ((fractal, julia, masses), (interior, method), (iters, auto)) = saved;
        (self.fractal, self.julia_mode, self.masses) = (fractal, julia, masses);
        (self.coloring.interior, self.coloring.color_method) = (interior, method);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        checks
    }
}

impl crate::FractadyneApp {
    // ---- the masses' motion (design/masses.md §18): `mass-motion` ----
    pub(super) fn group_mass_motion(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.mass_motion_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
