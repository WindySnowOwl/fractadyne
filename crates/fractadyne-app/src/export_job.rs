//! Export setup: sizes and aspects, formats, file names and building an export job.

use super::*;

/// Ask for the next redraw while the window waits on a background export: after
/// `EXPORT_POLL_MS` (see `tunables::EXPORT_POLL_MS_DEFAULT` for why not every frame), or every
/// frame when it is 0.
pub(crate) fn request_export_poll(ctx: &egui::Context) {
    match crate::tunables::cost().export_poll_ms {
        0 => ctx.request_repaint(),
        ms => crate::diag::repaint_after(ctx, std::time::Duration::from_millis(ms)),
    }
}

/// Fixed export aspect ratios (key, width ÷ height). "window" (not listed) matches the live view.
///
/// The keys are EXACT ratios, not marketing names, because [`aspect_key_for`] has to reproduce a
/// preset's stated height to within half a pixel. "21:9" is the trap: no ultrawide display is
/// actually 21:9 (2.333) — 2560×1080 is 64:27 (2.370) and 3440×1440 is 43:18 (2.389) — so a single
/// "21:9" entry would render both at the wrong height. They get one key each, and the friendly
/// names live in [`STANDARD_SIZES`] where users actually pick a size.
pub(crate) const EXPORT_ASPECTS: [(&str, f64); 12] = [
    ("16:9", 16.0 / 9.0),
    ("16:10", 16.0 / 10.0),
    ("3:2", 3.0 / 2.0),
    ("4:3", 4.0 / 3.0),
    ("1:1", 1.0),
    ("2:3", 2.0 / 3.0),
    ("9:16", 9.0 / 16.0),
    ("2:1", 2.0),
    ("64:27", 64.0 / 27.0),   // 21:9 ultrawide — 2560×1080, 3840×1620
    ("43:18", 43.0 / 18.0),   // 21:9 ultrawide — 3440×1440 (UWQHD)
    ("32:9", 32.0 / 9.0),     // super ultrawide — 5120×1440
    ("256:135", 256.0 / 135.0), // DCI cinema — 2048×1080, 4096×2160
];

/// Standard output sizes offered by the export and tour-render dialogs: (label, width, height).
///
/// Every entry's ratio matches an [`EXPORT_ASPECTS`] key, because the image dialog stores a width
/// plus an aspect and derives the height — a preset whose ratio it cannot express would silently
/// render at a different size than its own label claims. [`aspect_key_for`] is what enforces that,
/// and the `export-sizes` selftest fails if a row is ever added that breaks it.
pub(crate) const STANDARD_SIZES: &[(&str, u32, u32)] = &[
    ("HD 720p — 1280×720", 1280, 720),
    ("Full HD 1080p — 1920×1080", 1920, 1080),
    ("WUXGA — 1920×1200", 1920, 1200),
    ("QHD 1440p — 2560×1440", 2560, 1440),
    ("WQXGA — 2560×1600", 2560, 1600),
    ("4K UHD — 3840×2160", 3840, 2160),
    ("5K — 5120×2880", 5120, 2880),
    ("8K UHD — 7680×4320", 7680, 4320),
    ("UXGA 4:3 — 1600×1200", 1600, 1200),
    ("3:2 — 1920×1280", 1920, 1280),
    ("Square — 2048×2048", 2048, 2048),
    ("Portrait 9:16 — 1080×1920", 1080, 1920),
    ("UW-UXGA 21:9 — 2560×1080", 2560, 1080),
    ("UWQHD 21:9 — 3440×1440", 3440, 1440),
    ("UW4K 21:9 — 3840×1620", 3840, 1620),
    ("Super ultrawide 32:9 — 5120×1440", 5120, 1440),
    ("DCI 2K — 2048×1080", 2048, 1080),
    ("DCI 4K — 4096×2160", 4096, 2160),
];

/// A [`STANDARD_SIZES`] label as the pickers show it: the format's standard name (HD 720p, WUXGA,
/// DCI 4K) stays as it is, and the three that are described in words are in the language in use.
/// The table's own labels are keys (the selftest names them) and stay English.
pub(crate) fn size_preset_label(label: &str) -> String {
    match label {
        "Square — 2048×2048" => tr!(size_preset_square, size = "2048×2048"),
        "Portrait 9:16 — 1080×1920" => tr!(size_preset_portrait, ratio = "9:16", size = "1080×1920"),
        "Super ultrawide 32:9 — 5120×1440" => tr!(size_preset_super_ultrawide, ratio = "32:9", size = "5120×1440"),
        other => other.to_string(),
    }
}

/// The height of an export `width` px wide at the aspect `aspect` (an [`EXPORT_ASPECTS`] key, or
/// "window") from a `view_w`×`view_h`-px view: "window", and a key not in the table, take the view's
/// own aspect ([`FractadyneApp::export_height`]).
pub(crate) fn export_height_for(width: u32, aspect: &str, view_w: f64, view_h: f64) -> u32 {
    let ratio = if aspect == "window" {
        (view_w / view_h.max(1.0)).max(1.0e-6)
    } else {
        EXPORT_ASPECTS.iter().find(|(k, _)| *k == aspect).map(|(_, r)| *r).unwrap_or(view_w / view_h.max(1.0))
    };
    ((width as f64) / ratio).round().max(1.0) as u32
}

/// The [`EXPORT_ASPECTS`] key matching `w × h`, or `None` when no listed ratio reproduces it.
/// The tolerance is half a pixel of height at this width: that is exactly the condition for the
/// dialog's `round()`-ed height to come back as `h`, so a `Some` here is a promise the preset
/// renders at its stated size. It is looser than exact equality on purpose: 1366×768 is not 16:9
/// (1.7786 vs 1.7778) yet 1366/(16/9) rounds to exactly 768, so it IS reproducible and rejecting
/// it would be wrong. A true mismatch — 3440×1440, whose 21:9 no key expresses — still fails.
pub(crate) fn aspect_key_for(w: u32, h: u32) -> Option<&'static str> {
    let (w, h) = (w as f64, h.max(1) as f64);
    EXPORT_ASPECTS
        .iter()
        .find(|(_, r)| ((w / r) - h).abs() < 0.5)
        .map(|(k, _)| *k)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ExportFormat {
    Png,
    Exr,
    /// Lossy, at `ExportState::jpeg_quality`.
    Jpeg,
    /// Lossy, at `ExportState::avif_quality`.
    Avif,
    /// A palette of `ExportState::gif_colors` colors, dithered or not.
    Gif,
}

impl ExportFormat {
    /// Every format, in the order the export dialog offers them.
    pub(crate) const ALL: [ExportFormat; 5] = [ExportFormat::Png, ExportFormat::Jpeg, ExportFormat::Avif, ExportFormat::Gif, ExportFormat::Exr];

    /// The file extension, and the session's key for it.
    pub(crate) fn ext(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Exr => "exr",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Avif => "avif",
            ExportFormat::Gif => "gif",
        }
    }

    /// The name the dialogs show (a format's own name, not translated).
    pub(crate) fn label(self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Exr => "OpenEXR",
            ExportFormat::Jpeg => "JPG",
            ExportFormat::Avif => "AVIF",
            ExportFormat::Gif => "GIF",
        }
    }

    /// The format of a file extension (or a session key), case aside; PNG for any other.
    pub(crate) fn from_ext(ext: &str) -> ExportFormat {
        match ext.to_ascii_lowercase().as_str() {
            "exr" => ExportFormat::Exr,
            "jpg" | "jpeg" => ExportFormat::Jpeg,
            "avif" => ExportFormat::Avif,
            "gif" => ExportFormat::Gif,
            _ => ExportFormat::Png,
        }
    }
}

/// How the dual view is exported.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DualExport {
    /// Both panels stitched into one image (Mandelbrot | Julia).
    SideBySide,
    /// Two files (`…_map` and `…_julia`).
    Separate,
    /// Just the main/left panel.
    ActiveOnly,
}

/// A render+write job handed to the background export worker.
pub(crate) enum ExportJob {
    Single(fractadyne_gpu::ExportRequest),
    SideBySide(fractadyne_gpu::ExportRequest, fractadyne_gpu::ExportRequest),
    Separate(fractadyne_gpu::ExportRequest, fractadyne_gpu::ExportRequest),
}

/// Stitch two rendered images horizontally (left | right) into one RGBA buffer.
pub(crate) fn stitch_side_by_side(
    a: &fractadyne_gpu::ExportResult,
    b: &fractadyne_gpu::ExportResult,
) -> (u32, u32, Vec<f32>) {
    let h = a.height.max(b.height);
    let w = a.width + b.width;
    let mut px = vec![0.0f32; (w as usize) * (h as usize) * 4];
    for i in (3..px.len()).step_by(4) {
        px[i] = 1.0; // opaque black background (for any height mismatch)
    }
    let blit = |dst: &mut [f32], src: &[f32], sw: u32, sh: u32, x0: u32| {
        let row = sw as usize * 4;
        for y in 0..sh as usize {
            let s = y * row;
            let d = (y * w as usize + x0 as usize) * 4;
            dst[d..d + row].copy_from_slice(&src[s..s + row]);
        }
    };
    blit(&mut px, &a.pixels, a.width, a.height, 0);
    blit(&mut px, &b.pixels, b.width, b.height, a.width);
    (w, h, px)
}

/// Derive `…_map` / `…_julia` sibling paths for a "separate" dual export.
pub(crate) fn separate_paths(path: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("export");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    (
        dir.join(format!("{stem}_map.{ext}")),
        dir.join(format!("{stem}_julia.{ext}")),
    )
}

/// Read one `key=value` line out of an embedded metadata blob.
pub(crate) fn meta_get(meta: &str, key: &str) -> String {
    meta.lines()
        .find_map(|l| {
            l.split_once('=')
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim().to_string())
        })
        .unwrap_or_default()
}

/// The name a snapshot (Ctrl+S) or a default export is written under:
/// `fractadyne_<Formula>_<YYYYMMDD_HHMMSS>.<ext>`.
///
/// The formula name has its spaces removed rather than kept or replaced: "Burning Ship" would
/// otherwise put a space in every snapshot filename, which survives on Windows but makes the path
/// awkward everywhere a name is pasted unquoted. The timestamp is deliberately sortable, so a
/// folder of snapshots reads in the order they were taken.
pub(crate) fn export_file_name(fractal: &str, secs: u64, ext: &str) -> String {
    format!("fractadyne_{}_{}.{ext}", fractal.replace(' ', ""), FractadyneApp::file_stamp(secs))
}

/// A location file's text for the `.kfr` importer: the `.txt` reader (bounded, encoding inferred,
/// binary refused — `txt_location`), a failure saying why (the size and the limit, where the binary
/// data is and what it looks like, or the system's error).
pub(crate) fn read_location_file(path: &std::path::Path) -> Result<crate::txt_location::Decoded, crate::error::AppError> {
    crate::txt_location::read_location_text(path).map_err(|e| {
        crate::error::AppError::Message(crate::txt_location::read_error_message(&e, &crate::txt_location::shown_path(path)))
    })
}

/// A location text file the app could not load on its own, held unapplied (as [`PendingView`] is)
/// for `draw_txt_choice_dialog`: it parses as both formats (`ask`: the user chooses), or as
/// neither (the window says why, with what was inferred).
pub(crate) struct PendingTxt {
    pub(crate) text: String,
    /// The file's path as shown (`txt_location::shown_path`), for the window and the messages.
    pub(crate) source: String,
    /// How the bytes were read: the encoding and the line endings inferred.
    pub(crate) info: crate::txt_location::TextInfo,
    /// Each format's verdict.
    pub(crate) findings: crate::txt_location::Findings,
    /// Both formats fit: offer the choice. Neither: explain, and only Close.
    pub(crate) ask: bool,
}

/// A view text whose checksum failed, waiting on the user's answer.
pub(crate) struct PendingView {
    pub(crate) text: String,
    /// Where it came from, for the prompt — a path, or "pasted text".
    pub(crate) source: String,
    pub(crate) found: String,
    pub(crate) computed: String,
}
