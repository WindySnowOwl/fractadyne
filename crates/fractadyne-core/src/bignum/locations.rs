//! The location files other programs write, read: Kalle's Fraktaler's `.kfr` (`KfrView`, `parse_kfr`) and Imagina's text and binary forms, with the iteration cap a location may ask for.

use super::*;

/// A location parsed from a Kalles Fraktaler `.kfr` file: full-precision center, zoom
/// (magnification), and optional iteration count.
pub struct KfrView {
    pub cx: BigFloat,
    pub cy: BigFloat,
    /// The magnification as an `f64`, SATURATING at 1e300 past its range: for display and older
    /// callers. ⛔Not for placing the view — [`KfrView::zoom_log2`] is.
    pub zoom: f64,
    /// `log2` of the magnification, from the file's own digits and exponent, so a location deeper
    /// than f64's ~1e308 lands at its depth. ⛔Review 2026-11-16 (finding 5): the importers used
    /// `zoom`, so a `Zoom: 1E1000` location opened at 1e300×, and an Imagina one past 1e308 did not
    /// import at all.
    pub zoom_log2: f64,
    pub iterations: Option<u32>,
    /// The view's rotation, degrees (`.kfr` `RotateAngle`), wrapped into (−180, 180]; 0 without
    /// one. ⚠Taken in Fractadyne's sense, positive turning the picture counterclockwise: Kalles
    /// Fraktaler's own sense is not yet checked (design/view-rotation.md), and
    /// `kfr_rotate_angle_is_taken_counterclockwise` names the assumption.
    pub rotate_deg: f64,
}

/// `log2` of a positive number written as text (`800`, `1.6E1012`, `2e-30000`), from its full
/// exponent: past `f64`'s range the value keeps its magnitude instead of saturating to `inf` or
/// `0`. `None` for text that is not a finite positive number.
pub fn log2_of_positive_text(s: &str) -> Option<f64> {
    let v = parse_bf(s.trim())?;
    if v.is_zero() || v.is_nan() || v.is_inf() || matches!(v.sign(), Some(Sign::Neg)) {
        return None;
    }
    let l = log2_abs(&v);
    l.is_finite().then_some(l)
}

/// Parse a positive, finite zoom from a `.kfr` `Zoom:` value; an over-range value (e.g.
/// `1E1000`) is clamped rather than rejected.
fn parse_kfr_zoom(s: &str) -> Option<f64> {
    let z: f64 = s.trim().parse().ok()?;
    if z.is_nan() || z <= 0.0 {
        return None;
    }
    Some(z.min(1.0e300)) // inf.min ⇒ clamp; matches the viewport's f64 upp range
}

/// The most iterations a location file (`.kfr`, Imagina text) may ask for: the app's own ceiling
/// (`MAX_ITER_LIMIT` in the app's tunables.rs, asserted at compile time to be no higher), so an
/// imported location keeps any count the app could set by hand. ⛔It was 1,000,000 against the
/// app's 10,000,000, and the `.kfr` importer then cut that to 50,000: a deep location lost its
/// iterations on the way in.
pub const LOCATION_MAX_ITERATIONS: u32 = 10_000_000;

/// Parse a **Kalles Fraktaler `.kfr`** location (a simple `Key: value` text format) into a
/// [`KfrView`]. **Hardened for untrusted input:** total size and line/value lengths are
/// bounded, only the `Re`/`Im`/`Zoom`/`Iterations` keys are read (everything else ignored —
/// no formulas, paths, or code), the center is validated through [`parse_bf`] (rejecting
/// non-finite), and zoom/iterations are clamped. Returns `None` unless a valid Re, Im, and
/// Zoom are present.
pub fn parse_kfr(text: &str) -> Option<KfrView> {
    // ⭐⭐**Line endings and clipboard damage, before anything else.** These files arrive by
    // download and by paste — a `.map` from a 2003 archive can carry lone-CR endings, which
    // `str::lines()` does not split on, so the whole file reads as ONE line and parses as
    // nothing. A palette pasted out of a forum post arrives with smart quotes and en dashes.
    // `clean` normalizes CR / CRLF / LF and repairs both, so everything below can assume `\n`.
    let cleaned = fractadyne_text::clean(text);
    let text = cleaned.text.as_str();
    if text.len() > 4_000_000 {
        return None; // refuse absurdly large inputs
    }
    let (mut re, mut im, mut zoom, mut iters) = (None, None, None, None);
    let mut rotate_deg = 0.0;
    for line in text.lines().take(20_000) {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let (key, val) = (key.trim(), val.trim());
        if val.len() > 100_000 {
            continue; // bounded value length (deep coords are long, but not unbounded)
        }
        if key.eq_ignore_ascii_case("Re") {
            re = Some(val);
        } else if key.eq_ignore_ascii_case("Im") {
            im = Some(val);
        } else if key.eq_ignore_ascii_case("Zoom") {
            // The f64 for `zoom`, and the depth from the digits themselves for `zoom_log2`.
            zoom = parse_kfr_zoom(val).map(|z| (z, log2_of_positive_text(val).unwrap_or(z.log2())));
        } else if key.eq_ignore_ascii_case("Iterations") {
            iters = val.parse::<u64>().ok().map(|v| v.min(u64::from(LOCATION_MAX_ITERATIONS)) as u32);
        } else if key.eq_ignore_ascii_case("RotateAngle") {
            // Degrees; a value that does not read leaves the view unturned.
            rotate_deg = val.parse::<f64>().ok().map_or(0.0, crate::wrap_rotation);
        }
        // every other key is ignored by design
    }
    let (zoom, zoom_log2) = zoom?;
    Some(KfrView {
        cx: parse_bf(re?)?,
        cy: parse_bf(im?)?,
        zoom,
        zoom_log2,
        iterations: iters,
        rotate_deg,
    })
}

/// Parse an **Imagina TEXT location** (`FileType::ImaginaText` in Imagina's `File.cpp`) into a
/// [`KfrView`], so Imagina locations can be imported the same way `.kfr` ones are.
///
/// Format, from Imagina's own writer: an indented hierarchy of `Key: value`, with a `Location`
/// block carrying `Size`, `Re`, `Im` and `Iterations`, plus a top-level `Formula`. Keys are matched
/// on their LAST path component so both the flat (`Location.Re:`) and indented (`Location:` then
/// `Re:`) spellings work — the writer emits the nested form, but hand-edited and tool-generated
/// files in the wild use the dotted one.
///
/// ⚠**`Size` is a HALF-HEIGHT, so magnification = 2/Size.** Imagina's binary header calls the same
/// quantity `HalfH`, and our magnification is `REFERENCE_HEIGHT (4) / view_height`, so
/// `4 / (2·Size)`. That is the one inferred quantity here — the field's semantics are not stated in
/// the text format itself — and it is pinned by a test below precisely so a correction is a
/// one-constant change rather than an archaeology exercise.
///
/// The **binary** `.im` format is deliberately NOT handled: its payload needs `HRReal`'s layout and
/// GMP `mpf` raw streams, neither of which is documented in the source we can read, and guessing at
/// a binary layout produces an importer that looks like it works. Callers should refuse it by its
/// magic (`0x000A0D56504D49FF`, i.e. the bytes `FF 49 4D 50 56 0D 0A 00`) with a clear message.
///
/// Hardened exactly as [`parse_kfr`] is: bounded size and value lengths, an allow-list of keys
/// (no formulas-as-code, no paths), the center validated through [`parse_bf`], and clamped
/// zoom/iterations. Returns `None` unless a valid `Re`, `Im` and `Size` are present.
pub fn parse_imagina_text(text: &str) -> Option<KfrView> {
    // ⭐⭐**Line endings and clipboard damage, before anything else.** These files arrive by
    // download and by paste — a `.map` from a 2003 archive can carry lone-CR endings, which
    // `str::lines()` does not split on, so the whole file reads as ONE line and parses as
    // nothing. A palette pasted out of a forum post arrives with smart quotes and en dashes.
    // `clean` normalizes CR / CRLF / LF and repairs both, so everything below can assume `\n`.
    let cleaned = fractadyne_text::clean(text);
    let text = cleaned.text.as_str();
    if text.len() > 4_000_000 {
        return None;
    }
    let (mut re, mut im, mut size, mut iters) = (None, None, None, None);
    for line in text.lines().take(20_000) {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let (key, val) = (key.trim(), val.trim());
        if val.len() > 100_000 || val.is_empty() {
            continue;
        }
        // Match the last dotted component so `Location.Re` and a nested `Re` both land.
        let leaf = key.rsplit('.').next().unwrap_or(key).trim();
        if leaf.eq_ignore_ascii_case("Re") {
            re = Some(val);
        } else if leaf.eq_ignore_ascii_case("Im") {
            im = Some(val);
        } else if leaf.eq_ignore_ascii_case("Size") {
            // HRReal prints as a plain decimal or with an exponent. ⛔Read as its log2 from the text
            // (review 2026-11-16, finding 5): parsed as an f64, a Size past its range (`1e-1000`)
            // read as 0 and the location did not import at all — the "out of our viewport's reach"
            // this assumed is not true, the viewport goes far deeper.
            size = log2_of_positive_text(val);
        } else if leaf.eq_ignore_ascii_case("Iterations") {
            iters = val.parse::<u64>().ok().map(|v| v.min(u64::from(LOCATION_MAX_ITERATIONS)) as u32);
        }
        // every other key, `Formula` included, is ignored by design
    }
    // Magnification 2/Size, at least 1 (as before): log2 = 1 - log2(Size).
    let zoom_log2 = (1.0 - size?).max(0.0);
    let zoom = zoom_log2.exp2().min(1.0e300);
    Some(KfrView { cx: parse_bf(re?)?, cy: parse_bf(im?)?, zoom, zoom_log2, iterations: iters, rotate_deg: 0.0 })
}

/// The Imagina BINARY signature, so callers can refuse a `.im` file with a useful message instead
/// of parsing its bytes as text and silently importing nothing.
pub const IMAGINA_BINARY_MAGIC: [u8; 8] = [0xFF, 0x49, 0x4D, 0x50, 0x56, 0x0D, 0x0A, 0x00];

#[cfg(test)]
#[path = "../../tests/unit/bignum/locations/location_format_tests.rs"]
mod location_format_tests;
