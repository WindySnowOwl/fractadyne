//! One mass or mirror open at a time (design/command-palette.md §4.8, stage B8): the selection's
//! rules. That the panel shows the selected one's rows alone, and a click on a header or a marker
//! selects, is the walk's (`masses-*`).

use super::*;
use Pick::{Element as E, Mass as M};

#[test]
fn removing_the_open_one_folds_all_and_a_later_one_moves_up() {
    assert_eq!(after_remove(Some(M(1)), M(1)), None);
    assert_eq!(after_remove(Some(M(2)), M(0)), Some(M(1)));
    assert_eq!(after_remove(Some(M(0)), M(2)), Some(M(0)));
    // The other list's numbering is its own.
    assert_eq!(after_remove(Some(E(2)), M(0)), Some(E(2)));
    assert_eq!(after_remove(Some(M(1)), E(0)), Some(M(1)));
    assert_eq!(after_remove(Some(E(3)), E(1)), Some(E(2)));
    assert_eq!(after_remove(None, M(0)), None);
}

#[test]
fn a_selection_past_the_list_names_none() {
    assert_eq!(in_range(Some(M(2)), 3, 0), Some(M(2)));
    assert_eq!(in_range(Some(M(3)), 3, 4), None);
    assert_eq!(in_range(Some(E(0)), 4, 0), None);
    assert_eq!(in_range(Some(E(1)), 0, 2), Some(E(1)));
    assert_eq!(in_range(None, 4, 4), None);
}

#[test]
fn a_header_click_opens_it_or_folds_it_when_open() {
    assert_eq!(toggled(None, M(0)), Some(M(0)));
    assert_eq!(toggled(Some(M(0)), M(0)), None);
    // Another one open: this one opens instead, the other folds.
    assert_eq!(toggled(Some(M(0)), E(0)), Some(E(0)));
    assert_eq!(toggled(Some(E(1)), E(2)), Some(E(2)));
}

#[test]
fn a_headers_numbers_are_short() {
    for (v, want) in [
        (0.0, "0"),
        (-0.0, "0"),
        (-0.0001, "0"),
        (0.012, "0.012"),
        (-1.018, "-1.018"),
        (0.1346, "0.135"),
        (2.5, "2.5"),
        (-2.0, "-2"),
        (0.8, "0.8"),
    ] {
        assert_eq!(short(v), want, "{v}");
    }
}
