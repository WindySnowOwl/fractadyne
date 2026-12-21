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

impl FractadyneApp {

    /// Default Pictures directory (fallback: current dir).
    pub(crate) fn pictures_dir() -> std::path::PathBuf {
        directories::UserDirs::new()
            .and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    }

    fn gradients_path() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("gradients.toml"))
    }

    /// Load the saved gradient library, and the notice when it did not read whole
    /// ([`load_library`]: a copy is kept first, review finding 1).
    pub(crate) fn load_saved_gradients() -> (Vec<SavedGradient>, Option<String>) {
        load_library(
            Self::gradients_path(),
            "gradient",
            |n| tr!(app_gradients_partial, count = n),
            || tr!(app_gradients_unreadable),
        )
    }

    /// Persist the gradient library, merged with the file as it is on disk (another running copy
    /// may have changed it, finding 16) and written atomically (finding 2). Returns whether it was
    /// saved: a failure loses durable user data, so it is a toast, and the caller must not then
    /// say it saved (finding 10).
    pub(crate) fn save_gradient_library(&mut self) -> bool {
        use fractadyne_state::durable::{merge3, read_entries_on_disk, write_atomic, OnDisk};
        let Some(path) = Self::gradients_path() else {
            return false;
        };
        let theirs = match read_entries_on_disk::<SavedGradient>(&path, "gradient") {
            Ok(OnDisk::Missing) => Vec::new(),
            Ok(OnDisk::Entries(v)) => v,
            Ok(OnDisk::NotReadable) => self.library_base.gradients.clone(),
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_save_failed, error = e.to_string()));
                return false;
            }
        };
        let mut merged = merge3(&self.library_base.gradients, &self.saved_gradients, &theirs);
        merged.sort_by_key(|a| a.name.to_lowercase());
        let text = match toml::to_string_pretty(&GradientFile { gradient: merged.clone() }) {
            Ok(t) => t,
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_serialize_failed, error = e.to_string()));
                return false;
            }
        };
        match write_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                self.saved_gradients = merged.clone();
                self.library_base.gradients = merged;
                true
            }
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_save_failed, error = e.to_string()));
                false
            }
        }
    }

    /// Save the current gradient into the library under `name`, replacing any entry of that name.
    ///
    /// ⚠**Replace, not append.** Saving twice under one name must mean "update it"; appending would
    /// grow a list of identically-named entries the picker could not tell apart.
    pub(crate) fn save_gradient_as(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.coloring.custom_segments.is_empty() {
            return;
        }
        // Saving over a gradient keeps the tags the user gave it: the colors changed, not what
        // they chose to call it.
        let tags = self.saved_gradients.iter().find(|g| g.name == name).map(|g| g.tags.clone()).unwrap_or_default();
        let entry = SavedGradient { name: name.to_string(), segment: self.coloring.custom_segments.clone(), tags };
        match self.saved_gradients.iter().position(|g| g.name == name) {
            Some(i) => self.saved_gradients[i] = entry,
            None => self.saved_gradients.push(entry),
        }
        self.saved_gradients.sort_by_key(|a| a.name.to_lowercase());
        // ⚠Only when it saved: this toast used to replace the failure's (review finding 10).
        if self.save_gradient_library() {
            self.queue_toast(tr!(app_toast_gradient_saved, name = name));
        }
    }

    /// Make saved gradient `i` the live palette.
    ///
    /// ⭐**Shared by the Color ▸ Palette menu and the editor's own "Saved" picker**, which is the
    /// whole point of extracting it: applying a saved gradient is not just "set the segments", it
    /// also means leaving Duotone/Binary and switching the palette over to custom. A second inline
    /// copy of that is exactly where one of those flags gets forgotten.
    ///
    /// `store_segments` bumps `palette_rev`, so the view rebakes without a separate nudge here.
    pub(crate) fn apply_saved_gradient(&mut self, i: usize) {
        let Some(sg) = self.saved_gradients.get(i).cloned() else {
            return;
        };
        self.coloring.custom_palette_flat = false;
        // ⚠Keep the derived stop list in step — a loaded gradient must be indistinguishable from an
        // edited one, or "Convert to editable stops" would read a stale list.
        let g = segments_to_gradient(&sg.name, &sg.segment);
        self.store_segments(&g);
        self.coloring.gradient_name = sg.name;
        self.coloring.sel_stop = 0;
        self.coloring.sel_segment = 0;
        self.coloring.use_custom_palette = true;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
    }

    /// Begin a rotation drag, latching the gradient as it is now as the baseline. `at` is the
    /// gradient position under the **press origin**.
    pub(crate) fn rotate_drag_start(&mut self, at: f32) {
        self.coloring.rot_drag = Some(RotDrag {
            prev: at,
            accum: 0.0,
            base: self.coloring.custom_segments.clone(),
        });
    }

    /// One frame of a rotation drag: `at` is where the pointer is now, in gradient position.
    /// Returns whether the gradient moved. A no-op when no rotation drag is in progress.
    pub(crate) fn rotate_drag_to(&mut self, at: f32) -> bool {
        let Some(mut d) = self.coloring.rot_drag.clone() else {
            return false;
        };
        let step = wrapped_step(d.prev, at);
        d.prev = at;
        d.accum += step;
        let moved = step != 0.0;
        if moved {
            let mut g = segments_to_gradient(&self.coloring.gradient_name, &d.base);
            g.rotate(d.accum);
            self.store_segments(&g);
        }
        self.coloring.rot_drag = Some(d);
        moved
    }

    /// Which saved gradient the view is currently showing, if any. See [`live_saved_index`].
    pub(crate) fn live_saved_gradient(&self) -> Option<usize> {
        live_saved_index(
            &self.saved_gradients,
            self.coloring.use_custom_palette,
            &self.coloring.custom_segments,
        )
    }

    /// Directory to open a file dialog in: the last one the user browsed to (if it still exists),
    /// else `fallback`. Gives every open/save dialog a shared, persisted memory. `fallback` is a
    /// closure so the per-category default (e.g. Pictures) is only computed on a fresh install.
    pub(crate) fn dialog_dir(&self, fallback: impl FnOnce() -> std::path::PathBuf) -> std::path::PathBuf {
        self.last_dir
            .as_ref()
            .filter(|d| d.is_dir())
            .cloned()
            .unwrap_or_else(fallback)
    }

    /// The process's current directory, or `.` if it can't be read — a neutral dialog fallback
    /// for non-image categories (scripts, locations) with no natural home like Pictures.
    fn cwd_dir() -> std::path::PathBuf {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    }

    /// [`Self::dialog_dir`] with the neutral current-directory fallback — for dialogs with no
    /// category-specific default.
    pub(crate) fn dialog_dir_default(&self) -> std::path::PathBuf {
        self.dialog_dir(Self::cwd_dir)
    }

    /// Record the directory a dialog just landed in, so the next one opens there. `picked` may be
    /// a chosen file (remember its parent) or a chosen folder (remember it directly); a save
    /// target need not exist yet, so a non-directory path is treated as a file.
    pub(crate) fn remember_dir(&mut self, picked: &std::path::Path) {
        let dir = if picked.is_dir() {
            Some(picked.to_path_buf())
        } else {
            picked.parent().map(|p| p.to_path_buf())
        };
        if let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            self.last_dir = Some(d);
        }
    }

    /// Path to the bookmarks file in the config dir (honors `FRACTADYNE_CONFIG_DIR`).
    fn bookmarks_path() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("bookmarks.toml"))
    }

    /// Load saved bookmarks, and the notice when the file did not read whole ([`load_library`]: a
    /// copy is kept first, review finding 1). A thumbnail id that could not have come from the
    /// app is dropped (finding 19); the bookmark keeps its view and gets a new picture on its next
    /// jump.
    pub(crate) fn load_bookmarks() -> (Vec<Bookmark>, Option<String>) {
        let (mut list, note) = load_library::<Bookmark>(
            Self::bookmarks_path(),
            "bookmark",
            |n| tr!(app_bookmarks_partial, count = n),
            || tr!(app_bookmarks_unreadable),
        );
        for b in &mut list {
            if !b.thumb.is_empty() && !sane_thumb_id(&b.thumb) {
                diag::log_line("start", &format!("bookmark {:?}: thumbnail id {:?} is not one the app writes, dropped", b.name, b.thumb));
                b.thumb.clear();
            }
        }
        (list, note)
    }

    /// Persist bookmarks, merged with the file as it is on disk (another running copy may have
    /// added or deleted some, review finding 16) and written atomically (finding 2). A failure loses
    /// durable user data, so it's surfaced as a toast (queued, since this runs from contexts without
    /// an `egui::Context`).
    pub(crate) fn save_bookmarks(&mut self) {
        use fractadyne_state::durable::{merge3, read_entries_on_disk, write_atomic, OnDisk};
        let Some(path) = Self::bookmarks_path() else {
            return;
        };
        let theirs = match read_entries_on_disk::<Bookmark>(&path, "bookmark") {
            Ok(OnDisk::Missing) => Vec::new(),
            Ok(OnDisk::Entries(v)) => v,
            // Not TOML: it says nothing of what another copy did, so it changes nothing here.
            Ok(OnDisk::NotReadable) => self.library_base.bookmarks.clone(),
            // Unreadable right now (locked): saving would replace what we cannot see.
            Err(e) => {
                self.queue_toast(tr!(app_toast_bookmarks_save_failed, error = e.to_string()));
                return;
            }
        };
        let mut merged = merge3(&self.library_base.bookmarks, &self.bookmarks, &theirs);
        for b in &mut merged {
            if !b.thumb.is_empty() && !sane_thumb_id(&b.thumb) {
                b.thumb.clear();
            }
        }
        let text = match toml::to_string_pretty(&BookmarkFile { bookmark: merged.clone() }) {
            Ok(text) => text,
            Err(e) => {
                self.queue_toast(tr!(app_toast_bookmarks_serialize_failed, error = e.to_string()));
                return;
            }
        };
        match write_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                self.bookmarks = merged.clone();
                self.library_base.bookmarks = merged;
            }
            Err(e) => self.queue_toast(tr!(app_toast_bookmarks_save_failed, error = e.to_string())),
        }
    }

    /// Add a bookmark of the current view (auto-names it if `name` is blank).
    pub(crate) fn add_bookmark(&mut self, name: &str) {
        let name = if name.trim().is_empty() {
            format!(
                "{} {}×",
                self.fractal.name(),
                fmt_zoom_log2(self.viewport.log2_magnification())
            )
        } else {
            name.trim().to_string()
        };
        self.bookmarks.push(Bookmark {
            name,
            meta: self.view_metadata(),
            thumb: String::new(),
        });
        // Render the preview later this frame (GPU available in `update`, view unchanged).
        self.pending_thumb = self.bookmarks.last().map(bookmark_key);
        self.save_bookmarks();
    }

    /// Directory holding bookmark thumbnail PNGs (honors `FRACTADYNE_CONFIG_DIR`).
    fn bookmark_thumbs_dir() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("bookmark_thumbs"))
    }

    pub(crate) fn bookmark_thumb_path(id: &str) -> Option<std::path::PathBuf> {
        Self::bookmark_thumbs_dir().map(|d| d.join(format!("{id}.png")))
    }

    /// Bookmark thumbnails come from a SCREENSHOT of the central panel, not a re-render: a
    /// preview should show exactly what the user bookmarked (WYSIWYG — palette, normalization,
    /// settle state and all), and it costs zero GPU iterate work. The old path re-rendered
    /// through `render_export` synchronously on the main thread — a full reference build plus
    /// seconds of storm-priced tiles racing the live walk, which lost the device
    /// (crash-1787194989). Two-phase: request the shot this frame, harvest it the next
    /// (`ViewportCommand::Screenshot` replies as `egui::Event::Screenshot` — the uitest idiom).
    pub(crate) fn process_pending_thumb(&mut self, ctx: &egui::Context) {
        // Harvest first: a reply may be waiting from last frame's request.
        if let Some(key) = self.thumb_shot.clone() {
            let shot = ctx.input(|inp| {
                inp.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                self.thumb_shot = None;
                // Where that bookmark is NOW: a delete or a merge may have moved it (finding 17),
                // and one deleted meanwhile gets nothing.
                if let Some(i) = bookmark_index(&self.bookmarks, &key) {
                    let (iw, ih) = (img.size[0] as u32, img.size[1] as u32);
                    // Crop the central panel (physical px), clamped to the shot's bounds.
                    let (x0, y0, cw, chh) = thumb_crop(self.central_rect_px, iw, ih);
                    let mut rgba = Vec::with_capacity((cw * chh * 4) as usize);
                    for y in y0..y0 + chh {
                        let row = &img.pixels[(y * iw + x0) as usize..(y * iw + x0 + cw) as usize];
                        for p in row {
                            rgba.extend_from_slice(&p.to_array());
                        }
                    }
                    let (tw, th, tpx) = fractadyne_export::box_thumbnail_rgba8(cw, chh, &rgba, 160);
                    let id = format!(
                        "{}-{i}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    );
                    if let Some(path) = Self::bookmark_thumb_path(&id) {
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if fractadyne_export::write_png_rgba8(&path, tw, th, &tpx, None).is_ok() {
                            // A RECAPTURE (heal-on-jump) replaces the id -- delete the file the
                            // old id named, or every heal leaks an orphan PNG in the config dir.
                            let old = std::mem::replace(&mut self.bookmarks[i].thumb, id);
                            if !old.is_empty() {
                                if let Some(p) = Self::bookmark_thumb_path(&old) {
                                    let _ = std::fs::remove_file(p);
                                }
                                self.thumb_cache.remove(&old);
                            }
                            self.save_bookmarks();
                        }
                    }
                }
            }
            return; // one round-trip at a time; the reply arrives on a later frame
        }
        // Request: fire the screenshot for a freshly added bookmark.
        if let Some(key) = self.pending_thumb.take() {
            if bookmark_index(&self.bookmarks, &key).is_some() {
                self.thumb_shot = Some(key);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
    }

    /// Does this bookmark need a (re)capture? Yes when it has no thumbnail id at all, and yes
    /// when the file its id names is missing or DEGENERATE -- the 1x1 chrome-pixel PNGs the
    /// dual-view rect bug wrote before 0.2.41-beta.3 (an 86-byte gray dot that renders as
    /// nothing against the menu background). Decoding an ~86-byte header at click time is free.
    fn thumb_needs_capture(&self, i: usize) -> bool {
        let id = &self.bookmarks[i].thumb;
        if id.is_empty() {
            return true;
        }
        let Some(path) = Self::bookmark_thumb_path(id) else { return false };
        match fractadyne_export::read_png_rgba8(&path) {
            Ok((w, h, _)) => w < 8 || h < 8,
            Err(_) => true,
        }
    }

    /// Jump to bookmark `i` (restore its view), arming heal-on-jump when its thumbnail needs a
    /// (re)capture: once the view settles -- still exactly at the bookmark's coordinates -- the
    /// ordinary two-frame capture runs. The single entry point for both the menu rows and the
    /// Manage dialog, so the two jump paths cannot drift.
    pub(crate) fn bookmark_jump(&mut self, i: usize) {
        if i >= self.bookmarks.len() {
            return;
        }
        let heal = self.thumb_needs_capture(i);
        let meta = self.bookmarks[i].meta.clone();
        self.load_view_metadata(&meta);
        self.heal_thumb = if heal {
            Some((
                bookmark_key(&self.bookmarks[i]),
                self.viewport.center_x.clone(),
                self.viewport.center_y.clone(),
                self.viewport.log2_magnification(),
            ))
        } else {
            None
        };
    }

    /// Drive heal-on-jump: fire the capture once the render has settled, DISARM the moment the
    /// view is no longer exactly the bookmark's (any pan/zoom -- a healed thumbnail must show
    /// the bookmarked view, never wherever the user wandered next). Settled = the same
    /// [`Self::spinner_busy`] inputs the working cue uses, both panes in dual view.
    pub(crate) fn process_thumb_heal(&mut self, ctx: &egui::Context) {
        let Some((ref key, ref tx, ref ty, tl2)) = self.heal_thumb else { return };
        let Some(i) = bookmark_index(&self.bookmarks, key) else {
            self.heal_thumb = None;
            return;
        };
        if !self.thumb_needs_capture(i) {
            self.heal_thumb = None;
            return;
        }
        let at_target = self.viewport.center_x.cmp(tx).is_some_and(|o| o == 0)
            && self.viewport.center_y.cmp(ty).is_some_and(|o| o == 0)
            && (self.viewport.log2_magnification() - tl2).abs() < 1e-9;
        if !at_target {
            self.heal_thumb = None;
            return;
        }
        let busy = Self::spinner_busy(
            self.recompute_rx[0].is_some(),
            self.perf.tile_pending[0],
            self.perf.chunk_pending[0],
            self.tour_playing(),
        ) || (self.dual
            && Self::spinner_busy(
                self.recompute_rx[1].is_some(),
                self.perf.tile_pending[1],
                self.perf.chunk_pending[1],
                self.tour_playing(),
            ));
        if busy || self.pending_thumb.is_some() || self.thumb_shot.is_some() {
            // Not settled yet (or a capture is already in flight): keep the frame clock ticking
            // so the busy-to-idle transition is observed even on an otherwise idle UI.
            crate::diag::repaint_after(ctx, std::time::Duration::from_millis(250));
            return;
        }
        self.pending_thumb = self.heal_thumb.take().map(|(key, ..)| key);
    }

    /// Fetch (lazily loading + caching) the texture for a bookmark thumbnail id.
    pub(crate) fn bookmark_thumb_texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if id.is_empty() {
            return None;
        }
        if let Some(tex) = self.thumb_cache.get(id) {
            return Some(tex.clone());
        }
        let path = Self::bookmark_thumb_path(id)?;
        let (w, h, rgba) = fractadyne_export::read_png_rgba8(&path).ok()?;
        if w < 8 || h < 8 {
            // A degenerate capture (the pre-beta.3 1x1 chrome pixel) stretched to a 64px button
            // image is an invisible gray square -- worse than the honest no-thumbnail row. Not
            // cached: heal-on-jump replaces the file, and the cache would outlive it.
            return None;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let tex = ctx.load_texture(format!("bmthumb.{id}"), img, egui::TextureOptions::LINEAR);
        self.thumb_cache.insert(id.to_string(), tex.clone());
        Some(tex)
    }

    /// Scan the gallery folder for exported PNG/EXR files with Fractadyne metadata,
    /// newest first. Thumbnails load lazily afterward.
    pub(crate) fn scan_gallery(&mut self) {
        self.gallery.entries.clear();
        for (path, m) in scan_gallery_dir(&self.gallery.dir) {
            let zoom = gallery_zoom_label(&meta_get(&m, "zoom"));
            self.gallery.entries.push(GalleryEntry {
                fractal: meta_get(&m, "fractal"),
                zoom,
                saved: meta_get(&m, "saved"),
                notes: meta_get(&m, "notes"),
                app_version: format!("Fractadyne {}", meta_get(&m, "version")),
                path,
                meta: m,
                thumb: None,
                thumb_tried: false,
            });
        }
    }
}
