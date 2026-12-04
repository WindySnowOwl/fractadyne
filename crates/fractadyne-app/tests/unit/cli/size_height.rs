//! `cli_export_aspect` — a CLI render's `--size WIDTHxHEIGHT` is the image's size, whatever Export
//! aspect the session saved (2026-12-03: a saved 16:9 turned `--size 640x400` into 640x360, without a
//! word).
use super::cli_export_aspect;
use crate::export_height_for;

/// The height a CLI render's export takes for `--size w`x`h` (`h` = `None` for a bare width) with the
/// session's aspect `session`, from a view `apply_cli_render` set to `w`x`view_h`.
fn height(w: u32, h: Option<u32>, view_h: u32, session: &str) -> u32 {
    export_height_for(w, &cli_export_aspect(h, session), f64::from(w), f64::from(view_h))
}

#[test]
fn a_height_given_is_the_images_whatever_the_sessions_aspect() {
    for session in ["window", "16:9", "4:3", "1:1", "64:27", "no such key"] {
        for (w, h) in [(640, 400), (160, 100), (320, 200), (5120, 2160), (16, 16384), (16384, 16), (1287, 835)] {
            assert_eq!(height(w, Some(h), h, session), h, "--size {w}x{h} with a saved {session:?}");
        }
    }
    // Every size `--size` accepts along a sweep, at the aspect that caused the report.
    for w in (16..=4096).step_by(37) {
        for h in (16..=4096).step_by(41) {
            assert_eq!(height(w, Some(h), h, "16:9"), h, "--size {w}x{h}");
        }
    }
}

/// The rule the test above holds against: the session's aspect does replace the height (the report's
/// case), so the test would fail without `cli_export_aspect`.
#[test]
fn the_sessions_aspect_alone_gives_another_height() {
    assert_eq!(export_height_for(640, "16:9", 640.0, 400.0), 360);
    assert_eq!(export_height_for(160, "16:9", 160.0, 100.0), 90);
}

#[test]
fn a_bare_width_keeps_the_sessions_aspect() {
    assert_eq!(cli_export_aspect(None, "16:9"), "16:9");
    assert_eq!(height(640, None, 400, "16:9"), 360);
    assert_eq!(cli_export_aspect(None, "window"), "window");
    assert_eq!(height(640, None, 400, "window"), 400);
}
