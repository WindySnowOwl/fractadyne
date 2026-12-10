use super::*;

/// The line carries the view's center as the view itself writes it (`to_decimal_string`, as a
/// `.fdn` does), with more significant digits than its depth needs to place a pixel, at a depth
/// where a double would lose it; the zoom and the reference come with it.
#[test]
fn the_line_carries_the_view() {
    let at = |s: &str| fractadyne_core::parse_bf_prec(s, 200).expect("a coordinate");
    let mut vp = fractadyne_core::Viewport::new(1280.0, 800.0);
    let (re, im) = (
        "0.36858999078176656132208829224685866063119",
        "0.11923147137764256777507885906235695407359",
    );
    vp.set_center_mag(at(re), at(im), 1.0e32);
    let ref_pt = [
        at("0.36858999078176656132208829224685866063"),
        at("0.11923147137764256777507885906235695407"),
    ];
    let line = autodive_ref_line(22905, 448.8, &vp, Some(&ref_pt), 357);
    let field = |name: &str| -> String {
        let start = line
            .find(name)
            .unwrap_or_else(|| panic!("{name} in {line}"))
            + name.len();
        line[start..].split([' ', ';']).next().unwrap().to_string()
    };
    let significant = |s: &str| {
        s.split(['e', 'E'])
            .next()
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_digit)
            .count()
    };
    for (name, c) in [("center_re=", &vp.center_x), ("center_im=", &vp.center_y)] {
        let text = field(name);
        assert_eq!(text, fractadyne_core::to_decimal_string(c), "{line}");
        // 32 decades of depth and a 1280-pixel view: 36 digits place a pixel; ask for 40.
        assert!(
            significant(&text) >= 40,
            "{name} {} digits: {line}",
            significant(&text)
        );
    }
    let z: f64 = field("zoom_log2=").parse().unwrap();
    assert!((z - 1.0e32f64.log2()).abs() < 1.0e-3, "{line}");
    assert!(
        line.contains("frame 22905 (448.8 s)") && line.contains("len=357 at "),
        "{line}"
    );
    // No reference recorded yet: said so.
    assert!(autodive_ref_line(1, 0.0, &vp, None, 10).ends_with("len=10 at (none recorded)"));
}
