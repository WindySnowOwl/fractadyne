use super::{picture_decides, GridPicture};

fn picture(key: u64, w: u64, h: u64, full: bool) -> GridPicture {
    GridPicture { key, px: w * h, full }
}

/// The first finished picture decides, however small it is, and so does another picture.
#[test]
fn a_new_picture_decides() {
    assert!(picture_decides(None, picture(1, 161, 126, false)));
    assert!(picture_decides(Some(picture(1, 1280, 800, true)), picture(2, 161, 126, false)));
}

/// ⭐The same picture again (the next anti-aliasing stage, a grid drawn over after the average started
/// again) changes nothing: colors that followed it could restart the average for ever.
#[test]
fn the_same_picture_again_does_not() {
    let full = picture(1, 1280, 800, true);
    assert!(!picture_decides(Some(full), full));
    assert!(!picture_decides(Some(full), picture(1, 1200, 750, false)));
}

/// A slow card's grids, each finer than the last: a few of them decide, and the panel's own size always
/// does, so every opening of the view ends on the same reading.
#[test]
fn a_finer_picture_decides_when_it_is_worth_it() {
    let coarse = picture(1, 400, 250, false);
    assert!(!picture_decides(Some(coarse), picture(1, 500, 312, false)));
    assert!(picture_decides(Some(coarse), picture(1, 600, 375, false)));
    let nearly = picture(1, 1200, 750, false);
    assert!(picture_decides(Some(nearly), picture(1, 1280, 800, true)));
}
