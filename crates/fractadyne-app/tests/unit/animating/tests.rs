//! Pause all's rules (design/command-palette.md §4.10, stage B10): what it holds, what lets go, and
//! what the status bar's item reads. The clocks held by them are the walk's (`animating-pause`).

use super::*;
use Animation as A;

#[test]
fn pause_all_holds_what_is_on_and_resume_lets_every_one_go() {
    let on = [A::Palette, A::Light, A::Masses];
    let mut h = Held::default();
    assert_eq!(h.toggle(&on), Toggled::Paused);
    for a in Animation::ALL {
        assert_eq!(h.holds(a), on.contains(&a), "{a:?}");
    }
    assert_eq!(h.item(&on), Item::Paused);
    // Resume hands back exactly what it held, for their clocks to start again, and holds nothing.
    assert_eq!(h.toggle(&on), Toggled::Resumed(on.to_vec()));
    assert!(h.is_empty());
    assert!(Animation::ALL.iter().all(|a| !h.holds(*a)));
    assert_eq!(h.item(&on), Item::Animating);
}

#[test]
fn with_nothing_on_the_toggle_does_nothing_and_the_item_hides() {
    let mut h = Held::default();
    assert_eq!(h.toggle(&[]), Toggled::Nothing);
    assert!(h.is_empty());
    assert_eq!(h.item(&[]), Item::Hidden);
}

/// Switched off while held, an animation lets go: switched on again, it runs. A Play button pressed
/// during a pause must not look dead.
#[test]
fn one_switched_off_while_held_runs_when_switched_on_again() {
    let mut h = Held::default();
    h.pause(&[A::Masses, A::Light]);
    // The masses' Pause button, then a frame.
    h.keep_only(&[A::Light]);
    assert!(!h.holds(A::Masses) && h.holds(A::Light));
    // Play again: on, and not held.
    let on = [A::Light, A::Masses];
    assert!(!h.holds(A::Masses));
    assert_eq!(h.item(&on), Item::Animating, "the masses move, so the item says so");
    // P now resumes the light (only it is handed back), not a second pause over the masses.
    assert_eq!(h.toggle(&on), Toggled::Resumed(vec![A::Light]));
    assert!(h.is_empty());
}

/// Started after Pause all, an animation runs beside the held ones; the item reads Animating while
/// anything moves, Paused only when everything on is held.
#[test]
fn one_started_after_the_pause_runs_and_the_item_says_so() {
    let mut h = Held::default();
    h.pause(&[A::Palette]);
    assert_eq!(h.item(&[A::Palette]), Item::Paused);
    let on = [A::Palette, A::OrbitDot];
    h.keep_only(&on);
    assert!(h.holds(A::Palette) && !h.holds(A::OrbitDot));
    assert_eq!(h.item(&on), Item::Animating);
}

#[test]
fn every_animation_has_a_name_of_its_own() {
    let names: Vec<String> = Animation::ALL.iter().map(|a| a.name()).collect();
    for (i, n) in names.iter().enumerate() {
        assert!(!n.trim().is_empty(), "{:?}", Animation::ALL[i]);
        assert_eq!(names.iter().filter(|m| *m == n).count(), 1, "{n} twice");
    }
}
