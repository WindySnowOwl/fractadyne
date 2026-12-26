//! `held_fit`: a frozen frame keeps its proportions when the panel has changed shape since; and
//! `held_rect`: the pixels it covers, which the live texture is drawn around.

use super::*;

/// The frozen frame's pixel, from its center, that `fs_color` samples at `d` pixels from the center of
/// the panel `now`: the view's units per pixel have not changed, so the app's scale is the ratio of the
/// heights, and `off` is the view's center from the frame's in pixels.
fn sampled(now: [u32; 2], then: [u32; 2], d: [f64; 2], off: [f64; 2]) -> [f64; 2] {
    let fit = [f64::from(held_fit(now, then)), 1.0];
    let scale = f64::from(now[1]) / f64::from(then[1]);
    std::array::from_fn(|i| {
        let (n, t) = (f64::from(now[i]), f64::from(then[i]));
        // As the color pass has them: the offset in the view's spans, scaled and fitted.
        let uv_off = off[i] / n * scale * fit[i];
        ((d[i] / n) * fit[i] * scale + uv_off) * t
    })
}

#[test]
fn a_frozen_frame_keeps_its_proportions_in_a_window_of_another_shape() {
    // The test window made wider, the maintainer's made full screen and back, and a panel closed.
    for (now, then) in [
        ([1528, 977], [678, 875]),
        ([4583, 2060], [1455, 1102]),
        ([1455, 1102], [4583, 2060]),
        ([1900, 1000], [1500, 1000]),
    ] {
        for (d, off) in [([0.0, 0.0], [0.0, 0.0]), ([300.0, -200.0], [0.0, 0.0]), ([-120.0, 90.0], [55.0, -31.0])] {
            let at = sampled(now, then, d, off);
            for i in 0..2 {
                assert!((at[i] - d[i] - off[i]).abs() < 1.0e-3, "{now:?} from {then:?} at {d:?}, {off:?}: {at:?}");
            }
        }
    }
}

#[test]
fn the_rect_is_the_pixels_the_color_pass_samples_the_frozen_frame_at() {
    // Against `fs_color`'s own test, pixel by pixel along both axes: larger windows, one made narrower,
    // a view zoomed out, one zoomed in and dragged, one dragged clean off.
    let same = [1000, 700];
    for (now, then, scale, off) in [
        ([1528, 977], [678, 875], None, [0.0, 0.0]),
        ([700, 900], [1400, 800], None, [0.0, 0.0]),
        (same, same, Some(1.37), [0.0, 0.0]),
        (same, same, Some(0.8), [0.31, -0.2]),
        (same, same, Some(1.0), [1.2, 0.0]),
        (same, same, Some(1.0), [0.0, 0.0]),
    ] {
        let scale: f32 = scale.unwrap_or(now[1] as f32 / then[1] as f32);
        let fit = held_fit(now, then);
        let place = [off[0], off[1], scale * fit, scale];
        let vp = [37, 52, now[0] as i32, now[1] as i32];
        let got = held_rect(place, vp, vp);
        for i in 0..2 {
            // A pixel whose center lies on the frame's very edge (the zoomed-in case has one) is left
            // out: a rounding of the shader's could fill it with the average color.
            let edge = 0.01 * place[i + 2] / now[i] as f32;
            let covered: Vec<u32> = (0..now[i])
                .filter(|&p| {
                    let uv = (p as f32 + 0.5) / now[i] as f32;
                    let suv = (uv - 0.5) * place[i + 2] + 0.5 - place[i];
                    (edge..=1.0 - edge).contains(&suv)
                })
                .collect();
            let want = covered.first().map_or(0, |f| covered.last().unwrap() + 1 - f);
            assert_eq!(got[i + 2], want, "{now:?} from {then:?}, axis {i}: {got:?}");
            if want > 0 {
                assert_eq!(got[i], vp[i] as u32 + covered[0], "{now:?} from {then:?}, axis {i}: {got:?}");
            }
        }
    }
    // Kept inside what egui lets this panel draw on.
    assert_eq!(held_rect([0.0, 0.0, 1.0, 1.0], [-20, 10, 500, 400], [0, 50, 300, 200]), [0, 50, 300, 200]);
    assert_eq!(held_rect([0.0, 0.0, 2.0, 2.0], [0, 0, 400, 400], [0, 0, 150, 400]), [100, 100, 50, 200]);
}

#[test]
fn a_panel_of_the_same_shape_changes_nothing() {
    assert_eq!(held_fit([1455, 1102], [1455, 1102]), 1.0);
    assert_eq!(held_fit([3000, 2000], [1500, 1000]), 1.0);
    // Not known (an export, a frame before the first): as it was.
    for p in [[0, 0], [1455, 0], [0, 1102]] {
        assert_eq!((held_fit(p, [1455, 1102]), held_fit([1455, 1102], p)), (1.0, 1.0), "{p:?}");
    }
}
