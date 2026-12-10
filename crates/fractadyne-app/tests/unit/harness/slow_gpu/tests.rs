use super::*;

#[test]
fn an_unknown_card_slower_than_the_suite_is_sized_for_gets_the_guard() {
    // The RTX 3080's table cost and the default card's: priced only.
    assert!(!Policy::new(5.35e-9, false, true).enforce);
    assert!(!Policy::new(SIZED_FOR_MS_PER_STEP, false, false).enforce);
    // Slower, with no entry of its own: enforced.
    assert!(Policy::new(SIZED_FOR_MS_PER_STEP * 1.01, false, false).enforce);
    assert!(Policy::new(4.2e-6, false, false).enforce);
    // A simulation always enforces.
    assert!(Policy::new(1.0e-9, true, false).enforce);
    assert!(Policy::new(1.0e-9, true, true).enforce);
    // A cost that is not a positive number cannot show an unknown card is fast enough.
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(Policy::new(bad, false, false).enforce, "{bad}");
    }
}

#[test]
fn a_card_with_its_own_calibration_entry_is_never_throttled() {
    // beta.23's battery on the RX 6800 XT: the probe read 3.618e-8 ms per step (1.9x the sizing),
    // and the guard refused 177 passes that beta.22 had run there.
    let radeon = Policy::new(3.618e-8, false, true);
    assert!(!radeon.enforce);
    assert!(radeon.describe(None).contains("its own calibration entry"), "{}", radeon.describe(None));
    // Whatever the probe reads, or fails to.
    for read in [4.2e-6, 0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(!Policy::new(read, false, true).enforce, "{read}");
    }
}

#[test]
fn a_skip_fails_the_run_only_on_a_card_with_its_own_entry() {
    assert!(skips_fail(true, false));
    assert!(!skips_fail(false, false));
    // A preview of a slower card's run is not this card's verdict.
    assert!(!skips_fail(true, true));
    assert!(!skips_fail(false, true));
    // A simulation previews by default.
    let p = Policy::new(4.2e-6, true, true);
    assert!(p.simulated && p.preview && p.enforce);
    assert!(!Policy::new(4.2e-6, false, true).preview);
}

#[test]
fn the_simulation_reads_a_cost_and_an_optional_gate() {
    assert_eq!(parse_simulation("4.2e-6"), Ok(Simulation { ms_per_step: 4.2e-6, gate: false }));
    assert_eq!(parse_simulation(" 4.2e-6,gate "), Ok(Simulation { ms_per_step: 4.2e-6, gate: true }));
    // Unreadable is an error, never a silent default.
    for bad in ["", "fast", "0", "-1", "nan", "inf", "4.2e-6,gat", "4.2e-6,"] {
        assert!(parse_simulation(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_heaviest_mode_prices_highest() {
    assert_eq!(mode_ratio(1), 1.0);
    assert!(mode_ratio(0) > mode_ratio(1));
    assert!(mode_ratio(2) > mode_ratio(0));
    // An unknown mode is priced as the dearest.
    assert_eq!(mode_ratio(7), mode_ratio(2));
}

#[test]
fn the_crash_case_is_refused_on_the_gt_710_and_admitted_on_the_3080() {
    // 2026-11-01: "home 1x, 50k iter" is one 220x220 pass of 50,000 iterations in direct mode, and
    // the GT 710 ran it past 2 s (so its direct step costs at least ~4e-6 ms).
    let steps = 220.0 * 220.0 * 50_000.0;
    let gt710 = Policy::new(4.2e-6, false, false);
    assert!(gt710.enforce);
    assert!(steps * gt710.ms_per_step * mode_ratio(1) > LIMIT_MS);
    let rtx3080 = Policy::new(5.35e-9, false, true);
    assert!(!rtx3080.enforce);
    assert!(steps * rtx3080.ms_per_step * mode_ratio(1) < LIMIT_MS);
}

#[test]
fn a_step_cost_is_read_from_the_slowest_wall() {
    let (ms, worst) = step_cost(&[10.0, 30.0, 20.0], 1000, 10).unwrap();
    assert_eq!(worst, 30.0);
    assert!((ms - 30.0 / 10_000.0).abs() < 1e-15);
    // Walls that are not positive numbers are not readings.
    assert_eq!(step_cost(&[f64::NAN, 0.0, -1.0], 1000, 10), None);
    assert_eq!(step_cost(&[], 1000, 10), None);
    let (_, worst) = step_cost(&[f64::NAN, 5.0], 1000, 10).unwrap();
    assert_eq!(worst, 5.0);
}

fn measured(ms_per_step: f64) -> Measured {
    Measured { ms_per_step, iters: 8192, pass_ms: ms_per_step * 1024.0 * 768.0 * 8192.0, gpu_ms: None, fixed_ms: 0.3, again: 0 }
}

fn measured_at(ms_per_step: f64, iters: u32) -> Measured {
    Measured { iters, ..measured(ms_per_step) }
}

#[test]
fn the_second_lap_keeps_the_slower_reading_unless_the_clock_came_up() {
    let first = Measured { fixed_ms: 8.45, ..measured_at(3.16e-8, 1024) };
    // Read far faster at the same iterations: the first was a clock still coming up.
    assert_eq!(second_lap(&first, measured_at(5.6e-9, 1024)), None);
    assert_eq!(second_lap(&first, measured_at(3.16e-8 / 1.2, 1024)), None);
    // Within the jitter it stands; a slower re-measure stands in its place, with the first's
    // 2-iteration pass (a re-measure has none).
    assert_eq!(second_lap(&first, measured_at(3.0e-8, 1024)), Some(first.clone()));
    let slower = second_lap(&first, Measured { fixed_ms: 40.0, ..measured_at(3.3e-8, 1024) }).unwrap();
    assert_eq!((slower.ms_per_step, slower.fixed_ms, slower.again), (3.3e-8, 8.45, 0));
    // A re-measure that is not a number leaves the first.
    assert_eq!(second_lap(&first, measured_at(f64::NAN, 1024)), Some(first.clone()));
}

/// The RTX 3080 from a cold start (2026-12-10): direct read 3.16e-8 ms a step at 1,024 iterations
/// on a clock not yet up; warm it ramps to 8,192 and reads about 9e-9.
#[test]
fn a_mode_timed_on_a_clock_still_coming_up_is_measured_again() {
    let mut calls = Vec::new();
    let found = confirm_mode("direct", Ok(measured_at(3.16e-8, 1024)), |at| {
        calls.push(at);
        Ok(match at {
            Some(1024) => measured_at(5.6e-9, 1024),
            None => measured_at(9.0e-9, 8192),
            Some(_) => measured_at(9.1e-9, 8192),
        })
    })
    .unwrap();
    assert_eq!(calls, [Some(1024), None, Some(8192)]);
    assert_eq!((found.iters, found.ms_per_step, found.again), (8192, 9.1e-9, 1));
}

#[test]
fn a_warm_mode_pays_one_pass_and_a_failed_re_measure_leaves_the_first() {
    let mut calls = 0;
    let first = measured_at(9.0e-9, 8192);
    let found = confirm_mode("direct", Ok(first.clone()), |_| {
        calls += 1;
        Ok(measured_at(8.8e-9, 8192))
    });
    assert_eq!((found, calls), (Ok(first.clone()), 1));
    let found = confirm_mode("direct", Ok(first.clone()), |_| Err("lost".into()));
    assert_eq!(found, Ok(first.clone()));
    // A ramp that fails after a fast re-measure leaves the first too, the slower.
    let found = confirm_mode("direct", Ok(first.clone()), |at| match at {
        Some(_) => Ok(measured_at(1.0e-9, 8192)),
        None => Err("lost".into()),
    });
    assert_eq!(found, Ok(first.clone()));
    // A mode that was not measured stays so, and nothing is timed.
    let mut timed = false;
    let found = confirm_mode("floatexp", Err("no".into()), |_| {
        timed = true;
        Ok(first.clone())
    });
    assert_eq!((found, timed), (Err("no".into()), false));
}

#[test]
fn a_clock_that_keeps_coming_up_is_measured_again_at_most_three_times() {
    let mut calls = 0;
    let mut ms = 1.0e-7;
    let found = confirm_mode("df32", Ok(measured_at(ms, 1024)), |at| {
        calls += 1;
        // Every re-measure reads 2x faster than the last reading, every ramp as fast again.
        if at.is_some() {
            ms /= 2.0;
        }
        Ok(measured_at(ms, 1024))
    })
    .unwrap();
    assert_eq!(calls, 2 * CONFIRM_ROUNDS as usize);
    assert_eq!(found.again, CONFIRM_ROUNDS);
}

#[test]
fn each_mode_is_priced_by_its_own_measurement_when_it_has_one() {
    let profile = SpeedProfile {
        modes: vec![(1, "direct", Ok(measured(1.0e-8))), (0, "df32", Ok(measured(5.0e-8))), (2, "floatexp", Err("no".into()))],
    };
    let p = Policy::new(1.0e-8, false, false).with_profile(&profile);
    assert_eq!(p.mode_ms, [Some(5.0e-8), Some(1.0e-8), None]);
    // Mandelbrot (formula 0) has the same factor in both modes, so df32 prices at 5x direct, its
    // measured ratio, not mode_ratio's 5.2.
    let ratio = p.step_ms(0, 0) / p.step_ms(1, 0);
    assert!((ratio - 5.0).abs() < 1e-9, "{ratio}");
    // A mode the profile could not measure falls back to direct x mode_ratio.
    assert_eq!(p.mode_ms[2], None);
    // A simulated card has no profile of its own: its modes are priced from its direct cost.
    let sim = Policy::new(4.2e-6, true, false).with_profile(&profile);
    assert_eq!(sim.mode_ms, [None; 3]);
}

#[test]
fn the_profile_report_shows_every_mode_the_calibration_and_an_entry() {
    let mut fe = measured(1.5e-7);
    fe.gpu_ms = Some(900.0);
    let profile = SpeedProfile {
        modes: vec![(1, "direct", Ok(measured(3.6e-8))), (0, "df32", Ok(measured(4.9e-8))), (2, "floatexp", Ok(fe))],
    };
    let s = profile.lines("AMD Radeon RX 6800 XT", Some((9.6e-9, 4.95e-8, true)));
    assert!(s.contains("direct: 3.600e-8 ms per step by the wall"), "{s}");
    assert!(s.contains("df32: 4.900e-8"), "{s}");
    assert!(s.contains("1.36x direct"), "{s}");
    assert!(s.contains("no GPU clock"), "{s}");
    assert!(s.contains("GPU clock 1.397e-7 (900.0 ms)"), "{s}");
    assert!(s.contains("calibration table for this card (its own entry): direct 9.600e-9, df32 4.950e-8"), "{s}");
    assert!(s.contains("slug = \"amd-radeon-rx-6800-xt\""), "{s}");
    assert!(s.contains("direct_ms_per_step = 3.600e-8"), "{s}");
    // A mode that failed says why, and without direct and df32 there is no entry to propose.
    let partial = SpeedProfile { modes: vec![(1, "direct", Err("the measuring pass failed: lost".into()))] };
    let s = partial.lines("x", None);
    assert!(s.contains("direct: not measured (the measuring pass failed: lost)"), "{s}");
    assert!(!s.contains("[[adapter]]"), "{s}");
}
