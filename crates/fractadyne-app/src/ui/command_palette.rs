//! The command palette (design/command-palette.md, stage A1).
//!
//! Ctrl+P, the toolbar's search button or Help ▸ Find a command… opens a field over the window. What
//! is typed finds, by name, every command of the menus and the toolbar, the fractals, the three ways
//! to show one, the coloring methods, the palettes, the places (the Navigate menu's landmarks and
//! exact points, the bookmarks) and the Help window's topics: in the language in use, or in English.
//! Enter runs the one chosen; Ctrl+Enter switches an on/off command and keeps the palette open.
//!
//! ⛔Nothing runs while the palette lays out (design §3.7): egui may lay a frame out twice and paint
//! it once, so the choice is a target ([`Pending`]) that `run_palette_pending` takes once the
//! frame's UI is done.
//!
//! A command does what its menu item or toolbar button does: [`FractadyneApp::run_cmd`] calls the
//! same functions and sets the same flags. The unit tests hold the list against the menu bar's
//! source, so a menu item added without an entry here fails them (the drift guard, design §3.8).

use crate::fractal::FractalKind;
use crate::i18n::{id, Msg};
use crate::{ColorMethod, ColoringLabel, FractadyneApp, ShowMode};
use fractadyne_core::coloring::Lacks;
mod commands;
pub(crate) use commands::*;
mod app;
pub(crate) use app::*;
mod settings;
pub(crate) use settings::*;
mod reveal;
pub(crate) use reveal::*;

/// How many recently used entries are kept (design §3.5).
pub(crate) const RECENT_MAX: usize = 8;

/// The palette's state. Only `recent` is saved (`SessionState::palette_recent`), and only on this
/// machine: nothing about what is used is ever sent anywhere.
#[derive(Default)]
pub(crate) struct CommandPalette {
    pub(crate) open: bool,
    pub(crate) query: String,
    /// The row chosen with the arrow keys, as a position in the list shown.
    pub(crate) selected: usize,
    /// The entry chosen this frame, run after the frame's UI.
    pub(crate) pending: Option<Pending>,
    /// Recently used entries' ids, newest first.
    pub(crate) recent: Vec<String>,
    /// The ids the last frame listed, in order: what `--uitest` reads.
    pub(crate) shown: Vec<String>,
    /// The ids of the last frame's entries that could not run, with why: what `--uitest` reads.
    pub(crate) shown_unavailable: Vec<(String, String)>,
    /// Whether the field had the keys on the last frame: what `--uitest` reads.
    pub(crate) field_focused: bool,
    /// The setting being shown in the control panel (design §3.6): its section opened, its row
    /// scrolled to and ringed, for [`REVEAL_S`].
    pub(crate) reveal: Option<Reveal>,
    /// The row the last reveal ringed, and whether it was wholly in the panel's view: what
    /// `--uitest` reads.
    pub(crate) revealed: Option<(Msg, egui::Rect, bool)>,
    /// The frame before's ranking, reused while the query, the texts and the recent list stand
    /// ([`cached_order`]).
    pub(crate) order_cache: Option<OrderCache>,
}

impl CommandPalette {
    /// Opens it empty, the field to take the keys.
    pub(crate) fn show(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
    }

    /// `id` to the front of the recent list, once, the list capped.
    pub(crate) fn note_used(&mut self, id: &str) {
        self.recent.retain(|r| r != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(RECENT_MAX);
    }
}

/// One frame's ranking of the entries for a query, kept on the palette. Ranking folds seven
/// strings per entry and sorts them all, and ran every frame the palette was open (hygiene round
/// stage 2, UI-08). `key` is [`order_key`]: the entries' ranked texts and the recent list, so a
/// language change or a use of an entry ranks again; a switch's state does not.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OrderCache {
    key: u64,
    query: String,
    order: Vec<usize>,
}

/// What the ranking depends on besides the query, hashed: each entry's id, kind and the texts
/// [`rank`] reads, and the recent list in order.
pub(crate) fn order_key(entries: &[Entry], recent: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for e in entries {
        e.id.hash(&mut h);
        (e.kind as u8).hash(&mut h);
        e.name.hash(&mut h);
        e.alias.hash(&mut h);
        e.english.hash(&mut h);
        e.hint.hash(&mut h);
    }
    recent.hash(&mut h);
    h.finish()
}

/// The order for `query` over the entries keyed `key`: the cached one when both match the frame
/// before's, else `rank`'s, which is kept.
pub(crate) fn cached_order(
    cache: &mut Option<OrderCache>,
    key: u64,
    query: &str,
    rank: impl FnOnce() -> Vec<usize>,
) -> Vec<usize> {
    if let Some(c) = cache.as_ref().filter(|c| c.key == key && c.query == query) {
        return c.order.clone();
    }
    let order = rank();
    *cache = Some(OrderCache { key, query: query.to_string(), order: order.clone() });
    order
}


// ---- matching (design §3.4) -------------------------------------------------------------------

/// `s` folded for comparing: lowercase, Latin accents and combining marks dropped, so "lumiere"
/// finds "Lumière" and "grosse" finds "Größe". The app's languages need no more than this table.
pub(crate) fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for l in c.to_lowercase() {
            if ('\u{300}'..='\u{36f}').contains(&l) {
                continue; // a combining mark: what Turkish İ lowercases to, and decomposed text
            }
            match l {
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
                'æ' => out.push_str("ae"),
                'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => out.push('c'),
                'ď' | 'đ' => out.push('d'),
                'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
                'ğ' | 'ĝ' | 'ġ' | 'ģ' => out.push('g'),
                'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => out.push('i'),
                'ł' | 'ľ' | 'ĺ' | 'ļ' => out.push('l'),
                'ñ' | 'ń' | 'ň' | 'ņ' => out.push('n'),
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
                'œ' => out.push_str("oe"),
                'ŕ' | 'ř' => out.push('r'),
                'ś' | 'š' | 'ş' | 'ș' => out.push('s'),
                'ß' => out.push_str("ss"),
                'ť' | 'ţ' | 'ț' => out.push('t'),
                'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => out.push('u'),
                'ý' | 'ÿ' => out.push('y'),
                'ź' | 'ż' | 'ž' => out.push('z'),
                '…' => out.push_str("..."),
                _ => out.push(l),
            }
        }
    }
    out
}

/// Whether byte `i` of `text` starts a word: the text's start, or after a character that is not a
/// letter or digit.
fn word_start(text: &str, i: usize) -> bool {
    i == 0
        || text[..i]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_alphanumeric())
}

/// Whether `q`'s characters appear in `text` in order, the first at a word's start.
fn in_order(q: &str, text: &str) -> bool {
    let mut qs = q.chars().filter(|c| !c.is_whitespace()).peekable();
    let Some(&first) = qs.peek() else {
        return false;
    };
    let Some(start) = text
        .char_indices()
        .find(|&(i, c)| c == first && word_start(text, i))
        .map(|(i, _)| i)
    else {
        return false;
    };
    let mut rest = text[start..].chars();
    qs.all(|qc| rest.any(|tc| tc == qc))
}

/// How well folded `q` (not empty) matches folded `text`: 0 for not at all, else higher is
/// better. The tiers (design §3.4): the text starts with it; a word starts with it; it is inside;
/// each of its words is inside; its letters are in order (two or more, letters and digits only:
/// for a script without spaces between words that finds noise).
pub(crate) fn score_text(q: &str, text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    if text.starts_with(q) {
        return 1000;
    }
    let mut inside = false;
    for (i, _) in text.match_indices(q) {
        if word_start(text, i) {
            return 800;
        }
        inside = true;
    }
    if inside {
        return 600;
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && words.iter().all(|w| text.contains(w)) {
        return 500;
    }
    let ascii = q.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
    if ascii && q.chars().filter(|c| !c.is_whitespace()).count() >= 2 && in_order(q, text) {
        return 300;
    }
    0
}

/// One entry's score for folded `q`: its name (or its alias) first, then its English name a little
/// below, then its hover text far below either.
pub(crate) fn score_entry(q: &str, e: &Entry) -> u32 {
    let name = score_text(q, &fold(&e.name)).max(score_text(q, &fold(&e.alias)));
    let english = score_text(q, &fold(&e.english)).saturating_sub(100);
    let hint = if fold(&e.hint).contains(q) { 100 } else { 0 };
    name.max(english).max(hint)
}

/// Which of two equal matches comes first: a command, then what the pickers list, then a control
/// panel setting ("auto-zoom" is the command before it is the panel's Auto-zoom target).
fn kind_rank(k: Kind) -> u8 {
    match k {
        Kind::Command => 0,
        Kind::Setting => 2,
        _ => 1,
    }
}

/// The entries to list for `query`, best first. Empty: the recent ones, newest first, then every
/// command in the menus' order. Ties go to the more recently used, then to a command over a pick
/// over a setting, then to the shorter name.
pub(crate) fn rank(entries: &[Entry], query: &str, recent: &[String]) -> Vec<usize> {
    let recent_pos = |e: &Entry| recent.iter().position(|r| *r == e.id).unwrap_or(usize::MAX);
    let q = fold(query.trim());
    if q.is_empty() {
        let mut out: Vec<usize> = recent
            .iter()
            .filter_map(|r| entries.iter().position(|e| e.id == *r))
            .collect();
        for (i, e) in entries.iter().enumerate() {
            if e.kind == Kind::Command && !out.contains(&i) {
                out.push(i);
            }
        }
        return out;
    }
    // ⭐The length of the text that matched: a row under a heading found by its alias ("Edge
    // shading Width") is that long, not its label's five letters, or it came before the switch it
    // is under ("edge shading" put Width before Edge shading, the walk's `extras-dropped`). The
    // same for a match in English: in German "edge shading" put Breite before Randschattierung.
    let matched_len = |e: &Entry| {
        let name = score_text(&q, &fold(&e.name));
        let alias = score_text(&q, &fold(&e.alias));
        let english = score_text(&q, &fold(&e.english)).saturating_sub(100);
        if english > name.max(alias) {
            e.english.chars().count()
        } else if alias > name {
            e.alias.chars().count()
        } else {
            e.name.chars().count()
        }
    };
    let mut scored: Vec<(u32, usize, u8, usize, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let s = score_entry(&q, e);
            (s > 0).then(|| {
                (
                    s,
                    recent_pos(e),
                    kind_rank(e.kind),
                    matched_len(e),
                    i,
                )
            })
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
    });
    scored.into_iter().map(|t| t.4).collect()
}

/// How many of `order`'s first entries are recent ones (the empty query's first group).
pub(crate) fn recent_count(entries: &[Entry], order: &[usize], recent: &[String]) -> usize {
    order
        .iter()
        .take_while(|&&i| recent.contains(&entries[i].id))
        .count()
}

// ---- the window ---------------------------------------------------------------------------------

/// What the user did with the palette this frame.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Outcome {
    /// The entry chosen (an index into the entries), and whether Ctrl+Enter chose it.
    pub(crate) run: Option<(usize, bool)>,
    pub(crate) close: bool,
    /// The list as shown, for the walk.
    pub(crate) order: Vec<usize>,
}

/// The id of the palette's field.
pub(crate) fn field_id() -> egui::Id {
    egui::Id::new("fractadyne.command-palette.field")
}

/// Draws the palette over the window and reads its keys. Kept apart from the app so a test can
/// drive it through a bare `egui::Context`.
///
/// ⛔egui acts on Tab and Esc before any widget sees them; the field claims them with a focus-lock
/// filter set AFTER it (the `TextEdit` sets its own each frame), and the arrows and Enter are taken
/// before the field can (a single-line field moves its caret on Up and Down and gives up its focus
/// on Enter). Enter counts on its press.
pub(crate) fn palette_ui(
    ctx: &egui::Context,
    state: &mut CommandPalette,
    entries: &[Entry],
    mut rank_fn: impl FnMut(&str) -> Vec<usize>,
) -> Outcome {
    let mut out = Outcome::default();
    let screen = ctx.screen_rect();
    let width = (screen.width() - 40.0).clamp(240.0, 560.0);
    let area = egui::Modal::default_area(egui::Id::new("fractadyne.command-palette"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 48.0));
    let modal = egui::Modal::new(egui::Id::new("fractadyne.command-palette"))
        .area(area)
        .show(ctx, |ui| {
            ui.set_width(width);
            let (down, up, enter, ctrl_enter) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter),
                )
            });
            let field = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .id(field_id())
                    .hint_text(tr!(cmd_palette_hint))
                    .desired_width(f32::INFINITY),
            );
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    field_id(),
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
                if !m.has_focus(field_id()) {
                    m.request_focus(field_id());
                }
            });
            if field.changed() {
                state.selected = 0;
            }
            let order = rank_fn(&state.query);
            if !order.is_empty() {
                if down {
                    state.selected = (state.selected + 1).min(order.len() - 1);
                }
                if up {
                    state.selected = state.selected.saturating_sub(1);
                }
                state.selected = state.selected.min(order.len() - 1);
                if enter || ctrl_enter {
                    out.run = Some((order[state.selected], ctrl_enter));
                }
            }
            ui.add_space(4.0);
            if order.is_empty() {
                ui.label(
                    egui::RichText::new(tr!(cmd_palette_none, query = state.query.trim())).weak(),
                );
            }
            let first_group = if state.query.trim().is_empty() {
                recent_count(entries, &order, &state.recent)
            } else {
                0
            };
            let list_h = (screen.height() - 220.0).clamp(120.0, 440.0);
            egui::ScrollArea::vertical()
                .max_height(list_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (k, &i) in order.iter().enumerate() {
                        if state.query.trim().is_empty() {
                            if k == 0 && first_group > 0 {
                                ui.label(
                                    egui::RichText::new(tr!(cmd_palette_recent)).small().weak(),
                                );
                            }
                            if k == first_group {
                                ui.label(egui::RichText::new(tr!(cmd_palette_all)).small().weak());
                            }
                        }
                        let r = entry_row(ui, &entries[i], k == state.selected);
                        if (down || up) && k == state.selected {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            out.run = Some((i, false));
                        }
                    }
                });
            // The chosen row's whole description, wrapped rather than cut: why it cannot run first, when
            // it cannot. Three lines' room at least, so moving through the list does not resize it much.
            ui.separator();
            ui.scope(|ui| {
                ui.set_min_height(3.0 * ui.text_style_height(&egui::TextStyle::Small));
                if let Some(e) = order.get(state.selected).map(|&i| &entries[i]) {
                    if let Some(why) = &e.unavailable {
                        ui.label(
                            egui::RichText::new(why)
                                .small()
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                    if !e.hint.is_empty() {
                        ui.label(egui::RichText::new(&e.hint).small());
                    }
                }
            });
            ui.separator();
            ui.label(egui::RichText::new(tr!(cmd_palette_keys)).small().weak());
            order
        });
    out.order = modal.inner.clone();
    if modal.should_close() {
        out.close = true;
    }
    out
}

/// One row: the name, its kind, its state and shortcut, and under them where it lives. Grayed when it
/// cannot run now. The description and the reason are the chosen row's, under the list, wrapped: a
/// row cut to fit would hide the end of either.
fn entry_row(ui: &mut egui::Ui, e: &Entry, selected: bool) -> egui::Response {
    let w = ui.available_width();
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let small = ui.text_style_height(&egui::TextStyle::Small);
    let h = line + small + 8.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let visuals = ui.visuals();
    if selected {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.selection.bg_fill);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let strong = if e.unavailable.is_some() {
        visuals.weak_text_color()
    } else if selected {
        visuals.selection.stroke.color
    } else {
        visuals.strong_text_color()
    };
    let weak = visuals.weak_text_color();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small_font = egui::TextStyle::Small.resolve(ui.style());
    let pad = 6.0;
    // The right side first, so the name knows how much room it has: the shortcut, then, for an
    // on/off command, a box ticked when it is on, as its menu's checkbox shows it (a box says it in
    // every language, where the words "on" and "off" would need one each).
    let mut right_x = rect.right() - pad;
    if !e.keys.is_empty() {
        let g = ui
            .painter()
            .layout_no_wrap(e.keys.to_string(), small_font.clone(), weak);
        right_x -= g.size().x;
        ui.painter()
            .galley(egui::pos2(right_x, rect.top() + 4.0), g, weak);
        right_x -= 8.0;
    }
    if let Some(on) = e.state {
        let side = small;
        let boxed = egui::Rect::from_min_size(
            egui::pos2(right_x - side, rect.top() + 4.0 + (line - side) * 0.5),
            egui::vec2(side, side),
        );
        let w = &visuals.widgets.inactive;
        ui.painter()
            .rect(boxed, 2.0, w.bg_fill, w.bg_stroke, egui::StrokeKind::Inside);
        if on {
            let tick = ui.painter().layout_no_wrap(
                crate::icons::CONFIRM.to_string(),
                egui::FontId::proportional(side * 0.85),
                strong,
            );
            ui.painter()
                .galley(boxed.center() - tick.size() * 0.5, tick, strong);
        }
        right_x -= side + 8.0;
    }
    let right_w = rect.right() - pad - right_x;
    let name_w = (w - 2.0 * pad - right_w).max(40.0);
    let elided = |text: String, font: egui::FontId, color: egui::Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.fonts(|f| f.layout_job(job))
    };
    let name_g = elided(e.name.clone(), body, strong, name_w);
    let name_end = rect.left() + pad + name_g.size().x;
    ui.painter().galley(
        egui::pos2(rect.left() + pad, rect.top() + 4.0),
        name_g,
        strong,
    );
    let tag_room = rect.right() - pad - right_w - name_end - 10.0;
    if tag_room > 30.0 {
        let tag = elided(e.kind.label(), small_font.clone(), weak, tag_room);
        ui.painter().galley(
            egui::pos2(name_end + 10.0, rect.top() + 4.0 + (line - small) * 0.5),
            tag,
            weak,
        );
    }
    let detail_g = elided(e.place.clone(), small_font, weak, w - 2.0 * pad);
    ui.painter().galley(
        egui::pos2(rect.left() + pad, rect.top() + 4.0 + line + 1.0),
        detail_g,
        weak,
    );
    resp
}

// ---- the app's side -----------------------------------------------------------------------------


// ---- the control panel's settings (stage A2, design §3.6, §4.7) ---------------------------------

/// How long a revealed row's section is held open and the row scrolled to, in seconds: long enough
/// for the section's opening animation, after which the row stays where the scroll left it.
pub(crate) const REVEAL_SCROLL_S: f64 = 0.4;
/// How long the ring around a revealed row lasts, fading, in seconds.
pub(crate) const REVEAL_S: f64 = 1.6;

/// A setting being shown: the section to open, the row to ring, and when it started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reveal {
    pub(crate) section: Section,
    pub(crate) mark: Msg,
    pub(crate) since: f64,
}

/// The control panel's sections, open or closed (design §4.7). eframe keeps no state across
/// launches (its `persistence` feature is off), so the app keeps this in the session; it is applied
/// once, when the panel first draws.
#[derive(Default)]
pub(crate) struct PanelSections {
    pub(crate) open: std::collections::BTreeMap<String, bool>,
    pub(crate) applied: bool,
}

/// Where a setting's row is: a section of the control panel, a group of the Settings window (stage
/// B1, design §4.1), or the Export window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    Navigate,
    Coloring,
    Quality,
    Masses,
    Effects,
    Overlays,
    Display,
    Rendering,
    Files,
    Updates,
    Export,
}

/// The surface a section is part of: what Enter opens to show one of its rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Host {
    Panel,
    Settings,
    Export,
}

impl Section {
    pub(crate) fn host(self) -> Host {
        match self {
            Section::Display | Section::Rendering | Section::Files | Section::Updates => {
                Host::Settings
            }
            Section::Export => Host::Export,
            _ => Host::Panel,
        }
    }

    /// The key its open state is kept under: its header's `id_salt`. A window's group has no
    /// header to keep open; its key only names it.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Section::Navigate => "fractadyne.panel.navigate",
            Section::Coloring => "fractadyne.panel.coloring",
            Section::Quality => "fractadyne.panel.quality",
            Section::Masses => "fractadyne.panel.masses",
            Section::Effects => "fractadyne.panel.effects",
            Section::Overlays => "fractadyne.panel.overlays",
            Section::Display => "fractadyne.settings.display",
            Section::Rendering => "fractadyne.settings.rendering",
            Section::Files => "fractadyne.settings.files",
            Section::Updates => "fractadyne.settings.updates",
            Section::Export => "fractadyne.export",
        }
    }

    /// Its header's message: the reveal mark of the header itself. A window's group: its heading.
    pub(crate) fn name_id(self) -> Msg {
        match self {
            Section::Navigate => id::panel_section_navigate,
            Section::Coloring => id::panel_section_coloring,
            Section::Quality => id::panel_section_quality,
            Section::Masses => id::masses_section_all,
            Section::Effects => id::panel_section_effects,
            Section::Overlays => id::panel_section_overlays,
            Section::Display => id::settings_group_display,
            Section::Rendering => id::settings_group_rendering,
            Section::Files => id::settings_group_files,
            Section::Updates => id::menu_settings_updates,
            Section::Export => id::menu_file_export,
        }
    }

    /// Where its rows live, as the palette shows it: "Controls ▸ Navigate", "Settings ▸ Display",
    /// "File ▸ Export image…".
    pub(crate) fn place(self) -> String {
        let name = crate::i18n::text(self.name_id());
        match self.host() {
            Host::Panel => format!("{} ▸ {name}", tr!(panel_title)),
            Host::Settings => format!("{} ▸ {name}", tr!(menu_file_settings)),
            Host::Export => format!("{} ▸ {name}", tr!(menu_file)),
        }
    }
}

/// When a setting's row is drawn: the panel's own condition for it, which the panel itself calls
/// (`*_shown` in `ui/panels.rs`), so the two cannot disagree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shown {
    Always,
    /// An escape-time family (not Life or an L-system).
    EscapeTime,
    /// Not a Life universe (it colors its cells its own way).
    NotLife,
    /// The Smooth method's band texture, layer, bump and gloss.
    BandRows,
    /// The stripe average's density and tail.
    StripeRows,
    /// The orbit's shape.
    OrbitShape,
    /// The orbit trap's shape.
    Trap,
    /// The angle colorings.
    AngleRows,
    /// The dual view's Julia pane.
    Dual,
    /// A family that takes masses.
    Masses,
}

/// An on/off setting Ctrl+Enter flips from the palette, as its checkbox does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Flip {
    SnapZoom,
    ClickZoomSnap,
    ZoomTarget,
    StripeTail,
    BinaryDecomposition,
    PaletteAa,
    Oklab,
    Normalize,
    FitRange,
    JuliaLinked,
    AutoIter,
    Light,
    LightSteep,
    RotateLight,
    Glow,
    AnimateGlow,
    Edge,
    EdgeInside,
    Equipotentials,
    Rays,
    OrbitAnim,
    Bla,
    SeriesApprox,
    GlitchCorrect,
    FinishSound,
    PreferDetail,
    Watermark,
    UpdateOnLaunch,
}

/// A row the palette finds, in the control panel or a window (its `section` says which). `name` is
/// the row's own label, and also its reveal mark: the row calls `reveal_mark` with it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Setting {
    /// Stable: `setting.<id>` is what the recent list keeps.
    pub(crate) id: &'static str,
    pub(crate) name: Msg,
    pub(crate) hint: Option<Msg>,
    pub(crate) section: Section,
    /// The small heading its row is under inside its section, if any (Navigate's Auto-zoom), or the
    /// row it belongs to (the live render panel's, over its Opacity; an animation's switch, over its
    /// Speed; an effect's switch, over its Width and Color): the row's label leaves it out, so the
    /// palette shows it in the row's place and searches it too.
    pub(crate) group: Option<Msg>,
    pub(crate) shown: Shown,
    pub(crate) flip: Option<Flip>,
}

impl Setting {
    /// The same setting, its row under `heading` inside its section.
    const fn under(self, heading: Msg) -> Setting {
        Setting {
            group: Some(heading),
            ..self
        }
    }
}

const fn s(
    id: &'static str,
    name: Msg,
    hint: Option<Msg>,
    section: Section,
    shown: Shown,
    flip: Option<Flip>,
) -> Setting {
    Setting {
        id,
        name,
        hint,
        section,
        group: None,
        shown,
        flip,
    }
}

use Section::{
    Coloring, Display, Effects, Export, Files, Masses as MassesSection, Navigate, Overlays,
    Quality, Rendering, Updates,
};

/// The settings: the control panel's, in its order, then the Settings window's and the Export
/// window's. A row whose own controls change with a choice above it (a trap shape's parameters, a
/// texture's strength, one mass's position) is found through that choice: the unit tests list each
/// such label with why.
pub(crate) const SETTINGS: &[Setting] = &[
    s(
        "zoom-speed",
        id::panel_zoom_speed,
        Some(id::panel_zoom_speed_hover),
        Navigate,
        Shown::Always,
        None,
    ),
    s(
        "snap-zoom",
        id::panel_snap_zoom,
        Some(id::panel_snap_zoom_hover),
        Navigate,
        Shown::Always,
        Some(Flip::SnapZoom),
    ),
    s(
        "view-rotation",
        id::panel_view_rotation,
        Some(id::panel_view_rotation_hover),
        Navigate,
        Shown::EscapeTime,
        None,
    ),
    s(
        "click-zoom-snap",
        id::panel_click_zoom_snap,
        Some(id::panel_click_zoom_snap_hover),
        Navigate,
        Shown::Always,
        Some(Flip::ClickZoomSnap),
    ),
    // Auto-zoom's group, at the end of Navigate (stage B2): its rows' labels leave out "Auto-zoom".
    // Escape-time only: a Life universe or an L-system has no fractal edge for it to dive into
    // (`Cmd::off_toolbar_for`), so the panel leaves the group out there.
    s(
        "dive-limit",
        id::panel_dive_limit,
        Some(id::panel_dive_limit_hover),
        Navigate,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_autozoom_group),
    s(
        "auto-zoom-priority",
        id::panel_autopilot_priority,
        None,
        Navigate,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_autozoom_group),
    s(
        "auto-zoom-target",
        id::panel_autopilot_target,
        None,
        Navigate,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_autozoom_group),
    s(
        "show-auto-zoom-target",
        id::menu_view_zoom_target,
        Some(id::menu_view_zoom_target_hover),
        Navigate,
        Shown::EscapeTime,
        Some(Flip::ZoomTarget),
    )
    .under(id::panel_autozoom_group),
    s(
        "method",
        id::panel_method,
        Some(id::panel_method_hover),
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "band-texture",
        id::panel_band_texture,
        Some(id::panel_band_texture_hover),
        Coloring,
        Shown::BandRows,
        None,
    ),
    s(
        "layer",
        id::panel_stat_layer,
        Some(id::panel_stat_layer_hover),
        Coloring,
        Shown::BandRows,
        None,
    ),
    s(
        "bump",
        id::panel_stat_bump,
        Some(id::panel_stat_bump_hover),
        Coloring,
        Shown::BandRows,
        None,
    ),
    s(
        "gloss",
        id::panel_stat_gloss,
        Some(id::panel_stat_gloss_hover),
        Coloring,
        Shown::BandRows,
        None,
    ),
    s(
        "stripe-density",
        id::panel_stripe_density,
        None,
        Coloring,
        Shown::StripeRows,
        None,
    ),
    s(
        "stripe-tail",
        id::panel_stripe_tail,
        Some(id::panel_stripe_tail_hover),
        Coloring,
        Shown::StripeRows,
        Some(Flip::StripeTail),
    ),
    s(
        "orbit-shape",
        id::panel_orbit_shape,
        Some(id::panel_orbit_shape_hover),
        Coloring,
        Shown::OrbitShape,
        None,
    ),
    s(
        "trap-shape",
        id::panel_trap_shape,
        None,
        Coloring,
        Shown::Trap,
        None,
    ),
    s(
        "angle-phase",
        id::panel_angle_phase,
        Some(id::panel_angle_phase_hover),
        Coloring,
        Shown::AngleRows,
        None,
    ),
    s(
        "binary-decomposition",
        id::panel_binary_decomposition,
        Some(id::panel_binary_decomposition_hover),
        Coloring,
        Shown::AngleRows,
        Some(Flip::BinaryDecomposition),
    ),
    s(
        "palette",
        id::panel_palette,
        None,
        Coloring,
        Shown::Always,
        None,
    ),
    s(
        "palette-brightness",
        id::panel_palette_brightness,
        Some(id::panel_palette_brightness_hover),
        Coloring,
        Shown::Always,
        None,
    ),
    s(
        "palette-contrast",
        id::panel_palette_contrast,
        Some(id::panel_palette_contrast_hover),
        Coloring,
        Shown::Always,
        None,
    ),
    s(
        "palette-saturation",
        id::panel_palette_saturation,
        Some(id::panel_palette_saturation_hover),
        Coloring,
        Shown::Always,
        None,
    ),
    s(
        "palette-aa",
        id::panel_palette_aa,
        Some(id::panel_palette_aa_hover),
        Coloring,
        Shown::Always,
        Some(Flip::PaletteAa),
    ),
    s(
        "palette-oklab",
        id::panel_palette_oklab,
        Some(id::panel_palette_oklab_hover),
        Coloring,
        Shown::Always,
        Some(Flip::Oklab),
    ),
    s(
        "cycle",
        id::panel_cycle,
        None,
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "divide-iterations",
        id::panel_iter_div,
        None,
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "offset",
        id::panel_offset,
        None,
        Coloring,
        Shown::Always,
        None,
    ),
    s(
        "wrap",
        id::panel_wrap,
        Some(id::panel_wrap_hover),
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "steps",
        id::panel_steps,
        Some(id::panel_steps_hover),
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "normalize",
        id::menu_color_normalize,
        Some(id::panel_normalize_hover),
        Coloring,
        Shown::NotLife,
        Some(Flip::Normalize),
    ),
    s(
        "fit-range",
        id::panel_fit_range,
        Some(id::panel_fit_range_hover),
        Coloring,
        Shown::NotLife,
        Some(Flip::FitRange),
    ),
    s(
        "julia-linked",
        id::panel_julia_linked,
        Some(id::panel_julia_linked_hover),
        Coloring,
        Shown::Dual,
        Some(Flip::JuliaLinked),
    ),
    s(
        "animate",
        id::panel_animate,
        None,
        Coloring,
        Shown::NotLife,
        None,
    ),
    // Each animation's Speed is under its own switch (stage B5): every one says only "Speed".
    s(
        "animation-speed",
        id::panel_anim_speed,
        Some(id::panel_anim_speed_hover),
        Coloring,
        Shown::NotLife,
        None,
    )
    .under(id::panel_animate),
    s(
        "inside",
        id::panel_inside,
        Some(id::panel_inside_hover),
        Coloring,
        Shown::NotLife,
        None,
    ),
    s(
        "auto-iterations",
        id::panel_auto_iter,
        None,
        Quality,
        Shown::EscapeTime,
        Some(Flip::AutoIter),
    ),
    s(
        "iterations",
        id::panel_iterations,
        Some(id::panel_iterations_hover),
        Quality,
        Shown::EscapeTime,
        None,
    ),
    s(
        "anti-alias",
        id::panel_anti_alias,
        Some(id::panel_anti_alias_hover),
        Quality,
        Shown::EscapeTime,
        None,
    ),
    s(
        "masses",
        id::masses_section_all,
        Some(id::masses_section_all_hover),
        MassesSection,
        Shown::Masses,
        None,
    ),
    s(
        "relief",
        id::panel_relief_lighting,
        Some(id::panel_relief_lighting_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::Light),
    ),
    s(
        "light-angle",
        id::panel_light_angle,
        None,
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "relief-height",
        id::panel_relief,
        Some(id::panel_relief_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "relief-steep",
        id::panel_relief_steep,
        Some(id::panel_relief_steep_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::LightSteep),
    ),
    s(
        "relief-steep-px",
        id::panel_relief_steep_px,
        Some(id::panel_relief_steep_px_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "relief-highlight",
        id::panel_relief_highlight,
        Some(id::panel_relief_highlight_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "relief-shininess",
        id::panel_relief_shininess,
        Some(id::panel_relief_shininess_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "relief-highlight-color",
        id::panel_relief_highlight_color,
        Some(id::panel_relief_highlight_color_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "rotate-light",
        id::panel_rotate_light,
        Some(id::panel_rotate_light_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::RotateLight),
    ),
    s(
        "light-spin-speed",
        id::panel_light_spin_speed,
        Some(id::panel_light_spin_speed_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_rotate_light),
    s(
        "glow",
        id::panel_distance_glow,
        Some(id::panel_distance_glow_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::Glow),
    ),
    s(
        "glow-strength",
        id::panel_glow,
        None,
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "glow-band-width",
        id::panel_band_width,
        Some(id::panel_band_width_hover),
        Effects,
        Shown::EscapeTime,
        None,
    ),
    s(
        "animate-glow",
        id::panel_animate_glow,
        Some(id::panel_animate_glow_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::AnimateGlow),
    ),
    s(
        "glow-flow-speed",
        id::panel_glow_flow_speed,
        Some(id::panel_glow_flow_speed_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_animate_glow),
    s(
        "edge",
        id::panel_edge_shading,
        Some(id::panel_edge_shading_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::Edge),
    ),
    // Edge shading's rows and the lines' are under their switch: both have a Width, a Strength and
    // a Color, which read the same in the palette without it.
    s(
        "edge-width",
        id::panel_edge_width,
        Some(id::panel_edge_width_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_edge_shading),
    s(
        "edge-strength",
        id::panel_edge_strength,
        None,
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_edge_shading),
    s(
        "edge-curve",
        id::panel_edge_curve,
        Some(id::panel_edge_curve_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_edge_shading),
    s(
        "edge-color",
        id::panel_edge_color,
        Some(id::panel_edge_color_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_edge_shading),
    s(
        "edge-inside",
        id::panel_edge_inside,
        Some(id::panel_edge_inside_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::EdgeInside),
    )
    .under(id::panel_edge_shading),
    s(
        "equipotentials",
        id::panel_equipotentials,
        Some(id::panel_equipotentials_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::Equipotentials),
    ),
    // The rays' own switch is drawn right under the lines', and the rows below serve both.
    s(
        "rays",
        id::panel_equipotential_rays,
        Some(id::panel_equipotential_rays_hover),
        Effects,
        Shown::EscapeTime,
        Some(Flip::Rays),
    )
    .under(id::panel_equipotentials),
    s(
        "line-spacing",
        id::panel_equipotential_spacing,
        Some(id::panel_equipotential_spacing_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_equipotentials),
    s(
        "line-width",
        id::panel_equipotential_width,
        Some(id::panel_equipotential_width_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_equipotentials),
    s(
        "line-strength",
        id::panel_equipotential_strength,
        None,
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_equipotentials),
    s(
        "line-color",
        id::panel_equipotential_color,
        Some(id::panel_equipotential_color_hover),
        Effects,
        Shown::EscapeTime,
        None,
    )
    .under(id::panel_equipotentials),
    s(
        "orbit-animation",
        id::panel_orbit_anim,
        Some(id::panel_orbit_anim_hover),
        Overlays,
        Shown::Always,
        Some(Flip::OrbitAnim),
    ),
    s(
        "orbit-speed",
        id::panel_orbit_speed,
        None,
        Overlays,
        Shown::Always,
        None,
    ),
    // Under the live render panel's own row (stage B4): its label says only "Opacity".
    s(
        "live-panel-opacity",
        id::menu_view_live_opacity,
        None,
        Overlays,
        Shown::Always,
        None,
    )
    .under(id::menu_view_live_panel),
    // The Settings window (File ▸ Settings…, stage B1, design §4.1), in its order.
    s(
        "theme",
        id::menu_settings_theme,
        None,
        Display,
        Shown::Always,
        None,
    ),
    s(
        "ui-scale",
        id::menu_settings_ui_scale,
        None,
        Display,
        Shown::Always,
        None,
    ),
    s(
        "frame-rate-cap",
        id::menu_settings_fps,
        None,
        Display,
        Shown::Always,
        None,
    ),
    s(
        "language",
        id::welcome_language,
        None,
        Display,
        Shown::Always,
        None,
    ),
    s(
        "watermark",
        id::menu_view_watermark,
        Some(id::menu_view_watermark_hover),
        Display,
        Shown::Always,
        Some(Flip::Watermark),
    ),
    s(
        "live-budget",
        id::panel_work_budget,
        Some(id::panel_work_budget_hover),
        Rendering,
        Shown::Always,
        None,
    ),
    s(
        "min-motion-resolution",
        id::panel_min_motion_res,
        Some(id::panel_min_motion_res_hover),
        Rendering,
        Shown::Always,
        None,
    ),
    s(
        "prefer-detail",
        id::panel_prefer_detail,
        Some(id::panel_prefer_detail_hover),
        Rendering,
        Shown::Always,
        Some(Flip::PreferDetail),
    ),
    s(
        "second-card",
        id::gpu2_label,
        None,
        Rendering,
        Shown::Always,
        None,
    ),
    s(
        "bla",
        id::panel_bla,
        Some(id::panel_bla_hover),
        Rendering,
        Shown::Always,
        Some(Flip::Bla),
    ),
    s(
        "series-approximation",
        id::panel_series_approx,
        Some(id::panel_series_approx_hover),
        Rendering,
        Shown::Always,
        Some(Flip::SeriesApprox),
    ),
    s(
        "snapshot",
        id::menu_settings_snapshot,
        None,
        Files,
        Shown::Always,
        None,
    ),
    s(
        "finish-sound",
        id::panel_finish_sound,
        Some(id::panel_finish_sound_hover),
        Files,
        Shown::Always,
        Some(Flip::FinishSound),
    ),
    s(
        "update-track",
        id::settings_update_track,
        None,
        Updates,
        Shown::Always,
        None,
    ),
    s(
        "update-on-launch",
        id::menu_settings_updates_on_launch,
        Some(id::menu_settings_updates_on_launch_hover),
        Updates,
        Shown::Always,
        Some(Flip::UpdateOnLaunch),
    ),
    // An export option, so in the Export window alone (design §4.1).
    s(
        "glitch-correction",
        id::dlg_export_glitch,
        Some(id::dlg_export_glitch_hover),
        Export,
        Shown::Always,
        Some(Flip::GlitchCorrect),
    ),
];

impl FractadyneApp {
    /// Why a setting's row is not drawn now, and the row that would bring it back (`None` when
    /// nothing in the panel does: another family, the dual view). `None` when it is drawn, perhaps
    /// grayed, which the panel itself explains.
    pub(crate) fn setting_hidden(&self, st: &Setting) -> Option<(String, Option<Msg>)> {
        let family = self.fractal.display_name();
        let not_for = || {
            Some((
                tr!(cmd_palette_not_for_family, family = family.as_str()),
                None,
            ))
        };
        let life = self.fractal == FractalKind::Life;
        let needs = |m: ColorMethod| {
            Some((
                tr!(cmd_palette_needs_method, method = m.label()),
                Some(id::panel_method),
            ))
        };
        match st.shown {
            Shown::Always => None,
            Shown::EscapeTime if !self.fractal.is_escape_time() => not_for(),
            Shown::NotLife if life => not_for(),
            Shown::BandRows
            | Shown::StripeRows
            | Shown::OrbitShape
            | Shown::Trap
            | Shown::AngleRows
                if life =>
            {
                not_for()
            }
            Shown::BandRows if !self.band_rows_shown() => {
                if self.coloring.color_method != ColorMethod::Smooth {
                    needs(ColorMethod::Smooth)
                } else {
                    Some((
                        tr!(coloring_needs_statistics, family = family.as_str()),
                        None,
                    ))
                }
            }
            Shown::StripeRows if !self.stripe_rows_shown() => needs(ColorMethod::Stripe),
            Shown::OrbitShape if !self.orbit_shape_rows_shown() => needs(ColorMethod::OrbitShape),
            Shown::Trap if !self.trap_row_shown() => needs(ColorMethod::OrbitTrap),
            Shown::AngleRows if !self.angle_rows_shown() => Some((
                tr!(coloring_needs_statistics, family = family.as_str()),
                None,
            )),
            Shown::Dual if !self.dual => {
                let path = format!(
                    "{} ▸ {} ▸ {}",
                    tr!(menu_fractal),
                    tr!(menu_show),
                    tr!(menu_show_both)
                );
                Some((tr!(cmd_palette_needs_dual, path = path), None))
            }
            Shown::Masses if !self.fractal.takes_masses() => not_for(),
            _ => None,
        }
    }

    /// An on/off setting's state.
    pub(crate) fn flip_state(&self, f: Flip) -> bool {
        match f {
            Flip::SnapZoom => self.render_cfg.snap_zoom,
            Flip::ClickZoomSnap => self.click_zoom_snap,
            Flip::ZoomTarget => self.render_cfg.show_zoom_target,
            Flip::StripeTail => self.coloring.stripe_tail,
            Flip::BinaryDecomposition => self.coloring.binary_decomposition,
            Flip::PaletteAa => self.coloring.palette_aa,
            Flip::Oklab => self.coloring.palette_oklab,
            Flip::Normalize => self.coloring.normalize_live,
            Flip::FitRange => self.coloring.normalize_fit,
            Flip::JuliaLinked => self.coloring.julia_linked,
            Flip::AutoIter => self.render_cfg.auto_iter,
            Flip::Light => self.effects.light,
            Flip::LightSteep => self.effects.light_steep,
            Flip::RotateLight => self.effects.light_anim,
            Flip::Glow => self.effects.de,
            Flip::AnimateGlow => self.effects.de_anim,
            Flip::Edge => self.effects.edge,
            Flip::EdgeInside => self.effects.edge_inside,
            Flip::Equipotentials => self.effects.grid,
            Flip::Rays => self.coloring.rays,
            Flip::OrbitAnim => self.anim.orbit_anim,
            Flip::Bla => self.render_cfg.use_bla,
            Flip::SeriesApprox => self.render_cfg.series_approx,
            Flip::GlitchCorrect => self.render_cfg.glitch_correct,
            Flip::FinishSound => self.render_cfg.finish_sound,
            Flip::PreferDetail => self.render_cfg.prefer_detail,
            Flip::Watermark => self.watermark,
            Flip::UpdateOnLaunch => self.update_check_on_launch,
        }
    }

    /// The field an on/off setting's checkbox writes.
    fn flip_field(&mut self, f: Flip) -> &mut bool {
        match f {
            Flip::SnapZoom => &mut self.render_cfg.snap_zoom,
            Flip::ClickZoomSnap => &mut self.click_zoom_snap,
            Flip::ZoomTarget => &mut self.render_cfg.show_zoom_target,
            Flip::StripeTail => &mut self.coloring.stripe_tail,
            Flip::BinaryDecomposition => &mut self.coloring.binary_decomposition,
            Flip::PaletteAa => &mut self.coloring.palette_aa,
            Flip::Oklab => &mut self.coloring.palette_oklab,
            Flip::Normalize => &mut self.coloring.normalize_live,
            Flip::FitRange => &mut self.coloring.normalize_fit,
            Flip::JuliaLinked => &mut self.coloring.julia_linked,
            Flip::AutoIter => &mut self.render_cfg.auto_iter,
            Flip::Light => &mut self.effects.light,
            Flip::LightSteep => &mut self.effects.light_steep,
            Flip::RotateLight => &mut self.effects.light_anim,
            Flip::Glow => &mut self.effects.de,
            Flip::AnimateGlow => &mut self.effects.de_anim,
            Flip::Edge => &mut self.effects.edge,
            Flip::EdgeInside => &mut self.effects.edge_inside,
            Flip::Equipotentials => &mut self.effects.grid,
            Flip::Rays => &mut self.coloring.rays,
            Flip::OrbitAnim => &mut self.anim.orbit_anim,
            Flip::Bla => &mut self.render_cfg.use_bla,
            Flip::SeriesApprox => &mut self.render_cfg.series_approx,
            Flip::GlitchCorrect => &mut self.render_cfg.glitch_correct,
            Flip::FinishSound => &mut self.render_cfg.finish_sound,
            Flip::PreferDetail => &mut self.render_cfg.prefer_detail,
            Flip::Watermark => &mut self.watermark,
            Flip::UpdateOnLaunch => &mut self.update_check_on_launch,
        }
    }

    /// The palette's entries for the settings. A row under a heading inside its section shows the
    /// heading in its place, and is found by the heading and its label together too.
    pub(crate) fn setting_entries(&self) -> Vec<Entry> {
        let script = crate::i18n::active().script.clone();
        SETTINGS
            .iter()
            .enumerate()
            .map(|(i, st)| {
                let name = crate::i18n::text(st.name);
                let section = st.section.place();
                let (place, alias, english) = match st.group {
                    None => (section, String::new(), english_of(st.name)),
                    Some(g) => {
                        let heading = crate::i18n::text(g);
                        let english = english_of(st.name);
                        (
                            format!("{section} ▸ {heading}"),
                            heading_and_label(&script, &heading, &name),
                            if english.is_empty() {
                                english
                            } else {
                                heading_and_label("Latn", &english_of(g), &english)
                            },
                        )
                    }
                };
                Entry {
                    id: format!("setting.{}", st.id),
                    kind: Kind::Setting,
                    name,
                    english,
                    alias,
                    hint: st.hint.map(crate::i18n::text).unwrap_or_default(),
                    place,
                    keys: "",
                    state: st.flip.map(|f| self.flip_state(f)),
                    unavailable: self.setting_hidden(st).map(|(why, _)| why),
                    action: Action::Setting(i),
                }
            })
            .collect()
    }

    /// Shows a setting where it lives: the panel (or the window) opened, its section opened, its row
    /// scrolled to and ringed. A setting its context hides shows the row that brings it back, if
    /// the panel has one.
    pub(crate) fn reveal_setting(&mut self, ctx: &egui::Context, i: usize) {
        let st = SETTINGS[i];
        let (section, mark) = match self.setting_hidden(&st) {
            None => (st.section, st.name),
            Some((_, Some(instead))) => (Section::Coloring, instead),
            Some((_, None)) => return,
        };
        match section.host() {
            Host::Panel => self.dialogs.right_panel_open = true,
            Host::Settings => self.dialogs.settings_open = true,
            Host::Export => self.export.open = true,
        }
        self.cmd_palette.reveal = Some(Reveal {
            section,
            mark,
            since: ctx.input(|i| i.time),
        });
        self.cmd_palette.revealed = None;
        ctx.request_repaint();
    }

    /// Flips an on/off setting, as its checkbox does.
    pub(crate) fn flip_setting(&mut self, f: Flip) {
        let v = self.flip_field(f);
        *v = !*v;
    }

    /// A section header's `open` this frame: a reveal aimed at it first, then the walk's own, then,
    /// once when the panel first draws, the state the session kept.
    pub(crate) fn section_open(
        &self,
        ui: &egui::Ui,
        s: Section,
        walk: Option<bool>,
    ) -> Option<bool> {
        if let Some(r) = self.cmd_palette.reveal {
            if r.section == s && ui.ctx().input(|i| i.time) - r.since < REVEAL_SCROLL_S {
                return Some(true);
            }
        }
        if walk.is_some() {
            return walk;
        }
        if !self.panel_sections.applied {
            return self.panel_sections.open.get(s.key()).copied();
        }
        None
    }

    /// Keeps a section's open state for the session, and lets a reveal ring its header.
    pub(crate) fn note_section<R>(
        &mut self,
        ui: &egui::Ui,
        s: Section,
        r: &egui::CollapsingResponse<R>,
    ) {
        self.panel_sections
            .open
            .insert(s.key().to_string(), r.openness > 0.5);
        self.reveal_mark(ui, s.name_id(), &r.header_response);
    }

    /// Rings a control panel row when it is the one being revealed (design §3.6), and scrolls to
    /// it while its section opens. Each row a setting names calls this once with its label's
    /// message. ⛔Paints only: a ring that took room would move the rows under the pointer.
    pub(crate) fn reveal_mark(&mut self, ui: &egui::Ui, mark: Msg, resp: &egui::Response) {
        let Some(r) = self.cmd_palette.reveal else {
            return;
        };
        if r.mark != mark {
            return;
        }
        let now = ui.ctx().input(|i| i.time);
        let left = ui.max_rect().left().min(resp.rect.left());
        let row =
            egui::Rect::from_x_y_ranges(left..=resp.rect.right(), resp.rect.y_range()).expand(2.0);
        if now - r.since < REVEAL_SCROLL_S {
            ui.scroll_to_rect(row, Some(egui::Align::Center));
        }
        let fade = (1.0 - ((now - r.since) / REVEAL_S).clamp(0.0, 1.0)) as f32;
        let color = ui.visuals().selection.stroke.color.gamma_multiply(fade);
        ui.painter().rect_stroke(
            row,
            4.0,
            egui::Stroke::new(2.0_f32, color),
            egui::StrokeKind::Outside,
        );
        self.cmd_palette.revealed = Some((mark, row, ui.clip_rect().contains_rect(row)));
        ui.ctx().request_repaint();
    }

    /// Ends a reveal once its ring has faded.
    pub(crate) fn reveal_tick(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.cmd_palette.reveal {
            if ctx.input(|i| i.time) - r.since > REVEAL_S {
                self.cmd_palette.reveal = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/command_palette/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/command_palette/order_cache_tests.rs"]
mod order_cache_tests;
