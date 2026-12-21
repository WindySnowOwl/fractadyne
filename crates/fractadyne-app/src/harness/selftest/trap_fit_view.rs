//! The self-test `trap-fit-view`: "Fit to view" (`crate::trap_fit`) at a deep view, the point trap at
//! `validation/corpus/locations/35-field-dive-1p47e77.fdn`.
//!
//! A fit tries every length on one request, patching its tree's lanes for each. So each length's
//! patched request must be the request built for that length: the same tree to the bit, and the same
//! picture to the bit. Then the fit itself must choose the length that is clearly the best there (32:
//! 22% over the next, 2026-11-30).
//!
//! A phase that Animate the phase turns is not the user changing the trap, so it must not end a fit.
//! Anything else that changes the trap must.
//!
//! And at `09-deep-6.1e500.fdn` with the cross, where a first small picture shows nothing of the trap
//! and a larger one does, the fit must look at the larger one.

use super::SelfCheck;
use crate::harness::corpus_view::{corpus_view, DEEP_8E500, DIVE_1E77};
use crate::trap_fit;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn trap_fit_view_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.use_bla),
        );
        self.fractal = crate::FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
        self.coloring.interior = None;
        self.coloring.trap_type = crate::TrapType::Point;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        (self.coloring.trap_tail, self.coloring.trap_tail_len) = (true, 256);
        (self.render_cfg.auto_iter, self.render_cfg.use_bla) = (false, true);
        let size = trap_fit::fit_size(1.5625);
        // The view, small, as a request of its own with a tail of `tail`, and what its lanes are.
        let request = |app: &mut Self, fdn: &str, tail: u32| {
            let v = corpus_view(fdn);
            let mut vp = Viewport::new(f64::from(size[0]), f64::from(size[1]));
            vp.set_center_log2mag(v.re, v.im, v.log2mag);
            app.render_cfg.max_iter = v.iters;
            app.coloring.trap_tail = tail > 0;
            if tail > 0 {
                app.coloring.trap_tail_len = tail;
            }
            let mut r = Box::new(app.lanes_request_for(&vp, false, None));
            (r.width, r.height, r.ss) = (size[0], size[1], 1);
            (r, app.trap_fit_lanes())
        };
        let (base, lanes) = request(self, DIVE_1E77, 256);
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
        let render = |r: &fractadyne_gpu::ExportRequest| {
            let out = fractadyne_gpu::render_lanes(device, queue, r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()?;
            (out.aux.len() == out.pixels.len() && !out.aux.is_empty()).then(|| (bits(&out.pixels), bits(&out.aux)))
        };
        // One request, patched from length to length, as a fit's thread does.
        let mut patched = base.clone();
        let (mut same_tree, mut same_picture, mut moved, mut nodes) = (0, 0, 0, 0);
        let tried = [32, 0, 4096, 4];
        let mut last = render(&base);
        for tail in tried {
            let (fresh, _) = request(self, DIVE_1E77, tail);
            trap_fit::set_tail(&mut patched, &lanes, tail);
            nodes = patched.bla.len();
            let flat = |t: &[[f32; 4]]| bits(t.as_flattened());
            same_tree += usize::from(
                patched.bla_on == 1 && fresh.bla_on == 1 && patched.trap_tail == fresh.trap_tail && flat(&patched.bla) == flat(&fresh.bla),
            );
            let (a, b) = (render(&patched), render(&fresh));
            same_picture += usize::from(a.is_some() && a == b);
            moved += usize::from(a.is_some() && a != last);
            last = a;
        }
        let ok = nodes > 0 && [same_tree, same_picture, moved].iter().all(|n| *n == tried.len());
        let mut checks = vec![SelfCheck {
            category: "BLA",
            name: "a tree's lanes patched for another trap tail are that tail's own".into(),
            params: format!("the point trap at 1.5e77x, {}x{}, one request patched from 256 to each of {tried:?} in turn", size[0], size[1]),
            result: format!(
                "the same tree ({nodes} vec4s) and settings {same_tree} of {n}, the same counts and trap values {same_picture} of {n}; \
                 a picture unlike the one before {moved} of {n}",
                n = tried.len()
            ),
            threshold: "a tree; all four of each, to the bit",
            pass: ok,
        }];
        let shared = trap_fit::Shared::default();
        let scores = trap_fit::scores(device, queue, *base, &lanes, &shared).unwrap_or_default();
        let score = |tail: u32| trap_fit::TAILS.iter().zip(&scores).find(|(t, _)| **t == tail).map_or(0.0, |(_, s)| *s);
        let chosen = trap_fit::choose(&scores);
        let list: Vec<String> = trap_fit::TAILS.iter().zip(&scores).map(|(t, s)| format!("{t}: {s:.2}")).collect();
        checks.push(SelfCheck {
            category: "consistency",
            name: "a fit of the trap's tail chooses the length that shows the trap".into(),
            params: format!("the point trap at 1.5e77x, {}x{}; each length's score (0: off)", size[0], size[1]),
            result: format!("{chosen:?} chosen from {}", list.join(", ")),
            // The study on an RTX 3080 (2026-11-30): 6.91 at 32, 5.40 at 64.
            threshold: "every length scored; 32 chosen; 256, the default, under half of it, and off under 0.2",
            pass: scores.len() == trap_fit::TAILS.len()
                && chosen == Some(32)
                && score(256) < 0.5 * score(32)
                && score(0) < trap_fit::MIN_SCORE,
        });
        self.coloring.trap_type = crate::TrapType::Cross;
        let (deep, lanes) = request(self, DEEP_8E500, 256);
        let shared = trap_fit::Shared::default();
        let small = trap_fit::scores_at_size(device, queue, &mut (*deep).clone(), &lanes, &shared).unwrap_or_default();
        let found = trap_fit::scores(device, queue, *deep, &lanes, &shared).unwrap_or_default();
        let most = |s: &[f64]| s.iter().copied().fold(0.0, f64::max);
        let (first, chosen) = (trap_fit::choose(&small), trap_fit::choose(&found));
        checks.push(SelfCheck {
            category: "consistency",
            name: "a fit that sees no trap in a small picture looks at a larger one".into(),
            params: format!("the cross at 8.1e500x, {0}x{1}, then {2} times as wide and as tall", size[0], size[1], trap_fit::STEPS[1]),
            result: format!("small: {first:?}, the best score {:.2}; the fit: {chosen:?}, {:.2}", most(&small), most(&found)),
            // The study (2026-11-30), an RTX 3070: 0.07 at 75x48; at 300x190, 2.79 at 4096 and 2.60 at 256.
            threshold: "every setting scored; none chosen from the small picture; 128 or longer chosen by the fit",
            pass: small.len() == trap_fit::TAILS.len()
                && found.len() == trap_fit::TAILS.len()
                && first.is_none()
                && chosen.is_some_and(|t| t >= 128),
        });
        let animation = (self.coloring.trap_phase_anim, self.anim.trap_phase_speed);
        self.coloring.trap_type = crate::TrapType::Sine;
        self.anim.trap_phase_speed = 0.1;
        let key = |app: &mut Self, animating: bool, phase: f32, x: f32| {
            app.coloring.trap_phase_anim = animating;
            (app.coloring.trap_place.phase, app.coloring.trap_place.center[0]) = (phase, x);
            (app.trap_fit_key(), app.trap_phase_animating())
        };
        let (turning, turned) = (key(self, true, 10.0, 0.0), key(self, true, 75.0, 0.0));
        let moved = key(self, true, 75.0, 0.25);
        let (still, set) = (key(self, false, 10.0, 0.0), key(self, false, 75.0, 0.0));
        (self.coloring.trap_phase_anim, self.anim.trap_phase_speed) = animation;
        let seen = [turning.1 && turned.1 && moved.1 && !still.1 && !set.1, turning.0 == turned.0, turned.0 != moved.0, still.0 != set.0];
        checks.push(SelfCheck {
            category: "consistency",
            name: "an animated trap phase does not end a fit, and anything else that changes the trap does".into(),
            params: "the sine wave trap, its phase at 10 and 75 degrees, animated and not, and moved while animated".into(),
            result: format!("(animating only where it should, animated: the same fit, moved: another, set by hand: another): {seen:?}"),
            threshold: "all four",
            pass: seen == [true; 4],
        });
        let ((fractal, julia, method, interior), (ty, place, on, len), (iters, auto, bla)) = saved;
        (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior) = (fractal, julia, method, interior);
        (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len) = (ty, place, on, len);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.use_bla) = (iters, auto, bla);
        checks
    }
}

impl crate::FractadyneApp {
    // ---- "Fit to view", the trap's tail fitted to a deep view: `trap_fit_view` ----
    pub(super) fn group_trap_fit_view(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.trap_fit_view_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
