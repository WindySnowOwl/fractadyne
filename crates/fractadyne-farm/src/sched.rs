//! Who renders which frames (design §5): a pure state machine. Events in, commands out, the clock
//! passed in — no I/O, no threads — so every rule below is a unit test, and "every frame exactly
//! once" is a property test over random joins, departures, failures and bad frames.
//!
//! - **Runs, not frames.** A client gets contiguous runs of frames, so the render process's
//!   reference pipelining, L-system tables and dissolves work as in a single render. The first run
//!   is short; later ones aim at `run_target` of work at the client's measured pace, and shrink
//!   toward the end so the last frames do not wait on one slow machine.
//! - **Placement.** A client continues where its last run ended. Otherwise it takes the largest
//!   pending gap: at its start when nobody is working toward it, at its middle when somebody is.
//! - **Two runs per client**: the next is assigned while the current renders, so a client never
//!   idles on the round trip.
//! - **Unreachable** (no heartbeat for `heartbeat_timeout`): its unfinished frames go back to the
//!   queue at once.
//! - **Stall** (the client's current run has finished no frame for the stall timeout, which is
//!   `max(stall_floor, stall_factor × median frame time)`): canceled and re-queued. A fixed
//!   per-frame deadline is optional, because a deep frame can honestly take an hour. A reference
//!   build that is still advancing (`Event::ReferenceWork`) is progress too: before a job's first
//!   frame only the floor applies, and at 9.98e60205× every client's 7–8 minute build was canceled
//!   at 300 s and started again from nothing (measured 2026-10-29). A build that stops advancing
//!   still lets the stall clock run out.
//! - **Bad frames** (failed verification): re-queued away from the sender, and a strike against
//!   it. At `strikes_to_remove` the client is removed — by NAME, so reconnecting does not undo it;
//!   only the user re-admits.
//! - **Late results**: the first verified copy of a frame wins; later ones are discarded.
//! - **Stealing.** A client with nothing left to take gets another client's queued next run whole
//!   (no work lost), else the second half of the largest run being rendered: the owner is told to
//!   stop at the cut (`Trim`).
//! - **Dissolves.** A mid-dissolve frame blends with the frame before it, in the same process, so
//!   no run starts on one: a run that would end inside a dissolve runs on through it, a stolen tail
//!   is cut after it, and a run that must begin inside one (a re-queued frame) leads in from the
//!   frame the dissolve rises through.
//! - **Held shots** go to one GPU class: machines whose GPUs draw differently would make a still
//!   picture jump. A hold goes to the class that would render it soonest — its machines' pace on
//!   the frames nearest the hold, over how many of them there are — and only while no class has a
//!   pace there yet to the first that takes a frame of it. The owner keeps it while a machine of
//!   its class is there, unless another class would finish it in half the time or less, counting
//!   the frames the owner already rendered, which are then rendered again (`Command::Redo`) so the
//!   still comes from one class; a hold moves once. A machine with nothing left to do whose class
//!   has no pace near a hold that will keep its owner busy renders one frame of it to measure it (a
//!   probe; kept if the hold moves to its class, else rendered again by the owner). ⚠The first-come rule alone gave the optics
//!   showcase's closing still (121 frames, 44 s each on an RTX 3070) to the slowest card while the
//!   RX 6800 XT did those frames in 9 s: the other three cards stood idle for its last 92 minutes
//!   (the user's four-card test, 2026-12-15).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

pub type ClientId = u32;
pub type RunId = u64;

/// How many of a class's frames beside a held shot its pace there is judged by.
const PACE_NEAR: usize = 8;

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

pub use crate::proto::CancelReason;

#[derive(Clone, Debug)]
pub struct Config {
    pub frames: u64,
    /// Frames in a client's first runs, before its pace is known.
    pub first_run: u64,
    /// Work a later run aims at, at the client's measured pace.
    pub run_target: Duration,
    pub min_run: u64,
    pub max_run: u64,
    pub runs_per_client: usize,
    pub heartbeat_timeout: Duration,
    pub stall_floor: Duration,
    pub stall_factor: f64,
    /// Optional hard deadline per frame.
    pub deadline: Option<Duration>,
    pub strikes_to_remove: u32,
    /// A frame that fails (or misses the deadline) on this many different clients is given up.
    pub max_failures_per_frame: u32,
    /// Two device losses or crashes within this window park a client as unstable.
    pub crash_window: Duration,
    /// Frames a run may not START at (mid-dissolve frames); shorter than `frames` = none beyond.
    pub no_start: Vec<bool>,
    /// Held shots, as frame ranges `[first, end)`, kept to one GPU class.
    pub holds: Vec<(u64, u64)>,
    /// A held shot moves to another GPU class when that class would finish it (its frames still to
    /// do, and the owner's to do again) in this fraction of the owner's time or less…
    pub hold_move_ratio: f64,
    /// …and saving at least this much.
    pub hold_move_saving: Duration,
    /// A run's unrendered tail is stolen only when at least this many frames would remain after the
    /// frame being rendered.
    pub steal_min: u64,
    /// Hand the job out by PRIORITY, one number a frame (empty: in order, from the first frame): each
    /// new run starts at the free frame first in priority (the later on a tie) and grows over the
    /// free frames beside it, always toward the higher of its two neighbors. A zoom video's strips
    /// give their index (the deepest — the slowest — first, so the cheap shallow ones fill the end
    /// and no machine is left on a long strip while the others wait); a tour rendered deepest first
    /// gives each frame's depth, so a run is a stretch of one dive around its deepest frames still
    /// free. A run is still rendered in ascending order, so stealing its second half works as for
    /// any run, and as in order no run starts on a dissolve frame or ends where the next would have to.
    pub priority: Vec<f64>,
}

impl Config {
    /// The design's defaults for a job of `frames` frames.
    pub fn new(frames: u64) -> Self {
        Self {
            frames,
            first_run: 8,
            run_target: Duration::from_secs(240),
            min_run: 2,
            max_run: 64,
            runs_per_client: 2,
            heartbeat_timeout: Duration::from_secs(10),
            stall_floor: Duration::from_secs(300),
            stall_factor: 8.0,
            deadline: None,
            strikes_to_remove: 2,
            max_failures_per_frame: 2,
            crash_window: Duration::from_secs(600),
            no_start: Vec::new(),
            holds: Vec::new(),
            hold_move_ratio: 0.5,
            hold_move_saving: Duration::from_secs(120),
            steal_min: 4,
            priority: Vec::new(),
        }
    }
}

/// How a run stopped early, as the scheduler needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbortKind {
    /// The client's user canceled or paused.
    UserPaused,
    /// We canceled it.
    Canceled,
    /// The render process lost its GPU or crashed.
    Crashed,
    /// The job asks more than the client's policy allows.
    Policy(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaveKind {
    /// No heartbeat for the timeout (set by the scheduler itself on a tick, or by the network).
    Unreachable,
    /// The client closed the connection or said goodbye.
    Left,
}

#[derive(Clone, Debug)]
pub enum Event {
    Joined { client: ClientId, name: String },
    Left { client: ClientId, why: LeaveKind },
    Heartbeat { client: ClientId, paused: bool, frame: Option<u64>, frame_ms: Option<u64> },
    /// The client's render process for `run` said its reference build had advanced, `ago` before
    /// now (a heartbeat's `reference_work_ms`). Counts as the run's progress for the stall rule.
    ReferenceWork { client: ClientId, run: RunId, ago: Duration },
    /// A frame arrived and passed verification; the app holds it as `<frame>.part` until told.
    FrameVerified { client: ClientId, run: RunId, index: u64, render_ms: u64 },
    /// A frame arrived and FAILED verification (the app quarantined it).
    FrameBad { client: ClientId, run: RunId, index: u64, why: String },
    /// The client reported it could not produce a frame.
    FrameFailed { client: ClientId, run: RunId, index: u64, why: String },
    RunAborted { client: ClientId, run: RunId, why: AbortKind },
    /// Stop handing out work (in-flight runs finish).
    Pause,
    Resume,
    /// Cancel everything; the job ends with what it has.
    Stop,
    /// The output folder is (or is no longer) too full to take more frames.
    StorageLow(bool),
    /// The user re-admits a removed machine, by name.
    Readmit { name: String },
    /// The user removes a client.
    RemoveByUser { client: ClientId },
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Assign { client: ClientId, run: RunId, start: u64, end: u64 },
    Cancel { client: ClientId, run: Option<RunId>, reason: CancelReason },
    /// Rename the verified `<frame>.part` into place: it is this frame's first copy.
    Accept { index: u64 },
    /// Delete it: the frame was already done.
    Discard { index: u64 },
    /// A finished frame is to be rendered again: its held shot moved to another GPU class, and the
    /// still must come from one. Its next accepted copy replaces the one on disk.
    Redo { index: u64 },
    /// Close this client's connection, telling it why; for a removal, write a diagnostics bundle.
    Remove { client: ClientId, reason: String, strikes: u32 },
    /// Close this client's connection: it was declared unreachable. If it is in fact alive it
    /// reconnects, and starts clean as a new connection.
    Drop { client: ClientId, reason: String },
    /// Stop the run at frame `from`: the frames from there on went to another client (stealing).
    /// The client finishes the frames before it and then ends the run.
    Trim { client: ClientId, run: RunId, from: u64 },
    /// A line for the event log and the panel.
    Note(String),
    /// Every frame is done or given up.
    Done { failed: Vec<u64> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FrameState {
    Pending,
    Assigned { client: ClientId, run: RunId },
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientState {
    Active,
    /// Paused by its own user; resumes when its heartbeat says so.
    Paused,
    /// Two crashes within the crash window: no work until it reconnects.
    Unstable,
    /// The job asks more than its policy allows.
    PolicyRefused,
    Removed,
    Gone,
}

struct Client {
    name: String,
    state: ClientState,
    runs: VecDeque<RunId>,
    /// When the front run became current (its stall clock).
    front_since: Instant,
    last_heartbeat: Instant,
    cursor: Option<u64>,
    ewma_ms: Option<f64>,
    frames_done: u64,
    crashes: VecDeque<Instant>,
    /// Its GPU class (machines whose probe renders are pixel-identical share one); `None` unknown.
    class: Option<String>,
    /// The frame its heartbeat says it is rendering.
    at_frame: Option<u64>,
}

struct Run {
    client: ClientId,
    /// The first frame the run owns. The client is told to start at `lead` ≤ `start`: frames
    /// rendered only so a dissolve at `start` has the frame it blends with.
    start: u64,
    lead: u64,
    end: u64,
    /// When it last finished a frame (or was assigned).
    last_progress: Instant,
    /// When its render process last said its reference build had advanced.
    last_reference_work: Option<Instant>,
}

/// What the panel and `status.toml` show.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientView {
    pub id: ClientId,
    pub name: String,
    pub state: ClientState,
    pub runs: Vec<(RunId, u64, u64)>,
    pub frames_done: u64,
    pub strikes: u32,
    pub ewma_ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub frames: u64,
    pub pending: u64,
    pub assigned: u64,
    pub done: u64,
    pub failed: u64,
    pub paused: bool,
    pub storage_low: bool,
    pub finished: bool,
    pub clients: Vec<ClientView>,
}

pub struct Scheduler {
    cfg: Config,
    frames: Vec<FrameState>,
    /// Per frame: machine names it is not to go to again, and its failure count.
    excluded: HashMap<u64, Vec<String>>,
    failures: HashMap<u64, u32>,
    clients: HashMap<ClientId, Client>,
    runs: HashMap<RunId, Run>,
    next_run: RunId,
    strikes: HashMap<String, u32>,
    removed: HashSet<String>,
    paused: bool,
    stopped: bool,
    storage_low: bool,
    finished: bool,
    frame_ms: Vec<u64>,
    /// Which GPU class holds each held shot (by index into `cfg.holds`).
    hold_owner: HashMap<usize, String>,
    /// Per held shot nobody holds yet: the class it is kept for (the soonest to finish it, by the
    /// pace measured near it), refreshed before work is handed out; `None` while no class has a pace there.
    hold_pref: Vec<Option<String>>,
    /// Held shots that have moved to another class, and the class they moved from (a hold moves once;
    /// copies of its frames still arriving from the class it left are discarded).
    hold_moved: HashMap<usize, String>,
    /// Per frame, the GPU class (an index into `class_names`) and render time of its accepted copy.
    done_by: Vec<Option<(usize, u64)>>,
    class_names: Vec<String>,
    /// Held shots each class has measured with one frame (a probe; once per shot and class), and
    /// the probe frames not yet judged: kept when the shot moves to the class that rendered one,
    /// else rendered again by the owner.
    probed: HashSet<(usize, String)>,
    probe_frames: HashMap<u64, usize>,
    /// Classes given before their client joined.
    early_class: HashMap<ClientId, Option<String>>,
    /// The time of the event being processed.
    now: Instant,
}

impl Scheduler {
    /// A job of `cfg.frames` frames, of which `done` are already on disk (a resume).
    pub fn new(cfg: Config, done: &[u64]) -> Self {
        let mut frames = vec![FrameState::Pending; cfg.frames as usize];
        for &d in done {
            if let Some(f) = frames.get_mut(d as usize) {
                *f = FrameState::Done;
            }
        }
        let (n, holds) = (cfg.frames as usize, cfg.holds.len());
        Self {
            cfg,
            frames,
            excluded: HashMap::new(),
            failures: HashMap::new(),
            clients: HashMap::new(),
            runs: HashMap::new(),
            next_run: 1,
            strikes: HashMap::new(),
            removed: HashSet::new(),
            paused: false,
            stopped: false,
            storage_low: false,
            finished: false,
            frame_ms: Vec::new(),
            hold_owner: HashMap::new(),
            hold_pref: vec![None; holds],
            hold_moved: HashMap::new(),
            done_by: vec![None; n],
            class_names: Vec::new(),
            probed: HashSet::new(),
            probe_frames: HashMap::new(),
            early_class: HashMap::new(),
            now: Instant::now(),
        }
    }

    /// Tell the scheduler a client's GPU class — before `Joined` (it is kept until then), so the
    /// client's first run already counts toward the held shots it touches.
    pub fn set_class(&mut self, client: ClientId, class: Option<String>) {
        match self.clients.get_mut(&client) {
            Some(c) => c.class = class,
            None => {
                self.early_class.insert(client, class);
            }
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// The client a frame is assigned to, if any.
    pub fn owner(&self, index: u64) -> Option<ClientId> {
        match self.frames.get(index as usize) {
            Some(FrameState::Assigned { client, .. }) => Some(*client),
            _ => None,
        }
    }

    /// Feed one event; get what to do.
    pub fn step(&mut self, now: Instant, ev: Event) -> Vec<Command> {
        self.now = now;
        let mut out = Vec::new();
        match ev {
            Event::Joined { client, name } => {
                if self.removed.contains(&name) {
                    out.push(Command::Remove {
                        client,
                        reason: format!("\"{name}\" was removed from this farm earlier; it rejoins only when re-admitted at the controller"),
                        strikes: self.strikes.get(&name).copied().unwrap_or(0),
                    });
                } else {
                    out.push(Command::Note(format!("{name} joined")));
                    self.clients.insert(
                        client,
                        Client {
                            name,
                            state: ClientState::Active,
                            runs: VecDeque::new(),
                            front_since: now,
                            last_heartbeat: now,
                            cursor: None,
                            ewma_ms: None,
                            frames_done: 0,
                            crashes: VecDeque::new(),
                            class: self.early_class.remove(&client).flatten(),
                            at_frame: None,
                        },
                    );
                }
            }
            Event::Left { client, why } => {
                if let Some(c) = self.clients.get(&client) {
                    let name = c.name.clone();
                    let n = self.drop_runs(client);
                    if let Some(c) = self.clients.get_mut(&client) {
                        c.state = ClientState::Gone;
                    }
                    let what = match why {
                        LeaveKind::Unreachable => "is unreachable",
                        LeaveKind::Left => "left",
                    };
                    out.push(Command::Note(format!("{name} {what}; {n} unfinished frame(s) back in the queue")));
                }
            }
            Event::Heartbeat { client, paused, frame, frame_ms } => {
                // A connection the scheduler has written off (removed, gone) cannot come back to
                // life by talking: it is dropped, and returns as a new connection. A PARKED one
                // (unstable, refused this job) is still connected, and its heartbeats count —
                // ignored, a parked client given work again looked silent and was dropped at once.
                if let Some(c) = self.clients.get_mut(&client).filter(|c| !matches!(c.state, ClientState::Removed | ClientState::Gone)) {
                    c.last_heartbeat = now;
                    if frame.is_some() {
                        c.at_frame = frame;
                    }
                    if c.state == ClientState::Paused && !paused {
                        c.state = ClientState::Active;
                        out.push(Command::Note(format!("{} resumed", c.name)));
                    }
                    if let (Some(limit), Some(f), Some(ms)) = (self.cfg.deadline, frame, frame_ms) {
                        if ms as u128 > limit.as_millis() {
                            if let Some(&run) = c.runs.front() {
                                let name = c.name.clone();
                                out.push(Command::Cancel { client, run: Some(run), reason: CancelReason::Deadline });
                                self.fail_frame(f, &name, &mut out, "missed the hard deadline");
                                let n = self.drop_run(run);
                                out.push(Command::Note(format!("{name}: frame {f} passed the {}s deadline; run canceled, {n} frame(s) re-queued", limit.as_secs())));
                            }
                        }
                    }
                }
            }
            Event::ReferenceWork { client, run, ago } => {
                // Only the run's own client, still on the job, speaks for it.
                let live = self.clients.get(&client).is_some_and(|c| !matches!(c.state, ClientState::Removed | ClientState::Gone));
                if let (true, Some(r), Some(at)) = (live, self.runs.get_mut(&run).filter(|r| r.client == client), now.checked_sub(ago)) {
                    r.last_reference_work = Some(r.last_reference_work.map_or(at, |t| t.max(at)));
                }
            }
            Event::FrameVerified { client, run, index, render_ms } => {
                let Some(state) = self.frames.get(index as usize).cloned() else {
                    out.push(Command::Discard { index });
                    return out;
                };
                if state == FrameState::Done {
                    out.push(Command::Discard { index });
                    // A lead-in frame (rendered for a dissolve to blend with) is expected twice.
                    if !self.runs.get(&run).is_some_and(|r| (r.lead..r.start).contains(&index)) {
                        out.push(Command::Note(format!("frame {index}: a late copy arrived and was discarded")));
                    }
                } else if self.sent_by_class_moved_off(index, client, run) {
                    // Its held shot moved to a faster class while this copy was on its way: the still
                    // must come from one class, so the new owner renders it.
                    out.push(Command::Discard { index });
                    out.push(Command::Note(format!("frame {index}: a copy from the class its held shot moved away from was discarded")));
                } else {
                    self.frames[index as usize] = FrameState::Done;
                    out.push(Command::Accept { index });
                    self.frame_ms.push(render_ms);
                    let class = self.clients.get(&client).and_then(|c| c.class.clone());
                    self.done_by[index as usize] = class.map(|k| (self.class_index(&k), render_ms));
                    if let Some(r) = self.runs.get_mut(&run) {
                        r.last_progress = now;
                    }
                    if let Some(c) = self.clients.get_mut(&client) {
                        c.frames_done += 1;
                        let ms = render_ms as f64;
                        c.ewma_ms = Some(c.ewma_ms.map_or(ms, |e| 0.7 * e + 0.3 * ms));
                    }
                    self.retire_finished_runs(now);
                }
            }
            Event::FrameBad { client, run, index, why } => {
                let name = self.clients.get(&client).map(|c| c.name.clone()).unwrap_or_default();
                if self.frames.get(index as usize) == Some(&FrameState::Assigned { client, run }) {
                    self.frames[index as usize] = FrameState::Pending;
                }
                self.excluded.entry(index).or_default().push(name.clone());
                let s = self.strikes.entry(name.clone()).or_insert(0);
                *s += 1;
                let strikes = *s;
                out.push(Command::Note(format!("{name}: frame {index} failed verification ({why}) — strike {strikes}")));
                if strikes >= self.cfg.strikes_to_remove {
                    self.remove(client, &mut out, format!("{strikes} frames failed verification"));
                }
            }
            Event::FrameFailed { client, run, index, why } => {
                let name = self.clients.get(&client).map(|c| c.name.clone()).unwrap_or_default();
                if self.frames.get(index as usize) == Some(&FrameState::Assigned { client, run }) {
                    self.frames[index as usize] = FrameState::Pending;
                }
                self.fail_frame(index, &name, &mut out, &why);
            }
            Event::RunAborted { client, run, why } => {
                let n = self.drop_run(run);
                let mut parked: Option<CancelReason> = None;
                if let Some(c) = self.clients.get_mut(&client).filter(|c| matches!(c.state, ClientState::Active | ClientState::Paused)) {
                    let name = c.name.clone();
                    match why {
                        AbortKind::UserPaused => {
                            c.state = ClientState::Paused;
                            parked = Some(CancelReason::Paused);
                            out.push(Command::Note(format!("{name} was paused by its user; {n} frame(s) re-queued")));
                        }
                        AbortKind::Canceled => {}
                        AbortKind::Crashed => {
                            c.crashes.push_back(now);
                            while c.crashes.front().is_some_and(|&t| now.duration_since(t) > self.cfg.crash_window) {
                                c.crashes.pop_front();
                            }
                            if c.crashes.len() >= 2 {
                                c.state = ClientState::Unstable;
                                parked = Some(CancelReason::Reassigned);
                                out.push(Command::Note(format!("{name}: two render crashes within {} min — parked as unstable", self.cfg.crash_window.as_secs() / 60)));
                            } else {
                                out.push(Command::Note(format!("{name}: render process crashed; {n} frame(s) re-queued")));
                            }
                        }
                        AbortKind::Policy(what) => {
                            c.state = ClientState::PolicyRefused;
                            parked = Some(CancelReason::Reassigned);
                            out.push(Command::Note(format!("{name} refused the job: {what}")));
                        }
                    }
                }
                // ⚠A client that stops taking work gives back EVERY run it holds, not just the one
                // that ended — its prefetched next run would otherwise sit assigned forever (the stall
                // rule watches only active clients), and the job would never finish.
                if let Some(reason) = parked {
                    if self.clients.get(&client).is_some_and(|c| !c.runs.is_empty()) {
                        out.push(Command::Cancel { client, run: None, reason });
                        self.drop_runs(client);
                    }
                }
            }
            Event::Pause => {
                self.paused = true;
                out.push(Command::Note("job paused: no new work is handed out".into()));
            }
            Event::Resume => {
                self.paused = false;
                out.push(Command::Note("job resumed".into()));
            }
            Event::Stop => {
                self.stopped = true;
                let ids: Vec<ClientId> = self.clients.keys().copied().collect();
                for id in ids {
                    if self.clients.get(&id).is_some_and(|c| !c.runs.is_empty()) {
                        out.push(Command::Cancel { client: id, run: None, reason: CancelReason::Stopped });
                        self.drop_runs(id);
                    }
                }
                out.push(Command::Note("job stopped".into()));
            }
            Event::StorageLow(low) => {
                if low != self.storage_low {
                    self.storage_low = low;
                    out.push(Command::Note(if low {
                        "waiting for space: the output folder is nearly full, no new work is handed out".into()
                    } else {
                        "space available again: handing out work".into()
                    }));
                }
            }
            Event::Readmit { name } => {
                if self.removed.remove(&name) {
                    self.strikes.remove(&name);
                    out.push(Command::Note(format!("{name} re-admitted")));
                }
            }
            Event::RemoveByUser { client } => self.remove(client, &mut out, "removed by the controller's user".into()),
            Event::Tick => self.tick(now, &mut out),
        }
        if !self.finished {
            self.assign(now, &mut out);
            self.check_done(&mut out);
        }
        out
    }

    fn tick(&mut self, now: Instant, out: &mut Vec<Command>) {
        // A client parked as unstable gets work again once a crash window has passed without a
        // crash: parked for good, the only machine of a farm left the job waiting forever.
        let window = self.cfg.crash_window;
        for c in self.clients.values_mut().filter(|c| c.state == ClientState::Unstable) {
            while c.crashes.front().is_some_and(|&t| now.duration_since(t) > window) {
                c.crashes.pop_front();
            }
            if c.crashes.len() < 2 {
                c.state = ClientState::Active;
                out.push(Command::Note(format!("{}: no render crash for {} min — given work again", c.name, window.as_secs() / 60)));
            }
        }
        // Unreachable clients.
        let lost: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|(_, c)| matches!(c.state, ClientState::Active | ClientState::Paused) && now.duration_since(c.last_heartbeat) > self.cfg.heartbeat_timeout)
            .map(|(&id, _)| id)
            .collect();
        for id in lost {
            out.extend(self.step_inner_left(id));
        }
        // Stalled runs: only a client's FRONT run is rendering.
        let stall = self.stall_timeout();
        let stalled: Vec<(ClientId, RunId)> = self
            .clients
            .iter()
            .filter(|(_, c)| c.state == ClientState::Active)
            .filter_map(|(&id, c)| {
                let run = *c.runs.front()?;
                let r = self.runs.get(&run)?;
                let since = r.last_progress.max(c.front_since).max(r.last_reference_work.unwrap_or(r.last_progress));
                (now.duration_since(since) > stall).then_some((id, run))
            })
            .collect();
        for (id, run) in stalled {
            let name = self.clients[&id].name.clone();
            let n = self.drop_run(run);
            out.push(Command::Cancel { client: id, run: Some(run), reason: CancelReason::Stalled });
            out.push(Command::Note(format!("{name}: no frame finished in {}s — run canceled, {n} frame(s) re-queued", stall.as_secs())));
        }
    }

    fn step_inner_left(&mut self, id: ClientId) -> Vec<Command> {
        let name = self.clients.get(&id).map(|c| c.name.clone()).unwrap_or_default();
        let n = self.drop_runs(id);
        if let Some(c) = self.clients.get_mut(&id) {
            c.state = ClientState::Gone;
        }
        let secs = self.cfg.heartbeat_timeout.as_secs();
        vec![
            Command::Drop { client: id, reason: format!("no heartbeat for {secs}s") },
            Command::Note(format!("{name} is unreachable (no heartbeat for {secs}s); {n} unfinished frame(s) back in the queue")),
        ]
    }

    /// The stall timeout now: `max(floor, factor × median frame time seen on this job)`.
    pub fn stall_timeout(&self) -> Duration {
        if self.frame_ms.is_empty() {
            return self.cfg.stall_floor;
        }
        let mut v = self.frame_ms.clone();
        let mid = v.len() / 2;
        let (_, m, _) = v.select_nth_unstable(mid);
        self.cfg.stall_floor.max(Duration::from_millis((*m as f64 * self.cfg.stall_factor) as u64))
    }

    fn fail_frame(&mut self, index: u64, name: &str, out: &mut Vec<Command>, why: &str) {
        self.excluded.entry(index).or_default().push(name.to_string());
        let f = self.failures.entry(index).or_insert(0);
        *f += 1;
        if *f >= self.cfg.max_failures_per_frame {
            if let Some(s) = self.frames.get_mut(index as usize) {
                if *s != FrameState::Done {
                    *s = FrameState::Failed;
                }
            }
            out.push(Command::Note(format!("frame {index} failed on {f} machines ({why}) — given up; --resume renders it later", f = *f)));
        } else {
            out.push(Command::Note(format!("{name}: frame {index} failed ({why}) — re-queued for another machine")));
        }
    }

    fn remove(&mut self, client: ClientId, out: &mut Vec<Command>, reason: String) {
        let Some(c) = self.clients.get(&client) else { return };
        let name = c.name.clone();
        if !c.runs.is_empty() {
            out.push(Command::Cancel { client, run: None, reason: CancelReason::Removed });
        }
        let n = self.drop_runs(client);
        if let Some(c) = self.clients.get_mut(&client) {
            c.state = ClientState::Removed;
        }
        self.removed.insert(name.clone());
        let strikes = self.strikes.get(&name).copied().unwrap_or(0);
        out.push(Command::Remove { client, reason: reason.clone(), strikes });
        out.push(Command::Note(format!("{name} removed from the farm: {reason}; {n} frame(s) re-queued")));
    }

    /// Re-queue a run's unfinished frames and forget it. Returns how many were re-queued.
    fn drop_run(&mut self, run: RunId) -> u64 {
        let Some(r) = self.runs.remove(&run) else { return 0 };
        let mut n = 0;
        for i in r.start..r.end {
            if self.frames[i as usize] == (FrameState::Assigned { client: r.client, run }) {
                self.frames[i as usize] = FrameState::Pending;
                n += 1;
            }
        }
        let now = self.now;
        if let Some(c) = self.clients.get_mut(&r.client) {
            let was_front = c.runs.front() == Some(&run);
            c.runs.retain(|&x| x != run);
            c.cursor = None;
            if was_front {
                // Its next run is current from now: its stall clock starts here.
                c.front_since = now;
            }
        }
        n
    }

    fn drop_runs(&mut self, client: ClientId) -> u64 {
        let runs: Vec<RunId> = self.clients.get(&client).map(|c| c.runs.iter().copied().collect()).unwrap_or_default();
        runs.into_iter().map(|r| self.drop_run(r)).sum()
    }

    /// A run whose frames are all done (or no longer its own) is retired; the client's next run
    /// becomes current and its stall clock starts.
    fn retire_finished_runs(&mut self, now: Instant) {
        let finished: Vec<RunId> = self
            .runs
            .iter()
            .filter(|(&id, r)| (r.start..r.end).all(|i| self.frames[i as usize] != FrameState::Assigned { client: r.client, run: id }))
            .map(|(&id, _)| id)
            .collect();
        for id in finished {
            if let Some(r) = self.runs.remove(&id) {
                if let Some(c) = self.clients.get_mut(&r.client) {
                    let was_front = c.runs.front() == Some(&id);
                    c.runs.retain(|&x| x != id);
                    if was_front {
                        c.front_since = now;
                    }
                }
            }
        }
    }

    /// May client `id` take frame `i` (whatever its state now)? Not if it sent a bad copy of it, nor
    /// if it is in a held shot kept for another GPU class — the class that holds it, or for one nobody
    /// holds yet the class that would finish it soonest — while a machine of that class is there.
    fn may_take(&self, i: u64, id: ClientId) -> bool {
        let Some(c) = self.clients.get(&id) else { return false };
        if self.excluded.get(&i).is_some_and(|v| v.iter().any(|n| *n == c.name)) {
            return false;
        }
        let Some(h) = self.hold_of(i) else {
            return true;
        };
        let Some(kept) = self
            .hold_owner
            .get(&h)
            .or(self.hold_pref.get(h).and_then(|p| p.as_ref()))
        else {
            return true;
        };
        c.class.as_deref() == Some(kept.as_str()) || self.machines_of(kept) == 0
    }

    /// The held shot frame `i` is in.
    fn hold_of(&self, i: u64) -> Option<usize> {
        self.cfg.holds.iter().position(|&(a, e)| a <= i && i < e)
    }

    /// Active machines of GPU class `class`.
    fn machines_of(&self, class: &str) -> usize {
        self.clients
            .values()
            .filter(|c| c.state == ClientState::Active && c.class.as_deref() == Some(class))
            .count()
    }

    /// Their names, for a note.
    fn names_of(&self, class: &str) -> String {
        let mut v: Vec<&str> = self
            .clients
            .values()
            .filter(|c| c.class.as_deref() == Some(class) && c.state == ClientState::Active)
            .map(|c| c.name.as_str())
            .collect();
        v.sort_unstable();
        if v.is_empty() {
            "a machine that left".into()
        } else {
            v.join(" and ")
        }
    }

    fn class_index(&mut self, class: &str) -> usize {
        match self.class_names.iter().position(|k| k == class) {
            Some(k) => k,
            None => {
                self.class_names.push(class.to_string());
                self.class_names.len() - 1
            }
        }
    }

    /// Class `class`'s pace (ms a frame) on the frames of `[a, e)` it rendered: their median.
    fn pace_in(&self, a: u64, e: u64, class: &str) -> Option<f64> {
        let k = self.class_names.iter().position(|n| n == class)?;
        median(
            (a..e)
                .filter_map(|i| {
                    self.done_by[i as usize]
                        .filter(|d| d.0 == k)
                        .map(|d| d.1 as f64)
                })
                .collect(),
        )
    }

    /// Class `class`'s pace beside `[a, e)`: the median of its [`PACE_NEAR`] frames nearest the
    /// shot (outside it, within the shot's length or 60 frames of it, whichever is more). A tour's
    /// frames are continuous, so the frames leading into a held shot cost what its own do — near it:
    /// ⛔farther out a dive's frames are shallower and cheaper, and the RX 6800 XT is the slowest of
    /// the four cards on shallow frames and the fastest on deep ones, so a far frame can rank the
    /// classes backward. A class with nothing near has no pace here (`probe_hold` measures it).
    fn pace_near(&self, a: u64, e: u64, class: &str) -> Option<f64> {
        let k = self.class_names.iter().position(|n| n == class)?;
        let reach = (e - a).max(60);
        let mut v = Vec::new();
        for d in 0..reach {
            for i in [
                a.checked_sub(d + 1),
                Some(e + d).filter(|&i| i < self.cfg.frames),
            ]
            .into_iter()
            .flatten()
            {
                if let Some((kk, ms)) = self.done_by[i as usize] {
                    if kk == k {
                        v.push(ms as f64);
                    }
                }
            }
            if v.len() >= PACE_NEAR {
                break;
            }
        }
        median(v)
    }

    /// The classes there now, each with the time it would take on held shot `[a, e)` to render
    /// `frames` of it (ms, over its machines): by its pace inside the shot, else beside it — scaled,
    /// when `scale` gives a class's pace inside and beside, by how the shot's frames compare with
    /// the frames beside them on that class.
    fn hold_times(
        &self,
        a: u64,
        e: u64,
        frames: u64,
        scale: Option<(f64, f64)>,
    ) -> Vec<(String, f64)> {
        let mut classes: Vec<String> = self
            .clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .filter_map(|c| c.class.clone())
            .collect();
        classes.sort_unstable();
        classes.dedup();
        classes
            .into_iter()
            .filter_map(|k| {
                let pace = self.pace_in(a, e, &k).or_else(|| {
                    let near = self.pace_near(a, e, &k)?;
                    Some(scale.map_or(near, |(inside, beside)| near * inside / beside))
                })?;
                let n = self.machines_of(&k) as f64;
                Some((k, frames as f64 * pace / n))
            })
            .collect()
    }

    /// Before work is handed out: each held shot nobody holds yet is kept for the class that would
    /// finish it soonest; each one held is moved when another class would finish it much sooner.
    fn refresh_holds(&mut self, out: &mut Vec<Command>) {
        for h in 0..self.cfg.holds.len() {
            let (a, e) = self.cfg.holds[h];
            match self.hold_owner.get(&h).cloned() {
                None => {
                    let best = self
                        .hold_times(a, e, e - a, None)
                        .into_iter()
                        .min_by(|x, y| x.1.total_cmp(&y.1).then_with(|| x.0.cmp(&y.0)));
                    self.hold_pref[h] = best.map(|b| b.0);
                }
                Some(owner) if !self.hold_moved.contains_key(&h) => {
                    self.consider_moving(h, a, e, owner, out)
                }
                Some(_) => {}
            }
            // Probe frames that came back: one from the class the shot is with now stays; any other
            // is rendered again by it, so the still comes from one class.
            let judged: Vec<u64> = self
                .probe_frames
                .iter()
                .filter(|&(&i, &ph)| ph == h && self.frames[i as usize] == FrameState::Done)
                .map(|(&i, _)| i)
                .collect();
            let owner_k = self
                .hold_owner
                .get(&h)
                .and_then(|o| self.class_names.iter().position(|n| n == o));
            for i in judged {
                self.probe_frames.remove(&i);
                if self.done_by[i as usize].map(|d| d.0) != owner_k {
                    self.frames[i as usize] = FrameState::Pending;
                    self.done_by[i as usize] = None;
                    out.push(Command::Redo { index: i });
                }
            }
        }
    }

    /// Move held shot `h` = `[a, e)` from class `owner` to the class that would finish it in
    /// `hold_move_ratio` of the owner's time or less (saving at least `hold_move_saving`), counting
    /// the frames the owner rendered, which it renders again: the still comes from one class.
    fn consider_moving(&mut self, h: usize, a: u64, e: u64, owner: String, out: &mut Vec<Command>) {
        let n_owner = self.machines_of(&owner);
        let left = (a..e)
            .filter(|&i| self.frames[i as usize] != FrameState::Done)
            .count() as u64;
        if n_owner == 0 || left == 0 {
            return;
        }
        let (inside, beside) = (self.pace_in(a, e, &owner), self.pace_near(a, e, &owner));
        let Some(pace) = inside.or(beside) else {
            return;
        };
        let t_owner = left as f64 * pace / n_owner as f64;
        let scale = inside.zip(beside);
        let mut best: Option<(String, f64, u64)> = None;
        for (k, per_frame) in self.hold_times(a, e, 1, scale) {
            if k == owner {
                continue;
            }
            // Its own frames in the shot stay; every other finished one it renders again.
            let kk = self.class_names.iter().position(|n| *n == k);
            let again = (a..e)
                .filter(|&i| {
                    self.frames[i as usize] == FrameState::Done
                        && self.done_by[i as usize].map(|d| d.0) != kk
                })
                .count() as u64;
            let t = (left + again) as f64 * per_frame;
            if best.as_ref().is_none_or(|b| t < b.1) {
                best = Some((k, t, again));
            }
        }
        let Some((to, t_to, again)) = best else {
            return;
        };
        if t_to > self.cfg.hold_move_ratio * t_owner
            || t_owner - t_to < self.cfg.hold_move_saving.as_millis() as f64
        {
            return;
        }
        // The owner's runs in the shot: one that starts before it is cut at its first frame (unless
        // that is mid-dissolve), any other is canceled; their frames go back to the queue.
        let mut runs: Vec<(RunId, ClientId, u64, u64)> = self
            .runs
            .iter()
            .filter(|(_, r)| {
                r.start < e
                    && a < r.end
                    && self
                        .clients
                        .get(&r.client)
                        .is_some_and(|c| c.class.as_deref() == Some(owner.as_str()))
            })
            .map(|(&run, r)| (run, r.client, r.start, r.end))
            .collect();
        runs.sort_unstable();
        for (run, client, start, end) in runs {
            if start < a && !self.no_start(a) {
                for i in a..end {
                    if self.frames[i as usize] == (FrameState::Assigned { client, run }) {
                        self.frames[i as usize] = FrameState::Pending;
                    }
                }
                if let Some(r) = self.runs.get_mut(&run) {
                    r.end = a;
                }
                out.push(Command::Trim {
                    client,
                    run,
                    from: a,
                });
            } else {
                out.push(Command::Cancel {
                    client,
                    run: Some(run),
                    reason: CancelReason::Reassigned,
                });
                self.drop_run(run);
            }
        }
        let to_k = self.class_names.iter().position(|n| *n == to);
        for i in a..e {
            if self.frames[i as usize] == FrameState::Done
                && self.done_by[i as usize].map(|d| d.0) != to_k
            {
                self.frames[i as usize] = FrameState::Pending;
                self.done_by[i as usize] = None;
                out.push(Command::Redo { index: i });
            }
        }
        out.push(Command::Note(format!(
            "held shot (frames {a}-{}) moved from {} to {}: about {:.0} min there against {:.0} min left where it was{}",
            e - 1,
            self.names_of(&owner),
            self.names_of(&to),
            t_to / 60_000.0,
            t_owner / 60_000.0,
            if again > 0 { format!("; {again} frame(s) already rendered are rendered again, so the still comes from one GPU class") } else { String::new() }
        )));
        self.hold_owner.insert(h, to);
        self.hold_moved.insert(h, owner);
    }

    /// Whether a copy of frame `index` from `client`'s run `run` comes from the class its held shot
    /// moved away from (and the frame is not this run's own again: with the new class gone, the old
    /// one may take the shot back).
    fn sent_by_class_moved_off(&self, index: u64, client: ClientId, run: RunId) -> bool {
        let Some(h) = self.hold_of(index) else {
            return false;
        };
        let Some(from) = self.hold_moved.get(&h) else {
            return false;
        };
        self.clients
            .get(&client)
            .is_some_and(|c| c.class.as_deref() == Some(from.as_str()))
            && self.frames[index as usize] != (FrameState::Assigned { client, run })
    }

    fn assignable(&self, i: u64, id: ClientId) -> bool {
        self.frames.get(i as usize) == Some(&FrameState::Pending) && self.may_take(i, id)
    }

    fn no_start(&self, i: u64) -> bool {
        self.cfg.no_start.get(i as usize).copied().unwrap_or(false)
    }

    fn assign(&mut self, now: Instant, out: &mut Vec<Command>) {
        if self.paused || self.stopped || self.storage_low {
            return;
        }
        self.refresh_holds(out);
        let mut ids: Vec<ClientId> = self.clients.iter().filter(|(_, c)| c.state == ClientState::Active).map(|(&id, _)| id).collect();
        ids.sort_unstable();
        loop {
            let mut progressed = false;
            for &id in &ids {
                if self.clients[&id].runs.len() < self.cfg.runs_per_client
                    && (self.probe_hold(id, now, out)
                        || self.assign_one(id, ids.len(), now, out, None))
                {
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        // Stealing: a client with nothing to do and nothing it may take — it starts where it stole.
        for &id in &ids {
            if self.clients[&id].runs.is_empty() {
                if let Some(at) = self.steal_for(id, out) {
                    self.assign_one(id, ids.len(), now, out, Some(at));
                }
            }
        }
    }

    /// Client `id` is due its next run: if its class has no pace on or beside a held shot another
    /// class holds and will be busy with a while yet, that run is one frame of the shot, to measure
    /// it — the move rule (`consider_moving`) then judges with that frame's time, early, while the
    /// owner has rendered little that a move would render again. ⭐The case it is for: the optics
    /// showcase's still, where three cards stood idle beside the slowest one. (Simulated at full
    /// scale, a probe only once a card was idle moved the still after the slow card had rendered 46
    /// of its frames.)
    fn probe_hold(&mut self, id: ClientId, now: Instant, out: &mut Vec<Command>) -> bool {
        let Some(class) = self.clients[&id].class.clone() else {
            return false;
        };
        for h in 0..self.cfg.holds.len() {
            let (a, e) = self.cfg.holds[h];
            let Some(owner) = self.hold_owner.get(&h).cloned() else {
                continue;
            };
            let n_owner = self.machines_of(&owner);
            if owner == class
                || n_owner == 0
                || self.hold_moved.contains_key(&h)
                || self.probed.contains(&(h, class.clone()))
            {
                continue;
            }
            if self.pace_in(a, e, &class).is_some() || self.pace_near(a, e, &class).is_some() {
                continue; // known: the move rule judges with it already
            }
            let left = (a..e)
                .filter(|&i| self.frames[i as usize] != FrameState::Done)
                .count() as u64;
            let Some(pace) = self
                .pace_in(a, e, &owner)
                .or_else(|| self.pace_near(a, e, &owner))
            else {
                continue;
            };
            let t_owner = left as f64 * pace / n_owner as f64;
            if t_owner < 2.0 * self.cfg.hold_move_saving.as_millis() as f64 {
                continue;
            }
            // The shot's last free frame (its owner works up from the first), not mid-dissolve.
            let Some(i) = (a..e)
                .rev()
                .find(|&i| self.frames[i as usize] == FrameState::Pending && !self.no_start(i))
            else {
                continue;
            };
            self.probed.insert((h, class.clone()));
            self.probe_frames.insert(i, h);
            let name = self.clients[&id].name.clone();
            out.push(Command::Note(format!(
                "{name} renders frame {i} of the held shot (frames {a}-{}) to measure it: {} would take about {:.0} min more",
                e - 1,
                self.names_of(&owner),
                t_owner / 60_000.0
            )));
            return self.commit_run(id, i, i, i + 1, now, out);
        }
        false
    }

    /// Give client `id` its next run, if there is one it may take — at `at` when that is free.
    /// How many frames client `id`'s next run should cover: its first runs' length, then what its
    /// measured pace fits in the run target — smaller toward the end, so the last frames spread.
    fn run_len(&self, id: ClientId, active: usize) -> u64 {
        let pending = self.frames.iter().filter(|f| **f == FrameState::Pending).count() as u64;
        let len = match self.clients[&id].ewma_ms {
            None => self.cfg.first_run,
            Some(ms) => ((self.cfg.run_target.as_millis() as f64 / ms.max(1.0)) as u64).clamp(self.cfg.min_run, self.cfg.max_run),
        };
        len.min((pending / (2 * active.max(1) as u64)).max(1))
    }

    fn assign_one(&mut self, id: ClientId, active: usize, now: Instant, out: &mut Vec<Command>, at: Option<u64>) -> bool {
        // By priority (`Config::priority`): from the free frame first in priority, growing toward the
        // higher neighbor. A steal (`at`) still takes the run's tail it was given.
        if !self.cfg.priority.is_empty() && at.is_none() {
            let pr = |i: u64| self.cfg.priority.get(i as usize).copied().unwrap_or(f64::NEG_INFINITY);
            let Some(top) = (0..self.cfg.frames).filter(|&i| self.assignable(i, id)).max_by(|&a, &b| pr(a).total_cmp(&pr(b)).then(a.cmp(&b)))
            else {
                return false;
            };
            let len = self.run_len(id, active);
            let (mut first, mut end) = (top, top + 1);
            while end - first < len {
                let down = first > 0 && self.assignable(first - 1, id);
                let up = end < self.cfg.frames && self.assignable(end, id);
                match (down, up) {
                    (false, false) => break,
                    (true, false) => first -= 1,
                    (false, true) => end += 1,
                    (true, true) if pr(first - 1) >= pr(end) => first -= 1,
                    (true, true) => end += 1,
                }
            }
            // As in order: lead in from the frame a dissolve rises through, and never end where the
            // next run would have to start on a dissolve frame.
            let mut lead = first;
            while lead > 0 && self.no_start(lead) {
                lead -= 1;
            }
            while end < self.cfg.frames && self.no_start(end) && self.assignable(end, id) {
                end += 1;
            }
            return self.commit_run(id, first, lead, end, now, out);
        }
        let Some(first) = at.filter(|&a| self.assignable(a, id)).or_else(|| self.pick_start(id)) else { return false };
        // No run starts on a dissolve frame: lead in from the frame the dissolve rises through.
        let mut lead = first;
        while lead > 0 && self.no_start(lead) {
            lead -= 1;
        }
        let len = self.run_len(id, active);
        let mut end = first;
        while end < self.cfg.frames && end - first < len && self.assignable(end, id) {
            end += 1;
        }
        // …and never ends where the next run would have to start on a dissolve frame.
        while end < self.cfg.frames && self.no_start(end) && self.assignable(end, id) {
            end += 1;
        }
        self.commit_run(id, first, lead, end, now, out)
    }

    /// Give client `id` frames `[first, end)` as a run (rendered from `lead`), and say so.
    fn commit_run(&mut self, id: ClientId, first: u64, lead: u64, end: u64, now: Instant, out: &mut Vec<Command>) -> bool {
        if end == first {
            return false;
        }
        let run = self.next_run;
        self.next_run += 1;
        for i in first..end {
            self.frames[i as usize] = FrameState::Assigned { client: id, run };
        }
        // A held shot belongs to the class that takes a frame of it: the one it is kept for
        // (`hold_pref`, the soonest to finish it), or with no pace measured near it yet, the first.
        if let Some(class) = self.clients[&id].class.clone() {
            for (h, &(a, e)) in self.cfg.holds.iter().enumerate() {
                if a < end && first < e {
                    self.hold_owner.entry(h).or_insert_with(|| class.clone());
                }
            }
        }
        self.runs.insert(run, Run { client: id, start: first, lead, end, last_progress: now, last_reference_work: None });
        let c = self.clients.get_mut(&id).unwrap();
        if c.runs.is_empty() {
            c.front_since = now;
        }
        c.runs.push_back(run);
        c.cursor = Some(end);
        out.push(Command::Assign { client: id, run, start: lead, end });
        true
    }

    /// Free work for idle client `thief`: another client's queued run whole, else the second half
    /// of the largest run being rendered. Returns where the thief should start.
    fn steal_for(&mut self, thief: ClientId, out: &mut Vec<Command>) -> Option<u64> {
        let thief_name = self.clients[&thief].name.clone();
        let owned = |s: &Self, run: RunId, r: &Run| (r.start..r.end).filter(|&i| s.frames[i as usize] == FrameState::Assigned { client: r.client, run }).count() as u64;
        // 1. A queued run, not yet started: nothing is lost by moving it.
        let queued = self
            .clients
            .iter()
            .filter(|(&id, c)| id != thief && c.runs.len() >= 2)
            .filter_map(|(&id, c)| {
                let run = *c.runs.back()?;
                let r = self.runs.get(&run)?;
                let n = owned(self, run, r);
                (n > 0 && self.may_take(r.start, thief)).then_some((id, run, n))
            })
            .max_by_key(|&(id, run, n)| (n, std::cmp::Reverse((id, run))));
        if let Some((owner, run, n)) = queued {
            let owner_name = self.clients[&owner].name.clone();
            let at = self.runs[&run].start;
            out.push(Command::Cancel { client: owner, run: Some(run), reason: CancelReason::Reassigned });
            self.drop_run(run);
            out.push(Command::Note(format!("{owner_name}'s next run ({n} frame(s)) handed to {thief_name}, which had nothing to do")));
            return Some(at);
        }
        // 2. The tail of the largest run being rendered.
        let mut best: Option<(ClientId, RunId, u64, u64)> = None; // (owner, run, cut, frames taken)
        for (&id, c) in &self.clients {
            if id == thief || c.state != ClientState::Active {
                continue;
            }
            let Some(&run) = c.runs.front() else { continue };
            let Some(r) = self.runs.get(&run) else { continue };
            // The frame being rendered: the first not done (or later, if its heartbeat says so).
            let cur = (r.start..r.end).find(|&i| self.frames[i as usize] == FrameState::Assigned { client: id, run }).unwrap_or(r.end);
            let cur = cur.max(c.at_frame.filter(|f| (r.start..r.end).contains(f)).unwrap_or(0));
            let rest = r.end.saturating_sub(cur + 1);
            if rest < self.cfg.steal_min {
                continue;
            }
            let mut cut = cur + 1 + rest / 2;
            while cut < r.end && self.no_start(cut) {
                cut += 1;
            }
            if cut >= r.end || !self.may_take(cut, thief) {
                continue;
            }
            let taken = r.end - cut;
            if best.is_none_or(|b| (taken, std::cmp::Reverse((id, run))) > (b.3, std::cmp::Reverse((b.0, b.1)))) {
                best = Some((id, run, cut, taken));
            }
        }
        let (owner, run, cut, taken) = best?;
        let end = self.runs[&run].end;
        for i in cut..end {
            if self.frames[i as usize] == (FrameState::Assigned { client: owner, run }) {
                self.frames[i as usize] = FrameState::Pending;
            }
        }
        if let Some(r) = self.runs.get_mut(&run) {
            r.end = cut;
        }
        let owner_name = self.clients[&owner].name.clone();
        out.push(Command::Trim { client: owner, run, from: cut });
        out.push(Command::Note(format!("{owner_name}'s run cut at frame {cut}: its last {taken} frame(s) go to {thief_name}, which had nothing to do")));
        Some(cut)
    }

    /// Where a client's next run starts: where its last one ended, else the largest pending gap it
    /// may take — at the gap's start when nobody is working toward it, at its middle when somebody is.
    fn pick_start(&self, id: ClientId) -> Option<u64> {
        if let Some(c) = self.clients[&id].cursor {
            if self.assignable(c, id) {
                return Some(c);
            }
        }
        let mut best: Option<(u64, u64)> = None; // (start, len)
        let mut i = 0;
        while i < self.cfg.frames {
            if !self.assignable(i, id) {
                i += 1;
                continue;
            }
            let s = i;
            while i < self.cfg.frames && self.assignable(i, id) {
                i += 1;
            }
            if best.is_none_or(|(_, l)| i - s > l) {
                best = Some((s, i - s));
            }
        }
        let (s, l) = best?;
        let approached = s > 0 && matches!(self.frames[(s - 1) as usize], FrameState::Assigned { .. });
        let mut m = if approached && l >= 2 { s + l / 2 } else { s };
        // Not inside a dissolve: back to the frame it rises through, which this run then owns.
        while m > s && self.no_start(m) {
            m -= 1;
        }
        Some(m)
    }

    fn check_done(&mut self, out: &mut Vec<Command>) {
        let open = self.frames.iter().any(|f| matches!(f, FrameState::Pending | FrameState::Assigned { .. }));
        if !open || (self.stopped && self.runs.is_empty()) {
            self.finished = true;
            let failed: Vec<u64> = self.frames.iter().enumerate().filter(|(_, f)| **f != FrameState::Done).map(|(i, _)| i as u64).collect();
            out.push(Command::Done { failed });
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let count = |p: fn(&FrameState) -> bool| self.frames.iter().filter(|f| p(f)).count() as u64;
        let mut clients: Vec<ClientView> = self
            .clients
            .iter()
            .map(|(&id, c)| ClientView {
                id,
                name: c.name.clone(),
                state: c.state,
                runs: c.runs.iter().filter_map(|r| self.runs.get(r).map(|x| (*r, x.start, x.end))).collect(),
                frames_done: c.frames_done,
                strikes: self.strikes.get(&c.name).copied().unwrap_or(0),
                ewma_ms: c.ewma_ms,
            })
            .collect();
        clients.sort_by_key(|c| c.id);
        Snapshot {
            frames: self.cfg.frames,
            pending: count(|f| *f == FrameState::Pending),
            assigned: count(|f| matches!(f, FrameState::Assigned { .. })),
            done: count(|f| *f == FrameState::Done),
            failed: count(|f| *f == FrameState::Failed),
            paused: self.paused,
            storage_low: self.storage_low,
            finished: self.finished,
            clients,
        }
    }

    /// The frames folded into at most `width` cells for a progress strip, in frame order. A cell
    /// shows the worst state among its frames — `x` one was given up, else `a` one is being
    /// rendered, else `.` one is still to do, else `d` — so a cell reads "done" only when every
    /// frame in it is.
    pub fn strip(&self, width: usize) -> String {
        let n = self.frames.len();
        let cells = width.min(n);
        (0..cells)
            .map(|c| {
                let cell = &self.frames[c * n / cells..(c + 1) * n / cells];
                if cell.contains(&FrameState::Failed) {
                    'x'
                } else if cell.iter().any(|f| matches!(f, FrameState::Assigned { .. })) {
                    'a'
                } else if cell.contains(&FrameState::Pending) {
                    '.'
                } else {
                    'd'
                }
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/unit/sched/tests.rs"]
mod tests;
