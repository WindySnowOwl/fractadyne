use super::*;

/// The e4000 spiral's stripe window at 2^1661 (2026-12-09): a few thousandths wide.
const DEEP: (f32, f32) = (0.02261, 0.02513);

/// ⭐A small wobble is held, a real change is taken, both as shares of the window's own width: the
/// trap's rule had a floor of 1/16 of a unit, which would have held a window a few thousandths wide
/// through any change at all.
#[test]
fn the_feed_holds_a_wobble_and_takes_a_change_at_any_width() {
    let w = DEEP.1 - DEEP.0;
    let wobble = (DEEP.0 + 0.02 * w, DEEP.1 - 0.02 * w);
    assert_eq!(stat_window_feed(Some(DEEP), wobble, false), DEEP);
    let moved = (DEEP.0 + 0.5 * w, DEEP.1 + 0.5 * w);
    assert_eq!(stat_window_feed(Some(DEEP), moved, false), moved);
    // At rest on its view only a break moves it: a tenth is held there, a half is not.
    let tenth = (DEEP.0 + 0.1 * w, DEEP.1 + 0.1 * w);
    assert_eq!(stat_window_feed(Some(DEEP), tenth, false), tenth);
    assert_eq!(stat_window_feed(Some(DEEP), tenth, true), DEEP);
    assert_eq!(stat_window_feed(Some(DEEP), moved, true), moved);
    // Nothing held, or nothing finite held: the reading.
    assert_eq!(stat_window_feed(None, DEEP, true), DEEP);
    assert_eq!(stat_window_feed(Some((f32::NAN, 1.0)), DEEP, true), DEEP);
}

/// The glide moves toward the target, lands on it exactly (so the average's signature settles), and
/// a first window arrives outright.
#[test]
fn the_glide_lands_exactly() {
    assert_eq!(stat_window_glide(None, DEEP, 0.016), DEEP);
    let from = (0.0, 1.0);
    let one = stat_window_glide(Some(from), DEEP, 0.016);
    assert!(
        one.0 > 0.0 && one.0 < DEEP.0 && one.1 < 1.0 && one.1 > DEEP.1,
        "{one:?}"
    );
    let mut shown = Some(from);
    for _ in 0..200 {
        shown = Some(stat_window_glide(shown, DEEP, 0.016));
    }
    assert_eq!(shown, Some(DEEP));
    // A frame without a time step does not move it, and a slow one moves it no more than 0.1 s.
    assert_eq!(stat_window_glide(Some(from), DEEP, 0.0), from);
    assert_eq!(
        stat_window_glide(Some(from), DEEP, 5.0),
        stat_window_glide(Some(from), DEEP, 0.1)
    );
}

/// The offline fit takes the escaped pixels' exact quantiles: the median the center, the 1st to
/// 99th percentiles the width. Interior pixels and values that are not finite are left out, and a
/// lane not asked for, or with too few pixels, has none.
#[test]
fn the_offline_fit_is_the_escaped_pixels_quantiles() {
    let n = 1000;
    let mut pixels = vec![0.0f32; 4 * n];
    let mut aux = vec![0.0f32; 4 * n];
    for i in 0..n {
        // Every tenth pixel inside, its stripe value far off; one escaped pixel with no value.
        pixels[4 * i] = if i % 10 == 0 { -1.0 } else { 100.0 + i as f32 };
        aux[4 * i] = if i % 10 == 0 {
            0.9
        } else {
            0.40 + 0.2 * i as f32 / n as f32
        };
        aux[4 * i + 1] = 0.3;
    }
    aux[4 * 7] = f32::NAN;
    let fits = stat_fits_of_lanes(&pixels, &aux, [true, false]);
    let fit = fits[0].expect("a stripe fit");
    assert!((fit.center - 0.50).abs() < 0.002, "{fit:?}");
    assert!((fit.width - 0.98 * 0.2).abs() < 0.004, "{fit:?}");
    assert_eq!(fits[1], None);
    // Too few escaped pixels: none.
    let few = stat_fits_of_lanes(&pixels[..4 * 60], &aux[..4 * 60], [true, true]);
    assert_eq!(few, [None, None]);
}

/// The pre-pass is a quarter of each side of a large frame, never under 64 on the shorter side,
/// and a small frame's own size.
#[test]
fn the_pre_pass_size() {
    assert_eq!(pre_pass_size(3840, 2160), [960, 540]);
    assert_eq!(pre_pass_size(480, 270), [120, 67]);
    assert_eq!(pre_pass_size(1280, 100), [1280, 100]);
    assert_eq!(pre_pass_size(200, 100), [200, 100]);
    assert_eq!(pre_pass_size(48, 32), [48, 32]);
}
