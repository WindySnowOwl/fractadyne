//! In-crate UI surfaces: the `draw_*` methods split out of `main.rs` as `impl FractadyneApp`
//! blocks, grouped by area (REFACTOR-PLAN Phase 3, intra-crate UI split). Because these stay in
//! the same crate, they keep full `&mut self` access to the app state — no `pub` widening, no
//! borrowed-context plumbing, no crate-graph inversion (see the Phase 3 analysis for why a
//! separate `fractadyne-ui` crate was rejected). Splitting one inherent `impl` across submodule
//! files is a plain Rust capability; the moves are verbatim.

pub(crate) mod central;
pub(crate) mod command_palette;
mod dialogs;
pub(crate) mod formula_dialog;
pub(crate) mod formula_editor;
pub(crate) mod formula_keypad;
pub(crate) mod formula_library;
pub(crate) mod formula_slice;
pub(crate) mod formula_sliders;
pub(crate) mod palette_browser;
pub(crate) mod masses_panel;
pub(crate) mod mass_pick;
pub(crate) mod optics_panel;
pub(crate) mod method_list;
pub(crate) mod method_sheet;
pub(crate) mod color_hook_dialog;
pub(crate) mod sheet_fill;
pub(crate) mod sheet_render;
pub(crate) mod textbook;
pub(crate) mod menus;
pub(crate) mod language;
mod panels;
mod settings_window;
/// The panel's labeled-row helper, for sections drawn outside `panels` (the Life section).
pub(crate) use panels::{labelled, labelled_at};
/// Records where each frame's clicks land, for the sliders' double-click reset (`update` calls it).
pub(crate) use panels::note_clicks;
pub(crate) use dialogs::{crash_dialog_text, open_in_file_manager};
/// The top bar's tally and measure, for the Life and L-system groups it draws and `LayoutRects`.
pub(crate) use menus::{TopBarFit, TopBarMeasure};
pub(crate) mod diagnostics;
mod orbit_cache;
pub(crate) mod autopilot_overlay;
pub(crate) mod blinken_overlay;
pub(crate) mod misiurewicz_explorer;
pub(crate) mod timestamp_overlay;
pub(crate) mod tour_render;
pub(crate) mod zoom_video;
pub(crate) mod farm_client;
pub(crate) mod farm_controller;
mod second_gpu;
