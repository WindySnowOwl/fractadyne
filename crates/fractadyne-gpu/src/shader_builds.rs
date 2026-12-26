//! A live frame's own shaders, built on workers: which ones it needs ([`FrameShaders`]), whether they
//! are ready, and the builds of those that are not.
//!
//! The pipelines above the base (a trap tier, the period's walk, the orbit's shape, the masses' and
//! the mirrors' terms) are built the first time a frame needs them. Warm, the driver's cache answers in
//! milliseconds; cold, after an update of the driver or of Fractadyne, the largest take a minute. They
//! were built where they were found missing, on the UI thread: the window froze 56 s as a view with one
//! mirror was zoomed past ~15,000x (the maintainer's session, 2026-12-25), and 20 to 49 s in sessions
//! before it. A worker prepared the mirrors' deep pipelines ahead, but once a session, for the first
//! coloring only.
//!
//! So a frame asks [`frame_shaders_ready`], and starts what is missing with [`build_frame_shaders`],
//! while the app keeps the last picture up (`render::shader_wait` there). [`build_shaders_ahead`]
//! prepares what the view is likely to need next, one build at a time on one worker, the newest request
//! first in line.
//!
//! Not on OpenGL, whose context a worker cannot hold that long ([`compile_custom_async`] says why):
//! there [`build_frame_shaders`] says no, and the UI thread builds them as before.

use super::*;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// The passes a frame's iteration walk runs, beyond the plain ones every renderer has: `fe` in
/// floatexp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WalkPasses {
    /// The plain ones, always built (or the frame walks none).
    Plain,
    /// A trap's ([`MandelbrotParams::trap_walks`]).
    Trap { fe: bool },
    /// The masses', without a trap.
    Masses { fe: bool },
}

/// What a live frame of a built-in family compiles beyond the base: the switches of its iterate
/// pipelines, and the passes its walk runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameShaders {
    pub tier: TrapTier,
    /// The period's walk ([`MandelbrotParams::period_walk`]).
    pub walk: bool,
    /// The orbit's shape ([`MandelbrotParams::shape_pipelines`]).
    pub shape: bool,
    pub masses: MassTerm,
    pub passes: WalkPasses,
}

impl FrameShaders {
    /// The base: always built.
    pub const BASE: FrameShaders = FrameShaders {
        tier: TrapTier::Base,
        walk: false,
        shape: false,
        masses: MassTerm::OFF,
        passes: WalkPasses::Plain,
    };

    /// What `params` needs: the paint callback picks its pipelines by the same questions.
    pub fn of(params: &MandelbrotParams) -> FrameShaders {
        if params.custom.is_some() {
            return FrameShaders::BASE;
        }
        let masses = params.mass_term();
        let fe = params.mode == 2;
        FrameShaders {
            tier: params.trap_tier(),
            walk: params.period_walk(),
            shape: params.shape_pipelines(),
            masses,
            passes: if params.chunk_range.is_none() {
                WalkPasses::Plain
            } else if params.trap_walks() {
                WalkPasses::Trap { fe }
            } else if masses.on() {
                WalkPasses::Masses { fe }
            } else {
                WalkPasses::Plain
            },
        }
    }

    /// Whether every pipeline of `other` is among this one's.
    pub fn covers(&self, other: &FrameShaders) -> bool {
        let mine = self.builds();
        other.builds().iter().all(|b| mine.contains(b))
    }

    /// The pipelines it is made of, each built and kept on its own.
    fn builds(&self) -> Vec<Build> {
        let FrameShaders { tier, walk, shape, masses, passes } = *self;
        let iterate = (tier != TrapTier::Base || walk || shape || masses.on())
            .then_some(Build::Iterate { tier, walk, shape, masses });
        let walk = match passes {
            WalkPasses::Plain => None,
            WalkPasses::Trap { fe } => Some(Build::TrapWalk { tier, fe, masses }),
            WalkPasses::Masses { fe } => Some(Build::MassesChunk { fe, masses }),
        };
        iterate.into_iter().chain(walk).collect()
    }
}

/// One set of pipelines the renderer builds and keeps on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Build {
    Iterate { tier: TrapTier, walk: bool, shape: bool, masses: MassTerm },
    TrapWalk { tier: TrapTier, fe: bool, masses: MassTerm },
    MassesChunk { fe: bool, masses: MassTerm },
}

/// A build with what it needs, taken from the renderer so a worker holds no lock on it.
enum Task {
    Iterate(Arc<IterSrc>, Arc<TrapShapePipelines>),
    TrapWalk(Arc<IterSrc>, wgpu::PipelineLayout, Arc<TrapWalkPipelines>),
    MassesChunk(Arc<IterSrc>, wgpu::PipelineLayout, Arc<std::sync::OnceLock<wgpu::RenderPipeline>>),
}

impl Build {
    /// What is left to do for it on `r`: `None` when it is built, or can never be (a device without the
    /// state targets, whose walks are clamped instead).
    fn task(self, r: &Renderer) -> Option<Task> {
        match self {
            Build::Iterate { tier, walk, shape, masses } => {
                let pair = &r.iter_tiers[iter_slot(tier, walk, shape, masses)];
                pair.get().is_none().then(|| Task::Iterate(r.iter_src.clone(), pair.clone()))
            }
            Build::TrapWalk { tier, fe, masses } => {
                let layout = r.chunk_layout4.as_ref()?;
                let pair = &r.trap_walk[trap_walk_slot(tier, fe, masses)];
                pair.get()
                    .is_none()
                    .then(|| Task::TrapWalk(r.iter_src.clone(), layout.clone(), pair.clone()))
            }
            Build::MassesChunk { fe, masses } => {
                let layout = if fe { &r.chunk_layout4 } else { &r.chunk_layout3 }.as_ref()?;
                let chunk = &r.masses_chunk[masses_chunk_slot(fe, masses)];
                chunk
                    .get()
                    .is_none()
                    .then(|| Task::MassesChunk(r.iter_src.clone(), layout.clone(), chunk.clone()))
            }
        }
    }

    /// Build it, unless another thread has or is about to (this one then waits for that).
    fn run(self, device: &wgpu::Device, task: &Task) {
        const ON: &str = "a worker";
        let slow = SLOW_BUILDS_MS.load(std::sync::atomic::Ordering::Relaxed);
        if slow > 0 {
            std::thread::sleep(Duration::from_millis(slow));
        }
        match (self, task) {
            (Build::Iterate { tier, walk, shape, masses }, Task::Iterate(src, pair)) => {
                pair.get_or_init(|| build_trap_shapes(device, src, ON, tier, walk, shape, masses));
            }
            (Build::TrapWalk { tier, fe, masses }, Task::TrapWalk(src, layout, pair)) => {
                pair.get_or_init(|| {
                    build_trap_walk(device, src.chunk_module(device, masses), layout, tier, fe, masses, ON)
                });
            }
            (Build::MassesChunk { fe, masses }, Task::MassesChunk(src, layout, chunk)) => {
                chunk.get_or_init(|| {
                    build_masses_chunk(device, src.chunk_module(device, masses), layout, fe, masses, ON)
                });
            }
            _ => unreachable!("a build runs its own task"),
        }
    }
}

/// What [`slow_shader_builds`] asked for.
static SLOW_BUILDS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Make every worker's build take `ms` longer (0 = as long as it takes): for the UI test, whose builds
/// come from the driver's cache in milliseconds while a user's first take a minute.
pub fn slow_shader_builds(ms: u64) {
    SLOW_BUILDS_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

/// The builds under way, and those waiting to be made ahead: one a renderer, shared with its workers.
#[derive(Default)]
pub(crate) struct ShaderBuilds {
    state: Mutex<BuildState>,
    /// A build ended.
    ended: Condvar,
}

#[derive(Default)]
struct BuildState {
    /// The builds a worker is on; each lives while its worker does ([`Running`]).
    running: Vec<(Build, Weak<()>)>,
    /// Every build a worker has been given.
    given: Vec<Build>,
    ahead: Ahead,
}

/// What [`build_shaders_ahead`] was last asked for, and what of it is left. The newest request replaces
/// the one before it: a view whose coloring is being tried out asks for one after another, and each can
/// take a minute.
#[derive(Default)]
struct Ahead {
    asked: Vec<FrameShaders>,
    left: std::collections::VecDeque<Build>,
    /// Its worker, while it runs.
    worker: Weak<()>,
}

impl ShaderBuilds {
    /// (A worker that panicked mid-build has written its own crash report; its half-done state is a
    /// list, which stays readable.)
    fn lock(&self) -> MutexGuard<'_, BuildState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl BuildState {
    fn is_running(&self, b: Build) -> bool {
        self.running.iter().any(|(r, alive)| *r == b && alive.strong_count() > 0)
    }

    /// Whether a worker was given `b` and is gone. Asked of a build that is not ready, that worker died
    /// on it: it panicked, and another would too.
    fn lost(&self, b: Build) -> bool {
        self.given.contains(&b) && !self.is_running(b)
    }

    /// Mark `b` as running until the token is dropped.
    fn start(&mut self, b: Build) -> Arc<()> {
        self.running.retain(|(_, alive)| alive.strong_count() > 0);
        if !self.given.contains(&b) {
            self.given.push(b);
        }
        let token = Arc::new(());
        self.running.push((b, Arc::downgrade(&token)));
        token
    }
}

/// A worker's hold on its build: gone, by any way out of the thread, the build is no longer running.
struct Running {
    builds: Arc<ShaderBuilds>,
    token: Option<Arc<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Under the lock, so a waiter that has just found it running is woken.
        let _state = self.builds.lock();
        self.token = None;
        self.builds.ended.notify_all();
    }
}

/// Whether the renderer has every pipeline of `shaders` (or can never have it: see [`Build::task`]).
/// `true` before the renderer is installed: there is no frame to hold then.
pub fn frame_shaders_ready(render_state: &egui_wgpu::RenderState, shaders: &FrameShaders) -> bool {
    let guard = render_state.renderer.read();
    let Some(r) = guard.callback_resources.get::<Renderer>() else { return true };
    shaders.builds().into_iter().all(|b| b.task(r).is_none())
}

/// Build what is missing of `shaders` on workers, one each, leaving alone what a worker is already on.
/// `false` when nothing will come of it, on OpenGL, where no thread would start or where a worker died
/// on one: the caller's thread must build them ([`prepare_trap_shapes_now`] and its like).
pub fn build_frame_shaders(render_state: &egui_wgpu::RenderState, shaders: &FrameShaders) -> bool {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return false;
    }
    // ⛔Declared before the lock, so dropped after it: a `Running` let go under the lock would wait for it.
    let mut jobs = Vec::new();
    {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        let mut state = r.builds.lock();
        for b in shaders.builds() {
            if state.is_running(b) {
                continue;
            }
            // (Read after `is_running`, under its lock: a build that ended in between is ready by now.)
            let Some(task) = b.task(r) else { continue };
            if state.lost(b) {
                return false;
            }
            jobs.push((b, task, Running { builds: r.builds.clone(), token: Some(state.start(b)) }));
        }
    }
    jobs.into_iter().all(|(b, task, running)| {
        let device = render_state.device.clone();
        std::thread::Builder::new()
            .name("fd-frame-shaders".into())
            .spawn(move || {
                let _running = running;
                b.run(&device, &task);
            })
            .is_ok()
    })
}

/// Wait up to `most` for `shaders` to be ready; whether they are. What the driver's cache holds comes
/// back in tens of milliseconds, and a frame that waits for it shows nothing of the change.
pub fn wait_for_frame_shaders(
    render_state: &egui_wgpu::RenderState,
    shaders: &FrameShaders,
    most: Duration,
) -> bool {
    let builds = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return true };
        r.builds.clone()
    };
    let until = Instant::now() + most;
    let wanted = shaders.builds();
    let mut state = builds.lock();
    while wanted.iter().any(|b| state.is_running(*b)) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        state = builds.ended.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
    }
    drop(state);
    frame_shaders_ready(render_state, shaders)
}

/// Prepare `wanted` ahead of the frames that will need them, in that order, on one worker: one build at a
/// time, since the largest hold a core and gigabytes of memory for a minute. What an earlier call asked
/// for and is not yet under way is dropped. A repeated call costs a comparison. Nothing on OpenGL.
pub fn build_shaders_ahead(render_state: &egui_wgpu::RenderState, wanted: &[FrameShaders]) {
    let guard = render_state.renderer.read();
    let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
    let mut state = r.builds.lock();
    if state.ahead.asked == wanted || render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    state.ahead.asked = wanted.to_vec();
    state.ahead.left = wanted.iter().flat_map(FrameShaders::builds).filter(|b| b.task(r).is_some()).collect();
    if state.ahead.left.is_empty() || state.ahead.worker.strong_count() > 0 {
        return;
    }
    let alive = Arc::new(());
    state.ahead.worker = Arc::downgrade(&alive);
    let rs = render_state.clone();
    // (No thread: they are built when a frame needs them.)
    let _ = std::thread::Builder::new().name("fd-shaders-ahead".into()).spawn(move || {
        let _alive = alive;
        build_ahead(&rs);
    });
}

/// [`build_shaders_ahead`]'s worker: the next build in line until there is none.
fn build_ahead(rs: &egui_wgpu::RenderState) {
    loop {
        let next = {
            let guard = rs.renderer.read();
            let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
            let mut state = r.builds.lock();
            loop {
                let Some(b) = state.ahead.left.pop_front() else {
                    // Under the lock, so a request that comes now starts a worker of its own.
                    state.ahead.worker = Weak::new();
                    return;
                };
                if state.is_running(b) || state.lost(b) {
                    continue;
                }
                if let Some(task) = b.task(r) {
                    break (b, task, Running { builds: r.builds.clone(), token: Some(state.start(b)) });
                }
            }
        };
        let (b, task, _running) = next;
        b.run(&rs.device, &task);
    }
}

#[cfg(test)]
#[path = "../tests/unit/shader_builds/tests.rs"]
mod tests;
