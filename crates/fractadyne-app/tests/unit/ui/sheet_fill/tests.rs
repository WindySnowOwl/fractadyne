use super::*;

/// A thumbnail of a dual view's pane, 320x487, at 8 times supersampling: four texels a texel of it.
/// A round of these starts with six.
const HEAVY: u64 = 320 * 487 * 4;

/// Sends the next batch and brings it back `ms` later. Returns its cells.
fn step(f: &mut SheetFill, on_screen: &[usize], ms: f64) -> Vec<usize> {
    assert!(!f.waiting());
    let cells = f.next(on_screen);
    if !cells.is_empty() {
        let back = f.sent(&cells, 1_000_000);
        assert!(f.waiting() && f.is_out(), "a batch is out until it comes back");
        back(1_000_000 + (ms * 1000.0) as u64);
        assert!(!f.waiting() && !f.is_out());
    }
    cells
}

fn begun(count: usize, texels: u64) -> SheetFill {
    let mut f = SheetFill::default();
    f.begin(count, texels, false);
    f
}

#[test]
fn the_first_batch_is_small_and_always_a_cell() {
    assert_eq!(begun(190, HEAVY).next(&[]).len(), 6);
    assert_eq!(begun(190, HEAVY / 4).next(&[]).len(), 25);
    assert_eq!(begun(190, u64::MAX).next(&[]).len(), 1);
    assert_eq!(begun(190, 0).next(&[]).len(), 190);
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
    assert!(f.next(&[100, 7]).is_empty() && !f.wants(&[100, 7]));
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
fn after_a_late_first_batch_only_the_cells_on_screen_are_drawn() {
    let mut f = begun(190, HEAVY);
    assert_eq!(step(&mut f, &[9], 300.0), [9, 0, 1, 2, 3, 4]);
    assert!(f.next(&[9]).is_empty() && !f.busy(&[9]), "none on screen is out of date");
    // Scrolled: the cells now on screen are drawn.
    assert_eq!(step(&mut f, &[20, 21], 300.0), [20, 21]);
    assert!(f.next(&[20, 21]).is_empty());
    // One back soon: the others again.
    assert_eq!(step(&mut f, &[22], 20.0), [22]);
    assert_eq!(step(&mut f, &[22], 300.0), [5, 6, 7, 8, 10, 11]);
    assert!(f.next(&[22]).is_empty());
    // So does a new round.
    f.begin(190, HEAVY, true);
    assert_eq!(f.next(&[22]), [22, 0, 1, 2, 3, 4]);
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
    let cells = f.next(&[]);
    assert_eq!(cells.len(), 50);
    let back = f.sent(&cells, 0);
    f.changed(HEAVY);
    back(10_000);
    assert!(!f.waiting());
    assert_eq!(f.next(&[]).len(), 6);
    // And cheaper again: a first batch of what it is now, not what the batches had grown to.
    f.changed(HEAVY / 4);
    assert_eq!(f.next(&[]).len(), 25);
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
    // The view changed: those six stay shown, and all ten are to be drawn.
    f.begin(10, HEAVY, true);
    assert_eq!(shown(&f), [0, 1, 2, 3, 4, 5]);
    assert_eq!(step(&mut f, &[], 20.0), [0, 1, 2, 3, 4, 5]);
    assert_eq!(step(&mut f, &[], 20.0), [6, 7, 8, 9]);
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
        let cells = f.next(&[]);
        let back = f.sent(&cells, 0);
        f.begin(190, HEAVY, true);
        assert!(f.waiting(), "still out");
        back(ms * 1000);
        assert!(!f.waiting());
        assert_eq!(f.next(&[]).len(), 6, "{ms} ms");
    }
}

/// Whatever a card takes, if it is steady while the view is: no batch takes the GPU longer than a
/// first one, or than twice [`GROW_MS`]. Each takes `fixed`, and `per_cell` for each cell, and is
/// seen to be back at the next frame after that. In half the cases the view changes after two
/// batches, and from then a cell takes 20 times as long.
#[test]
fn no_batch_takes_longer_than_a_first_one_or_twice_the_time_that_lets_one_grow() {
    let (mut grew, mut changed) = (0, 0);
    for texels in [320 * 184, HEAVY / 4, HEAVY, 40 * HEAVY] {
        for per_cell in [0.01, 0.1, 0.35, 1.0, 5.3, 20.0, 60.0, 250.0] {
            for fixed in [0.0, 5.0, 30.0, 100.0] {
                for frame in [7.0, 16.7, 33.3] {
                    for changes in [false, true] {
                        let mut f = begun(1000, texels);
                        let mut first = f.next(&[4, 5]).len();
                        let mut per_cell = per_cell;
                        let mut batches = 0;
                        while f.busy(&[4, 5]) {
                            if changes && batches == 2 {
                                per_cell *= 20.0;
                                f.changed(texels * 4);
                                first = begun(1000, texels * 4).next(&[4, 5]).len();
                                changed += 1;
                            }
                            let cost = |n: usize| fixed + per_cell * n as f64;
                            let n = f.next(&[4, 5]).len();
                            let limit = cost(first).max(2.0 * GROW_MS);
                            assert!(
                                cost(n) <= limit + 1e-9,
                                "{n} cells took {} ms, over {limit} ({texels} texels, {per_cell} ms a cell, {fixed} ms, {frame} ms a frame)",
                                cost(n)
                            );
                            grew += usize::from(n > first);
                            step(&mut f, &[4, 5], (cost(n) / frame).ceil().max(1.0) * frame);
                            batches += 1;
                            assert!(batches <= 1000);
                        }
                        assert!(!f.wants(&[4, 5]), "the cells on screen are always drawn");
                    }
                }
            }
        }
    }
    assert!(grew > 100 && changed > 100, "batches grew {grew} times and the view changed {changed}: without them this shows nothing");
}
