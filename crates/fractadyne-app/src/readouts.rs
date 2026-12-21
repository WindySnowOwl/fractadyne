//! Readouts and number, zoom, coordinate and date formatting (status bar, share, exports).

use super::*;

/// The separators `parse_size` splits on. Shared so a caller can ask "was a height SUPPLIED?"
/// without re-listing the characters and drifting from the parser.
pub(crate) fn size_has_separator(s: &str) -> bool {
    s.contains(['x', 'X', '×'])
}

/// Parse a `--size` value as either a bare width (`1920`) or `WIDTHxHEIGHT` (`5120x2160`,
/// case-insensitive `x`/`X`/`×`). Returns `(width, height)` where each is `Some` when present and
/// parseable. This lets callers accept both forms; a bare width leaves the height to `--height` or
/// an aspect-ratio default.
pub(crate) fn parse_size(s: &str) -> (Option<u32>, Option<u32>) {
    let sep = |c: char| c == 'x' || c == 'X' || c == '×';
    match s.split_once(sep) {
        Some((w, h)) => (w.trim().parse().ok(), h.trim().parse().ok()),
        None => (s.trim().parse().ok(), None),
    }
}

/// Group a number string with commas every 3 digits of its INTEGER part (handles a leading `-`):
/// `257280` → `257,280`, `92151.25` → `92,151.25`. Digits after a `.` are left alone — grouping
/// those is the coordinate readouts' job, in 5s with spaces (`fmt_coord`).
pub(crate) fn commas(s: &str) -> String {
    let neg = s.starts_with('-');
    let body = s.trim_start_matches('-');
    let (digits, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3 + 1);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

/// A count as the Controls panel shows it: rounded, comma-grouped (`10,000,000`). For a slider's
/// value box; [`parse_grouped_number`] is the matching reader.
pub(crate) fn grouped_count(n: f64) -> String {
    commas(&format!("{n:.0}"))
}

/// Read a number typed into a comma-grouped value box. Commas, spaces, underscores and a unit
/// suffix (`1,024 it`) are ignored, so the value box accepts back exactly what it displays — and
/// `1e6` still means a million, as it did before the box was grouped.
///
/// ⚠Without this, grouping the DISPLAY would break EDITING: egui's default parser is
/// `str::parse::<f64>`, which rejects `250,000`, so clicking into the box and pressing Enter on
/// the value it just showed would silently keep the old value.
pub(crate) fn parse_grouped_number(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
        .collect();
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
#[path = "../tests/unit/readouts/number_grouping_tests.rs"]
mod number_grouping_tests;

/// Space-group the fractional digits of a scientific-notation string's mantissa (in 5s),
/// matching the coordinate readout: `3.38050027227e15` → `3.38050 02722 7e15`. The exponent
/// is left intact. For display only — `parse_zoom_to_log2` strips spaces, so it round-trips.
pub(crate) fn group_sci_mantissa(s: &str) -> String {
    let (mant, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (s, None),
    };
    let grouped = match mant.split_once('.') {
        Some((int_part, frac)) => {
            let mut g = String::with_capacity(frac.len() + frac.len() / 5);
            for (i, c) in frac.chars().enumerate() {
                if i > 0 && i % 5 == 0 {
                    g.push(' ');
                }
                g.push(c);
            }
            format!("{int_part}.{g}")
        }
        None => mant.to_string(),
    };
    match exp {
        Some(e) => format!("{grouped}e{e}"),
        None => grouped,
    }
}

/// Magnification with comma-grouped integer part + 2 decimals, e.g. `1,805,359.12`.
pub(crate) fn fmt_zoom(mag: f64) -> String {
    if mag > 1.0e12 {
        // Deep zoom: scientific notation, 12 significant digits (a 30-digit integer is
        // unreadable). `{:.11e}` → e.g. `3.38050027227e15`, with the mantissa space-grouped.
        group_sci_mantissa(&format!("{mag:.11e}"))
    } else if mag >= 1000.0 {
        // Large integer magnification: comma-grouped, no decimals (the `.00` is clutter).
        commas(&format!("{mag:.0}"))
    } else {
        // Small zoom: up to 2 decimals, trailing zeros trimmed (e.g. `1.5`, `256`, `2.37`).
        let s = format!("{mag:.2}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        s.to_string()
    }
}

/// A count carried as `log2`, written the way a person would say it: `23`, `1,400`, `3.7e12`.
///
/// ⚠**Not [`fmt_zoom_field`]**, which is for magnifications and renders 23 as `2.3184272282471518e1`
/// — technically right and unreadable. Reported for the "view-widths away" message (user,
/// 2026-08-31), where the number is usually small.
pub(crate) fn fmt_log2_count(log2n: f64) -> String {
    if log2n > 40.0 {
        // Past ~1e12 a plain integer is unreadable, and past 2^1024 it is not representable.
        let log10 = log2n * std::f64::consts::LOG10_2;
        let e = log10.floor();
        format!("{:.1}e{}", 10f64.powf(log10 - e), e as i64)
    } else {
        let n = 2f64.powf(log2n.max(0.0));
        if n >= 1000.0 { commas(&format!("{n:.0}")) } else { format!("{n:.0}") }
    }
}

#[cfg(test)]
#[path = "../tests/unit/readouts/log2_count_tests.rs"]
mod log2_count_tests;

/// Playback-speed label for the transport button: `0.5`, `1`, `2`, `4` — no trailing `.0`, since
/// the button is a readout as much as a control and "1.0x" reads like a measurement.
pub(crate) fn fmt_speed(speed: f64) -> String {
    if (speed - speed.round()).abs() < 1.0e-6 {
        format!("{}", speed.round() as i64)
    } else {
        format!("{speed}")
    }
}

/// Character slot the status bar reserves for one `fmt_zoom_log2` value.
///
/// ⭐⭐**A STATUS-BAR FIELD THAT CHANGES WIDTH IS A REFLOW BUG WAITING FOR ITS WINDOW SIZE.** One
/// glyph more on a window where the bar just fits wraps it to two lines; that resizes the central
/// panel; `central.rs`'s resize-detector reads any panel resize as an INTERACTION, bumps the view
/// generation, tears down the settle grid and re-renders — whose counters then change the width
/// again. The beta.70/71 saga fixed that loop for the limit LABEL; the numeric fields were left
/// unreserved and reproduced it in the field on 2026-08-25 (`iter 1,395,703` wrapping a deep dual
/// view's bar while the pane sat black).
///
/// ⚠Pinned by `zoom_slot_fits_every_magnification`, which sweeps the whole supported range rather
/// than trusting this number: the widest output is not obvious, since the formatter switches
/// between a grouped decimal and a grouped scientific form at 1020 octaves.
pub(crate) fn zoom_slot_width() -> usize {
    21
}

/// The status bar's zoom readout, ASSEMBLED HERE so its width invariant is testable: for a given
/// shape (single/dual) the string must be the same length for EVERY magnification, or the bar
/// wraps when the value changes and the beta.149 reflow loop returns (a panel resize reads as an
/// interaction → re-render → counters move → width changes again — the 2026-08-25 black-pane
/// report). `status_readouts_never_change_width` sweeps the whole supported range against it.
pub(crate) fn zoom_readout(dual: bool, m_log2: f64, j_log2: f64) -> String {
    let zw = zoom_slot_width();
    let word = tr!(status_zoom);
    if dual {
        format!("{word}  M {:>zw$}×   J {:>zw$}×", fmt_zoom_log2(m_log2), fmt_zoom_log2(j_log2))
    } else {
        format!("{word} {:>zw$}×", fmt_zoom_log2(m_log2))
    }
}

/// Character slot for each coordinate of the status bar's center readout ([`center_readout`]): the
/// widest [`fmt_coord_deep`] writes for a one-digit integer part — 25 grouped fractional digits,
/// just before it elides to `head ... tail` (sign, digit, point, 25 digits, 4 group spaces).
pub(crate) fn center_slot_width() -> usize {
    32
}

/// The status bar's center readout — same width contract as [`zoom_readout`]. The digits shown grow
/// with the depth ([`fmt_coord_deep`]: 15 at Home, 25 near 2^63, then `head ... tail`), and the
/// field moving by a group wrapped the bar differently at different depths: the canvas went from
/// 1102 to 1104 px at the 2^24 stop of a stepped Home (1280×800 window, 2026-10-26), the
/// resize-detector read that as interaction, and the stop showed a black frame. ASCII `...`, not
/// `…`: only ASCII is sure to take exactly one monospace cell (see [`status_count`]).
pub(crate) fn center_readout(x: &fractadyne_core::BigFloat, y: &fractadyne_core::BigFloat, log2mag: f64) -> String {
    let w = center_slot_width();
    let coord = |v| fmt_coord_deep(v, log2mag).replace('…', "...");
    format!("{} {:>w$}, {:>w$}", tr!(status_center), coord(x), coord(y))
}

/// [`center_readout`] cached. Both coordinates are converted to decimal in full (every mantissa
/// digit: about 320 at 1e300x, 60,000 at the deepest shipped view) to show 15 to 25 of them, and
/// the bar did that every frame. Built again only when the center, the digit budget the zoom asks
/// for ([`coord_digits_wanted`]) or the language changes (hygiene round stage 2, ADV-01). Still
/// once a frame during a deep glide, where the center moves every frame.
#[derive(Default)]
pub(crate) struct StatusCenterCache {
    key: Option<(fractadyne_core::BigFloat, fractadyne_core::BigFloat, usize, u64)>,
    text: String,
    /// Texts built so far: what the test counts.
    pub(crate) computed: u64,
}

impl StatusCenterCache {
    pub(crate) fn text(&mut self, x: &fractadyne_core::BigFloat, y: &fractadyne_core::BigFloat, log2mag: f64) -> &str {
        let digits = coord_digits_wanted(log2mag);
        let lang = crate::i18n::generation();
        let same = self
            .key
            .as_ref()
            .is_some_and(|(kx, ky, kd, kl)| kx == x && ky == y && *kd == digits && *kl == lang);
        if !same {
            self.text = center_readout(x, y, log2mag);
            self.key = Some((x.clone(), y.clone(), digits, lang));
            self.computed += 1;
        }
        &self.text
    }
}

/// The status bar's iteration readout — same width contract as [`zoom_readout`], and the field
/// the beta.149 report actually wrapped on (`iter 1,395,703` alone on a second line).
pub(crate) fn iter_readout(eff_iter: u32) -> String {
    format!("{} {:>w$}", tr!(status_iter), status_count(eff_iter as u64), w = iter_slot_width())
}

/// Character slot for the status bar's grouped iteration count — `MAX_ITER_LIMIT` is the widest
/// value it can ever show. Same reflow reasoning as [`zoom_slot_width`].
pub(crate) fn iter_slot_width() -> usize {
    status_count(MAX_ITER_LIMIT as u64).chars().count()
}

/// A count in a status-bar slot: grouped as the interface writes numbers (`1,234` / `1.234`),
/// except that a separator outside ASCII (French's narrow no-break space) becomes a space: the
/// slot is reserved in monospace cells, and only ASCII is sure to take exactly one.
pub(crate) fn status_count(n: u64) -> String {
    let sep = crate::i18n::punctuation().group;
    crate::i18n::group_digits(&n.to_string(), if sep.is_ascii() { sep } else { ' ' })
}

/// The status bar's ambient minibrot-period readout. `Some(p)` renders `period p`; `None` renders
/// a reserved-width `—` so the slot is drawn (transparent) even when no period applies — its
/// presence never reflows the bar, the same discipline as every readout above and the diagnostic
/// slot below. The field is pinned to grouped `100,000`, the finder's `max_period` clamp, which is
/// the widest period either solve path can report.
pub(crate) fn period_readout(period: Option<u32>) -> String {
    let w = status_count(100_000).chars().count(); // "100,000" → 7
    let word = tr!(status_period);
    match period {
        Some(p) => format!("{word} {:>w$}", status_count(p as u64)),
        None => format!("{word} {:>w$}", "—"),
    }
}

#[cfg(test)]
#[path = "../tests/unit/readouts/status_bar_slots.rs"]
mod status_bar_slots;

#[cfg(test)]
#[path = "../tests/unit/readouts/status_center_cache_tests.rs"]
mod status_center_cache_tests;

/// Format magnification from `log2(magnification)` — stays correct past `f64`'s 1e308×
/// (where `magnification()` saturates to `∞`), formatting `2^log2mag` via base-10.
pub(crate) fn fmt_zoom_log2(log2mag: f64) -> String {
    if log2mag <= 1020.0 {
        fmt_zoom(2f64.powf(log2mag.max(0.0)))
    } else {
        let log10 = log2mag * std::f64::consts::LOG10_2;
        let e = log10.floor();
        let m = 10f64.powf(log10 - e);
        group_sci_mantissa(&format!("{m:.2}e{e:.0}"))
    }
}

/// The gallery's label for a view's `zoom=` field, e.g. `1.80637 40853 5e111×` or `1.58e1008×`.
///
/// ⛔**The field is TEXT, and past ~1e308 it does not fit a double.** The writer stores it with
/// [`fmt_zoom_field`], which stays valid at any depth (`1.584047e1008`, `7.456789e37000`), but the
/// gallery parsed it with `str::parse::<f64>` — which OVERFLOWS TO INFINITY without an error — and
/// so labeled every render past 1e308 `zoom inf×`. Found on 2026-09-19 composing the published
/// gallery screenshot: four of the eight entries in the renders folder said `inf×`, while the
/// status bar showed the same views correctly. The depth was never lost; only the parse was wrong.
///
/// ⭐A finite value keeps its EXACT previous label (`fmt_zoom` on the double, digit-grouped) — the
/// log path is taken only where the old one produced infinity, so no label that was right changes.
/// Unreadable input gives an empty label, as before.
pub(crate) fn gallery_zoom_label(field: &str) -> String {
    match field.trim().parse::<f64>() {
        Ok(z) if z.is_finite() => format!("{}×", fmt_zoom(z)),
        _ => parse_zoom_to_log2(field)
            .map(|l2| format!("{}×", fmt_zoom_log2(l2)))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
#[path = "../tests/unit/readouts/gallery_zoom_label_tests.rs"]
mod gallery_zoom_label_tests;

/// Magnification as a plain scientific string (no grouping), parseable by
/// [`parse_zoom_to_log2`] and valid past f64 range — used to pre-fill the go-to field and to write
/// the `.fdn` / bookmark `zoom=` field (`magnification()` saturates to `inf` past ~1e308×).
pub(crate) fn fmt_zoom_field(log2mag: f64) -> String {
    if log2mag <= 1020.0 {
        format!("{:e}", 2f64.powf(log2mag.max(0.0)))
    } else {
        let log10 = log2mag * std::f64::consts::LOG10_2;
        let e = log10.floor();
        let m = 10f64.powf(log10 - e);
        format!("{m:.6}e{e:.0}")
    }
}

/// Parse a magnification string (plain or scientific, e.g. `256`, `1.5e400`) into
/// `log2(magnification)`, reading the base-10 exponent directly so values far past f64
/// range still work. Grouping (`,` `_` spaces) is ignored. `None` on garbage / non-positive.
pub(crate) fn parse_zoom_to_log2(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| !matches!(c, ',' | '_' | ' ' | '\t')).collect();
    if t.is_empty() {
        return None;
    }
    let (mant, exp) = match t.split_once(['e', 'E']) {
        Some((m, x)) => (m, x.parse::<f64>().ok()?),
        None => (t.as_str(), 0.0),
    };
    let m: f64 = mant.parse().ok()?;
    if !(m.is_finite() && m > 0.0 && exp.is_finite()) {
        return None;
    }
    Some(m.log2() + exp * std::f64::consts::LOG2_10)
}

/// Coordinate with fractional digits grouped in 5s by spaces, e.g.
/// `-0.64939 71837 00000`.
pub(crate) fn fmt_coord(v: f64) -> String {
    let sign = if v.is_sign_negative() { "-" } else { "+" };
    let s = format!("{:.15}", v.abs());
    match s.split_once('.') {
        Some((int_part, frac)) => {
            let mut g = String::with_capacity(frac.len() + frac.len() / 5);
            for (i, c) in frac.chars().enumerate() {
                if i > 0 && i % 5 == 0 {
                    g.push(' ');
                }
                g.push(c);
            }
            format!("{sign}{int_part}.{g}")
        }
        None => format!("{sign}{s}"),
    }
}

/// Decompose a decimal/scientific number string into positional parts (sign, integer
/// digits, fractional digits) — `astro_float`'s `Display` is scientific (`7.43e-1`,
/// `5.e-1`), so shift the point by the exponent to recover plain `0.743…` form.
fn decimal_parts(s: &str) -> (&'static str, String, String) {
    let (sign, body) = match s.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("+", s.trim_start_matches('+')),
    };
    let (mant, exp) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.trim().parse::<i32>().unwrap_or(0)),
        None => (body, 0),
    };
    let (mant_int, mant_frac) = match mant.split_once('.') {
        Some((i, f)) => (i, f),
        None => (mant, ""),
    };
    let digits: String = format!("{mant_int}{mant_frac}");
    // Digits to the left of the point: the mantissa's integer width, shifted by the exponent.
    let point = mant_int.len() as i32 + exp;
    let n = digits.len() as i32;
    if point <= 0 {
        (sign, "0".to_string(), format!("{}{digits}", "0".repeat((-point) as usize)))
    } else if point >= n {
        (sign, format!("{digits}{}", "0".repeat((point - n) as usize)), String::new())
    } else {
        let p = point as usize;
        (sign, digits[..p].to_string(), digits[p..].to_string())
    }
}

/// Format an arbitrary-precision coordinate for the status bar, showing enough significant
/// fractional digits for the current zoom (an `f64` readout freezes at ~15 digits, so deep
/// pans look static). Past a width threshold the middle is elided — `leading … frontier` —
/// so the deepest, *changing* digits stay on screen, e.g. `-0.74364 38870 … 06114 7740`.
pub(crate) fn fmt_coord_deep(v: &fractadyne_core::BigFloat, log2mag: f64) -> String {
    // Group a digit run in 5s for readability.
    let group = |digits: &str| -> String {
        let mut g = String::with_capacity(digits.len() + digits.len() / 5);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && i % 5 == 0 {
                g.push(' ');
            }
            g.push(c);
        }
        g
    };
    let (sign, int_part, frac) = decimal_parts(&fractadyne_core::to_decimal_string(v));
    if frac.is_empty() {
        return format!("{sign}{int_part}");
    }
    // Significant fractional digits worth showing ≈ decimal octaves of zoom + guard, capped
    // by what's actually stored. Floor of 15 keeps shallow views looking like `fmt_coord`
    // (but never asks for more digits than exist — avoids a min>max clamp on short coords).
    let want = coord_digits_wanted(log2mag);
    let lo = 15.min(frac.len());
    let d = want.clamp(lo, frac.len());
    const HEAD: usize = 10; // leading digits kept
    const TAIL: usize = 10; // frontier digits kept
    if d <= HEAD + TAIL + 5 {
        format!("{sign}{int_part}.{}", group(&frac[..d]))
    } else {
        format!(
            "{sign}{int_part}.{} … {}",
            group(&frac[..HEAD]),
            group(&frac[d - TAIL..d])
        )
    }
}

/// The fractional digits [`fmt_coord_deep`] asks for at `log2mag`: the zoom's decimal octaves plus
/// a guard (then clamped to what the number holds, and floored at 15). The status bar's cache
/// ([`StatusCenterCache`]) keys on it, so the text is rebuilt when the digits would change.
pub(crate) fn coord_digits_wanted(log2mag: f64) -> usize {
    (log2mag * std::f64::consts::LOG10_2).max(0.0).ceil() as usize + 6
}

impl FractadyneApp {

    /// UTC civil date/time `(year, month, day, hour, min, sec)` from a Unix timestamp
    /// (Hinnant's civil-from-days algorithm).
    fn civil_utc(secs: u64) -> (i64, i64, i64, u64, u64, u64) {
        let days = (secs / 86400) as i64;
        let rem = secs % 86400;
        let (hh, mm, sss) = (rem / 3600, (rem % 3600) / 60, rem % 60);
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        (y, m, d, hh, mm, sss)
    }

    /// UTC `YYYY-MM-DD HH:MM:SS` from a Unix timestamp.
    pub(crate) fn utc_date_string(secs: u64) -> String {
        let (y, m, d, hh, mm, sss) = Self::civil_utc(secs);
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{sss:02} UTC")
    }

    /// Frame size for a headless harness: `--size W|WxH` (with `--height` overriding the height)
    /// when given, else the harness's own default. Shares the tour flags so every harness takes
    /// the same size options.
    pub(crate) fn tour_size_or(&self, dw: u32, dh: u32) -> (u32, u32) {
        let w = self.render_cli.tour_cfg.width.unwrap_or(dw).clamp(16, 16384);
        let h = self
            .render_cli.tour_cfg
            .height
            .unwrap_or(if self.render_cli.tour_cfg.width.is_some() { (w * 9 / 16).max(16) } else { dh })
            .clamp(16, 16384);
        (w, h)
    }

    /// Filename-safe `YYYYMMDD_HHMMSS` stamp (local-readable, sorts chronologically).
    pub(crate) fn file_stamp(secs: u64) -> String {
        let (y, m, d, hh, mm, sss) = Self::civil_utc(secs);
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{sss:02}")
    }
}
