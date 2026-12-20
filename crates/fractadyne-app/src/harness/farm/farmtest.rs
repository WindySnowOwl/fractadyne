//! `--farmtest [DIR]`: a whole render farm on one machine, with faults, against an independent
//! reference (design §12, Phase 1 gate).
//!
//! 1. A reference: the gate tour rendered by one plain `--render-tour --farm-child` process, its
//!    start-up shaders made slow (`startup_shaders::SLOW_INSTRUMENT`), as after an update: a child
//!    started so hung until 2026-12-13.
//! 2. A controller on a loopback port, waiting for three clients.
//! 3. Four clients: A sends its first two frames corrupted (the `FRACTADYNE_FARM_CORRUPT_FRAMES`
//!    instrument) and must be removed with a diagnostics bundle; B is killed — by its own process
//!    id — once it has sent a frame, and its frames must go back to the queue; C behaves; D runs
//!    two sessions on this machine's graphics card (`--adapters N,N`, as a two-GPU machine would)
//!    under `--when-idle`, and someone "sits down" at it as each session's first frame starts (the
//!    `FRACTADYNE_FARM_IN_USE_FOR` instrument): that frame must go back to the farm, no strike.
//! 4. The verdict: the controller exits 0; the output holds exactly the tour's frames, each
//!    PIXEL-identical to the reference; `done.jsonl` records each once; A's bad frames are in
//!    `farm/bad/`, its bundle in `farm/diag/`, and the event log tells both stories.
//!
//! Exit 0 pass, 1 fail, 2 VACUOUS (a fault the test depends on never happened — B was killed before
//! sending anything, or A was never caught — so the run proved nothing about it).

use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// 19 frames (6 s at 3 fps), normalized, three keyframes, a palette blend and a caption — small, so
/// the whole test runs in well under a minute.
const TOUR: &str = r#"format_version = 2
name = "Farm test"

[render]
size = "160x90"
fps = 3
ss = 1
normalize = true
max_iter = 2000
auto_iter = false

[[location]]
id = "target"
re = "-5.62202621523037212744969596262961926232336058642000859332104071064648040651980117009368022864076665266819518615342205563126413961786451e-1"
im = "6.42817149072775248899624656627830941472997397665282056405495715932366418738755172614822993656471501541311398325174287701850021449311247e-1"

[[keyframe]]
t = 0
re = "-0.5"
im = "0"
zoom = 1.0
max_iter = 2000
palette = "Ember"

[[keyframe]]
t = 2
location = "target"
zoom = 8.0
max_iter = 3000
# A held shot (frames 6–10) that the picture arrives in by dissolving: frames 6–9 blend with frame
# 5, rendered in the same process, so a run starting inside the dissolve would render them as a
# hard cut and the identity check against the reference would fail. (A transition is clamped to
# its keyframe's hold: without the hold, the dissolve is silently zero-length.)
hold = 1.5
transition = "dissolve"
transition_secs = 1.0

[[keyframe]]
t = 6
location = "target"
zoom = "1e30"
max_iter = 20000
palette = "Nebula"

[[annotation]]
kind = "caption"
text = "farm test"
t = 0
secs = 0
pos = "bottom"
"#;

const FRAMES: u64 = 19;

struct Proc {
    name: &'static str,
    child: std::process::Child,
    lines: mpsc::Receiver<String>,
    log: Vec<String>,
    /// Piped only for a process run under `--ui-status`.
    stdin: Option<std::process::ChildStdin>,
}

impl Proc {
    fn spawn(name: &'static str, args: &[String], cfg: &Path, env: &[(&str, &str)]) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(cfg).map_err(|e| e.to_string())?;
        let mut cmd = std::process::Command::new(exe);
        let piped = args.iter().any(|a| a == super::status::FLAG);
        cmd.args(args)
            .env("FRACTADYNE_CONFIG_DIR", cfg)
            .env("FRACTADYNE_NO_SOUND", "1")
            .env("FRACTADYNE_DEV", "1")
            .env_remove(super::client::CORRUPT_INSTRUMENT)
            .env_remove(super::client::IN_USE_INSTRUMENT)
            .stdin(if piped { std::process::Stdio::piped() } else { std::process::Stdio::null() })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        for (k, v) in env {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("{name}: {e}"))?;
        let stdin = child.stdin.take();
        let (tx, rx) = mpsc::channel();
        // Both streams into one channel, stderr marked, so the record shows everything it said.
        for (stream, mark) in [(child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), ""), (child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), "! ")] {
            if let Some(s) = stream {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    for l in std::io::BufReader::new(s).lines().map_while(Result::ok) {
                        if tx.send(format!("{mark}{l}")).is_err() {
                            return;
                        }
                    }
                });
            }
        }
        Ok(Self { name, child, lines: rx, log: Vec::new(), stdin })
    }

    /// Send a `--ui-status` command.
    fn send(&mut self, cmd: &str) {
        use std::io::Write;
        if let Some(s) = self.stdin.as_mut() {
            let _ = writeln!(s, "{cmd}");
            let _ = s.flush();
        }
    }

    /// Drain what it has printed; `true` if any new line matched `pat`.
    fn drain(&mut self, pat: &str) -> bool {
        let mut hit = false;
        for l in self.lines.try_iter() {
            if l.contains(pat) {
                hit = true;
            }
            // Status lines are kept for the verdict, not shown: one a second, and long.
            if !l.starts_with(super::status::PREFIX) {
                println!("    [{}] {}", self.name, l);
            }
            self.log.push(l);
        }
        hit
    }

    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

pub(crate) fn run(args: &[String]) -> i32 {
    match run_inner(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("farmtest: {e}");
            1
        }
    }
}

fn run_inner(args: &[String]) -> Result<i32, String> {
    let base = match args.iter().position(|a| a == "--farmtest").and_then(|i| args.get(i + 1)).filter(|v| !v.starts_with("--")) {
        Some(d) => PathBuf::from(d),
        None => std::env::temp_dir().join(format!("fractadyne-farmtest-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    let tour = base.join("farm-test.toml");
    std::fs::write(&tour, TOUR).map_err(|e| e.to_string())?;
    let key_file = base.join("farm-key.txt");
    std::fs::write(&key_file, format!("{}\n", FarmKey::generate()?.to_text())).map_err(|e| e.to_string())?;
    let s = |v: &str| v.to_string();
    let p = |v: &Path| v.to_string_lossy().into_owned();
    println!("Fractadyne farmtest — {}", base.display());
    let t0 = Instant::now();

    // 1. The reference.
    println!("  reference render…");
    let refdir = base.join("reference");
    let mut r = Proc::spawn(
        "reference",
        &[
            s("--render-tour"),
            p(&tour),
            s("--out"),
            p(&refdir),
            s("--farm-child"),
            s("-y"),
        ],
        &base.join("cfg-reference"),
        &[(crate::startup_shaders::SLOW_INSTRUMENT, "1500")],
    )?;
    let st = r.child.wait().map_err(|e| e.to_string())?;
    r.drain("");
    if !st.success() {
        return Err(format!("the reference render failed ({st})"));
    }

    // 2. The controller.
    let out = base.join("farm-out");
    let mut ctl = Proc::spawn(
        "controller",
        &[
            s("--farm-render"),
            p(&tour),
            s("--out"),
            p(&out),
            s("--listen"),
            s("127.0.0.1:0"),
            s("--min-clients"),
            s("5"),
            s("--farm-key-file"),
            p(&key_file),
            s("--first-run"),
            s("3"),
            s("--strikes"),
            s("2"),
            s("--farm-allow-dirty"),
            s(super::status::FLAG),
            // Share mode: client C has the same "shared drive" (a folder here) and writes there.
            s("--share-root"),
            p(&base.join("share")),
        ],
        &base.join("cfg-controller"),
        &[],
    )?;
    let port = {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(l) = ctl.lines.recv_timeout(Duration::from_millis(200)) {
                println!("    [controller] {l}");
                ctl.log.push(l.clone());
                if let Some(rest) = l.strip_prefix("listening on ") {
                    break rest.rsplit(':').next().and_then(|p| p.trim().parse::<u16>().ok()).ok_or("no port in the listening line")?;
                }
            }
            if !ctl.running() || Instant::now() > deadline {
                return Err("the controller never started listening".into());
            }
        }
    };
    let addr = format!("127.0.0.1:{port}");
    // Discovery: the controller, listening on loopback, answers this machine's probe — asked once it
    // says it answers (a probe sent before its socket is bound is simply lost).
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_secs(10) && !ctl.log.iter().any(|l| l.contains("answering discovery on UDP")) {
        if let Ok(l) = ctl.lines.recv_timeout(Duration::from_millis(100)) {
            println!("    [controller] {l}");
            ctl.log.push(l);
        }
    }
    let discovered = fractadyne_farm::discovery::discover(Duration::from_millis(800)).unwrap_or_default();

    // 3. The clients.
    // `ui`: started as the app's Render client window starts it (which also gives it the shared
    // drive, so its frames go through share mode).
    let client = |name: &'static str, env: &[(&str, &str)], ui: bool| {
        let mut args = if ui {
            // Exactly the command line the app's Render client window starts.
            let settings = crate::ui::farm_client::ClientSettings {
                controller: addr.clone(),
                name: format!("farmtest-{name}"),
                share_root: base.join("share").to_string_lossy().into_owned(),
                ..Default::default()
            };
            crate::ui::farm_client::client_args(&settings, &key_file)
        } else {
            vec![s("--render-client"), addr.clone(), s("--farm-key-file"), p(&key_file), s("--name"), format!("farmtest-{name}")]
        };
        args.push(s("--farm-allow-dirty"));
        Proc::spawn(name, &args, &base.join(format!("cfg-{name}")), env)
    };
    // A corrupts its first two frames — on the shared drive, after their digests were announced.
    let mut a = client("A", &[(super::client::CORRUPT_INSTRUMENT, "2")], true)?;
    let mut b = client("B", &[], false)?;
    // C as the app's Render client window runs it — its very command line: status lines out,
    // commands in.
    let mut c = client("C", &[], true)?;
    // D: two sessions on this machine's card. On Windows each is also in use for its first frame's
    // first 3 s and waits 3 s (0.05 min) of idle before taking work: `--when-idle` reads Windows'
    // input timer and is refused elsewhere (a client that cannot tell must not pretend it is idle),
    // and the first Linux run of this harness waited for a client that had exited on it.
    let card = crate::gpu_choice::list()
        .iter()
        .position(|r| r.is_hardware() && r.backend == eframe::wgpu::Backend::Vulkan)
        .map_or(1, |i| i + 1);
    let idle_rule = cfg!(windows);
    let mut d_args = vec![s("--render-client"), addr.clone(), s("--farm-key-file"), p(&key_file), s("--name"), s("farmtest-D"), s("--adapters"), format!("{card},{card}")];
    if idle_rule {
        d_args.extend([s("--when-idle"), s("0.05")]);
    }
    d_args.extend([s("--farm-allow-dirty"), s(super::status::FLAG)]);
    let in_use: &[(&str, &str)] = if idle_rule { &[(super::client::IN_USE_INSTRUMENT, "3")] } else { &[] };
    let mut d = Proc::spawn("D", &d_args, &base.join("cfg-D"), in_use)?;

    // 4. Run, killing B once it has sent a frame; pause the job from "the window" (stdin) as soon as
    // it renders, and resume it once the status says paused.
    let mut b_killed = false;
    let mut pause_step = 0; // 0 → pause sent (1) → paused seen, resume sent (2) → rendering again (3)
    let mut seen = 0;
    let deadline = Instant::now() + Duration::from_secs(300);
    let code = loop {
        ctl.drain("");
        for l in &ctl.log[seen..] {
            if let Some(st) = super::status::parse::<super::status::ControllerStatus>(l) {
                use super::status::ControllerPhase as P;
                match (pause_step, st.phase) {
                    (0, P::Rendering) => pause_step = 1,
                    (1, P::Paused) => pause_step = 2,
                    (2, P::Rendering | P::Finished) => pause_step = 3,
                    _ => {}
                }
            }
        }
        seen = ctl.log.len();
        match pause_step {
            1 if !ctl.log.iter().any(|l| l.contains("job paused")) => {
                println!("  → pausing the job through stdin");
                ctl.send("pause");
            }
            2 if !ctl.log.iter().any(|l| l.contains("job resumed")) => {
                println!("  → resuming it");
                ctl.send("resume");
            }
            _ => {}
        }
        a.drain("");
        c.drain("");
        d.drain("");
        if b.drain("frame ") && !b_killed && b.log.iter().any(|l| l.contains(" sent (")) {
            println!("  → killing client B (pid {}) mid-run", b.child.id());
            let _ = b.child.kill();
            b_killed = true;
        }
        if let Ok(Some(st)) = ctl.child.try_wait() {
            std::thread::sleep(Duration::from_millis(300));
            ctl.drain("");
            break st.code().unwrap_or(-1);
        }
        if Instant::now() > deadline {
            let _ = ctl.child.kill();
            break -2;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // C leaves when told, as the window's Disconnect does — not by being killed.
    let leave_t = Instant::now();
    c.send("leave");
    let c_exit = loop {
        if let Ok(Some(st)) = c.child.try_wait() {
            break st.code();
        }
        if leave_t.elapsed() > Duration::from_secs(10) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let leave_s = leave_t.elapsed().as_secs_f64();
    for pr in [&mut a, &mut b, &mut c, &mut d] {
        if pr.running() {
            let _ = pr.child.kill();
        }
        let _ = pr.child.wait();
        std::thread::sleep(Duration::from_millis(100));
        pr.drain("");
    }

    // 5. The verdict.
    let mut fails: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        println!("  [{}] {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            fails.push(what);
        }
    };
    check(code == 0, format!("the controller finished the job (exit {code})"));
    let frames: Vec<u64> = std::fs::read_dir(&out)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.strip_prefix("farm-test_")?.strip_suffix(".png")?.parse().ok()
                })
                .collect()
        })
        .unwrap_or_default();
    let mut sorted = frames.clone();
    sorted.sort_unstable();
    check(sorted == (0..FRAMES).collect::<Vec<_>>(), format!("exactly frames 0..{FRAMES} were written ({} files)", frames.len()));
    let mut identical = 0;
    for i in 0..FRAMES {
        let name = fractadyne_farm::names::frame_file_name("farm-test", i);
        let (fa, fb) = (fractadyne_export::read_png_rgba8(&out.join(&name)), fractadyne_export::read_png_rgba8(&refdir.join(&name)));
        if let (Ok(x), Ok(y)) = (fa, fb) {
            if x == y {
                identical += 1;
            }
        }
    }
    check(identical == FRAMES, format!("{identical} of {FRAMES} frames are pixel-identical to the single-machine reference"));
    let done = std::fs::read_to_string(out.join("farm").join("done.jsonl")).unwrap_or_default();
    let mut idx: Vec<u64> = done.lines().filter_map(|l| serde_json::from_str::<fractadyne_farm::manifest::DoneRecord>(l).ok()).map(|d| d.index).collect();
    let records = idx.len();
    idx.sort_unstable();
    idx.dedup();
    check(records == FRAMES as usize && idx.len() == FRAMES as usize, format!("done.jsonl records each frame once ({records} records, {} distinct)", idx.len()));
    // Every kept frame says where its reference came from (design §8's measure).
    let sources: Vec<Option<String>> = done.lines().filter_map(|l| serde_json::from_str::<fractadyne_farm::manifest::DoneRecord>(l).ok()).map(|d| d.reference).collect();
    // A reference is built for a frame, or (since 2026-10-28) the tour's deepest frame's is reused
    // (`scripting::DeepReference`); either way some frame must have needed one.
    let fresh = sources.iter().filter(|r| r.as_deref() == Some("fresh")).count();
    let reused = sources.iter().filter(|r| r.as_deref() == Some("reused")).count();
    check(
        !sources.is_empty() && sources.iter().all(|r| r.is_some()) && fresh + reused >= 1,
        format!(
            "every frame says where its reference came from ({} of {}, {fresh} built fresh, {reused} reused)",
            sources.iter().filter(|r| r.is_some()).count(),
            sources.len()
        ),
    );
    let bad: Vec<String> = std::fs::read_dir(out.join("farm").join("bad")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    let bad_a = bad.iter().filter(|n| n.contains("farmtest-A")).count();
    check(bad_a >= 2, format!("client A's corrupted frames were caught and quarantined ({bad_a} in farm/bad)"));
    let diag_a = std::fs::read_dir(out.join("farm").join("diag"))
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("farmtest-A") && e.path().join("identity.toml").exists()))
        .unwrap_or(false);
    check(diag_a, "client A's diagnostics bundle was written to farm/diag".into());
    let events = std::fs::read_to_string(out.join("farm").join("events.jsonl")).unwrap_or_default();
    check(events.contains("REMOVED farmtest-A"), "the event log records A's removal".into());
    check(
        b_killed && (events.contains("farmtest-B: connection closed") || events.contains("farmtest-B is unreachable")),
        "the event log records B's departure after it was killed".into(),
    );
    // The window's side: status lines, commands, the probes.
    let statuses: Vec<super::status::ControllerStatus> = ctl.log.iter().filter_map(|l| super::status::parse(l)).collect();
    let last = statuses.last();
    check(
        statuses.len() >= 5 && last.is_some_and(|s| s.phase == super::status::ControllerPhase::Finished && s.exit_code == Some(0) && s.done == FRAMES),
        format!(
            "the controller's status lines parse ({}), the last says finished, exit {:?}, {} of {FRAMES} done",
            statuses.len(),
            last.and_then(|s| s.exit_code),
            last.map_or(0, |s| s.done)
        ),
    );
    check(pause_step == 3, format!("pause and resume through stdin took effect (step {pause_step} of 3)"));
    // (stdout only: each note is echoed to stderr as a `[fd-farm]` log line too)
    let identical_probes = ctl.log.iter().filter(|l| !l.starts_with("! ") && l.contains("probe identical to this machine's")).count();
    check(identical_probes == 5, format!("every client's probe matched this machine's ({identical_probes} of 5: A, B, C and D's two sessions)"));
    let probes: Vec<String> = std::fs::read_dir(out.join("farm").join("probes")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    check(probes.len() == 6 && probes.iter().any(|n| n == "this-machine.png"), format!("farm/probes holds this machine's probe and the clients' ({} files)", probes.len()));
    let classes: Vec<Option<String>> = statuses.iter().rev().find(|s| s.clients.len() >= 5).map(|s| s.clients.iter().map(|c| c.gpu_class.clone()).collect()).unwrap_or_default();
    check(classes.len() >= 5 && classes.iter().all(|c| c.as_deref() == Some("A")), format!("one GPU class, A, for every client ({classes:?})"));
    check(events.contains("probe identical"), "the event log kept the notes from before the job started (the probes)".into());
    // The GPU comparison READ something: this machine's GPU and every client's driver are known —
    // and, all on this one GPU, none was called different. (Without the reads, "no warning" would
    // pass by comparing nothing.)
    let with_rows = statuses.iter().rev().find(|s| s.clients.len() >= 5);
    let this_gpu = with_rows.and_then(|s| s.this_gpu.clone());
    let drivers: Vec<String> = with_rows.map(|s| s.clients.iter().map(|c| c.driver.clone()).collect()).unwrap_or_default();
    let called_different = ctl.log.iter().any(|l| l.contains("differ slightly from this machine's") && l.contains("has a") || l.contains("has the same GPU"));
    check(
        this_gpu.is_some() && drivers.len() >= 5 && drivers.iter().all(|d| !d.is_empty()) && !called_different && with_rows.is_some_and(|s| s.clients.iter().all(|c| c.gpu_note.is_none())),
        format!("this machine's GPU ({}) and every client's driver ({drivers:?}) were read, and none was called different", this_gpu.as_deref().unwrap_or("not read")),
    );
    // Share mode: C's frames came through the shared drive, and its folders there are gone.
    let c_shared = ["farmtest-A", "farmtest-C"].iter().all(|n| ctl.log.iter().any(|l| !l.starts_with("! ") && l.contains(&format!("{n} writes its frames to the shared drive"))));
    let leftovers: Vec<String> = std::fs::read_dir(base.join("share").join("fractadyne-farm"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    check(c_shared && leftovers.is_empty(), format!("clients A and C delivered through the shared drive (A's two bad copies caught there), and the job's folders there were removed (left: {leftovers:?})"));
    let cst: Vec<super::status::ClientStatus> = c.log.iter().filter_map(|l| super::status::parse(l)).collect();
    let rendered = cst.iter().any(|x| x.phase == super::status::ClientPhase::Rendering);
    let c_last = cst.last();
    check(
        c_exit == Some(0) && leave_s < 5.0 && rendered && c_last.is_some_and(|x| x.phase == super::status::ClientPhase::Ended && x.exit_code == Some(0) && x.frames_done > 0),
        format!(
            "client C (under --ui-status) reported rendering, left on \"leave\" in {leave_s:.1}s with exit {c_exit:?}, its last status {:?} after {} frame(s)",
            c_last.map(|x| x.phase),
            c_last.map_or(0, |x| x.frames_done)
        ),
    );
    let answering = ctl.log.iter().any(|l| l.starts_with("answering discovery on UDP"));
    let ours = discovered.iter().find(|f| f.address() == addr);
    check(
        answering && ours.is_some_and(|f| f.beacon.app_version == crate::farm::build_identity().0),
        format!(
            "discovery found the controller at {addr} ({}; {} answered{})",
            ours.map_or("not found".into(), |f| format!("\"{}\", {} {}", f.beacon.name, f.beacon.app_version, f.beacon.git)),
            discovered.len(),
            if answering { "" } else { "; the controller is not answering discovery — is UDP 46733 taken on this machine?" }
        ),
    );
    // D: two sessions, one machine's controls; someone sitting down hands the frame back.
    let d_names = ["farmtest-D · GPU 1", "farmtest-D · GPU 2"];
    let d_joined = d_names.iter().all(|n| events.contains(&format!("{n} joined")));
    let d_tagged = ["[GPU 1] ", "[GPU 2] "].iter().all(|t| d.log.iter().any(|l| l.starts_with(t)));
    let dst: Vec<super::status::ClientStatus> = d.log.iter().filter_map(|l| super::status::parse(l)).collect();
    let d_slots = [1, 2].iter().all(|k| dst.iter().any(|x| x.slot == Some(*k) && x.name == d_names[*k as usize - 1]));
    check(
        d_joined && d_tagged && d_slots,
        format!("client D joined as two sessions, \"farmtest-D · GPU 1\" and \"· GPU 2\" (joined {d_joined}, output tagged per session {d_tagged}, a status line per session {d_slots})"),
    );
    let d_stops = d.log.iter().filter(|l| l.contains("stopped the frame in progress; it goes back to the farm")).count();
    let d_back = d.log.iter().filter(|l| l.contains("— taking work")).count();
    let d_parked = d_names.iter().any(|n| events.contains(&format!("{n} was paused by its user")));
    let d_struck = events.lines().any(|l| l.contains("farmtest-D") && (l.contains("REMOVED") || l.contains("strike") || l.contains("unstable")));
    let d_in_use = dst.iter().any(|x| x.in_use);
    if idle_rule {
        check(
            d_stops >= 1 && d_back >= 1 && d_parked && !d_struck && d_in_use,
            format!("someone using D stopped its frame ({d_stops} stopped), the farm took it back without a strike (parked {d_parked}, struck {d_struck}), the window was told ({d_in_use}), and D took work again once idle ({d_back})"),
        );
    } else {
        println!("  [----] someone using D: NOT JUDGED on this system (--when-idle reads Windows' input timer)");
        check(!d_struck, format!("client D was never struck or removed (struck {d_struck})"));
    }
    // "sent corrupted" when streamed, "left corrupted" on the shared drive.
    let a_corrupted = a.log.iter().any(|l| l.contains("corrupted on purpose"));
    println!("farmtest: {:.1}s", t0.elapsed().as_secs_f64());
    if !b_killed || !a_corrupted || (idle_rule && d_stops == 0) {
        println!(
            "farmtest: VACUOUS — {}",
            if !b_killed {
                "client B never sent a frame, so it was never killed mid-run"
            } else if !a_corrupted {
                "client A never sent a corrupted frame, so verification was never exercised"
            } else {
                "client D was never given a frame, so the in-use rule never stopped one"
            }
        );
        return Ok(2);
    }
    if fails.is_empty() {
        println!("farmtest: PASS");
        Ok(0)
    } else {
        println!("farmtest: FAIL ({} check(s))", fails.len());
        Ok(1)
    }
}

/// `--farmtest-strips [DIR]`: a zoom video's strips on a render farm on this machine, with a fault,
/// against an independent reference (`design/zoom-video.md` §8.5).
///
/// 1. The reference: the dive's strips from one plain `--render-expmap` process.
/// 2. The controller: `--render-zoom-video … --farm`, the strips kept, waiting for three clients.
/// 3. A sends its first two strips corrupted and must be removed; B streams its strips; C delivers
///    through the shared drive, started as the app's Render client window starts it.
/// 4. The verdict: the controller exits 0 with the video made; the folder holds exactly the dive's
///    strips, each identical in EVERY CHANNEL to the reference's (one reference per dive, whatever
///    machine or run renders a strip), each recorded once; A's strips are quarantined and A is
///    removed; C's went through the shared drive and the job's folders there are gone; the status
///    lines say strips, then assembling, then finished.
///
/// Exit 0 pass, 1 fail, 2 VACUOUS (A never sent a corrupted strip: verification was not exercised).
pub(crate) fn run_strips(args: &[String]) -> i32 {
    match run_strips_inner(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("farmtest-strips: {e}");
            1
        }
    }
}

/// Two strip files hold the same values in every channel, bit for bit (their bytes may not: the
/// EXR writer orders its compressed blocks as they finish).
fn same_strip(a: &Path, b: &Path) -> Result<bool, String> {
    use fractadyne_export::ExrChannelData as D;
    let (wa, ha, ca) = fractadyne_export::read_exr_all_channels(a).map_err(|e| format!("{}: {e}", a.display()))?;
    let (wb, hb, cb) = fractadyne_export::read_exr_all_channels(b).map_err(|e| format!("{}: {e}", b.display()))?;
    if (wa, ha) != (wb, hb) || ca.len() != cb.len() {
        return Ok(false);
    }
    Ok(ca.iter().all(|(name, x)| {
        cb.iter().any(|(n, y)| {
            n == name
                && match (x, y) {
                    (D::U32(p), D::U32(q)) => p == q,
                    (D::F32(p), D::F32(q)) => p.len() == q.len() && p.iter().zip(q).all(|(s, t)| s.to_bits() == t.to_bits()),
                    _ => false,
                }
        })
    }))
}

fn run_strips_inner(args: &[String]) -> Result<i32, String> {
    let base = match args.iter().position(|a| a == "--farmtest-strips").and_then(|i| args.get(i + 1)).filter(|v| !v.starts_with("--")) {
        Some(d) => PathBuf::from(d),
        None => std::env::temp_dir().join(format!("fractadyne-farmtest-strips-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    let key_file = base.join("farm-key.txt");
    std::fs::write(&key_file, format!("{}\n", FarmKey::generate()?.to_text())).map_err(|e| e.to_string())?;
    let s = |v: &str| v.to_string();
    let p = |v: &Path| v.to_string_lossy().into_owned();
    println!("Fractadyne farmtest-strips — {}", base.display());
    let t0 = Instant::now();
    // The gate tour's target (its `[[location]]`, the tour's first `re`/`im`), 2^24 deep at 160x90:
    // some thirty small strips.
    let first = |key: &str| TOUR.lines().find_map(|l| l.trim().strip_prefix(key)).map(|v| v.trim().trim_matches('"').to_string()).ok_or(format!("the gate tour has no {key}"));
    let dive = [s("--center"), first("re = ")?, first("im = ")?, s("--zoom-log2"), s("24"), s("--size"), s("160x90")];

    // 1. The reference.
    println!("  reference strips…");
    let refdir = base.join("reference");
    let mut a: Vec<String> = vec![s("--render-expmap"), p(&refdir)];
    a.extend(dive.iter().cloned());
    let mut r = Proc::spawn("reference", &a, &base.join("cfg-reference"), &[])?;
    let st = r.child.wait().map_err(|e| e.to_string())?;
    r.drain("");
    if !st.success() {
        return Err(format!("the reference render failed ({st})"));
    }
    let n = crate::assemble::read_dive(&refdir)?.strips;

    // 2. The controller.
    let out = base.join("strips");
    let video = base.join("dive.mp4");
    let mut a: Vec<String> = vec![s("--render-zoom-video"), p(&video)];
    a.extend(dive.iter().cloned());
    a.extend([
        s("--keep-strips"),
        p(&out),
        s("--assemble-fps"),
        s("10"),
        s("--farm"),
        s("--listen"),
        s("127.0.0.1:0"),
        s("--no-discovery"),
        s("--min-clients"),
        s("3"),
        s("--farm-key-file"),
        p(&key_file),
        s("--first-run"),
        s("2"),
        s("--strikes"),
        s("2"),
        s("--farm-allow-dirty"),
        s(super::status::FLAG),
        s("--share-root"),
        p(&base.join("share")),
    ]);
    let mut ctl = Proc::spawn("controller", &a, &base.join("cfg-controller"), &[])?;
    let port = {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(l) = ctl.lines.recv_timeout(Duration::from_millis(200)) {
                println!("    [controller] {l}");
                ctl.log.push(l.clone());
                if let Some(rest) = l.strip_prefix("listening on ") {
                    break rest.rsplit(':').next().and_then(|p| p.trim().parse::<u16>().ok()).ok_or("no port in the listening line")?;
                }
            }
            if !ctl.running() || Instant::now() > deadline {
                return Err("the controller never started listening".into());
            }
        }
    };
    let addr = format!("127.0.0.1:{port}");

    // 3. The clients.
    let plain = |name: &str| vec![s("--render-client"), addr.clone(), s("--farm-key-file"), p(&key_file), s("--name"), format!("farmtest-{name}"), s("--farm-allow-dirty")];
    let mut ca = Proc::spawn("A", &plain("A"), &base.join("cfg-A"), &[(super::client::CORRUPT_INSTRUMENT, "2")])?;
    let mut cb = Proc::spawn("B", &plain("B"), &base.join("cfg-B"), &[])?;
    let mut c_args = crate::ui::farm_client::client_args(
        &crate::ui::farm_client::ClientSettings { controller: addr.clone(), name: s("farmtest-C"), share_root: p(&base.join("share")), ..Default::default() },
        &key_file,
    );
    c_args.push(s("--farm-allow-dirty"));
    let mut cc = Proc::spawn("C", &c_args, &base.join("cfg-C"), &[])?;

    // 4. Run.
    let deadline = Instant::now() + Duration::from_secs(600);
    let code = loop {
        ctl.drain("");
        ca.drain("");
        cb.drain("");
        cc.drain("");
        if let Ok(Some(st)) = ctl.child.try_wait() {
            std::thread::sleep(Duration::from_millis(300));
            ctl.drain("");
            break st.code().unwrap_or(-1);
        }
        if Instant::now() > deadline {
            let _ = ctl.child.kill();
            break -2;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    cc.send("leave");
    std::thread::sleep(Duration::from_millis(500));
    for pr in [&mut ca, &mut cb, &mut cc] {
        if pr.running() {
            let _ = pr.child.kill();
        }
        let _ = pr.child.wait();
        pr.drain("");
    }

    // 5. The verdict.
    let mut fails: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        println!("  [{}] {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            fails.push(what);
        }
    };
    check(code == 0, format!("the controller finished the job and the video (exit {code})"));
    let video_bytes = std::fs::metadata(&video).map(|m| m.len()).unwrap_or(0);
    check(video_bytes > 1000, format!("the video was assembled here ({video_bytes} bytes)"));
    let mut written: Vec<u64> = std::fs::read_dir(&out)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_prefix("strip_")?.strip_suffix(".exr")?.parse().ok()).collect())
        .unwrap_or_default();
    written.sort_unstable();
    check(written == (0..n).collect::<Vec<_>>(), format!("exactly the dive's {n} strips were kept ({} files)", written.len()));
    let mut same = 0;
    for k in 0..n {
        let name = crate::expmap_render::strip_file(k);
        if same_strip(&out.join(&name), &refdir.join(&name)).unwrap_or(false) {
            same += 1;
        }
    }
    check(same == n, format!("{same} of {n} strips are identical in every channel to the single-machine reference"));
    let done = std::fs::read_to_string(out.join("farm").join("done.jsonl")).unwrap_or_default();
    let recs: Vec<fractadyne_farm::manifest::DoneRecord> = done.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut idx: Vec<u64> = recs.iter().map(|d| d.index).collect();
    idx.sort_unstable();
    idx.dedup();
    check(recs.len() as u64 == n && idx.len() as u64 == n, format!("done.jsonl records each strip once ({} records, {} distinct)", recs.len(), idx.len()));
    check(recs.iter().all(|d| d.reference.is_some()), "every strip says where its reference came from".into());
    let bad: Vec<String> = std::fs::read_dir(out.join("farm").join("bad")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    let bad_a = bad.iter().filter(|n| n.contains("farmtest-A") && n.ends_with(".exr")).count();
    check(bad_a >= 2, format!("client A's corrupted strips were caught and quarantined ({bad_a} in farm/bad)"));
    let events = std::fs::read_to_string(out.join("farm").join("events.jsonl")).unwrap_or_default();
    check(events.contains("REMOVED farmtest-A"), "the event log records A's removal".into());
    let c_shared = ctl.log.iter().any(|l| !l.starts_with("! ") && l.contains("farmtest-C writes its frames to the shared drive"));
    let leftovers: Vec<String> = std::fs::read_dir(base.join("share").join("fractadyne-farm")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    check(c_shared && leftovers.is_empty(), format!("client C delivered through the shared drive, and the job's folders there were removed (left: {leftovers:?})"));
    let statuses: Vec<super::status::ControllerStatus> = ctl.log.iter().filter_map(|l| super::status::parse(l)).collect();
    let assembled = statuses.iter().any(|s| s.phase == super::status::ControllerPhase::Assembling);
    let last = statuses.last();
    check(
        statuses.iter().all(|s| s.strips) && assembled && last.is_some_and(|s| s.phase == super::status::ControllerPhase::Finished && s.exit_code == Some(0) && s.done == n),
        format!("the status lines say strips, then assembling ({assembled}), then finished with exit {:?}, {} of {n} done", last.and_then(|s| s.exit_code), last.map_or(0, |s| s.done)),
    );
    let frames = ctl.log.iter().filter(|l| crate::ui::tour_render::parse_frame_progress(l).is_some()).count();
    check(frames > 0, format!("the assembly's frame lines came through the controller ({frames})"));
    let a_corrupted = ca.log.iter().any(|l| l.contains("corrupted on purpose"));
    println!("farmtest-strips: {:.1}s", t0.elapsed().as_secs_f64());
    if !a_corrupted {
        println!("farmtest-strips: VACUOUS — client A never sent a corrupted strip, so verification was never exercised");
        return Ok(2);
    }
    if fails.is_empty() {
        println!("farmtest-strips: PASS");
        Ok(0)
    } else {
        println!("farmtest-strips: FAIL ({} check(s))", fails.len());
        Ok(1)
    }
}
