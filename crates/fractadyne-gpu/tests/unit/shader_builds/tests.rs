use super::*;

const TRAP: TrapTier = TrapTier::Extra;

fn mirrors(fe: bool) -> FrameShaders {
    FrameShaders { masses: MassTerm::OPTICS, passes: WalkPasses::Masses { fe }, ..FrameShaders::BASE }
}

#[test]
fn a_plain_frame_builds_nothing() {
    assert_eq!(FrameShaders::BASE.builds(), []);
    assert_eq!(FrameShaders::of(&MandelbrotParams::default()), FrameShaders::BASE);
}

#[test]
fn a_frame_builds_its_iterate_pair_and_its_walks_passes() {
    let trap = FrameShaders { tier: TRAP, passes: WalkPasses::Trap { fe: true }, ..FrameShaders::BASE };
    assert_eq!(
        trap.builds(),
        [
            Build::Iterate { tier: TRAP, walk: false, shape: false, masses: MassTerm::OFF },
            Build::TrapWalk { tier: TRAP, fe: true, masses: MassTerm::OFF },
        ]
    );
    assert_eq!(
        mirrors(false).builds(),
        [
            Build::Iterate { tier: TrapTier::Base, walk: false, shape: false, masses: MassTerm::OPTICS },
            Build::MassesChunk { fe: false, masses: MassTerm::OPTICS },
        ]
    );
    // Each switch alone asks for a pair of its own.
    for one in [
        FrameShaders { walk: true, ..FrameShaders::BASE },
        FrameShaders { shape: true, ..FrameShaders::BASE },
        FrameShaders { masses: MassTerm::HOP, ..FrameShaders::BASE },
    ] {
        assert_eq!(one.builds().len(), 1, "{one:?}");
    }
}

#[test]
fn a_prediction_covers_a_frame_that_walks_no_passes() {
    let whole = FrameShaders { passes: WalkPasses::Plain, ..mirrors(false) };
    assert!(mirrors(false).covers(&whole));
    assert!(mirrors(false).covers(&FrameShaders::BASE));
    // ...not one with other passes, or another module (the hop's, when the view is shallow).
    assert!(!whole.covers(&mirrors(false)));
    assert!(!mirrors(false).covers(&mirrors(true)));
    assert!(!mirrors(false).covers(&FrameShaders { masses: MassTerm::HOP, ..FrameShaders::BASE }));
}

#[test]
fn a_build_runs_until_its_worker_ends_however_it_ends() {
    let builds = Arc::new(ShaderBuilds::default());
    let b = mirrors(false).builds()[0];
    let start = || Running { builds: builds.clone(), token: Some(builds.lock().start(b)) };
    assert!(!builds.lock().is_running(b) && !builds.lock().lost(b), "never given to a worker");
    let running = start();
    assert!(builds.lock().is_running(b) && !builds.lock().lost(b));
    drop(running);
    assert!(!builds.lock().is_running(b));
    // Not ready and no worker on it: that worker died, and the caller's thread builds.
    assert!(builds.lock().lost(b));
    let running = start();
    let died = std::thread::spawn(move || {
        let _running = running;
        panic!("the driver (this test's own panic)");
    })
    .join();
    assert!(died.is_err());
    assert!(!builds.lock().is_running(b) && builds.lock().lost(b));
}

#[test]
fn a_waiter_is_woken_when_the_build_ends() {
    let builds = Arc::new(ShaderBuilds::default());
    let b = mirrors(true).builds()[1];
    let running = Running { builds: builds.clone(), token: Some(builds.lock().start(b)) };
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(running);
    });
    let began = Instant::now();
    let mut state = builds.lock();
    while state.is_running(b) {
        let (s, out) = builds.ended.wait_timeout(state, Duration::from_secs(20)).unwrap();
        assert!(!out.timed_out(), "nobody woke the waiter");
        state = s;
    }
    drop(state);
    assert!(began.elapsed() < Duration::from_secs(20));
    worker.join().unwrap();
}
