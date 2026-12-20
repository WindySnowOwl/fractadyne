//! `--farm-render TOUR --out DIR`: the controller (design §11).
//!
//! It listens (clients dial in), admits a client only after the farm-key handshake, the version
//! gate and the client's self-check, waits for `--min-clients`, then measures what must be measured
//! once for every machine (the normalize anchors, at the smallest reference-orbit cap among them),
//! and drives the scheduler until every frame is verified or given up.
//!
//! Every frame is received into a private incoming file and checked — SHA-256 against what the
//! client announced, PNG structure, and the job's dimensions — before the scheduler hears of it. A
//! frame that fails is moved to `farm/bad/` under its sender's name and counts a strike; at
//! `--strikes` the sender is removed, its diagnostics fetched into `farm/diag/`, and it is told why.
//! A verified frame is renamed into place only when the scheduler accepts it as the first copy.
//!
//! One thread per connection reads (and receives frames), one writes; the main loop owns the
//! scheduler and the job state, so no lock guards either.
//!
//! With `--ui-status` (the app's Render on farm window, `status.rs`) it also prints a status line a
//! second and takes commands on stdin: pause, resume, stop, remove a client, re-admit one. Stdin
//! ending — the window is gone — stops the job, which resumes from the folder later.

use super::status::{self, ClientRow, ControllerCommand, ControllerPhase, ControllerStatus};
use super::*;
use fractadyne_farm::channel::{self, Pin, PinStore, RateLimiter, RecvError};
use fractadyne_farm::manifest::{DoneRecord, JobIdentity, Manifest};
use fractadyne_farm::proto::*;
use fractadyne_farm::sched::{self, ClientId, Command, Scheduler};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// Bytes the link-speed sample asks each client for at the handshake.
const LINK_SAMPLE: u64 = 1 << 20;

/// The flags of a farm's zoom video that are its assembly's (`assemble::AssembleCli`, and
/// `--normalize`), passed on to it as given; whether each takes a value.
const ASSEMBLY_FLAGS: [(&str, bool); 8] = [
    ("--assemble-fps", true),
    ("--assemble-speed", true),
    ("--assemble-ss", true),
    ("--assemble-rotate", true),
    // The view's own rotation (design/view-rotation.md): the frames' constant turn.
    ("--rotate", true),
    ("--assemble-crf", true),
    ("--assemble-tour", true),
    ("--normalize", false),
];

enum COut {
    Msg(Msg),
    Blob(u64, Arc<Vec<u8>>),
    Close,
}

enum CEv {
    Hello { conn: ClientId, hello: Hello, fingerprint: String, addr: String, out: mpsc::Sender<COut>, io: Arc<Io> },
    Msg { conn: ClientId, msg: Msg },
    LinkSample { conn: ClientId, bytes: u64, secs: f64 },
    FrameIn { conn: ClientId, run: u64, index: u64, render_ms: u64, tmp: PathBuf, bytes: u64, sha256: String, reference: Option<String> },
    /// A reference orbit a client offered, received to a temporary file (design §8).
    OrbitIn { conn: ClientId, tmp: PathBuf },
    /// The pre-build of the deepest keyframe's reference finished: the orbits it cached.
    Prebuilt(Vec<PathBuf>),
    FrameBad { conn: ClientId, run: u64, index: u64, why: String, tmp: Option<PathBuf> },
    Closed { conn: ClientId, why: String },
    Note(String),
    /// A command from the window (`--ui-status`); `None` = its stdin ended.
    Cmd(Option<String>),
    /// A client's probe image arrived (design §9).
    Probe { conn: ClientId, png: Vec<u8> },
    /// This machine's own render of the probe: its PNG, and the render's log (its GPU).
    OwnProbe(Result<(Vec<u8>, String), String>),
}

/// Bytes moved on one connection, for the link metrics.
#[derive(Default)]
struct Io {
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
}

struct Conn {
    name: String,
    addr: String,
    out: mpsc::Sender<COut>,
    state: ConnState,
    gpu_cap: Option<u64>,
    adapter: String,
    driver: String,
    /// It delivers frames through the shared drive.
    on_share: bool,
    /// Pool orbits sent to it, and its next blob id for them.
    orbits_sent: std::collections::HashSet<u64>,
    next_blob: u64,
    /// How its GPU differs from this machine's, once both are known (said once, at that moment).
    gpu_note: Option<String>,
    gpu_compared: bool,
    job_sent: bool,
    last_hb: Option<Heartbeat>,
    link_mbps: Option<f64>,
    self_check: String,
    diag: Option<(String, u32, Instant)>,
    last_hb_at: Option<Instant>,
    /// Blobs of the self-check still to arrive (link sample, probe) before it can be admitted.
    awaiting: u8,
    probe: Option<Probe>,
    /// Pixels where its probe differs from this machine's.
    probe_px: Option<u64>,
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum ConnState {
    /// Hello accepted; waiting for the self-check (and its link sample).
    Checking,
    /// Passed; part of the farm.
    Admitted,
    /// Leaving: removed (diagnostics pending) or refused.
    Closing,
}

struct Job {
    manifest: Manifest,
    sched: Scheduler,
    bundle: Arc<Vec<u8>>,
    bundle_sha: String,
    job_id: String,
    orbit_len_cap: Option<u64>,
    frame_bytes_ewma: Option<f64>,
}

/// What the job is — a tour's frames, or a zoom video's strips: the parts of the controller that
/// differ between the two.
struct JobSpec {
    /// The tour script (a tour's pre-build renders from it), or the video file.
    tour: PathBuf,
    script_text: String,
    tour_name: String,
    normalize: bool,
    /// Mid-dissolve frames and held shots (a tour's; none for strips).
    layout: (Vec<bool>, Vec<(u64, u64)>),
    /// The order runs are handed out in (`sched::Config::priority`): a strip's index, so the deepest
    /// go first; a tour's depth with `--order deepest`; empty, in order.
    priority: Vec<f64>,
    /// The deepest keyframe: frame and zoom (log10), for the pre-build (a tour's).
    deepest: Option<(u64, f64)>,
    /// (width, height, fps, ss, prefix, units).
    res: (u32, u32, f64, u32, String, u64),
    out: PathBuf,
    check: UnitCheck,
    strips: Option<StripCtl>,
}

/// A zoom video's strips (`--render-zoom-video F … --farm`, `design/zoom-video.md` §8.5).
struct StripCtl {
    /// The video, assembled here once every strip is in.
    video: PathBuf,
    /// The strips' folder was made for this job (`<stem>-strips`): emptied once the video is made.
    /// Otherwise it is `--keep-strips`, and stays.
    temporary: bool,
    /// The dive, as clients are sent it (its manifest included).
    job: StripJob,
}

/// How a unit a client returned is checked once its SHA-256 matches (`serve`, `share_frame`).
#[derive(Clone)]
enum UnitCheck {
    /// A tour's frame: a complete PNG of the job's size.
    Png((u32, u32)),
    /// A zoom video's strip: `expmap_render::check_strip_file` against the dive's plan.
    Strip(Arc<StripPlan>),
}

/// The dive's strips as its plan has them: their size and each one's iteration cap.
struct StripPlan {
    map: fractadyne_core::ExpMap,
    caps: Vec<u32>,
}

/// One strip decoded at a time: a 1080p strip at 2x is about half a gigabyte decoded.
static STRIP_CHECK: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl UnitCheck {
    fn check(&self, path: &Path, index: u64) -> Result<(), String> {
        match self {
            UnitCheck::Png(dims) => match crate::scripting::png_frame_size(path) {
                Some(d) if d == *dims => Ok(()),
                Some((w, h)) => Err(format!("a {w}×{h} image where the job is {}×{}", dims.0, dims.1)),
                None => Err("not a complete PNG".into()),
            },
            UnitCheck::Strip(p) => {
                let cap = *p.caps.get(index as usize).ok_or_else(|| format!("strip {index} is not one of this dive's {}", p.caps.len()))?;
                let _one = STRIP_CHECK.lock().unwrap_or_else(|e| e.into_inner());
                crate::expmap_render::check_strip_file(path, index, &p.map, cap)
            }
        }
    }

    /// Strips take seconds to decode: checked on a thread of their own, so the connection that
    /// brought one keeps reading (its heartbeats among it).
    fn slow(&self) -> bool {
        matches!(self, UnitCheck::Strip(_))
    }
}

/// The tour exactly as `--render-tour` resolves it (`--farm-render TOUR --out DIR`).
fn tour_spec(args: &[String]) -> Result<JobSpec, String> {
    let tour = PathBuf::from(value(args, "--farm-render").ok_or("--farm-render needs a tour script")?);
    let out = PathBuf::from(value(args, "--out").or_else(|| value(args, "-o")).ok_or("--farm-render needs --out DIR for the frames")?);
    let script_text = std::fs::read_to_string(&tour).map_err(|e| format!("{}: {e}", tour.display()))?;
    let pb = crate::scripting::parse_tour_text(&script_text).map_err(|e| format!("{}: {e}", tour.display()))?;
    let (sw, sh) = value(args, "--size").map(|s| crate::arg_size("--size", s)).unwrap_or((None, None));
    let cli = crate::scripting::TourRenderConfig {
        fps: number(args, "--fps"),
        width: sw,
        height: number(args, "--height").or(sh),
        ss: number(args, "--ss"),
        prefix: value(args, "--prefix").map(str::to_string),
        out: Some(out.clone()),
        ..Default::default()
    };
    let r = cli.resolve(&pb.render, &tour);
    let frames = crate::scripting::tour_frame_count(pb.total, r.fps);
    // `--order deepest`: the deepest runs first (each still rendered in order, so a run's tail can
    // be stolen). A progressive order has no meaning here: a farm hands out its own runs.
    let priority = match value(args, "--order").map(|w| (w, crate::scripting::FrameOrder::parse(w))) {
        None | Some((_, Some(crate::scripting::FrameOrder::Sequential))) => Vec::new(),
        Some((_, Some(crate::scripting::FrameOrder::Deepest))) => {
            let t_of = |i: u64| if pb.total <= 0.0 { 0.0 } else { (i as f64 / r.fps).min(pb.total) };
            (0..frames).map(|i| pb.logmag_at(t_of(i))).collect()
        }
        Some((w, _)) => return Err(format!("--order {w}: a farm hands out its own runs of frames — in order, or `deepest` first")),
    };
    // Dissolves and held shots, for the scheduler (design §5); the deepest keyframe, for the
    // pre-build.
    let layout = pb.farm_layout(r.fps, frames);
    let deepest = pb.deepest_keyframe(r.fps, frames);
    fractadyne_farm::names::check_file_part("frame prefix", &r.prefix)?;
    Ok(JobSpec {
        tour,
        script_text,
        tour_name: pb.name.clone(),
        normalize: pb.render.normalize,
        layout,
        priority,
        deepest,
        check: UnitCheck::Png((r.width, r.height)),
        res: (r.width, r.height, r.fps, r.ss, r.prefix.clone(), frames),
        out,
        strips: None,
    })
}

/// Where a farm's zoom video keeps its strips: `--keep-strips DIR`, or `<the video's stem>-strips`
/// beside the video, which is emptied once the video is made (`true`).
pub(crate) fn zoom_strips_dir(args: &[String], video: &Path) -> (PathBuf, bool) {
    match value(args, "--keep-strips") {
        Some(d) => (PathBuf::from(d), false),
        None => {
            let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "zoom-video".into());
            (video.with_file_name(format!("{stem}-strips")), true)
        }
    }
}

/// A zoom video's dive as the job (`--render-zoom-video F … --farm`, `design/zoom-video.md` §8.5):
/// its flags as typed fields, and its plan — the manifest — from a child of this machine given
/// exactly what each client is given (`settings` as its session, the same flags). The plan writes
/// the manifest into the strips' folder, or checks the one a previous run left there.
fn strips_spec(args: &[String], settings: &RenderSettings) -> Result<JobSpec, String> {
    let video = PathBuf::from(value(args, "--render-zoom-video").ok_or("--render-zoom-video needs the video file")?);
    for (f, why) in [
        ("--expmap-format", "a farm renders Fractadyne's own strips, which it assembles"),
        ("--expmap-strips", "a farm renders the whole dive"),
        ("--assemble-at", "a farm makes a video; render the strips, then --assemble DIR --assemble-at"),
    ] {
        if args.iter().any(|a| a == f) {
            return Err(format!("{f} cannot be used with a farm's zoom video: {why}"));
        }
    }
    let i = args.iter().position(|a| a == "--center").ok_or("a farm's zoom video needs the dive's center (--center RE IM)")?;
    let (Some(re), Some(im)) = (args.get(i + 1), args.get(i + 2)) else {
        return Err("--center needs two numbers".into());
    };
    let zoom_log2: f64 = number(args, "--zoom-log2").ok_or("a farm's zoom video needs its depth as --zoom-log2 L")?;
    let Some((Some(fw), Some(fh))) = value(args, "--size").map(|s| crate::arg_size("--size", s)) else {
        return Err("a farm's zoom video needs its frame size (--size WxH)".into());
    };
    let job = StripJob {
        manifest: String::new(),
        center_re: re.clone(),
        center_im: im.clone(),
        zoom_log2,
        start_log2: number(args, "--expmap-start").unwrap_or(0.0),
        frame_width: fw,
        frame_height: fh,
        oversample: number(args, "--expmap-oversample").unwrap_or(1.0),
        cap_fixed: value(args, "--expmap-cap") == Some("fixed"),
        iter: number(args, "--iter"),
        // As the command says, else as this machine's session does (a single machine's render reads
        // the same session).
        bla: if args.iter().any(|a| a == "--no-bla") {
            false
        } else {
            args.iter().any(|a| a == "--bla") || settings.use_bla
        },
    };
    let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "zoom-video".into());
    let (out, temporary) = zoom_strips_dir(args, &video);
    std::fs::create_dir_all(out.join("farm")).map_err(|e| format!("{}: {e}", out.display()))?;
    let cfg = out.join("farm").join("plan-cfg");
    let _ = std::fs::remove_dir_all(&cfg);
    write_session(&cfg, settings)?;
    println!("Planning the dive on this machine…");
    let mut child = spawn_child(&job.plan_args(&out), &cfg)?;
    let tail = Arc::new(std::sync::Mutex::new(VecDeque::new()));
    pump_child(&mut child, |_| {}, tail.clone(), 40);
    let st = child.wait().map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(100)); // let the pumps drain
    if !st.success() {
        let t: Vec<String> = tail.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
        return Err(format!("planning the dive failed: {}", fractadyne_farm::proto::tail(&t.join(" | "), 600)));
    }
    let manifest = std::fs::read_to_string(out.join(crate::expmap_render::MANIFEST)).map_err(|e| format!("the dive's plan: {e}"))?;
    let dive = crate::assemble::read_dive(&out)?;
    let caps: Vec<u32> = serde_json::from_str::<serde_json::Value>(&manifest)
        .ok()
        .and_then(|m| m["dive"]["caps"].as_array().map(|a| a.iter().filter_map(|c| c.as_u64().map(|c| c as u32)).collect::<Vec<u32>>()))
        .filter(|c| c.len() as u64 == dive.strips)
        .ok_or("the dive's plan has no iteration cap for every strip")?;
    Ok(JobSpec {
        tour: video.clone(),
        script_text: String::new(),
        tour_name: stem,
        normalize: false,
        layout: Default::default(),
        // The deepest strips, the slowest, first: the cheap shallow ones fill the end, and no
        // machine is left on a long strip while the others wait (the video waits for every strip
        // whatever the order).
        priority: (0..dive.strips).map(|k| k as f64).collect(),
        deepest: None,
        res: (dive.map.width, dive.map.rows, 1.0, 1, "strip".into(), dive.strips),
        out,
        check: UnitCheck::Strip(Arc::new(StripPlan { map: dive.map, caps })),
        strips: Some(StripCtl { video, temporary, job: StripJob { manifest, ..job } }),
    })
}

pub(crate) fn run(args: &[String]) -> i32 {
    match run_inner(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("fractadyne: farm: {e}");
            if args.iter().any(|a| a == status::FLAG) {
                println!("{}", status::line(&ControllerStatus { phase: ControllerPhase::Finished, detail: e, exit_code: Some(2), ..Default::default() }));
            }
            2
        }
    }
}


fn run_inner(args: &[String]) -> Result<i32, String> {
    let listen = value(args, "--listen").map(str::to_string).unwrap_or_else(|| format!("0.0.0.0:{}", fractadyne_farm::DEFAULT_PORT));
    let min_clients: usize = number(args, "--min-clients").unwrap_or(1usize).max(1);
    let allow_dirty = args.iter().any(|a| a == "--farm-allow-dirty");
    let name = machine_name(args);
    let (ver, git) = build_identity();
    if is_dirty(git) && !allow_dirty {
        return Err(format!("this build ({git}) has uncommitted changes, and a farm refuses one — start with --farm-allow-dirty only to develop the farm itself"));
    }

    // This machine's render settings: what every client's render processes will use.
    let (session, _) = fractadyne_state::load_with_status();
    let settings = RenderSettings::from_session(&session);
    settings.validate().map_err(|e| format!("this machine's render settings: {e}"))?;

    // Share mode (design §7): this machine's path to the shared drive the clients write to.
    let share_root = value(args, "--share-root").map(PathBuf::from);
    if let Some(root) = &share_root {
        let d = root.join("fractadyne-farm");
        std::fs::create_dir_all(&d).map_err(|e| format!("the shared drive {}: {e}", root.display()))?;
    }
    // Shared computation (design §8): on unless `--sharing off`.
    let sharing = match value(args, "--sharing") {
        None | Some("neighbourhood") | Some("neighborhood") => true,
        Some("off") => false,
        Some(other) => return Err(format!("--sharing takes neighborhood or off, not {other:?}")),
    };

    // What the job is: a tour's frames (`--farm-render TOUR`), resolved exactly as `--render-tour`
    // resolves it, or a zoom video's strips (`--render-zoom-video F … --farm`).
    let spec = if args.iter().any(|a| a == "--render-zoom-video") { strips_spec(args, &settings)? } else { tour_spec(args)? };
    // Pre-build the deepest keyframe's reference: on by default for tours past 1e300× (where a
    // reference costs minutes to hours), with sharing on.
    let prebuild = sharing
        && spec.strips.is_none()
        && !args.iter().any(|a| a == "--no-prebuild")
        && (args.iter().any(|a| a == "--prebuild") || spec.deepest.is_some_and(|(_, z)| z >= 300.0));
    let out = spec.out.clone();
    let (rw, rh, rfps, rss, _, frames) = spec.res.clone();

    let (key, key_path, created) = load_key(args, true)?;
    let me = Arc::new(identity()?);
    let mut pins = PinStore::load(&farm_dir()?.join("known-clients.toml"))?;

    let listener = std::net::TcpListener::bind(&listen).map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    let local_addr = listener.local_addr().map_err(|e| e.to_string())?;
    println!("Render farm controller \"{name}\" (identity {}) — {ver} {git}", me.fingerprint());
    match &spec.strips {
        Some(s) => println!(
            "Zoom video \"{}\": {frames} strips of {rw}×{rh} → {}, assembled into {} once every strip is in",
            spec.tour_name,
            out.display(),
            s.video.display()
        ),
        None => println!("Tour \"{}\": {frames} frames at {rw}×{rh} ss{rss} {rfps} fps → {}", spec.tour_name, out.display()),
    }
    if created {
        println!("Generated a farm key — give it to each render client (saved in {}):\n  {}", key_path.display(), key.to_text());
    } else {
        println!("Farm key: {}", key_path.display());
    }
    println!("listening on {local_addr}");
    println!("  on each render client:  fractadyne --render-client <this machine's address>:{} --farm-key-file <its copy of the key>", local_addr.port());
    // Discovery: answer clients asking the network which controllers listen — on the listener's own
    // address, so a farm listening on loopback answers only this machine. `--no-discovery` is off.
    if !args.iter().any(|a| a == "--no-discovery") {
        use fractadyne_farm::discovery::{self, Beacon, DISCOVERY_PORT};
        let beacon = Beacon { name: name.clone(), port: local_addr.port(), app_version: ver.to_string(), git: git.to_string(), identity: me.fingerprint() };
        match std::net::UdpSocket::bind((local_addr.ip(), DISCOVERY_PORT)) {
            Ok(sock) => {
                println!("answering discovery on UDP {DISCOVERY_PORT} — render clients on this network can find this machine");
                let _ = std::thread::Builder::new().name("fd-discovery".into()).spawn(move || {
                    let never = std::sync::atomic::AtomicBool::new(false);
                    // Each answer in the log: whether a client's probe arrived is otherwise invisible.
                    let logged = |to: std::net::SocketAddr, ok: bool| crate::diag::log_line("farm", &format!("discovery: answered a probe from {to}{}", if ok { "" } else { " (the reply could not be sent)" }));
                    if let Err(e) = discovery::serve(&sock, &beacon, &never, logged) {
                        eprintln!("fractadyne: discovery: {e}");
                    }
                });
            }
            Err(e) => println!("not answering discovery on UDP {DISCOVERY_PORT} ({e}) — render clients type this machine's address"),
        }
    }
    std::fs::create_dir_all(out.join("farm").join("incoming")).map_err(|e| format!("{}: {e}", out.display()))?;

    let (ev_tx, ev_rx) = mpsc::channel::<CEv>();
    let ui = args.iter().any(|a| a == status::FLAG);
    if ui {
        let cmds = status::commands();
        let tx = ev_tx.clone();
        std::thread::spawn(move || {
            for c in cmds {
                let end = c.is_none();
                if tx.send(CEv::Cmd(c)).is_err() || end {
                    return;
                }
            }
        });
    }
    {
        let tx = ev_tx.clone();
        let dir = out.join("farm").join("probe");
        std::thread::spawn(move || {
            let _ = tx.send(CEv::OwnProbe(render_probe(&dir, None)));
        });
    }
    let key = Arc::new(key);
    spawn_listener(listener, key.clone(), me.clone(), ev_tx.clone(), spec.check.clone(), out.join("farm").join("incoming"));

    let mut local_child = None;
    if args.iter().any(|a| a == "--local") {
        let mut a: Vec<String> = vec!["--render-client".into(), format!("127.0.0.1:{}", local_addr.port()), "--farm-key-file".into(), key_path.to_string_lossy().into_owned(), "--name".into(), format!("{name} (local)")];
        if allow_dirty {
            a.push("--farm-allow-dirty".into());
        }
        let mut c = spawn_child(&a, &out.join("farm").join("local-client"))?;
        let tx = ev_tx.clone();
        pump_child(&mut c, move |l| { let _ = tx.send(CEv::Note(format!("[local] {l}"))); }, Arc::new(std::sync::Mutex::new(VecDeque::new())), 50);
        local_child = Some(c);
        println!("Started a local render client on this machine");
    }

    let mut ctl = Controller {
        args: args.to_vec(),
        layout: spec.layout,
        priority: spec.priority,
        check: spec.check,
        strips: spec.strips,
        assembling: None,
        share_root,
        ev_tx: ev_tx.clone(),
        ui,
        identity: me.fingerprint(),
        key_file: key_path.clone(),
        listen: listen.clone(),
        port: local_addr.port(),
        lan: lan_address().map(|ip| format!("{ip}:{}", local_addr.port())),
        last_ui: Instant::now() - Duration::from_secs(10),
        last_phase: None,
        ui_prev: (0, 0, 0, Instant::now()),
        ui_rates: (0.0, 0.0, 0.0),
        preparing: false,
        stopped: false,
        pause_at_start: false,
        own_probe: None,
        own_gpu: None,
        sharing,
        prebuild,
        deepest: spec.deepest,
        pool: Vec::new(),
        refs: HashMap::new(),
        push_pool_after: Vec::new(),
        early_notes: Default::default(),
        probes: HashMap::new(),
        gpus: HashMap::new(),
        name,
        tour: spec.tour,
        script_text: spec.script_text,
        tour_name: spec.tour_name,
        normalize: spec.normalize,
        res: spec.res,
        out,
        settings,
        allow_dirty,
        min_clients,
        conns: HashMap::new(),
        io: HashMap::new(),
        job: None,
        pins: &mut pins,
        started: Instant::now(),
        last_status: Instant::now(),
        last_metrics: Instant::now(),
        last_keepalive: Instant::now(),
        last_tick: Instant::now(),
        metrics_prev: (0, 0, 0, Instant::now()),
        storage_low: false,
    };
    let mut code = ctl.main_loop(&ev_rx);
    if let Some(mut c) = local_child {
        let _ = c.kill();
    }
    // A zoom video: every strip is in — the video is made here.
    if code == 0 && ctl.strips.is_some() {
        code = ctl.assemble(&ev_rx);
    }
    ctl.print_status(Some(code));
    Ok(code)
}

/// The version gate (design §9, decided 2026-10-03: exact commit, `-dirty` refused): why a client
/// may not join, or `None`. Pure, so every refusal is pinned by test. Build sequence numbers are per
/// machine and deliberately not compared. `--farm-allow-dirty` on BOTH ends admits a dirty build and
/// an instrumented one (the `--farmtest` faults) — never changed tunables, which change pictures.
pub(crate) fn admission_refusal(h: &Hello, ver: &str, git: &str, allow_dirty: bool) -> Option<String> {
    let dev = allow_dirty && h.allow_dirty;
    if h.protocol != fractadyne_farm::PROTOCOL_VERSION {
        Some(format!("this farm speaks protocol {}; this client speaks {}", fractadyne_farm::PROTOCOL_VERSION, h.protocol))
    } else if h.app_version != ver || !same_commit(&h.git, git) {
        Some(format!("version mismatch: this farm runs {ver} {git}; this client is {} {} — install the same build", h.app_version, h.git))
    } else if is_dirty(&h.git) && !dev {
        Some("a build with uncommitted changes (-dirty) cannot join a farm".into())
    } else if h.tunables != "stock" && !(dev && !h.tunables.contains("OVERRIDE")) {
        Some(format!("this client runs with changed tunables ({}) — a farm needs stock builds", h.tunables))
    } else {
        None
    }
}

/// What makes a GPU class: the probe's digest, the adapter and the driver ([`Controller::gpu_class`]).
fn class_key(digest: &str, adapter: &str, driver: &str) -> String {
    format!("{digest} | {adapter} | {driver}")
}

/// The connections admitted but not yet through their handshake, in all and per address. Every
/// accepted connection gets a thread with a 2 MB stack reservation and 128 KB of buffers for up to
/// [`channel::HANDSHAKE_TIMEOUT`], and the rate limiter counts only handshakes that have already
/// failed, so a host on the LAN that opened thousands of connections and sent nothing held them
/// all (security review, 2026-12-19). An [`AdmitTicket`] is dropped once the handshake has
/// answered, pass or fail; a connection past the limits is closed unanswered.
#[derive(Default)]
pub(crate) struct Admission {
    total: std::sync::atomic::AtomicUsize,
    per_ip: std::sync::Mutex<HashMap<std::net::IpAddr, u32>>,
}

/// Pre-handshake connections at once, in all and from one address.
pub(crate) const PRE_HANDSHAKE_MAX: usize = 32;
pub(crate) const PRE_HANDSHAKE_PER_IP: u32 = 4;

impl Admission {
    /// A ticket for a connection from `ip`, or none when either limit is reached.
    pub(crate) fn admit(self: &Arc<Self>, ip: Option<std::net::IpAddr>) -> Option<AdmitTicket> {
        let mut per_ip = self.per_ip.lock().unwrap_or_else(|e| e.into_inner());
        let mine = ip.map(|ip| *per_ip.get(&ip).unwrap_or(&0)).unwrap_or(0);
        if self.total.load(Ordering::Relaxed) >= PRE_HANDSHAKE_MAX || mine >= PRE_HANDSHAKE_PER_IP {
            return None;
        }
        if let Some(ip) = ip {
            *per_ip.entry(ip).or_insert(0) += 1;
        }
        self.total.fetch_add(1, Ordering::Relaxed);
        Some(AdmitTicket { adm: self.clone(), ip })
    }

    /// The count of connections admitted and not yet answered.
    pub(crate) fn pending(&self) -> usize {
        self.total.load(Ordering::Relaxed)
    }
}

/// One admitted connection's place in [`Admission`], given back when dropped.
pub(crate) struct AdmitTicket {
    adm: Arc<Admission>,
    ip: Option<std::net::IpAddr>,
}

impl Drop for AdmitTicket {
    fn drop(&mut self) {
        let mut per_ip = self.adm.per_ip.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ip) = self.ip {
            if let Some(n) = per_ip.get_mut(&ip) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    per_ip.remove(&ip);
                }
            }
        }
        self.adm.total.fetch_sub(1, Ordering::Relaxed);
    }
}

fn spawn_listener(listener: std::net::TcpListener, key: Arc<FarmKey>, me: Arc<Identity>, ev: mpsc::Sender<CEv>, check: UnitCheck, incoming: PathBuf) {
    std::thread::spawn(move || {
        // Counts FAILED handshakes only (see `RateLimiter`): shared with the connection threads,
        // which report a failure; this thread refuses an address while it cools down.
        let limiter = Arc::new(std::sync::Mutex::new(RateLimiter::default()));
        let admission = Arc::new(Admission::default());
        let mut next: ClientId = 1;
        let mut refused_full: u64 = 0;
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let ip = stream.peer_addr().map(|a| a.ip()).ok();
            if ip.is_some_and(|ip| !limiter.lock().unwrap_or_else(|e| e.into_inner()).allowed(ip, Instant::now())) {
                continue;
            }
            let Some(ticket) = admission.admit(ip) else {
                // Closed unanswered. Noted once, then every 100th time: a flood would otherwise
                // fill the controller's own log.
                if refused_full.is_multiple_of(100) {
                    let _ = ev.send(CEv::Note(format!(
                        "connection from {} closed: {} connections are waiting for their handshake already (the limit is {PRE_HANDSHAKE_MAX}, {PRE_HANDSHAKE_PER_IP} an address)",
                        ip.map(|ip| ip.to_string()).unwrap_or_else(|| "?".into()),
                        admission.pending()
                    )));
                }
                refused_full += 1;
                continue;
            };
            let id = next;
            next += 1;
            let (key, me, ev, incoming, limiter, check) = (key.clone(), me.clone(), ev.clone(), incoming.clone(), limiter.clone(), check.clone());
            std::thread::spawn(move || serve(id, stream, &key, &me, ev, &check, &incoming, &limiter, ticket));
        }
    });
}

/// One connection: the handshake, then every message it sends, with frames received to disk and
/// verified here, off the main loop.
#[allow(clippy::too_many_arguments)]
fn serve(conn: ClientId, stream: std::net::TcpStream, key: &FarmKey, me: &Identity, ev: mpsc::Sender<CEv>, check: &UnitCheck, incoming: &Path, limiter: &std::sync::Mutex<RateLimiter>, ticket: AdmitTicket) {
    let addr = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
    let ip = stream.peer_addr().map(|a| a.ip()).ok();
    let handshake = channel::respond(stream, key, me);
    // The handshake has answered either way: the connection's place among the unanswered is free.
    drop(ticket);
    let sess = match handshake {
        Ok(s) => s,
        Err(e) => {
            let cooling = ip.is_some_and(|ip| limiter.lock().unwrap_or_else(|e| e.into_inner()).failed(ip, Instant::now()));
            let _ = ev.send(CEv::Note(format!(
                "handshake from {addr} refused: {e}{}",
                if cooling { " — too many failures from that address; refusing it for 60 s" } else { "" }
            )));
            return;
        }
    };
    let fingerprint = fractadyne_farm::key::fingerprint(&sess.remote_static);
    // 30 s of silence from a client that heartbeats every 2 s means it is gone.
    let Ok((mut r, w)) = sess.split(Some(Duration::from_secs(30)), Duration::from_secs(30)) else { return };
    let io = Arc::new(Io::default());
    let (out_tx, out_rx) = mpsc::channel::<COut>();
    {
        let io = io.clone();
        std::thread::spawn(move || {
            let mut w = w;
            for o in out_rx {
                let res = match o {
                    COut::Msg(m) => w.send(&m),
                    COut::Blob(id, b) => w.send_blob(id, &b),
                    COut::Close => break,
                };
                match res {
                    Ok(n) => {
                        io.bytes_out.fetch_add(n, Ordering::Relaxed);
                    }
                    Err(_) => break,
                }
            }
            w.shutdown();
        });
    }
    let hello = match r.recv() {
        Ok(Incoming::Control(Msg::Hello(h))) => h,
        other => {
            let _ = ev.send(CEv::Note(format!("{addr}: the first message was not a Hello ({other:?})")));
            let _ = out_tx.send(COut::Close);
            return;
        }
    };
    if ev.send(CEv::Hello { conn, hello, fingerprint, addr, out: out_tx.clone(), io: io.clone() }).is_err() {
        return;
    }
    enum Pending {
        Frame { f: FrameDone, sink: BlobSink<std::io::BufWriter<std::fs::File>>, path: PathBuf },
        Sample { sink: BlobSink<std::io::Sink>, started: Instant },
        Probe { sink: BlobSink<Vec<u8>> },
        Orbit { sink: BlobSink<std::io::BufWriter<std::fs::File>>, path: PathBuf },
    }
    let mut pending: HashMap<u64, Pending> = HashMap::new();
    let close = |why: String| {
        let _ = ev.send(CEv::Closed { conn, why });
        let _ = out_tx.send(COut::Close);
    };
    loop {
        match r.recv() {
            Ok(Incoming::Control(m)) => {
                io.bytes_in.fetch_add(64, Ordering::Relaxed);
                match m {
                    Msg::OrbitOffer(o) => {
                        if pending.len() >= 8 || pending.contains_key(&o.blob.id) {
                            break close("protocol error: too many blobs in flight".into());
                        }
                        let path = incoming.join(format!("orbit-{conn}-{}.part", o.blob.id));
                        match std::fs::File::create(&path) {
                            Ok(file) => {
                                pending.insert(o.blob.id, Pending::Orbit { sink: BlobSink::new(o.blob.clone(), std::io::BufWriter::new(file)), path });
                            }
                            Err(e) => break close(format!("cannot store an incoming orbit: {e}")),
                        }
                    }
                    Msg::FrameDone(f) if f.on_share => {
                        if ev.send(CEv::Msg { conn, msg: Msg::FrameDone(f) }).is_err() {
                            break;
                        }
                    }
                    Msg::FrameDone(f) => {
                        if pending.len() >= 4 || pending.contains_key(&f.blob.id) {
                            break close("protocol error: too many frames in flight".into());
                        }
                        let path = incoming.join(format!("{conn}-{}.part", f.blob.id));
                        match std::fs::File::create(&path) {
                            Ok(file) => {
                                let sink = BlobSink::new(f.blob.clone(), std::io::BufWriter::new(file));
                                pending.insert(f.blob.id, Pending::Frame { f, sink, path });
                            }
                            Err(e) => break close(format!("cannot store an incoming frame: {e}")),
                        }
                    }
                    Msg::SelfCheck(s) => {
                        // Under the same cap as a frame or an orbit: a repeated self-check must not
                        // grow `pending` without bound (hygiene stage 6, SEC-04).
                        if pending.len() >= 8 || s.link_sample.as_ref().is_some_and(|b| pending.contains_key(&b.id)) {
                            break close("protocol error: too many blobs in flight".into());
                        }
                        if let Some(b) = &s.link_sample {
                            pending.insert(b.id, Pending::Sample { sink: BlobSink::new(b.clone(), std::io::sink()), started: Instant::now() });
                        }
                        if let Some(b) = &s.probe {
                            if pending.contains_key(&b.id) {
                                break close("protocol error: the probe reuses a blob id".into());
                            }
                            pending.insert(b.id, Pending::Probe { sink: BlobSink::new(b.clone(), Vec::new()) });
                        }
                        let _ = ev.send(CEv::Msg { conn, msg: Msg::SelfCheck(s) });
                    }
                    m @ (Msg::Heartbeat(_) | Msg::FrameFailed(_) | Msg::RunAborted(_) | Msg::DiagReport(_) | Msg::Bye(_)) => {
                        if ev.send(CEv::Msg { conn, msg: m }).is_err() {
                            break;
                        }
                    }
                    other => break close(format!("protocol error: a client sent {}", kind_name(&other))),
                }
            }
            Ok(Incoming::Chunk { id, offset, data }) => {
                io.bytes_in.fetch_add(data.len() as u64 + 19, Ordering::Relaxed);
                let Some(p) = pending.get_mut(&id) else {
                    break close(format!("protocol error: a chunk of unannounced blob {id}"));
                };
                let res = match p {
                    Pending::Frame { sink, .. } => sink.push(offset, &data),
                    Pending::Sample { sink, .. } => sink.push(offset, &data),
                    Pending::Probe { sink } => sink.push(offset, &data),
                    Pending::Orbit { sink, .. } => sink.push(offset, &data),
                };
                match (res, pending.remove(&id).expect("present")) {
                    (Ok(BlobProgress::More), p) => {
                        pending.insert(id, p);
                    }
                    (Ok(BlobProgress::Complete), Pending::Sample { sink, started }) => {
                        let _ = ev.send(CEv::LinkSample { conn, bytes: sink.received(), secs: started.elapsed().as_secs_f64() });
                    }
                    (Ok(BlobProgress::Complete), Pending::Probe { sink }) => {
                        let _ = ev.send(CEv::Probe { conn, png: sink.into_inner() });
                    }
                    (Ok(BlobProgress::Complete), Pending::Frame { f, sink, path }) => {
                        drop(sink.into_inner());
                        // Structure and dimensions: a PNG of THIS job's size, complete to its IEND;
                        // or the strip asked for, whole (`UnitCheck`).
                        let verdict = {
                            let (check, ev) = (check.clone(), ev.clone());
                            move || {
                                let _ = ev.send(match check.check(&path, f.index) {
                                    Ok(()) => CEv::FrameIn { conn, run: f.run_id, index: f.index, render_ms: f.render_ms, tmp: path, bytes: f.blob.len, sha256: f.blob.sha256, reference: f.reference },
                                    Err(why) => CEv::FrameBad { conn, run: f.run_id, index: f.index, why, tmp: Some(path) },
                                });
                            }
                        };
                        if check.slow() {
                            std::thread::spawn(verdict);
                        } else {
                            verdict();
                        }
                    }
                    (Err(BlobError::Digest(why)), Pending::Frame { f, sink, path }) => {
                        drop(sink.into_inner());
                        let _ = ev.send(CEv::FrameBad { conn, run: f.run_id, index: f.index, why, tmp: Some(path) });
                    }
                    (Err(e), Pending::Frame { sink, path, .. }) => {
                        drop(sink.into_inner());
                        let _ = std::fs::remove_file(&path);
                        break close(format!("protocol error: {e}"));
                    }
                    (Err(e), Pending::Sample { .. }) => break close(format!("protocol error in the link sample: {e}")),
                    (Err(e), Pending::Probe { .. }) => break close(format!("protocol error in the probe: {e}")),
                    (Ok(BlobProgress::Complete), Pending::Orbit { sink, path }) => {
                        drop(sink.into_inner());
                        let _ = ev.send(CEv::OrbitIn { conn, tmp: path });
                    }
                    (Err(e), Pending::Orbit { sink, path }) => {
                        drop(sink.into_inner());
                        let _ = std::fs::remove_file(&path);
                        let _ = ev.send(CEv::Note(format!("a reference orbit from connection {conn} was not usable ({e}); ignored")));
                    }
                }
            }
            Err(RecvError::TimedOut) => break close("no message for 30 s".into()),
            Err(e) => break close(e.to_string()),
        }
    }
    for (_, p) in pending {
        match p {
            Pending::Frame { sink, path, .. } => {
                drop(sink.into_inner());
                let _ = std::fs::remove_file(path);
            }
            Pending::Orbit { sink, path } => {
                drop(sink.into_inner());
                let _ = std::fs::remove_file(path);
            }
            _ => {}
        }
    }
}

struct Controller<'a> {
    args: Vec<String>,
    /// `--share-root`: this machine's path to the shared drive, when the job runs in share mode.
    share_root: Option<PathBuf>,
    /// For the threads it starts (a share-mode frame's check).
    ev_tx: mpsc::Sender<CEv>,
    /// The tour's mid-dissolve frames and held shots (`Playback::farm_layout`).
    layout: (Vec<bool>, Vec<(u64, u64)>),
    /// The order runs are handed out in ([`JobSpec::priority`]).
    priority: Vec<f64>,
    /// How a returned frame or strip is checked.
    check: UnitCheck,
    /// A zoom video's strips (`None`: a tour's frames).
    strips: Option<StripCtl>,
    /// While the video is assembled (every strip in): its latest progress line.
    assembling: Option<String>,
    /// `--ui-status`: print status lines, take commands.
    ui: bool,
    identity: String,
    key_file: PathBuf,
    listen: String,
    port: u16,
    /// "192.168.1.20:46733": what a client on this network dials.
    lan: Option<String>,
    last_ui: Instant,
    last_phase: Option<ControllerPhase>,
    /// Frames done and bytes in/out at the last rate sample, for the window's rates.
    ui_prev: (u64, u64, u64, Instant),
    ui_rates: (f64, f64, f64),
    /// Measuring the anchors (the main loop is busy, so this is said before).
    preparing: bool,
    /// The user stopped the job (it ends with what it has, exit 4).
    stopped: bool,
    /// Paused before the job started: it starts paused.
    pause_at_start: bool,
    /// This machine's probe render (`None` until it finishes).
    own_probe: Option<Result<Probe, String>>,
    /// Shared computation on (design §8): renders cache orbits, and the farm passes them on.
    sharing: bool,
    /// Render the deepest keyframe here first, so its reference is in the pool early.
    prebuild: bool,
    /// The deepest keyframe: frame and zoom (log10).
    deepest: Option<(u64, f64)>,
    /// The farm's reference orbits: id, file in `farm/orbits/`, size.
    pool: Vec<(u64, PathBuf, u64)>,
    /// Kept frames by where their reference came from (`fresh`, `cache`, `reused`, `none`).
    refs: HashMap<String, u64>,
    /// Clients just sent their job: the pool goes to them once the commands are carried out.
    push_pool_after: Vec<ClientId>,
    /// This machine's GPU, read from its probe render's log.
    own_gpu: Option<GpuInfo>,
    /// Notes from before the job started, for its event log.
    early_notes: std::cell::RefCell<Vec<(u64, String)>>,
    /// Each machine's probe, by name: its pixels' digest and the pixels differing from this
    /// machine's — kept after it disconnects, so a removed or departed machine's row still says
    /// which GPU class it was.
    probes: HashMap<String, (String, Option<u64>)>,
    /// Each machine's GPU by name — adapter, driver, and how it differs from this machine's — kept
    /// past its connection for the same reason (a removed machine's row still says what it ran).
    gpus: HashMap<String, (String, String, Option<String>)>,
    name: String,
    tour: PathBuf,
    script_text: String,
    tour_name: String,
    normalize: bool,
    res: (u32, u32, f64, u32, String, u64),
    out: PathBuf,
    settings: RenderSettings,
    allow_dirty: bool,
    min_clients: usize,
    conns: HashMap<ClientId, Conn>,
    /// Every connection's byte counters, kept after it closes so the job's totals only grow (a
    /// rate computed over live connections alone dropped to zero whenever a machine left).
    io: HashMap<ClientId, (String, Arc<Io>)>,
    job: Option<Job>,
    pins: &'a mut PinStore,
    started: Instant,
    last_status: Instant,
    last_metrics: Instant,
    last_keepalive: Instant,
    last_tick: Instant,
    metrics_prev: (u64, u64, u64, Instant),
    storage_low: bool,
}

impl Controller<'_> {
    fn note(&self, s: &str) {
        println!("{s}");
        crate::diag::log_line("farm", s);
        match &self.job {
            Some(j) => {
                let _ = j.manifest.record_event(unix_ms(), s);
            }
            // Admissions, self-checks and probes happen before the job's folder state exists:
            // kept, and written when it does.
            None => self.early_notes.borrow_mut().push((unix_ms(), s.to_string())),
        }
    }

    fn send(&self, conn: ClientId, m: Msg) {
        if let Some(c) = self.conns.get(&conn) {
            let _ = c.out.send(COut::Msg(m));
        }
    }

    fn close(&mut self, conn: ClientId, reason: Option<String>) {
        if let Some(c) = self.conns.get_mut(&conn) {
            if let Some(r) = reason {
                let _ = c.out.send(COut::Msg(Msg::Bye(Bye { reason: r })));
            }
            let _ = c.out.send(COut::Close);
            c.state = ConnState::Closing;
        }
    }

    fn main_loop(&mut self, ev: &mpsc::Receiver<CEv>) -> i32 {
        loop {
            match ev.recv_timeout(Duration::from_millis(250)) {
                Ok(e) => {
                    if let Some(code) = self.on_event(e) {
                        return code;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return 2,
            }
            if let Some(code) = self.periodic() {
                return code;
            }
        }
    }

    fn on_event(&mut self, e: CEv) -> Option<i32> {
        match e {
            CEv::Note(s) => self.note(&s),
            CEv::Cmd(c) => return self.on_command(c),
            CEv::Hello { conn, hello, fingerprint, addr, out, io } => self.on_hello(conn, hello, fingerprint, addr, out, io),
            CEv::LinkSample { conn, bytes, secs } => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.link_mbps = Some(bytes as f64 * 8.0 / secs.max(1e-6) / 1e6);
                }
                self.blob_arrived(conn);
            }
            CEv::Probe { conn, png } => {
                let decoded = Probe::decode(&png);
                if let Some(c) = self.conns.get_mut(&conn) {
                    // Kept for a look: the farm's probes side by side in farm/probes/.
                    let dir = self.out.join("farm").join("probes");
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join(format!("{}.png", fractadyne_farm::manifest::safe_name(&c.name))), &png);
                    match decoded {
                        Ok(p) => {
                            self.probes.insert(c.name.clone(), (p.digest.clone(), None));
                            c.probe = Some(p);
                        }
                        Err(e) => {
                            let n = c.name.clone();
                            self.note(&format!("{n}: {e}"));
                        }
                    }
                }
                self.compare_probe(conn);
                self.blob_arrived(conn);
            }
            CEv::OrbitIn { conn, tmp } => {
                self.pool_add(Some(conn), &tmp);
            }
            CEv::Prebuilt(paths) => {
                if paths.is_empty() {
                    self.note("the pre-build of the deepest keyframe left no orbit worth sharing (a fast build is not cached)");
                }
                let n = paths.len();
                let added = paths.iter().filter(|p| self.pool_add(None, p)).count();
                // Say so when a machine got there first: the pre-build's work was not needed, and
                // a silent pool made that look like a pre-build that never finished.
                if n > 0 && added == 0 {
                    self.note("the pre-build of the deepest keyframe finished; a machine had already shared the same reference");
                }
            }
            CEv::OwnProbe(r) => {
                if let Ok((_, log)) = &r {
                    let f = gpu_facts(log);
                    self.own_gpu = f.adapter.map(|adapter| GpuInfo { adapter, driver: f.driver.unwrap_or_default(), orbit_len_cap: f.orbit_len_cap.unwrap_or(0) });
                    if let Some(g) = &self.own_gpu {
                        self.note(&format!("this machine: {}", gpu_text(g)));
                    }
                }
                match r.and_then(|(png, _)| {
                    let dir = self.out.join("farm").join("probes");
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(dir.join("this-machine.png"), &png);
                    Probe::decode(&png)
                }) {
                    Ok(p) => self.own_probe = Some(Ok(p)),
                    Err(e) => {
                        self.note(&format!("this machine could not render the probe, so clients' pictures are not compared with it: {e}"));
                        self.own_probe = Some(Err(e));
                    }
                }
                let mut ids: Vec<ClientId> = self.conns.keys().copied().collect();
                ids.sort_unstable();
                for id in ids {
                    self.compare_probe(id);
                    self.compare_gpu(id);
                }
            }
            CEv::Msg { conn, msg } => return self.on_msg(conn, msg),
            CEv::FrameIn { conn, run, index, render_ms, tmp, bytes, sha256, reference } => {
                let name = self.conns.get(&conn).map(|c| c.name.clone()).unwrap_or_default();
                let Some(j) = self.job.as_mut() else {
                    let _ = std::fs::remove_file(&tmp);
                    return None;
                };
                let cmds = j.sched.step(Instant::now(), sched::Event::FrameVerified { client: conn, run, index, render_ms });
                for c in &cmds {
                    match c {
                        Command::Accept { index: i } if *i == index => {
                            let dest = j.manifest.frame_path(index);
                            // From the incoming folder, or from the shared drive (perhaps another drive).
                            let moved = move_file(&tmp, &dest);
                            if let Err(e) = moved {
                                eprintln!("fractadyne: frame {index}: could not move it into place: {e}");
                            } else {
                                let _ = j.manifest.record_done(&DoneRecord { index, bytes, sha256: sha256.clone(), machine: name.clone(), ms: render_ms, at_unix: unix_ms() / 1000, reference: reference.clone() });
                                if let Some(r) = &reference {
                                    *self.refs.entry(r.clone()).or_insert(0) += 1;
                                }
                                j.frame_bytes_ewma = Some(j.frame_bytes_ewma.map_or(bytes as f64, |e| 0.8 * e + 0.2 * bytes as f64));
                            }
                        }
                        Command::Discard { index: i } if *i == index => {
                            let _ = std::fs::remove_file(&tmp);
                        }
                        _ => {}
                    }
                }
                return self.exec(cmds);
            }
            CEv::FrameBad { conn, run, index, why, tmp } => {
                let name = self.conns.get(&conn).map(|c| c.name.clone()).unwrap_or_default();
                if let Some(j) = self.job.as_mut() {
                    if let Some(t) = tmp {
                        let q = j.manifest.quarantine_path(index, &name);
                        if let Some(d) = q.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        if move_file(&t, &q).is_err() {
                            let _ = std::fs::remove_file(&t);
                        }
                    }
                    let cmds = j.sched.step(Instant::now(), sched::Event::FrameBad { client: conn, run, index, why });
                    return self.exec(cmds);
                }
            }
            CEv::Closed { conn, why } => {
                if let Some(c) = self.conns.remove(&conn) {
                    if c.state == ConnState::Admitted {
                        self.note(&format!("{}: connection closed ({why})", c.name));
                        if let Some(j) = self.job.as_mut() {
                            let cmds = j.sched.step(Instant::now(), sched::Event::Left { client: conn, why: sched::LeaveKind::Left });
                            return self.exec(cmds);
                        }
                    } else if let Some((reason, strikes, _)) = c.diag.clone() {
                        // Closed before its diagnostics arrived: write what we have.
                        self.write_diag(&c, &reason, strikes, None);
                    }
                }
            }
        }
        None
    }

    fn on_hello(&mut self, conn: ClientId, h: Hello, fp: String, addr: String, out: mpsc::Sender<COut>, io: Arc<Io>) {
        let (ver, git) = build_identity();
        let refusal = if let Some(r) = admission_refusal(&h, ver, git, self.allow_dirty) {
            Some(r)
        } else {
            match self.pins.check(&h.name, &fp) {
                Pin::Changed { pinned } => Some(format!("\"{}\" changed identity (pinned {pinned}, now {fp}); remove its line from known-clients.toml at the controller if it was reinstalled", h.name)),
                Pin::New => {
                    let _ = self.pins.pin(&h.name, &fp);
                    None
                }
                Pin::Known => None,
            }
        };
        let ack = |verdict| {
            Msg::HelloAck(HelloAck {
                protocol: fractadyne_farm::PROTOCOL_VERSION,
                app_version: ver.into(),
                git: git.into(),
                name: self.name.clone(),
                verdict,
                link_sample_bytes: LINK_SAMPLE,
                gpu: self.own_gpu.clone(),
            })
        };
        if h.tunables != "stock" && refusal.is_none() {
            self.note(&format!("⚠ {} runs instrumented ({}) — allowed only because both ends run with --farm-allow-dirty", h.name, h.tunables));
        }
        match refusal {
            Some(r) => {
                self.note(&format!("refused {} ({addr}): {r}", h.name));
                let _ = out.send(COut::Msg(ack(Verdict::Refused(r))));
                let _ = out.send(COut::Close);
            }
            None => {
                self.note(&format!("{} ({addr}, {fp}) connected — checking", h.name));
                self.io.insert(conn, (h.name.clone(), io.clone()));
                let _ = out.send(COut::Msg(ack(Verdict::Admitted)));
                self.conns.insert(
                    conn,
                    Conn {
                        name: h.name,
                        addr,
                        out,
                        state: ConnState::Checking,
                        gpu_cap: None,
                        adapter: String::new(),
                        driver: String::new(),
                        on_share: false,
                        orbits_sent: Default::default(),
                        next_blob: 1000,
                        gpu_note: None,
                        gpu_compared: false,
                        job_sent: false,
                        last_hb: None,
                        link_mbps: None,
                        self_check: String::new(),
                        diag: None,
                        last_hb_at: None,
                        awaiting: 0,
                        probe: None,
                        probe_px: None,
                    },
                );
            }
        }
    }

    fn on_msg(&mut self, conn: ClientId, m: Msg) -> Option<i32> {
        match m {
            Msg::SelfCheck(s) => {
                let c = self.conns.get_mut(&conn)?;
                c.self_check = s.items.iter().map(|i| format!("{} {}: {}", if i.ok { "ok  " } else { "FAIL" }, i.name, i.detail)).collect::<Vec<_>>().join("; ");
                c.gpu_cap = s.gpu.as_ref().map(|g| g.orbit_len_cap).filter(|v| *v > 0);
                c.adapter = s.gpu.as_ref().map(|g| g.adapter.clone()).unwrap_or_default();
                c.driver = s.gpu.as_ref().map(|g| g.driver.clone()).unwrap_or_default();
                let kept = (c.adapter.clone(), c.driver.clone(), None);
                self.gpus.insert(c.name.clone(), kept);
                let name = c.name.clone();
                let summary = c.self_check.clone();
                if let Some(f) = s.items.iter().find(|i| i.hard && !i.ok) {
                    let why = format!("self-check failed — {}: {}", f.name, f.detail);
                    self.note(&format!("refused {name}: {why}"));
                    self.close(conn, Some(why));
                    return None;
                }
                self.note(&format!("{name} self-check: {summary}"));
                self.compare_gpu(conn);
                let awaiting = s.link_sample.is_some() as u8 + s.probe.is_some() as u8;
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.awaiting = awaiting;
                }
                if awaiting == 0 {
                    self.try_admit(conn);
                }
            }
            Msg::Heartbeat(h) => {
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.last_hb = Some(h.clone());
                    c.last_hb_at = Some(Instant::now());
                }
                if let Some(j) = self.job.as_mut() {
                    let now = Instant::now();
                    let mut cmds = j.sched.step(now, sched::Event::Heartbeat { client: conn, paused: h.activity == ClientActivity::Paused, frame: h.frame, frame_ms: h.frame_ms });
                    // Its run's reference build advanced: progress for the stall rule (this job's
                    // runs only; run numbers start again with each job).
                    if let (true, Some(run), Some(ms)) = (h.job_id.as_deref() == Some(j.job_id.as_str()), h.run_id, h.reference_work_ms) {
                        cmds.extend(j.sched.step(now, sched::Event::ReferenceWork { client: conn, run, ago: Duration::from_millis(ms) }));
                    }
                    return self.exec(cmds);
                }
            }
            Msg::FrameFailed(f) => {
                if let Some(j) = self.job.as_mut() {
                    let cmds = j.sched.step(Instant::now(), sched::Event::FrameFailed { client: conn, run: f.run_id, index: f.index, why: f.message });
                    return self.exec(cmds);
                }
            }
            Msg::RunAborted(r) => {
                let why = match r.reason {
                    AbortReason::UserCancel | AbortReason::Paused => sched::AbortKind::UserPaused,
                    AbortReason::Canceled => sched::AbortKind::Canceled,
                    AbortReason::DeviceLost | AbortReason::ChildCrash(_) => sched::AbortKind::Crashed,
                    AbortReason::Policy(w) => sched::AbortKind::Policy(w),
                };
                if let Some(j) = self.job.as_mut() {
                    let cmds = j.sched.step(Instant::now(), sched::Event::RunAborted { client: conn, run: r.run_id, why });
                    return self.exec(cmds);
                }
            }
            Msg::DiagReport(d) => {
                let pending = self.conns.get(&conn).and_then(|c| c.diag.clone());
                if let Some((reason, strikes, _)) = pending {
                    if let Some(c) = self.conns.get(&conn) {
                        self.write_diag(c, &reason, strikes, Some(&d));
                    }
                    if let Some(c) = self.conns.get_mut(&conn) {
                        c.diag = None;
                    }
                    self.close(conn, Some(format!("removed from the farm: {reason}")));
                }
            }
            Msg::Bye(b) => {
                let name = self.conns.get(&conn).map(|c| c.name.clone()).unwrap_or_default();
                self.note(&format!("{name} left: {}", b.reason));
            }
            Msg::FrameDone(f) if f.on_share => self.share_frame(conn, f),
            _ => {}
        }
        None
    }

    /// A frame a client wrote to the shared drive: checked where this machine sees it — size, the
    /// full SHA-256, PNG structure and dimensions — on a thread of its own (a 4K frame is a read of
    /// tens of MB), then handled exactly as a streamed one.
    fn share_frame(&mut self, conn: ClientId, f: FrameDone) {
        let Some(c) = self.conns.get_mut(&conn) else { return };
        let name = c.name.clone();
        let first = !c.on_share;
        c.on_share = true;
        let (Some(root), Some(j)) = (&self.share_root, &self.job) else {
            let _ = self.ev_tx.send(CEv::FrameBad { conn, run: f.run_id, index: f.index, why: "a frame on a shared drive this job does not use".into(), tmp: None });
            return;
        };
        let dir = match fractadyne_farm::names::share_dir(root, &j.job_id, &name) {
            Ok(d) => d,
            Err(e) => {
                let _ = self.ev_tx.send(CEv::FrameBad { conn, run: f.run_id, index: f.index, why: e, tmp: None });
                return;
            }
        };
        if first {
            self.note(&format!("{name} writes its frames to the shared drive ({})", dir.display()));
        }
        let path = dir.join(fractadyne_farm::names::unit_file_name(j.manifest.job.kind, &self.res.4, f.index));
        let unit = self.check.clone();
        let tx = self.ev_tx.clone();
        std::thread::spawn(move || {
            let check = || -> Result<(), String> {
                let data = std::fs::read(&path).map_err(|e| format!("cannot read it on the shared drive: {e}"))?;
                if data.len() as u64 != f.blob.len {
                    return Err(format!("{} bytes on the shared drive where the client announced {}", data.len(), f.blob.len));
                }
                if fractadyne_farm::sha256_hex(&data) != f.blob.sha256 {
                    return Err("its SHA-256 on the shared drive does not match what the client announced".into());
                }
                drop(data);
                unit.check(&path, f.index)
            };
            let ev = match check() {
                Ok(()) => CEv::FrameIn { conn, run: f.run_id, index: f.index, render_ms: f.render_ms, tmp: path, bytes: f.blob.len, sha256: f.blob.sha256, reference: f.reference },
                Err(why) => {
                    let exists = path.exists();
                    CEv::FrameBad { conn, run: f.run_id, index: f.index, why, tmp: exists.then_some(path) }
                }
            };
            let _ = tx.send(ev);
        });
    }

    /// A reference orbit into the farm's pool (from a client, or the pre-build): verified by its
    /// own digest, named from its own header, kept in `farm/orbits/` unless a longer one of the same
    /// identity is there, then sent to every other machine on the job. True when it joined the pool.
    fn pool_add(&mut self, from: Option<ClientId>, tmp: &Path) -> bool {
        let bytes = match std::fs::read(tmp) {
            Ok(b) => b,
            Err(_) => return false,
        };
        let who = from.and_then(|c| self.conns.get(&c)).map_or("this machine (the pre-build)".to_string(), |c| c.name.clone());
        let Some((name, h)) = orbit_file_name(&bytes) else {
            let _ = std::fs::remove_file(tmp);
            self.note(&format!("a reference orbit from {who} did not verify; ignored"));
            return false;
        };
        let id = h.key_id();
        if self.pool.iter().any(|(i, _, len)| *i == id && *len >= bytes.len() as u64) {
            let _ = std::fs::remove_file(tmp);
            return false;
        }
        let dir = self.out.join("farm").join("orbits");
        let dest = dir.join(&name);
        if std::fs::create_dir_all(&dir).and_then(|()| move_file(tmp, &dest)).is_err() {
            return false;
        }
        self.pool.retain(|(i, _, _)| *i != id);
        self.pool.push((id, dest, bytes.len() as u64));
        self.note(&format!("{who} shared a reference orbit: {} iterations at {} bits ({:.1} MB)", h.orbit_len, h.prec, bytes.len() as f64 / 1e6));
        // A replaced (longer) orbit goes out again; everyone else gets it now.
        for c in self.conns.values_mut() {
            c.orbits_sent.remove(&id);
        }
        if let Some(f) = from {
            if let Some(c) = self.conns.get_mut(&f) {
                c.orbits_sent.insert(id);
            }
        }
        let ids: Vec<ClientId> = self.conns.iter().filter(|(_, c)| c.job_sent && c.state == ConnState::Admitted).map(|(&i, _)| i).collect();
        for c in ids {
            self.push_pool(c);
        }
        true
    }

    /// Send a client the pool's orbits it does not have — where the link carries one in under two
    /// minutes (design §8: transfer must beat building; every pooled orbit took over a second, and
    /// the deep ones take minutes to hours).
    fn push_pool(&mut self, conn: ClientId) {
        let Some(job_id) = self.job.as_ref().map(|j| j.job_id.clone()) else { return };
        if !self.sharing {
            return;
        }
        let entries: Vec<(u64, PathBuf, u64)> = self.pool.clone();
        let Some(c) = self.conns.get_mut(&conn) else { return };
        for (id, path, len) in entries {
            if c.orbits_sent.contains(&id) {
                continue;
            }
            if c.link_mbps.is_some_and(|m| len as f64 * 8.0 / (m.max(0.1) * 1e6) > 120.0) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            c.orbits_sent.insert(id);
            let blob_id = c.next_blob;
            c.next_blob += 1;
            let blob = BlobAnnounce { id: blob_id, len: bytes.len() as u64, sha256: fractadyne_farm::sha256_hex(&bytes) };
            let _ = c.out.send(COut::Msg(Msg::OrbitPush(OrbitBlob { job_id: job_id.clone(), blob })));
            let _ = c.out.send(COut::Blob(blob_id, Arc::new(bytes)));
        }
    }

    /// Render the deepest keyframe here, in a cache of its own, to put its reference in the pool
    /// while the clients start at the shallow end (design §8: "the controller pre-builds the
    /// deepest keyframe's reference and offers it first").
    fn start_prebuild(&mut self, cfg_dir: &Path) {
        let Some((frame, zoom)) = self.deepest else { return };
        let (w, h, fps, ss, prefix, _) = self.res.clone();
        let dir = self.out.join("farm").join("prebuild");
        let _ = std::fs::remove_dir_all(&dir);
        let cache = dir.join("cfg");
        if std::fs::create_dir_all(&cache).is_err() || std::fs::copy(cfg_dir.join("session.toml"), cache.join("session.toml")).is_err() {
            return;
        }
        let mut a: Vec<String> = vec![
            "--render-tour".into(),
            self.tour.to_string_lossy().into_owned(),
            "--out".into(),
            dir.join("frames").to_string_lossy().into_owned(),
            "--frames".into(),
            format!("{frame}..{}", frame + 1),
            "--size".into(),
            format!("{w}x{h}"),
            "--fps".into(),
            format!("{fps}"),
            "--ss".into(),
            ss.to_string(),
            "--prefix".into(),
            prefix,
            "--farm-child".into(),
            "--orbit-cache".into(),
            "-y".into(),
        ];
        if let Some(cap) = self.job.as_ref().and_then(|j| j.orbit_len_cap) {
            a.push("--set".into());
            a.push(format!("ORBIT_LEN_CAP={cap}"));
        }
        let anchors = self.out.join("farm").join("anchors.toml");
        if anchors.exists() {
            a.push("--norm-anchors".into());
            a.push(anchors.to_string_lossy().into_owned());
        }
        self.note(&format!("pre-building the reference of the deepest keyframe (frame {frame}, 1e{zoom:.0}×) on this machine, to share"));
        let tx = self.ev_tx.clone();
        std::thread::spawn(move || {
            let paths = match spawn_child(&a, &cache) {
                Ok(mut child) => {
                    let tail = Arc::new(std::sync::Mutex::new(VecDeque::new()));
                    pump_child(&mut child, |_| {}, tail, 20);
                    let _ = child.wait();
                    std::fs::read_dir(cache.join(crate::refcache_persist::DIR_NAME))
                        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == crate::refcache_persist::ENTRY_EXT)).collect())
                        .unwrap_or_default()
                }
                Err(_) => Vec::new(),
            };
            let _ = tx.send(CEv::Prebuilt(paths));
        });
    }

    /// A machine's GPU class, for the scheduler (a held shot stays on one) and the window's letters:
    /// its adapter, its driver AND its probe's pixels. ⛔A matching probe cannot show that two GPUs
    /// render alike: the RX 6800 XT under Linux (RADV) matched an RTX 3080's probe exactly at 1e30,
    /// and still differed on up to 6.6% of a frame at 2.37e4000 (2026-10-05). So a different adapter
    /// or driver is always another class, and the probe only splits machines that look the same.
    fn gpu_class(&self, conn: ClientId) -> Option<String> {
        let c = self.conns.get(&conn)?;
        self.class_by_name(&c.name, Some(c))
    }

    /// [`Self::gpu_class`] by machine name: the live connection's GPU while it is connected, and
    /// what was kept of it by name once it has gone (a removed or departed machine keeps its letter).
    fn class_by_name(&self, name: &str, live: Option<&Conn>) -> Option<String> {
        let digest = self.probes.get(name).map(|(d, _)| d.as_str());
        let (adapter, driver) = live
            .filter(|c| !c.adapter.is_empty())
            .map(|c| (c.adapter.clone(), c.driver.clone()))
            .or_else(|| self.gpus.get(name).map(|g| (g.0.clone(), g.1.clone())))
            .unwrap_or_default();
        if digest.is_none() && adapter.is_empty() {
            return None;
        }
        Some(class_key(digest.unwrap_or(""), &adapter, &driver))
    }

    /// This machine's own class ([`Self::gpu_class`]), once its probe and GPU are known.
    fn own_class(&self) -> Option<String> {
        let Some(Ok(own)) = &self.own_probe else { return None };
        let g = self.own_gpu.as_ref()?;
        Some(class_key(&own.digest, &g.adapter, &g.driver))
    }

    /// One of the self-check's blobs arrived; admit once none is outstanding.
    fn blob_arrived(&mut self, conn: ClientId) {
        let ready = self.conns.get_mut(&conn).is_some_and(|c| {
            c.awaiting = c.awaiting.saturating_sub(1);
            c.awaiting == 0
        });
        if ready {
            self.try_admit(conn);
        }
    }

    /// Say, once, how a machine's GPU differs from this machine's (model, API or driver), as soon as
    /// both are known. This machine's own GPU is the reference — what a single-machine render of
    /// the job would have used.
    fn compare_gpu(&mut self, conn: ClientId) {
        let Some(own) = self.own_gpu.clone() else { return };
        let Some(c) = self.conns.get_mut(&conn) else { return };
        if c.gpu_compared || c.adapter.is_empty() {
            return;
        }
        c.gpu_compared = true;
        let theirs = GpuInfo { adapter: c.adapter.clone(), driver: c.driver.clone(), orbit_len_cap: 0 };
        let Some(d) = gpu_difference(&own, &theirs) else { return };
        // The words only: the window puts this machine's GPU above the list, and each machine's
        // own adapter and driver beside its note.
        c.gpu_note = Some(d.words().to_string());
        let n = c.name.clone();
        if let Some(e) = self.gpus.get_mut(&n) {
            e.2 = c.gpu_note.clone();
        }
        self.note(&format!(
            "⚠ {n} has {} — {n}: {}; this machine: {}. Its frames {} differ slightly from this machine's.",
            d.words(),
            gpu_text(&theirs),
            gpu_text(&own),
            if d == GpuDiff::Driver { "may" } else { "will" }
        ));
    }

    /// Compare a client's probe with this machine's, once both exist (design §9).
    fn compare_probe(&mut self, conn: ClientId) {
        let Some(Ok(own)) = &self.own_probe else { return };
        let Some(c) = self.conns.get(&conn) else { return };
        let (Some(p), None) = (&c.probe, c.probe_px) else { return };
        let n = c.name.clone();
        let total = own.w as u64 * own.h as u64;
        let Some(px) = own.differing_px(p) else {
            let why = format!("{n}: its probe is {}×{}, this machine's {}×{} — not compared", p.w, p.h, own.w, own.h);
            self.note(&why);
            return;
        };
        if let Some(c) = self.conns.get_mut(&conn) {
            c.probe_px = Some(px);
        }
        if let Some(e) = self.probes.get_mut(&n) {
            e.1 = Some(px);
        }
        // A matching probe on another GPU or driver is still another class (`gpu_class`): say so,
        // or the log reads as if the two render alike.
        let other_gpu = self.gpu_class(conn).is_some_and(|k| self.own_class().is_some_and(|own| own != k));
        if px == 0 && other_gpu {
            self.note(&format!(
                "{n}: probe identical to this machine's, but on a different GPU or driver — another GPU class: its frames can still differ slightly (a matching probe cannot show that two GPUs render alike at every depth)"
            ));
        } else if px == 0 {
            self.note(&format!("{n}: probe identical to this machine's"));
        } else {
            self.note(&format!(
                "{n}: probe differs from this machine's in {px} of {total} pixels — another GPU class; its frames will differ slightly from this machine's (design §9)"
            ));
        }
    }

    fn try_admit(&mut self, conn: ClientId) {
        let Some(c) = self.conns.get(&conn) else { return };
        if c.state != ConnState::Checking {
            return;
        }
        let (name, cap, mbps) = (c.name.clone(), c.gpu_cap, c.link_mbps);
        if let (Some(j), Some(cap)) = (&self.job, cap) {
            let job_cap = j.orbit_len_cap;
            if job_cap.is_some_and(|jc| cap < jc) {
                let why = format!("this GPU holds {cap} reference samples; the running job uses {} — it can join the next job", job_cap.unwrap_or(0));
                self.note(&format!("refused {name}: {why}"));
                self.close(conn, Some(why));
                return;
            }
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.state = ConnState::Admitted;
        }
        self.note(&format!("{name} admitted{}", mbps.map_or(String::new(), |m| format!(" (link {m:.0} Mb/s)"))));
        let class = self.gpu_class(conn);
        if let Some(j) = self.job.as_mut() {
            j.sched.set_class(conn, class);
            let cmds = j.sched.step(Instant::now(), sched::Event::Joined { client: conn, name });
            let _ = self.exec(cmds);
        }
    }

    /// Start the job once enough clients are admitted: the orbit cap, the anchors, the bundle, the
    /// manifest (resume), the scheduler.
    fn start_job(&mut self) -> Result<Option<i32>, String> {
        let (w, h, fps, ss, prefix, frames) = self.res.clone();
        let admitted: Vec<ClientId> = self.conns.iter().filter(|(_, c)| c.state == ConnState::Admitted).map(|(&id, _)| id).collect();
        let cap = admitted.iter().filter_map(|id| self.conns[id].gpu_cap).min();
        if let Some(cap) = cap {
            let who = admitted.iter().find(|id| self.conns[*id].gpu_cap == Some(cap)).map(|id| self.conns[id].name.clone()).unwrap_or_default();
            self.note(&format!("reference-orbit cap for this job: {cap} samples (set by {who}, the smallest among the farm)"));
        }
        let cfg_dir = self.out.join("farm").join("controller-cfg");
        let _ = std::fs::remove_dir_all(&cfg_dir);
        write_session(&cfg_dir, &self.settings)?;
        let anchors = if self.normalize {
            let path = self.out.join("farm").join("anchors.toml");
            self.note("measuring the normalize anchors on this machine, once for every client…");
            self.preparing = true;
            self.print_status(None);
            let mut a: Vec<String> = vec![
                "--render-tour".into(),
                self.tour.to_string_lossy().into_owned(),
                "--dump-norm-anchors".into(),
                path.to_string_lossy().into_owned(),
                "--size".into(),
                format!("{w}x{h}"),
                "--fps".into(),
                format!("{fps}"),
                "--ss".into(),
                ss.to_string(),
                "--prefix".into(),
                prefix.clone(),
                "--farm-child".into(),
            ];
            if let Some(cap) = cap {
                a.push("--set".into());
                a.push(format!("ORBIT_LEN_CAP={cap}"));
            }
            let mut child = spawn_child(&a, &cfg_dir)?;
            let tail = Arc::new(std::sync::Mutex::new(VecDeque::new()));
            pump_child(&mut child, |_| {}, tail.clone(), 40);
            let st = child.wait().map_err(|e| e.to_string())?;
            if !st.success() {
                let t: Vec<String> = tail.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
                return Err(format!("measuring the normalize anchors failed: {}", t.join(" | ")));
            }
            self.preparing = false;
            Some(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
        } else {
            None
        };
        let bundle = Bundle {
            name: self.tour_name.clone(),
            script: self.script_text.clone(),
            settings: self.settings.clone(),
            anchors: anchors.clone(),
            orbit_len_cap: cap,
            width: w,
            height: h,
            fps,
            ss,
            prefix: prefix.clone(),
            frames,
            share: self.share_root.is_some(),
            sharing: self.sharing,
            strips: self.strips.as_ref().map(|s| s.job.clone()),
        };
        let bundle_bytes = serde_json::to_vec(&bundle).map_err(|e| e.to_string())?;
        let settings_key = format!("{}|cap={}", serde_json::to_string(&self.settings).map_err(|e| e.to_string())?, cap.map_or("-".into(), |c| c.to_string()));
        let (ver, git) = build_identity();
        let ident = match &self.strips {
            // A zoom video's strips: the dive (its manifest) where a tour has its script. The
            // assembly's options are not part of it — another speed or frame rate reuses the strips.
            Some(s) => JobIdentity::strips(&self.tour_name, &s.job.manifest, &settings_key, ver, git, (w, h), frames, unix_ms() / 1000),
            None => JobIdentity::new(
                &self.tour_name,
                &self.tour.to_string_lossy(),
                &self.script_text,
                &settings_key,
                anchors.as_deref(),
                ver,
                git,
                (w, h),
                fps,
                ss,
                &prefix,
                frames,
                unix_ms() / 1000,
            ),
        };
        let job_id = ident.job_id.clone();
        // A unit on disk with no record (a strip a single machine's `--keep-strips` render left in
        // the folder, a frame of a plain `--render-tour --resume`) is kept if it passes its check.
        let (unit, kind) = (self.check.clone(), ident.kind);
        let adopt = move |p: &Path| {
            let index = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.rsplit_once('_')).and_then(|(_, r)| r.split('.').next()?.parse::<u64>().ok());
            index.is_some_and(|i| p.extension().is_some_and(|e| e == kind.ext()) && unit.check(p, i).is_ok())
        };
        let (manifest, resume) = Manifest::open(&self.out, ident, &adopt)?;
        for (at, s) in self.early_notes.borrow_mut().drain(..) {
            let _ = manifest.record_event(at, &s);
        }
        if !resume.done.is_empty() || !resume.lost.is_empty() || resume.partials_removed > 0 {
            self.note(&format!(
                "resuming job {job_id}: {} of {frames} {}s already done ({} adopted), {} to render again, {} unfinished write(s) removed",
                resume.done.len(),
                if self.strips.is_some() { "strip" } else { "frame" },
                resume.adopted.len(),
                resume.lost.len(),
                resume.partials_removed
            ));
        }
        let mut cfg = sched::Config::new(frames);
        // A deep strip is minutes of work (and a run's first pays the dive's reference): a strip
        // run is reassigned only after 15 minutes without one, unless `--stall` says otherwise.
        if self.strips.is_some() {
            cfg.stall_floor = cfg.stall_floor.max(Duration::from_secs(900));
        }
        cfg.priority = self.priority.clone();
        if self.strips.is_none() && !cfg.priority.is_empty() {
            self.note("deepest frames first: each run is a stretch of one dive around its deepest frames still free");
        }
        if let Some(s) = number::<u32>(&self.args, "--strikes") {
            cfg.strikes_to_remove = s.max(1);
        }
        if let Some(s) = number::<u64>(&self.args, "--stall") {
            cfg.stall_floor = Duration::from_secs(s.max(1));
        }
        cfg.deadline = number::<u64>(&self.args, "--deadline").map(Duration::from_secs);
        if let Some(n) = number::<u64>(&self.args, "--first-run") {
            cfg.first_run = n.max(1);
        }
        (cfg.no_start, cfg.holds) = self.layout.clone();
        let (dissolve, held) = (cfg.no_start.iter().filter(|b| **b).count(), cfg.holds.len());
        if dissolve > 0 || held > 0 {
            self.note(&format!("{dissolve} mid-dissolve frame(s) no run starts at; {held} held shot(s) kept to one GPU class"));
        }
        let mut sched = Scheduler::new(cfg, &resume.done);
        let bundle_sha = fractadyne_farm::sha256_hex(&bundle_bytes);
        let mut cmds = Vec::new();
        if self.pause_at_start {
            cmds.extend(sched.step(Instant::now(), sched::Event::Pause));
        }
        for id in &admitted {
            sched.set_class(*id, self.gpu_class(*id));
            cmds.extend(sched.step(Instant::now(), sched::Event::Joined { client: *id, name: self.conns[id].name.clone() }));
        }
        self.job = Some(Job { manifest, sched, bundle: Arc::new(bundle_bytes), bundle_sha, job_id: job_id.clone(), orbit_len_cap: cap, frame_bytes_ewma: None });
        self.note(&format!("job {job_id} started with {} client(s)", admitted.len()));
        if self.prebuild {
            self.start_prebuild(&cfg_dir);
        }
        // `Some(code)`: already finished — a resume of a complete job, which `exec` has finished
        // (once: `periodic` used to finish it a second time, printing "complete" twice).
        Ok(self.exec(cmds))
    }

    /// Carry out the scheduler's commands. `Some(code)` = the job is over.
    fn exec(&mut self, cmds: Vec<Command>) -> Option<i32> {
        let out = self.exec_inner(cmds);
        for c in std::mem::take(&mut self.push_pool_after) {
            self.push_pool(c);
        }
        out
    }

    fn exec_inner(&mut self, cmds: Vec<Command>) -> Option<i32> {
        for c in cmds {
            match c {
                Command::Assign { client, run, start, end } => {
                    if self.conns.get(&client).is_some_and(|c| !c.job_sent) {
                        // Sent after its bundle (below), before anything else: the farm's orbits.
                        self.push_pool_after.push(client);
                    }
                    let Some(j) = &self.job else { continue };
                    let job_id = j.job_id.clone();
                    let (bundle, sha) = (j.bundle.clone(), j.bundle_sha.clone());
                    if let Some(conn) = self.conns.get_mut(&client) {
                        if !conn.job_sent {
                            conn.job_sent = true;
                            let _ = conn.out.send(COut::Msg(Msg::JobOpen(JobOpen { job_id: job_id.clone(), name: self.tour_name.clone(), bundle: BlobAnnounce { id: 1, len: bundle.len() as u64, sha256: sha } })));
                            let _ = conn.out.send(COut::Blob(1, bundle));
                        }
                        let _ = conn.out.send(COut::Msg(Msg::Assign(Assign { job_id, run_id: run, start, end })));
                    }
                }
                Command::Cancel { client, run, reason } => {
                    if let Some(j) = &self.job {
                        self.send(client, Msg::Cancel(Cancel { job_id: j.job_id.clone(), run_id: run, reason, from: None }));
                    }
                }
                Command::Trim { client, run, from } => {
                    if let Some(j) = &self.job {
                        self.send(client, Msg::Cancel(Cancel { job_id: j.job_id.clone(), run_id: Some(run), reason: CancelReason::Reassigned, from: Some(from) }));
                    }
                }
                Command::Accept { .. } | Command::Discard { .. } => {}
                // Its held shot moved to a faster GPU class, which renders it again: the file goes
                // now, so a resume after a crash renders it too rather than keep the old class's copy
                // in a still that must come from one (`done.jsonl` records the new copy when it comes).
                Command::Redo { index } => {
                    if let Some(j) = &self.job {
                        let _ = std::fs::remove_file(j.manifest.frame_path(index));
                    }
                }
                Command::Remove { client, reason, strikes } => {
                    if let Some(c) = self.conns.get_mut(&client) {
                        let name = c.name.clone();
                        c.diag = Some((reason.clone(), strikes, Instant::now()));
                        c.state = ConnState::Closing;
                        let _ = c.out.send(COut::Msg(Msg::DiagRequest(DiagRequest { items: vec![DiagItem::ChildLog, DiagItem::Handshake, DiagItem::Heartbeats] })));
                        // The notification: loud, in the console, the log and the event file.
                        self.note(&format!("⚠⚠ REMOVED {name}: {reason} — its diagnostics are being collected into {}", self.out.join("farm").join("diag").display()));
                        eprintln!("\x07"); // the terminal bell: a removal is worth a sound
                    }
                }
                Command::Drop { client, reason } => {
                    self.close(client, None);
                    let name = self.conns.get(&client).map(|c| c.name.clone()).unwrap_or_default();
                    crate::diag::log_line("farm", &format!("dropped {name}: {reason}"));
                }
                Command::Note(s) => self.note(&s),
                Command::Done { failed } => return Some(self.finish(&failed)),
            }
        }
        None
    }

    fn write_diag(&self, c: &Conn, reason: &str, strikes: u32, report: Option<&DiagReport>) {
        let Some(j) = &self.job else { return };
        let dir = j.manifest.diag_dir(&c.name, unix_ms() / 1000);
        let _ = std::fs::create_dir_all(&dir);
        let identity = format!(
            "name = {:?}\naddress = {:?}\nadapter = {:?}\ndriver = {:?}\norbit_len_cap = {}\nlink_mbps = {}\nprobe_px = {}\nreason = {:?}\nstrikes = {strikes}\nself_check = {:?}\n",
            c.name,
            c.addr,
            c.adapter,
            c.driver,
            c.gpu_cap.unwrap_or(0),
            c.link_mbps.map_or("unknown".into(), |m| format!("{m:.1}")),
            c.probe_px.map_or("\"not compared\"".into(), |p| p.to_string()),
            reason,
            c.self_check
        );
        let _ = std::fs::write(dir.join("identity.toml"), identity);
        if let Some(r) = report {
            for (item, text) in &r.items {
                let file = match item {
                    DiagItem::ChildLog => "child-log.txt",
                    DiagItem::Handshake => "handshake.txt",
                    DiagItem::Heartbeats => "heartbeats.jsonl",
                };
                let _ = std::fs::write(dir.join(file), text);
            }
        } else {
            let _ = std::fs::write(dir.join("child-log.txt"), "(the client did not send its diagnostics before disconnecting)\n");
        }
        // Its events, and the frames it sent that failed verification.
        if let Ok(ev) = std::fs::read_to_string(j.manifest.farm_dir().join("events.jsonl")) {
            let mine: Vec<&str> = ev.lines().filter(|l| l.contains(&c.name)).collect();
            let _ = std::fs::write(dir.join("events.jsonl"), mine.join("\n"));
        }
        let bad = j.manifest.farm_dir().join("bad");
        if let Ok(rd) = std::fs::read_dir(&bad) {
            let safe: String = c.name.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' }).collect();
            let mine = format!(".{safe}.{}", j.manifest.job.kind.ext());
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.contains(&mine) {
                    let _ = std::fs::copy(e.path(), dir.join(&n));
                }
            }
        }
        self.note(&format!("diagnostics for {} written to {}", c.name, dir.display()));
    }

    fn finish(&mut self, failed: &[u64]) -> i32 {
        let Some(j) = &self.job else { return 2 };
        // The job's folders on the shared drive, once empty (every frame moved into place).
        if let Some(root) = &self.share_root {
            let job_dir = root.join("fractadyne-farm").join(&j.job_id);
            if let Ok(rd) = std::fs::read_dir(&job_dir) {
                for e in rd.flatten() {
                    // What a client folder still holds is not a frame of the deliverable — those
                    // were moved out — but the render's status file, and copies never accepted (a
                    // removed client's last frame, a late duplicate): this job's scratch space.
                    // (A strip job's client folder also holds the dive's manifest.)
                    let prefix = format!("{}_", self.res.4);
                    let ext = format!(".{}", j.manifest.job.kind.ext());
                    if let Ok(files) = std::fs::read_dir(e.path()) {
                        for f in files.flatten() {
                            let n = f.file_name().to_string_lossy().into_owned();
                            let scratch = n == "render-status.txt" || n == ".write-test" || (self.strips.is_some() && n == crate::expmap_render::MANIFEST);
                            if scratch || (n.starts_with(&prefix) && (n.ends_with(ext.as_str()) || n.ends_with(".part"))) {
                                let _ = std::fs::remove_file(f.path());
                            }
                        }
                    }
                    let _ = std::fs::remove_dir(e.path());
                }
            }
            let _ = std::fs::remove_dir(&job_dir);
        }
        let ids: Vec<ClientId> = self.conns.keys().copied().collect();
        for id in ids {
            self.send(id, Msg::JobClose(JobClose { job_id: j.job_id.clone() }));
        }
        let elapsed = self.started.elapsed().as_secs_f64();
        self.write_status();
        let snap = j.sched.snapshot();
        let r = |k: &str| self.refs.get(k).copied().unwrap_or(0);
        self.note(&format!(
            "references: {} built fresh, {} from the orbit cache (the farm's shared orbits included), {} reused, {} frames with none new; {} orbit(s) shared",
            r("fresh"),
            r("cache"),
            r("reused"),
            r("none"),
            self.pool.len()
        ));
        let word = j.manifest.job.kind.word();
        let msg = if failed.is_empty() {
            format!("Farm render complete: {} {word}s in {:.1}s → {}", snap.frames, elapsed, self.out.display())
        } else if self.stopped {
            format!("Stopped: {} of {} {word}s done — run again on the same folder to resume", snap.done, snap.frames)
        } else {
            format!(
                "Farm render finished with {} {word}(s) not rendered ({:?}{}) — run again on the same folder to resume",
                failed.len(),
                &failed[..failed.len().min(10)],
                if failed.len() > 10 { ", …" } else { "" }
            )
        };
        self.note(&msg);
        // Let the JobClose messages go out before the process ends.
        std::thread::sleep(Duration::from_millis(300));
        if failed.is_empty() {
            0
        } else if self.stopped {
            4
        } else {
            3
        }
    }

    /// Every strip of a zoom video is in: assemble the video on this machine — `--assemble DIR
    /// --out F` with the command's own assembly options, as a child in this machine's OWN
    /// configuration, so it is colored as the session is (a single machine's render reads the same
    /// session) — and pass its progress on. Then the strips go, unless they were to be kept. Exit 0;
    /// 1 when the video could not be made (the strips stay, and `--assemble DIR` makes it from them);
    /// 4 when the window stopped it.
    fn assemble(&mut self, ev: &mpsc::Receiver<CEv>) -> i32 {
        let Some(s) = &self.strips else { return 0 };
        let (video, temporary) = (s.video.clone(), s.temporary);
        let mut a: Vec<String> = vec!["--assemble".into(), self.out.to_string_lossy().into_owned(), "--out".into(), video.to_string_lossy().into_owned()];
        for (flag, takes_value) in ASSEMBLY_FLAGS {
            if let Some(i) = self.args.iter().position(|x| x == flag) {
                a.push(flag.to_string());
                if takes_value {
                    if let Some(v) = self.args.get(i + 1) {
                        a.push(v.clone());
                    }
                }
            }
        }
        self.note(&format!("every strip is in — assembling {} on this machine", video.display()));
        self.assembling = Some(String::new());
        self.print_status(None);
        let mut child = match spawn_child_here(&a) {
            Ok(c) => c,
            Err(e) => {
                self.assembling = None;
                self.note(&format!("the video could not be assembled: {e}"));
                return 1;
            }
        };
        let (tx, rx) = mpsc::channel::<String>();
        let tail = Arc::new(std::sync::Mutex::new(VecDeque::new()));
        pump_child(&mut child, move |l| { let _ = tx.send(l); }, tail.clone(), 40);
        let relay = |me: &mut Self| {
            for l in rx.try_iter() {
                // The assembly's own lines, as a single machine's render prints them (the Render
                // zoom video window reads `frame K/N`).
                println!("{l}");
                if l.trim_start().starts_with("frame ") {
                    me.assembling = Some(l.trim().to_string());
                }
            }
        };
        let status = loop {
            relay(self);
            // The window's stop (or its going away) stops the assembly too.
            for e in ev.try_iter() {
                if let CEv::Cmd(c) = e {
                    if matches!(c.as_deref().map(ControllerCommand::parse), None | Some(Some(ControllerCommand::Stop))) && !self.stopped {
                        self.stopped = true;
                        let _ = child.kill();
                    }
                }
            }
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {}
                Err(_) => break None,
            }
            if self.last_ui.elapsed() >= Duration::from_secs(1) {
                self.print_status(None);
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        std::thread::sleep(Duration::from_millis(100)); // let the pumps drain
        relay(self);
        self.assembling = None;
        if self.stopped {
            self.note(&format!("stopped while assembling — the strips are kept in {}: run again to make the video", self.out.display()));
            return 4;
        }
        if !status.is_some_and(|st| st.success()) {
            let t: Vec<String> = tail.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
            self.note(&format!(
                "the video could not be assembled ({}) — the strips are in {}: `fractadyne --assemble {} --out {}` makes it from them",
                fractadyne_farm::proto::tail(&t.join(" | "), 400),
                self.out.display(),
                self.out.display(),
                video.display()
            ));
            return 1;
        }
        if temporary {
            // Only what this job put there: its strips, the manifest, its farm state.
            if let Ok(rd) = std::fs::read_dir(&self.out) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if (n.starts_with("strip_") && n.ends_with(".exr")) || n == crate::expmap_render::MANIFEST {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            let _ = std::fs::remove_dir_all(self.out.join("farm"));
            let _ = std::fs::remove_dir(&self.out);
        }
        self.note(&format!("Zoom video complete → {}", video.display()));
        0
    }

    /// Ticks, keepalives, status, metrics, the storage monitor, diagnostics timeouts, job start.
    fn periodic(&mut self) -> Option<i32> {
        let now = Instant::now();
        if self.ui && (now.duration_since(self.last_ui) >= Duration::from_secs(1) || self.last_phase != Some(self.phase())) {
            self.print_status(None);
        }
        if self.job.is_none() {
            let admitted = self.conns.values().filter(|c| c.state == ConnState::Admitted).count();
            if admitted >= self.min_clients {
                match self.start_job() {
                    Err(e) => {
                        eprintln!("fractadyne: farm: {e}");
                        return Some(2);
                    }
                    Ok(Some(code)) => return Some(code),
                    Ok(None) => {}
                }
                if self.job.as_ref().is_some_and(|j| j.sched.is_finished()) {
                    return Some(self.finish(&[]));
                }
            }
        }
        if now.duration_since(self.last_keepalive) >= Duration::from_secs(5) {
            self.last_keepalive = now;
            for c in self.conns.values() {
                let _ = c.out.send(COut::Msg(Msg::Keepalive));
            }
        }
        // Removals whose diagnostics never came.
        let overdue: Vec<ClientId> = self.conns.iter().filter(|(_, c)| c.diag.as_ref().is_some_and(|d| now.duration_since(d.2) > Duration::from_secs(5))).map(|(&id, _)| id).collect();
        for id in overdue {
            let Some((reason, strikes, _)) = self.conns.get(&id).and_then(|c| c.diag.clone()) else { continue };
            if let Some(c) = self.conns.get(&id) {
                self.write_diag(c, &reason, strikes, None);
            }
            if let Some(c) = self.conns.get_mut(&id) {
                c.diag = None;
            }
            self.close(id, Some(format!("removed from the farm: {reason}")));
        }
        self.job.as_ref()?;
        if now.duration_since(self.last_tick) >= Duration::from_secs(1) {
            self.last_tick = now;
            let cmds = self.job.as_mut()?.sched.step(now, sched::Event::Tick);
            if let Some(code) = self.exec(cmds) {
                return Some(code);
            }
        }
        if now.duration_since(self.last_status) >= Duration::from_secs(2) {
            self.last_status = now;
            self.write_status();
        }
        if now.duration_since(self.last_metrics) >= Duration::from_secs(10) {
            self.last_metrics = now;
            if let Some(code) = self.metrics_and_storage(now) {
                return Some(code);
            }
        }
        None
    }

    fn write_status(&self) {
        let Some(j) = &self.job else { return };
        let s = j.sched.snapshot();
        let mut t = format!(
            "# Rewritten every 2 s by the farm controller.\njob = {:?}\nname = {:?}\nframes = {}\ndone = {}\nassigned = {}\npending = {}\nfailed = {}\npaused = {}\nwaiting_for_space = {}\nfinished = {}\nelapsed_s = {:.0}\n",
            j.job_id, self.tour_name, s.frames, s.done, s.assigned, s.pending, s.failed, s.paused, s.storage_low, s.finished, self.started.elapsed().as_secs_f64()
        );
        for c in &s.clients {
            let conn = self.conns.get(&c.id);
            t.push_str(&format!(
                "\n[[machine]]\nname = {:?}\nstate = \"{:?}\"\nframes_done = {}\nstrikes = {}\nms_per_frame = {}\nruns = {:?}\nadapter = {:?}\ndriver = {:?}\n",
                c.name,
                c.state,
                c.frames_done,
                c.strikes,
                c.ewma_ms.map_or(0.0, |m| m.round()),
                c.runs.iter().map(|r| format!("{}..{}", r.1, r.2)).collect::<Vec<_>>(),
                conn.map(|c| c.adapter.clone()).unwrap_or_default(),
                conn.map(|c| c.driver.clone()).unwrap_or_default()
            ));
        }
        let _ = j.manifest.write_status(&t);
    }

    fn metrics_and_storage(&mut self, now: Instant) -> Option<i32> {
        let j = self.job.as_ref()?;
        let s = j.sched.snapshot();
        let (bin, bout): (u64, u64) = self.io.values().fold((0, 0), |(a, b), (_, io)| (a + io.bytes_in.load(Ordering::Relaxed), b + io.bytes_out.load(Ordering::Relaxed)));
        let (pdone, pin, pout, pt) = self.metrics_prev;
        let dt = now.duration_since(pt).as_secs_f64().max(1e-3);
        let fps = (s.done.saturating_sub(pdone)) as f64 / dt;
        let (kin, kout) = (bin.saturating_sub(pin) as f64 / 1024.0 / dt, bout.saturating_sub(pout) as f64 / 1024.0 / dt);
        self.metrics_prev = (s.done, bin, bout, now);
        let free = crate::sysinfo::free_disk_bytes(&self.out);
        let frame_bytes = j.frame_bytes_ewma.unwrap_or(0.0);
        let need = (s.pending + s.assigned) as f64 * frame_bytes;
        let remaining = s.frames - s.done - s.failed;
        let eta = if fps > 0.0 { remaining as f64 / fps } else { f64::NAN };
        let machines: Vec<serde_json::Value> = s
            .clients
            .iter()
            .map(|c| {
                let io = self.io.get(&c.id).map(|(_, x)| x.bytes_in.load(Ordering::Relaxed)).unwrap_or(0);
                serde_json::json!({"name": c.name, "state": format!("{:?}", c.state), "frames": c.frames_done, "ms_per_frame": c.ewma_ms, "strikes": c.strikes, "bytes_in": io})
            })
            .collect();
        let sample = serde_json::json!({
            "at_ms": unix_ms(), "done": s.done, "frames": s.frames, "frames_per_s": fps,
            "kb_in_per_s": kin, "kb_out_per_s": kout, "pending": s.pending, "assigned": s.assigned,
            "failed": s.failed, "free_bytes": free, "machines": machines,
        });
        let _ = j.manifest.record_metrics(&sample);
        println!(
            "  {}/{} frames · {fps:.2} frames/s · in {kin:.0} KB/s · out {kout:.0} KB/s · {} machine(s){}{}",
            s.done,
            s.frames,
            s.clients.iter().filter(|c| c.state == sched::ClientState::Active).count(),
            if eta.is_finite() { format!(" · about {} left", fmt_secs(eta)) } else { String::new() },
            free.map_or(String::new(), |f| format!(" · {:.1} GB free", f as f64 / 1e9))
        );
        // The storage monitor: warn early; stop handing out work before a write could fail.
        if let Some(f) = free {
            let f = f as f64;
            let low = frame_bytes > 0.0 && f < frame_bytes + 256.0 * 1024.0 * 1024.0;
            if f < (2.0 * need).max(2.0 * 1024.0 * 1024.0 * 1024.0) && !low {
                self.note(&format!("⚠ space is getting short: {:.1} GB free, about {:.1} GB still to write", f / 1e9, need / 1e9));
            }
            if low != self.storage_low {
                self.storage_low = low;
                let cmds = self.job.as_mut()?.sched.step(now, sched::Event::StorageLow(low));
                return self.exec(cmds);
            }
        }
        None
    }
}

impl Controller<'_> {
    fn on_command(&mut self, c: Option<String>) -> Option<i32> {
        let Some(text) = c else {
            // The window that started this controller is gone: stop rather than run on unwatched.
            self.note("the window that started this controller closed — stopping the job");
            return self.user_stop();
        };
        let Some(cmd) = ControllerCommand::parse(&text) else {
            self.note(&format!("unknown command {text:?}"));
            return None;
        };
        let now = Instant::now();
        match cmd {
            ControllerCommand::Pause | ControllerCommand::Resume => {
                let pause = cmd == ControllerCommand::Pause;
                match self.job.as_mut() {
                    Some(j) => {
                        let cmds = j.sched.step(now, if pause { sched::Event::Pause } else { sched::Event::Resume });
                        return self.exec(cmds);
                    }
                    None => {
                        self.pause_at_start = pause;
                        self.note(if pause { "paused: the job will start paused" } else { "resumed" });
                    }
                }
            }
            ControllerCommand::Stop => return self.user_stop(),
            ControllerCommand::Remove(id) => {
                let in_job = self.job.as_ref().is_some_and(|j| j.sched.snapshot().clients.iter().any(|c| c.id == id));
                if in_job {
                    let cmds = self.job.as_mut()?.sched.step(now, sched::Event::RemoveByUser { client: id });
                    return self.exec(cmds);
                }
                if let Some(name) = self.conns.get(&id).map(|c| c.name.clone()) {
                    self.note(&format!("{name} removed by the controller's user"));
                    self.close(id, Some("removed by the controller's user".into()));
                }
            }
            ControllerCommand::Readmit(name) => {
                if let Some(j) = self.job.as_mut() {
                    let cmds = j.sched.step(now, sched::Event::Readmit { name });
                    return self.exec(cmds);
                }
            }
        }
        None
    }

    fn user_stop(&mut self) -> Option<i32> {
        self.stopped = true;
        match self.job.as_mut() {
            Some(j) => {
                let cmds = j.sched.step(Instant::now(), sched::Event::Stop);
                self.exec(cmds)
            }
            None => {
                self.note("stopped before the job started");
                Some(4)
            }
        }
    }

    fn phase(&self) -> ControllerPhase {
        if self.assembling.is_some() {
            return ControllerPhase::Assembling;
        }
        match &self.job {
            None if self.preparing => ControllerPhase::Preparing,
            None => ControllerPhase::Waiting,
            Some(j) if j.sched.is_finished() => ControllerPhase::Finished,
            Some(j) => {
                let s = j.sched.snapshot();
                if s.paused || s.storage_low {
                    ControllerPhase::Paused
                } else {
                    ControllerPhase::Rendering
                }
            }
        }
    }

    /// Print a status line (`--ui-status` only); `exit` = the process is about to exit with it.
    fn print_status(&mut self, exit: Option<i32>) {
        if !self.ui {
            return;
        }
        let now = Instant::now();
        self.last_ui = now;
        let phase = if exit.is_some() { ControllerPhase::Finished } else { self.phase() };
        self.last_phase = Some(phase);
        // Rates over at least two seconds, smoothed, so the numbers do not flicker.
        let (bin, bout): (u64, u64) = self.io.values().fold((0, 0), |(a, b), (_, io)| (a + io.bytes_in.load(Ordering::Relaxed), b + io.bytes_out.load(Ordering::Relaxed)));
        let snap = self.job.as_ref().map(|j| j.sched.snapshot());
        let done = snap.as_ref().map_or(0, |s| s.done);
        let (pd, pi, po, pt) = self.ui_prev;
        let dt = now.duration_since(pt).as_secs_f64();
        if dt >= 2.0 {
            let r = (done.saturating_sub(pd) as f64 / dt, bin.saturating_sub(pi) as f64 / 1024.0 / dt, bout.saturating_sub(po) as f64 / 1024.0 / dt);
            self.ui_rates = (0.5 * self.ui_rates.0 + 0.5 * r.0, 0.5 * self.ui_rates.1 + 0.5 * r.1, 0.5 * self.ui_rates.2 + 0.5 * r.2);
            self.ui_prev = (done, bin, bout, now);
        }
        let admitted = self.conns.values().filter(|c| c.state == ConnState::Admitted).count();
        let detail = match phase {
            ControllerPhase::Waiting => format!("Waiting for render clients: {admitted} of {} connected", self.min_clients),
            ControllerPhase::Preparing => "Measuring the normalize anchors on this machine, once for every client".into(),
            ControllerPhase::Rendering => "Rendering".into(),
            ControllerPhase::Paused if snap.as_ref().is_some_and(|s| s.storage_low) => "Waiting for space in the output folder".into(),
            ControllerPhase::Paused => "Paused: no new work is handed out".into(),
            ControllerPhase::Assembling => "Every strip is in: assembling the video on this machine".into(),
            ControllerPhase::Finished => match exit {
                Some(0) => "Complete".into(),
                Some(3) if self.strips.is_some() => "Finished with strips not rendered — run again on the same folder to resume".into(),
                Some(3) => "Finished with frames not rendered — run again on the same folder to resume".into(),
                Some(1) if self.strips.is_some() => "The strips are done, but the video could not be assembled from them".into(),
                Some(4) => "Stopped — run again on the same folder to resume".into(),
                Some(c) => format!("Ended (exit {c})"),
                None => "Finishing".into(),
            },
        };
        let mut rows: Vec<ClientRow> = Vec::new();
        if let Some(s) = &snap {
            for v in &s.clients {
                rows.push(self.row(v.id, &v.name, Some(v), now));
            }
        }
        for (&id, c) in &self.conns {
            if !rows.iter().any(|r| r.id == id) {
                rows.push(self.row(id, &c.name, None, now));
            }
        }
        rows.sort_by_key(|r| r.id);
        // GPU classes (`gpu_class`): machines with the same adapter, driver and probe share a letter;
        // this machine's own is A when it has one.
        let mut keys: Vec<String> = self.own_class().into_iter().collect();
        let class_of = |r: &ClientRow| self.class_by_name(&r.name, self.conns.get(&r.id));
        for r in &rows {
            if let Some(k) = class_of(r) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        let mut classes_in_farm: Vec<usize> = Vec::new();
        for r in rows.iter_mut() {
            let Some((_, px)) = self.probes.get(&r.name) else { continue };
            r.probe_px = *px;
            let Some(k) = class_of(r) else { continue };
            if let Some(i) = keys.iter().position(|x| *x == k) {
                r.gpu_class = Some(((b'A' + (i as u8).min(25)) as char).to_string());
                if self.conns.get(&r.id).is_some_and(|c| c.state == ConnState::Admitted) && !classes_in_farm.contains(&i) {
                    classes_in_farm.push(i);
                }
            }
        }
        let gpu_classes = classes_in_farm.len();
        let (frames, assigned, pending, failed) = snap.as_ref().map_or((self.res.5, 0, self.res.5, 0), |s| (s.frames, s.assigned, s.pending, s.failed));
        let fps = self.ui_rates.0;
        let st = ControllerStatus {
            phase,
            detail,
            name: self.name.clone(),
            identity: self.identity.clone(),
            listen: self.lan.clone().unwrap_or_else(|| self.listen.clone()),
            this_gpu: self.own_gpu.as_ref().map(gpu_text),
            port: self.port,
            key_file: self.key_file.to_string_lossy().into_owned(),
            tour: self.tour.to_string_lossy().into_owned(),
            out: self.out.to_string_lossy().into_owned(),
            strips: self.strips.is_some(),
            assembling: self.assembling.clone(),
            min_clients: self.min_clients,
            job_id: self.job.as_ref().map(|j| j.job_id.clone()),
            frames,
            done,
            assigned,
            pending,
            failed,
            storage_low: snap.as_ref().is_some_and(|s| s.storage_low),
            frames_per_s: fps,
            kb_in_per_s: self.ui_rates.1,
            kb_out_per_s: self.ui_rates.2,
            eta_s: (fps > 0.0).then(|| (frames - done - failed) as f64 / fps),
            free_bytes: crate::sysinfo::free_disk_bytes(&self.out),
            elapsed_s: self.started.elapsed().as_secs_f64(),
            strip: self.job.as_ref().map(|j| j.sched.strip(400)).unwrap_or_default(),
            gpu_classes,
            refs_fresh: self.refs.get("fresh").copied().unwrap_or(0),
            refs_cache: self.refs.get("cache").copied().unwrap_or(0),
            refs_reused: self.refs.get("reused").copied().unwrap_or(0),
            orbits_shared: self.pool.len() as u64,
            clients: rows,
            exit_code: exit,
        };
        println!("{}", status::line(&st));
    }

    fn row(&self, id: ClientId, name: &str, v: Option<&sched::ClientView>, now: Instant) -> ClientRow {
        let c = self.conns.get(&id);
        let strikes = v.map_or(0, |v| v.strikes);
        let state = match (c.map(|c| c.state), v.map(|v| v.state)) {
            (_, Some(sched::ClientState::Removed)) if strikes > 0 => format!("removed: {strikes} bad frame{}", if strikes == 1 { "" } else { "s" }),
            (_, Some(sched::ClientState::Removed)) => "removed by you".into(),
            (Some(ConnState::Closing), _) if c.is_some_and(|c| c.diag.is_some()) => "removing — collecting its diagnostics".into(),
            (None, _) | (_, Some(sched::ClientState::Gone)) => "gone".into(),
            (Some(ConnState::Closing), _) => "leaving".into(),
            (Some(ConnState::Checking), _) => "checking (self-check)".into(),
            (_, Some(sched::ClientState::Paused)) => "paused by its user".into(),
            (_, Some(sched::ClientState::Unstable)) => "parked: crashed twice — rejoins when it reconnects".into(),
            (_, Some(sched::ClientState::PolicyRefused)) => "refused this job (its own limits)".into(),
            (_, Some(sched::ClientState::Active)) => {
                let hb = c.and_then(|c| c.last_hb.as_ref());
                match (v.and_then(|v| v.runs.first()), hb.and_then(|h| h.frame).filter(|_| hb.is_some_and(|h| h.activity == ClientActivity::Rendering))) {
                    (Some(&(_, start, end)), Some(f)) if (start..end).contains(&f) => format!("rendering {f} ({}/{})", f - start + 1, end - start),
                    (Some(_), _) => "starting a run".into(),
                    (None, _) => "idle".into(),
                }
            }
            (Some(ConnState::Admitted), None) => "admitted — waiting for the job".into(),
        };
        ClientRow {
            id,
            name: name.to_string(),
            addr: c.map(|c| c.addr.clone()).unwrap_or_default(),
            state,
            adapter: self.gpus.get(name).map(|g| g.0.clone()).unwrap_or_default(),
            driver: self.gpus.get(name).map(|g| g.1.clone()).unwrap_or_default(),
            gpu_note: self.gpus.get(name).and_then(|g| g.2.clone()),
            link_mbps: c.and_then(|c| c.link_mbps),
            share: c.is_some_and(|c| c.on_share),
            frames_done: v.map_or(0, |v| v.frames_done),
            ms_per_frame: v.and_then(|v| v.ewma_ms),
            strikes,
            heartbeat_age_s: c.and_then(|c| c.last_hb_at).map(|t| now.duration_since(t).as_secs_f64()),
            kb_in: self.io.get(&id).map_or(0, |(_, io)| io.bytes_in.load(Ordering::Relaxed) / 1024),
            probe_px: None,
            gpu_class: None,
            removed: v.is_some_and(|v| v.state == sched::ClientState::Removed),
        }
    }
}

fn fmt_secs(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}h{:02}m", s / 3600, s % 3600 / 60)
    } else if s >= 60 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
#[path = "../../tests/unit/farm/controller/tests.rs"]
mod tests;
