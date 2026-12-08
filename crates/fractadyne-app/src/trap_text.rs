//! Orbit-trap outlines from text in a font (coloring plan F4, part 4, its second source beside SVG;
//! TODO.md "Orbit trap shape from text in a chosen font"): each character's glyph contours, laid out
//! on one line by their advances and the font's kerning, then flattened as an SVG drawing's paths
//! are ([`crate::trap_outline::outline_from_subs`]), so the trap measures the distance to the
//! letters' outlines. A view stores the outline, not the font, so it opens the same on a machine
//! without that font.
//!
//! The fonts: the ones the app carries ([`BUILTIN_FONTS`]), or a font file the user picks (TrueType
//! or OpenType; a collection's first face). A file is UNTRUSTED: at most [`MAX_FONT_BYTES`], parsed
//! by `ttf-parser`, which is built for untrusted fonts (bounds-checked, no panics). One glyph a
//! character, left to right, with no shaping: a script whose letters join or reorder draws its
//! isolated forms in the typed order. A character the font has no glyph for, or a glyph with no
//! outline (a color-bitmap emoji), is refused by name; a space only advances.

use crate::trap_outline::{Piece, Sub};
use fractadyne_core::outline::Outline;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

/// Bytes of a font file read.
pub(crate) const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
/// Characters of text.
pub(crate) const MAX_TEXT_CHARS: usize = 64;

/// A font the app carries: its key (`--trap-font`), its name, its file.
pub(crate) struct BuiltinFont {
    pub(crate) key: &'static str,
    pub(crate) name: &'static str,
    bytes: &'static [u8],
}

/// The fonts the app carries, the interface's first (each under the SIL Open Font License, in
/// THIRD-PARTY-NOTICES.md with the interface's use of them).
pub(crate) const BUILTIN_FONTS: [BuiltinFont; 5] = [
    BuiltinFont {
        key: "spline-sans",
        name: "Spline Sans",
        bytes: include_bytes!("../assets/fonts/SplineSans.ttf"),
    },
    BuiltinFont {
        key: "barlow-condensed",
        name: "Barlow Condensed SemiBold",
        bytes: include_bytes!("../assets/fonts/BarlowCondensed-SemiBold.ttf"),
    },
    BuiltinFont {
        key: "barlow-condensed-bold-italic",
        name: "Barlow Condensed Bold Italic",
        bytes: include_bytes!("../assets/fonts/BarlowCondensed-BoldItalic.ttf"),
    },
    BuiltinFont {
        key: "routed-gothic",
        name: "Routed Gothic",
        bytes: include_bytes!("../assets/fonts/RoutedGothic.ttf"),
    },
    BuiltinFont {
        key: "share-tech-mono",
        name: "Share Tech Mono",
        bytes: include_bytes!("../assets/fonts/ShareTechMono.ttf"),
    },
];

/// A font chosen for the text: one the app carries, or a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FontChoice {
    Builtin(usize),
    File(PathBuf),
}

impl Default for FontChoice {
    fn default() -> Self {
        FontChoice::Builtin(0)
    }
}

impl FontChoice {
    /// `--trap-font`'s value: a carried font's key, else a font file's path.
    pub(crate) fn parse(s: &str) -> FontChoice {
        BUILTIN_FONTS
            .iter()
            .position(|f| f.key == s)
            .map_or_else(|| FontChoice::File(PathBuf::from(s)), FontChoice::Builtin)
    }
}

/// A font, read: its name and its bytes.
pub(crate) struct LoadedFont {
    pub(crate) name: String,
    data: Cow<'static, [u8]>,
}

/// The font `choice` names, read: a carried one's bytes, or the file's (its size checked before it
/// is read, and its first face parsed, so a file that is not a font is refused here).
pub(crate) fn load_font(choice: &FontChoice) -> Result<LoadedFont, String> {
    match choice {
        FontChoice::Builtin(i) => {
            let f = BUILTIN_FONTS
                .get(*i)
                .ok_or_else(|| "no such font".to_string())?;
            Ok(LoadedFont {
                name: f.name.to_string(),
                data: Cow::Borrowed(f.bytes),
            })
        }
        FontChoice::File(path) => {
            let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
            if len > MAX_FONT_BYTES {
                return Err(format!("the file is {len} bytes; at most {MAX_FONT_BYTES}"));
            }
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            let name = {
                let face = ttf_parser::Face::parse(&data, 0)
                    .map_err(|e| format!("not a font this can read ({e})"))?;
                face_name(&face)
            };
            let name = name.unwrap_or_else(|| {
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            });
            Ok(LoadedFont {
                name: crate::trap_outline::outline_name(&name),
                data: Cow::Owned(data),
            })
        }
    }
}

/// A face's full name, else its family's: the US English record first (a font may name itself in
/// another language first), else any that reads.
fn face_name(face: &ttf_parser::Face) -> Option<String> {
    let of = |id: u16| {
        let names = || face.names().into_iter().filter(move |n| n.name_id == id);
        names()
            .find(|n| n.language_id == 0x0409)
            .and_then(|n| n.to_string())
            .or_else(|| names().find_map(|n| n.to_string()))
    };
    of(ttf_parser::name_id::FULL_NAME)
        .or_else(|| of(ttf_parser::name_id::FAMILY))
        .filter(|n| !n.trim().is_empty())
}

/// A glyph's contours as subpaths, moved right by `dx` (font units), y flipped down as an SVG's is
/// (the flattening flips it back up).
struct Contours {
    subs: Vec<Sub>,
    cur: Option<Sub>,
    at: [f64; 2],
    dx: f64,
}

impl Contours {
    fn pt(&self, x: f32, y: f32) -> [f64; 2] {
        [self.dx + f64::from(x), -f64::from(y)]
    }
    fn piece(&mut self, piece: Piece, end: [f64; 2]) {
        if let Some(s) = self.cur.as_mut() {
            s.pieces.push(piece);
        }
        self.at = end;
    }
    /// The contour in progress, ended (kept when it has a piece).
    fn end(&mut self) {
        if let Some(s) = self.cur.take() {
            if !s.pieces.is_empty() {
                self.subs.push(s);
            }
        }
    }
}

impl ttf_parser::OutlineBuilder for Contours {
    fn move_to(&mut self, x: f32, y: f32) {
        self.end();
        let p = self.pt(x, y);
        self.cur = Some(Sub {
            start: p,
            pieces: Vec::new(),
            closed: false,
        });
        self.at = p;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.piece(Piece::Line(p), p);
    }
    /// A quadratic as the cubic it is: each control two thirds of the way from its end to `q`.
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (q, p, a) = (self.pt(x1, y1), self.pt(x, y), self.at);
        let toward = |e: [f64; 2]| {
            [
                e[0] + 2.0 / 3.0 * (q[0] - e[0]),
                e[1] + 2.0 / 3.0 * (q[1] - e[1]),
            ]
        };
        self.piece(Piece::Cubic(toward(a), toward(p), p), p);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        self.piece(Piece::Cubic(c1, c2, p), p);
    }
    fn close(&mut self) {
        if let Some(s) = self.cur.as_mut() {
            s.closed = true;
        }
        self.end();
    }
}

/// The kerning between two glyphs, from the font's `kern` table's horizontal pairs (0 without one;
/// a font that kerns only through GPOS is laid out by its advances alone).
fn kerning(face: &ttf_parser::Face, left: ttf_parser::GlyphId, right: ttf_parser::GlyphId) -> f64 {
    let Some(kern) = face.tables().kern else {
        return 0.0;
    };
    kern.subtables
        .into_iter()
        .filter(|s| s.horizontal && !s.variable)
        .find_map(|s| s.glyphs_kerning(left, right))
        .map_or(0.0, f64::from)
}

/// A typed character's glyph in a symbol font (Wingdings, Webdings, Symbol): such a font has no
/// Unicode map, only the Windows symbol encoding's (platform 3, encoding 0), which puts a character's
/// code at U+F020 to U+F0FF (or at the code itself), so "J" is Wingdings' smiling face. `Face::
/// glyph_index` reads the Unicode maps alone. `None` past U+00FF or where the font has none.
fn symbol_glyph(face: &ttf_parser::Face, ch: char) -> Option<ttf_parser::GlyphId> {
    let c = u32::from(ch);
    if c > 0xFF {
        return None;
    }
    face.tables()
        .cmap?
        .subtables
        .into_iter()
        .filter(|s| s.platform_id == ttf_parser::PlatformId::Windows && s.encoding_id == 0)
        .find_map(|s| s.glyph_index(0xF000 + c).or_else(|| s.glyph_index(c)))
}

/// The outline of `text` (its ends' spaces trimmed) in `font`: see the module's notes.
pub(crate) fn text_outline(text: &str, font: &LoadedFont) -> Result<Outline, String> {
    crate::trap_outline::outline_from_subs(&glyph_subs(text, font)?)
}

/// `text`'s glyph contours in `font`, laid out (font units, y down): [`text_outline`]'s first half.
fn glyph_subs(text: &str, font: &LoadedFont) -> Result<Vec<Sub>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("there is no text".into());
    }
    let n = text.chars().count();
    if n > MAX_TEXT_CHARS {
        return Err(format!(
            "the text has {n} characters; at most {MAX_TEXT_CHARS}"
        ));
    }
    let face = ttf_parser::Face::parse(&font.data, 0)
        .map_err(|e| format!("not a font this can read ({e})"))?;
    let mut c = Contours {
        subs: Vec::new(),
        cur: None,
        at: [0.0; 2],
        dx: 0.0,
    };
    let mut prev = None;
    for ch in text.chars() {
        if ch.is_control() {
            return Err("the text has a control character".into());
        }
        let Some(gid) = face.glyph_index(ch).or_else(|| symbol_glyph(&face, ch)) else {
            return Err(format!("{} has no \u{201c}{ch}\u{201d}", font.name));
        };
        if let Some(p) = prev {
            c.dx += kerning(&face, p, gid);
        }
        let drawn = face.outline_glyph(gid, &mut c).is_some();
        c.end();
        if !drawn && !ch.is_whitespace() {
            return Err(format!(
                "{} draws \u{201c}{ch}\u{201d} as a picture, with no outline",
                font.name
            ));
        }
        c.dx += f64::from(face.glyph_hor_advance(gid).unwrap_or(0));
        prev = Some(gid);
    }
    if c.subs.is_empty() {
        return Err("the text has nothing to draw".into());
    }
    Ok(c.subs)
}

/// The outline's name as a view stores it: the text and the font, no words of the interface's.
pub(crate) fn text_outline_name(text: &str, font: &str) -> String {
    crate::trap_outline::outline_name(&format!("\u{201c}{}\u{201d} ({font})", text.trim()))
}

/// `text` in the font `choice` names: the outline and its name, or why there is none (`--trap-text`).
pub(crate) fn text_outline_in(
    text: &str,
    choice: &FontChoice,
) -> Result<(Outline, String), String> {
    let font = load_font(choice)?;
    let o = text_outline(text, &font)?;
    Ok((o, text_outline_name(text, &font.name)))
}

/// Where the system keeps its fonts, for the font file dialog to open in.
fn system_font_dir() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        std::env::var_os("WINDIR")
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
            .join("Fonts")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/System/Library/Fonts")
    } else {
        PathBuf::from("/usr/share/fonts")
    };
    dir.is_dir().then_some(dir)
}

/// The outline of a text and font, with its name, or why there is none.
type Made = Result<(Outline, String), String>;

/// The Text… window's state: the text, the font, the file picked (read once) and the outline of
/// what is shown, with what it was made from.
#[derive(Default)]
pub(crate) struct TrapTextDialog {
    pub(crate) open: bool,
    pub(crate) text: String,
    pub(crate) font: FontChoice,
    file: Option<(PathBuf, Result<Arc<LoadedFont>, String>)>,
    preview: Option<(String, FontChoice, Made)>,
}

impl TrapTextDialog {
    /// Open the window, with an example to start from the first time.
    pub(crate) fn open_it(&mut self) {
        if self.text.is_empty() {
            self.text = "Fd".into();
        }
        self.open = true;
    }

    /// The outline of the text and font shown, made again when either changed.
    fn refresh(&mut self) {
        if self
            .preview
            .as_ref()
            .is_some_and(|(t, f, _)| *t == self.text && *f == self.font)
        {
            return;
        }
        let made = match &self.font {
            FontChoice::Builtin(_) => load_font(&self.font).map(Arc::new),
            FontChoice::File(path) => {
                if self.file.as_ref().map(|(p, _)| p) != Some(path) {
                    self.file = Some((path.clone(), load_font(&self.font).map(Arc::new)));
                }
                self.file
                    .as_ref()
                    .map_or_else(|| Err(String::new()), |(_, r)| r.clone())
            }
        }
        .and_then(|font| {
            text_outline(&self.text, &font).map(|o| (o, text_outline_name(&self.text, &font.name)))
        });
        self.preview = Some((self.text.clone(), self.font.clone(), made));
    }

    /// The font's name in the list: a carried font's, or the file's.
    fn font_label(&self, choice: &FontChoice) -> String {
        match choice {
            FontChoice::Builtin(i) => BUILTIN_FONTS
                .get(*i)
                .map_or_else(String::new, |f| f.name.to_string()),
            FontChoice::File(path) => match &self.file {
                Some((p, Ok(f))) if p == path => f.name.clone(),
                _ => path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            },
        }
    }
}

/// The outline drawn to fit `rect`, centered, y up.
fn paint_outline(painter: &egui::Painter, rect: egui::Rect, o: &Outline, stroke: egui::Stroke) {
    let scale = 0.5 * rect.width().min(rect.height()) * 0.95;
    let at = |x: f64, y: f64| {
        egui::pos2(
            rect.center().x + x as f32 * scale,
            rect.center().y - y as f32 * scale,
        )
    };
    for s in o.segments() {
        painter.line_segment([at(s[0], s[1]), at(s[2], s[3])], stroke);
    }
}

impl crate::FractadyneApp {
    /// Text…: type text and pick a font; its outline, previewed, becomes the view's trap outline.
    pub(crate) fn draw_trap_text_dialog(&mut self, ctx: &egui::Context) {
        if !self.trap_text_dialog.open {
            return;
        }
        self.trap_text_dialog.refresh();
        let (mut open, mut close, mut use_it, mut pick) = (true, false, false, false);
        let d = &mut self.trap_text_dialog;
        egui::Window::new(tr!(trap_text_title))
            .id(egui::Id::new("fractadyne.trap-text"))
            .open(&mut open)
            .default_width(380.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(egui::RichText::new(tr!(trap_text_intro)).weak());
                ui.add_space(6.0);
                egui::Grid::new("trap-text-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr!(trap_text_text));
                        ui.add(
                            egui::TextEdit::singleline(&mut d.text)
                                .char_limit(MAX_TEXT_CHARS)
                                .desired_width(240.0),
                        );
                        ui.end_row();
                        ui.label(tr!(trap_text_font));
                        ui.horizontal(|ui| {
                            let shown = d.font_label(&d.font);
                            let mut chosen = d.font.clone();
                            egui::ComboBox::from_id_salt("trap-text-font")
                                .selected_text(shown)
                                .width(170.0)
                                .show_ui(ui, |ui| {
                                    for (i, f) in BUILTIN_FONTS.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut chosen,
                                            FontChoice::Builtin(i),
                                            f.name,
                                        );
                                    }
                                    if let Some((path, _)) = &d.file {
                                        let file = FontChoice::File(path.clone());
                                        let label = d.font_label(&file);
                                        ui.selectable_value(&mut chosen, file, label);
                                    }
                                });
                            d.font = chosen;
                            pick = ui
                                .button(tr!(trap_text_font_file))
                                .on_hover_text(tr!(trap_text_font_file_hover))
                                .clicked();
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(360.0, 140.0), egui::Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(
                    rect,
                    egui::CornerRadius::same(3),
                    ui.visuals().extreme_bg_color,
                );
                let stroke = egui::Stroke::new(1.0_f32, ui.visuals().strong_text_color());
                match d.preview.as_ref().map(|p| &p.2) {
                    Some(Ok((o, _))) => {
                        paint_outline(&painter, rect.shrink(8.0), o, stroke);
                        ui.label(
                            egui::RichText::new(tr!(trap_text_lines, segments = o.segment_count()))
                                .small()
                                .weak(),
                        );
                    }
                    Some(Err(why)) => {
                        ui.label(
                            egui::RichText::new(tr!(trap_text_refused, reason = why.clone()))
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                    None => {}
                }
                ui.separator();
                let ok = matches!(d.preview.as_ref().map(|p| &p.2), Some(Ok(_)));
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                        close = true;
                    }
                    ui.add_enabled_ui(ok, |ui| {
                        if crate::theme::confirm_button(ui, &tr!(trap_text_use))
                            .on_hover_text(tr!(trap_text_use_hover))
                            .clicked()
                        {
                            use_it = true;
                        }
                    });
                });
            });
        if pick {
            let mut dialog = rfd::FileDialog::new()
                .add_filter(tr!(trap_text_font_filter), &["ttf", "otf", "ttc", "otc"]);
            if let Some(dir) = system_font_dir() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(path) = crate::diag::modal(|| dialog.pick_file()) {
                self.trap_text_dialog.font = FontChoice::File(path);
            }
        }
        if use_it {
            if let Some((_, _, Ok((o, name)))) = self.trap_text_dialog.preview.clone() {
                let n = o.segment_count();
                crate::diag::log_line(
                    "trap",
                    &format!(
                        "trap outline from text {name}: {n} segments, longest cell list {}",
                        o.longest_cell()
                    ),
                );
                self.coloring.set_outline(Some(o), name.clone());
                self.set_toast(tr!(trap_outline_loaded, name = name, segments = n), ctx);
                close = true;
            }
        }
        self.trap_text_dialog.open = open && !close;
    }
}

#[cfg(test)]
#[path = "../tests/unit/trap_text/tests.rs"]
mod tests;
