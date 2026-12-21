//! Bookmarks, saved gradients, thumbnails, the gallery and the remembered dialog folders.

use super::*;

/// The embedded view thumbnail. 4:3 at 128×96 — big enough to recognize a place, small enough
/// that a `.fdn` stays a file you can open in a text editor.
///
/// ⚠**Deep fractals are close to incompressible**: measured at 1e30×, a clean 128×96 PNG is
/// ~35 KB and base64 adds a third on top. That is the real cost of this feature and it is why
/// the size is not larger.
pub(crate) const VIEW_THUMB_W: u32 = 128;
pub(crate) const VIEW_THUMB_H: u32 = 96;
/// Refuse to embed a thumbnail past this; a pathological view should not produce a file nobody
/// can paste. Generous against the ~35 KB measurement, so it only ever catches the pathological.
pub(crate) const VIEW_THUMB_MAX_BYTES: usize = 128 * 1024;

/// One exported image discovered by the gallery browser.
pub(crate) struct GalleryEntry {
    pub(crate) path: std::path::PathBuf,
    pub(crate) meta: String,
    pub(crate) fractal: String,
    pub(crate) zoom: String,
    pub(crate) saved: String,
    pub(crate) notes: String,
    pub(crate) app_version: String,
    pub(crate) thumb: Option<egui::TextureHandle>,
    pub(crate) thumb_tried: bool,
}

/// Scan a folder for exported images carrying Fractadyne view metadata: `(path, metadata blob)`,
/// newest first. Everything else in the folder — other apps' images, plain files, an export whose
/// metadata failed to write — is skipped rather than listed as an entry that cannot be opened.
///
/// Split out of `scan_gallery` so the filtering and the ordering can be tested against real files
/// on disk; what remains there is turning a blob into display strings.
pub(crate) fn scan_gallery_dir(dir: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(std::path::PathBuf, String)> = Vec::new();
    for path in rd.flatten().map(|e| e.path()) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let meta = match ext.as_str() {
            "png" => fractadyne_export::read_png_metadata(&path).ok().flatten(),
            "exr" => fractadyne_export::read_exr_metadata(&path).ok().flatten(),
            "jpg" | "jpeg" => fractadyne_export::read_jpeg_metadata(&path).ok().flatten(),
            "avif" => fractadyne_export::read_avif_metadata(&path).ok().flatten(),
            "gif" => fractadyne_export::read_gif_metadata(&path).ok().flatten(),
            // ⭐⭐**A saved view IS its own metadata.** Until this, the gallery listed only
            // exported images, so a folder of `.fdn` locations — the deep ones, the ones worth
            // keeping — was invisible to the one screen built for browsing places.
            //
            // ⚠Bounded read: `.fdn` is a text file and `SHARE_MAX` is what every other reader
            // of one already enforces. A folder scan must not be a way to make the app read a
            // gigabyte off disk because something with the wrong extension is sitting in it.
            // Decoded as File ▸ Open decodes it (`txt_location`): a UTF-16 `.fdn` opened there and was
            // missing here (review 2026-11-16, finding 18).
            "fdn" => crate::txt_location::read_bounded(&path, SHARE_MAX as u64).ok().map(|d| d.text),
            _ => None,
        };
        let Some(m) = meta else { continue };
        if meta_get(&m, "app") != "Fractadyne" {
            continue;
        }
        out.push((path, m));
    }
    // Newest first. A missing/unparseable `saved_unix` sorts as 0 (oldest) rather than dropping
    // the entry — the file is still openable, it just cannot claim a place in the ordering.
    out.sort_by_key(|(_, m)| std::cmp::Reverse(meta_get(m, "saved_unix").parse::<u64>().unwrap_or(0)));
    out
}

/// A saved view (bookmark). `meta` is the same key=value view-metadata blob used by
/// exports, restorable via `load_view_metadata`.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Bookmark {
    pub(crate) name: String,
    pub(crate) meta: String,
    /// Thumbnail id — a small PNG preview lives at `bookmark_thumbs/<thumb>.png`. Empty when
    /// none (older bookmarks, or the render hasn't happened yet).
    #[serde(default)]
    pub(crate) thumb: String,
}

/// Remove bookmark `i`, returning the thumbnail id whose file must now be deleted (`None` when
/// the index is stale or the bookmark had no thumbnail yet).
///
/// Split out of the dialog because the index comes from a DRAWN ROW, and a row index outliving
/// its list is the ordinary way this goes wrong: the old code indexed `self.bookmarks[i]`
/// directly, so a stale index would have panicked rather than been ignored. Returning the
/// thumbnail id rather than deleting the file here keeps the list surgery pure and testable
/// while leaving exactly one caller responsible for the file system.
#[cfg(test)]
#[path = "../tests/unit/libraries/bookmark_thumb_crop.rs"]
mod bookmark_thumb_crop;

/// The screenshot crop for a bookmark thumbnail: the central-panel rect clamped into the shot,
/// falling back to the WHOLE shot when the rect is degenerate. The fallback is the pin against
/// the 1x1 class: before 0.2.41-beta.3 a dual-view session never wrote `central_rect_px`, and
/// the old inline clamp turned [0,0,0,0] into a 1x1 crop of the window's top-left chrome pixel
/// -- an invisible thumbnail. A whole-window thumb is imperfect; a 1x1 one is a lie.
pub(crate) fn thumb_crop(rect: [u32; 4], iw: u32, ih: u32) -> (u32, u32, u32, u32) {
    let [cx, cy, cw, chh] = rect;
    if cw == 0 || chh == 0 || iw == 0 || ih == 0 {
        return (0, 0, iw.max(1), ih.max(1));
    }
    let x0 = cx.min(iw.saturating_sub(1));
    let y0 = cy.min(ih.saturating_sub(1));
    (x0, y0, cw.min(iw - x0).max(1), chh.min(ih - y0).max(1))
}

/// What identifies a bookmark while a thumbnail capture is in flight: its name and its view. Its
/// index moves when another bookmark is deleted or merged in (review finding 17).
pub(crate) type BookmarkKey = (String, String);

pub(crate) fn bookmark_key(b: &Bookmark) -> BookmarkKey {
    (b.name.clone(), b.meta.clone())
}

/// Where the bookmark `k` is in `list` now.
pub(crate) fn bookmark_index(list: &[Bookmark], k: &BookmarkKey) -> Option<usize> {
    list.iter().position(|b| b.name == k.0 && b.meta == k.1)
}

/// Whether `id` can name a thumbnail file: the app's own ids are digits and a dash. Anything else —
/// a hand-edited or damaged bookmarks file — must never become a path, or deleting the bookmark
/// would delete `..\..\x.png` (review finding 19).
pub(crate) fn sane_thumb_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A library file of `[[key]]` entries read at startup: every entry that reads, and — when the file
/// did not read whole (an entry that does not, bytes that are not UTF-8, or not TOML at all) — a
/// copy of it kept beside it (`<name>.unreadable.toml`) before any save can replace it, and the
/// notice for the user: `partial(dropped)` or `unreadable()`, with where the copy is.
///
/// ⛔Review finding 1 (2026-11-16): bookmarks and gradients were read `.ok()…unwrap_or_default()`,
/// so one entry missing a field, or one byte an editor saved in the system's code page, read as an
/// EMPTY library — and the next bookmark added replaced the user's whole file with that one.
///
/// A file that exists but cannot be read at all right now (locked) reads as empty and is left
/// alone: nothing is lost, because each save merges with the file as it is then, and refuses to
/// write over a file it cannot read.
pub(crate) fn load_library<T: serde::de::DeserializeOwned>(
    path: Option<std::path::PathBuf>,
    key: &str,
    partial: impl Fn(usize) -> String,
    unreadable: impl Fn() -> String,
) -> (Vec<T>, Option<String>) {
    let Some(path) = path else {
        return (Vec::new(), None);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(e) => {
            crate::diag::log_line("start", &format!("{} could not be read now ({e}); left as it is", path.display()));
            return (Vec::new(), None);
        }
    };
    let (text, lossy) = fractadyne_state::durable::text_of(&bytes);
    let (entries, notice) = match fractadyne_state::durable::salvage_entries::<T>(&text, key) {
        Some((entries, 0)) => (entries, None),
        Some((entries, dropped)) => (entries, Some(partial(dropped))),
        None => (Vec::new(), Some(unreadable())),
    };
    if notice.is_none() && !lossy {
        return (entries, None);
    }
    let kept = fractadyne_state::durable::keep_copy(&path, "unreadable");
    crate::diag::log_line(
        "start",
        &format!(
            "{} did not read whole{}: {} entries kept; the file as it was {}",
            path.display(),
            if lossy { " (not UTF-8)" } else { "" },
            entries.len(),
            match &kept {
                Ok(k) => format!("is kept as {}", k.display()),
                Err(e) => format!("could NOT be copied aside ({e})"),
            }
        ),
    );
    let notice = match (notice, &kept) {
        (Some(n), Ok(k)) => Some(format!("{n} {}", tr!(app_state_kept, path = k.display().to_string()))),
        (n, _) => n,
    };
    (entries, notice)
}

/// What each library file held when this copy of the app last read or wrote it: the base of the
/// three-way merge each save does with the file on disk (`fractadyne_state::durable::merge3`), so
/// two running copies do not erase each other's bookmarks, gradients or formulas (finding 16).
#[derive(Default)]
pub(crate) struct LibraryBase {
    pub(crate) bookmarks: Vec<Bookmark>,
    pub(crate) gradients: Vec<SavedGradient>,
    pub(crate) formulas: Vec<formula_library::SavedFormula>,
}

impl LibraryBase {
    pub(crate) fn clear(&mut self) {
        *self = LibraryBase::default();
    }
}

pub(crate) fn take_bookmark(list: &mut Vec<Bookmark>, i: usize) -> Option<String> {
    if i >= list.len() {
        return None;
    }
    let b = list.remove(i);
    (!b.thumb.is_empty()).then_some(b.thumb)
}

/// TOML wrapper for the bookmarks file (`[[bookmark]]` array).
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct BookmarkFile {
    #[serde(default)]
    pub(crate) bookmark: Vec<Bookmark>,
}

/// One entry in the user's gradient library.
///
/// ⭐**Stored as SEGMENTS, never as stops.** A stop list cannot hold a midpoint, a blend curve or
/// a hue sweep, so saving one would silently flatten exactly the gradients worth saving — the same
/// trap `custom_segments` exists to avoid. `PaletteSegment` already round-trips through a session
/// file, so the library inherits that guarantee rather than inventing a second encoding.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedGradient {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) segment: Vec<fractadyne_state::PaletteSegment>,
    /// The tags the user gave it — words from `fractadyne_color::tags::TAGS` or their own — on top
    /// of the ones its colors earn (`tags::computed_tags`, measured, never stored). Absent in a
    /// library saved before tags, and in this build's file when there are none, so an older build
    /// reads the file as it always did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tags: Vec<String>,
}

/// TOML wrapper for the gradient library (`[[gradient]]` array), beside `bookmarks.toml`.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct GradientFile {
    #[serde(default)]
    pub(crate) gradient: Vec<SavedGradient>,
}

/// Everything **Cancel** puts back — the gradient exactly as it stood when the editor opened.
///
/// ⚠It has to carry the palette MODE too (`use_custom`, `use_duotone`, `use_binary`): opening the
/// editor on a preset, the duotone ramp or Binary copies it in as a custom gradient, so restoring
/// only the gradient would leave the view on a custom palette the user had canceled out of.
#[derive(Clone)]
pub(crate) struct GradientBaseline {
    pub(crate) segments: Vec<fractadyne_state::PaletteSegment>,
    pub(crate) palette: Vec<[f32; 4]>,
    pub(crate) flat: bool,
    pub(crate) use_custom: bool,
    pub(crate) use_duotone: bool,
    pub(crate) use_binary: bool,
    pub(crate) name: String,
}
