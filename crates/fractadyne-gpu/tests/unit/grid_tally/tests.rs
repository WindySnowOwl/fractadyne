use super::{tally_step, GridTally, Tally, TallyBins};

fn piece(grid: u64, piece: u32, last: bool) -> Option<GridTally> {
    Some(GridTally { grid, piece, last })
}

fn bins(base: f32) -> TallyBins {
    TallyBins { norm_sig: 7, norm_base: base, ..Default::default() }
}

/// The pieces of `run` in turn, each with its own bins: the count at the end, and which passes added to
/// the counters as they stood.
fn drawn(run: &[Option<GridTally>]) -> (Option<Tally>, Vec<bool>) {
    let mut held = None;
    let mut kept = Vec::new();
    for (i, &p) in run.iter().enumerate() {
        let (next, keep) = tally_step(held, p, bins(i as f32));
        held = next;
        kept.push(keep);
    }
    (held, kept)
}

/// A grid drawn piece by piece: cleared for the first, added to by the rest, whole after the last, and
/// binned as its first piece was whatever the app asked for since.
#[test]
fn a_grid_counts_from_its_first_piece_to_its_last() {
    let (t, kept) = drawn(&[piece(3, 0, false), piece(3, 1, false), piece(3, 2, true)]);
    assert_eq!(kept, [false, true, true]);
    let t = t.expect("a count");
    assert!(t.whole && t.grid == 3);
    assert_eq!(t.bins, bins(0.0));
    // Part-way there is a count, and nothing to read yet.
    let (t, _) = drawn(&[piece(3, 0, false), piece(3, 1, false)]);
    assert!(!t.expect("a count").whole);
}

#[test]
fn a_grid_of_one_piece_is_whole_at_once() {
    let (t, kept) = drawn(&[piece(9, 0, true)]);
    assert_eq!(kept, [false]);
    assert!(t.expect("a count").whole);
}

/// A piece that never came, one sent twice, and a pass of another kind in between: no reading.
#[test]
fn a_grid_with_a_gap_is_never_read() {
    for run in [
        vec![piece(3, 0, false), piece(3, 2, true)],
        vec![piece(3, 0, false), piece(3, 1, false), piece(3, 1, false), piece(3, 2, true)],
        vec![piece(3, 0, false), None, piece(3, 1, true)],
        vec![piece(3, 1, false), piece(3, 2, true)],
    ] {
        let (t, kept) = drawn(&run);
        assert_eq!(t, None, "{run:?}");
        assert_eq!(kept.last(), Some(&false), "{run:?}");
    }
}

/// Another grid's piece never adds to this one's count, and a new grid starts over.
#[test]
fn another_grid_starts_over() {
    let (t, kept) = drawn(&[piece(3, 0, false), piece(4, 1, true)]);
    assert_eq!((t, kept), (None, vec![false, false]));
    let (t, kept) = drawn(&[piece(3, 0, false), piece(3, 1, false), piece(4, 0, false), piece(4, 1, true)]);
    assert_eq!(kept, [false, true, false, true]);
    let t = t.expect("a count");
    assert!(t.whole && t.grid == 4);
    assert_eq!(t.bins, bins(2.0));
}
