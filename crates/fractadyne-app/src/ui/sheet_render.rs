//! The method sheet's cells that need a calculation of their own (coloring plan B7, step 4).
//!
//! ⭐**Each is an export of the view on screen in the cell's coloring**, at the sheet's cell size,
//! on a DEVICE OF ITS OWN on the window's card, on a thread of its own: the Export dialog's route
//! (`export::spawn_export_worker`), for its reason: two threads submitting to the window's device
//! is where wgpu has had hazards. One cell at a time; the view changing or the sheet closing stops
//! the one under way.
//!
//! ⭐**The request borrows the live view's resident reference** (`RefSource::Live`, as the reticle
//! and the autopilot's probe do), so a cell costs no bignum. ⛔It is never asked for unless that
//! reference serves the view (`live_reference_serves`): `Live` otherwise builds one, synchronously,
//! on the UI thread. Nor while the live view is still calculating, which has the card first.
//!
//! ⭐**Priced before it is paid for**: a probe at an eighth of the cell's size per side, its GPU
//! time scaled by the pixels ([`estimate`]). Within [`AUTO_BUDGET_S`] a cell is calculated by
//! itself; past it, it shows the estimate and a Render button. A statistic the live frame does not
//! hold may also lose the live tree's skipping (`aux_lanes_stale`), which is why the live frame's
//! own cost cannot price it.
//!
//! ⭐**Scaled by the pixels only above the card's occupancy knee** (`calibration::knee_px`): below
//! it a pass costs about what one at the knee does, whatever its pixels. Scaled by the pixels alone,
//! a 55x25 probe of 59 ms priced its 440x200 cell at 3.8 s, which then took 112 ms, and every cell
//! of the sheet waited for its Render button (RTX 3080, the user's session, 2026-12-07).
//!
//! ⭐**The pointer resting on the sheet starts the cells past the budget too** ([`REST_START`],
//! the user's request, 2026-12-07): the cheapest first, one at a time, each then going on as one
//! asked for (its Cancel button). One its Cancel button stopped is not started again that way.

use super::method_sheet::{CellSource, SheetCell};
use fractadyne_core::coloring::MethodGroup;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// A cell estimated to take longer than this, seconds, is calculated only when asked (its Render
/// button).
pub(crate) const AUTO_BUDGET_S: f64 = 2.0;
/// The probe's size against the cell's, per side.
pub(crate) const PROBE_DIV: u32 = 8;
/// A probe still running after this long is stopped, and its estimate is a floor.
pub(crate) const PROBE_LIMIT: Duration = Duration::from_secs(2);
/// How long what the cells show must hold still before one is calculated.
const SETTLE: Duration = Duration::from_millis(500);
/// How often the sheet looks for a finished cell while one is under way.
const POLL: Duration = Duration::from_millis(100);
/// How long the pointer must rest on the sheet's window before the cells past the budget start: a
/// pointer passing over it starts nothing.
pub(crate) const REST_START: Duration = Duration::from_millis(500);

/// A probe, to price a cell, or the cell itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum JobKind {
    Probe,
    Full,
}

/// What a probe measured.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Probe {
    /// The GPU time of its passes (timestamps), ms; 0 where the card has no timer.
    pub(crate) gpu_ms: f64,
    /// From the job's start to its answer, ms.
    pub(crate) wall_ms: f64,
    /// Its pixels.
    pub(crate) px: u64,
    /// Stopped at [`PROBE_LIMIT`]: `wall_ms` is how long it ran.
    pub(crate) stopped: bool,
}

/// How long a cell should take.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Estimate {
    pub(crate) secs: f64,
    /// A floor (the probe was stopped), not an estimate.
    pub(crate) at_least: bool,
}

/// A cell of `cell_px` pixels priced from its probe: the probe's GPU time scaled by the pixels,
/// each side counted as no fewer than `knee_px` (the card's occupancy knee: below it a pass costs
/// what one at the knee does; 0, none known: the pixels alone), plus `fixed_ms`, the least a probe
/// this session spent outside its passes (setup, the reference's upload, the read-back, the
/// submissions' latency: none of it grows with the pixels). With no GPU timer, the probe's whole
/// time scaled. A stopped probe gives a floor.
pub(crate) fn estimate(p: Probe, cell_px: u64, fixed_ms: f64, knee_px: u64) -> Estimate {
    let ratio = cell_px.max(knee_px) as f64 / p.px.max(knee_px).max(1) as f64;
    if p.stopped {
        return Estimate { secs: p.wall_ms * ratio / 1000.0, at_least: true };
    }
    let ms = if p.gpu_ms > 0.0 { p.gpu_ms * ratio + fixed_ms.max(0.0) } else { p.wall_ms * ratio };
    Estimate { secs: ms / 1000.0, at_least: false }
}

/// What the scheduler needs to know of a cell.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct CellStatus {
    pub(crate) estimate: Option<Estimate>,
    pub(crate) rendered: bool,
    pub(crate) failed: bool,
    /// Its Render button was pressed.
    pub(crate) asked: bool,
    /// Its Cancel button stopped it: the pointer resting on the sheet does not start it again.
    pub(crate) declined: bool,
}

/// The next job: a cell the user asked for first; then a price for every cell, before any is paid
/// for (probes cost a sixty-fourth of their cells); then, in the sheet's order, the cells whose
/// estimate is within `budget_s`; then, with `resting` (the pointer resting on the sheet), the rest,
/// the cheapest first, but for one its Cancel button stopped. `None`: nothing left to do by itself.
pub(crate) fn next_job(
    cells: &[CellStatus],
    budget_s: f64,
    resting: bool,
) -> Option<(usize, JobKind)> {
    let open = |c: &CellStatus| !c.rendered && !c.failed;
    if let Some(i) = cells.iter().position(|c| open(c) && c.asked) {
        return Some((i, JobKind::Full));
    }
    if let Some(i) = cells.iter().position(|c| open(c) && c.estimate.is_none()) {
        return Some((i, JobKind::Probe));
    }
    if let Some(i) = cells.iter().position(|c| {
        open(c)
            && c.estimate
                .is_some_and(|e| !e.at_least && e.secs <= budget_s)
    }) {
        return Some((i, JobKind::Full));
    }
    if !resting {
        return None;
    }
    let secs = |c: &CellStatus| c.estimate.map_or(f64::INFINITY, |e| e.secs);
    cells
        .iter()
        .enumerate()
        .filter(|(_, c)| open(c) && !c.declined)
        .min_by(|(_, a), (_, b)| secs(a).total_cmp(&secs(b)))
        .map(|(i, _)| (i, JobKind::Full))
}

/// A time as `m:ss`, or `h:mm:ss` from an hour, rounded up (an estimate never reads `0:00`).
pub(crate) fn fmt_eta(secs: f64) -> String {
    let s = (secs.max(0.0).ceil() as u64).max(1);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The probe's size for a cell of `cell` pixels.
pub(crate) fn probe_size(cell: [u32; 2]) -> [u32; 2] {
    [(cell[0] / PROBE_DIV).max(8), (cell[1] / PROBE_DIV).max(8)]
}

/// What a cell that needs its own calculation shows.
pub(crate) enum CellView {
    Picture(egui::TextureId),
    /// Its calculation is under way, for this long.
    Calculating(Duration),
    /// Not yet priced.
    Estimating,
    /// Priced; `over` the budget, so it waits for its Render button.
    Priced { estimate: Estimate, over: bool },
    /// It could not be calculated here.
    Failed,
}

#[derive(Default)]
struct CellState {
    probe: Option<Probe>,
    tex: Option<egui::TextureHandle>,
    /// Its sRGB texels and size, for the UI test.
    rgba: Option<(Vec<u8>, [u32; 2])>,
    failed: bool,
    asked: bool,
    declined: bool,
}

struct InFlight {
    cell: SheetCell,
    kind: JobKind,
    key: u64,
    px: u64,
    cancel: Arc<AtomicBool>,
    started: Instant,
    /// Stopped at [`PROBE_LIMIT`] (not by a change of view).
    stopped: bool,
    /// Started past the budget because the pointer rested on the sheet.
    by_rest: bool,
}

struct Job {
    req: Box<fractadyne_gpu::ExportRequest>,
    cancel: Arc<AtomicBool>,
    /// A cell colored by the orbit's shape (F3), which is always fitted: its palette spread over its
    /// own values (`fit_cell`), `req.cycle` holding the sweeps.
    fit: bool,
}

/// Fit a cell's palette to its own values, linearly, as the live view's fit spreads its own (coloring
/// plan F3: the orbit's shape is always fitted, and at a fixed rate its narrow range drew a cell of
/// nearly one color): the window `trap_window` reads from the frame drawn once without
/// supersampling (`trap_histograms`, the offline fit's pre-pass), and `req.cycle` sweeps over it. Left
/// as it was when the pre-pass is canceled or measures nothing.
fn fit_cell(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &mut fractadyne_gpu::ExportRequest,
    cancel: &AtomicBool,
) {
    let Some((all, _)) = crate::render::trap_histograms(device, queue, req, cancel) else {
        return;
    };
    let Some((mn, mx)) = fractadyne_gpu::trap_window(&all, fractadyne_gpu::TRAP_WINDOW_QUANTILES)
    else {
        return;
    };
    let c = req.cycle / (mx - mn).max(1.0e-6);
    (req.cycle, req.offset, req.norm_mode, req.norm_lo) = (c, req.offset - mn * c, 0, 0.0);
}

enum JobError {
    Canceled,
    /// The sheet's device would not open: nothing can be calculated.
    NoDevice(String),
    Failed(String),
}

struct Rendered {
    size: [u32; 2],
    rgba: Vec<u8>,
    gpu_ms: f64,
}

struct Done {
    result: Result<Rendered, JobError>,
    wall_ms: f64,
}

struct Worker {
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Done>,
}

/// The sheet's calculated cells, and the thread that calculates them.
#[derive(Default)]
pub(crate) struct SheetRender {
    worker: Option<Worker>,
    /// What the cells hold was calculated for ([`crate::FractadyneApp::sheet_render_key`]), and
    /// since when that has held.
    key: Option<u64>,
    since: Option<Instant>,
    /// The plan's cells that need their own calculation, in its order.
    cells: Vec<(SheetCell, CellState)>,
    in_flight: Option<InFlight>,
    /// The least a probe spent outside its passes this session, ms ([`estimate`]).
    fixed_ms: Option<f64>,
    /// Why no cell can be calculated here, once known.
    broken: Option<String>,
    /// Since when the pointer has been on the sheet's window; `None` while it is elsewhere.
    rest_since: Option<Instant>,
}

impl SheetRender {
    /// Stop: the job under way, the thread (its device closes with it), every calculated cell.
    pub(crate) fn stop(&mut self) {
        if let Some(f) = &self.in_flight {
            f.cancel.store(true, Relaxed);
        }
        *self = Self { fixed_ms: self.fixed_ms, ..Self::default() };
    }

    fn state(&self, c: SheetCell) -> Option<&CellState> {
        self.cells.iter().find(|(x, _)| *x == c).map(|(_, s)| s)
    }

    fn status(&self, s: &CellState, cell_px: u64) -> CellStatus {
        CellStatus {
            estimate: s.probe.map(|p| {
                estimate(
                    p,
                    cell_px,
                    self.fixed_ms.unwrap_or(0.0),
                    crate::calibration::knee_px(),
                )
            }),
            rendered: s.tex.is_some(),
            failed: s.failed,
            asked: s.asked,
            declined: s.declined,
        }
    }

    /// Whether the pointer is on the sheet's window this frame.
    pub(crate) fn pointer_on(&mut self, on: bool, now: Instant) {
        if !on {
            self.rest_since = None;
        } else if self.rest_since.is_none() {
            self.rest_since = Some(now);
        }
    }

    /// Whether the pointer has rested on the sheet for [`REST_START`]: the cells past the budget
    /// start too.
    fn resting(&self, now: Instant) -> bool {
        self.rest_since
            .is_some_and(|t| now.duration_since(t) >= REST_START)
    }

    /// Whether the job under way was started past the budget because the pointer rested on the
    /// sheet (the UI test).
    pub(crate) fn rest_in_flight(&self) -> bool {
        self.in_flight
            .as_ref()
            .is_some_and(|f| f.by_rest && f.kind == JobKind::Full)
    }

    /// What cell `c` shows, for a cell of `cell_px` pixels against `budget_s`.
    pub(crate) fn view(&self, c: SheetCell, cell_px: u64, budget_s: f64) -> CellView {
        if let Some(f) = self.in_flight.as_ref().filter(|f| f.cell == c && f.kind == JobKind::Full && Some(f.key) == self.key) {
            return CellView::Calculating(f.started.elapsed());
        }
        let Some(s) = self.state(c) else { return CellView::Estimating };
        if let Some(t) = &s.tex {
            return CellView::Picture(t.id());
        }
        if s.failed || self.broken.is_some() {
            return CellView::Failed;
        }
        match self.status(s, cell_px).estimate {
            Some(e) => CellView::Priced { estimate: e, over: e.at_least || e.secs > budget_s },
            None => CellView::Estimating,
        }
    }

    /// Calculate cell `c` next, whatever its estimate (its Render button).
    pub(crate) fn ask(&mut self, c: SheetCell) {
        if let Some((_, s)) = self.cells.iter_mut().find(|(x, _)| *x == c) {
            s.asked = true;
            s.declined = false;
        }
    }

    /// Whether the cell under way is `c`, asked for (a Stop button stops it).
    pub(crate) fn asked_in_flight(&self, c: SheetCell) -> bool {
        self.in_flight.as_ref().is_some_and(|f| f.cell == c && f.kind == JobKind::Full)
            && self.state(c).is_some_and(|s| s.asked)
    }

    /// Stop cell `c`'s calculation, and un-ask it: the pointer resting on the sheet does not start
    /// it again.
    pub(crate) fn stop_cell(&mut self, c: SheetCell) {
        if let Some(f) = self.in_flight.as_ref().filter(|f| f.cell == c) {
            f.cancel.store(true, Relaxed);
        }
        if let Some((_, s)) = self.cells.iter_mut().find(|(x, _)| *x == c) {
            s.asked = false;
            s.declined = true;
        }
    }

    /// Cell `c`'s texels and size, when calculated (the UI test).
    pub(crate) fn rgba(&self, c: SheetCell) -> Option<&(Vec<u8>, [u32; 2])> {
        self.state(c)?.rgba.as_ref()
    }

    /// Whether a job is under way, or one would start by itself (the UI test waits for neither).
    pub(crate) fn busy(&self, cell_px: u64, budget_s: f64) -> bool {
        if self.in_flight.is_some() {
            return true;
        }
        if self.broken.is_some() {
            return false;
        }
        let statuses: Vec<CellStatus> = self.cells.iter().map(|(_, s)| self.status(s, cell_px)).collect();
        next_job(&statuses, budget_s, self.resting(Instant::now())).is_some()
    }

    /// Whether every one of the cells has a picture.
    pub(crate) fn all_rendered(&self) -> bool {
        self.cells.iter().all(|(_, s)| s.tex.is_some())
    }

    /// How many cells have a picture, and how many are priced.
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.cells.iter().filter(|(_, s)| s.tex.is_some()).count(), self.cells.iter().filter(|(_, s)| s.probe.is_some()).count())
    }

    /// A new key: the job under way stops (its answer is dropped when it comes), and what was
    /// calculated for the old one goes.
    fn rekey(&mut self, key: u64, now: Instant) {
        if let Some(f) = &self.in_flight {
            f.cancel.store(true, Relaxed);
        }
        self.key = Some(key);
        self.since = Some(now);
        for (_, s) in &mut self.cells {
            *s = CellState { asked: false, ..CellState::default() };
        }
    }

    /// Keep the cells the plan still wants, in its order; new ones start empty.
    fn sync_cells(&mut self, wanted: &[SheetCell]) {
        if self.cells.len() == wanted.len() && self.cells.iter().zip(wanted).all(|((a, _), b)| a == b) {
            return;
        }
        let mut old = std::mem::take(&mut self.cells);
        for c in wanted {
            let s = old.iter().position(|(x, _)| x == c).map(|i| old.swap_remove(i).1).unwrap_or_default();
            self.cells.push((*c, s));
        }
    }

    /// Take a finished job's answer.
    fn collect(&mut self, ctx: &egui::Context) {
        let done = match self.worker.as_ref().map(|w| w.rx.try_recv()) {
            Some(Ok(d)) => d,
            // A thread that is gone with a job under way will never answer.
            Some(Err(mpsc::TryRecvError::Disconnected)) if self.in_flight.is_some() => {
                self.in_flight = None;
                self.broken = Some("the sheet's thread stopped".into());
                return;
            }
            _ => return,
        };
        let Some(f) = self.in_flight.take() else { return };
        if Some(f.key) != self.key {
            return; // calculated for a view that is gone
        }
        let label = cell_label(f.cell);
        let fixed = self.fixed_ms;
        let Some((_, s)) = self.cells.iter_mut().find(|(x, _)| *x == f.cell) else { return };
        match (f.kind, done.result) {
            (JobKind::Probe, Ok(r)) => {
                let p = Probe { gpu_ms: r.gpu_ms, wall_ms: done.wall_ms, px: f.px, stopped: false };
                s.probe = Some(p);
                if r.gpu_ms > 0.0 {
                    let outside = (done.wall_ms - r.gpu_ms).max(0.0);
                    self.fixed_ms = Some(fixed.map_or(outside, |m| m.min(outside)));
                }
                crate::diag::log_line(
                    "method-sheet",
                    &format!("{label}: probe {}x{} gpu {:.1} ms, wall {:.1} ms", r.size[0], r.size[1], r.gpu_ms, done.wall_ms),
                );
            }
            (JobKind::Probe, Err(JobError::Canceled)) if f.stopped => {
                s.probe = Some(Probe { gpu_ms: 0.0, wall_ms: done.wall_ms, px: f.px, stopped: true });
                crate::diag::log_line("method-sheet", &format!("{label}: probe stopped at {:.0} ms", done.wall_ms));
            }
            (JobKind::Full, Ok(r)) => {
                let img = egui::ColorImage::from_rgba_unmultiplied([r.size[0] as usize, r.size[1] as usize], &r.rgba);
                s.tex = Some(ctx.load_texture(format!("fractadyne.method-sheet.{label}"), img, egui::TextureOptions::LINEAR));
                s.rgba = Some((r.rgba, r.size));
                crate::diag::log_line(
                    "method-sheet",
                    &format!("{label}: calculated {}x{} gpu {:.1} ms, wall {:.1} ms", r.size[0], r.size[1], r.gpu_ms, done.wall_ms),
                );
            }
            (_, Err(JobError::Canceled)) => {}
            (_, Err(JobError::NoDevice(e))) => {
                crate::diag::log_line("method-sheet", &format!("no cell can be calculated: {e}"));
                self.broken = Some(e);
            }
            (_, Err(JobError::Failed(e))) => {
                s.failed = true;
                crate::diag::log_line("method-sheet", &format!("{label}: not calculated: {e}"));
            }
        }
    }

    fn send(&mut self, card: &eframe::wgpu::AdapterInfo, ctx: &egui::Context, job: InFlight, req: fractadyne_gpu::ExportRequest) {
        let worker = self.worker.get_or_insert_with(|| spawn_worker(card.clone(), ctx.clone()));
        // A probe measures the time, which the fit's pre-pass would only add to.
        let fit = job.kind == JobKind::Full && job.cell.method == crate::ColorMethod::OrbitShape;
        if worker
            .tx
            .send(Job {
                req: Box::new(req),
                cancel: job.cancel.clone(),
                fit,
            })
            .is_err()
        {
            self.broken = Some("the sheet's thread did not start".into());
            return;
        }
        self.in_flight = Some(job);
    }
}

/// A cell, as the log names it.
fn cell_label(c: SheetCell) -> String {
    match (c.trap, c.stripe_freq, c.shape) {
        (Some(t), _, _) => format!("{:?}/{:?}", c.method, t),
        (_, Some(f), _) => format!("{:?}/{f}", c.method),
        (_, _, Some(k)) => format!("{:?}/{:?}", c.method, k),
        _ => format!("{:?}", c.method),
    }
}

/// The thread, and on it the device it opens on the window's card (`gpu_worker::open_headless`,
/// as the Export dialog's renders do). It answers each job in turn, and ends when the sheet drops
/// its end of the channel.
fn spawn_worker(card: eframe::wgpu::AdapterInfo, ctx: egui::Context) -> Worker {
    let (tx, jobs) = mpsc::channel::<Job>();
    let (done_tx, rx) = mpsc::channel::<Done>();
    let spawned = std::thread::Builder::new().name("fd-method-sheet".into()).spawn(move || {
        let own = crate::gpu_worker::open_headless("same", &card, crate::gpu_choice::backends(), "fractadyne.method-sheet");
        // The device's chunker pipelines, kept from one cell to the next (`fractadyne_gpu::ExportCache`):
        // built for each cell, a trap cell took ~90 ms against ~40 on the RTX 3080, seconds cold.
        let own = own.map(|h| {
            let cache = fractadyne_gpu::ExportCache::new(&h.device);
            (h, cache)
        });
        for job in jobs {
            let t0 = Instant::now();
            let result = match &own {
                Err(e) => Err(JobError::NoDevice(e.clone())),
                Ok(_) if job.cancel.load(Relaxed) => Err(JobError::Canceled),
                Ok((h, cache)) => {
                    let progress = AtomicU32::new(0);
                    let mut req = job.req;
                    if job.fit {
                        fit_cell(&h.device, &h.queue, &mut req, &job.cancel);
                    }
                    match fractadyne_gpu::render_export_cached(&h.device, &h.queue, &req, &progress, &job.cancel, cache) {
                        Ok(r) => Ok(Rendered {
                            size: [r.width, r.height],
                            rgba: fractadyne_export::to_srgb8(&r.pixels),
                            gpu_ms: r.iterate_ms + r.color_ms,
                        }),
                        Err(fractadyne_gpu::GpuError::Canceled) => Err(JobError::Canceled),
                        Err(e) => Err(JobError::Failed(e.to_string())),
                    }
                }
            };
            if done_tx.send(Done { result, wall_ms: t0.elapsed().as_secs_f64() * 1000.0 }).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    if let Err(e) = spawned {
        crate::diag::log_line("method-sheet", &format!("the sheet's thread did not start: {e}"));
    }
    Worker { tx, rx }
}

impl crate::FractadyneApp {
    /// The size, in texels, of one cell of the method sheet (its atlas's and a calculated one's).
    pub(crate) fn sheet_cell_size(&self) -> [u32; 2] {
        let aspect = (self.viewport.height_px / self.viewport.width_px.max(1.0)).clamp(0.2, 5.0);
        [super::method_sheet::CELL_W, ((super::method_sheet::CELL_W as f64) * aspect).round().max(8.0) as u32]
    }

    /// What the sheet's calculated cells depend on: the view, its iterations, the reference they
    /// borrow, the coloring but for what a cell sets for itself (the method, the trap's shape, the
    /// stripe density), and the size. ⭐Not the method the view is colored with: a hover preview
    /// changes that and none of these pictures.
    pub(crate) fn sheet_render_key(&self, size: [u32; 2]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.sheet_place_hash(&mut h);
        self.sheet_source_hash(&mut h);
        let mut spec = self.coloring_spec();
        spec.color_method.clear();
        spec.trap_type.clear();
        spec.stripe_freq = 0.0;
        spec.orbit_shape.clear();
        format!("{spec:?}").hash(&mut h);
        self.coloring.palette_rev.hash(&mut h);
        self.effects.de_phase.to_bits().hash(&mut h);
        size.hash(&mut h);
        h.finish()
    }

    /// Hashes where view 0 is and of what: the user's part of what a small picture of it depends on,
    /// but for its coloring.
    pub(crate) fn sheet_place_hash(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let julia = self.julia_mode && !self.dual;
        fractadyne_core::to_decimal_string(&self.viewport.center_x).hash(h);
        fractadyne_core::to_decimal_string(&self.viewport.center_y).hash(h);
        self.viewport.units_per_pixel.log2().to_bits().hash(h);
        let rot = fractadyne_core::rotation_bits(self.viewport.rotation);
        if rot != 0 {
            rot.hash(h);
        }
        self.fractal.name().hash(h);
        self.custom_formula_metadata().hash(h);
        // The masses (design/masses.md §15): every setting's bits, as the view file writes them.
        self.masses_metadata().hash(h);
        julia.hash(h);
        self.dual.hash(h);
        self.julia_c.0.to_bits().hash(h);
        self.julia_c.1.to_bits().hash(h);
    }

    /// Hashes the rest of it: the iterations, which can be automatic, and the reference, which the app
    /// can replace by itself.
    pub(crate) fn sheet_source_hash(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let julia = self.julia_mode && !self.dual;
        self.render_cfg.max_iter.hash(h);
        self.render_cfg.auto_iter.hash(h);
        self.export_eff_iter(&self.viewport, julia).hash(h);
        self.ref_cache[0].orbit_id.hash(h);
    }

    /// The view on screen at `size` pixels: the same center, the same vertical span.
    pub(crate) fn sheet_cell_viewport(&self, size: [u32; 2]) -> fractadyne_core::Viewport {
        let mut vp = self.viewport.clone();
        vp.set_size(size[0] as f64, size[1] as f64);
        vp.units_per_pixel = self.viewport.units_per_pixel * fractadyne_core::FloatExp::from_f64(self.viewport.height_px / size[1].max(1) as f64);
        vp
    }

    /// The export request for cell `c` at `size`: the request an export of the view in the cell's
    /// coloring makes, the builder reading the cell's method, shape and density as the coloring's
    /// (so what it accumulates, and whether the live tree's skipping still serves it, follow the
    /// cell), borrowing the live reference. The cell's own palette rate and no range mapping, as
    /// the sheet's recolored cells.
    fn sheet_cell_request(&mut self, c: SheetCell, size: [u32; 2]) -> fractadyne_gpu::ExportRequest {
        let julia = self.julia_mode && !self.dual;
        let vp = self.sheet_cell_viewport(size);
        let saved = (
            self.coloring.color_method,
            self.coloring.trap_type,
            self.coloring.stripe_freq,
            self.coloring.orbit_shape,
        );
        self.coloring.color_method = c.method;
        if let Some(t) = c.trap {
            self.coloring.trap_type = t;
        }
        if let Some(f) = c.stripe_freq {
            self.coloring.stripe_freq = f;
        }
        if let Some(k) = c.shape {
            self.coloring.orbit_shape = k;
        }
        let mut req = self.autopilot_probe_request(&vp, julia);
        (
            self.coloring.color_method,
            self.coloring.trap_type,
            self.coloring.stripe_freq,
            self.coloring.orbit_shape,
        ) = saved;
        req.width = size[0];
        req.height = size[1];
        req.ss = 1;
        // The orbit's shape is fitted on the sheet's thread (`fit_cell`), over the sweeps its fit
        // spreads (`norm_map_linear`).
        req.cycle = if c.method == crate::ColorMethod::OrbitShape {
            0.5 + self.coloring.cycle * 6.0
        } else {
            self.color_cycle_for(c.method)
        };
        req.offset = self.coloring.offset;
        req.norm_mode = 0;
        req.norm_lo = 0.0;
        req
    }

    /// The budget a cell must fit to be calculated by itself.
    pub(crate) fn sheet_budget_s(&self) -> f64 {
        self.harness.uitest_sheet_budget.unwrap_or(AUTO_BUDGET_S)
    }

    /// Each frame the sheet is open: take a finished cell, and start the next one when the view
    /// has held still, the live view is at rest and its reference serves.
    pub(crate) fn sheet_render_step(&mut self, ctx: &egui::Context, plan: &[(MethodGroup, Vec<(SheetCell, CellSource)>)]) {
        let Some(card) = self.render_state.as_ref().map(|rs| rs.adapter.get_info()) else { return };
        let size = self.sheet_cell_size();
        let key = self.sheet_render_key(size);
        let now = Instant::now();
        let wanted: Vec<SheetCell> =
            plan.iter().flat_map(|(_, cs)| cs.iter()).filter(|(_, s)| *s == CellSource::Render).map(|(c, _)| *c).collect();
        let budget = self.sheet_budget_s();
        let cell_px = size[0] as u64 * size[1] as u64;
        let hold = self.harness.uitest_sheet_hold;
        {
            let r = &mut self.method_sheet.render;
            if r.key != Some(key) {
                r.rekey(key, now);
            }
            r.sync_cells(&wanted);
            if !hold {
                r.collect(ctx);
            }
            if let Some(f) = r.in_flight.as_mut() {
                if f.kind == JobKind::Probe && !f.stopped && f.started.elapsed() >= PROBE_LIMIT {
                    f.stopped = true;
                    f.cancel.store(true, Relaxed);
                }
            }
        }
        let julia = self.julia_mode && !self.dual;
        let r = &self.method_sheet.render;
        let still = r.since.is_some_and(|t| now.duration_since(t) >= SETTLE);
        let at_rest = self.recompute_rx[0].is_none()
            && !self.perf.tile_pending[0]
            && !self.perf.chunk_pending[0];
        let resting = r.resting(now);
        if r.in_flight.is_none() && r.broken.is_none() && still && at_rest {
            let statuses: Vec<CellStatus> =
                r.cells.iter().map(|(_, s)| r.status(s, cell_px)).collect();
            if let Some((i, kind)) = next_job(&statuses, budget, resting) {
                let cell = r.cells[i].0;
                // Past the budget and not asked for: started because the pointer rests on the sheet.
                let by_rest = kind == JobKind::Full
                    && !statuses[i].asked
                    && statuses[i]
                        .estimate
                        .is_some_and(|e| e.at_least || e.secs > budget);
                let jsize = if kind == JobKind::Probe {
                    probe_size(size)
                } else {
                    size
                };
                if self.live_reference_serves(&self.sheet_cell_viewport(jsize), julia) {
                    let req = self.sheet_cell_request(cell, jsize);
                    let job = InFlight {
                        cell,
                        kind,
                        key,
                        px: jsize[0] as u64 * jsize[1] as u64,
                        cancel: Arc::new(AtomicBool::new(false)),
                        started: now,
                        stopped: false,
                        by_rest,
                    };
                    self.method_sheet.render.send(&card, ctx, job, req);
                    // Then it goes on as one asked for, the pointer on the sheet or not, and its
                    // Cancel button stops it.
                    if by_rest {
                        self.method_sheet.render.ask(cell);
                    }
                }
            }
        }
        if self.method_sheet.render.busy(cell_px, budget) {
            crate::diag::repaint_after(ctx, POLL);
        }
        // A resting pointer sends no events: wake when it has rested long enough.
        if let Some(t) = self.method_sheet.render.rest_since.filter(|_| !resting) {
            crate::diag::repaint_after(ctx, REST_START.saturating_sub(now.duration_since(t)));
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/sheet_render/tests.rs"]
mod tests;
