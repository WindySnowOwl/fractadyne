use crate::FractadyneApp;

/// A switch in a menu and in the control panel is one definition (design/command-palette.md §4.9,
/// stage B9): the panel's drawn by one function with the label and hover text of the menu's, which
/// is drawn from the command palette's table (stage A3), so the two cannot drift apart again (the
/// orbit overlay's and the minimap's had a hover text each). And the Color menu keeps Normalize alone
/// of the coloring's map rows: Always fit range, Scale and Equalize are the Coloring section's
/// (decision 9.7).
#[test]
fn a_switch_in_a_menu_and_the_panel_is_one_definition() {
    use crate::i18n::id;
    use crate::ui::command_palette::Cmd;
    const MENUS: &str = include_str!("../../../../src/ui/menus.rs");
    const PANELS: &str = include_str!("../../../../src/ui/panels.rs");
    for (cmd, name, hint, label, call) in [
        (
            Cmd::OrbitOverlay,
            id::menu_tools_orbits,
            id::menu_tools_orbits_hover,
            "tr!(menu_tools_orbits)",
            "self.orbit_overlay_checkbox(ui)",
        ),
        (
            Cmd::Minimap,
            id::menu_view_minimap,
            id::menu_view_minimap_hover,
            "tr!(menu_view_minimap)",
            "self.minimap_checkbox(ui)",
        ),
    ] {
        // The menu's, from the table, says what the panel's says.
        assert_eq!((cmd.name_id(), cmd.hint_id()), (name, Some(hint)), "{cmd:?}");
        assert!(MENUS.contains(&format!("Cmd::{cmd:?}")), "the menu draws {cmd:?} from the table");
        let drawn = MENUS.matches(label).count() + PANELS.matches(label).count();
        assert_eq!(drawn, 1, "{label} is drawn in {drawn} places: one function draws it");
        assert_eq!(PANELS.matches(call).count(), 1, "the panel calls {call}");
    }
    for (call, label) in [
        ("fit_range_checkbox(", "tr!(panel_fit_range)"),
        ("scale_menu(", "tr!(panel_scale)"),
        ("equalize_row(", "tr!(panel_equalize)"),
    ] {
        assert!(!MENUS.contains(call) && !MENUS.contains(label), "the Color menu draws {label}");
        assert!(PANELS.contains(label), "the panel no longer draws {label}");
    }
    assert!(MENUS.contains("self.normalize_checkbox(ui, tr!(menu_color_normalize_hover))"));
}

/// The direct-path precision wall fires where blocks were MEASURED and stays quiet where the
/// image was sharp. The panel is 1,340 px tall (the field report's), home span 4.
#[test]
fn direct_precision_status_matches_the_measured_views() {
    let h = 1340.0;
    let w = 2160.0;
    let at = |mag: f64, c: (f64, f64), direct: bool| {
        let upp = 4.0 / mag / h;
        FractadyneApp::direct_precision_status(direct, c, (upp * w * 0.5, upp * h * 0.5), upp, mag)
    };
    let field = (-1.637_805_920_305_324, 0.358_468_406_943_270);
    // 549,309×: bricked, 21×5 px measured in the screenshot.
    let s = at(549_309.0, field, true).expect("the bricked view must warn");
    assert!(s.0.contains("depth limit") && s.2, "{s:?}");
    assert!(s.1.contains("22 pixels wide"), "one f32 step at |x| = 1.64 is ~22 px here: {}", s.1);
    // 21,077×: sharp in the screenshot (0.84 px per step).
    assert!(at(21_077.0, field, true).is_none());
    // The same bricked view on a perturbation path has no such wall.
    assert!(at(549_309.0, field, false).is_none());
    // Near the origin the step is the coordinate's own, not |z| ≈ 1's: 0.286+0.012i at a
    // 5e-8 pixel (1.00-px runs measured) is quiet; at 1.5e-8 (1.98-px runs) it warns.
    let upp_mag = |upp: f64| 4.0 / (upp * h);
    let near = (0.2860, 0.0118);
    let quiet = FractadyneApp::direct_precision_status(true, near, (5e-8 * w / 2.0, 5e-8 * h / 2.0), 5e-8, upp_mag(5e-8));
    assert!(quiet.is_none(), "{quiet:?}");
    let warns = FractadyneApp::direct_precision_status(true, near, (1.5e-8 * w / 2.0, 1.5e-8 * h / 2.0), 1.5e-8, upp_mag(1.5e-8));
    assert!(warns.is_some());
}

/// The measured limit regimes classify correctly, and ordinary states stay quiet.
/// Every case here is a real view measured this week, not an invented one.
#[test]
fn limit_status_matches_measured_regimes() {
    const DEV: u32 = 7_452_444;
    const MAX: u32 = crate::MAX_ITER_LIMIT;
    // 2e95× spar: the reference is still partial AT the device cap → the red depth-limit wall.
    let s = FractadyneApp::limit_status(true, DEV, DEV, MAX, None, 0, false, None, false, false)
        .expect("partial-at-device-cap must warn");
    assert!(s.0.contains("depth limit") && s.2, "want severe depth limit, got {s:?}");
    // A partial BELOW the device cap is an ordinary motion/clamp state, not the wall — quiet.
    assert!(FractadyneApp::limit_status(true, 256_001, DEV, 500_000, None, 0, false, None, false, false).is_none());
    // The 6.5e94× black screen: probe climbed to the full appetite, frame stayed all-capped.
    let s = FractadyneApp::limit_status(false, 3_631_055, DEV, MAX, Some(1.0), MAX, true, None, true, true)
        .expect("exhausted must warn");
    assert!(s.0.contains("iter exhausted"), "got {s:?}");
    // Starved at the app maximum: most pixels capped AND escapes pressing the ceiling.
    let s = FractadyneApp::limit_status(
        false, 900_000, DEV, MAX, Some(0.60), MAX, true, Some(MAX as f64 * 0.97), false, false,
    )
    .expect("starved-at-ceiling must warn");
    assert!(s.0.contains("iter capped") && s.1.contains("already at the maximum"), "got {s:?}");

    // Quiet: an ordinary dive's motion partial (nothing refused)…
    assert!(FractadyneApp::limit_status(true, 256_001, DEV, 500_000, None, 0, false, None, false, false).is_none());
    // …the user's 6.9e94× view — a minibrot in frame caps its in-set core (measured 3 px of
    // 2304 = 0.13%) while escapes finish ~1.1M under a 10M budget: resolved, must stay quiet…
    assert!(FractadyneApp::limit_status(
        false, 2_848_721, DEV, MAX, Some(0.0013), MAX, true, Some(1_120_000.0), false, false
    )
    .is_none());
    // …a BIG minibrot (30% of frame in-set) with escapes far below the ceiling: still quiet —
    // in-set pixels always exhaust the budget and raising cannot help them…
    assert!(FractadyneApp::limit_status(
        false, 2_848_721, DEV, MAX, Some(0.30), MAX, true, Some(1_500_000.0), false, false
    )
    .is_none());
    // …mid-climb capping (the app can still raise the budget itself — transient)…
    assert!(FractadyneApp::limit_status(
        false, 900_000, DEV, 1_000_000, Some(0.5), 82_640 * 6, false, Some(490_000.0), false, false
    )
    .is_none());
    // …and a latched plateau that did NOT exhaust the appetite (partial-frame interior).
    assert!(FractadyneApp::limit_status(
        false, 900_000, DEV, MAX, Some(0.9), MAX, true, Some(MAX as f64), true, false
    )
    .is_none());
}

/// A top bar shaped like the walk's English home bar at 1280 px (2026-12-18): 37 items, 8 of them
/// separators, 1,233.5 points first to last at egui's 8-point gaps and 6-point separators, in a row
/// 1,264 points wide. `more` widens its items by that many points.
fn english_home_bar(more: f32) -> crate::ui::TopBarFit {
    let mut fit = crate::ui::TopBarFit::default();
    for _ in 0..8 {
        fit.sep();
    }
    for _ in 0..29 {
        fit.item(30.0);
    }
    // 1,233.5 = items + 36 gaps of 8 + 8 separators of 6.
    fit.fixed(1233.5 - 29.0 * 30.0 - 36.0 * 8.0 - 8.0 * 6.0 + more);
    fit
}

/// The top bar keeps egui's gaps where its row fits with them, so the English bar at 1280 px looks
/// as it did; and where it does not, it narrows them a whole point at a time only as far as one row
/// needs, each point taken off every gap and separator alike (44 points a step here). Past the
/// tightest step it keeps egui's own: the row wraps either way (design/command-palette.md §22).
#[test]
fn the_top_bar_tightens_its_gaps_only_as_far_as_one_row_needs() {
    const ROOM: f32 = 1264.0;
    let at = |more: f32| english_home_bar(more).choose(ROOM, 8.0, super::TOP_BAR_SEP);
    let home = english_home_bar(0.0);
    assert_eq!(home.items, 37);
    assert_eq!(home.seps, 8);
    assert!((home.natural(8.0, 6.0) - 1233.5).abs() < 1e-3, "{}", home.natural(8.0, 6.0));
    // Each point off every gap and separator: 36 gaps + 8 separators.
    assert!((home.natural(8.0, 6.0) - home.natural(7.0, 5.0) - 44.0).abs() < 1e-3);
    // English at 1280: egui's own, untouched.
    assert_eq!(at(0.0), (8.0, 6.0));
    // To the half point in hand (1,263.5 of 1,264), still egui's own; past it, one step.
    assert_eq!(at(30.0), (8.0, 6.0));
    assert_eq!(at(30.5), (7.0, 5.0));
    // A bar 13 points over (the German home bar's): one step. 115 over (the French): three.
    assert_eq!(at(30.0 + 13.0), (7.0, 5.0));
    assert_eq!(at(30.0 + 115.0), (5.0, 3.0));
    // The tightest step saves 4 × 44 = 176 points; a bar that needs more keeps egui's own.
    assert_eq!(at(30.0 + 176.0), (4.0, 2.0));
    assert_eq!(at(30.0 + 176.5), (8.0, 6.0));
    // A first frame has nothing tallied yet: egui's own.
    assert_eq!(crate::ui::TopBarFit::default().choose(ROOM, 8.0, 6.0), (8.0, 6.0));
}

/// The gaps never go below half egui's own, nor a separator below 2 points, whatever the room: a
/// theme with 4-point gaps may take off two points at most.
#[test]
fn the_top_bar_never_tightens_below_half_its_gap() {
    let mut fit = crate::ui::TopBarFit::default();
    for _ in 0..10 {
        fit.item(50.0);
    }
    // 500 points of items and 9 gaps of 4: 536 at egui's own; one point a step saves 9.
    assert!((fit.natural(4.0, 6.0) - 536.0).abs() < 1e-3);
    assert_eq!(fit.choose(536.5, 4.0, 6.0), (4.0, 6.0));
    assert_eq!(fit.choose(536.5 - 9.0, 4.0, 6.0), (3.0, 5.0));
    assert_eq!(fit.choose(536.5 - 18.0, 4.0, 6.0), (2.0, 4.0));
    // A third point would leave 1-point gaps: not taken.
    assert_eq!(fit.choose(536.5 - 27.0, 4.0, 6.0), (4.0, 6.0));
    // And room that is not an item takes no gap: the L-system stepper's own 2-point gaps.
    fit.fixed(12.0);
    assert_eq!(fit.items, 10);
    assert!((fit.natural(4.0, 6.0) - 548.0).abs() < 1e-3);
}
