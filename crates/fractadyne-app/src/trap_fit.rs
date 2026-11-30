//! "Fit to view", beside the orbit trap's Tail only: it tries the tail off and at ten lengths
//! ([`TAILS`]) on a small picture of the view, and keeps the one that shows the trap best
//! ([`score`]). If none shows it, it looks once more, at a picture four times as wide and as tall
//! ([`STEPS`]).
//!
//! ⭐**Why it tries them: no one length suits every view.** 13 views (12 Mandelbrot from 1e4x to
//! 8e500x, and a Burning Ship 3 view at 2^115), each with the point and the cross, judged by the same
//! score on a 1200x760 picture, as a share of the best setting's (2026-11-30). In the 24 cases where
//! it chooses one, this averages 0.99, at worst 0.88, and takes the very best in 21. Always 256, the
//! default, averages 0.58, and in 10 is under half, at worst 0.00. The larger picture was needed once. In the
//! other two, at 1e148x, no length shows the trap, and it says so. (There a 1200x760 picture scores
//! up to 0.70, but what it scores is the edges of the count's bands, and noise: look at
//! the picture.) Evidence: `local/trap-tail-2026-11-30/sizes/`.
//!
//! ⭐**On a thread and a device of its own**, as the method sheet's cells are (`ui::sheet_render`),
//! and from the live view's own reference, so it costs no bignum. ⛔It waits for the view to be at
//! rest, and for that reference to serve it: `RefSource::Live` otherwise builds one, on the UI thread.
//!
//! ⭐**Each length keeps the deep-zoom skipping.** The live tree's lanes are for one length, and
//! used with another they would be wrong, so a request for another length goes without the tree
//! (`aux_lanes_stale`) and can be many times slower. Here the request is the live view's own, tree
//! and all, and the thread patches that tree's lanes for each length (`apply_bla_aux`), as the live
//! view does when its length changes.

use crate::{Stat, Trap};
use fractadyne_gpu::ExportRequest;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// The lengths "Fit to view" tries: the tail off, then ten.
pub(crate) const TAILS: [u32; 11] = [0, 4096, 1024, 512, 256, 128, 64, 32, 16, 8, 4];
/// The least score of a length that shows the trap at all: under it there is only noise.
pub(crate) const MIN_SCORE: f64 = 0.2;
/// About how many pixels each setting's picture has at first (75x48).
const FIT_PIXELS: f64 = 3_600.0;
/// How many times as wide and as tall as that each step's pictures are. A step after the first is
/// only for a view where the one before showed nothing of the trap. Finer detail can need it: at
/// 8e500x with the cross the best score was 0.07 at 75x48, and 2.79 at 300x190 (2026-11-30).
pub(crate) const STEPS: [u32; 2] = [1, 4];

/// The size of a fit's pictures for a view `aspect` times as wide as it is tall.
pub(crate) fn fit_size(aspect: f64) -> [u32; 2] {
    let aspect = if aspect.is_finite() { aspect.clamp(0.2, 5.0) } else { 1.0 };
    let w = (FIT_PIXELS * aspect).sqrt().round();
    [w as u32, (w / aspect).round() as u32]
}

/// The `q` quantile of `x` (sorted), interpolated between its neighbors.
fn quantile(x: &[f64], q: f64) -> f64 {
    let at = q * (x.len() - 1) as f64;
    let (i, f) = (at.floor() as usize, at.fract());
    x[i] + (x[(i + 1).min(x.len() - 1)] - x[i]) * f
}

/// How well a picture `w` pixels wide shows the trap: how far what it draws ranges, times how
/// smooth it is. `trap` holds each pixel's distance and `count` its escape count, negative inside
/// the set; only the pixels outside are judged. 0: it shows nothing of the trap.
///
/// ⭐**What it draws is `-log2(distance)` less the mean of the pixels with the same whole escape
/// count.** A tail ages a hit by how long ago it was, so while every pixel's nearest hit is one
/// they share, the picture is only the escape count again, and its range says nothing of the trap
/// (2026-11-30: a Burning Ship 3 view's range was its counts' over the length, to the digits shown,
/// down to a tail of 16).
pub(crate) fn score(trap: &[f32], count: &[f32], w: usize) -> f64 {
    let n = trap.len().min(count.len());
    let value = |i: usize| -(f64::from(trap[i]).max(1.0e-20)).log2();
    let key = |i: usize| count[i].floor() as i64;
    let outside = |i: usize| count[i] >= 0.0 && trap[i] < 1.0e29;
    let mut groups: std::collections::HashMap<i64, (f64, u32)> = std::collections::HashMap::new();
    for i in (0..n).filter(|i| outside(*i)) {
        let g = groups.entry(key(i)).or_default();
        *g = (g.0 + value(i), g.1 + 1);
    }
    // A pixel's own part, where its count has enough pixels for a mean.
    let own: Vec<Option<f64>> = (0..n)
        .map(|i| {
            let (sum, pixels) = *groups.get(&key(i)).filter(|_| outside(i))?;
            (pixels >= 4).then(|| value(i) - sum / f64::from(pixels))
        })
        .collect();
    let mut sorted: Vec<f64> = own.iter().flatten().copied().collect();
    if sorted.len() < 200 || w == 0 {
        return 0.0;
    }
    sorted.sort_by(f64::total_cmp);
    let range = quantile(&sorted, 0.995) - quantile(&sorted, 0.005);
    // Each pixel against the next to the right, and against the one below.
    let mut pairs: Vec<(f64, f64)> = Vec::with_capacity(2 * n);
    for i in 0..n {
        let Some(a) = own[i] else { continue };
        let right = (i % w + 1 < w && i + 1 < n).then(|| own[i + 1]).flatten();
        let below = (i + w < n).then(|| own[i + w]).flatten();
        pairs.extend([right, below].into_iter().flatten().map(|b| (a, b)));
    }
    range * correlation(&pairs).max(0.0)
}

/// How alike the two of each pair are: 1 the same, 0 unrelated. 0 also when there are too few
/// pairs to tell, or nothing varies.
fn correlation(pairs: &[(f64, f64)]) -> f64 {
    if pairs.len() < 100 {
        return 0.0;
    }
    let n = pairs.len() as f64;
    let (ma, mb) = pairs.iter().fold((0.0, 0.0), |(x, y), (a, b)| (x + a / n, y + b / n));
    let (mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0);
    for (a, b) in pairs {
        aa += (a - ma) * (a - ma);
        bb += (b - mb) * (b - mb);
        ab += (a - ma) * (b - mb);
    }
    if (aa / n).sqrt() < 1.0e-3 || (bb / n).sqrt() < 1.0e-3 {
        return 0.0;
    }
    ab / (aa * bb).sqrt()
}

/// The length with the best score, the first of equals, or `None` when none shows the trap.
/// `scores` are in [`TAILS`]' order.
pub(crate) fn choose(scores: &[f64]) -> Option<u32> {
    let mut best: Option<(u32, f64)> = None;
    for (tail, s) in TAILS.iter().zip(scores) {
        if *s >= MIN_SCORE && best.is_none_or(|(_, b)| *s > b) {
            best = Some((*tail, *s));
        }
    }
    best.map(|(tail, _)| tail)
}

/// How often the panel looks for an answer.
const POLL: Duration = Duration::from_millis(100);

/// What a tree's lanes are taken with, besides its orbit and the trap's tail.
#[derive(Clone)]
pub(crate) struct Lanes {
    stripe_freq: f64,
    stripe_tail_alpha: f64,
    trap: Trap,
    outline: Option<Arc<fractadyne_core::outline::Outline>>,
    power: u32,
}

/// What the thread and the panel share: whether to stop, which of [`STEPS`] it is on, and how many
/// settings it has tried in that one.
#[derive(Default)]
pub(crate) struct Shared {
    cancel: AtomicBool,
    step: AtomicU32,
    tried: AtomicU32,
}

pub(crate) enum FitError {
    Canceled,
    Failed(String),
}

/// Each setting's score, in [`TAILS`]' order, at the first of [`STEPS`] where one of them shows the
/// trap, or at the last. `req` is of the first step's size.
pub(crate) fn scores(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    mut req: ExportRequest,
    lanes: &Lanes,
    shared: &Shared,
) -> Result<Vec<f64>, FitError> {
    let size = [req.width, req.height];
    let mut out = Vec::new();
    for (step, by) in (0u32..).zip(STEPS) {
        shared.tried.store(0, Relaxed);
        shared.step.store(step, Relaxed);
        (req.width, req.height) = (size[0] * by, size[1] * by);
        out = scores_at_size(device, queue, &mut req, lanes, shared)?;
        if choose(&out).is_some() {
            break;
        }
    }
    Ok(out)
}

/// Each setting's score, in [`TAILS`]' order: `req`'s picture at each, its tree's lanes patched for
/// it.
pub(crate) fn scores_at_size(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &mut ExportRequest,
    lanes: &Lanes,
    shared: &Shared,
) -> Result<Vec<f64>, FitError> {
    let mut out = Vec::with_capacity(TAILS.len());
    for tail in TAILS {
        if shared.cancel.load(Relaxed) {
            return Err(FitError::Canceled);
        }
        set_tail(req, lanes, tail);
        let r = fractadyne_gpu::render_lanes(device, queue, req, crate::tunables::CORRECT_WORK_BUDGET)
            .map_err(|e| FitError::Failed(e.to_string()))?;
        if r.aux.len() != r.pixels.len() {
            return Err(FitError::Failed("the picture has no trap values".into()));
        }
        let lane = |plane: &[f32], k: usize| plane.chunks_exact(4).map(|p| p[k]).collect::<Vec<f32>>();
        out.push(score(&lane(&r.aux, 2), &lane(&r.pixels, 0), req.width as usize));
        shared.tried.fetch_add(1, Relaxed);
    }
    Ok(out)
}

/// Makes `req` a request for `tail`: the length the shader ages by, and the tree's lanes.
pub(crate) fn set_tail(req: &mut ExportRequest, lanes: &Lanes, tail: u32) {
    let trap = lanes.trap.with_tail(tail);
    req.trap_tail = trap.tail;
    if req.bla_on != 0 && !req.bla.is_empty() {
        let aux = crate::render::aux_agg_from_orbit(
            &req.orbit,
            lanes.stripe_freq,
            lanes.stripe_tail_alpha,
            trap,
            lanes.outline.clone(),
            lanes.power,
        );
        // A copy of the live view's tree the first time, and that copy again after.
        let tree: &mut Vec<[f32; 4]> = Arc::make_mut(&mut req.bla);
        fractadyne_core::apply_bla_aux(tree, &req.orbit, aux);
    }
}

/// A fit under way.
struct Running {
    /// What its pictures are made from ([`crate::FractadyneApp::trap_fit_source`]).
    source: u64,
    shared: Arc<Shared>,
    rx: mpsc::Receiver<Result<Vec<f64>, FitError>>,
}

/// The fit the panel's button starts.
#[derive(Default)]
pub(crate) struct TrapFit {
    /// What the fit asked for is of ([`crate::FractadyneApp::trap_fit_key`]): another view, trap or
    /// tail ends it.
    key: Option<u64>,
    /// `None` while it waits for the view to be at rest.
    running: Option<Running>,
    /// Each length's score in the last fit that finished, for the UI test.
    pub(crate) last: Option<Vec<f64>>,
}

impl TrapFit {
    /// Whether one is asked for or under way.
    pub(crate) fn busy(&self) -> bool {
        self.key.is_some()
    }

    /// Which of [`STEPS`] it is on and how many settings it has tried there, or `None` while it waits
    /// for the view.
    pub(crate) fn progress(&self) -> Option<(u32, u32)> {
        self.running.as_ref().map(|r| (r.shared.step.load(Relaxed), r.shared.tried.load(Relaxed)))
    }

    /// Ends it, with nothing changed. The thread stops after the length it is trying.
    pub(crate) fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.shared.cancel.store(true, Relaxed);
        }
        self.key = None;
    }
}

impl crate::FractadyneApp {
    /// Whether there is a fit to offer: only where the trap colors the outside, which is what it
    /// judges.
    pub(crate) fn trap_fit_offered(&self) -> bool {
        self.coloring.color_method.reads() == Some(Stat::Trap)
            && !matches!(self.fractal, crate::FractalKind::Life | crate::FractalKind::LSystem)
    }

    /// Starts a fit, once the view is at rest (the panel's button).
    pub(crate) fn ask_trap_fit(&mut self) {
        self.trap_fit.stop();
        self.trap_fit.last = None;
        self.trap_fit.key = Some(self.trap_fit_key());
    }

    /// The iterations and the reference a fit's pictures are made with. The app can change both by
    /// itself.
    fn trap_fit_source(&self) -> u64 {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.sheet_source_hash(&mut h);
        h.finish()
    }

    /// What a fit's answer is for, all of it the user's: the view, and the trap with its tail.
    /// ⭐Not a trap's phase while Animate the phase turns it: that is another after every picture, so
    /// a fit would end as soon as it began.
    pub(crate) fn trap_fit_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.sheet_place_hash(&mut h);
        self.coloring.color_method.key().hash(&mut h);
        let mut trap = self.coloring.trap();
        if self.trap_phase_animating() {
            trap.place.phase = 0.0;
            if let Some((_, place)) = &mut trap.inside {
                place.phase = 0.0;
            }
        }
        trap.key_bits().hash(&mut h);
        h.finish()
    }

    /// The request a fit's pictures are made from, and what its tree's lanes are taken with.
    pub(crate) fn trap_fit_request(&self, vp: &fractadyne_core::Viewport, julia: bool, size: [u32; 2]) -> (ExportRequest, Lanes) {
        let mut req = self.autopilot_probe_request(vp, julia);
        (req.width, req.height, req.ss) = (size[0], size[1], 1);
        (req, self.trap_fit_lanes())
    }

    pub(crate) fn trap_fit_lanes(&self) -> Lanes {
        let trap = self.coloring.trap();
        Lanes {
            stripe_freq: f64::from(self.coloring.stripe_freq),
            stripe_tail_alpha: self.bla_tail_alpha(),
            trap,
            outline: self.coloring.outline_for(trap),
            power: fractadyne_core::formula::power(self.fractal.formula_id()),
        }
    }

    /// Each frame: ends a fit whose view, trap or tail has changed, starts one that was waiting (or
    /// whose iterations or reference have changed: over again), and keeps the answer of one that
    /// has finished.
    pub(crate) fn trap_fit_step(&mut self, ctx: &egui::Context) {
        let Some(key) = self.trap_fit.key else { return };
        if !self.trap_fit_offered() || key != self.trap_fit_key() {
            self.trap_fit.stop();
            self.set_toast(tr!(trap_fit_stopped), ctx);
            return;
        }
        if let Some(r) = self.trap_fit.running.as_ref().filter(|r| r.source != self.trap_fit_source()) {
            r.shared.cancel.store(true, Relaxed);
            self.trap_fit.running = None;
        }
        match self.trap_fit.running.as_ref().map(|r| r.rx.try_recv()) {
            None => self.start_trap_fit(ctx),
            Some(Err(mpsc::TryRecvError::Empty)) => {}
            Some(done) => {
                self.trap_fit.running = None;
                self.trap_fit.key = None;
                match done {
                    Ok(Ok(scores)) => self.keep_trap_fit(scores, ctx),
                    Ok(Err(FitError::Canceled)) => {}
                    Ok(Err(FitError::Failed(e))) => self.trap_fit_failed(&e, ctx),
                    Err(_) => self.trap_fit_failed("its thread stopped", ctx),
                }
                return;
            }
        }
        if self.trap_fit.busy() {
            crate::diag::repaint_after(ctx, POLL);
        }
    }

    /// Starts the thread, if the view is at rest and its reference serves a small picture of it.
    fn start_trap_fit(&mut self, ctx: &egui::Context) {
        let julia = self.julia_mode && !self.dual;
        let size = fit_size(self.viewport.width_px / self.viewport.height_px.max(1.0));
        let vp = self.sheet_cell_viewport(size);
        let at_rest = self.recompute_rx[0].is_none() && !self.perf.tile_pending[0] && !self.perf.chunk_pending[0];
        if !at_rest || !self.live_reference_serves(&vp, julia) {
            return;
        }
        let Some(card) = self.render_state.as_ref().map(|rs| rs.adapter.get_info()) else { return };
        let (req, lanes) = self.trap_fit_request(&vp, julia, size);
        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::channel();
        let (theirs, ctx2) = (shared.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("fd-trap-fit".into()).spawn(move || {
            let own = crate::gpu_worker::open_headless("same", &card, crate::gpu_choice::backends(), "fractadyne.trap-fit");
            let result = match own {
                Ok(h) => scores(&h.device, &h.queue, req, &lanes, &theirs),
                Err(e) => Err(FitError::Failed(e)),
            };
            // A fit that was stopped has nobody to answer.
            let _ = tx.send(result);
            ctx2.request_repaint();
        });
        match spawned {
            Ok(_) => self.trap_fit.running = Some(Running { source: self.trap_fit_source(), shared, rx }),
            Err(e) => {
                self.trap_fit.key = None;
                self.trap_fit_failed(&e.to_string(), ctx);
            }
        }
    }

    /// Takes the length with the best score, says what it did, and puts every score in the log.
    fn keep_trap_fit(&mut self, scores: Vec<f64>, ctx: &egui::Context) {
        let best = choose(&scores);
        let list: Vec<String> = TAILS
            .iter()
            .zip(&scores)
            .map(|(t, s)| format!("{}={s:.2}", if *t == 0 { "off".to_string() } else { t.to_string() }))
            .collect();
        crate::diag::log_line("trap-fit", &format!("{} -> {best:?}", list.join(" ")));
        let message = match best {
            None => tr!(trap_fit_none),
            Some(0) => {
                self.coloring.trap_tail = false;
                tr!(trap_fit_off)
            }
            Some(len) => {
                (self.coloring.trap_tail, self.coloring.trap_tail_len) = (true, len);
                tr!(trap_fit_length, length = crate::grouped_count(f64::from(len)))
            }
        };
        self.trap_fit.last = Some(scores);
        self.set_toast(message, ctx);
    }

    fn trap_fit_failed(&mut self, why: &str, ctx: &egui::Context) {
        crate::diag::log_line("trap-fit", &format!("failed: {why}"));
        self.set_toast(tr!(trap_fit_failed, error = why.to_string()), ctx);
    }
}

#[cfg(test)]
#[path = "../tests/unit/trap_fit/tests.rs"]
mod tests;
