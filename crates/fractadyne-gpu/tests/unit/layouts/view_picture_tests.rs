//! `ViewPicture::after_pass`: what a view's texture holds after each pass, for the thumbnails drawn
//! from it (they are drawn only from a whole picture, and again only for another one).

use super::*;

/// The passes `(whole, sample)`, in order, from `p`.
fn after(p: ViewPicture, passes: &[(bool, u32)]) -> ViewPicture {
    passes.iter().fold(p, |p, (whole, sample)| p.after_pass(*whole, *sample))
}

#[test]
fn a_walk_is_a_picture_only_after_its_last_pass() {
    let none = ViewPicture::default();
    assert_eq!(none, ViewPicture { id: 0, whole: false });
    let part = after(none, &[(false, 0), (false, 0)]);
    assert_eq!(part, ViewPicture { id: 0, whole: false });
    assert_eq!(after(part, &[(true, 0)]), ViewPicture { id: 1, whole: true });
}

#[test]
fn another_picture_has_another_number() {
    let first = after(ViewPicture::default(), &[(true, 0)]);
    let begun = after(first, &[(false, 0)]);
    assert_eq!(begun, ViewPicture { id: 1, whole: false }, "drawn over, and no other picture yet");
    assert_eq!(after(begun, &[(true, 0)]), ViewPicture { id: 2, whole: true });
}

/// Each sample calculates the view again from the start, so the texture is not whole through its
/// walk; whole again, it shows the same picture.
#[test]
fn a_supersampling_sample_is_the_same_picture() {
    let mut p = after(ViewPicture::default(), &[(false, 0), (true, 0)]);
    for sample in 1..24 {
        p = after(p, &[(false, sample)]);
        assert_eq!(p, ViewPicture { id: 1, whole: false });
        p = after(p, &[(false, sample), (true, sample)]);
        assert_eq!(p, ViewPicture { id: 1, whole: true });
    }
}

/// A view that first came whole as a later sample (its first was never finished here) has a number
/// all the same: 0 is "no picture yet".
#[test]
fn the_first_whole_picture_is_numbered_whatever_its_sample() {
    assert_eq!(after(ViewPicture::default(), &[(false, 0), (true, 3)]), ViewPicture { id: 1, whole: true });
}
