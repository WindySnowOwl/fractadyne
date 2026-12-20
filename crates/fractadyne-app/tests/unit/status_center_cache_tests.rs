//! The status bar's center text (code hygiene round, stage 2: ADV-01). Both coordinates were
//! converted to full decimal every frame, every mantissa digit of them (about 320 at 1e300x,
//! 60,000 at the deepest shipped view), to show 15 to 25. The cache builds the text again only when
//! the center, the digit budget (`fmt_coord_deep`'s, from the zoom) or the language changes.

use super::{center_readout, StatusCenterCache};
use fractadyne_core::BigFloat;

#[test]
fn the_center_text_is_built_again_only_when_the_center_or_the_digits_change() {
    let x = BigFloat::from_f64(-0.08351966078548609, 4096);
    let y = BigFloat::from_f64(0.6563392665142136, 4096);
    let mut c = StatusCenterCache::default();
    assert_eq!(c.text(&x, &y, 10.0), center_readout(&x, &y, 10.0));
    assert_eq!(c.computed, 1);
    c.text(&x, &y, 10.0);
    assert_eq!(c.computed, 1, "the next frame, nothing moved: the text as it was");
    // A zoom within the same digit budget (ceil(log10 zoom) + 6 digits asked for).
    assert_eq!(c.text(&x, &y, 10.4), center_readout(&x, &y, 10.4));
    assert_eq!(c.computed, 1);
    // Deeper by digits: the text grows, so it is built again.
    assert_eq!(c.text(&x, &y, 40.0), center_readout(&x, &y, 40.0));
    assert_eq!(c.computed, 2);
    // The center moved.
    let x2 = BigFloat::from_f64(-0.0835196607854, 4096);
    assert_eq!(c.text(&x2, &y, 40.0), center_readout(&x2, &y, 40.0));
    assert_eq!(c.computed, 3);
    assert_eq!(c.text(&x2, &y, 40.0), center_readout(&x2, &y, 40.0));
    assert_eq!(c.computed, 3);
}
