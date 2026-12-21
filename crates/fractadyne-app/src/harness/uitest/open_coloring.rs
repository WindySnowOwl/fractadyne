//! The `--uitest` screens of one family: the coloring methods, the inside, the statistics, the edges and the effects (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_coloring(&mut self, _ctx: &egui::Context, s: Screen) {
        match s {
            Screen::NoDerivative => {
                self.dialogs.right_panel_open = true;
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::BurningShip);
                self.coloring.color_method = crate::ColorMethod::Distance;
                self.effects.light = true;
                self.effects.de = true;
                self.dialogs.uitest_effects_open = Some(true);
            }
            // The same restore as NoDerivative's (`uitest_effects_open`, in `uitest_close_all`).
            Screen::NoStatistics => {
                self.dialogs.right_panel_open = true;
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Newton);
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.dialogs.uitest_effects_open = Some(true);
            }
            Screen::MethodList | Screen::MethodListNoDerivative | Screen::MethodTooltipRecalculates => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(if matches!(s, Screen::MethodListNoDerivative) {
                    crate::FractalKind::BurningShip
                } else {
                    crate::FractalKind::Mandelbrot
                });
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.dialogs.right_panel_open = true;
                self.dialogs.open_method_list = true;
                if matches!(s, Screen::MethodTooltipRecalculates) {
                    self.dialogs.uitest_method_tooltip = Some(crate::ColorMethod::Decomposition);
                }
            }
            Screen::MethodSheet => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.method_sheet.open = true;
            }
            // The home view as `method-sheet` left it, colored by Triangle: calculated again live.
            Screen::MethodSheetCalculated => {
                self.coloring.color_method = crate::ColorMethod::TriangleIneq;
                self.method_sheet.open = true;
            }
            // The deep view as the steps before left it, with a budget of 0; the Decomposition
            // cell's Render, through the function the button calls.
            Screen::InsideSolid => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.reset_view();
                // Fixed iterations for the inside steps, not automatic ones: on PLUTO's two cards the
                // automatic budget was still moving across these steps (the RX 6800 XT 8192 at
                // inside-solid, 2000 at inside-color; the RTX 3070 5120, then 8192), each move a pass
                // of its own, which inside-color's recolor check (no pass) counted against the color
                // on every walk (2026-11-26). 2000 is what the automatic budget is here on the RTX
                // 3080 in a full walk (the earlier steps' count is its floor at this depth), so its
                // pictures are unchanged.
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.use_binary = false;
                self.coloring.use_duotone = false;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.dialogs.right_panel_open = true;
            }
            // The view as the step before left it.
            Screen::InsideColor => {
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.interior_color = UITEST_INSIDE_COLOR;
                self.dialogs.right_panel_open = true;
            }
            Screen::InsideTrap | Screen::InsidePalette | Screen::InsideFit => {
                self.coloring.interior = Some(crate::InteriorMode::Trap);
                if matches!(s, Screen::InsidePalette | Screen::InsideFit) {
                    self.coloring.interior_palette = fractadyne_color::preset_by_id("ice");
                }
                self.coloring.interior_fit = matches!(s, Screen::InsideFit);
                self.dialogs.right_panel_open = true;
            }
            Screen::InsideSolidUnderTrap => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.dialogs.right_panel_open = true;
            }
            // The home view as inside-solid draws it (its fixed iterations; the default inside color,
            // which the inside's mask is keyed to), under Orbit shape's Path length (§15).
            Screen::InsideShapeSolid => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.reset_view();
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::OrbitShape;
                self.coloring.orbit_shape = fractadyne_core::coloring::ShapeKind::Path;
                self.coloring.shape_tail = false;
                self.coloring.use_binary = false;
                self.coloring.use_duotone = false;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.interior_color = fractadyne_state::default_interior_color();
                self.coloring.interior_palette = None;
                self.dialogs.right_panel_open = true;
            }
            // ...and only the inside changed to the orbit's shape.
            Screen::InsideShape => {
                self.coloring.interior = Some(crate::InteriorMode::Shape);
                self.dialogs.right_panel_open = true;
            }
            // The view as the steps before left it, as inside-palette colored it (Smooth, the trap
            // inside in Ice), with the browser choosing the inside's palette.
            Screen::InsidePaletteBrowser => {
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Trap);
                self.coloring.interior_palette = fractadyne_color::preset_by_id("ice");
                self.coloring.interior_fit = false;
                self.dialogs.right_panel_open = true;
                // No tag filter (palette-browser-tags leaves "warm" on, which hides Mondrian's tile:
                // the pointer then had nothing to rest on in the full walk), on the set's pane.
                self.palette_browser.filter.clear();
                self.palette_browser.panes = crate::ui::palette_browser::BrowserPanes::Set;
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Inside);
                // Onto Mondrian's tile, as palette-preview does onto Ice's row: several events, the
                // first land before the tiles have drawn.
                if let Some(m) = fractadyne_color::preset_by_id("mondrian") {
                    use crate::palette_preview::InsideRow;
                    self.harness.uitest_pointer = std::iter::repeat_n(crate::UiPointer::OnInsideRow(InsideRow::Preset(m)), 30).collect();
                }
            }
            // The rabbit's Julia set filling the window at 1x, as `inside-solid` sets its view up
            // (fixed iterations, Smooth; the inside in the outside palette, as a user first sees
            // the basins): the control, then the basins.
            Screen::BasinSolid | Screen::Basin => {
                if matches!(s, Screen::BasinSolid) {
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.set_show_mode(crate::ShowMode::Julia);
                    self.julia_pin = None;
                    self.julia_c = UITEST_BASIN_C;
                    self.viewport.reset_to(0.0, 0.0);
                    self.invalidate_refs();
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.color_method = crate::ColorMethod::Smooth;
                    self.coloring.use_binary = false;
                    self.coloring.use_duotone = false;
                    self.coloring.interior_fit = false;
                }
                self.coloring.interior = Some(if matches!(s, Screen::Basin) {
                    crate::InteriorMode::Basin
                } else {
                    crate::InteriorMode::Solid
                });
                self.dialogs.right_panel_open = true;
            }
            // The home view (fixed iterations, Smooth, the inside in the outside palette): the
            // control, then the period under the multiplier's shading, then under the trap's.
            Screen::PeriodSolid | Screen::Period | Screen::PeriodTrap | Screen::PeriodDistance => {
                if matches!(s, Screen::PeriodSolid) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.reset_view();
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.color_method = crate::ColorMethod::Smooth;
                    self.coloring.use_binary = false;
                    self.coloring.use_duotone = false;
                    self.coloring.interior_palette = None;
                    self.coloring.period_strength =
                        fractadyne_core::coloring::PERIOD_STRENGTH_DEFAULT;
                }
                self.coloring.interior = Some(match s {
                    Screen::PeriodSolid => crate::InteriorMode::Solid,
                    // The inside by its distance (coloring plan G1), which the same walk finds.
                    Screen::PeriodDistance => crate::InteriorMode::Distance,
                    _ => crate::InteriorMode::Period,
                });
                self.coloring.period_shade = if matches!(s, Screen::PeriodTrap) {
                    fractadyne_core::coloring::PeriodShade::Trap
                } else {
                    fractadyne_core::coloring::PeriodShade::Multiplier
                };
                self.dialogs.right_panel_open = true;
            }
            // The seahorse valley (the palette-aa steps' view) under the orbit's spikes, then its
            // area, then the area over a short tail; the inside solid.
            Screen::OrbitShapeSpike | Screen::OrbitShapeArea | Screen::OrbitShapeTail => {
                use fractadyne_core::coloring::ShapeKind;
                if matches!(s, Screen::OrbitShapeSpike) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.viewport.set_center_mag(
                        fractadyne_core::BigFloat::from_f64(-0.7435, 64),
                        fractadyne_core::BigFloat::from_f64(0.1315, 64),
                        800.0,
                    );
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 6000;
                    self.coloring.use_binary = false;
                    self.coloring.use_duotone = false;
                }
                self.coloring.color_method = crate::ColorMethod::OrbitShape;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.orbit_shape = if matches!(s, Screen::OrbitShapeSpike) {
                    ShapeKind::Spike
                } else {
                    ShapeKind::Area
                };
                self.coloring.shape_tail = matches!(s, Screen::OrbitShapeTail);
                self.coloring.shape_tail_len = 16;
                self.dialogs.right_panel_open = true;
            }
            // The parameter plane at home under Basins.
            Screen::BasinPlane => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.reset_view();
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Basin);
                self.dialogs.right_panel_open = true;
            }
            // The same view: the method's trap a cross at the origin, the inside's own a point placed
            // on the cycle.
            Screen::InsideOwnTrap => {
                self.coloring.trap_type = crate::TrapType::Cross;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.interior = None;
                self.coloring.interior_trap = Some(crate::TrapType::Point);
                self.coloring.interior_trap_place = crate::TrapPlace::DEFAULT;
                let placed = self.place_trap_on_cycle_for(true);
                self.dialogs.uitest_inside_trap_scroll = true;
                let msg = self.trap_cycle_message(placed);
                self.queue_toast(msg);
                self.dialogs.right_panel_open = true;
            }
            // C3: the Julia-link point again (filaments enough to shade), Smooth, point sampled; the
            // shading off, on toward white, then toward the inside's near-black, one change a step.
            // E1: Smooth at the edge-shading steps' view, then with the stripe band texture.
            Screen::BandTextureOff | Screen::BandTexture => {
                // The phase animation `trap-phase-animating` turned on, off again, and its
                // supersampling back.
                self.coloring.trap_phase_anim = false;
                if let Some(aa) = self.harness.uitest_held_aa.take() {
                    self.render_cfg.aa = aa;
                }
                if matches!(s, Screen::BandTextureOff) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    self.coloring.stripe_freq = 5.0;
                    self.coloring.band_texture_amount = 2.0;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.effects.edge = false;
                self.coloring.band_texture = if matches!(s, Screen::BandTexture) {
                    fractadyne_core::coloring::BandTexture::Stripe
                } else {
                    fractadyne_core::coloring::BandTexture::None
                };
                self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_bump = fractadyne_core::coloring::BandTexture::None;
                self.dialogs.right_panel_open = true;
            }
            // E4: the same view, no layer, the stripe bump lit alone.
            Screen::StatBump => {
                self.coloring.band_texture = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_bump = fractadyne_core::coloring::BandTexture::Stripe;
                self.coloring.stat_bump_height = fractadyne_core::coloring::BUMP_HEIGHT_DEFAULT;
                self.effects.light = false;
                self.dialogs.right_panel_open = true;
            }
            // E5: the same view, no bump, the relief light with its slope from the distance and the
            // highlight at their defaults; no gloss, then the stripe gloss. (The slope is set by each
            // step: `uitest_close_all` turns it off before every step.)
            Screen::StatGlossOff | Screen::StatGloss => {
                self.coloring.band_texture = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_bump = fractadyne_core::coloring::BandTexture::None;
                let d = fractadyne_state::ColoringSpec::default();
                self.effects.light = true;
                self.effects.light_anim = false;
                self.effects.light_angle = d.light_angle;
                self.effects.light_height = d.light_height;
                self.effects.light_steep = true;
                self.effects.light_steep_px = d.light_steep_px;
                self.effects.light_highlight = d.light_highlight;
                self.effects.light_shininess = d.light_shininess;
                self.effects.light_highlight_color = d.light_highlight_color;
                self.coloring.stat_gloss = if matches!(s, Screen::StatGloss) { fractadyne_core::coloring::BandTexture::Stripe } else { fractadyne_core::coloring::BandTexture::None };
                self.coloring.stat_gloss_amount = fractadyne_core::coloring::GLOSS_AMOUNT_DEFAULT;
                self.dialogs.right_panel_open = true;
            }
            // E3: the same view, no band texture, the stripe layer in hard light, then in Multiply.
            Screen::StatLayer | Screen::StatLayerBlend => {
                self.coloring.band_texture = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::Stripe;
                self.coloring.stat_layer_contrast = fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT;
                self.coloring.stat_layer_opacity = 1.0;
                self.coloring.stat_layer_blend = if matches!(s, Screen::StatLayerBlend) {
                    fractadyne_core::coloring::BlendMode::Multiply
                } else {
                    fractadyne_core::coloring::BlendMode::HardLight
                };
                self.dialogs.right_panel_open = true;
            }
            Screen::EdgeShadeOff | Screen::EdgeShade | Screen::EdgeShadeInside | Screen::EdgeShadePanel => {
                // The phase animation `trap-phase-animating` turned on, off again, and its
                // supersampling back.
                self.coloring.trap_phase_anim = false;
                if let Some(aa) = self.harness.uitest_held_aa.take() {
                    self.render_cfg.aa = aa;
                }
                // The band texture `band-texture` turned on, off again; and the relief light and
                // gloss `stat-gloss` turned on (E5), off again.
                self.coloring.band_texture = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_bump = fractadyne_core::coloring::BandTexture::None;
                self.coloring.stat_gloss = fractadyne_core::coloring::BandTexture::None;
                self.effects.light = false;
                if matches!(s, Screen::EdgeShadeOff) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    self.effects.edge_width = 2.0;
                    self.effects.edge_strength = 1.0;
                    self.effects.edge_curve = fractadyne_core::coloring::EdgeCurve::Linear;
                    self.effects.edge_color = [1.0, 1.0, 1.0];
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.effects.edge = !matches!(s, Screen::EdgeShadeOff);
                self.effects.edge_inside = matches!(s, Screen::EdgeShadeInside | Screen::EdgeShadePanel);
                if matches!(s, Screen::EdgeShadePanel) {
                    self.dialogs.uitest_effects_open = Some(true);
                    self.dialogs.uitest_effects_scroll = true;
                }
            }
            // C10: the Julia-link point again, Smooth, point sampled; the lines off, then on at their
            // defaults, then the Effects section open for the rows.
            Screen::EquipotentialsOff | Screen::Equipotentials | Screen::EquipotentialsPanel => {
                if matches!(s, Screen::EquipotentialsOff) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    let d = fractadyne_state::ColoringSpec::default();
                    self.effects.grid_spacing = d.equipotential_spacing;
                    self.effects.grid_width = d.equipotential_width;
                    self.effects.grid_strength = d.equipotential_strength;
                    self.effects.grid_color = d.equipotential_color;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.effects.edge = false;
                self.effects.grid = !matches!(s, Screen::EquipotentialsOff);
                if matches!(s, Screen::EquipotentialsPanel) {
                    self.dialogs.uitest_effects_open = Some(true);
                    self.dialogs.uitest_effects_scroll = true;
                }
            }
            // D1: the equipotential steps' view, none of their lines; each angle coloring in turn, then
            // all three with the Effects section open for the rows.
            Screen::AngleOff | Screen::AnglePhase | Screen::AngleBinary | Screen::AngleRays | Screen::AngleNoteClick | Screen::AnglePanel => {
                let all = matches!(s, Screen::AnglePanel);
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.effects.edge = false;
                self.coloring.angle_phase = if all || matches!(s, Screen::AnglePhase | Screen::AngleNoteClick) { 1.0 } else { 0.0 };
                self.coloring.binary_decomposition = all || matches!(s, Screen::AngleBinary);
                self.coloring.binary_strength = fractadyne_core::coloring::BINARY_STRENGTH_DEFAULT;
                self.coloring.rays = all || matches!(s, Screen::AngleRays);
                if matches!(s, Screen::AngleNoteClick) {
                    use crate::life_view::PanelSpot::PhaseNote;
                    use crate::UiPointer::{SpotMove, SpotPress, SpotRelease};
                    let (m, p, r) = (SpotMove(PhaseNote), SpotPress(PhaseNote), SpotRelease(PhaseNote));
                    // The steps before can leave the panel scrolled past the line.
                    self.dialogs.uitest_angle_scroll = true;
                    self.harness.uitest_pointer = [m, m, m, m, m, m, p, r].into_iter().collect();
                    self.harness.uitest_dial_seen = None;
                    self.harness.uitest_dial_waits = 0;
                }
                if all {
                    self.dialogs.uitest_effects_open = Some(true);
                    self.dialogs.uitest_effects_scroll = true;
                }
            }
            // Down on the track's middle, where the phase is 0, then small moves to where it is let go.
            Screen::AnglePhaseDrag => {
                use crate::UiPointer::{AngleTrackMove, AngleTrackPress, AngleTrackRelease};
                self.coloring.color_method = crate::ColorMethod::TriangleIneq;
                self.coloring.angle_phase = 0.0;
                self.coloring.binary_decomposition = false;
                self.coloring.rays = false;
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_angle_scroll = true;
                let (from, to) = UITEST_ANGLE_DRAG;
                let mut q: std::collections::VecDeque<_> =
                    [AngleTrackMove(from), AngleTrackPress(from)]
                        .into_iter()
                        .collect();
                q.extend((1..=15).map(|k| AngleTrackMove(from + (to - from) * k as f32 / 15.0)));
                q.push_back(AngleTrackRelease(to));
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
                self.harness.uitest_pointer = q;
            }
            // The angle steps' view, in each method; both boxes as a new session has them.
            Screen::NormalizeBoxesDistance | Screen::NormalizeBoxesTrap | Screen::NormalizeBoxesSmooth => {
                use crate::life_view::PanelSpot::{FitRange, Normalize};
                use crate::UiPointer::{SpotMove, SpotPress, SpotRelease};
                self.coloring.color_method = match s {
                    Screen::NormalizeBoxesDistance => crate::ColorMethod::Distance,
                    Screen::NormalizeBoxesTrap => crate::ColorMethod::OrbitTrap,
                    _ => crate::ColorMethod::Smooth,
                };
                (self.coloring.normalize_live, self.coloring.normalize_fit) = (true, false);
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_normalize_scroll = true;
                let click = |spot| [SpotMove(spot); 6].into_iter().chain([SpotPress(spot), SpotRelease(spot)]);
                self.harness.uitest_pointer = click(Normalize).chain(click(FitRange)).collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            // Onto the control from another: egui shows a tooltip only once the pointer has moved
            // since its last click, then rested.
            Screen::PanelTip(t) => {
                use crate::life_view::PanelSpot::{FitRange, Normalize};
                use crate::UiPointer::SpotMove;
                self.coloring.color_method = t.method;
                (self.coloring.normalize_live, self.coloring.normalize_fit) = t.boxes;
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_normalize_scroll = true;
                let from = if t.spot == FitRange { Normalize } else { FitRange };
                self.harness.uitest_pointer = [SpotMove(from); 6].into_iter().chain([SpotMove(t.spot); 6]).collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            Screen::ScaleClick(method) => {
                use crate::life_view::PanelSpot::Scale;
                use crate::UiPointer::{SpotMove, SpotPress, SpotRelease};
                self.coloring.color_method = method;
                (self.coloring.normalize_live, self.coloring.normalize_fit) = (true, true);
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_normalize_scroll = true;
                self.harness.uitest_pointer =
                    [SpotMove(Scale); 6].into_iter().chain([SpotPress(Scale), SpotRelease(Scale)]).collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            // C5: the Julia-link point again, Smooth, point sampled; the classic relief, then its slope
            // from the distance with the default highlight, then the Effects section open for the rows.
            Screen::ReliefClassic | Screen::ReliefSteep | Screen::ReliefPanel => {
                if matches!(s, Screen::ReliefClassic) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    let d = fractadyne_state::ColoringSpec::default();
                    self.effects.light_angle = d.light_angle;
                    self.effects.light_height = d.light_height;
                    self.effects.light_steep_px = d.light_steep_px;
                    self.effects.light_highlight = d.light_highlight;
                    self.effects.light_shininess = d.light_shininess;
                    self.effects.light_highlight_color = d.light_highlight_color;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.effects.edge = false;
                self.effects.grid = false;
                self.effects.de = false;
                self.effects.light = true;
                self.effects.light_anim = false;
                self.effects.light_steep = !matches!(s, Screen::ReliefClassic);
                if matches!(s, Screen::ReliefPanel) {
                    self.dialogs.uitest_effects_open = Some(true);
                    self.dialogs.uitest_effects_scroll = true;
                }
            }
            // The light's dial: the view as relief-panel left it (the slider steps change only Cycle),
            // the Effects section open again.
            Screen::LightDialDrag | Screen::LightDialDoubleClick => {
                use crate::UiPointer::{LightDialMove as M, LightDialPress as P, LightDialRelease as R};
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_effects_open = Some(true);
                self.dialogs.uitest_effects_scroll = true;
                self.effects.light = true;
                self.effects.light_anim = false;
                let mut q = Vec::new();
                if matches!(s, Screen::LightDialDrag) {
                    self.effects.light_angle = 0.0;
                    q.extend([M(0.1, 0.9); 6]);
                    q.extend([P(0.1, 0.9), M(0.3, 0.5), M(0.5, 0.1), M(0.5, 0.1), R(0.5, 0.1)]);
                } else {
                    q.extend([M(0.9, 0.5); 6]);
                    q.extend([P(0.9, 0.5), R(0.9, 0.5), P(0.9, 0.5), R(0.9, 0.5)]);
                }
                self.harness.uitest_pointer = q.into_iter().collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            // One event a frame. The moves first: the slider's rect is the last frame's, and a
            // press sent before the panel drew is dropped (so the check fails rather than passes).
            // Each step changes one thing from the one before: the view and the classic map, then the
            // link, then the fitted range.
            Screen::JuliaLinkedOff | Screen::JuliaLinked | Screen::JuliaLinkedFit => {
                if matches!(s, Screen::JuliaLinkedOff) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.set_show_mode(crate::ShowMode::Both);
                    self.julia_pin = None;
                    self.julia_c = UITEST_JULIA_LINK_C;
                    self.ref_cache[1].ref_pt = None;
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.julia_viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.render_cfg.aa = 1;
                    self.coloring.color_method = crate::ColorMethod::Smooth;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    // A whole palette in 16 iterations: one iteration is a clear step of it.
                    self.coloring.cycle = 1.0;
                    self.coloring.iter_div = 1;
                    self.coloring.offset = 0.1;
                    self.coloring.normalize_live = false;
                    self.coloring.normalize_fit = false;
                    self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
                    self.coloring.palette_aa = false;
                    self.anim.palette_anim = crate::PaletteAnim::Off;
                    self.pointer.settle_t = [-1.0e9, -1.0e9];
                }
                self.coloring.julia_linked = !matches!(s, Screen::JuliaLinkedOff);
                if matches!(s, Screen::JuliaLinkedFit) {
                    self.coloring.normalize_fit = true;
                }
                self.harness.uitest_pointer = [crate::UiPointer::Gone].into_iter().collect();
            }
            Screen::SliderClick | Screen::SliderDoubleClick => {
                use crate::UiPointer::{CycleTrackMove, CycleTrackPress, CycleTrackRelease};
                self.dialogs.right_panel_open = true;
                self.coloring.cycle = UITEST_SLIDER_FROM;
                let clicks = if matches!(s, Screen::SliderClick) { 1 } else { 2 };
                let mut q: std::collections::VecDeque<_> = std::iter::repeat_n(CycleTrackMove, 6).collect();
                for _ in 0..clicks {
                    q.push_back(CycleTrackPress);
                    q.push_back(CycleTrackRelease);
                }
                self.harness.uitest_pointer = q;
            }
            Screen::MethodSheetDeepAsked | Screen::MethodSheetDeepAskedDone => {
                self.method_sheet.open = true;
                self.harness.uitest_sheet_budget = Some(0.0);
                if matches!(s, Screen::MethodSheetDeepAsked) {
                    self.method_sheet.render.ask(UITEST_ASKED_CELL);
                    // Its answer waits until the next step: this one captures it calculating.
                    self.harness.uitest_sheet_hold = true;
                }
            }
            // The pointer onto the sheet's first cell that needs its own calculation, top left and
            // in sight, and resting there (several events, all to the same place: the first land
            // before the sheet has drawn). ⚠Not the asked cell: it is below the window's edge until
            // scrolled to, and a pointer sent there is off the window (the first run, 2026-12-07).
            // Held, as the asked step.
            Screen::MethodSheetDeepRest => {
                use crate::ui::method_sheet::{sheet_plan, CellSource};
                self.method_sheet.open = true;
                self.harness.uitest_sheet_budget = Some(0.0);
                self.harness.uitest_sheet_hold = true;
                let first = sheet_plan(self.fractal.caps(), self.sheet_frame())
                    .into_iter()
                    .flat_map(|(_, cs)| cs)
                    .find(|(_, s)| *s == CellSource::Render)
                    .map_or(UITEST_ASKED_CELL, |(c, _)| c);
                self.harness.uitest_pointer =
                    std::iter::repeat_n(crate::UiPointer::OnSheetCell(first), 6).collect();
            }
            // The deep step's setup is the trap-recolor view's, below; the sheet stays open across
            // the switch to Triangle.
            Screen::MethodSheetDeepTriangle => {
                self.coloring.color_method = crate::ColorMethod::TriangleIneq;
                self.method_sheet.open = true;
            }
            // The view stays as the steps before left it (a move would calculate it again).
            Screen::MethodSheetPreview | Screen::MethodSheetPreviewRender => {
                use crate::ui::method_sheet::SheetCell;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.method_sheet.open = true;
                let on = if matches!(s, Screen::MethodSheetPreview) {
                    crate::ColorMethod::TriangleIneq
                } else {
                    crate::ColorMethod::Decomposition
                };
                let cell = SheetCell {
                    method: on,
                    trap: None,
                    stripe_freq: None,
                    shape: None,
                };
                // One event a frame, and the first land before the sheet has drawn (as the palette
                // preview's): several, all to the same place.
                self.harness.uitest_pointer = std::iter::repeat_n(crate::UiPointer::OnSheetCell(cell), 6).collect();
            }
            // Nothing open (`uitest_apply` closed the sheet): the pointer leaves as well.
            Screen::MethodSheetPreviewRevert => {
                self.harness.uitest_pointer = [crate::UiPointer::Gone].into_iter().collect();
            }
            // The trap-recolor steps' deep view (floatexp with BLA), under Stripe.
            Screen::MethodTooltipRecolors | Screen::MethodCostStripe | Screen::MethodSheetDeep | Screen::MethodSheetDeepPriced => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 25_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.coloring.stripe_tail = false;
                self.coloring.trap_type = crate::TrapType::Point;
                let (cx, cy) = crate::arg_center("uitest", TRAP_RECOLOR_AT.0, TRAP_RECOLOR_AT.1, TRAP_RECOLOR_LOG2MAG);
                self.viewport.set_center_log2mag(cx, cy, TRAP_RECOLOR_LOG2MAG);
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
                if matches!(s, Screen::MethodTooltipRecolors) {
                    self.dialogs.right_panel_open = true;
                    self.dialogs.open_method_list = true;
                    self.dialogs.uitest_method_tooltip = Some(crate::ColorMethod::OrbitTrap);
                }
                if matches!(s, Screen::MethodSheetDeep | Screen::MethodSheetDeepPriced) {
                    self.method_sheet.open = true;
                }
                if matches!(s, Screen::MethodSheetDeepPriced) {
                    self.harness.uitest_sheet_budget = Some(0.0);
                }
            }
            // The trap-recolor steps' deep view under Smooth, at half as many steps again as the most
            // any explicit count's dispatch may carry, whatever the budget has learned.
            Screen::WalkBackSmooth => {
                // The pointer leaves where `method-sheet-deep-rest` left it, on the sheet.
                self.harness.uitest_pointer = [crate::UiPointer::Gone].into_iter().collect();
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                let px = (self.viewport.width_px * self.viewport.height_px).max(1.0);
                let ask = 1.5 * crate::tunables::cost().explicit_steps_ceil as f64 / px;
                self.render_cfg.max_iter = (ask.ceil() as u32).clamp(25_000, crate::MAX_ITER_LIMIT);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.trap_type = crate::TrapType::Point;
                let (cx, cy) = crate::arg_center("uitest", TRAP_RECOLOR_AT.0, TRAP_RECOLOR_AT.1, TRAP_RECOLOR_LOG2MAG);
                self.viewport.set_center_log2mag(cx, cy, TRAP_RECOLOR_LOG2MAG);
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the method list does (`ui::method_list`): set the method.
            Screen::MethodCostTrap | Screen::MethodCostDf32Trap | Screen::WalkBackTrap => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
            }
            Screen::MethodCostSmooth | Screen::WalkBackAgain => self.coloring.color_method = crate::ColorMethod::Smooth,
            Screen::MethodCostDistance => self.coloring.color_method = crate::ColorMethod::Distance,
            // The stripe tail's point at 1e8x: the df32 band, where a statistics frame takes neither
            // series nor BLA and accumulates only what its method reads.
            Screen::MethodCostDf32Stripe => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 5_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.coloring.stripe_tail = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.0, 64),
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.1, 64),
                    1.0e8,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            _ => unreachable!("{s:?} is not one of the coloring screens"),
        }
    }
}
