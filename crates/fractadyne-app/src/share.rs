//! Location exchange: share text and files, `.kfr` and Imagina imports.

use super::*;

/// State of the "Share location" (`.fdn`) dialog (transient).
#[derive(Default)]
pub(crate) struct ShareDialog {
    pub(crate) open: bool,
    pub(crate) text: String,
    pub(crate) msg: Option<String>,
    /// Embed a thumbnail of the view. ⭐ON by default: the whole reason to want one is a folder
    /// of deep locations you cannot tell apart, and that is the default situation, not an
    /// advanced one. Off is for someone who wants a small file or a pasteable-in-a-chat one.
    pub(crate) include_thumb: bool,
}

impl FractadyneApp {
    /// Load a Kalles Fraktaler `.kfr` location file and jump to it. Defensive: bounds the
    /// file size and delegates to the hardened `parse_kfr`. (KF's zoom and ours are both
    /// linear magnification from the home view — close enough that the location lands at
    /// essentially the right place and scale.)
    pub(crate) fn load_kfr_file(&mut self, path: &std::path::Path) -> Result<String, crate::error::AppError> {
        let d = read_location_file(path)?;
        // A failure also says how the file was read: an encoding or line endings nobody expected
        // are the usual reason a `.kfr` that looks fine in an editor does not parse.
        self.load_kfr_text(&d.text).map_err(|e| {
            let mut m = e.to_string();
            for line in crate::txt_location::read_as_lines(&d.info) {
                m.push(' ');
                m.push_str(&line);
            }
            crate::error::AppError::Parse(m)
        })
    }

    /// [`Self::load_kfr_file`] on text already read (a `.kfr`, or a `.txt` that holds one).
    pub(crate) fn load_kfr_text(&mut self, text: &str) -> Result<String, crate::error::AppError> {
        use crate::error::AppError;
        let v = fractadyne_core::parse_kfr(text)
            // Why not, in the user's language: the lines missing, or the value that does not read.
            .ok_or_else(|| AppError::Parse(crate::txt_location::kfr_line(&crate::txt_location::findings(text).kfr)))?;
        // The file's DEPTH, not the f64 that saturates at 1e300 (review finding 5), held to the
        // deepest a view file may open.
        let l2 = v.zoom_log2.clamp(0.0, crate::export::MAX_LOAD_OCTAVES);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        // ⛔The count the file asks for, up to the app's own ceiling — as the Imagina importer does.
        // This clamped to 50,000 (the slider's limit when the importer was written), so a deep
        // location asking 800,000 rendered every pixel at the cap: the corpus's 1.2e148 .kfr came
        // out near-black, and the release check comparing two builds on it compared two black
        // images. Self-test row "an imported location keeps its iteration count".
        if let Some(it) = v.iterations {
            self.render_cfg.max_iter = it.clamp(64, MAX_ITER_LIMIT);
            self.render_cfg.auto_iter = false;
        }
        self.viewport.set_center_log2mag(v.cx, v.cy, l2);
        self.viewport.precision = fractadyne_core::precision_for_octaves(l2.ceil() as u64);
        // The file's rotation, 0 without one (a location file never keeps the turn on screen).
        self.viewport.rotation = v.rotate_deg;
        self.center_expr = None; // imported foreign file — a fixed decimal center, no expression
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        Ok(format!("Imported .kfr location @ {}×", fmt_zoom_log2(l2)))
    }

    /// Load an **Imagina TEXT location** (`--import-imagina`). Mirrors `load_kfr_file`.
    ///
    /// The BINARY `.im` form is refused by its magic rather than parsed: its payload needs `HRReal`'s
    /// layout and GMP `mpf` raw streams, which are not documented in the source available to read, and
    /// a guessed binary parser is worse than none — it imports a plausible wrong location silently.
    /// Telling the user to re-save as text is the honest outcome.
    pub(crate) fn load_imagina_file(&mut self, path: &std::path::Path) -> Result<String, crate::error::AppError> {
        use crate::error::AppError;
        let meta = std::fs::metadata(path)?;
        if meta.len() > 4_000_000 {
            return Err(AppError::Message("file too large (not an Imagina location?)".into()));
        }
        let bytes = std::fs::read(path)?;
        if bytes.starts_with(&fractadyne_core::IMAGINA_BINARY_MAGIC) {
            return Err(AppError::Message(
                "this is a BINARY Imagina .im file, which is not supported — re-save it from Imagina as a text location (File type: Imagina text) and import that"
                    .into(),
            ));
        }
        let text = String::from_utf8_lossy(&bytes);
        let v = fractadyne_core::parse_imagina_text(&text).ok_or_else(|| {
            AppError::Parse("not a valid Imagina text location (need Location Size / Re / Im)".into())
        })?;
        // The file's depth (review finding 5), as the `.kfr` importer takes it.
        let l2 = v.zoom_log2.clamp(0.0, crate::export::MAX_LOAD_OCTAVES);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        if let Some(it) = v.iterations {
            self.render_cfg.max_iter = it.clamp(64, MAX_ITER_LIMIT);
            self.render_cfg.auto_iter = false;
        }
        self.viewport.set_center_log2mag(v.cx, v.cy, l2);
        self.viewport.precision = fractadyne_core::precision_for_octaves(l2.ceil() as u64);
        self.viewport.rotation = v.rotate_deg; // (an Imagina text location carries none: 0)
        self.center_expr = None; // imported foreign file — a fixed decimal center, no expression
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        Ok(format!("Imported Imagina location @ {}×", fmt_zoom_log2(l2)))
    }

    /// File-dialog import of a Kalles Fraktaler `.kfr` location.
    pub(crate) fn import_kfr(&mut self, ctx: &egui::Context) {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_kfr), &["kfr", "txt"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return;
        };
        self.remember_dir(&path);
        match self.load_kfr_file(&path) {
            Ok(m) => self.set_toast(m, ctx),
            Err(e) => self.set_toast(tr!(app_toast_import_failed, error = e.to_string()), ctx),
        }
    }

    /// Rebuild the Share dialog's text from the current view — with a thumbnail if the user
    /// wants one.
    ///
    /// ⭐**Wrapped**: this is both the text a person copies out of the dialog and the exact
    /// bytes written to a `.fdn`, so it gets the guidance, the markers and the checksum. The
    /// copy embedded in an exported image stays bare — nobody hand-copies that, and a thumbnail
    /// of an image, inside that image, would be absurd.
    ///
    /// ⚠**`thumb` is appended HERE, not in `view_metadata`**, for exactly that reason.
    pub(crate) fn rebuild_share_text(&mut self) {
        self.share.text = crate::export::wrap_view_text(&self.view_metadata());
    }


    /// Open the Share-location dialog, pre-filled with the current view as `.fdn` text.
    pub(crate) fn open_share(&mut self) {
        self.rebuild_share_text();
        self.share.msg = None;
        self.share.open = true;
    }

    /// Apply the Share dialog's text as a location (hardened: bounded, allow-list parse via
    /// `load_view_metadata`, every field validated/clamped — no paths or code).
    pub(crate) fn apply_share_text(&mut self, ctx: &egui::Context) {
        let t = self.share.text.trim();
        if let Err(why) = location_text_verdict(t) {
            self.share.msg = Some(why);
            return;
        }
        let t = t.to_string();
        // ⭐Checked like File ▸ Open (review finding 7): a forum that changed one digit of a pasted
        // location is exactly what the checksum is for, and this door skipped it. `None` = it did
        // not match, and the prompt asks before anything moves.
        let Some(report) = self.load_view_checked(&t, tr!(dlg_share_title)) else {
            self.share.msg = None;
            return;
        };
        let zoom = fmt_zoom_log2(self.viewport.log2_magnification());
        match report.note() {
            None => {
                self.set_toast(tr!(app_toast_location_loaded, zoom = zoom), ctx);
                self.share.open = false;
            }
            // Keep the dialog open and surface the report rather than silently jumping.
            Some(n) => {
                self.share.msg = Some(tr!(app_share_loaded_note, zoom = zoom, note = n));
            }
        }
    }

    /// Save the Share dialog's text to a `.fdn` file.
    ///
    /// ⭐**The text in the box, which is what the button sits beside** (review finding 13): it
    /// saved the live view whatever the box held, so a friend's pasted location saved as your own.
    /// When the box holds this view (unchanged, or a copy of it) the view is written through the
    /// writer, with its thumbnail; when it holds another location, that location is written as it
    /// is, wrapped if it is bare; when it holds no location, nothing is written and the box's
    /// problem is said.
    pub(crate) fn save_share_file(&mut self) {
        let boxed = self.share.text.trim().to_string();
        let other = if boxed.is_empty() || crate::export::same_view(&boxed, &self.view_metadata()) {
            None
        } else if let Err(why) = location_text_verdict(&boxed) {
            self.share.msg = Some(why);
            return;
        } else {
            Some(boxed)
        };
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_fdn), &["fdn"])
            .set_directory(self.dialog_dir_default())
            .set_file_name("location.fdn")
            .save_file())
        else {
            return;
        };
        self.remember_dir(&path);
        if let Some(text) = other {
            // Wrapped when it is bare (the markers and checksum a copy is checked with); as it is
            // when it already has them, so its checksum still speaks for the text it came with.
            let text = if text.contains(crate::export::VIEW_BEGIN_MARKER) {
                format!("{text}\n")
            } else {
                crate::export::wrap_view_text(&format!("{text}\n"))
            };
            self.share.msg = Some(match fractadyne_state::durable::write_atomic(&path, text.as_bytes()) {
                Ok(()) => tr!(app_share_saved),
                Err(e) => tr!(app_share_save_failed, error = e.to_string()),
            });
            return;
        }

        // ⭐⭐**THE LOCATION LANDS FIRST, ALWAYS.** The thumbnail is an enhancement; the
        // coordinates are the thing the user asked to keep. Writing them before attempting any
        // render means a deep view is saved even if the picture never arrives — nobody has to
        // hope a long process finishes to get their location out of the app.
        //
        // ⛔This ordering exists because the opposite shipped and was reported: the thumbnail
        // was generated INTO the bytes being written, so at 9.98e60205× the app went
        // "(Not Responding)" on Save and nothing reached disk at all.
        // Both writes atomic (review findings 2, B8): the second replaces the first whole or not
        // at all, so a failed thumbnail write leaves the location the first one saved.
        let located = crate::export::wrap_view_text(&self.view_metadata());
        if let Err(e) = fractadyne_state::durable::write_atomic(&path, located.as_bytes()) {
            self.share.msg = Some(tr!(app_share_save_failed, error = e.to_string()));
            return;
        }
        if !self.share.include_thumb {
            self.share.msg = Some(tr!(app_share_saved));
            return;
        }

        // ⭐Now the picture, as a SECOND pass over a file that is already safe. A failure here
        // costs the thumbnail and nothing else, and says so rather than looking like a failed
        // save.
        self.share.msg = Some(tr!(app_share_saved_rendering_thumb));
        let thumb = self
            .gpu
            .clone()
            .and_then(|(d, q)| self.render_view_thumbnail(&d, &q));
        let Some(b64) = thumb else {
            self.share.msg = Some(tr!(app_share_saved_no_thumb));
            return;
        };
        // ⚠Rebuilt through the writer, not patched: the checksum covers the field list, so a
        // thumbnail appended by hand would leave the file reporting itself corrupt.
        let with_thumb = crate::export::wrap_view_text(&format!(
            "{}thumb={b64}\n",
            self.view_metadata()
        ));
        self.share.msg = Some(match fractadyne_state::durable::write_atomic(&path, with_thumb.as_bytes()) {
            Ok(()) => tr!(app_share_saved_with_thumb),
            // The location is still on disk from the first write — say so, precisely.
            Err(e) => tr!(app_share_saved_thumb_failed, error = e.to_string()),
        });
    }

    /// Load a `.fdn` file into the Share dialog's text box (size-bounded; not auto-applied,
    /// so the user can review before jumping).
    pub(crate) fn load_share_file(&mut self) {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_fdn), &["fdn", "txt"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return;
        };
        self.remember_dir(&path);
        // The `.txt` reader for both (bounded, decoded, binary refused): a `.fdn` is text too.
        use crate::txt_location::{read_bounded, read_error_message, shown_path};
        self.share.msg = Some(match read_bounded(&path, SHARE_MAX as u64) {
            Ok(d) => {
                self.share.text = d.text;
                tr!(app_share_loaded_into_box)
            }
            Err(e) => read_error_message(&e, &shown_path(&path)),
        });
    }
}
