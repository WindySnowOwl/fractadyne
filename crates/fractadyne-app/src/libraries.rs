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
