//! Color ▸ Browse palettes…: every palette over the current view, side by side, filtered by tag,
//! with the tags of the palette in use — and, for one of the user's saved gradients, a way to give
//! it tags of their own.
//!
//! ⭐**The thumbnails are the view, recolored, not re-rendered.** `fractadyne_gpu::atlas` colors
//! the main view's iteration texture through each palette into one atlas, so a thumbnail shows what
//! choosing that palette would show, at any depth, for one small color pass each. They are redrawn
//! when the view's picture or its coloring changes (`atlas::view_picture`, `chosen_color_sig`), paced
//! while a view refines, only from a whole picture, and not at all once it has settled. Each redraw
//! is a few thumbnails at a time, those on screen first, so it never holds up the app
//! ([`SheetFill`]); one not drawn yet shows its palette as a strip.
//!
//! Resting the pointer on a thumbnail previews it on the view, exactly as the palette lists do
//! (`crate::palette_preview`): the browser reports itself as an open picker while it is shown.
//!
//! In the dual view the thumbnails can show either pane, or both side by side ([`BrowserPanes`]):
//! each pane is its own view with its own iteration texture, so each gets its own atlas.
//!
//! It chooses the outside's palette, or, opened from the panel's Inside palette row while the
//! orbit trap colors the inside, the INSIDE's ([`BrowserTarget`]): each thumbnail then keeps the
//! view's outside and puts the palette inside the set (`atlas::render_inside_palette_atlas`). The
//! inside's palette is a built-in preset or the outside's own, so it lists the presets and a "Same
//! as outside" choice, and previews through the inside's own picker preview.

use crate::palette_preview::{InsideRow, PaletteRow};
use crate::ui::sheet_fill::SheetFill;
use fractadyne_color::tags::{self, TagGroup, TAGS};
use fractadyne_gpu::atlas::{self, AtlasCell, AtlasPalette, PaletteAtlas};

/// Thumbnail width on screen, in points.
const THUMB_W: f32 = 140.0;
/// Space between thumbnails, and the height of the name under one.
const GAP: f32 = 10.0;
const NAME_H: f32 = 18.0;
/// The filter rows: groups that share a row, short ones paired so the filters take five rows.
const FILTER_ROWS: [&[TagGroup]; 5] = [
    &[TagGroup::Colour],
    &[TagGroup::Temperature, TagGroup::Energy],
    &[TagGroup::Brightness, TagGroup::Shape],
    &[TagGroup::Theme],
    &[TagGroup::Purpose],
];
/// A thumbnail's width in the atlas, in texels: more than it is shown at, so egui's linear filter
/// averages the color pass's point samples instead of showing their aliasing.
const CELL_W: u32 = 320;

/// Cell size and columns for an atlas of `n` thumbnails of `cell` texels within a `max`-texel
/// texture. About as many columns as rows, so the atlas stays near square: eight fixed columns
/// made 190 presets a strip 24 cells tall, past an 8192-texel limit once the view is tall. The
/// cell shrinks, keeping its shape, only when even a square atlas would not fit.
pub(crate) fn atlas_layout(n: u32, cell: [u32; 2], max: u32) -> ([u32; 2], u32) {
    let n = n.max(1);
    let (w, h) = (cell[0].max(1) as f64, cell[1].max(1) as f64);
    let cols = ((n as f64 * h / w).sqrt().ceil() as u32).clamp(1, n);
    let rows = n.div_ceil(cols);
    let fit = (max as f64 / (cols as f64 * w)).min(max as f64 / (rows as f64 * h)).min(1.0);
    let shrink = |v: f64| ((v * fit).floor() as u32).max(1);
    ([shrink(w), shrink(h)], cols)
}
/// Shortest time between two redraws while the view keeps changing under the browser.
const REDRAW_PACE: std::time::Duration = std::time::Duration::from_millis(400);
/// How often to look again whether a view's picture is whole, for thumbnails that wait for it.
pub(crate) const NOT_WHOLE_POLL: std::time::Duration = std::time::Duration::from_millis(50);
/// The longest tag a user may type.
const MAX_TAG_CHARS: usize = 32;

/// What the browser chooses: the outside's palette, or the inside's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum BrowserTarget {
    #[default]
    Outside,
    /// The inside's palette, while the orbit trap colors the inside (`interior_palette`).
    Inside,
}

/// Which panes of the dual view the thumbnails show. Outside the dual view there is one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum BrowserPanes {
    /// The parameter plane (the left pane, view 0).
    Set,
    /// The Julia set (the right pane, view 1).
    Julia,
    /// Both, side by side, as the screen shows them.
    #[default]
    Both,
}

impl BrowserPanes {
    /// The views a thumbnail shows, left to right: in the dual view as chosen, else the one view.
    pub(crate) fn views(self, dual: bool) -> &'static [usize] {
        match (dual, self) {
            (false, _) | (true, BrowserPanes::Set) => &[0],
            (true, BrowserPanes::Julia) => &[1],
            (true, BrowserPanes::Both) => &[0, 1],
        }
    }
}

#[derive(Default)]
pub(crate) struct PaletteBrowser {
    pub(crate) open: bool,
    /// Tag ids every palette shown must carry.
    pub(crate) filter: Vec<String>,
    /// Which panes of the dual view the thumbnails show.
    pub(crate) panes: BrowserPanes,
    /// Whether it chooses the outside's palette or the inside's ([`PaletteBrowser::open_for`]).
    pub(crate) target: BrowserTarget,
    /// One atlas per view (the dual view's two panes), which of its thumbnails are drawn, what its
    /// round of them was begun for (`AtlasKey`), and when.
    atlas: [Option<PaletteAtlas>; 2],
    pub(crate) fill: [SheetFill; 2],
    drawn_for: [Option<AtlasKey>; 2],
    drawn_at: [Option<std::time::Instant>; 2],
    /// The thumbnails on screen as the window was last laid out.
    on_screen: Vec<usize>,
    /// The tag being typed for a saved gradient.
    new_tag: String,
    /// The measured tags of each saved gradient, and the library they were measured for.
    saved_measured: Option<(u64, Vec<Vec<&'static str>>)>,
    /// Frames the window has been open: in its first, the grid scrolls to the palette in use.
    open_frames: u32,
}

impl PaletteBrowser {
    /// Close the window so that opening it again starts as a first opening (the grid scrolls to the
    /// palette in use): the UI test closes and reopens it within one frame, which the window's own
    /// close path never sees.
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.open_frames = 0;
    }

    /// Open it to choose `target`'s palette. A change of target starts as a first opening, so the
    /// grid scrolls to the palette in use for it.
    pub(crate) fn open_for(&mut self, target: BrowserTarget) {
        if self.target != target {
            self.open_frames = 0;
        }
        self.target = target;
        self.open = true;
    }
}

/// Everything a drawn atlas depends on.
#[derive(Clone, Copy, PartialEq, Eq)]
struct AtlasKey {
    picture: u64,
    colouring: u64,
    /// The saved gradients' colors, in order (`palettes_sig`).
    palettes: u64,
    cell: [u32; 2],
    target: BrowserTarget,
}

impl AtlasKey {
    /// Whether an atlas drawn for `other` holds the same palettes in the same places: its pictures
    /// are then out of date, but still each thumbnail's own.
    fn same_cells(&self, other: &AtlasKey) -> bool {
        AtlasKey { picture: self.picture, colouring: self.colouring, ..*other } == *self
    }
}

/// One palette in the browser: its row (what the preview and the lists call it), its name, its
/// tags, and whether the user can change them.
struct Entry {
    row: PaletteRow,
    name: String,
    tags: Vec<String>,
}

/// A tag's name in the interface language; a user's own tag is shown as they typed it.
pub(crate) fn tag_label(id: &str) -> String {
    match id {
        "reds" => tr!(tag_reds),
        "oranges" => tr!(tag_oranges),
        "yellows" => tr!(tag_yellows),
        "greens" => tr!(tag_greens),
        "blues" => tr!(tag_blues),
        "purples" => tr!(tag_purples),
        "pinks" => tr!(tag_pinks),
        "browns" => tr!(tag_browns),
        "neutrals" => tr!(tag_neutrals),
        "warm" => tr!(tag_warm),
        "cool" => tr!(tag_cool),
        "calm" => tr!(tag_calm),
        "lively" => tr!(tag_lively),
        "frantic" => tr!(tag_frantic),
        "dark" => tr!(tag_dark),
        "light" => tr!(tag_light),
        "pastel" => tr!(tag_pastel),
        "vivid" => tr!(tag_vivid),
        "smooth" => tr!(tag_smooth),
        "banded" => tr!(tag_banded),
        "single-hue" => tr!(tag_single_hue),
        "rainbow" => tr!(tag_rainbow),
        "holidays" => tr!(tag_holidays),
        "seasons" => tr!(tag_seasons),
        "nature" => tr!(tag_nature),
        "retro" => tr!(tag_retro),
        "art" => tr!(tag_art),
        "materials" => tr!(tag_materials),
        "science" => tr!(tag_science),
        "food" => tr!(tag_food),
        "minerals" => tr!(tag_minerals),
        "plants" => tr!(tag_plants),
        "animals" => tr!(tag_animals),
        "biomes" => tr!(tag_biomes),
        "places" => tr!(tag_places),
        "analytical" => tr!(tag_analytical),
        "aesthetic" => tr!(tag_aesthetic),
        own => own.to_string(),
    }
}

fn group_label(g: TagGroup) -> String {
    match g {
        TagGroup::Colour => tr!(tag_group_color),
        TagGroup::Temperature => tr!(tag_group_temperature),
        TagGroup::Energy => tr!(tag_group_energy),
        TagGroup::Brightness => tr!(tag_group_brightness),
        TagGroup::Shape => tr!(tag_group_shape),
        TagGroup::Theme => tr!(tag_group_theme),
        TagGroup::Purpose => tr!(tag_group_purpose),
    }
}

/// What a typed tag is stored as: a vocabulary tag when it names one (by id or by its name in the
/// interface language, case ignored), else the user's own words, trimmed, single-spaced, and cut to
/// [`MAX_TAG_CHARS`]. `None` for nothing.
pub(crate) fn normalize_user_tag(typed: &str) -> Option<String> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let s: String = words.join(" ").chars().filter(|c| !c.is_control()).take(MAX_TAG_CHARS).collect();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    TAGS.iter()
        .find(|d| d.id == lower || tag_label(d.id).to_lowercase() == lower)
        .map(|d| d.id.to_string())
        .or(Some(s))
}

/// Does `tags` hold every one of `filter`?
pub(crate) fn passes(tags: &[String], filter: &[String]) -> bool {
    filter.iter().all(|f| tags.iter().any(|t| t.eq_ignore_ascii_case(f)))
}

impl crate::FractadyneApp {
    /// A signature of the saved gradient library: names, segments and tags.
    fn library_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for g in &self.saved_gradients {
            g.name.hash(&mut h);
            format!("{:?}", g.segment).hash(&mut h);
            g.tags.hash(&mut h);
        }
        h.finish()
    }

    /// A signature of the saved gradients' colors, in their order: what their thumbnails depend on
    /// (not their names or tags, so giving one a tag redraws nothing).
    fn palettes_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for g in &self.saved_gradients {
            format!("{:?}", g.segment).hash(&mut h);
        }
        h.finish()
    }

    /// Every palette the browser lists, built-in first, then the user's saved gradients.
    fn browser_entries(&mut self) -> Vec<Entry> {
        let sig = self.library_sig();
        if self.palette_browser.saved_measured.as_ref().map(|(s, _)| *s) != Some(sig) {
            let measured = self
                .saved_gradients
                .iter()
                .map(|g| tags::computed_tags(&crate::segments_to_gradient(&g.name, &g.segment)))
                .collect();
            self.palette_browser.saved_measured = Some((sig, measured));
        }
        let measured = &self.palette_browser.saved_measured.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        let mut out: Vec<Entry> = fractadyne_color::PRESETS
            .iter()
            .enumerate()
            .map(|(i, p)| Entry {
                row: PaletteRow::Preset(i),
                name: p.name.to_string(),
                tags: tags::preset_tags(i).iter().map(|t| t.to_string()).collect(),
            })
            .collect();
        for (j, g) in self.saved_gradients.iter().enumerate() {
            let mut t: Vec<String> = measured.get(j).map(|m| m.iter().map(|s| s.to_string()).collect()).unwrap_or_default();
            for own in &g.tags {
                if !t.iter().any(|x| x.eq_ignore_ascii_case(own)) {
                    t.push(own.clone());
                }
            }
            out.push(Entry { row: PaletteRow::Saved(j), name: g.name.clone(), tags: t });
        }
        // The inside's palette is a preset: the user's saved gradients are not choices for it.
        if self.palette_browser.target == BrowserTarget::Inside {
            out.retain(|e| matches!(e.row, PaletteRow::Preset(_)));
        }
        out
    }

    /// How many palettes the browser lists: the presets, then (for the outside) the saved ones, in
    /// the order `browser_entries` gives them.
    fn browser_len(&self) -> usize {
        let saved = if self.palette_browser.target == BrowserTarget::Outside { self.saved_gradients.len() } else { 0 };
        fractadyne_color::PRESETS.len() + saved
    }

    /// The baked table of palette `k` of them, as choosing it would color the view: with the
    /// palette's brightness, contrast and saturation (`bake_palette`).
    fn browser_lut(&self, k: usize) -> Option<AtlasPalette> {
        let gradient = match fractadyne_color::PRESETS.get(k) {
            Some(p) => fractadyne_color::segment::Gradient::from_stops(p.name, p.stops),
            None => {
                let g = self.saved_gradients.get(k - fractadyne_color::PRESETS.len())?;
                crate::segments_to_gradient(&g.name, &g.segment)
            }
        };
        let l = self.bake_palette(&gradient);
        Some(AtlasPalette { lut: l.entries, smooth: l.smooth })
    }

    /// Whether the orbit trap, the period (D3) or the distance (G1) colors the inside, so the browser
    /// can choose the inside's palette.
    pub(crate) fn browser_inside_available(&self) -> bool {
        matches!(
            self.coloring.interior_of(self.coloring.color_method),
            crate::InteriorMode::Trap | crate::InteriorMode::Period | crate::InteriorMode::Distance
        )
    }

    /// Can the thumbnails show this view? Not a Game of Life or an L-system, which draw through
    /// their own renderers: their palettes are shown as strips.
    fn browser_can_thumbnail(&self) -> bool {
        !matches!(self.fractal, crate::FractalKind::Life | crate::FractalKind::LSystem)
    }

    /// The views the thumbnails show now, left to right.
    fn browser_views(&self) -> &'static [usize] {
        self.palette_browser.panes.views(self.dual)
    }

    /// View `v`'s height over its width: each pane of the dual view has its own.
    fn browser_aspect(&self, v: usize) -> f64 {
        let vp = if v == 1 { &self.julia_viewport } else { &self.viewport };
        (vp.height_px / vp.width_px.max(1.0)).clamp(0.2, 5.0)
    }

    /// The views whose thumbnails are all drawn, for the UI test.
    pub(crate) fn browser_drawn_views(&self) -> Vec<usize> {
        let b = &self.palette_browser;
        (0..2).filter(|v| b.atlas[*v].is_some() && !b.fill[*v].busy(&b.on_screen)).collect()
    }

    /// Whether the browser has thumbnails of view `v` to draw now ([`Self::thumbnails_due`]).
    pub(crate) fn browser_due(&self, v: usize, now: u64) -> bool {
        let b = &self.palette_browser;
        b.open && self.browser_views().contains(&v) && b.atlas[v].is_some() && b.fill[v].due(&b.on_screen, now)
    }

    /// Whether thumbnails are still being drawn.
    pub(crate) fn browser_filling(&self) -> bool {
        let b = &self.palette_browser;
        b.open && (0..2).any(|v| b.atlas[v].is_some() && b.fill[v].busy(&b.on_screen))
    }

    /// The thumbnails on screen as the window was last laid out, for the UI test.
    pub(crate) fn browser_on_screen(&self) -> &[usize] {
        &self.palette_browser.on_screen
    }

    /// For the UI test: thumbnail `k` of view `v` as its atlas holds it now, up to date or not: its
    /// size and RGBA8 texels.
    pub(crate) fn browser_cell(&self, v: usize, k: usize) -> Option<([u32; 2], Vec<u8>)> {
        let (rs, a) = (self.render_state.as_ref()?, self.palette_browser.atlas[v].as_ref()?);
        Some((a.cell, atlas::read_cell(rs, a, k)?))
    }

    /// For the UI test: thumbnail `k` of view `v` as its atlas holds it, and palette `of` drawn
    /// alone and undivided in its place in an atlas laid out the same. Both RGBA8. `None` if the
    /// thumbnail is out of date: on a slow card those off the screen can be ([`SheetFill`]).
    /// ⚠In its place: drawn in the corner of another atlas, 0 to 48 of a thumbnail's 155840 pixels
    /// came out different (the position a pixel reads is rounded with its place in the atlas).
    pub(crate) fn browser_cell_and_alone(&self, v: usize, k: usize, of: usize) -> Option<(Vec<u8>, Vec<u8>)> {
        let (rs, a) = (self.render_state.as_ref()?, self.palette_browser.atlas[v].as_ref()?);
        if !self.palette_browser.fill[v].current(k) {
            return None;
        }
        let held = atlas::read_cell(rs, a, k)?;
        let palette = self.browser_lut(of)?;
        let mut probe = atlas::new_atlas(rs, a.count, a.cell, a.cols, None).ok()?;
        let cells = [(k, AtlasCell { palette: &palette, coloring: None, inside: None })];
        let alone = atlas::draw_cells_by(rs, v as u32, &mut probe, &cells, a.cell[1]).ok().and_then(|()| atlas::read_cell(rs, &probe, k));
        atlas::free_palette_atlas(rs, probe);
        Some((held, alone?))
    }

    /// Let go of every atlas.
    fn free_browser_atlases(&mut self) {
        let rs = self.render_state.clone();
        for v in 0..2 {
            if let (Some(a), Some(rs)) = (self.palette_browser.atlas[v].take(), rs.as_ref()) {
                atlas::free_palette_atlas(rs, a);
            }
            self.palette_browser.drawn_for[v] = None;
        }
    }

    /// Begin a round of each shown view's thumbnails when what they show has changed, at most every
    /// [`REDRAW_PACE`], and draw the next batch of them; free the atlas of a view no longer shown.
    fn refresh_palette_atlas(&mut self, ctx: &egui::Context) {
        let Some(rs) = self.render_state.clone() else { return };
        if !self.browser_can_thumbnail() {
            self.free_browser_atlases();
            return;
        }
        let views = self.browser_views();
        for v in 0..2 {
            if !views.contains(&v) {
                if let Some(a) = self.palette_browser.atlas[v].take() {
                    atlas::free_palette_atlas(&rs, a);
                }
                self.palette_browser.drawn_for[v] = None;
            }
        }
        let mut ready = [false; 2];
        for &v in views {
            let Some((picture, working)) = self.sheet_source(&rs, v) else { continue };
            ready[v] = self.palette_browser.fill[v].ready(picture.whole, working);
            // The first round makes the atlas, whatever the view holds: its thumbnails wait, not the round.
            if ready[v] || self.palette_browser.atlas[v].is_none() {
                self.begin_browser_round(ctx, &rs, v, picture.id);
            }
        }
        let now = crate::app_micros();
        // What is on screen is known from the window's second frame.
        if self.palette_browser.open_frames > 0 && !self.thumbnails_out(&rs.device) {
            let b = &self.palette_browser;
            let held = || views.iter().copied().filter(|v| ready[*v] && b.atlas[*v].is_some());
            // Every view's on screen before any other.
            let next = held()
                .find(|v| b.fill[*v].wants(&b.on_screen))
                .or_else(|| held().find(|v| !b.fill[*v].next(&b.on_screen, now).is_empty()));
            if let Some(v) = next {
                self.draw_browser_batch(&rs, v, now);
            }
        }
        let b = &self.palette_browser;
        for v in views.iter().filter(|v| b.atlas[**v].is_some()) {
            if ready[*v] {
                b.fill[*v].keep_going(&b.on_screen, now, ctx);
            } else if b.fill[*v].due(&b.on_screen, now) {
                crate::diag::repaint_after(ctx, NOT_WHOLE_POLL);
            }
        }
    }

    /// Begin a round of view `v`'s thumbnails if what they show has changed since the last one, and
    /// that was [`REDRAW_PACE`] ago.
    fn begin_browser_round(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState, v: usize, picture: u64) {
        let aspect = self.browser_aspect(v);
        let cell = [CELL_W, ((CELL_W as f64) * aspect).round().max(8.0) as u32];
        let target = self.palette_browser.target;
        let key = AtlasKey { picture, colouring: self.chosen_color_sig(v), palettes: self.palettes_sig(), cell, target };
        let last = self.palette_browser.drawn_for[v];
        if last == Some(key) {
            return;
        }
        if let Some(at) = self.palette_browser.drawn_at[v] {
            let since = at.elapsed();
            let b = &mut self.palette_browser;
            if let Some(a) = b.atlas[v].as_ref().filter(|_| since < REDRAW_PACE) {
                // The round under way goes on, drawn from what the view is now.
                b.fill[v].changed(atlas::cell_texels(rs, v as u32, a.cell));
                crate::diag::repaint_after(ctx, REDRAW_PACE - since);
                return;
            }
        }
        let count = self.browser_len();
        let (cell, cols) = atlas_layout(count as u32, cell, rs.device.limits().max_texture_dimension_2d);
        let texels = atlas::cell_texels(rs, v as u32, cell);
        let b = &mut self.palette_browser;
        let old = b.atlas[v].take();
        let old_id = old.as_ref().map(|a| a.id);
        match atlas::new_atlas(rs, count, cell, cols, old) {
            Ok(a) => {
                let keep = old_id == Some(a.id) && last.is_some_and(|l| key.same_cells(&l));
                b.fill[v].begin(count, texels, keep);
                b.atlas[v] = Some(a);
                b.drawn_for[v] = Some(key);
            }
            Err(e) => {
                crate::diag::log_line("palette", &format!("browser thumbnails of view {v} not drawn: {e:?}"));
                b.drawn_for[v] = None;
            }
        }
        b.drawn_at[v] = Some(std::time::Instant::now());
    }

    /// Draw the next batch of view `v`'s thumbnails. Only when no batch is out
    /// ([`Self::thumbnails_out`]).
    fn draw_browser_batch(&mut self, rs: &eframe::egui_wgpu::RenderState, v: usize, now: u64) {
        let next = self.palette_browser.fill[v].next(&self.palette_browser.on_screen, now);
        // A palette that is gone has no table: the round its going starts leaves it out.
        let palettes: Vec<(usize, AtlasPalette)> = next
            .into_iter()
            .filter(|k| *k < self.browser_len())
            .filter_map(|k| Some((k, self.browser_lut(k)?)))
            .collect();
        if palettes.is_empty() {
            return;
        }
        // For the inside: the view's inside with a palette of its own, as choosing one would shade it.
        let inside = (self.palette_browser.target == BrowserTarget::Inside).then(|| {
            let m = self.shown_method();
            fractadyne_core::coloring::InteriorShading::for_view(
                self.coloring.interior_of(m),
                m,
                true,
                self.coloring.period_shade,
            )
        });
        let cells: Vec<(usize, AtlasCell)> =
            palettes.iter().map(|(k, p)| (*k, AtlasCell { palette: p, coloring: None, inside })).collect();
        let b = &mut self.palette_browser;
        let Some(a) = b.atlas[v].as_mut() else { return };
        match atlas::draw_cells(rs, v as u32, a, &cells) {
            Ok(()) => {
                if crate::diag::trace_on("palette") {
                    crate::diag::trace(
                        "palette",
                        format!(
                            "browser thumbnails of view {v}: {} of {} cells of {}x{} from a {}x{} texture at ss {} (frame {})",
                            cells.len(),
                            a.count,
                            a.cell[0],
                            a.cell[1],
                            a.source_size[0],
                            a.source_size[1],
                            a.source_ss,
                            self.perf.frame_idx
                        ),
                    );
                }
                let drawn: Vec<usize> = cells.iter().map(|(k, _)| *k).collect();
                let back = b.fill[v].sent(&drawn, &b.on_screen, crate::app_micros());
                rs.queue.on_submitted_work_done(move || back(crate::app_micros()));
                self.note_other_work(&rs.queue);
            }
            Err(e) => {
                crate::diag::log_line("palette", &format!("browser thumbnails of view {v} not drawn: {e:?}"));
                if let Some(a) = b.atlas[v].take() {
                    atlas::free_palette_atlas(rs, a);
                }
                b.drawn_for[v] = None;
            }
        }
    }

    /// Make `row` the palette in use, as choosing it from a list does (the inside's, while the
    /// browser chooses for the inside).
    fn browser_choose(&mut self, row: PaletteRow) {
        if self.palette_browser.target == BrowserTarget::Inside {
            if let PaletteRow::Preset(i) = row {
                self.coloring.interior_palette = Some(i);
            }
            return;
        }
        match row {
            PaletteRow::Preset(i) => {
                self.coloring.palette_idx = i;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
            }
            PaletteRow::Saved(j) => self.apply_saved_gradient(j),
        }
    }

    /// The palette in use as a browser row, if it is one of them.
    fn browser_chosen(&self) -> Option<PaletteRow> {
        if self.palette_browser.target == BrowserTarget::Inside {
            // "Same as outside" is no tile: its button shows it.
            return self.coloring.interior_palette.map(PaletteRow::Preset);
        }
        if let Some(j) = self.live_saved_gradient() {
            return Some(PaletteRow::Saved(j));
        }
        let preset = !self.coloring.use_custom_palette && !self.coloring.use_duotone && !self.coloring.use_binary;
        preset.then_some(PaletteRow::Preset(self.coloring.palette_idx))
    }

    pub(crate) fn draw_palette_browser(&mut self, ctx: &egui::Context) {
        if !self.palette_browser.open {
            self.free_browser_atlases();
            self.palette_browser.open_frames = 0;
            return;
        }
        // The inside can be chosen only while the orbit trap colors it: once it no longer does,
        // the browser goes back to choosing the outside's palette.
        if self.palette_browser.target == BrowserTarget::Inside && !self.browser_inside_available() {
            self.palette_browser.target = BrowserTarget::Outside;
            self.palette_browser.open_frames = 0;
        }
        let inside = self.palette_browser.target == BrowserTarget::Inside;
        self.refresh_palette_atlas(ctx);
        let entries = self.browser_entries();
        let chosen = self.browser_chosen();
        // A thumbnail is one picture per shown view, side by side, each as tall as the tallest
        // pane needs at the thumbnail width.
        let views = self.browser_views();
        let aspect = views.iter().map(|v| self.browser_aspect(*v)).fold(0.0_f64, f64::max) as f32;
        let thumb = egui::vec2(THUMB_W * views.len() as f32 + 4.0 * (views.len() as f32 - 1.0), (THUMB_W * aspect).round());
        self.palette_browser.on_screen.clear();
        let mut open = true;
        let mut close = false;
        let mut pick: Option<PaletteRow> = None;
        let title = if inside { tr!(palette_browser_title_inside) } else { tr!(palette_browser_title) };
        egui::Window::new(title)
            .id(egui::Id::new("fractadyne.palette-browser"))
            .open(&mut open)
            .default_size([6.0 * (THUMB_W + GAP) + 30.0, 720.0])
            .show(ctx, |ui| {
                // A picker, for the hover preview: reported every frame the window draws (the
                // inside's own preview while it chooses for the inside).
                if inside {
                    self.coloring.interior_preview.picker_open();
                } else {
                    self.coloring.palette_preview.picker_open();
                }
                if self.dual {
                    self.browser_panes_row(ui);
                }
                if inside {
                    self.browser_inside_row(ui);
                }
                self.browser_filters(ui, &entries);
                ui.separator();
                let shown: Vec<usize> =
                    (0..entries.len()).filter(|k| passes(&entries[*k].tags, &self.palette_browser.filter)).collect();
                // The details panel and, under it, the Close row.
                let details_h = 156.0;
                egui::ScrollArea::vertical()
                    .id_salt("palette-browser-grid")
                    .max_height((ui.available_height() - details_h).max(160.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if shown.is_empty() {
                            ui.label(egui::RichText::new(tr!(palette_browser_none)).weak());
                        }
                        if views.iter().any(|v| self.palette_browser.atlas[*v].is_none() || self.palette_browser.fill[*v].undrawn()) {
                            ui.label(egui::RichText::new(tr!(palette_browser_no_view)).weak().small());
                        }
                        // A grid of fixed cells, so every row lines up whatever its names are.
                        let cols = (((ui.available_width() + GAP) / (thumb.x + GAP)).floor() as usize).max(1);
                        for row in shown.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                for k in row {
                                    if let Some(r) = self.browser_tile(ui, &entries[*k], *k, thumb, chosen) {
                                        pick = Some(r);
                                    }
                                }
                            });
                            ui.add_space(GAP);
                        }
                    });
                ui.separator();
                self.browser_details(ui, &entries, chosen);
                // A named way out, as every dialog has (the title bar's × alone is easy to miss).
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(row) = pick {
            self.browser_choose(row);
        }
        self.palette_browser.open = open && !close;
        self.palette_browser.open_frames = self.palette_browser.open_frames.saturating_add(1);
    }

    /// In the dual view: which panes the thumbnails show.
    fn browser_panes_row(&mut self, ui: &mut egui::Ui) {
        let name = self.fractal.display_name();
        ui.horizontal(|ui| {
            ui.add_sized([92.0, 18.0], egui::Label::new(egui::RichText::new(tr!(menu_show)).weak()).truncate());
            let before = self.palette_browser.panes;
            let p = &mut self.palette_browser.panes;
            let hover = tr!(palette_browser_panes_hover);
            ui.selectable_value(p, BrowserPanes::Set, tr!(menu_show_set, name = name)).on_hover_text(&hover);
            ui.selectable_value(p, BrowserPanes::Julia, tr!(menu_show_julia)).on_hover_text(&hover);
            ui.selectable_value(p, BrowserPanes::Both, tr!(palette_browser_both)).on_hover_text(&hover);
            if self.palette_browser.panes != before {
                // The tiles change size, so the palette in use moves: bring it back into view.
                self.palette_browser.open_frames = 0;
            }
        });
    }

    /// While choosing for the inside: what the thumbnails show, and the choice that is not a
    /// thumbnail, "Same as outside" (the inside in the outside's palette).
    fn browser_inside_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let same = self.coloring.interior_palette.is_none();
            let r = ui.selectable_label(same, tr!(panel_inside_palette_same)).on_hover_text(tr!(panel_inside_palette_hover));
            self.coloring.interior_preview.row(InsideRow::Same, r.rect, r.hovered());
            if r.clicked() {
                self.coloring.interior_palette = None;
            }
            ui.label(egui::RichText::new(tr!(palette_browser_inside_hint)).weak().small());
        });
    }

    /// The filter rows: the tag groups in five rows, then the user's own tags on the last.
    fn browser_filters(&mut self, ui: &mut egui::Ui, entries: &[Entry]) {
        let mut toggle: Option<String> = None;
        let mut own: Vec<String> = entries
            .iter()
            .flat_map(|e| e.tags.iter())
            .filter(|t| tags::tag_def(t).is_none())
            .cloned()
            .collect();
        own.sort_by_key(|t| t.to_lowercase());
        own.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let filter = self.palette_browser.filter.clone();
        let is_on = |t: &str| filter.iter().any(|f| f.eq_ignore_ascii_case(t));
        let group_head = |ui: &mut egui::Ui, text: String, first: bool| {
            let label = egui::Label::new(egui::RichText::new(text).weak()).truncate();
            if first {
                ui.add_sized([92.0, 18.0], label);
            } else {
                ui.add(label);
            }
        };
        for (r, groups) in FILTER_ROWS.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                for (n, g) in groups.iter().enumerate() {
                    if n > 0 {
                        ui.add_space(12.0);
                    }
                    group_head(ui, group_label(*g), n == 0);
                    for d in TAGS.iter().filter(|d| d.group == *g) {
                        if ui.selectable_label(is_on(d.id), tag_label(d.id)).clicked() {
                            toggle = Some(d.id.to_string());
                        }
                    }
                }
                if r == FILTER_ROWS.len() - 1 {
                    if !own.is_empty() {
                        ui.add_space(12.0);
                        group_head(ui, tr!(palette_browser_yours), false);
                        for t in &own {
                            if ui.selectable_label(is_on(t), t).clicked() {
                                toggle = Some(t.clone());
                            }
                        }
                    }
                    ui.add_space(12.0);
                    if ui.add_enabled(!filter.is_empty(), egui::Button::new(tr!(palette_browser_clear))).clicked() {
                        self.palette_browser.filter.clear();
                    }
                }
            });
        }
        if let Some(t) = toggle {
            let f = &mut self.palette_browser.filter;
            match f.iter().position(|x| x.eq_ignore_ascii_case(&t)) {
                Some(i) => {
                    f.remove(i);
                }
                None => f.push(t),
            }
        }
    }

    /// One thumbnail and its name, in a fixed cell. Returns the row when it was clicked.
    fn browser_tile(
        &mut self,
        ui: &mut egui::Ui,
        e: &Entry,
        k: usize,
        size: egui::Vec2,
        chosen: Option<PaletteRow>,
    ) -> Option<PaletteRow> {
        let (cell, resp) = ui.allocate_exact_size(egui::vec2(size.x, size.y + NAME_H), egui::Sense::click());
        if ui.is_rect_visible(cell) {
            self.palette_browser.on_screen.push(k);
        }
        let img = egui::Rect::from_min_size(cell.min, size);
        let painter = ui.painter_at(cell.expand(4.0));
        let views = self.browser_views();
        let b = &self.palette_browser;
        let drawn: Vec<&PaletteAtlas> =
            views.iter().filter(|v| b.fill[**v].shows(k)).filter_map(|v| b.atlas[*v].as_ref()).filter(|a| k < a.count).collect();
        match drawn.len() == views.len() {
            true => {
                // Each view's picture in its own part of the cell, at its own aspect, centered.
                let part_w = (size.x - 4.0 * (views.len() as f32 - 1.0)) / views.len() as f32;
                for (i, (a, v)) in drawn.iter().zip(views).enumerate() {
                    let h = (part_w * self.browser_aspect(*v) as f32).round().min(size.y);
                    let x = img.min.x + i as f32 * (part_w + 4.0);
                    let part = egui::Rect::from_min_size(egui::pos2(x, img.min.y + (size.y - h) / 2.0), egui::vec2(part_w, h));
                    painter.image(a.id, part, a.uv(k), egui::Color32::WHITE);
                }
            }
            false => {
                let g = match e.row {
                    PaletteRow::Preset(i) => {
                        let p = &fractadyne_color::PRESETS[i];
                        fractadyne_color::segment::Gradient::from_stops(p.name, p.stops)
                    }
                    PaletteRow::Saved(j) => {
                        let s = &self.saved_gradients[j];
                        crate::segments_to_gradient(&s.name, &s.segment)
                    }
                };
                crate::paint_gradient(&painter, img, &g.bake(fractadyne_color::segment::LUT_SIZE));
            }
        }
        let is_chosen = chosen == Some(e.row);
        // As the lists do: opening on the palette in use, wherever it is in the grid.
        if is_chosen && self.palette_browser.open_frames < 2 {
            ui.scroll_to_rect(cell, Some(egui::Align::Center));
        }
        let accent = ui.visuals().selection.stroke.color;
        if is_chosen {
            painter.rect_stroke(img.expand(2.0), egui::CornerRadius::same(3), egui::Stroke::new(2.5_f32, accent), egui::StrokeKind::Outside);
        } else if resp.hovered() {
            painter.rect_stroke(img.expand(1.0), egui::CornerRadius::same(2), ui.visuals().widgets.hovered.fg_stroke, egui::StrokeKind::Outside);
        }
        let colour = if is_chosen { accent } else { ui.visuals().text_color() };
        let name_rect = egui::Rect::from_min_max(egui::pos2(cell.min.x, img.max.y), cell.max);
        ui.painter_at(name_rect).text(
            name_rect.center(),
            egui::Align2::CENTER_CENTER,
            &e.name,
            egui::TextStyle::Body.resolve(ui.style()),
            colour,
        );
        match (self.palette_browser.target, e.row) {
            (BrowserTarget::Inside, PaletteRow::Preset(i)) => self.coloring.interior_preview.row(InsideRow::Preset(i), cell, resp.hovered()),
            (BrowserTarget::Inside, PaletteRow::Saved(_)) => {}
            (BrowserTarget::Outside, row) => self.coloring.palette_preview.row(row, cell, resp.hovered()),
        }
        let tags: Vec<String> = e.tags.iter().map(|t| tag_label(t)).collect();
        let clicked = resp.clicked();
        resp.on_hover_text(format!("{}\n{}", e.name, tags.join(" · ")));
        clicked.then_some(e.row)
    }

    /// The tags of the palette in use; for a saved gradient, its own tags to remove and a way to add.
    fn browser_details(&mut self, ui: &mut egui::Ui, entries: &[Entry], chosen: Option<PaletteRow>) {
        let Some(row) = chosen else { return };
        let Some(e) = entries.iter().find(|e| e.row == row) else { return };
        ui.label(egui::RichText::new(tr!(palette_browser_tags_of, name = e.name.clone())).strong());
        let own: Vec<String> = match row {
            PaletteRow::Saved(j) => self.saved_gradients.get(j).map(|g| g.tags.clone()).unwrap_or_default(),
            PaletteRow::Preset(_) => Vec::new(),
        };
        let mut remove: Option<usize> = None;
        let mut add: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            for t in &e.tags {
                match own.iter().position(|o| o.eq_ignore_ascii_case(t)) {
                    Some(i) => {
                        let b = ui.button(format!("{} {}", tag_label(t), crate::icons::CLOSE)).on_hover_text(tr!(palette_browser_remove_tag));
                        if b.clicked() {
                            remove = Some(i);
                        }
                    }
                    None => {
                        ui.label(egui::RichText::new(tag_label(t)).weak());
                    }
                }
            }
        });
        match row {
            // Only the outside can take a saved gradient, whose tags this says how to edit.
            PaletteRow::Preset(_) if self.palette_browser.target == BrowserTarget::Outside => {
                ui.label(egui::RichText::new(tr!(palette_browser_tags_builtin)).weak().small());
            }
            PaletteRow::Preset(_) => {}
            PaletteRow::Saved(_) => {
                ui.horizontal_wrapped(|ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.palette_browser.new_tag)
                            .hint_text(tr!(palette_browser_tag_hint))
                            .desired_width(160.0),
                    );
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(tr!(palette_browser_add_tag)).clicked() || enter {
                        add = normalize_user_tag(&self.palette_browser.new_tag);
                        self.palette_browser.new_tag.clear();
                    }
                    // The theme and purpose tags it does not have yet, one click each.
                    for d in TAGS.iter().filter(|d| !d.group.is_measured()) {
                        if !e.tags.iter().any(|t| t == d.id) && ui.small_button(format!("{} {}", crate::icons::ADD, tag_label(d.id))).clicked() {
                            add = Some(d.id.to_string());
                        }
                    }
                });
            }
        }
        if let PaletteRow::Saved(j) = row {
            let mut changed = false;
            if let Some(g) = self.saved_gradients.get_mut(j) {
                if let Some(i) = remove {
                    g.tags.remove(i);
                    changed = true;
                }
                if let Some(t) = add {
                    if !g.tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                        g.tags.push(t);
                        changed = true;
                    }
                }
            }
            if changed {
                self.save_gradient_library();
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/palette_browser/tests.rs"]
mod tests;
