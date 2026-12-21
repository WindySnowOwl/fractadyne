//! The palette's model: an entry (`Entry`, its `Kind` and `Action`), the chosen entry waiting for the frame's end (`Pending`), and the commands (`Cmd`, `Home`) with their tables.

use super::*;

/// An entry chosen, waiting for the end of the frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pending {
    pub(crate) id: String,
    pub(crate) action: Action,
    /// Chosen with Ctrl+Enter: a setting's switch is flipped rather than shown.
    pub(crate) ctrl: bool,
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
    Setting,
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
            Kind::Setting => tr!(cmd_palette_kind_setting),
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
    /// Searched as its name is, not shown: a row under a heading inside its section is found by
    /// the heading and its label together ("Auto-zoom priority" finds Priority under Auto-zoom).
    /// "" for most.
    pub(crate) alias: String,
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
    /// A control panel setting: an index into [`SETTINGS`].
    Setting(usize),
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
    Settings,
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
    LivePanel,
    PreviewMethods,
    CustomColoring,
    BrowsePalettes,
    EditGradient,
    ResetColoring,
    /// Turn off extras, or Turn extras back on (stage B11, `extras`).
    Extras,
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
    /// Pause all animations, or Resume (stage B10): the status bar's Animating item, and P.
    PauseAnimations,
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
    StatusBar,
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
            Home::StatusBar => tr!(cmd_palette_place_status_bar),
        }
    }
}

impl Cmd {
    pub(crate) const ALL: [Cmd; 65] = [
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
        Cmd::Settings,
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
        Cmd::LivePanel,
        Cmd::PreviewMethods,
        Cmd::CustomColoring,
        Cmd::BrowsePalettes,
        Cmd::EditGradient,
        Cmd::ResetColoring,
        Cmd::Extras,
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
        Cmd::PauseAnimations,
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
            Cmd::Settings => "file.settings",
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
            Cmd::LivePanel => "view.live-panel",
            Cmd::PreviewMethods => "color.preview-methods",
            Cmd::CustomColoring => "color.custom-coloring",
            Cmd::BrowsePalettes => "color.browse-palettes",
            Cmd::EditGradient => "color.edit-gradient",
            Cmd::ResetColoring => "color.reset-settings",
            Cmd::Extras => "color.extras",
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
            Cmd::PauseAnimations => "status.pause-animations",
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
            Cmd::Settings => id::menu_file_settings_open,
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
            Cmd::LivePanel => id::menu_view_live_panel,
            Cmd::PreviewMethods => id::method_sheet_open,
            Cmd::CustomColoring => id::color_hook_open,
            Cmd::BrowsePalettes => id::menu_color_browse,
            Cmd::EditGradient => id::menu_color_edit_gradient,
            Cmd::ResetColoring => id::menu_color_reset_settings,
            Cmd::Extras => id::menu_color_extras_off,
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
            Cmd::PauseAnimations => id::cmd_pause_animations,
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
            Cmd::Settings => id::menu_file_settings_open_hover,
            Cmd::RefCache => id::menu_settings_refcache_hover,
            Cmd::ResetApp => id::menu_file_reset_hover,
            Cmd::FormulaLibrary => id::menu_fractal_library_hover,
            Cmd::ZoomHome => id::menu_view_zoom_home_hover,
            Cmd::ResetView => id::menu_view_reset_hover,
            Cmd::ControlPanel => id::menu_view_control_panel_hover,
            Cmd::Minimap => id::menu_view_minimap_hover,
            Cmd::Timestamp => id::menu_view_timestamp_hover,
            Cmd::LivePanel => id::menu_view_live_panel_hover,
            Cmd::PreviewMethods => id::method_sheet_open_hover,
            Cmd::CustomColoring => id::color_hook_open_hover,
            Cmd::BrowsePalettes => id::menu_color_browse_hover,
            Cmd::ResetColoring => id::menu_color_reset_settings_hover,
            Cmd::Extras => id::menu_color_extras_off_hover,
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
            Cmd::PauseAnimations => id::animating_pause_hover,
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
            | Cmd::Settings
            | Cmd::Quit => Home::File,
            // In the Settings window (stage B1, design §4.1).
            Cmd::RefCache | Cmd::ResetApp => Home::FileSettings,
            Cmd::CustomFormula | Cmd::FormulaLibrary => Home::Fractal,
            Cmd::ZoomHome
            | Cmd::ResetView
            | Cmd::Undo
            | Cmd::Redo
            | Cmd::ControlPanel
            | Cmd::Minimap
            | Cmd::PerfPanel
            | Cmd::Timestamp
            | Cmd::LivePanel => Home::View,
            Cmd::PreviewMethods
            | Cmd::CustomColoring
            | Cmd::BrowsePalettes
            | Cmd::EditGradient
            | Cmd::ResetColoring
            | Cmd::Extras => Home::Color,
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
            Cmd::PauseAnimations => Home::StatusBar,
        }
    }

    /// Its shortcut, written as the menus write it.
    pub(crate) fn keys(self) -> &'static str {
        match self {
            Cmd::Snapshot => "Ctrl+S",
            Cmd::Undo => "Ctrl+Z / Backspace",
            Cmd::Redo => "Ctrl+Y / Shift+Backspace",
            Cmd::LivePanel => "B",
            Cmd::FindMinibrot => "M",
            Cmd::AutoZoom => "A",
            Cmd::PauseAnimations => "P",
            Cmd::HelpReference => "F1",
            _ => "",
        }
    }

    /// The icon before its name in its menu (stage A3).
    pub(crate) fn menu_icon(self) -> Option<&'static str> {
        use crate::icons as i;
        Some(match self {
            Cmd::OpenView => i::OPEN,
            Cmd::Gallery | Cmd::PreviewMethods | Cmd::BrowsePalettes => i::GALLERY,
            Cmd::Export | Cmd::SaveLife | Cmd::SaveLsystem | Cmd::ExportSvg => i::SAVE,
            Cmd::Snapshot => i::SNAPSHOT,
            Cmd::OpenLife | Cmd::OpenLsystem | Cmd::ImportKfr => i::IMPORT,
            Cmd::LifeText => i::PASTE,
            Cmd::Settings => i::SETTINGS,
            Cmd::Quit => i::QUIT,
            Cmd::ZoomHome => i::HOME,
            Cmd::ResetView => i::RESET_VIEW,
            Cmd::CustomColoring => i::EDIT,
            Cmd::Random => i::RANDOM,
            Cmd::Share => i::SHARE,
            Cmd::AddBookmark => i::BOOKMARK,
            _ => return None,
        })
    }

    /// Its toolbar button's icon, for a command the toolbar has (stage A3).
    pub(crate) fn tool_icon(self) -> Option<&'static str> {
        use crate::icons as i;
        Some(match self {
            Cmd::OpenView => i::OPEN,
            Cmd::Gallery => i::GALLERY,
            Cmd::Export => i::SAVE,
            Cmd::Snapshot => i::SNAPSHOT,
            Cmd::Share => i::SHARE,
            Cmd::ZoomIn => i::ZOOM_IN,
            Cmd::ZoomOut => i::ZOOM_OUT,
            Cmd::ClickZoom => i::CLICK_ZOOM,
            Cmd::AutoZoom => i::AUTOPILOT,
            Cmd::ResetView => i::RESET_VIEW,
            Cmd::ZoomHome => i::HOME,
            Cmd::NextPalette => i::PALETTE,
            Cmd::PerfPanel => i::PERF,
            Cmd::Fullscreen => i::FULLSCREEN,
            _ => return None,
        })
    }

    /// A menu leaves it out, rather than graying it, where it cannot run: what saves a Life
    /// universe or an L-system shows only in one, and the last benchmark only once there is one.
    pub(crate) fn hidden_when_unavailable(self) -> bool {
        matches!(self, Cmd::SaveLife | Cmd::SaveLsystem | Cmd::ExportSvg | Cmd::LastBenchmark)
    }

    /// The toolbar leaves it out for a family it does nothing for, or nothing a button beside it
    /// does not. A Life universe and an L-system drawing have no fractal edge for auto-zoom to dive
    /// into (on a Life universe it steered by the Mandelbrot set's and ended inside one cell,
    /// 2026-12-18), and their Reset view is Zoom home (`zoom_home` frames the pattern or the drawing
    /// through `reset_view`). Their own group in Julia's slot is wider than Julia's; without these
    /// two their bar fits one row at 1280 px. The menus keep both, Auto-zoom grayed with its reason.
    pub(crate) fn off_toolbar_for(self, kind: FractalKind) -> bool {
        !kind.is_escape_time() && matches!(self, Cmd::AutoZoom | Cmd::ResetView)
    }
}

/// A coloring method's message, for its English name (`ColoringLabel::label` gives it in the
/// language in use). A method added to the table without one here does not compile.
pub(crate) fn method_msg(m: ColorMethod) -> Msg {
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
pub(crate) fn english_of(m: Msg) -> String {
    if crate::i18n::active().tag == "en" {
        String::new()
    } else {
        crate::i18n::english().text(m)
    }
}

/// A heading and a label as one phrase, as a one-line label would say it: with a space between,
/// or none in a script written without spaces between words (`Jpan`, `Hans`, `Hant`: 自动缩放 and
/// 优先级 make 自动缩放优先级). `script` is the language's ISO 15924 code.
pub(crate) fn heading_and_label(script: &str, heading: &str, label: &str) -> String {
    let sep = if matches!(script, "Jpan" | "Hans" | "Hant" | "Thai" | "Khmr") {
        ""
    } else {
        " "
    };
    format!("{heading}{sep}{label}")
}
