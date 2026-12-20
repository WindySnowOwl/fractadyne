//! Views of the reference corpus (`validation/corpus/locations`) that the harnesses use, read from
//! their files as they are built in. ⛔Never typed in: a coordinate copied by hand for
//! `trap-fit-view` had digits wrong where nothing would have shown it (2026-11-30).

/// `04-seahorse-1e12.fdn` (at 3.9e12x).
pub(crate) const SEAHORSE_4E12: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation/corpus/locations/04-seahorse-1e12.fdn"));
/// `08-deep-6.6e43.fdn` (at 8.9e43x).
pub(crate) const DEEP_9E43: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation/corpus/locations/08-deep-6.6e43.fdn"));
/// `35-field-dive-1p47e77.fdn`.
pub(crate) const DIVE_1E77: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation/corpus/locations/35-field-dive-1p47e77.fdn"));
/// `09-deep-6.1e500.fdn` (at 8.12e500x).
pub(crate) const DEEP_8E500: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation/corpus/locations/09-deep-6.1e500.fdn"));

// The deep coordinates the harnesses type as text, once each (hygiene stage 5, HRN-12 and ADV-03:
// they were typed in 24 places, the seahorse in three spellings). ⚠The two seahorse spellings
// agree to `…5061147` and then read `707` and `74`: one point to about 1e32x, two points past it.
// Which is canonical is a decision on its own; until it is taken each use keeps the spelling it
// had, so no check's view moves. The 34-digit `…611477` at one site stays where it is.
/// Corpus location 07 (`validation/corpus/locations/07-*.fdn`), as the self-test's groups type it.
pub(crate) const CORPUS_07_RE: &str = "-1.178853950372678747911373866849720956148855";
pub(crate) const CORPUS_07_IM: &str = "0.1853420232408490265512092752061929308714979";
/// The seahorse valley's center, the 37-digit spelling (16 uses) and the 36-digit one (10 uses).
pub(crate) const SEAHORSE_RE_37: &str = "-0.7436438870371587047521915061147707";
pub(crate) const SEAHORSE_RE_36: &str = "-0.743643887037158704752191506114774";
pub(crate) const SEAHORSE_IM: &str = "0.131825904205311970493132056385139";

/// Where a corpus view is: a Mandelbrot view's center, the base-2 logarithm of its magnification, and
/// its iterations.
pub(crate) struct CorpusView {
    pub(crate) re: fractadyne_core::BigFloat,
    pub(crate) im: fractadyne_core::BigFloat,
    pub(crate) log2mag: f64,
    pub(crate) iters: u32,
}

/// The text of the field `key` of `fdn`, a corpus view. Panics if it has none: these are built in.
pub(crate) fn corpus_field<'a>(fdn: &'a str, key: &str) -> &'a str {
    let line = fdn.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key));
    line.map(|(_, v)| v.trim()).unwrap_or_else(|| panic!("a corpus view with no {key}"))
}

/// Reads `fdn`, the text of a corpus view. Panics on one that does not hold a Mandelbrot view: these
/// are built in.
pub(crate) fn corpus_view(fdn: &str) -> CorpusView {
    let field = |key: &str| corpus_field(fdn, key);
    assert_eq!((field("fractal"), field("julia")), ("Mandelbrot", "0"), "a corpus view of something else");
    let at = |key: &str| {
        let text = field(key);
        // Over four bits a digit, so that all of them count.
        fractadyne_core::parse_bf_prec(text, 64 + 4 * text.len()).expect("a corpus view's coordinate")
    };
    // The zoom can be past f64, so its exponent is read apart.
    let (mantissa, exponent) = field("zoom").split_once('e').expect("a corpus view's zoom");
    let number = |t: &str| t.parse::<f64>().expect("a corpus view's zoom");
    CorpusView {
        re: at("center_re"),
        im: at("center_im"),
        log2mag: number(mantissa).log2() + number(exponent) * std::f64::consts::LOG2_10,
        iters: field("max_iter").parse().expect("a corpus view's iterations"),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/harness/corpus_view/tests.rs"]
mod tests;
