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

/// An entry chosen, waiting for the end of the frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pending {
    pub(crate) id: String,
    pub(crate) action: Action,
}

/// What kind of thing an entry is: the small tag beside its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Command,
    Fractal,
    Method,
    Palette,
    Place,
    Bookmark,
    Help,
}

impl Kind {
    pub(crate) fn label(self) -> String {
        match self {
            Kind::Command => tr!(cmd_palette_kind_command),
            Kind::Fractal => tr!(cmd_palette_kind_fractal),
            Kind::Method => tr!(cmd_palette_kind_method),
            Kind::Palette => tr!(cmd_palette_kind_palette),
            Kind::Place => tr!(cmd_palette_kind_place),
            Kind::Bookmark => tr!(cmd_palette_kind_bookmark),
            Kind::Help => tr!(cmd_palette_kind_help),
        }
    }
}

/// One thing the palette can find.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Stable across versions and languages: what the recent list keeps.
    pub(crate) id: String,
    pub(crate) kind: Kind,
    /// In the language in use.
    pub(crate) name: String,
    /// The same name in English, searched too ("" when it is the same or has no message).
    pub(crate) english: String,
    /// Its hover text: the first line is shown, all of it is searched.
    pub(crate) hint: String,
    /// Where it lives: a menu, "File ▸ Settings", the toolbar.
    pub(crate) place: String,
    /// Its shortcut, as the menus write it.
    pub(crate) keys: &'static str,
    /// An on/off command's state.
    pub(crate) state: Option<bool>,
    /// Why it cannot run now, in the words its own control uses.
    pub(crate) unavailable: Option<String>,
    pub(crate) action: Action,
}

/// What an entry does when run.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Action {
    Cmd(Cmd),
    Fractal(FractalKind),
    Show(ShowMode),
    Method(ColorMethod),
    Preset(usize),
    Saved(usize),
    Custom,
    Duotone,
    Binary,
    Landmark(usize),
    Exact(usize),
    Bookmark(usize),
    Help(usize),
}

/// The menus' and the toolbar's commands, in the menus' order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cmd {
    OpenView,
    Gallery,
    Export,
    Snapshot,
    OpenLife,
    LifeText,
    SaveLife,
    OpenLsystem,
    SaveLsystem,
    ExportSvg,
    RenderClient,
    RefCache,
    ResetApp,
    Quit,
    CustomFormula,
    FormulaLibrary,
    ZoomHome,
    ResetView,
    Undo,
    Redo,
    ControlPanel,
    Minimap,
    PerfPanel,
    Timestamp,
    ZoomTarget,
    LivePanel,
    Watermark,
    PreviewMethods,
    CustomColoring,
    BrowsePalettes,
    EditGradient,
    ResetColoring,
    FindMinibrot,
    Solver,
    AutoZoom,
    OrbitOverlay,
    OrbitNormalize,
    PlayTour,
    TourFromView,
    ZoomVideo,
    RenderTour,
    ClosePlayer,
    RenderFarm,
    Benchmark,
    LastBenchmark,
    GoTo,
    MisiExplorer,
    Random,
    ImportKfr,
    Share,
    AddBookmark,
    ManageBookmarks,
    HelpReference,
    Welcome,
    Diagnostics,
    Report,
    Accelerated,
    CheckUpdates,
    Languages,
    ZoomIn,
    ZoomOut,
    ClickZoom,
    NextPalette,
    Fullscreen,
}

/// Which menu a command is in, for its "where it lives".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Home {
    File,
    FileSettings,
    Fractal,
    View,
    Color,
    Tools,
    Navigate,
    NavigateBookmarks,
    Help,
    Toolbar,
}

impl Home {
    pub(crate) fn label(self) -> String {
        let sub = |a: String, b: String| format!("{a} ▸ {b}");
        match self {
            Home::File => tr!(menu_file),
            Home::FileSettings => sub(tr!(menu_file), tr!(menu_file_settings)),
            Home::Fractal => tr!(menu_fractal),
            Home::View => tr!(menu_view),
            Home::Color => tr!(menu_color),
            Home::Tools => tr!(menu_tools),
            Home::Navigate => tr!(menu_navigate),
            Home::NavigateBookmarks => sub(tr!(menu_navigate), tr!(menu_bookmarks)),
            Home::Help => tr!(menu_help),
            Home::Toolbar => tr!(cmd_palette_place_toolbar),
        }
    }
}

impl Cmd {
    pub(crate) const ALL: [Cmd; 64] = [
        Cmd::OpenView,
        Cmd::Gallery,
        Cmd::Export,
        Cmd::Snapshot,
        Cmd::OpenLife,
        Cmd::LifeText,
        Cmd::SaveLife,
        Cmd::OpenLsystem,
        Cmd::SaveLsystem,
        Cmd::ExportSvg,
        Cmd::RenderClient,
        Cmd::RefCache,
        Cmd::ResetApp,
        Cmd::Quit,
        Cmd::CustomFormula,
        Cmd::FormulaLibrary,
        Cmd::ZoomHome,
        Cmd::ResetView,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::ControlPanel,
        Cmd::Minimap,
        Cmd::PerfPanel,
        Cmd::Timestamp,
        Cmd::ZoomTarget,
        Cmd::LivePanel,
        Cmd::Watermark,
        Cmd::PreviewMethods,
        Cmd::CustomColoring,
        Cmd::BrowsePalettes,
        Cmd::EditGradient,
        Cmd::ResetColoring,
        Cmd::FindMinibrot,
        Cmd::Solver,
        Cmd::AutoZoom,
        Cmd::OrbitOverlay,
        Cmd::OrbitNormalize,
        Cmd::PlayTour,
        Cmd::TourFromView,
        Cmd::ZoomVideo,
        Cmd::RenderTour,
        Cmd::ClosePlayer,
        Cmd::RenderFarm,
        Cmd::Benchmark,
        Cmd::LastBenchmark,
        Cmd::GoTo,
        Cmd::MisiExplorer,
        Cmd::Random,
        Cmd::ImportKfr,
        Cmd::Share,
        Cmd::AddBookmark,
        Cmd::ManageBookmarks,
        Cmd::HelpReference,
        Cmd::Welcome,
        Cmd::Diagnostics,
        Cmd::Report,
        Cmd::Accelerated,
        Cmd::CheckUpdates,
        Cmd::Languages,
        Cmd::ZoomIn,
        Cmd::ZoomOut,
        Cmd::ClickZoom,
        Cmd::NextPalette,
        Cmd::Fullscreen,
    ];

    /// The stable id: never changes once shipped (the recent list keeps it).
    pub(crate) fn id(self) -> &'static str {
        match self {
            Cmd::OpenView => "file.open",
            Cmd::Gallery => "file.gallery",
            Cmd::Export => "file.export",
            Cmd::Snapshot => "file.snapshot",
            Cmd::OpenLife => "file.life-open",
            Cmd::LifeText => "file.life-text",
            Cmd::SaveLife => "file.life-save",
            Cmd::OpenLsystem => "file.lsystem-open",
            Cmd::SaveLsystem => "file.lsystem-save",
            Cmd::ExportSvg => "file.svg",
            Cmd::RenderClient => "file.render-client",
            Cmd::RefCache => "file.reference-cache",
            Cmd::ResetApp => "file.reset",
            Cmd::Quit => "file.quit",
            Cmd::CustomFormula => "fractal.custom",
            Cmd::FormulaLibrary => "fractal.library",
            Cmd::ZoomHome => "view.home",
            Cmd::ResetView => "view.reset",
            Cmd::Undo => "view.undo",
            Cmd::Redo => "view.redo",
            Cmd::ControlPanel => "view.control-panel",
            Cmd::Minimap => "view.minimap",
            Cmd::PerfPanel => "view.performance",
            Cmd::Timestamp => "view.timestamp",
            Cmd::ZoomTarget => "view.auto-zoom-target",
            Cmd::LivePanel => "view.live-panel",
            Cmd::Watermark => "view.watermark",
            Cmd::PreviewMethods => "color.preview-methods",
            Cmd::CustomColoring => "color.custom-coloring",
            Cmd::BrowsePalettes => "color.browse-palettes",
            Cmd::EditGradient => "color.edit-gradient",
            Cmd::ResetColoring => "color.reset-settings",
            Cmd::FindMinibrot => "tools.find-minibrot",
            Cmd::Solver => "tools.solver",
            Cmd::AutoZoom => "tools.auto-zoom",
            Cmd::OrbitOverlay => "tools.orbit-overlay",
            Cmd::OrbitNormalize => "tools.orbit-normalize",
            Cmd::PlayTour => "tools.play-tour",
            Cmd::TourFromView => "tools.tour-from-view",
            Cmd::ZoomVideo => "tools.zoom-video",
            Cmd::RenderTour => "tools.render-tour",
            Cmd::ClosePlayer => "tools.close-player",
            Cmd::RenderFarm => "tools.render-farm",
            Cmd::Benchmark => "tools.benchmark",
            Cmd::LastBenchmark => "tools.last-benchmark",
            Cmd::GoTo => "navigate.go-to",
            Cmd::MisiExplorer => "navigate.misiurewicz",
            Cmd::Random => "navigate.random",
            Cmd::ImportKfr => "navigate.import-kfr",
            Cmd::Share => "navigate.share",
            Cmd::AddBookmark => "navigate.bookmark-add",
            Cmd::ManageBookmarks => "navigate.bookmarks",
            Cmd::HelpReference => "help.reference",
            Cmd::Welcome => "help.welcome",
            Cmd::Diagnostics => "help.diagnostics",
            Cmd::Report => "help.report",
            Cmd::Accelerated => "help.faster-deep-zoom",
            Cmd::CheckUpdates => "help.check-updates",
            Cmd::Languages => "help.languages",
            Cmd::ZoomIn => "toolbar.zoom-in",
            Cmd::ZoomOut => "toolbar.zoom-out",
            Cmd::ClickZoom => "toolbar.click-zoom",
            Cmd::NextPalette => "toolbar.next-palette",
            Cmd::Fullscreen => "toolbar.fullscreen",
        }
    }

    /// The message its menu item or button shows (for a toolbar button, its hover text).
    pub(crate) fn name_id(self) -> Msg {
        match self {
            Cmd::OpenView => id::menu_file_open_view,
            Cmd::Gallery => id::menu_file_gallery,
            Cmd::Export => id::menu_file_export,
            Cmd::Snapshot => id::menu_file_snapshot,
            Cmd::OpenLife => id::menu_file_open_life,
            Cmd::LifeText => id::menu_file_life_text,
            Cmd::SaveLife => id::menu_file_save_life,
            Cmd::OpenLsystem => id::menu_file_open_lsystem,
            Cmd::SaveLsystem => id::menu_file_save_lsystem,
            Cmd::ExportSvg => id::menu_file_export_svg,
            Cmd::RenderClient => id::menu_file_render_client,
            Cmd::RefCache => id::menu_settings_refcache,
            Cmd::ResetApp => id::menu_file_reset,
            Cmd::Quit => id::menu_file_quit,
            Cmd::CustomFormula => id::menu_fractal_custom,
            Cmd::FormulaLibrary => id::menu_fractal_library,
            Cmd::ZoomHome => id::menu_view_zoom_home,
            Cmd::ResetView => id::menu_view_reset,
            Cmd::Undo => id::menu_view_undo,
            Cmd::Redo => id::menu_view_redo,
            Cmd::ControlPanel => id::menu_view_control_panel,
            Cmd::Minimap => id::menu_view_minimap,
            Cmd::PerfPanel => id::menu_view_perf_panel,
            Cmd::Timestamp => id::menu_view_timestamp,
            Cmd::ZoomTarget => id::menu_view_zoom_target,
            Cmd::LivePanel => id::menu_view_live_panel,
            Cmd::Watermark => id::menu_view_watermark,
            Cmd::PreviewMethods => id::method_sheet_open,
            Cmd::CustomColoring => id::color_hook_open,
            Cmd::BrowsePalettes => id::menu_color_browse,
            Cmd::EditGradient => id::menu_color_edit_gradient,
            Cmd::ResetColoring => id::menu_color_reset_settings,
            Cmd::FindMinibrot => id::menu_tools_find_minibrot,
            Cmd::Solver => id::menu_tools_solver,
            Cmd::AutoZoom => id::menu_tools_autopilot,
            Cmd::OrbitOverlay => id::menu_tools_orbits,
            Cmd::OrbitNormalize => id::menu_tools_orbits_normalize,
            Cmd::PlayTour => id::menu_tools_play_tour,
            Cmd::TourFromView => id::menu_tools_tour_from_view,
            Cmd::ZoomVideo => id::menu_tools_render_zoom_video,
            Cmd::RenderTour => id::menu_tools_render_tour,
            Cmd::ClosePlayer => id::menu_tools_close_player,
            Cmd::RenderFarm => id::menu_tools_render_farm,
            Cmd::Benchmark => id::menu_tools_benchmark,
            Cmd::LastBenchmark => id::menu_tools_last_benchmark,
            Cmd::GoTo => id::menu_navigate_goto,
            Cmd::MisiExplorer => id::menu_navigate_misiurewicz,
            Cmd::Random => id::menu_navigate_random,
            Cmd::ImportKfr => id::menu_navigate_import_kfr,
            Cmd::Share => id::menu_navigate_share,
            Cmd::AddBookmark => id::menu_bookmarks_add,
            Cmd::ManageBookmarks => id::menu_bookmarks_manage,
            Cmd::HelpReference => id::menu_help_reference,
            Cmd::Welcome => id::menu_help_welcome,
            Cmd::Diagnostics => id::menu_help_diagnostics,
            Cmd::Report => id::menu_help_report,
            Cmd::Accelerated => id::menu_help_accelerated,
            Cmd::CheckUpdates => id::menu_help_check_updates,
            Cmd::Languages => id::language_more,
            Cmd::ZoomIn => id::menu_toolbar_zoom_in_hover,
            Cmd::ZoomOut => id::menu_toolbar_zoom_out_hover,
            Cmd::ClickZoom => id::panel_click_zoom,
            Cmd::NextPalette => id::menu_toolbar_next_palette_hover,
            Cmd::Fullscreen => id::menu_toolbar_fullscreen_hover,
        }
    }

    /// The hover text its menu item or button shows, when it is a plain message.
    pub(crate) fn hint_id(self) -> Option<Msg> {
        Some(match self {
            Cmd::OpenView => id::menu_toolbar_open_hover,
            Cmd::OpenLife => id::menu_file_open_life_hover,
            Cmd::LifeText => id::menu_file_life_text_hover,
            Cmd::SaveLife => id::menu_file_save_life_hover,
            Cmd::OpenLsystem => id::menu_file_open_lsystem_hover,
            Cmd::SaveLsystem => id::menu_file_save_lsystem_hover,
            Cmd::ExportSvg => id::menu_file_export_svg_hover,
            Cmd::RenderClient => id::menu_file_render_client_hover,
            Cmd::RefCache => id::menu_settings_refcache_hover,
            Cmd::ResetApp => id::menu_file_reset_hover,
            Cmd::FormulaLibrary => id::menu_fractal_library_hover,
            Cmd::ZoomHome => id::menu_view_zoom_home_hover,
            Cmd::ResetView => id::menu_view_reset_hover,
            Cmd::ControlPanel => id::menu_view_control_panel_hover,
            Cmd::Minimap => id::menu_view_minimap_hover,
            Cmd::Timestamp => id::menu_view_timestamp_hover,
            Cmd::ZoomTarget => id::menu_view_zoom_target_hover,
            Cmd::LivePanel => id::menu_view_live_panel_hover,
            Cmd::Watermark => id::menu_view_watermark_hover,
            Cmd::PreviewMethods => id::method_sheet_open_hover,
            Cmd::CustomColoring => id::color_hook_open_hover,
            Cmd::BrowsePalettes => id::menu_color_browse_hover,
            Cmd::ResetColoring => id::menu_color_reset_settings_hover,
            Cmd::FindMinibrot => id::menu_tools_find_minibrot_hover,
            Cmd::Solver => id::menu_tools_solver_hover,
            Cmd::AutoZoom => id::menu_tools_autopilot_hover,
            Cmd::OrbitOverlay => id::menu_tools_orbits_hover,
            Cmd::OrbitNormalize => id::menu_tools_orbits_normalize_hover,
            Cmd::PlayTour => id::menu_tools_play_tour_hover,
            Cmd::TourFromView => id::menu_tools_tour_from_view_hover,
            Cmd::ZoomVideo => id::menu_tools_render_zoom_video_hover,
            Cmd::RenderTour => id::menu_tools_render_tour_hover,
            Cmd::ClosePlayer => id::menu_tools_close_player_hover,
            Cmd::RenderFarm => id::menu_tools_render_farm_hover,
            Cmd::Benchmark => id::menu_tools_benchmark_hover,
            Cmd::GoTo => id::menu_navigate_goto_hover,
            Cmd::MisiExplorer => id::menu_navigate_misiurewicz_hover,
            Cmd::Random => id::menu_navigate_random_hover,
            Cmd::ImportKfr => id::menu_navigate_import_kfr_hover,
            Cmd::Share => id::menu_navigate_share_hover,
            Cmd::Welcome => id::menu_help_welcome_hover,
            Cmd::Diagnostics => id::menu_help_diagnostics_hover,
            Cmd::Report => id::menu_help_report_hover,
            Cmd::Accelerated => id::menu_help_accelerated_hover,
            Cmd::ClickZoom => id::panel_click_zoom_hover,
            Cmd::Languages => id::language_window_intro,
            _ => return None,
        })
    }

    pub(crate) fn home(self) -> Home {
        match self {
            Cmd::OpenView
            | Cmd::Gallery
            | Cmd::Export
            | Cmd::Snapshot
            | Cmd::OpenLife
            | Cmd::LifeText
            | Cmd::SaveLife
            | Cmd::OpenLsystem
            | Cmd::SaveLsystem
            | Cmd::ExportSvg
            | Cmd::RenderClient
            | Cmd::ResetApp
            | Cmd::Quit => Home::File,
            Cmd::RefCache => Home::FileSettings,
            Cmd::CustomFormula | Cmd::FormulaLibrary => Home::Fractal,
            Cmd::ZoomHome
            | Cmd::ResetView
            | Cmd::Undo
            | Cmd::Redo
            | Cmd::ControlPanel
            | Cmd::Minimap
            | Cmd::PerfPanel
            | Cmd::Timestamp
            | Cmd::ZoomTarget
            | Cmd::LivePanel
            | Cmd::Watermark => Home::View,
            Cmd::PreviewMethods
            | Cmd::CustomColoring
            | Cmd::BrowsePalettes
            | Cmd::EditGradient
            | Cmd::ResetColoring => Home::Color,
            Cmd::FindMinibrot
            | Cmd::Solver
            | Cmd::AutoZoom
            | Cmd::OrbitOverlay
            | Cmd::OrbitNormalize
            | Cmd::PlayTour
            | Cmd::TourFromView
            | Cmd::ZoomVideo
            | Cmd::RenderTour
            | Cmd::ClosePlayer
            | Cmd::RenderFarm
            | Cmd::Benchmark
            | Cmd::LastBenchmark => Home::Tools,
            Cmd::GoTo | Cmd::MisiExplorer | Cmd::Random | Cmd::ImportKfr | Cmd::Share => {
                Home::Navigate
            }
            Cmd::AddBookmark | Cmd::ManageBookmarks => Home::NavigateBookmarks,
            Cmd::HelpReference
            | Cmd::Welcome
            | Cmd::Diagnostics
            | Cmd::Report
            | Cmd::Accelerated
            | Cmd::CheckUpdates => Home::Help,
            Cmd::Languages
            | Cmd::ZoomIn
            | Cmd::ZoomOut
            | Cmd::ClickZoom
            | Cmd::NextPalette
            | Cmd::Fullscreen => Home::Toolbar,
        }
    }

    /// Its shortcut, written as the menus write it.
    pub(crate) fn keys(self) -> &'static str {
        match self {
            Cmd::Snapshot => "Ctrl+S",
            Cmd::Undo => "Ctrl+Z",
            Cmd::Redo => "Ctrl+Y",
            Cmd::LivePanel => "B",
            Cmd::FindMinibrot => "M",
            Cmd::AutoZoom => "A",
            Cmd::HelpReference => "F1",
            _ => "",
        }
    }
}

/// A coloring method's message, for its English name (`ColoringLabel::label` gives it in the
/// language in use). A method added to the table without one here does not compile.
fn method_msg(m: ColorMethod) -> Msg {
    match m {
        ColorMethod::Smooth => id::color_method_smooth,
        ColorMethod::Stripe => id::color_method_stripe,
        ColorMethod::TriangleIneq => id::color_method_triangle,
        ColorMethod::OrbitTrap => id::color_method_trap,
        ColorMethod::Distance => id::color_method_distance,
        ColorMethod::Fringe => id::color_method_fringe,
        ColorMethod::Decomposition => id::color_method_decomposition,
        ColorMethod::OrbitShape => id::color_method_orbit_shape,
    }
}

/// The English text of `m`, or "" when the language in use is English (so it is not searched
/// twice).
fn english_of(m: Msg) -> String {
    if crate::i18n::active().tag == "en" {
        String::new()
    } else {
        crate::i18n::english().text(m)
    }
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

/// One entry's score for folded `q`: its name first, then its English name a little below, then its
/// hover text far below either.
pub(crate) fn score_entry(q: &str, e: &Entry) -> u32 {
    let name = score_text(q, &fold(&e.name));
    let english = score_text(q, &fold(&e.english)).saturating_sub(100);
    let hint = if fold(&e.hint).contains(q) { 100 } else { 0 };
    name.max(english).max(hint)
}

/// The entries to list for `query`, best first. Empty: the recent ones, newest first, then every
/// command in the menus' order. Ties go to the more recently used, then to the shorter name.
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
    let mut scored: Vec<(u32, usize, usize, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let s = score_entry(&q, e);
            (s > 0).then(|| (s, recent_pos(e), e.name.chars().count(), i))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    scored.into_iter().map(|t| t.3).collect()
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
    rank_fn: impl Fn(&str) -> Vec<usize>,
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

impl FractadyneApp {
    /// Every entry, as things stand now: rebuilt each frame the palette is open, so a switch's
    /// state and what can run follow what the frame does.
    pub(crate) fn palette_entries(&self) -> Vec<Entry> {
        let mut v = Vec::with_capacity(220);
        for c in Cmd::ALL {
            v.push(self.cmd_entry(c));
        }
        // The three ways to show a formula (Fractal ▸ Show), as the menu words them.
        let family = self.fractal.display_name();
        let can_julia = self.fractal.supports_julia();
        for (m, idn, name, hint, none) in [
            (
                ShowMode::Set,
                "show.set",
                tr!(menu_show_set, name = family.as_str()),
                tr!(menu_show_set_hover, name = family.as_str()),
                None,
            ),
            (
                ShowMode::Julia,
                "show.julia",
                tr!(menu_show_julia),
                tr!(menu_show_julia_hover, name = family.as_str()),
                Some(tr!(menu_show_julia_none, name = family.as_str())),
            ),
            (
                ShowMode::Both,
                "show.both",
                tr!(menu_show_both),
                tr!(menu_show_both_hover, name = family.as_str()),
                Some(tr!(menu_show_both_none, name = family.as_str())),
            ),
        ] {
            let english = match m {
                ShowMode::Set => String::new(),
                ShowMode::Julia => english_of(id::menu_show_julia),
                ShowMode::Both => english_of(id::menu_show_both),
            };
            v.push(Entry {
                id: idn.into(),
                kind: Kind::Command,
                name,
                english,
                hint,
                place: Home::Fractal.label(),
                keys: "",
                state: Some(self.show_mode() == m),
                unavailable: if can_julia { None } else { none },
                action: Action::Show(m),
            });
        }
        // The fractals, as the picker lists them; the custom formula is its own command.
        let mut kinds: Vec<FractalKind> = FractalKind::ALL
            .into_iter()
            .filter(|k| *k != FractalKind::Custom)
            .collect();
        for k in FractalKind::AUTOMATA
            .into_iter()
            .chain(FractalKind::LSYSTEMS)
        {
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        for k in kinds {
            v.push(Entry {
                id: format!("fractal.{}", k.name()),
                kind: Kind::Fractal,
                name: k.display_name(),
                english: String::new(),
                hint: k.menu_hint(),
                place: Home::Fractal.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Fractal(k),
            });
        }
        // The coloring methods, grayed where the family cannot color by them, with the method
        // list's reason.
        let caps = self.caps_now();
        let family_name = self.fractal.display_name();
        for m in ColorMethod::ALL {
            let unavailable = m.lacks(caps).map(|l| match l {
                Lacks::DistanceEstimate => self.no_derivative_reason(),
                Lacks::OrbitStatistics => {
                    tr!(coloring_needs_statistics, family = family_name.clone())
                }
            });
            v.push(Entry {
                id: format!("method.{}", m.key()),
                kind: Kind::Method,
                name: m.label(),
                english: english_of(method_msg(m)),
                hint: crate::ui::method_list::group_label(m.group()),
                place: format!("{} ▸ {}", tr!(menu_color), tr!(menu_color_method)),
                keys: "",
                state: None,
                unavailable,
                action: Action::Method(m),
            });
        }
        // The palettes: the presets, the saved gradients, then the three of the Palette menu's end.
        let palette_place = format!("{} ▸ {}", tr!(menu_color), tr!(menu_color_palette));
        for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
            v.push(Entry {
                id: format!("palette.{}", p.id),
                kind: Kind::Palette,
                name: p.name.to_string(),
                english: String::new(),
                hint: String::new(),
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Preset(i),
            });
        }
        for (i, sg) in self.saved_gradients.iter().enumerate() {
            v.push(Entry {
                id: format!("gradient.{}", sg.name),
                kind: Kind::Palette,
                name: sg.name.clone(),
                english: String::new(),
                hint: String::new(),
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Saved(i),
            });
        }
        for (idn, name, msg, action) in [
            (
                "palette.custom",
                tr!(menu_color_custom),
                id::menu_color_custom,
                Action::Custom,
            ),
            (
                "palette.duotone",
                tr!(menu_color_duotone),
                id::menu_color_duotone,
                Action::Duotone,
            ),
            (
                "palette.binary",
                tr!(menu_color_binary),
                id::menu_color_binary,
                Action::Binary,
            ),
        ] {
            v.push(Entry {
                id: idn.into(),
                kind: Kind::Palette,
                name,
                english: english_of(msg),
                hint: if action == Action::Binary {
                    tr!(menu_color_binary_hover)
                } else {
                    String::new()
                },
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action,
            });
        }
        // The places: the Navigate menu's landmarks and its exact points, then the bookmarks.
        for (i, (name, ..)) in crate::FAMOUS.iter().enumerate() {
            v.push(Entry {
                id: format!("place.{name}"),
                kind: Kind::Place,
                name: name.to_string(),
                english: String::new(),
                hint: String::new(),
                place: Home::Navigate.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Landmark(i),
            });
        }
        let exact_place = format!("{} ▸ {}", tr!(menu_navigate), tr!(menu_navigate_exact));
        for (i, (name, ..)) in crate::EXPRESSION_POI.iter().enumerate() {
            v.push(Entry {
                id: format!("exact.{name}"),
                kind: Kind::Place,
                name: name.to_string(),
                english: String::new(),
                hint: String::new(),
                place: exact_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Exact(i),
            });
        }
        for (i, b) in self.bookmarks.iter().enumerate() {
            v.push(Entry {
                id: format!("bookmark.{}", b.name),
                kind: Kind::Bookmark,
                name: b.name.clone(),
                english: String::new(),
                hint: String::new(),
                place: Home::NavigateBookmarks.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Bookmark(i),
            });
        }
        // The Help window's topics.
        for (i, english) in crate::help::SECTION_NAMES.iter().enumerate() {
            let name = crate::help::section_title(i);
            v.push(Entry {
                id: format!(
                    "help-topic.{}",
                    english.to_ascii_lowercase().replace(' ', "-")
                ),
                kind: Kind::Help,
                english: if name == *english {
                    String::new()
                } else {
                    english.to_string()
                },
                name,
                hint: String::new(),
                place: tr!(app_help_title),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Help(i),
            });
        }
        v
    }

    /// A command's entry: its name and hover text as its menu item shows them now (a few change
    /// with the state, as the menu's do), its switch, and why it cannot run.
    fn cmd_entry(&self, c: Cmd) -> Entry {
        let name = match c {
            Cmd::AutoZoom if self.autopilot.active => tr!(menu_tools_autopilot_stop),
            Cmd::NextPalette => {
                tr!(
                    menu_toolbar_next_palette_hover,
                    name = fractadyne_color::PRESETS[self.coloring.palette_idx].name
                )
            }
            _ => crate::i18n::text(c.name_id()),
        };
        let english = match c {
            Cmd::NextPalette => String::new(),
            _ => english_of(c.name_id()),
        };
        let hint = match c {
            Cmd::Snapshot => self.snapshot_hover_text(),
            Cmd::CustomFormula => FractalKind::Custom.menu_hint(),
            Cmd::CheckUpdates => tr!(
                menu_help_check_updates_hover,
                track = self.update_track.as_str()
            ),
            Cmd::ClickZoom => {
                let factor = format!("{:.0}", self.render_cfg.click_zoom_factor);
                tr!(menu_toolbar_click_zoom_hover, factor = factor)
            }
            _ => c.hint_id().map(crate::i18n::text).unwrap_or_default(),
        };
        Entry {
            id: c.id().into(),
            kind: Kind::Command,
            name,
            english,
            hint,
            place: c.home().label(),
            keys: c.keys(),
            state: self.cmd_state(c),
            unavailable: self.cmd_unavailable(c),
            action: Action::Cmd(c),
        }
    }

    /// An on/off command's state, as its menu checkbox or toolbar toggle shows it.
    fn cmd_state(&self, c: Cmd) -> Option<bool> {
        Some(match c {
            Cmd::ControlPanel => self.dialogs.right_panel_open,
            Cmd::Minimap => self.dialogs.minimap,
            Cmd::PerfPanel => self.perf.enabled,
            Cmd::Timestamp => self.render_cfg.show_timestamp,
            Cmd::ZoomTarget => self.render_cfg.show_zoom_target,
            Cmd::Watermark => self.watermark,
            Cmd::AutoZoom => self.autopilot.active,
            Cmd::OrbitOverlay => self.anim.show_orbits,
            Cmd::OrbitNormalize => self.anim.orbit_normalize,
            Cmd::ClickZoom => self.click_zoom,
            Cmd::Fullscreen => self.fullscreen,
            _ => return None,
        })
    }

    /// Why `c` cannot run now, in the words its menu item uses when it is grayed; the palette's
    /// own words where the menu item has none.
    fn cmd_unavailable(&self, c: Cmd) -> Option<String> {
        let generic = || Some(tr!(cmd_palette_unavailable));
        match c {
            Cmd::SaveLife if self.fractal != FractalKind::Life => generic(),
            Cmd::SaveLsystem | Cmd::ExportSvg if self.fractal != FractalKind::LSystem => generic(),
            Cmd::Undo if self.nav.undo.len() <= 1 => generic(),
            Cmd::Redo if self.nav.redo.is_empty() => generic(),
            Cmd::FindMinibrot | Cmd::Solver if !self.caps_now().nucleus_finder => {
                Some(if self.fractal.caps().nucleus_finder {
                    tr!(masses_no_solver)
                } else {
                    tr!(menu_tools_no_nucleus, name = self.fractal.display_name())
                })
            }
            Cmd::AutoZoom if self.dual => Some(tr!(menu_autopilot_dual_hover)),
            Cmd::OrbitNormalize if !self.anim.show_orbits => generic(),
            Cmd::RenderTour if self.playback.is_none() && self.tour_render.child.is_none() => {
                generic()
            }
            Cmd::ClosePlayer if self.playback.is_none() => generic(),
            Cmd::RenderFarm if self.playback.is_none() && !self.farm_controller.active() => {
                generic()
            }
            Cmd::LastBenchmark if self.bench.report.is_none() => generic(),
            _ => None,
        }
    }

    /// Runs `c` exactly as its menu item or toolbar button does.
    pub(crate) fn run_cmd(&mut self, ctx: &egui::Context, c: Cmd) {
        match c {
            Cmd::OpenView => self.open_view(ctx),
            Cmd::Gallery => {
                self.gallery.open = true;
                self.scan_gallery();
            }
            Cmd::Export => self.export.open = true,
            Cmd::Snapshot => self.snapshot(ctx),
            Cmd::OpenLife => self.life_open_file(),
            Cmd::LifeText => self.life.text_open = true,
            Cmd::SaveLife => self.life_save_file(),
            Cmd::OpenLsystem => self.lsystem_open_file(),
            Cmd::SaveLsystem => self.lsystem_save_file(),
            Cmd::ExportSvg => self.lsystem_export_svg(),
            Cmd::RenderClient => self.open_farm_client(),
            Cmd::RefCache => self.dialogs.orbit_cache_open = true,
            Cmd::ResetApp => self.dialogs.reset_confirm_open = true,
            Cmd::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::CustomFormula => self.open_formula_dialog(),
            Cmd::FormulaLibrary => self.formula_library.open = true,
            Cmd::ZoomHome => {
                let now = ctx.input(|i| i.time);
                self.zoom_home(now);
            }
            Cmd::ResetView => self.reset_view(),
            Cmd::Undo => self.undo_view(),
            Cmd::Redo => self.redo_view(),
            Cmd::ControlPanel => self.dialogs.right_panel_open = !self.dialogs.right_panel_open,
            Cmd::Minimap => self.dialogs.minimap = !self.dialogs.minimap,
            Cmd::PerfPanel => self.perf.enabled = !self.perf.enabled,
            Cmd::Timestamp => self.render_cfg.show_timestamp = !self.render_cfg.show_timestamp,
            Cmd::ZoomTarget => self.render_cfg.show_zoom_target = !self.render_cfg.show_zoom_target,
            Cmd::LivePanel => self.blinken.cycle(),
            Cmd::Watermark => self.watermark = !self.watermark,
            Cmd::PreviewMethods => self.method_sheet.open = true,
            Cmd::CustomColoring => self.color_hook_dialog.open = true,
            Cmd::BrowsePalettes => self
                .palette_browser
                .open_for(crate::ui::palette_browser::BrowserTarget::Outside),
            Cmd::EditGradient => self.coloring.palette_editor_open = true,
            Cmd::ResetColoring => self.reset_coloring_settings(),
            Cmd::FindMinibrot => self.find_minibrot(ctx),
            Cmd::Solver => self.open_goto(),
            Cmd::AutoZoom => self.toggle_autopilot(ctx),
            Cmd::OrbitOverlay => self.anim.show_orbits = !self.anim.show_orbits,
            Cmd::OrbitNormalize => self.anim.orbit_normalize = !self.anim.orbit_normalize,
            Cmd::PlayTour => self.load_script(),
            Cmd::TourFromView => self.open_script_export(),
            Cmd::ZoomVideo => self.open_zoom_video(),
            Cmd::RenderTour => self.open_tour_render(),
            Cmd::ClosePlayer => self.stop_playback(),
            Cmd::RenderFarm => self.open_farm_controller(),
            Cmd::Benchmark => self.dialogs.bench_dialog_open = true,
            Cmd::LastBenchmark => self.dialogs.bench_open = true,
            Cmd::GoTo => self.open_goto(),
            Cmd::MisiExplorer => self.open_misiurewicz_explorer(),
            Cmd::Random => self.random_location(ctx),
            Cmd::ImportKfr => self.import_kfr(ctx),
            Cmd::Share => self.open_share(),
            Cmd::AddBookmark => self.add_bookmark(""),
            Cmd::ManageBookmarks => self.dialogs.bookmarks_open = true,
            Cmd::HelpReference => self.dialogs.help_open = true,
            Cmd::Welcome => self.dialogs.welcome_open = true,
            Cmd::Diagnostics => self.diagnostics.open = true,
            Cmd::Report => self.report.open = true,
            Cmd::Accelerated => self.dialogs.accelerated_open = true,
            Cmd::CheckUpdates => self.start_update_check(true),
            Cmd::Languages => self.language.window_open = true,
            Cmd::ZoomIn => self.zoom_center(crate::TOOLBAR_ZOOM_IN_FACTOR),
            Cmd::ZoomOut => self.zoom_center(crate::TOOLBAR_ZOOM_OUT_FACTOR),
            Cmd::ClickZoom => self.click_zoom = !self.click_zoom,
            Cmd::NextPalette => {
                self.coloring.palette_idx =
                    (self.coloring.palette_idx + 1) % fractadyne_color::PRESETS.len();
            }
            Cmd::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
        }
    }

    /// Runs an entry's action, as its menu does.
    fn run_palette_action(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::Cmd(c) => self.run_cmd(ctx, c),
            Action::Fractal(k) => self.set_fractal(k),
            Action::Show(m) => self.set_show_mode(m),
            Action::Method(m) => self.coloring.color_method = m,
            Action::Preset(i) => {
                self.coloring.palette_idx = i;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
            }
            Action::Saved(i) => self.apply_saved_gradient(i),
            Action::Custom => {
                if self.coloring.custom_palette.is_empty() {
                    self.coloring.custom_palette = self.preset_as_stops(self.coloring.palette_idx);
                }
                self.coloring.use_custom_palette = true;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
            }
            Action::Duotone => {
                self.coloring.use_duotone = true;
                self.coloring.use_custom_palette = false;
                self.coloring.use_binary = false;
            }
            Action::Binary => {
                self.coloring.use_binary = true;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
            }
            Action::Landmark(i) => {
                let (name, cx, cy, mag) = crate::FAMOUS[i];
                self.goto_location(cx, cy, mag, name, ctx);
            }
            Action::Exact(i) => {
                let (name, re, im, mag) = crate::EXPRESSION_POI[i];
                self.goto_expression(re, im, mag, name, ctx);
            }
            Action::Bookmark(i) => self.bookmark_jump(i),
            Action::Help(i) => {
                self.dialogs.help_section = i;
                self.dialogs.help_open = true;
            }
        }
    }

    /// Opens the palette (Ctrl+P, the toolbar's search button, Help ▸ Find a command…).
    pub(crate) fn open_command_palette(&mut self) {
        self.cmd_palette.show();
    }

    /// Draws the palette while it is open and takes what was chosen as a target for the end of the
    /// frame. An entry that cannot run stays listed with its reason, and Enter on it does nothing.
    pub(crate) fn draw_command_palette(&mut self, ctx: &egui::Context) {
        if !self.cmd_palette.open {
            return;
        }
        let entries = self.palette_entries();
        let recent = self.cmd_palette.recent.clone();
        let out = palette_ui(ctx, &mut self.cmd_palette, &entries, |q| {
            rank(&entries, q, &recent)
        });
        self.cmd_palette.field_focused = ctx.memory(|m| m.has_focus(field_id()));
        self.cmd_palette.shown = out
            .order
            .iter()
            .take(40)
            .map(|&i| entries[i].id.clone())
            .collect();
        self.cmd_palette.shown_unavailable = out
            .order
            .iter()
            .take(40)
            .filter_map(|&i| {
                entries[i]
                    .unavailable
                    .clone()
                    .map(|why| (entries[i].id.clone(), why))
            })
            .collect();
        if let Some((i, ctrl)) = out.run {
            let e = &entries[i];
            if e.unavailable.is_none() {
                self.cmd_palette.pending = Some(Pending {
                    id: e.id.clone(),
                    action: e.action,
                });
                // Ctrl+Enter keeps the palette open on a switch, so several can be set in a row.
                if !(ctrl && e.state.is_some()) {
                    self.cmd_palette.open = false;
                }
            }
        }
        if out.close {
            self.cmd_palette.open = false;
        }
        ctx.request_repaint();
    }

    /// Runs the entry chosen this frame, once the frame's UI is done (design §3.7), and notes it as
    /// recently used.
    pub(crate) fn run_palette_pending(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.cmd_palette.pending.take() {
            self.cmd_palette.note_used(&p.id);
            self.run_palette_action(ctx, p.action);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/command_palette/tests.rs"]
mod tests;
