//! The layer's fit to the picture (TODO, "The stripe and triangle layer darkens with depth to
//! black", 2026-12-09): the statistic layer, the bump and the gloss draw their statistic about the
//! picture's own median, stretched over its 1st to 99th percentiles
//! ([`fractadyne_core::coloring::StatFit`]), where they drew it about a center and at a stretch
//! measured once at the seahorse valley. Deep, a whole orbit's average settles at a level the place
//! sets, and the fixed gray clamped every pixel black (the e4000 spiral) or white (a star-shaped
//! target).
//!
//! ⭐**Live:** the iterate counts each statistic the frame draws into a histogram over the range
//! the last reading found (`fractadyne_gpu::StatHistRange`, `next_stat_range`); each reading feeds
//! the view's window ([`stat_window_feed`]), and the window shown glides to it
//! ([`stat_window_glide`]). At rest on one view a window taken from a resolved reading is held but
//! for a break, as the trap's is (`render::trap_window_feed`): supersampling moves the quantiles a
//! little each frame, and the average restarts on any change of the colors (`accum_color_sig`).
//!
//! ⭐**Offline** (a `--render`, a tour's frame): the frame's lanes at a quarter of its width and
//! height, the quantiles exact ([`stat_fits_of_lanes`]). A frame from the live view's Export takes
//! the screen's fit, as the trap's palettes take the screen's window.
//!
//! ⛔**Its own feed and glide, not the trap's.** The trap's hold has a floor of 1/16 of a unit and
//! its glide lands within 0.005 of a unit: values of a few thousandths (0.0236 to 0.0261 at
//! 2^1661) would be held through any change and snapped through any glide. Here both are shares of
//! the window's own width.

use fractadyne_core::coloring::{StatFit, STAT_FIT_MIN_WIDTH};
use fractadyne_gpu::{StatFits, StatHistRange};

/// The share of the window's width either end must move by for a reading to replace the window
/// held, while the view moves (or rests on another view than the window's).
pub(crate) const STAT_FIT_HOLD: f32 = 0.05;
/// ...and at rest on the view the window was taken at: a reading that moves an end by a quarter of
/// the window is another picture (one measured before the reference arrived).
pub(crate) const STAT_FIT_BREAK: f32 = 0.25;
/// How fast the window shown glides to the one fed: its time constant, in seconds.
const STAT_FIT_GLIDE_TAU_S: f32 = 0.15;
/// The residual, as a share of the window's width, under which the glide lands exactly (so the
/// supersampled average, whose signature includes the window, can begin).
const STAT_FIT_ARRIVE: f32 = 0.01;
/// The fewest escaped pixels a frame's lanes must have for an offline fit.
const STAT_FIT_MIN_SAMPLES: usize = 64;

/// The window held after a reading `new`: taken when none is held, or when either end moved by
/// more than [`STAT_FIT_HOLD`] of the held window's width ([`STAT_FIT_BREAK`] when `held`: at rest
/// on the view it was taken at); otherwise the one held.
pub(crate) fn stat_window_feed(old: Option<(f32, f32)>, new: (f32, f32), held: bool) -> (f32, f32) {
    match old {
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() => {
            let share = if held { STAT_FIT_BREAK } else { STAT_FIT_HOLD };
            let tol = share * (hi - lo).abs().max(STAT_FIT_MIN_WIDTH);
            if (new.0 - lo).abs() > tol || (new.1 - hi).abs() > tol {
                new
            } else {
                (lo, hi)
            }
        }
        _ => new,
    }
}

/// The window shown one frame of `dt_s` seconds on, gliding from `shown` to `target`, and landing
/// on it exactly once within [`STAT_FIT_ARRIVE`] of its width.
pub(crate) fn stat_window_glide(
    shown: Option<(f32, f32)>,
    target: (f32, f32),
    dt_s: f32,
) -> (f32, f32) {
    let Some((slo, shi)) = shown.filter(|(lo, hi)| lo.is_finite() && hi.is_finite()) else {
        return target;
    };
    let dt = if dt_s.is_finite() {
        dt_s.clamp(0.0, 0.1)
    } else {
        0.0
    };
    let a = 1.0 - (-dt / STAT_FIT_GLIDE_TAU_S).exp();
    let next = (slo + (target.0 - slo) * a, shi + (target.1 - shi) * a);
    let width = (target.1 - target.0).abs().max(STAT_FIT_MIN_WIDTH);
    if (target.0 - next.0).abs() <= width * STAT_FIT_ARRIVE
        && (target.1 - next.1).abs() <= width * STAT_FIT_ARRIVE
    {
        target
    } else {
        next
    }
}

/// The `q` quantile of `x` (sorted), interpolated between its neighbors.
fn quantile(x: &[f32], q: f64) -> f32 {
    let at = q * (x.len() - 1) as f64;
    let (i, f) = (at.floor() as usize, at.fract() as f32);
    x[i] + (x[(i + 1).min(x.len() - 1)] - x[i]) * f
}

/// The fit of each statistic in `lanes` (`[stripe, triangle]`) over a frame's lanes: `pixels` its
/// main plane and `aux` its aux plane, RGBA each (`fractadyne_gpu::render_lanes`): the count in the
/// main plane's first channel, negative inside; the stripe average and the triangle inequality's in
/// the aux plane's first two. Over the escaped pixels with a finite value; `None` for a lane not
/// asked for, or with fewer than [`STAT_FIT_MIN_SAMPLES`].
pub(crate) fn stat_fits_of_lanes(pixels: &[f32], aux: &[f32], lanes: [bool; 2]) -> StatFits {
    let n = (pixels.len() / 4).min(aux.len() / 4);
    let mut fits = StatFits::default();
    for (lane, fit) in fits.iter_mut().enumerate() {
        if !lanes[lane] {
            continue;
        }
        let mut v: Vec<f32> = (0..n)
            .filter(|&i| pixels[4 * i] >= 0.0)
            .map(|i| aux[4 * i + lane])
            .filter(|s| s.is_finite())
            .collect();
        if v.len() < STAT_FIT_MIN_SAMPLES {
            continue;
        }
        v.sort_by(f32::total_cmp);
        let (median, p1, p99) = (quantile(&v, 0.5), quantile(&v, 0.01), quantile(&v, 0.99));
        let half = 0.5 * (p99 - p1);
        *fit = Some(StatFit::of_window((median - half, median + half)));
    }
    fits
}

/// The size of an offline fit's pre-pass for a frame `w`×`h`: a quarter of each side, but no
/// smaller than 64 on the shorter side (the frame's own size if that is smaller).
pub(crate) fn pre_pass_size(w: u32, h: u32) -> [u32; 2] {
    let short = w.min(h).max(1);
    let k = (short / 64).clamp(1, 4);
    [(w / k).max(1), (h / k).max(1)]
}

impl crate::FractadyneApp {
    /// Which statistics the view's layer, bump and gloss draw, `[stripe, triangle]`.
    pub(crate) fn stat_fit_lanes(&self) -> [bool; 2] {
        if matches!(
            self.fractal,
            crate::FractalKind::Life | crate::FractalKind::LSystem
        ) {
            return [false; 2];
        }
        fractadyne_gpu::stat_fit_lanes(
            self.shown_method().gpu_id(),
            self.coloring.stat_layering(),
            self.coloring.stat_bumping(),
            self.coloring.stat_glossing(),
        )
    }

    /// Where view `vb`'s next frame bins each statistic it draws: the range its last reading set,
    /// or the whole range.
    pub(crate) fn stat_hist_for(&self, vb: usize) -> StatHistRange {
        let lanes = self.stat_fit_lanes();
        let range = &self.perf.stat_range[vb.min(1)];
        StatHistRange {
            lanes: [0, 1]
                .map(|i| lanes[i].then(|| range.lanes[i].unwrap_or_else(StatHistRange::full))),
        }
    }

    /// The fit view `vb`'s frame colors by: its windows shown, for the statistics it draws.
    pub(crate) fn stat_fits_shown(&self, vb: usize) -> StatFits {
        let lanes = self.stat_fit_lanes();
        let shown = &self.perf.stat_shown[vb.min(1)];
        [0, 1].map(|i| shown[i].filter(|_| lanes[i]).map(StatFit::of_window))
    }

    /// View `vb`'s windows, fed and shown, for the statistics its frame draws: what an average must
    /// restart for (`accum_color_sig`); none for a statistic not drawn.
    pub(crate) fn stat_windows(&self, vb: usize) -> [Option<(f32, f32)>; 4] {
        let lanes = self.stat_fit_lanes();
        let (fed, shown) = (
            &self.perf.stat_fed[vb.min(1)],
            &self.perf.stat_shown[vb.min(1)],
        );
        [
            fed[0].filter(|_| lanes[0]),
            shown[0].filter(|_| lanes[0]),
            fed[1].filter(|_| lanes[1]),
            shown[1].filter(|_| lanes[1]),
        ]
    }

    /// "The same view" for the hold at rest: the escape signature (center, depth, iterations) and
    /// what the statistics are taken with.
    fn stat_fit_key(&self, vb: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.perf.norm_sig[vb].hash(&mut h);
        self.coloring.stripe_freq.to_bits().hash(&mut h);
        self.coloring
            .lane_tail(crate::ColorMethod::Smooth)
            .hash(&mut h);
        h.finish()
    }

    /// Each frame, per view: takes the GPU's latest reading of view `vb`'s statistics
    /// (`Perf::stat_sink`), sets the range its next frames bin them over, feeds each statistic's
    /// window, and glides the one shown toward it. `at_rest`: nothing moves the view, so a window
    /// already taken from a resolved reading of this same view is held but for a break. A statistic
    /// the frame does not draw is cleared, so a return to it starts from the picture then on screen.
    /// `rank`: a finished grid's resolved reading is taken as it is, and none after it.
    pub(crate) fn stat_fit_drain(&mut self, vb: usize, at_rest: bool, rank: crate::render::ReadingRank) {
        let reading = self.perf.stat_sink[vb]
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        let lanes = self.stat_fit_lanes();
        let key = self.stat_fit_key(vb);
        let dt = (self.perf.last_dt_ms / 1000.0) as f32;
        for (lane, drawn) in lanes.into_iter().enumerate() {
            if !drawn {
                self.perf.stat_range[vb].lanes[lane] = None;
                self.perf.stat_fed[vb][lane] = None;
                self.perf.stat_shown[vb][lane] = None;
                self.perf.stat_sig[vb][lane] = 0;
                self.perf.stat_resolved[vb][lane] = false;
                continue;
            }
            if let Some((r, cur)) = reading
                .as_ref()
                .and_then(|g| Some((g.lanes[lane]?, g.range.lanes[lane]?)))
            {
                self.perf.stat_range[vb].lanes[lane] =
                    Some(fractadyne_gpu::next_stat_range(Some(&r), cur));
                let before = self.perf.stat_fed[vb][lane];
                let same = self.perf.stat_sig[vb][lane] == key;
                // A window of this view taken from a resolved reading.
                let have = same && self.perf.stat_resolved[vb][lane];
                let held = at_rest && have;
                let fed = match (r.resolved, have) {
                    (true, true) if rank == crate::render::ReadingRank::Decides => r.window(),
                    (true, true) if rank == crate::render::ReadingRank::Decided => before.unwrap_or_else(|| r.window()),
                    // The first resolved reading of a view replaces what was there outright: the
                    // range the window was binned over had not yet found the spread.
                    (true, false) => r.window(),
                    // A coarse reading (a range reset after a jump) never replaces it.
                    (false, true) => before.unwrap_or_else(|| r.window()),
                    _ => stat_window_feed(before, r.window(), held),
                };
                self.perf.stat_resolved[vb][lane] = have || r.resolved;
                self.perf.stat_fed[vb][lane] = Some(fed);
                self.perf.stat_sig[vb][lane] = key;
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "stat reading v={vb} lane={lane} f={}: median {:.5} p1 {:.5} p99 {:.5} ({} px, {}) window {before:?} → {fed:?}{}",
                            self.perf.frame_idx,
                            r.median,
                            r.p1,
                            r.p99,
                            r.samples,
                            if r.resolved { "resolved" } else if r.ran_off { "ran off" } else { "coarse" },
                            if held { " (held: at rest on this view)" } else { "" }
                        ),
                    );
                }
            }
            self.perf.stat_shown[vb][lane] = self.perf.stat_fed[vb][lane]
                .map(|t| stat_window_glide(self.perf.stat_shown[vb][lane], t, dt));
        }
    }

    /// The statistics' fit to the frame `req` draws, for an offline render (a `--render`, a tour's
    /// frame), put in `req`: from its lanes at [`pre_pass_size`], unlit and without supersampling,
    /// the quantiles exact. `None`, and `req` as it was, when the frame draws no statistic or the
    /// pre-pass could not be drawn.
    pub(crate) fn fit_layer_to_frame(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &mut fractadyne_gpu::ExportRequest,
    ) -> Option<StatFits> {
        let lanes = fractadyne_gpu::stat_fit_lanes(
            req.color_method,
            req.stat_layer,
            req.stat_bump,
            req.stat_gloss,
        );
        if lanes == [false; 2] {
            return None;
        }
        let fits = layer_pre_pass(device, queue, req, lanes)?;
        req.stat_fit = fits;
        Some(fits)
    }
}

/// [`crate::FractadyneApp::fit_layer_to_frame`]'s pre-pass. ⚠Never inlined, as the trap's is not
/// (`render::trap_histograms`): its result holds the frame's counters inline.
#[inline(never)]
fn layer_pre_pass(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
    lanes: [bool; 2],
) -> Option<StatFits> {
    let mut pre = Box::new(req.clone());
    [pre.width, pre.height] = pre_pass_size(req.width, req.height);
    pre.ss = 1;
    pre.light = 0;
    let r = fractadyne_gpu::render_lanes(device, queue, &pre, crate::tunables::CORRECT_WORK_BUDGET)
        .ok()?;
    if r.aux.len() != r.pixels.len() {
        return None;
    }
    let fits = stat_fits_of_lanes(&r.pixels, &r.aux, lanes);
    crate::diag::log_line(
        "layer-fit",
        &format!(
            "{}x{} pre-pass of a {}x{} frame: {fits:?}",
            pre.width, pre.height, req.width, req.height
        ),
    );
    Some(fits)
}

#[cfg(test)]
#[path = "../tests/unit/layer_fit/tests.rs"]
mod tests;
