//! The tour render's liveness pump (`liveness_pump_with`): work done stamps liveness, a frozen
//! count does not (so the watchdog still sees a wedged dispatch), and dropping it returns at once.

use super::*;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

fn pump(every_ms: u64) -> (Arc<AtomicU64>, Arc<AtomicU64>, ProgressPump) {
    let count = Arc::new(AtomicU64::new(0));
    let stamps = Arc::new(AtomicU64::new(0));
    let (c, s) = (count.clone(), stamps.clone());
    let p = liveness_pump_with(
        move || c.load(Ordering::Relaxed),
        move || {
            s.fetch_add(1, Ordering::Relaxed);
        },
        Duration::from_millis(every_ms),
    );
    (count, stamps, p)
}

#[test]
fn passes_finishing_stamp_liveness() {
    let (count, stamps, p) = pump(40);
    for _ in 0..20 {
        count.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(p);
    let n = stamps.load(Ordering::Relaxed);
    assert!(n >= 5, "500 ms of passes, a look every 40 ms: {n} stamps");
}

#[test]
fn a_frozen_count_never_stamps_so_a_wedged_dispatch_still_reads_as_one() {
    let (_count, stamps, p) = pump(20);
    std::thread::sleep(Duration::from_millis(300));
    drop(p);
    assert_eq!(stamps.load(Ordering::Relaxed), 0);
}

#[test]
fn dropping_the_pump_does_not_wait_out_its_period() {
    let (_count, _stamps, p) = pump(60_000);
    let t = std::time::Instant::now();
    drop(p);
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "dropping took {:?}",
        t.elapsed()
    );
}
