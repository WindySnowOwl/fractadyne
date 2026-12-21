//! A SECOND GPU for the live view (`design/multi-gpu-live.md`): a headless device on another
//! adapter — or a TWIN device on the window's own adapter, the byte-identity rig, which buys no
//! speed but runs every line of this path — with its own thread, rendering whole jobs through the
//! device-agnostic export renderer. The window's device presents everything; only whole products
//! come back. Losing the worker never ends the process: it marks itself dead and the live view
//! carries on with one GPU.
//!
//! First use (L2): progressive supersampling on settle. A job is one jittered sample of the
//! settled frame (`params_to_request_exact`); the result is that sample's color as floats, for
//! `MandelbrotParams::accum_external` — the window's device rounds it to 8 bits itself, as it does
//! its own samples (see `fractadyne_gpu::AccumSample`).
//!
//! Second use (L3): motion refreshes. A [`LiveJob`] is a moving frame's own params; the worker
//! renders it through the LIVE renderer (`fractadyne_gpu::LiveTwin`, the window's `prepare` run
//! headless, as a walk of priced chunk windows) and sends back its G-buffer, which the window
//! adopts as the frame it reprojects (`MandelbrotParams::adopt`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{mpsc, Arc};

use eframe::wgpu;

/// One job: render `req` (a whole frame) for view `view`'s accumulation run `run`, sample `index`.
pub(crate) struct Job {
    pub(crate) view: usize,
    pub(crate) run: u64,
    pub(crate) index: u32,
    pub(crate) req: fractadyne_gpu::ExportRequest,
}

/// A motion refresh (L3): `params` is a whole moving frame at the view the app captured on frame
/// `gen`'s ticket (`MandelbrotParams::headless`, no tile, chunk window, split or reprojection);
/// `with_aux` reads the aux plane back too. `window`: the device that shows it, which the frame is
/// handed to from this thread (`AdoptFrame::upload`).
pub(crate) struct LiveJob {
    pub(crate) view: usize,
    pub(crate) gen: u64,
    pub(crate) params: fractadyne_gpu::MandelbrotParams,
    pub(crate) with_aux: bool,
    pub(crate) window: wgpu::Device,
    /// The wall each walk pass is sized for (`WORKER_PASS_MS`).
    pub(crate) pass_ms: f64,
}

/// A finished, failed or canceled [`LiveJob`] (every accepted one answers once). `frame` is
/// `None` when it was canceled (`err` too) or failed (`err` says why).
pub(crate) struct LiveDone {
    pub(crate) view: usize,
    pub(crate) gen: u64,
    pub(crate) frame: Option<Arc<fractadyne_gpu::AdoptFrame>>,
    pub(crate) walk: fractadyne_gpu::WalkStats,
    /// The G-buffer's readback, and its upload to the window's device, ms (inside `ms`).
    pub(crate) read_ms: f64,
    pub(crate) upload_ms: f64,
    /// The frame's escape range (`GBuffer::escape_range`): the window normalizes its palette to it.
    pub(crate) esc_range: Option<(f32, f32)>,
    /// The frame's fine escape histogram from the bottom of that range (`GBuffer::escape_hist`):
    /// the palette window's top is a quantile of it.
    pub(crate) esc_hist: Option<fractadyne_gpu::NormHist>,
    /// The share of its texels that escaped (`GBuffer::escaped_share`).
    pub(crate) escaped_share: f64,
    /// From the worker taking the job to its answer, ms.
    pub(crate) ms: f64,
    pub(crate) err: Option<String>,
}

/// Boxed: each carries a frame's whole parameter block (kilobytes), and the channel moves them.
enum Work {
    Sample(Box<Job>),
    Live(Box<LiveJob>),
}

/// A finished (or failed, or canceled) [`Job`]. Every accepted job answers exactly once, so the
/// caller can always tell its sample index was not rendered.
pub(crate) struct Done {
    pub(crate) view: usize,
    pub(crate) run: u64,
    pub(crate) index: u32,
    pub(crate) sample: Option<Arc<fractadyne_gpu::AccumSample>>,
    pub(crate) ms: f64,
    pub(crate) err: Option<String>,
}

pub(crate) struct Worker {
    tx: mpsc::Sender<Work>,
    rx: mpsc::Receiver<Done>,
    live_rx: mpsc::Receiver<LiveDone>,
    /// Every live job up to this `gen` is canceled (asked before each of its passes).
    live_cancel: Arc<AtomicU64>,
    /// The job being canceled, as [`job_key`]; with `cancel`, the flag the render polls.
    cancelled: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    /// The worker's adapter, as the log names it.
    pub(crate) name: String,
    /// The adapter's own name (`AdapterInfo::name`), for the memory probe (`sysinfo::gpu_vram_bytes`).
    pub(crate) adapter: String,
}

impl Worker {
    /// Open the worker device and start its thread. `spec`: `same` = the window's adapter again (a
    /// twin device), else a number or name as `--adapter` takes them (`gpu_choice::pick`).
    pub(crate) fn spawn(spec: &str, window: &wgpu::AdapterInfo) -> Result<Worker, String> {
        Self::spawn_on(spec, window, crate::gpu_choice::backends())
    }

    /// [`Self::spawn`] over `backends` only. The setting passes Vulkan alone: its number comes from
    /// a `--list-adapters` listing (`gpu_choice::cards_in_listing`, Vulkan cards only), and wgpu
    /// lists Vulkan adapters before OpenGL ones, so the number names the same card, while the app
    /// itself never enumerates OpenGL beside its own device (the farm client's rule).
    pub(crate) fn spawn_on(spec: &str, window: &wgpu::AdapterInfo, backends: wgpu::Backends) -> Result<Worker, String> {
        let Headless { device, queue, name, adapter, compile_tag, alive } =
            open_headless(spec, window, backends, "fractadyne.worker")?;
        // Test hook: `FRACTADYNE_WORKER_LOSE_AFTER=n` — the worker answers `n` jobs, then behaves as
        // a lost device (the path a real loss takes from there: answers fail, `alive` reads false).
        let lose_after = match std::env::var("FRACTADYNE_WORKER_LOSE_AFTER") {
            Err(_) => None,
            Ok(v) => match v.trim().parse::<u32>() {
                Ok(n) => Some(n),
                Err(_) => {
                    crate::diag::log_line("worker", &format!("FRACTADYNE_WORKER_LOSE_AFTER='{v}' is not a count — ignored"));
                    None
                }
            },
        };
        let (tx, jobs) = mpsc::channel::<Work>();
        let (done, rx) = mpsc::channel::<Done>();
        let (live_done, live_rx) = mpsc::channel::<LiveDone>();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicU64::new(u64::MAX));
        let live_cancel = Arc::new(AtomicU64::new(0));
        {
            let (cancel, cancelled, alive, name) = (cancel.clone(), cancelled.clone(), alive.clone(), name.clone());
            let live_cancel = live_cancel.clone();
            std::thread::Builder::new()
                .name("fd-gpu-worker".into())
                .spawn(move || {
                    // Counted in the memory timeline while this thread runs: the guard lets the
                    // device go when the thread ends, a panic included.
                    let _counted = crate::diag::mem_timeline::DeviceGuard::register("worker", &device);
                    // This card's compiles are its own driver's (`Headless::compile_tag`).
                    fractadyne_gpu::pipeline_compile::set_adapter(compile_tag);
                    // Its exports' chunker pipelines, kept from one sample to the next on this device.
                    let cache = fractadyne_gpu::ExportCache::new(&device);
                    let mut answered = 0u32;
                    // The live renderer on this device, built at the first motion refresh, and the
                    // pricing its walks carry from one to the next.
                    let mut twin: Option<fractadyne_gpu::LiveTwin> = None;
                    let mut pricer = fractadyne_gpu::WalkPricer::default();
                    for work in jobs {
                        if lose_after == Some(answered) && alive.swap(false, Relaxed) {
                            crate::diag::log_line(
                                "worker",
                                &format!("the worker GPU ({name}) is lost on purpose after {answered} jobs (FRACTADYNE_WORKER_LOSE_AFTER)"),
                            );
                        }
                        answered = answered.saturating_add(1);
                        let job = match work {
                            Work::Sample(job) => *job,
                            Work::Live(job) => {
                                let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Worker);
                                let out = render_live(&device, &queue, &alive, &live_cancel, &mut twin, &mut pricer, *job);
                                if live_done.send(out).is_err() {
                                    break; // the app has gone
                                }
                                continue;
                            }
                        };
                        // Clear the flag BEFORE reading the key (`cancel` writes them the other way
                        // round), so a cancel aimed at this job is never lost: either the key is
                        // seen here, or the flag is set after this store and the render sees it.
                        cancel.store(false, SeqCst);
                        let t = std::time::Instant::now();
                        let (sample, err) = if !alive.load(Relaxed) {
                            (None, Some("the worker GPU is gone".to_string()))
                        } else if cancelled.load(SeqCst) == job_key(job.view, job.run) {
                            (None, None) // canceled while it waited in the queue
                        } else {
                            let progress = AtomicU32::new(0);
                            let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Worker);
                            // Each pass's GPU time to the live panel as it is measured, so this card's
                            // gauge and the scope show the sample rendering, not one figure at its end.
                            let mut panel = PanelPasses { view: job.view, batch: PassBatch::default() };
                            let sink = move |ms: f64| {
                                if let Some(b) = panel.batch.add(ms, crate::blinken::events::frame(), crate::app_micros()) {
                                    panel.push(b);
                                }
                            };
                            match fractadyne_gpu::pass_sink::with(sink, || {
                                fractadyne_gpu::render_export_cached(&device, &queue, &job.req, &progress, &cancel, &cache)
                            }) {
                                Ok(r) => (Some(Arc::new(sample_of(r))), None),
                                Err(fractadyne_gpu::GpuError::Canceled) => (None, None),
                                Err(e) => (None, Some(format!("{e}"))),
                            }
                        };
                        let ms = t.elapsed().as_secs_f64() * 1000.0;
                        let out = Done { view: job.view, run: job.run, index: job.index, sample, ms, err };
                        if done.send(out).is_err() {
                            break; // the app has gone
                        }
                    }
                })
                .map_err(|e| format!("the worker thread would not start: {e}"))?;
        }
        crate::diag::log_line("worker", &format!("worker GPU ready: {name} (spec '{spec}')"));
        Ok(Worker { tx, rx, live_rx, live_cancel, cancelled, cancel, alive, name, adapter })
    }

    /// Queue `job`; `false` when the worker is gone (the caller renders that sample itself).
    pub(crate) fn submit(&self, job: Job) -> bool {
        self.alive() && self.tx.send(Work::Sample(Box::new(job))).is_ok()
    }

    /// Queue a motion refresh; `false` when the worker is gone.
    pub(crate) fn submit_live(&self, job: LiveJob) -> bool {
        self.alive() && self.tx.send(Work::Live(Box::new(job))).is_ok()
    }

    /// Abandon every motion refresh up to `gen`, queued or rendering (each still answers).
    pub(crate) fn cancel_live(&self, gen: u64) {
        self.live_cancel.fetch_max(gen, SeqCst);
    }

    pub(crate) fn try_recv_live(&self) -> Option<LiveDone> {
        self.live_rx.try_recv().ok()
    }

    /// Abandon view `view`'s job of run `run`, queued or rendering (its [`Done`] still arrives,
    /// without a sample).
    pub(crate) fn cancel(&self, view: usize, run: u64) {
        self.cancelled.store(job_key(view, run), SeqCst);
        self.cancel.store(true, SeqCst);
    }

    pub(crate) fn try_recv(&self) -> Option<Done> {
        self.rx.try_recv().ok()
    }

    pub(crate) fn alive(&self) -> bool {
        self.alive.load(Relaxed)
    }
}

/// A headless graphics device on another adapter (or a twin on the window's own: `same`), whose
/// loss is ITS loss: `alive` turns false and a line is logged, nothing exits. Shared by the live
/// view's worker (`Worker::spawn_on`) and a still export split across cards
/// (`fractadyne_gpu::render_export_multi`).
pub(crate) struct Headless {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// The adapter, as the log names it.
    pub(crate) name: String,
    /// The adapter's own name (`AdapterInfo::name`).
    pub(crate) adapter: String,
    /// Its card for the compile account (`fractadyne_gpu::pipeline_compile::set_adapter`): 0 on
    /// the window's own card and graphics API (one driver shader cache), else `adapter_tag`.
    pub(crate) compile_tag: u64,
    pub(crate) alive: Arc<AtomicBool>,
}

/// Block on a wgpu native future. Adapter/device requests resolve immediately on native, so a
/// busy poll with a no-op waker is sufficient (and keeps the crate free of an async runtime).
pub(crate) fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => return v,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

/// Open a [`Headless`] device on the adapter `spec` names (as `--adapter` takes it, see
/// `gpu_choice::pick`; `same` = the window's), with the window device's limits, so the same
/// renders fit. `label` names the device in driver diagnostics.
pub(crate) fn open_headless(spec: &str, window: &wgpu::AdapterInfo, backends: wgpu::Backends, label: &str) -> Result<Headless, String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() });
    let adapters = instance.enumerate_adapters(backends);
    let adapter = if spec == "same" {
        adapters.into_iter().find(|a| {
            let i = a.get_info();
            i.name == window.name && i.backend == window.backend
        })
    } else {
        let rows: Vec<(String, wgpu::Backend)> =
            adapters.iter().map(|a| (a.get_info().name, a.get_info().backend)).collect();
        let k = crate::gpu_choice::pick(spec, &rows)?;
        adapters.into_iter().nth(k)
    }
    .ok_or_else(|| format!("no adapter matches '{spec}'"))?;
    let info = adapter.get_info();
    // The window device's requests (main.rs), so the same jobs fit: up to 1 GiB of reference,
    // the adapter's full texture size, and 64 attachment bytes for the chunked iterate.
    let al = adapter.limits();
    let base = wgpu::Limits::default();
    let want: u32 = crate::render::ORBIT_BINDING_WANT;
    let limits = wgpu::Limits {
        max_texture_dimension_2d: al.max_texture_dimension_2d.max(base.max_texture_dimension_2d),
        max_storage_buffer_binding_size: al
            .max_storage_buffer_binding_size
            .min(want)
            .max(base.max_storage_buffer_binding_size),
        max_buffer_size: al.max_buffer_size.min(want as u64).max(base.max_buffer_size),
        max_color_attachment_bytes_per_sample: al
            .max_color_attachment_bytes_per_sample
            .min(64)
            .max(base.max_color_attachment_bytes_per_sample),
        ..base
    };
    let mut features = wgpu::Features::empty();
    if adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        features |= wgpu::Features::TIMESTAMP_QUERY;
    }
    let (device, queue) = block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some(label),
            required_features: features,
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::default(),
        },
        None,
    ))
    .map_err(|e| format!("a device on {} would not open: {e}", info.name))?;
    let name = format!("{} · {:?}", info.name, info.backend);
    let alive = Arc::new(AtomicBool::new(true));
    // ⭐Its loss is ITS loss: unlike the window's device (main.rs), nothing here exits.
    {
        let (alive, name) = (alive.clone(), name.clone());
        device.set_device_lost_callback(move |reason, msg| {
            alive.store(false, Relaxed);
            crate::diag::log_line(
                "worker",
                &format!("the second GPU ({name}) was lost ({reason:?}): {msg} — it is dropped, and the work carries on without it"),
            );
        });
    }
    {
        let (alive, name) = (alive.clone(), name.clone());
        device.on_uncaptured_error(Box::new(move |e| {
            alive.store(false, Relaxed);
            crate::diag::log_line("worker", &format!("the second GPU ({name}) failed: {e} — it is dropped"));
        }));
    }
    let compile_tag = if info.name == window.name && info.backend == window.backend {
        0
    } else {
        fractadyne_gpu::pipeline_compile::adapter_tag(&info.name, &format!("{:?}", info.backend))
    };
    // Before any pipeline exists on this device (TODO PR-C2): its own compiler may fuse where the
    // window's does not — PLUTO pairs an NVIDIA and an AMD card.
    crate::log_product_fusion(&name, &fractadyne_gpu::detect_product_fusion(&device, &queue));
    crate::log_iter_split(&name, &device);
    Ok(Headless { device, queue, name, adapter: info.name.clone(), compile_tag, alive })
}

/// Open every graphics card of this machine except the window's own (Vulkan, real hardware), for
/// an export split across them. A card that will not open is logged and left out. Enumerates
/// Vulkan only, so the app never enumerates OpenGL beside its own device; numbered as
/// [`open_headless`] picks them over the same enumeration.
pub(crate) fn open_other_cards(window: &wgpu::AdapterInfo) -> Vec<Headless> {
    let backends = crate::gpu_choice::backends() & wgpu::Backends::VULKAN;
    // Test hook: `FRACTADYNE_EXPORT_TWIN=1` — a second device on the window's own card, so a
    // one-card machine runs the Export dialog's split path end to end.
    if std::env::var_os("FRACTADYNE_EXPORT_TWIN").is_some() {
        return open_headless("same", window, backends, "fractadyne.export").map_or_else(
            |e| {
                crate::diag::log_line("render", &format!("export: FRACTADYNE_EXPORT_TWIN: {e}"));
                Vec::new()
            },
            |h| vec![h],
        );
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() });
    let cards: Vec<(usize, String)> = instance
        .enumerate_adapters(backends)
        .iter()
        .map(|a| a.get_info())
        .enumerate()
        .filter(|(_, i)| matches!(i.device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu))
        .map(|(k, i)| (k + 1, i.name))
        .collect();
    drop(instance);
    let mut out = Vec::new();
    for k in export_extra_cards(&crate::farm::local::Gpus::All, &cards, &window.name) {
        match open_headless(&k.to_string(), window, backends, "fractadyne.export") {
            Ok(h) => out.push(h),
            Err(e) => crate::diag::log_line("render", &format!("export: graphics card {k} left out: {e}")),
        }
    }
    out
}

/// The cards a still export renders on BESIDE the window's own, for `--render … --gpus SPEC`
/// (`farm::local::parse_gpus`), as `--list-adapters` numbers for [`open_headless`]. `cards` are
/// this machine's Vulkan cards (number, name). The window's card always renders: `all` adds every
/// other card; a list adds what it names, the window's own card standing for the window the first
/// time it appears (a second mention opens a second device on it — the one-card machine's test of
/// the whole path). The window's card is found by name; with two of that name, the first.
pub(crate) fn export_extra_cards(gpus: &crate::farm::local::Gpus, cards: &[(usize, String)], window_name: &str) -> Vec<usize> {
    let mine = cards.iter().find(|(_, n)| n == window_name).map(|(k, _)| *k);
    match gpus {
        crate::farm::local::Gpus::All => cards.iter().map(|(k, _)| *k).filter(|&k| Some(k) != mine).collect(),
        crate::farm::local::Gpus::List(v) => {
            let mut v = v.clone();
            if let Some(i) = mine.and_then(|m| v.iter().position(|&k| k == m)) {
                v.remove(i);
            }
            v
        }
    }
}

/// Where the live view's second graphics card stands, for the setting's status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkerState {
    /// No second card: the window's card renders every sample.
    Off,
    /// Its device is being opened, off the UI thread.
    Starting,
    /// Rendering samples; the adapter's name as the log gives it.
    Running(String),
    /// It would not open (the reason).
    Failed(String),
    /// It was lost or failed while in use; the view carries on with one card.
    Lost(String),
}

impl WorkerState {
    /// The setting's status line. `pinned`: `--worker-gpu` chose the card, not the setting.
    pub(crate) fn text(&self, pinned: bool) -> String {
        let s = match self {
            WorkerState::Off => tr!(gpu2_state_off),
            WorkerState::Starting => tr!(gpu2_state_starting),
            WorkerState::Running(name) => tr!(gpu2_state_running, name = name.as_str()),
            WorkerState::Failed(e) => tr!(gpu2_state_failed, why = e.as_str()),
            WorkerState::Lost(name) => tr!(gpu2_state_lost, name = name.as_str()),
        };
        if pinned {
            tr!(gpu2_state_pinned, state = s)
        } else {
            s
        }
    }
}

/// The cards the setting offers: every card in `cards` (`gpu_choice::cards_in_listing`) except
/// the one drawing the window, `window_name`. A card is left out only when it is the ONLY one by
/// that name: with two identical cards neither can be told apart from the window's, so both stay
/// (choosing the window's own then opens a second device on it, which still works).
pub(crate) fn second_card_choices(cards: &[(usize, String)], window_name: &str) -> Vec<(usize, String)> {
    let same = cards.iter().filter(|(_, n)| n == window_name).count();
    cards.iter().filter(|(_, n)| !(same == 1 && n == window_name)).cloned().collect()
}

/// The bytes of the reference a frame's params carry to a device: the orbit, the BLA tree, the
/// u-space tree and a Julia view's critical orbit, each `[f32; 4]`. A second device holds its own
/// copy while it renders.
pub(crate) fn reference_bytes(p: &fractadyne_gpu::MandelbrotParams) -> u64 {
    16 * (p.orbit.len() + p.bla.len() + p.rn_bla.len() + p.crit.len()) as u64
}

/// The reference budget when the card's memory cannot be read.
pub(crate) const UNKNOWN_VRAM_BUDGET: u64 = 256 << 20;

/// The largest reference a second device may copy, bytes: a quarter of its card's memory when it
/// shares the window's card (which then holds both copies), half when it has a card of its own;
/// [`UNKNOWN_VRAM_BUDGET`] when the memory cannot be read. Over it, the window's card renders that
/// view's frames and samples itself, as with one GPU. A settled reference can reach ~1 GiB
/// (`init_orbit_len_cap`), and every settle sample re-uploads it; a moving one is capped at
/// ~37 MB (`LIVE_REF_CAP`).
pub(crate) fn reference_budget(vram: u64, same_card: bool) -> u64 {
    if vram == 0 {
        UNKNOWN_VRAM_BUDGET
    } else {
        vram / if same_card { 4 } else { 2 }
    }
}

/// The setting's value for "this card, as a second device" (`open_headless`'s `same`).
pub(crate) const SAME_CARD: &str = "same";
/// The setting's value for Off, chosen. Empty is the DEFAULT (never chosen), which is Same card.
pub(crate) const OFF: &str = "off";

/// The setting as stored, cleaned: empty (never chosen: the default), [`OFF`], [`SAME_CARD`] or a
/// card number from the listing. Anything else (an edited session file) reads as off rather than as
/// a name to search for. The empty value is kept as such, so a harness can tell the default from a
/// choice ([`explicit_spec`]).
pub(crate) fn clean_setting(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() || t == OFF || t == SAME_CARD || t.parse::<usize>().is_ok_and(|n| (1..100).contains(&n)) {
        t.to_string()
    } else {
        OFF.to_string()
    }
}

/// The device the setting asks for, as `open_headless` takes it, or empty for none. Never chosen =
/// [`SAME_CARD`] (the default since 2026-10-09).
pub(crate) fn setting_spec(raw: &str) -> String {
    match clean_setting(raw).as_str() {
        "" => SAME_CARD.to_string(),
        OFF => String::new(),
        v => v.to_string(),
    }
}

/// [`setting_spec`] for a harness (`--shot`): only a second device the session CHOSE. The default
/// stays off there, so neither a run's timings nor the images it writes change with it.
pub(crate) fn explicit_spec(raw: &str) -> String {
    if clean_setting(raw).is_empty() {
        String::new()
    } else {
        setting_spec(raw)
    }
}

#[cfg(test)]
#[path = "../tests/unit/gpu_worker/tests.rs"]
mod tests;

/// Render a motion refresh on the worker's own live renderer: the walk, then the G-buffer, which
/// must hold a picture (a cleared texture is not one).
fn render_live(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    alive: &AtomicBool,
    live_cancel: &AtomicU64,
    twin: &mut Option<fractadyne_gpu::LiveTwin>,
    pricer: &mut fractadyne_gpu::WalkPricer,
    job: LiveJob,
) -> LiveDone {
    let t = std::time::Instant::now();
    let mut out = LiveDone {
        view: job.view,
        gen: job.gen,
        frame: None,
        walk: Default::default(),
        read_ms: 0.0,
        upload_ms: 0.0,
        esc_range: None,
        esc_hist: None,
        escaped_share: 0.0,
        ms: 0.0,
        err: None,
    };
    let cancelled = || live_cancel.load(SeqCst) >= job.gen;
    if !alive.load(Relaxed) {
        out.err = Some("the worker GPU is gone".into());
    } else if !cancelled() {
        let tw = twin.get_or_insert_with(|| fractadyne_gpu::LiveTwin::new(device, queue));
        pricer.set_pass_ms(job.pass_ms);
        match tw.walk(device, queue, &job.params, pricer, &cancelled) {
            Ok(walk) => {
                out.walk = walk;
                let tr = std::time::Instant::now();
                match tw.gbuffer(device, queue, job.params.view_id, job.with_aux) {
                    Ok(g) if g.drawn() => {
                        out.read_ms = tr.elapsed().as_secs_f64() * 1000.0;
                        out.esc_range = g.escape_range();
                        out.esc_hist = out.esc_range.map(|(mn, _)| g.escape_hist(mn));
                        out.escaped_share = g.escaped_share();
                        let tu = std::time::Instant::now();
                        out.frame = fractadyne_gpu::AdoptFrame::upload(&job.window, &g).map(Arc::new);
                        out.upload_ms = tu.elapsed().as_secs_f64() * 1000.0;
                        if out.frame.is_none() {
                            out.err = Some("the frame's planes do not fill it".into());
                        }
                    }
                    Ok(_) => out.err = Some("the frame came back blank".into()),
                    Err(e) => out.err = Some(format!("{e}")),
                }
            }
            Err(fractadyne_gpu::GpuError::Canceled) => {}
            Err(e) => out.err = Some(format!("{e}")),
        }
    }
    out.ms = t.elapsed().as_secs_f64() * 1000.0;
    out
}

/// A job's identity for [`Worker::cancel`]: its run, and its view in the low bit (views are 0 and 1).
fn job_key(view: usize, run: u64) -> u64 {
    (run << 1) | (view as u64 & 1)
}

/// A supersampling sample's passes on this card, gathered for the live panel: a sample runs many
/// passes of a few ms, and the panel files GPU time by the UI frame it lands in. A batch is pushed
/// when the UI moves to another frame, or after [`PASS_BATCH_US`] when it does not (an idle window
/// draws few frames, and a batch held for seconds would read as one impossible spike).
#[derive(Default)]
pub(crate) struct PassBatch {
    /// The UI frame the batch began in, and when (app µs).
    frame: u64,
    since_us: u64,
    /// Its GPU time, ms.
    ms: f64,
}

/// The longest a batch is held, µs.
pub(crate) const PASS_BATCH_US: u64 = 100_000;

impl PassBatch {
    /// Adds a pass of `ms` measured during UI frame `frame` at `now_us`, and returns the batch it
    /// closed, if it closed one: (the frame it began in, its ms).
    pub(crate) fn add(&mut self, ms: f64, frame: u64, now_us: u64) -> Option<(u64, f64)> {
        let closed = if self.ms > 0.0 && (frame != self.frame || now_us.saturating_sub(self.since_us) >= PASS_BATCH_US) {
            self.take()
        } else {
            None
        };
        if self.ms == 0.0 {
            (self.frame, self.since_us) = (frame, now_us);
        }
        self.ms += ms.max(0.0);
        closed
    }

    /// The batch so far, emptied: (the frame it began in, its ms), or `None` when it is empty.
    pub(crate) fn take(&mut self) -> Option<(u64, f64)> {
        let ms = std::mem::take(&mut self.ms);
        (ms > 0.0).then_some((self.frame, ms))
    }
}

/// [`PassBatch`] pushing to the panel's ring as the worker's `PassTimed`, the rest when it drops.
struct PanelPasses {
    view: usize,
    batch: PassBatch,
}

impl PanelPasses {
    fn push(&self, (frame, ms): (u64, f64)) {
        use crate::blinken::events as bl;
        bl::emit(self.view, bl::Kind::PassTimed, bl::Pass::Worker as u32, frame as u32, ms as f32);
    }
}

impl Drop for PanelPasses {
    fn drop(&mut self) {
        if let Some(b) = self.batch.take() {
            self.push(b);
        }
    }
}

/// An export's color (`fs_color`'s output, RGBA floats) as a supersampling sample.
pub(crate) fn sample_of(r: fractadyne_gpu::ExportResult) -> fractadyne_gpu::AccumSample {
    fractadyne_gpu::AccumSample { width: r.width, height: r.height, rgba: r.pixels }
}
