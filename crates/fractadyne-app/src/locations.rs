//! Locations and points of interest, the location-text verdict, and the go-to dialog's value types.

use super::*;

/// Curated famous Mandelbrot locations: (name, center_x, center_y, magnification).
/// Coordinates are full-precision strings so deep entries land exactly.
pub(crate) const FAMOUS: &[(&str, &str, &str, f64)] = &[
    ("Seahorse Valley", "-0.74364388703", "0.13182590421", 2.667e3),
    ("Elephant Valley", "0.2925755", "-0.0149977", 2.0e3),
    ("Triple Spiral", "-0.088643135", "0.654461185", 1.6e3),
    ("Double Spiral", "-0.7470837", "0.1080358", 4.0e3),
    ("Spiral Galaxy", "-0.7269", "0.1889", 2.667e3),
    ("Mini Mandelbrot", "-1.7687788", "0.0017388", 8.0e3),
    ("Deep Seahorse", "-0.743643887037151", "0.131825904205330", 1.333e7),
    // A genuine deep dive: the period-998 minibrot at the bottom of Seahorse Valley, framed at
    // its own atom size (~1.6e15×, ATOM_FILL of the height). The last entry above stops at 1.3e7×
    // — a depth any renderer reaches — so this is the one famous-locations jump that actually
    // exercises the perturbation engine. Coordinates are the Newton-refined nucleus (the deep
    // test battery's NX/NY, carried to full precision); the `curated-poi` self-test re-solves it
    // to period 998 on every run, so a typo here fails the gate rather than landing on blank space.
    (
        "Seahorse minibrot ·998",
        "-0.7436438870371588707780645434936425750476099623212550602141",
        "0.1318259042053122928210973548747672652629885996790429749374",
        1.597e15,
    ),
];

/// The one deep [`FAMOUS`] entry that carries a claimed period, so the `curated-poi` self-test can
/// re-derive it: `(famous_index, seed_log2_mag, period)`. Split out (rather than widening the whole
/// `FAMOUS` tuple with a mostly-unused period column) because only minibrot nuclei have a period —
/// the valleys and spirals above are regions, not atoms.
pub(crate) const FAMOUS_DEEP_NUCLEI: &[(usize, f64, u32)] = &[(7, 50.5, 998)];

/// Curated well-known Misiurewicz points of interest: (name, center_re, center_im, magnification).
/// Every center is an exact pre-periodic point (verified by Newton solve); the name carries its
/// `(preperiod, period)`. Selecting one jumps there — and the parameterized finder re-derives any
/// such point near the current view to arbitrary precision. Mandelbrot only.
pub(crate) const MISIUREWICZ_POI: &[(&str, &str, &str, f64)] = &[
    ("Antenna tip — Misiurewicz (2,1)", "-2.0", "0.0", 8.0),
    ("Upper boundary c=i — Misiurewicz (2,2)", "0.0", "1.0", 8.0),
    (
        "Three-spar — Misiurewicz (4,1)",
        "-0.101096363845622161025785445739",
        "0.95628651080914150077109605773",
        1.0e5,
    ),
    (
        "Elephant spiral — Misiurewicz (7,1)",
        "0.424512719050039642442472214172",
        "0.207530228166745302506073482244",
        1.0e4,
    ),
    (
        "North antenna — Misiurewicz (4,3)",
        "-0.173006716092090164776138289468",
        "1.06275228084924256023519761268",
        1.0e4,
    ),
];

/// Curated points given as EXACT coordinate expressions rather than decimals — the showcase for
/// coordinate-expression preservation: `(name, center_re_expr, center_im_expr, magnification)`.
///
/// These are the ROOTS OF THE MAIN-CARDIOID BULBS. The cardioid boundary is `c(θ) = e^{iθ}/2 −
/// e^{2iθ}/4`, and the period-`q` bulb attached at internal angle `p/q` has its root at `θ = 2π·p/q`
/// (`tau` = 2π in the evaluator), so:
///   `center_re = cos(θ)/2 − cos(2θ)/4`,  `center_im = sin(θ)/2 − sin(2θ)/4`.
/// For `q ≥ 3` those are transcendental (a cosine of a rational multiple of 2π), so a fixed decimal
/// would truncate — the expression is re-derived at the view's precision instead, staying exactly on
/// the root at any depth. The two rational cases (`θ = 0` cusp → ¼, `θ = π` period-2 → −¾) are
/// written as the plain fractions they are. Mandelbrot only; jumped to via [`goto_expression`], which
/// preserves the expression (unlike [`goto_location`], whose entries are fixed decimals).
pub(crate) const EXPRESSION_POI: &[(&str, &str, &str, f64)] = &[
    ("Cardioid cusp (c = 1/4)", "1/4", "0", 20.0),
    ("Period-2 root (c = -3/4)", "-3/4", "0", 20.0),
    (
        "Period-3 bulb root",
        "cos(tau/3)/2 - cos(2*tau/3)/4",
        "sin(tau/3)/2 - sin(2*tau/3)/4",
        50.0,
    ),
    (
        "Period-4 bulb root",
        "cos(tau/4)/2 - cos(2*tau/4)/4",
        "sin(tau/4)/2 - sin(2*tau/4)/4",
        120.0,
    ),
    (
        "Period-5 bulb root (1/5)",
        "cos(tau/5)/2 - cos(2*tau/5)/4",
        "sin(tau/5)/2 - sin(2*tau/5)/4",
        300.0,
    ),
    (
        "Period-5 bulb root (2/5)",
        "cos(2*tau/5)/2 - cos(4*tau/5)/4",
        "sin(2*tau/5)/2 - sin(4*tau/5)/4",
        300.0,
    ),
    (
        "Period-7 bulb root (1/7)",
        "cos(tau/7)/2 - cos(2*tau/7)/4",
        "sin(tau/7)/2 - sin(2*tau/7)/4",
        1000.0,
    ),
];

/// How deep a feature solve will go, in octaves. Not an arithmetic limit any more — the solver
/// works in log magnification — but a sanity bound: its working precision grows with the ask, so
/// a mistyped 1e1000000× would grind for hours producing a point no renderer could use. 200,000
/// octaves is ~1e60000×, past anything this app has rendered.
pub(crate) const MAX_SOLVE_OCTAVES: f64 = 200_000.0;

/// Pick a detail-rich location: bisect between an interior anchor and a random exterior
/// direction to land ON the set boundary, then choose a magnification in 1e2..1e6. Returns
/// `(center_x, center_y, magnification)`.
///
/// Boundary points are always detail-rich, which is the whole promise of the Random location
/// menu item — so the failure mode is a seed that lands somewhere blank, and that is only
/// findable by rendering several. Taking the seed as an argument (rather than reading the UI
/// clock inside) is what lets the self-test do exactly that, and makes any bad seed it finds
/// reproducible instead of a once-seen screenshot.
pub(crate) fn random_boundary_location(seed: u64) -> (f64, f64, f64) {
    let mut s = (seed ^ 0x9E37_79B9_7F4A_7C15) | 1;
    let mut rnd = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / ((1u64 << 53) as f64)
    };
    let theta = rnd() * std::f64::consts::TAU;
    // Interior anchor (inside the main cardioid) → exterior point along θ.
    let (mut ix, mut iy) = (-0.5_f64, 0.0_f64);
    let (mut ox, mut oy) = (ix + 3.0 * theta.cos(), iy + 3.0 * theta.sin());
    for _ in 0..64 {
        let (mx, my) = ((ix + ox) * 0.5, (iy + oy) * 0.5);
        if mandel_escapes(mx, my, 3000).is_some() {
            ox = mx;
            oy = my;
        } else {
            ix = mx;
            iy = my;
        }
    }
    let mag = 10f64.powf(2.0 + rnd() * 4.0); // 1e2 .. 1e6
    ((ix + ox) * 0.5, (iy + oy) * 0.5, mag)
}

/// Whether untrusted text may be handed to `load_view_metadata` as a location, and why not when
/// it may not. One gate for all three doors — the Share dialog's Apply, File ▸ Open on a `.fdn`,
/// and a dropped file — so a location the app itself wrote can never be accepted by one and
/// refused by another.
///
/// The content test is deliberately loose: our own tag OR a center field, because a location
/// hand-edited down to just the coordinates is still a location. What it excludes is arbitrary
/// text, which `load_view_metadata` would silently accept as "no recognized keys" and apply as a
/// no-op jump, leaving the user staring at an unchanged view with no error.
pub(crate) fn location_text_verdict(t: &str) -> Result<(), String> {
    let t = t.trim();
    if t.is_empty() || t.len() > SHARE_MAX {
        return Err(tr!(app_location_empty));
    }
    if meta_get(t, "app") != "Fractadyne" && meta_get(t, "center_re").is_empty() {
        return Err(tr!(app_location_not_fractadyne));
    }
    Ok(())
}
