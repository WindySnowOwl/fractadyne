use super::*;

#[test]
fn a_refresh_stops_before_a_pass_on_other_values() {
    for (own, next) in (0..3).flat_map(|a| (0..3).map(move |b| (a, b))) {
        assert_eq!(must_stop(true, own, next), own != next, "{own} then {next}");
        assert!(!must_stop(false, own, next), "switched off, it is as today");
    }
}

#[test]
fn the_record_says_what_differs() {
    use seen::*;
    let v = |set, drawn, shown| Values { set, drawn, shown };
    assert_eq!(seen_bits(true, v(1, 1, Some(1)), None), TRACKED);
    assert_eq!(seen_bits(true, v(1, 1, Some(1)), Some(1)), TRACKED);
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), None), TRACKED | SET_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 2, Some(1)), None), TRACKED | SHOWN_DIFFERS);
    assert_eq!(seen_bits(true, v(1, 1, None), None), TRACKED | SHOWN_UNKNOWN);
    assert_eq!(seen_bits(true, v(2, 2, Some(2)), Some(1)), TRACKED | REFRESH_DIFFERS);
    assert_eq!(seen_bits(false, v(2, 1, None), Some(9)), 0, "not tracked: nothing else");
    // ⛔What is SET does not matter to the last three: the slider moves on while the view draws. A
    // refresh of the values drawn is right then, and one of the values set is not.
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), Some(1)), TRACKED | SET_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), Some(2)), TRACKED | SET_DIFFERS | REFRESH_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 1, Some(2)), None), TRACKED | SET_DIFFERS | SHOWN_DIFFERS);
    let some = [None, Some(0), Some(1), Some(2)];
    for (set, drawn) in (0..3).flat_map(|s| (0..3).map(move |d| (s, d))) {
        for (shown, refresh) in some.into_iter().flat_map(|s| some.into_iter().map(move |r| (s, r))) {
            let bits = seen_bits(true, v(set, drawn, shown), refresh);
            let has = |bit: u8| bits & bit != 0;
            let case = (set, drawn, shown, refresh);
            assert!(has(TRACKED), "{case:?}");
            assert_eq!(has(SET_DIFFERS), set != drawn, "{case:?}");
            assert_eq!(has(SHOWN_DIFFERS), shown.is_some() && shown != Some(drawn), "{case:?}");
            assert_eq!(has(SHOWN_UNKNOWN), shown.is_none(), "{case:?}");
            assert_eq!(has(REFRESH_DIFFERS), refresh.is_some() && refresh != Some(drawn), "{case:?}");
        }
    }
    let all = [TRACKED, SET_DIFFERS, SHOWN_DIFFERS, SHOWN_UNKNOWN, REFRESH_DIFFERS];
    assert_eq!(all.iter().fold(0, |a, b| a | b).count_ones(), 5, "one bit each");
}
