//! Which passes resume a walk the view holds no state for (`ran_why::NO_STATE`): the black picture
//! of 2026-11-29 was a finished walk's empty tail run after another pass had freed its state.

use super::resumes_without_state;

#[test]
fn a_walks_first_pass_makes_its_own_state() {
    assert!(!resumes_without_state(Some([0, 4_000]), false));
    assert!(!resumes_without_state(Some([0, 4_000]), true));
}

#[test]
fn a_later_pass_needs_the_one_before_it() {
    assert!(resumes_without_state(Some([4_000, 8_000]), false));
    assert!(!resumes_without_state(Some([4_000, 8_000]), true));
    // A step-bounded walk's later passes start at 1 or 2: above 0 means "resume".
    assert!(resumes_without_state(Some([1, 25_000]), false));
}

#[test]
fn a_finished_walks_empty_tail_needs_it_too() {
    assert!(resumes_without_state(Some([25_000, 25_000]), false));
    assert!(!resumes_without_state(Some([25_000, 25_000]), true));
}

#[test]
fn a_frame_that_is_not_a_walks_pass_resumes_nothing() {
    assert!(!resumes_without_state(None, false));
    assert!(!resumes_without_state(None, true));
}
