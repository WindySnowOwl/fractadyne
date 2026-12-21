//! Palette import and export (`.map`, `.ugr`, `.ase`, `.ggr`).

use super::*;

impl FractadyneApp {
    /// The custom gradient as a [`Gradient`](fractadyne_color::segment::Gradient), for the editor's
    /// preview bar. Falls back to the selected preset when the editor is empty, so the preview
    /// shows what would actually render.
    /// Import a Fractint / Kalles Fraktaler `.map` palette from disk. Returns whether it applied.
    ///
    /// ⭐It lands as **bands** (`custom_palette_flat`), which is what the format means: a lookup
    /// table indexed by iteration count with no interpolation between entries. The checkbox beside
    /// the button smooths it if the user wants a ramp out of the same colors - but that is their
    /// call, taken after seeing the faithful version, not a default this code makes for them.
    ///
    /// ⚠The 6-bit VGA case (`vga_6bit`) is REPORTED, never rescaled: Fractint's files carry
    /// 0-63 written out x4, so their white is 252, and Fractint's own images carry the same 252.
    /// See `fractadyne_color::import::MapPalette`.
    pub(crate) fn import_map_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_map), &["map"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        // A `.map` is at most 256 short lines; anything far larger is not one, and checking the
        // size before reading keeps a mistaken pick from being an out-of-memory.
        const MAP_MAX: u64 = 64 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= MAP_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_map_too_large))),
            Err(e) => Err(e),
        };
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                self.coloring.paste_open = true;
                return false;
            }
        };
        match fractadyne_color::import::parse_map(&text) {
            Ok(m) => {
                let n = m.colors.len();
                // Positions are recorded evenly even though the banded reading ignores them, so
                // unticking "Hard bands" yields the sensible smooth gradient rather than a pile
                // of stops at zero.
                self.coloring.custom_palette = m
                    .colors
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                        [pos, c[0], c[1], c[2]]
                    })
                    .collect();
                self.coloring.custom_palette_flat = true;
                self.rebuild_segments_from_palette();
                let name =
                    path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                self.coloring.paste_msg = Some(if m.vga_6bit {
                    tr!(app_gradient_map_imported_vga, count = n, file = name)
                } else {
                    tr!(app_gradient_map_imported, count = n, file = name)
                });
                self.coloring.paste_open = true;
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_map_invalid, error = e.to_string()));
                self.coloring.paste_open = true;
                false
            }
        }
    }

    /// Import an Ultra Fractal `.ugr`. Returns whether a palette was applied straight away.
    ///
    /// ⭐**A `.ugr` holds many named gradients**, so a single file rarely means a single palette:
    /// one gradient applies immediately, several open a picker. Loading "the" gradient would
    /// silently choose one of dozens.
    pub(crate) fn import_ugr_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ugr), &["ugr"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        // A .ugr is text and a large collection can legitimately be a few hundred KB.
        const UGR_MAX: u64 = 4 * 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= UGR_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ugr_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        self.coloring.ugr_choices.clear();
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        self.coloring.ugr_file =
            path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        match fractadyne_color::import::parse_ugr(&text) {
            Ok(gs) => {
                let n = gs.len();
                if n == 1 {
                    self.apply_ugr_gradient(&gs[0]);
                    self.coloring.paste_msg = Some(tr!(
                        app_gradient_ugr_imported,
                        name = gs[0].name.as_str(),
                        file = self.coloring.ugr_file.as_str()
                    ));
                    true
                } else {
                    self.coloring.ugr_choices = gs;
                    self.coloring.paste_msg = Some(tr!(
                        app_gradient_ugr_pick,
                        file = self.coloring.ugr_file.as_str(),
                        count = n
                    ));
                    false
                }
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ugr_invalid, error = e.to_string()));
                false
            }
        }
    }

    /// Apply one parsed `.ugr` gradient as the custom palette.
    ///
    /// It lands as STOPS, not bands: unlike a `.map`, a UF gradient interpolates between its
    /// control points. `to_gradient` has already mapped `index / 399` and applied `rotation`, and
    /// `to_stops` carries any hard edge back as a duplicate position.
    pub(crate) fn apply_ugr_gradient(&mut self, g: &fractadyne_color::import::UgrGradient) {
        self.coloring.custom_palette = g
            .to_gradient()
            .to_stops()
            .into_iter()
            .map(|(pos, c)| [pos, c[0], c[1], c[2]])
            .collect();
        self.coloring.custom_palette_flat = false;
        self.rebuild_segments_from_palette();
        self.coloring.use_custom_palette = true;
        self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
    }

    /// Import an Adobe `.ase` swatch list. Returns whether it applied.
    ///
    /// A swatch list carries no positions and no interpolation semantics, so it lands as evenly
    /// spaced stops with linear blending — a choice made here, not in the file.
    ///
    /// ⚠Binary, and read as bytes: `read_to_string` would reject it as invalid UTF-8.
    pub(crate) fn import_ase_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ase), &["ase"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        const ASE_MAX: u64 = 4 * 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= ASE_MAX => std::fs::read(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ase_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        let bytes = match read {
            Ok(b) => b,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        match fractadyne_color::import::parse_ase(&bytes) {
            Ok(colors) => {
                let n = colors.len();
                let used = fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
                let m = used.len();
                self.coloring.custom_palette = used
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let pos = if m > 1 { i as f32 / (m - 1) as f32 } else { 0.0 };
                        [pos, c[0], c[1], c[2]]
                    })
                    .collect();
                self.coloring.custom_palette_flat = false;
                self.rebuild_segments_from_palette();
                self.coloring.use_custom_palette = true;
                self.coloring.paste_msg = Some(if n > m {
                    tr!(app_gradient_ase_imported_some, used = m, total = n)
                } else {
                    tr!(app_gradient_ase_imported, count = n)
                });
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ase_invalid, error = e.to_string()));
                false
            }
        }
    }

    /// Export the current gradient as a GIMP `.ggr` file — "save and share".
    ///
    /// ⭐**`.ggr` and not a format of our own.** The segment model was taken FROM GIMP, so this
    /// loses nothing a `.ggr` can hold, and the file opens in GIMP, Krita and Inkscape as well as
    /// coming back in here. A private format would make "share" mean "share with yourself".
    /// ⚠**It says when it approximated.** Bézier segments a user has actually bent have no `.ggr`
    /// number; those are written as linear and the toast names how many. A silent flatten is the
    /// failure this whole area was designed to avoid.
    pub(crate) fn export_ggr_palette(&mut self) -> bool {
        let Some(g) = self.editable_gradient() else {
            self.coloring.paste_msg = Some(tr!(app_gradient_nothing_to_save));
            self.coloring.paste_open = true;
            return false;
        };
        let stem: String = {
            let name = self.coloring.gradient_name.trim();
            let name = if name.is_empty() { "gradient" } else { name };
            // ⚠A name reaches this from a free-text field; anything a path separator could use is
            // replaced rather than escaped, so the suggested filename cannot walk out of the folder
            // the user chose.
            name.chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
                .collect()
        };
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ggr), &["ggr"])
            .set_file_name(format!("{stem}.ggr"))
            .set_directory(self.dialog_dir_default())
            .save_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        let mut g = g;
        g.name = if self.coloring.gradient_name.trim().is_empty() {
            stem.clone()
        } else {
            self.coloring.gradient_name.trim().to_string()
        };
        let lossy = fractadyne_color::segment::ggr_lossy_segments(&g);
        let text = fractadyne_color::segment::write_ggr(&g);
        self.coloring.paste_open = true;
        match std::fs::write(&path, text) {
            Ok(()) => {
                let where_ = path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                self.coloring.paste_msg = Some(if lossy == 0 {
                    tr!(app_gradient_ggr_saved, file = where_)
                } else {
                    tr!(app_gradient_ggr_saved_lossy, file = where_, count = lossy)
                });
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(
                    app_gradient_write_failed,
                    path = path.display().to_string(),
                    error = e.to_string()
                ));
                false
            }
        }
    }

    /// Import a GIMP `.ggr` gradient. Returns whether it applied.
    ///
    /// ⭐**The only importer that loses nothing**: `.ggr` is the format the segment model was taken
    /// from, so its midpoints, blend curves and HSV sweeps arrive verbatim. That is also why it
    /// stores into `custom_segments` rather than `custom_palette` — a stop list cannot hold any of
    /// the three, and persisting it as stops would flatten every one on the first restart.
    pub(crate) fn import_ggr_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ggr), &["ggr"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        const GGR_MAX: u64 = 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= GGR_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ggr_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        match fractadyne_color::import::parse_ggr(&text) {
            Ok(g) => {
                let n = g.segments.len();
                let name = if g.name.is_empty() {
                    path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned())
                } else {
                    g.name.clone()
                };
                self.set_custom_segments(&g);
                self.coloring.paste_msg =
                    Some(tr!(app_gradient_ggr_imported, name = name, count = n));
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ggr_invalid, error = e.to_string()));
                false
            }
        }
    }
}
