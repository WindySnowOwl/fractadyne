use super::*;

/// A thumbnail of a dual view's pane, 320x487, at 8 times supersampling: four texels a texel of it.
/// A round of these starts with six.
const HEAVY: u64 = 320 * 487 * 4;

/// When every batch below is sent, in µs. [`step_at`] takes a time of its own.
const T: u64 = 1_000_000;

/// Sends the next batch at `now` and brings it back `ms` later. Returns its cells.
fn step_at(f: &mut SheetFill, on_screen: &[usize], now: u64, ms: f64) -> Vec<usize> {
    assert!(!f.waiting(now));
    let cells = f.next(on_screen, now);
    if !cells.is_empty() {
        let back = f.sent(&cells, on_screen, now);
        assert!(f.waiting(now) && f.is_out(), "a batch is out until it comes back");
        let then = now + (ms * 1000.0) as u64;
        back(then);
        assert!(!f.waiting(then) && !f.is_out());
    }
    cells
}

/// [`step_at`] the same time, so that a rest never ends.
fn step(f: &mut SheetFill, on_screen: &[usize], ms: f64) -> Vec<usize> {
    step_at(f, on_screen, T, ms)
}

fn next(f: &SheetFill, on_screen: &[usize]) -> Vec<usize> {
    f.next(on_screen, T)
}

fn begun(count: usize, texels: u64) -> SheetFill {
    let mut f = SheetFill::default();
    f.begin(count, texels, false);
    f
}

#[test]
fn the_first_batch_is_small_and_always_a_cell() {
    assert_eq!(next(&begun(190, HEAVY), &[]).len(), 6);
    assert_eq!(next(&begun(190, HEAVY / 4), &[]).len(), 25);
    assert_eq!(next(&begun(190, u64::MAX), &[]).len(), 1);
    assert_eq!(next(&begun(190, 0), &[]).len(), 190);
}

#[test]
fn the_cells_on_screen_come_first() {
    let mut f = begun(190, HEAVY);
    assert!(f.wants(&[50, 51]));
    assert_eq!(step(&mut f, &[50, 51], 60.0), [50, 51, 0, 1, 2, 3]);
    assert!(!f.wants(&[50, 51]));
    // The screen scrolled: the cells now on it come first, but not the one already drawn.
    assert_eq!(step(&mut f, &[51, 52], 60.0), [52, 4, 5, 6, 7, 8]);
}

#[test]
fn every_cell_is_drawn_once_a_round() {
    let mut f = begun(190, HEAVY);
    let (mut seen, mut sizes) = (Vec::new(), Vec::new());
    while f.busy(&[100, 7]) {
        let cells = step(&mut f, &[100, 7], 20.0);
        sizes.push(cells.len());
        seen.extend(cells);
    }
    assert_eq!(sizes, [6, 12, 24, 48, 96, 4]);
    assert_eq!(seen[..2], [100, 7]);
    seen.sort_unstable();
    assert_eq!(seen, (0..190).collect::<Vec<_>>());
    assert!(next(&f, &[100, 7]).is_empty() && !f.wants(&[100, 7]));
}

#[test]
fn a_batch_grows_holds_or_shrinks_by_its_own_time() {
    let mut f = begun(190, HEAVY);
    assert_eq!(step(&mut f, &[], 39.0).len(), 6);
    assert_eq!(step(&mut f, &[], 39.0).len(), 12, "back soon: twice as many");
    assert_eq!(step(&mut f, &[], 40.0).len(), 24);
    assert_eq!(step(&mut f, &[], 80.0).len(), 24, "neither soon nor late: as many");
    assert_eq!(step(&mut f, &[], 81.0).len(), 24);
    assert_eq!(step(&mut f, &[], 60.0).len(), 12, "late: half as many");
}

/// Late is also what waiting behind a view's own work looks like, so a batch never gets smaller than
/// the first.
#[test]
fn a_batch_is_never_smaller_than_the_first() {
    let mut f = begun(190, HEAVY);
    let on_screen: Vec<usize> = (0..30).collect();
    for _ in 0..5 {
        assert_eq!(step(&mut f, &on_screen, 400.0).len(), 6);
    }
    // A larger one that was late: half of it, but no fewer than the first.
    let mut f = begun(190, HEAVY);
    step(&mut f, &[], 20.0);
    f.begin(190, HEAVY, true);
    step(&mut f, &[], 20.0);
    assert_eq!(step(&mut f, &[], 400.0).len(), 12);
    assert_eq!(step(&mut f, &[], 60.0).len(), 6);
}

#[test]
fn a_part_of_a_batch_says_nothing_of_a_larger_one() {
    // 25 are allowed, two are left to draw. Back soon, they allow no more than that.
    let mut f = begun(2, HEAVY / 4);
    assert_eq!(step(&mut f, &[], 10.0), [0, 1]);
    assert_eq!(f.batch, 25);
    // 12 are allowed after a first 6; the four left are late: no more than the first.
    let mut f = begun(10, HEAVY);
    step(&mut f, &[], 20.0);
    assert_eq!(f.batch, 12);
    assert_eq!(step(&mut f, &[], 100.0).len(), 4);
    assert_eq!(f.batch, 6);
}

#[test]
fn after_a_late_first_batch_the_cells_off_the_screen_rest() {
    let mut f = begun(190, HEAVY);
    assert_eq!(step(&mut f, &[9], 300.0), [9, 0, 1, 2, 3, 4]);
    assert_eq!(f.rest(T), Some(0), "not late at 300 ms");
    f.begin(190, HEAVY, true);
    assert_eq!(step(&mut f, &[9], 301.0), [9, 5, 6, 7, 8, 10], "those never drawn before those out of date");
    assert!(next(&f, &[9]).is_empty() && !f.wants(&[9]), "none on screen is out of date");
    assert!(f.busy(&[9]), "the others are still to come");
    // Scrolled: the cells now on screen are drawn.
    assert_eq!(step(&mut f, &[20, 21], 301.0), [20, 21]);
    assert!(next(&f, &[20, 21]).is_empty());
    // One back soon: the others again.
    assert_eq!(step(&mut f, &[22], 20.0), [22]);
    assert_eq!(step(&mut f, &[22], 301.0), [11, 12, 13, 14, 15, 16]);
    assert!(next(&f, &[22]).is_empty());
    // And a new round.
    f.begin(190, HEAVY, true);
    assert_eq!(next(&f, &[22]), [22, 17, 18, 19, 23, 24]);
}

/// PLUTO's RTX 3070 (2026-11-30). It draws frames in threes: two 17 ms apart, then one 105 ms later,
/// and a batch, however little work, is seen to be back some frames after it was sent: here one to
/// four, so after 17 to 244 ms (the longest there was 210). Over 80 ms counted as late once: first
/// that stopped every thumbnail past the first 24 from being drawn, then it made them rest so long
/// that the UI test took its picture before they were. Now none rests, and drawing them all takes
/// no longer than a first batch at a time would.
#[test]
fn slow_frames_alone_make_nothing_rest() {
    const FRAMES: [u64; 3] = [17_000, 17_000, 105_000];
    let on_screen: Vec<usize> = (60..78).collect();
    let mut longest = 0;
    for texels in [HEAVY / 4, HEAVY] {
        for later in 1..=4 {
            for start in 0..3 {
                let mut f = begun(190, texels);
                let (mut frame, mut now, mut drawn) = (start, T, 0);
                while f.busy(&on_screen) {
                    assert_eq!(f.rest(now), Some(0), "{drawn} drawn, {later} frames later");
                    let took: u64 = (0..later).map(|k| FRAMES[(frame + k) % 3]).sum();
                    longest = longest.max(took);
                    drawn += step_at(&mut f, &on_screen, now, took as f64 / 1000.0).len();
                    frame += later;
                    now += took;
                }
                assert_eq!(drawn, 190);
                let first = if texels == HEAVY { 6 } else { 25 };
                // At worst one first batch each time: what the slow frames themselves cost.
                let worst = (190usize.div_ceil(first) as u64) * 139_000 * later as u64 / 3 + 139_000;
                assert!(now - T <= worst, "{} ms, over {} ({texels} texels, {later} frames later)", (now - T) / 1000, worst / 1000);
            }
        }
    }
    assert!(longest > 210_000 && longest < (LATE_MS * 1000.0) as u64, "{longest} us shows nothing");
}

/// One batch that is late, behind a view's own work say, stops nothing for good. A settled view starts
/// no other round, so the rest must be followed by the others.
#[test]
fn one_late_first_batch_stops_nothing_for_good() {
    let on_screen: Vec<usize> = (60..78).collect();
    let mut f = begun(190, HEAVY / 4);
    let first = step_at(&mut f, &on_screen, T, 400.0);
    assert_eq!(first.len(), 25, "the 18 on screen, and 7 others");
    let back = T + 400_000;
    assert_eq!(f.rest(back), Some(REST * 400_000));
    let rested = back + REST * 400_000;
    assert!(f.next(&on_screen, rested - 1).is_empty());
    assert_eq!(f.rest(rested), Some(0));
    let mut now = rested;
    let mut drawn = first.len();
    while f.busy(&on_screen) {
        drawn += step_at(&mut f, &on_screen, now, 20.0).len();
        now += 20_000;
        assert!(now < rested + 1_000_000, "{drawn} drawn");
    }
    assert_eq!(drawn, 190);
    assert!((0..190).all(|k| f.current(k)) && !f.current(190));
}

/// A card that really is slow: after four late batches of cells off the screen, each after ten times
/// as long as the one before took, no more of them. Those on screen are still drawn, and being late
/// themselves counts for nothing. A batch back soon, or a new round, starts the count again.
#[test]
fn the_cells_off_the_screen_are_given_up_after_four_late_batches() {
    let mut f = begun(190, HEAVY);
    let mut now = T;
    let mut tries = 0;
    while let Some(rest) = f.rest(now) {
        now += rest;
        assert_eq!(step_at(&mut f, &[9], now, 500.0).len(), 6);
        now += 500_000;
        tries += 1;
        // Scrolled, over and over: late too, but not counted.
        for k in [40 + 2 * tries, 41 + 2 * tries] {
            assert_eq!(step_at(&mut f, &[k], now, 500.0), [k]);
            now += 500_000;
        }
        assert!(tries <= MAX_LATE as usize);
    }
    assert_eq!(tries, MAX_LATE as usize);
    assert!(!f.busy(&[9]) && f.next(&[9], u64::MAX).is_empty());
    assert!(f.current(9) && !f.current(189), "some cells are left as they were");
    assert!(f.busy(&[180]), "one on screen is still drawn");
    assert_eq!(step_at(&mut f, &[180], now, 20.0), [180]);
    assert_eq!(f.rest(now), Some(0), "and back soon, it starts the count again");
    for _ in 0..MAX_LATE {
        now += f.rest(now).expect("not given up yet");
        step_at(&mut f, &[], now, 500.0);
        now += 500_000;
    }
    assert_eq!(f.rest(now), None);
    f.begin(190, HEAVY, true);
    assert_eq!(f.rest(now), Some(0));
}

/// The view is drawn again while a round is under way, and the cells come from what it is now: an
/// anti-aliased view goes from one texel a thumbnail's texel to four, of a texture 64 times as
/// large. What the batches grew to was what the old picture's cost.
#[test]
fn once_the_view_has_changed_no_batch_is_larger_than_a_first_one() {
    let mut f = begun(1000, HEAVY / 4);
    for n in [25, 50, 100, 200] {
        assert_eq!(step(&mut f, &[], 10.0).len(), n);
    }
    // It changed: now six, however soon the batches come back, as for a round that starts with it.
    f.changed(HEAVY);
    for _ in 0..4 {
        assert_eq!(step(&mut f, &[], 10.0).len(), 6);
    }
    // A batch sent before it changed, back soon after it did: still six.
    let mut f = begun(1000, HEAVY / 4);
    step(&mut f, &[], 10.0);
    let cells = next(&f, &[]);
    assert_eq!(cells.len(), 50);
    let back = f.sent(&cells, &[], T);
    f.changed(HEAVY);
    back(T + 10_000);
    assert!(!f.waiting(T + 10_000));
    assert_eq!(next(&f, &[]).len(), 6);
    // And cheaper again: a first batch of what it is now, not what the batches had grown to.
    f.changed(HEAVY / 4);
    assert_eq!(next(&f, &[]).len(), 25);
    // A new round grows again.
    f.begin(1000, HEAVY, true);
    assert_eq!(step(&mut f, &[], 10.0).len(), 6);
    assert_eq!(step(&mut f, &[], 10.0).len(), 12);
}

#[test]
fn a_round_keeps_the_pictures_that_are_still_the_cells_own() {
    let shown = |f: &SheetFill| (0..12).filter(|k| f.shows(*k)).collect::<Vec<_>>();
    let mut f = begun(10, HEAVY);
    assert!(shown(&f).is_empty());
    step(&mut f, &[], 20.0);
    assert_eq!(shown(&f), [0, 1, 2, 3, 4, 5]);
    // The view changed: those six stay shown, and all ten are to be drawn, the four that show
    // nothing yet first.
    f.begin(10, HEAVY, true);
    assert_eq!(shown(&f), [0, 1, 2, 3, 4, 5]);
    assert_eq!(step(&mut f, &[], 20.0), [6, 7, 8, 9, 0, 1]);
    assert_eq!(step(&mut f, &[], 20.0), [2, 3, 4, 5]);
    // Other palettes in the cells, or another number of them: no picture is a cell's own.
    f.begin(10, HEAVY, false);
    assert!(shown(&f).is_empty());
    step(&mut f, &[], 20.0);
    f.begin(11, HEAVY, true);
    assert!(shown(&f).is_empty());
}

#[test]
fn an_earlier_rounds_batch_is_waited_for_but_does_not_size_the_next() {
    for ms in [5, 500] {
        let mut f = begun(190, HEAVY);
        let cells = next(&f, &[]);
        let back = f.sent(&cells, &[], T);
        f.begin(190, HEAVY, true);
        assert!(f.waiting(T), "still out");
        back(T + ms * 1000);
        assert!(!f.waiting(T + ms * 1000));
        assert_eq!(next(&f, &[]).len(), 6, "{ms} ms");
        assert_eq!(f.rest(T), Some(0), "{ms} ms: nor make it rest");
    }
}

/// Whatever a card takes, if it is steady while the view is: no batch takes the GPU longer than a
/// first one, or than twice [`GROW_MS`], and every cell is drawn unless [`MAX_LATE`] batches in a row
/// are late. Each takes `fixed`, and `per_cell` for each cell, and is seen to be back at the next
/// frame after that. In half the cases the view changes after two batches, and from then a cell takes
/// 20 times as long.
#[test]
fn no_batch_takes_longer_than_a_first_one_or_twice_the_time_that_lets_one_grow() {
    let (mut grew, mut changed, mut gave_up, mut finished) = (0, 0, 0, 0);
    for texels in [320 * 184, HEAVY / 4, HEAVY, 40 * HEAVY] {
        for per_cell in [0.01, 0.1, 0.35, 1.0, 5.3, 20.0, 60.0, 250.0] {
            for fixed in [0.0, 5.0, 30.0, 100.0] {
                for frame in [7.0, 16.7, 33.3] {
                    for changes in [false, true] {
                        let mut f = begun(1000, texels);
                        let mut first = next(&f, &[4, 5]).len();
                        let mut per_cell = per_cell;
                        let mut batches = 0;
                        let mut now = T;
                        while f.busy(&[4, 5]) {
                            now += f.rest(now).filter(|_| !f.wants(&[4, 5])).unwrap_or(0);
                            if changes && batches == 2 {
                                per_cell *= 20.0;
                                f.changed(texels * 4);
                                first = next(&begun(1000, texels * 4), &[4, 5]).len();
                                changed += 1;
                            }
                            let cost = |n: usize| fixed + per_cell * n as f64;
                            let n = f.next(&[4, 5], now).len();
                            assert!(n > 0, "busy, with nothing to draw even after the rest");
                            let limit = cost(first).max(2.0 * GROW_MS);
                            assert!(
                                cost(n) <= limit + 1e-9,
                                "{n} cells took {} ms, over {limit} ({texels} texels, {per_cell} ms a cell, {fixed} ms, {frame} ms a frame)",
                                cost(n)
                            );
                            grew += usize::from(n > first);
                            let ms = (cost(n) / frame).ceil().max(1.0) * frame;
                            step_at(&mut f, &[4, 5], now, ms);
                            now += (ms * 1000.0) as u64;
                            batches += 1;
                            assert!(batches <= 1000);
                        }
                        assert!(!f.wants(&[4, 5]), "the cells on screen are always drawn");
                        let all = (0..1000).all(|k| f.current(k));
                        assert_eq!(all, f.rest(now).is_some() || all, "all of them, or given up");
                        gave_up += usize::from(!all);
                        finished += usize::from(all);
                    }
                }
            }
        }
    }
    let seen = [grew, changed, gave_up, finished];
    assert!(seen.iter().all(|n| *n > 100), "grew, changed, gave up, finished: {seen:?}: without all four this shows little");
}

/// Part-way through a walk the texture shows what has escaped so far on the inside's color.
#[test]
fn thumbnails_are_drawn_only_from_a_whole_picture() {
    let mut f = begun(190, HEAVY);
    assert!(f.ready(true, false) && f.ready(true, true));
    // However long the walk takes.
    for _ in 0..10_000 {
        assert!(!f.ready(false, true));
    }
    assert!(f.ready(true, false));
}

/// A view that stopped part-way for good (a walk given up) shows that picture, so the thumbnails do
/// too; but not for a frame or two with nothing to do, which come between a sample's passes.
#[test]
fn a_view_that_stopped_part_way_is_drawn_from_after_a_while() {
    let mut f = begun(190, HEAVY);
    for _ in 0..5 {
        for _ in 1..IDLE_FRAMES {
            assert!(!f.ready(false, false));
        }
        assert!(!f.ready(false, true), "a pass came: the count starts again");
    }
    for _ in 1..IDLE_FRAMES {
        assert!(!f.ready(false, false));
    }
    assert!(f.ready(false, false) && f.ready(false, false));
    assert!(!f.ready(false, true));
}

/// The note that the view has no picture yet: after half a second without one, not for a frame or
/// two, and never beside thumbnails.
#[test]
fn a_sheet_says_that_it_waits_only_with_nothing_to_show() {
    let mut f = begun(190, HEAVY);
    for _ in 1..UNDRAWN_FRAMES {
        f.ready(false, true);
        assert!(!f.undrawn());
    }
    f.ready(false, true);
    assert!(f.undrawn());
    f.ready(true, false);
    assert!(!f.undrawn(), "whole: the thumbnails come now");
    step(&mut f, &[], 20.0);
    f.begin(190, HEAVY, true);
    for _ in 0..2 * UNDRAWN_FRAMES {
        f.ready(false, true);
        assert!(!f.undrawn(), "some thumbnails are drawn, if out of date");
    }
}

/// Rounds that are each cut short by the next, as while a view refines: every thumbnail gets its
/// turn, not the same first few each time.
#[test]
fn the_cells_longest_out_of_date_are_drawn_first() {
    let mut f = SheetFill::default();
    let mut drawn = [0; 24];
    for _ in 0..4 {
        f.begin(24, HEAVY, true);
        for k in step(&mut f, &[], 60.0) {
            drawn[k] += 1;
        }
    }
    assert_eq!(drawn, [1; 24], "six a round, four rounds");
    // Those on screen still come before older ones off it.
    f.begin(24, HEAVY, true);
    assert_eq!(next(&f, &[20, 3]), [3, 20, 0, 1, 2, 4]);
}

/// What the next supersampling sample waits for: thumbnails to draw now or a batch that is out, not
/// those that rest.
#[test]
fn a_sheet_is_due_while_it_has_something_to_draw_now() {
    let mut f = begun(12, HEAVY);
    assert!(f.due(&[], T));
    let cells = next(&f, &[]);
    let back = f.sent(&cells, &[], T);
    assert!(f.due(&[], T), "a batch is out");
    back(T + 400_000);
    assert!(!f.waiting(T + 400_000));
    let now = T + 400_000;
    assert!(!f.due(&[], now) && f.busy(&[]), "late: the others rest");
    assert!(f.due(&[7], now), "one on screen does not");
    let rested = now + REST * 400_000;
    assert!(f.due(&[], rested));
    step_at(&mut f, &[], rested, 20.0);
    assert!(!f.due(&[], rested) && !f.busy(&[]), "all drawn");
}
