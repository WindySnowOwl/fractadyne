//! The control panel's settings (stage A2, design §3.6, §4.7): the reveal's timing, the sections, where each setting's row is, and the `SETTINGS` table.

use super::*;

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
