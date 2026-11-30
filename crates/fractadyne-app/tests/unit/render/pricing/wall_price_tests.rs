//! When a late job is put down to what it waited behind (`wall_price`), and that nothing else of the
//! wall-clock cap moved. Sizes and times are measured ones (2026-11-29) where a test names a machine.

use super::*;

const DIRECT: u32 = 1;

/// A job behind the stretch `behind` of the app's own work (0: behind none).
fn done(steps: f64, ms: f64, behind: u64) -> ViewDone {
    ViewDone { seq: 1, price_us: (ms * 1000.0) as u64, steps: steps as u64, mode: DIRECT, behind }
}

/// `quick` after a job of `steps` came back within a frame or two, with nothing ahead of it.
fn quick(steps: f64) -> [u64; 3] {
    let mut q = [0; 3];
    let s = wall_price(WallState::default(), &mut q, &done(steps, 20.0, 0), false);
    assert_eq!(s, WallState::default(), "a quick job changes no cap");
    q
}

#[test]
fn a_jobs_clock_starts_when_the_update_that_planned_it_is_done() {
    // PLUTO's start-up (2026-11-24): planned early in a first frame of 6.5 s, and back within 0.2 s
    // of its end. It was 6.6 s, and cut the cap of a 2.8e8-step job to 1.7e7; it is 0.16, and cuts none.
    let (planned, done_at, back) = (90_000, 6_542_000, 6_703_000);
    let ms = |from: u64| (back - from) as f64 / 1000.0;
    let cap = |from: u64| wall_cap_step(0, 280_000_000, ms(from), false);
    assert_eq!(ms(work_sent_at(planned, done_at)), 161.0);
    assert_eq!(cap(work_sent_at(planned, done_at)), 0);
    assert!((1.6e7..1.8e7).contains(&(cap(planned) as f64)), "{:.3e}", cap(planned) as f64);
    // No update has finished since it was planned (the app's first frame): from where it was planned.
    assert_eq!(work_sent_at(planned, 0), planned);
    assert_eq!(work_sent_at(planned, planned), planned);
}

#[test]
fn a_small_job_that_waited_behind_the_apps_own_work_sets_no_cap() {
    // PLUTO's RTX 3070, the palette browser over the dual view: both views' last pass, and the
    // second RTX 3070's, after ordinary walk passes had come back at once.
    for (steps, ms) in [(7.88e6, 895.0), (8.96e6, 995.0), (7.88e6, 874.0), (8.66e7, 651.0)] {
        let mut q = quick(1.2e9);
        let s = wall_price(WallState::default(), &mut q, &done(steps, ms, 7), false);
        assert_eq!(s.cap, 0, "{steps:e} steps back after {ms} ms, behind the app's own work");
        assert_eq!(s.excused, 7);
        // A cap that stood keeps its size.
        let mut q = quick(1.2e9);
        let s = wall_price(WallState { cap: 5_000_000_000, excused: 0 }, &mut q, &done(steps, ms, 7), false);
        assert_eq!(s.cap, 5_000_000_000);
    }
}

#[test]
fn a_late_job_cuts_as_ever_when_anything_is_missing() {
    // Each differs from the excused case above in one thing.
    let late = done(7.88e6, 895.0, 7);
    let cut = |s: WallState, q: [u64; 3], d: ViewDone| {
        let mut q = q;
        let want = wall_cap_step(s.cap, d.steps, d.price_us as f64 / 1000.0, false);
        let got = wall_price(s, &mut q, &d, false);
        assert_eq!((got.cap, got.excused), (want, 0), "{d:?}");
        assert!(got.cap > 0);
    };
    let fresh = WallState::default();
    cut(fresh, quick(1.2e9), ViewDone { behind: 0, ..late }); // nothing of the app's own ahead
    cut(fresh, quick(7.8e6), late); // no job that large seen to come back at once
    cut(fresh, [0; 3], late); // …none at all
    let mut other = [0; 3];
    other[0] = 1_200_000_000;
    cut(fresh, other, late); // …only in another arithmetic
    cut(fresh, quick(1.2e9), ViewDone { mode: u32::MAX, ..late }); // …the job's arithmetic unknown
    cut(fresh, quick(1.2e10), done(4.1e8, 895.0, 7)); // over the opening guess
    cut(WallState { cap: 0, excused: 6 }, quick(1.2e9), late); // another stretch excused the last one
}

#[test]
fn every_job_that_waited_behind_one_stretch_is_excused() {
    // The local RTX 3070's stall, 2026-11-29: the jobs in flight when the sheet finished came back
    // over two frames, and the second one's reading, 21 ms after the first's, cut both caps.
    let mut q = quick(2.08e10);
    let mut s = WallState::default();
    for (steps, ms) in [(1.98e8, 718.0), (1.98e8, 690.0), (1.48e8, 660.0)] {
        s = wall_price(s, &mut q, &done(steps, ms, 3), false);
        assert_eq!(s, WallState { cap: 0, excused: 3 }, "{steps:e} steps after {ms} ms");
    }
    // The first one sent after it has nothing ahead of it, and is taken at its word either way.
    let ok = wall_price(s, &mut q, &done(1.98e8, 12.0, 0), false);
    assert_eq!(ok, WallState::default());
    let slow = wall_price(s, &mut q, &done(1.98e8, 718.0, 0), false);
    assert!(slow.excused == 0 && slow.cap > 0 && slow.cap < 1.98e8 as u64, "{slow:?}");
}

#[test]
fn a_collapse_of_the_per_step_cost_costs_one_stretch_at_most() {
    // Small passes late, and later still, with a thumbnail sheet ahead of every one of them: only
    // the first sheet's excuse them.
    let mut q = quick(1.2e9);
    let first = wall_price(WallState::default(), &mut q, &done(5.0e7, 700.0, 1), false);
    assert_eq!(first, WallState { cap: 0, excused: 1 });
    let second = wall_price(first, &mut q, &done(5.0e7, 700.0, 2), false);
    assert!(second.excused == 0 && second.cap > 0 && second.cap < 5.0e7 as u64, "{second:?}");
    // A job that was late with nothing to excuse it withdraws what earlier ones had shown.
    assert_eq!(q[DIRECT as usize], 0);
    let third = wall_price(second, &mut q, &done(5.0e7, 700.0, 3), false);
    assert!(third.excused == 0 && third.cap < second.cap, "{third:?}");
}

#[test]
fn a_card_slow_at_small_sizes_still_cuts() {
    // Where nothing near that size has ever come back at once, a thumbnail sheet ahead of a late
    // small job excuses nothing.
    let mut q = quick(1.0e6);
    for (steps, ms) in [(2.7e7, 627.0), (5.2e7, 652.0)] {
        for behind in [0, 1] {
            let s = wall_price(WallState::default(), &mut q, &done(steps, ms, behind), false);
            assert!(s.cap > 0 && s.cap < steps as u64 && s.excused == 0, "{steps:e} {ms} {behind}: {s:?}");
        }
    }
}

#[test]
fn only_a_prompt_job_with_nothing_ahead_shows_what_comes_back_at_once() {
    let accept = crate::tunables::cost().tdr_latency_accept_ms;
    let prompt = accept * crate::tunables::WALL_QUICK_SHARE;
    let after = |q0: u64, d: ViewDone| {
        let mut q = [0, q0, 0];
        wall_price(WallState::default(), &mut q, &d, false);
        q[DIRECT as usize]
    };
    assert_eq!(after(0, done(1e8, prompt, 0)), 100_000_000);
    assert_eq!(after(0, done(1e8, prompt + 1.0, 0)), 0, "not prompt");
    assert_eq!(after(0, done(1e8, 5.0, 1)), 0, "something was ahead of it");
    assert_eq!(after(2_000_000_000, done(1e8, 5.0, 0)), 2_000_000_000, "a smaller one takes nothing back");
    assert_eq!(after(2_000_000_000, done(1e8, accept, 0)), 2_000_000_000, "nor one that is only slow");
    assert_eq!(after(2_000_000_000, done(1e8, accept + 1.0, 0)), 0, "a late one takes it all back");
    assert_eq!(after(2_000_000_000, done(0.0, accept + 1.0, 0)), 2_000_000_000, "no job, no reading");
}

#[test]
fn with_nothing_of_the_apps_own_ahead_the_cap_is_exactly_what_it_was() {
    // Every size, time and standing cap: a job nothing was ahead of, and (excused or not before it)
    // the same cap, to the step.
    for cap in [0u64, 4_000_000, 90_000_000, 4_000_000_000, 80_000_000_000] {
        for steps in [0.0, 1e5, 3.78e6, 8.96e6, 2.7e7, 3.9e8, 4.1e8, 3.7e10] {
            for ms in [0.0, 3.0, 59.0, 61.0, 399.0, 600.0, 601.0, 895.0, 2_469.0] {
                for explicit in [false, true] {
                    for excused in [0, 4] {
                        let mut q = quick(1.2e11);
                        let d = done(steps, ms, 0);
                        let got = wall_price(WallState { cap, excused }, &mut q, &d, explicit);
                        let want = wall_cap_step(cap, d.steps, d.price_us as f64 / 1000.0, explicit);
                        assert_eq!((got.cap, got.excused), (want, 0), "{cap} {steps:e} {ms} {explicit}");
                    }
                }
            }
        }
    }
}
