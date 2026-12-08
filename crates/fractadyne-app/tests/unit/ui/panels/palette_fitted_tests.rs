use super::palette_fitted;
use crate::ColorMethod;

/// The whole table: each method under the four settings of (normalize, always fit range). Measured
/// live 2026-11-29 (Scale on Linear against Square): no pixel changed in Smooth with both off, in
/// Orbit trap with the first alone, or in the other five with both on; the picture changed in Smooth
/// and Orbit trap with both on, and in Smooth with the second alone. The orbit's shape (F3) is
/// fitted whatever the two say.
#[test]
fn only_smooth_the_orbit_trap_and_the_orbit_shape_are_fitted() {
    for method in ColorMethod::ALL {
        let got = [(false, false), (true, false), (false, true), (true, true)].map(|(n, f)| palette_fitted(method, n, f));
        let want = match method {
            ColorMethod::Smooth => [false, true, true, true],
            ColorMethod::OrbitTrap => [false, false, true, true],
            ColorMethod::OrbitShape => [true; 4],
            _ => [false; 4],
        };
        assert_eq!(got, want, "{method:?}");
    }
}
