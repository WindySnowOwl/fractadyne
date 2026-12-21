//! The command palette (design/command-palette.md, stage A1): its matching and ranking, the recent
//! list, the list of commands against the menu bar's own source (the drift guard), and its keys,
//! driven through a bare `egui::Context` as the formula editor's tests drive theirs.

use super::*;
use std::collections::HashSet;

fn entry(id: &str, name: &str, kind: Kind) -> Entry {
    Entry {
        id: id.into(),
        kind,
        name: name.into(),
        english: String::new(),
        alias: String::new(),
        hint: String::new(),
        place: String::new(),
        keys: "",
        state: None,
        unavailable: None,
        action: Action::Help(0),
    }
}

fn ids<'a>(es: &'a [Entry], order: &[usize]) -> Vec<&'a str> {
    order.iter().map(|&i| es[i].id.as_str()).collect()
}

// ---- matching ----------------------------------------------------------------------------------

#[test]
fn folding_drops_case_and_the_accents_of_the_apps_languages() {
    assert_eq!(fold("Lumière"), "lumiere");
    assert_eq!(fold("Größe"), "grosse");
    assert_eq!(fold("Zażółć"), "zazolc");
    assert_eq!(fold("Işık"), "isik");
    // Turkish capital İ lowercases to i and a combining dot: the dot goes.
    assert_eq!(fold("İstanbul"), "istanbul");
    assert_eq!(fold("Export image…"), "export image...");
    assert_eq!(fold("ズーム"), "ズーム");
    assert_eq!(fold("Палитра"), "палитра");
}

#[test]
fn the_tiers_rank_as_the_design_has_them() {
    let t = "export image...";
    assert_eq!(score_text("export", t), 1000, "the text starts with it");
    assert_eq!(score_text("image", t), 800, "a word starts with it");
    assert_eq!(score_text("xport", t), 600, "inside a word");
    assert_eq!(
        score_text("image export", t),
        500,
        "each word inside, in any order"
    );
    assert_eq!(
        score_text("exim", t),
        300,
        "letters in order from a word's start"
    );
    assert_eq!(score_text("zz", t), 0);
    // Letters in order must start at a word's start: "xim" does not.
    assert_eq!(score_text("xim", t), 0);
    // One letter is never taken as letters in order.
    assert_eq!(score_text("q", "a quick one"), 800);
    assert_eq!(score_text("k", "abc"), 0);
}

#[test]
fn letters_in_order_are_not_tried_for_a_script_without_spaces() {
    assert_eq!(score_text("ズーム", "ズームアウト"), 1000);
    assert_eq!(score_text("アウト", "ズームアウト"), 600);
    assert_eq!(score_text("ズト", "ズームアウト"), 0);
}

#[test]
fn the_name_beats_the_english_name_which_beats_the_hover_text() {
    let mut a = entry("a", "Galerie", Kind::Command);
    a.english = "Gallery".into();
    let mut b = entry("b", "Something else", Kind::Command);
    b.hint = "Shows the gallery's pictures".into();
    let c = entry("c", "Gallery", Kind::Command);
    let es = vec![a, b, c];
    assert_eq!(ids(&es, &rank(&es, "gallery", &[])), ["c", "a", "b"]);
    // Accents and case do not matter.
    assert_eq!(ids(&es, &rank(&es, "GALERIE", &[])), ["a"]);
}

#[test]
fn a_row_under_a_heading_is_found_by_the_heading_and_its_label() {
    // Priority under the Auto-zoom heading: its label alone, and the two together as the old
    // one-line label said it, both find it; the alias is searched, not shown.
    let mut p = entry("setting.auto-zoom-priority", "Priority", Kind::Setting);
    p.alias = heading_and_label("Latn", "Auto-zoom", "Priority");
    let es = vec![
        entry("tools.auto-zoom", "Auto-zoom (autopilot)", Kind::Command),
        p,
        entry("setting.other", "Palette priority", Kind::Setting),
    ];
    assert_eq!(
        ids(&es, &rank(&es, "auto-zoom priority", &[]))[0],
        "setting.auto-zoom-priority"
    );
    assert_eq!(
        ids(&es, &rank(&es, "priority", &[]))[0],
        "setting.auto-zoom-priority"
    );
    // "auto-zoom" alone still puts the command first.
    assert_eq!(
        ids(&es, &rank(&es, "auto-zoom", &[])),
        ["tools.auto-zoom", "setting.auto-zoom-priority"]
    );
}

#[test]
fn a_switch_comes_before_the_rows_under_it() {
    // "edge shading" starts the switch's name and its rows' aliases alike; the rows' own labels are
    // shorter, and the switch still comes first (it came after Width, 2026-12-18).
    let row = |id: &str, heading: &str, label: &str| {
        let mut e = entry(id, label, Kind::Setting);
        e.alias = heading_and_label("Latn", heading, label);
        e
    };
    let es = vec![
        row("setting.edge-width", "Edge shading", "Width"),
        row("setting.line-width", "Equipotential lines", "Width"),
        row("setting.edge-color", "Edge shading", "Color"),
        entry("setting.edge", "Edge shading", Kind::Setting),
    ];
    assert_eq!(ids(&es, &rank(&es, "edge shading", &[]))[0], "setting.edge");
    // The heading and the label together still find the row.
    assert_eq!(ids(&es, &rank(&es, "edge shading width", &[]))[0], "setting.edge-width");
    // The label alone finds the rows by their own name, in the table's order.
    assert_eq!(
        ids(&es, &rank(&es, "width", &[])),
        ["setting.edge-width", "setting.line-width"]
    );
}

#[test]
fn a_switch_comes_before_the_rows_under_it_when_found_in_english() {
    // German, searched in English: the switch and its rows all match by their English names, and
    // the rows' own German labels are shorter (Breite before Randschattierung, 0.4.0-beta.5's
    // language walks).
    let setting = |id: &str, heading: Option<(&str, &str)>, name: &str, english: &str| {
        let mut e = entry(id, name, Kind::Setting);
        match heading {
            None => e.english = english.into(),
            Some((de, en)) => {
                e.alias = heading_and_label("Latn", de, name);
                e.english = heading_and_label("Latn", en, english);
            }
        }
        e
    };
    let edge = Some(("Randschattierung", "Edge shading"));
    let es = vec![
        setting("setting.edge-width", edge, "Breite", "Width"),
        setting("setting.edge-color", edge, "Farbe", "Color"),
        setting("setting.edge", None, "Randschattierung", "Edge shading"),
    ];
    assert_eq!(ids(&es, &rank(&es, "edge shading", &[]))[0], "setting.edge");
    // The heading and the label together, in English, still find the row.
    assert_eq!(ids(&es, &rank(&es, "edge shading width", &[]))[0], "setting.edge-width");
    // And in German the switch still comes first by its own name.
    assert_eq!(ids(&es, &rank(&es, "randschattierung", &[]))[0], "setting.edge");
}

#[test]
fn a_heading_and_a_label_join_as_their_script_writes_them() {
    assert_eq!(
        heading_and_label("Latn", "Auto-zoom", "Dive limit"),
        "Auto-zoom Dive limit"
    );
    assert_eq!(heading_and_label("Kore", "자동 줌", "목표"), "자동 줌 목표");
    // No space where words are not spaced: the old label, 自动缩放优先级, is found whole.
    assert_eq!(
        heading_and_label("Hans", "自动缩放", "优先级"),
        "自动缩放优先级"
    );
    assert_eq!(
        heading_and_label("Jpan", "自動ズーム", "目標"),
        "自動ズーム目標"
    );
    assert_eq!(score_text("自动缩放优先级", "自动缩放优先级"), 1000);
}

#[test]
fn ties_go_to_the_recently_used_then_to_the_shorter_name() {
    let es = vec![
        entry("long", "Zoom out to full view", Kind::Command),
        entry("short", "Zoom in", Kind::Command),
    ];
    assert_eq!(ids(&es, &rank(&es, "zoom", &[])), ["short", "long"]);
    assert_eq!(
        ids(&es, &rank(&es, "zoom", &["long".into()])),
        ["long", "short"]
    );
}

#[test]
fn an_equal_match_puts_a_command_before_a_setting() {
    // "auto-zoom" starts both names; the setting's is shorter, and the command still comes first.
    let es = vec![
        entry(
            "setting.auto-zoom-target",
            "Auto-zoom target",
            Kind::Setting,
        ),
        entry("tools.auto-zoom", "Auto-zoom (autopilot)", Kind::Command),
        entry("fractal.x", "Auto-zoomable", Kind::Fractal),
    ];
    assert_eq!(
        ids(&es, &rank(&es, "auto-zoom", &[])),
        ["tools.auto-zoom", "fractal.x", "setting.auto-zoom-target"]
    );
    // Recent use still wins over the kind.
    assert_eq!(
        ids(
            &es,
            &rank(&es, "auto-zoom", &["setting.auto-zoom-target".into()])
        )[0],
        "setting.auto-zoom-target"
    );
}

#[test]
fn an_empty_query_lists_the_recent_ones_then_every_command() {
    let es = vec![
        entry("cmd.a", "A", Kind::Command),
        entry("fractal.x", "X", Kind::Fractal),
        entry("cmd.b", "B", Kind::Command),
        entry("place.y", "Y", Kind::Place),
    ];
    let recent = vec![
        "place.y".to_string(),
        "gone.z".to_string(),
        "cmd.b".to_string(),
    ];
    let order = rank(&es, "  ", &recent);
    // The recent ones in their order (an id no longer there skipped), then the commands not yet
    // listed; a fractal that was not used is not listed until something is typed.
    assert_eq!(ids(&es, &order), ["place.y", "cmd.b", "cmd.a"]);
    assert_eq!(recent_count(&es, &order, &recent), 2);
}

#[test]
fn the_recent_list_is_capped_newest_first_without_repeats() {
    let mut p = CommandPalette::default();
    for i in 0..10 {
        p.note_used(&format!("x{i}"));
    }
    p.note_used("x5");
    assert_eq!(p.recent.len(), RECENT_MAX);
    assert_eq!(p.recent[0], "x5");
    assert_eq!(p.recent[1], "x9");
    assert_eq!(p.recent.iter().filter(|r| *r == "x5").count(), 1);
}

// ---- the commands ------------------------------------------------------------------------------

#[test]
fn every_command_has_its_own_id_and_an_english_name() {
    let english = crate::i18n::english();
    let mut seen = HashSet::new();
    for c in Cmd::ALL {
        assert!(seen.insert(c.id()), "{c:?}: its id {} is taken", c.id());
        assert!(
            !english.text(c.name_id()).trim().is_empty(),
            "{c:?}: no English name"
        );
        if let Some(h) = c.hint_id() {
            assert!(
                !english.text(h).trim().is_empty(),
                "{c:?}: an empty hover text"
            );
        }
        // Ids are what the recent list keeps: plain, stable, no spaces.
        assert!(
            c.id()
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '.' || ch == '-'),
            "{c:?}: {}",
            c.id()
        );
    }
}

/// The message ids `tr!(...)` names on `line`, hyphenated as in the English file.
fn tr_ids(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("tr!(") {
        rest = &rest[i + 4..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            out.push(name.replace('_', "-"));
        }
    }
    out
}

/// The names `palette_entries` shows besides the commands' own (`Cmd::name_id`): the palette's
/// entries for Color ▸ Palette's last three rows and for Fractal ▸ Show. The drift guard counts them
/// as listed.
const OTHER_NAME_IDS: [Msg; 6] = [
    id::menu_color_custom,
    id::menu_color_duotone,
    id::menu_color_binary,
    id::menu_show_set,
    id::menu_show_julia,
    id::menu_show_both,
];

/// Menu-bar labels the palette deliberately does not list, each with why.
const NOT_LISTED: &[(&str, &str)] = &[
    ("menu-help-find", "opens the palette itself"),
    ("menu-help-find-hover", "opens the palette itself"),
    ("menu-toolbar-find-hover", "opens the palette itself"),
    (
        "menu-toolbar-julia",
        "the toolbar's Julia toggle: the Show entries (show.julia)",
    ),
    (
        "menu-toolbar-julia-hover",
        "the toolbar's Julia toggle: the Show entries (show.julia)",
    ),
    (
        "menu-toolbar-dual-hover",
        "the toolbar's dual toggle: the Show entries (show.both)",
    ),
    (
        "menu-toolbar-share-hover",
        "the toolbar's copy of Navigate ▸ Share location",
    ),
    (
        "menu-toolbar-gallery-hover",
        "the toolbar's copy of File ▸ Gallery…, its hover text its name",
    ),
    (
        "menu-toolbar-export-hover",
        "the toolbar's copy of File ▸ Export image…, its hover text its name",
    ),
    (
        "menu-toolbar-autopilot-hover",
        "the toolbar's copy of Tools ▸ Auto-zoom",
    ),
    (
        "menu-toolbar-autopilot-running-hover",
        "the toolbar's copy of Tools ▸ Auto-zoom",
    ),
    (
        "menu-toolbar-reset-hover",
        "the toolbar's copy of View ▸ Reset to default view",
    ),
    (
        "menu-toolbar-home-hover",
        "the toolbar's copy of View ▸ Zoom out to full view",
    ),
    (
        "menu-toolbar-bookmarks-hover",
        "the toolbar's copy of Navigate ▸ Bookmarks",
    ),
    (
        "menu-toolbar-click-zoom-hover",
        "Click to zoom's hover text, filled in with its factor",
    ),
    (
        "menu-toolbar-click-zoom-dual",
        "Click to zoom's hover text in the dual view",
    ),
    (
        "menu-toolbar-speed-hover",
        "the tour's speed while one plays: a setting, not a command",
    ),
    (
        "menu-color-normalize-hover",
        "the Color menu's copy of a panel setting: stage A2",
    ),
];

#[test]
fn every_menu_item_and_toolbar_button_is_in_the_palette() {
    const MENUS: &str = include_str!("../../../../src/ui/menus.rs");
    let start = MENUS
        .find("pub(crate) fn draw_menu_bar")
        .expect("draw_menu_bar");
    let end = start
        + MENUS[start..]
            .find("fn direct_precision_status")
            .expect("the menu bar's end");
    let listed: HashSet<&str> = Cmd::ALL
        .iter()
        .flat_map(|c| [Some(c.name_id()), c.hint_id()])
        .flatten()
        .chain(OTHER_NAME_IDS)
        .map(|m| id::NAMES[m.0 as usize])
        .collect();
    let controls = [
        ".button(",
        "checkbox(",
        "selectable_label(",
        "radio(",
        "radio_value(",
        "on_hover_text(tr!(menu_toolbar_",
    ];
    let mut missing = Vec::new();
    let mut found = 0;
    for line in MENUS[start..end].lines() {
        if !controls.iter().any(|p| line.contains(p)) {
            continue;
        }
        for name in tr_ids(line) {
            found += 1;
            if !listed.contains(name.as_str()) && !NOT_LISTED.iter().any(|(n, _)| *n == name) {
                missing.push(name);
            }
        }
    }
    // Anti-vacuity: the scan must find the menu bar's labels at all. Since stage A3 its commands
    // come from the table (`menu_cmd`, `tool_cmd`: the test below), and what is left drawn here by
    // hand is the menus' lists and pickers, the toolbar's Julia, dual and search buttons, and Help's
    // Find a command.
    assert!(
        found >= 5,
        "only {found} labels found: the scan no longer reads the menu bar"
    );
    assert!(
        missing.is_empty(),
        "menu items with no palette entry (a `Cmd`, or NOT_LISTED with why): {missing:?}"
    );
}

/// The commands a menu or the toolbar draws by hand, not from the table, and why.
const DRAWN_BY_HAND: &[(Cmd, &str)] = &[
    (
        Cmd::LivePanel,
        "View ▸ Live render panel is a submenu of its four sizes (B cycles them)",
    ),
    (
        Cmd::Languages,
        "the language menu that ends the toolbar (`draw_language_menu`)",
    ),
];

/// Whether `src` names `word` whole: `Cmd::Export` is not in `Cmd::ExportSvg`.
fn names(src: &str, word: &str) -> bool {
    src.match_indices(word).any(|(i, _)| {
        !src[i + word.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Stage A3 (design §3.8, decision 9.9): every command of a menu or the toolbar is drawn from the
/// table (`menu_cmd`, `tool_cmd`, or its entry for a pick), and none is also drawn by hand under its
/// own label, so a menu item, its toolbar button and its palette entry cannot say or do different
/// things.
#[test]
fn every_menu_and_toolbar_command_is_drawn_from_the_table() {
    const MENUS: &str = include_str!("../../../../src/ui/menus.rs");
    let mut not_drawn = Vec::new();
    let mut by_hand = Vec::new();
    let mut drawn = 0;
    for c in Cmd::ALL {
        if matches!(c.home(), Home::FileSettings | Home::StatusBar)
            || DRAWN_BY_HAND.iter().any(|(d, _)| *d == c)
        {
            continue;
        }
        if names(MENUS, &format!("Cmd::{c:?}")) {
            drawn += 1;
        } else {
            not_drawn.push(c);
        }
        let label = id::NAMES[c.name_id().0 as usize].replace('-', "_");
        if MENUS.contains(&format!("tr!({label})")) || MENUS.contains(&format!("tr!({label},")) {
            by_hand.push(c);
        }
    }
    assert!(
        drawn > 50,
        "only {drawn} commands drawn from the table: the scan no longer reads the menus"
    );
    assert!(
        not_drawn.is_empty(),
        "commands of a menu or the toolbar not drawn from the table (`menu_cmd`, `tool_cmd`, or \
         DRAWN_BY_HAND with why): {not_drawn:?}"
    );
    assert!(
        by_hand.is_empty(),
        "commands drawn by hand under their own label as well: {by_hand:?}"
    );
    for (c, _) in DRAWN_BY_HAND {
        assert!(
            !names(MENUS, &format!("Cmd::{c:?}")),
            "{c:?} is drawn from the table now: take it out of DRAWN_BY_HAND"
        );
    }
}

/// The Life and L-system top bar (2026-12-18): their bar leaves out Auto-zoom, which has no fractal
/// edge to dive into there, and Reset view, which is Zoom home there. Every escape-time family's bar
/// keeps every toolbar command, and those two keep every other one.
#[test]
fn a_life_or_lsystem_bar_leaves_out_only_auto_zoom_and_reset_view() {
    let toolbar: Vec<Cmd> = Cmd::ALL.iter().copied().filter(|c| c.tool_icon().is_some()).collect();
    assert!(
        toolbar.len() >= 10,
        "only {} toolbar commands: `tool_icon` no longer names them",
        toolbar.len()
    );
    for spec in FractalKind::SPECS {
        let k = spec.kind;
        let left_out: Vec<Cmd> = toolbar.iter().copied().filter(|c| c.off_toolbar_for(k)).collect();
        // (In `Cmd::ALL`'s order: the View menu's Reset view comes before the Tools menu's Auto-zoom.)
        let want: &[Cmd] = if k.is_escape_time() { &[] } else { &[Cmd::ResetView, Cmd::AutoZoom] };
        assert_eq!(left_out, want, "{k:?}");
    }
    // Both kinds of family are in the table, or the loop above proved half of nothing.
    assert!(FractalKind::SPECS.iter().any(|s| !s.kind.is_escape_time()));
    assert!(FractalKind::SPECS.iter().any(|s| s.kind.is_escape_time()));
}

#[test]
fn not_listed_names_only_labels_that_exist() {
    for (name, _) in NOT_LISTED {
        assert!(
            id::NAMES.contains(name),
            "NOT_LISTED names {name}, which the English file no longer has"
        );
    }
}

// ---- the keys ------------------------------------------------------------------------------------

fn key(k: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// One frame of the palette over `es`, with `events`.
fn frame(
    ctx: &egui::Context,
    p: &mut CommandPalette,
    es: &[Entry],
    events: Vec<egui::Event>,
) -> Outcome {
    let recent = p.recent.clone();
    let input = egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        focused: true,
        ..Default::default()
    };
    let mut out = Outcome::default();
    let _ = ctx.run(input, |ctx| {
        out = palette_ui(ctx, p, es, |q| rank(es, q, &recent));
    });
    out
}

fn three() -> Vec<Entry> {
    vec![
        entry("cmd.zoom-in", "Zoom in", Kind::Command),
        entry("cmd.zoom-out", "Zoom out", Kind::Command),
        entry("cmd.gallery", "Gallery…", Kind::Command),
    ]
}

#[test]
fn typing_then_down_then_enter_runs_the_second_match() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![]);
    let typed = frame(&ctx, &mut p, &es, vec![egui::Event::Text("zoom".into())]);
    assert_eq!(p.query, "zoom", "the field takes the text");
    assert_eq!(ids(&es, &typed.order), ["cmd.zoom-in", "cmd.zoom-out"]);
    frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
    );
    assert_eq!(p.selected, 1);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(
        out.run,
        Some((1, false)),
        "Enter runs the row chosen, on its press"
    );
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "Enter does not take the field's focus away"
    );
}

#[test]
fn ctrl_enter_says_so() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![egui::Event::Text("gal".into())]);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
    );
    assert_eq!(out.run, Some((2, true)));
}

#[test]
fn tab_stays_in_the_field_and_esc_closes() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![]);
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "the field has the keys once open"
    );
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    assert!(!out.close);
    assert!(
        ctx.memory(|m| m.has_focus(field_id())),
        "Tab does not move the focus off the field"
    );
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(out.close, "Esc closes the palette");
}

#[test]
fn up_stops_at_the_first_row_and_down_at_the_last() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::ArrowUp, egui::Modifiers::NONE)],
    );
    assert_eq!(p.selected, 0);
    for _ in 0..5 {
        frame(
            &ctx,
            &mut p,
            &es,
            vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        );
    }
    assert_eq!(p.selected, 2, "three commands listed");
}

#[test]
fn nothing_matching_lists_nothing_and_enter_runs_nothing() {
    let ctx = egui::Context::default();
    let es = three();
    let mut p = CommandPalette::default();
    p.show();
    frame(&ctx, &mut p, &es, vec![]);
    frame(&ctx, &mut p, &es, vec![egui::Event::Text("qqq".into())]);
    let out = frame(
        &ctx,
        &mut p,
        &es,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert!(out.order.is_empty());
    assert_eq!(out.run, None);
}

// ---- the control panel's settings (stage A2) ----------------------------------------------------

/// The sources that draw the control panel's rows.
/// The sources the settings' rows are drawn in: the panel's and its helpers', the Settings window's
/// (stage B1), and last the Export window's (`dialogs.rs`), which only glitch correction's row is
/// read from: the drift guard reads the first `ROW_SOURCES`.
const PANEL_SOURCES: [&str; 5] = [
    include_str!("../../../../src/ui/panels.rs"),
    include_str!("../../../../src/ui/method_list.rs"),
    include_str!("../../../../src/ui/second_gpu.rs"),
    include_str!("../../../../src/ui/settings_window.rs"),
    include_str!("../../../../src/ui/dialogs.rs"),
];
const ROW_SOURCES: usize = 4;
/// The functions whose own lines draw the rows, each in its source: the panel and its five
/// sections (each a method of its own since hygiene stage 7f, UI-01, from its header to where it
/// notes its state), the Settings window's, the Export window's. A row in any other function is
/// followed to these through its callers.
const ROOTS: [(usize, &str); 8] = [
    (0, "draw_right_panel"),
    (0, "navigate_section"),
    (0, "quality_section"),
    (0, "coloring_section"),
    (0, "effects_section"),
    (0, "overlays_section"),
    (3, "settings_rows"),
    (4, "draw_export_dialog"),
];

fn msg_name(m: Msg) -> &'static str {
    id::NAMES[m.0 as usize]
}

/// Whether a panel source rings `name`'s row: a `reveal_mark` with it, or the brightness rows'
/// list of marks, rung after their loop.
fn marked(name: &str) -> bool {
    let ident = name.replace('-', "_");
    let call = format!("id::{ident},");
    // The brightness rows' marks, each its tuple's first element, on a line of its own.
    PANEL_SOURCES.iter().flat_map(|s| s.lines()).any(|l| {
        let t = l.trim_start();
        (l.contains("reveal_mark(") && l.contains(&call))
            || t.starts_with(&format!("({call}"))
            || t == call
    })
}

#[test]
fn every_setting_has_its_own_id_an_english_name_and_a_marked_row() {
    let english = crate::i18n::english();
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for st in SETTINGS {
        assert!(ids.insert(st.id), "{}: the id is taken", st.id);
        assert!(
            names.insert(st.name.0),
            "{}: another setting has its name (and so its mark)",
            st.id
        );
        assert!(
            !english.text(st.name).trim().is_empty(),
            "{}: no English name",
            st.id
        );
        if let Some(h) = st.hint {
            assert!(
                !english.text(h).trim().is_empty(),
                "{}: an empty hover text",
                st.id
            );
        }
        assert!(
            st.id.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "{}",
            st.id
        );
        // A section's own entry rings its header (`note_section`); every other row calls
        // `reveal_mark` with its label.
        let name = msg_name(st.name);
        assert!(
            st.name == st.section.name_id() || marked(name),
            "{}: no `reveal_mark(ui, id::{}, ..)` in the panel's sources, so Enter cannot show it",
            st.id,
            name.replace('-', "_")
        );
    }
}

/// Panel labels the palette does not list as settings, each with why: each is found through the
/// choice that shows it.
const PANEL_NOT_LISTED: &[(&str, &str)] = &[
    ("panel-tail-length", "a tail's length: under its Tail only"),
    (
        "panel-band-texture-amount",
        "the band texture's own sliders: through Band texture",
    ),
    (
        "panel-band-texture-near",
        "the band texture's own sliders: through Band texture",
    ),
    (
        "panel-stat-layer-blend",
        "the layer's own rows: through Layer",
    ),
    (
        "panel-stat-layer-contrast",
        "the layer's own rows: through Layer",
    ),
    (
        "panel-stat-layer-opacity",
        "the layer's own rows: through Layer",
    ),
    ("panel-stat-bump-height", "the bump's height: through Bump"),
    (
        "panel-stat-gloss-amount",
        "the gloss's amount: through Gloss",
    ),
    (
        "panel-binary-decomposition-strength",
        "its strength: through Binary decomposition",
    ),
    ("panel-trap-tail", "the trap's own rows: through Trap shape"),
    ("panel-inside-trap", "the inside's trap: through Inside"),
    (
        "panel-trap-rotation",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-size",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-harmonics",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-rings",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-wave",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-lobes",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-amplitude",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-sides",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-edge-mode",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-edges",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-phase",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-phase-animate",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-phase-speed",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-drum-shape",
        "a trap shape's parameters: through Trap shape",
    ),
    (
        "panel-trap-mode2",
        "a trap shape's parameters: through Trap shape",
    ),
    ("life-coloring", "a Life universe's own colorings"),
    (
        "panel-inside-palette",
        "the inside's own rows: through Inside",
    ),
    ("panel-inside-fit", "the inside's own rows: through Inside"),
    (
        "panel-inside-period-shade",
        "the inside's own rows: through Inside",
    ),
    (
        "panel-inside-period-strength",
        "the inside's own rows: through Inside",
    ),
];

#[test]
fn every_panel_row_is_a_setting_or_listed_as_not() {
    let listed: HashSet<&str> = SETTINGS
        .iter()
        .flat_map(|st| [Some(st.name), st.hint])
        .flatten()
        .chain(
            Cmd::ALL
                .iter()
                .flat_map(|c| [Some(c.name_id()), c.hint_id()])
                .flatten(),
        )
        .map(msg_name)
        .collect();
    let rows = [
        "labelled(ui, &tr!(",
        "labelled_at(ui, ",
        "checkbox(",
        "Checkbox::new(",
    ];
    let mut missing = Vec::new();
    let mut found = 0;
    for line in PANEL_SOURCES[..ROW_SOURCES].iter().flat_map(|s| s.lines()) {
        if line.trim_start().starts_with("//") || !rows.iter().any(|p| line.contains(p)) {
            continue;
        }
        // The row's label is the first message on its line; a hover text may follow it there.
        for name in tr_ids(line).into_iter().take(1) {
            found += 1;
            if !listed.contains(name.as_str()) && !PANEL_NOT_LISTED.iter().any(|(n, _)| *n == name)
            {
                missing.push(name);
            }
        }
    }
    assert!(
        found > 60,
        "only {found} rows found: the scan no longer reads the panel"
    );
    assert!(missing.is_empty(), "panel rows the palette does not know (a `Setting`, or PANEL_NOT_LISTED with why): {missing:?}");
}

#[test]
fn panel_not_listed_names_only_labels_that_exist() {
    for (name, _) in PANEL_NOT_LISTED {
        assert!(
            id::NAMES.contains(name),
            "PANEL_NOT_LISTED names {name}, which the English file no longer has"
        );
    }
}

/// The functions `src` defines: each one's line and name.
fn fns(src: &str) -> Vec<(usize, String)> {
    src.lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let t = l.trim_start();
            let at = t.find("fn ")?;
            // Only qualifiers before `fn`: not a comment, a call or a type that mentions one.
            if !t[..at]
                .split_whitespace()
                .all(|w| w.starts_with("pub") || w == "const")
            {
                return None;
            }
            let name: String = t[at + 3..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty()).then_some((i, name))
        })
        .collect()
}

/// Where the row on line `line` of `PANEL_SOURCES[src]` is drawn, as (source, line) inside one of
/// the `ROOTS`: that line itself when it is in one, else each line that calls the function holding
/// it, followed through the helpers between.
fn drawn_at(src: usize, line: usize, depth: u32, out: &mut Vec<(usize, usize)>) {
    let holder = fns(PANEL_SOURCES[src])
        .into_iter()
        .take_while(|(i, _)| *i <= line)
        .last()
        .map(|(_, n)| n)
        .expect("a row outside any function");
    if ROOTS.contains(&(src, holder.as_str())) {
        out.push((src, line));
        return;
    }
    assert!(depth < 6, "{holder}: helpers nested too deep to follow");
    let call = format!(".{holder}(");
    let mut callers = 0;
    for (s, text) in PANEL_SOURCES.iter().enumerate() {
        for (i, l) in text.lines().enumerate() {
            if l.contains(&call) && !l.trim_start().starts_with("//") {
                callers += 1;
                drawn_at(s, i, depth + 1, out);
            }
        }
    }
    assert!(callers > 0, "{holder}: nothing draws it");
}

/// The lines that draw `s`'s rows: their source's index in `PANEL_SOURCES` and the range. A panel
/// section runs from its header to where it notes its state; a Settings window group from its
/// heading to the next (the last to Reset application state); the Export window is its function.
fn section_span(s: Section) -> (usize, std::ops::Range<usize>) {
    let find = |src: usize, p: &str| {
        PANEL_SOURCES[src]
            .lines()
            .position(|l| l.contains(p) && !l.trim_start().starts_with("//"))
            .unwrap_or_else(|| panic!("{s:?}: no `{p}` in source {src}"))
    };
    match s.host() {
        Host::Panel => {
            let start = find(0, &format!("id_salt(\"{}\")", s.key()));
            let end = find(0, &format!("note_section(ui, Section::{s:?}, &"));
            assert!(start < end, "{s:?}: its state is noted before its header");
            (0, start..end)
        }
        Host::Settings => {
            let start = find(3, &format!("group_heading(ui, Section::{s:?})"));
            let end = PANEL_SOURCES[3]
                .lines()
                .enumerate()
                .skip(start + 1)
                .find(|(_, l)| {
                    l.contains("group_heading(ui, Section::")
                        || l.contains("reset_confirm_open = true")
                })
                .map(|(i, _)| i)
                .expect("the Settings window's rows end at Reset application state");
            (3, start..end)
        }
        Host::Export => {
            let start = find(4, "fn draw_export_dialog(");
            let end = fns(PANEL_SOURCES[4])
                .into_iter()
                .map(|(i, _)| i)
                .find(|&i| i > start)
                .unwrap_or(usize::MAX);
            (4, start..end)
        }
    }
}

/// Where each panel source rings `name`'s row: the source's index and the line, as `marked` finds it.
fn mark_lines(name: &str) -> Vec<(usize, usize)> {
    let call = format!("id::{},", name.replace('-', "_"));
    let mut out = Vec::new();
    for (s, src) in PANEL_SOURCES.iter().enumerate() {
        for (i, l) in src.lines().enumerate() {
            let t = l.trim_start();
            if (l.contains("reveal_mark(") && l.contains(&call))
                || t.starts_with(&format!("({call}"))
                || t == call
            {
                out.push((s, i));
            }
        }
    }
    out
}

/// A row moved to another section (the regrouping stages, design/command-palette.md §4) takes its
/// setting's `section` with it: Enter opens that section to show the row, so a stale one opens the
/// wrong section and shows nothing.
#[test]
fn every_setting_is_drawn_inside_its_section() {
    let mut checked = 0;
    let mut in_windows = 0;
    for st in SETTINGS {
        // A section's own entry is its header.
        if st.name == st.section.name_id() {
            continue;
        }
        let (want, within) = section_span(st.section);
        let marks = mark_lines(msg_name(st.name));
        assert!(!marks.is_empty(), "{}: no mark", st.id);
        for (src, line) in marks {
            let mut at = Vec::new();
            drawn_at(src, line, 0, &mut at);
            for (s, l) in at {
                assert!(
                    s == want && within.contains(&l),
                    "{}: its row is drawn at source {s} line {}, outside {:?} (source {want} lines {}-{}): move the setting's `section` with its row",
                    st.id,
                    l + 1,
                    st.section,
                    within.start + 1,
                    within.end.saturating_add(1)
                );
            }
        }
        checked += 1;
        if st.section.host() != Host::Panel {
            in_windows += 1;
        }
    }
    // The Settings window's fifteen and the Export window's one.
    assert!(
        in_windows >= 16,
        "only {in_windows} window settings checked"
    );
    // Anti-vacuity: nearly every setting is a row in some section.
    assert!(
        checked > 60,
        "only {checked} settings checked: the scan no longer reads the panel"
    );
}

/// A setting with a `group` is drawn under that heading, and the rest of its section is not: the
/// palette shows the heading in the row's place and the row's label leaves it out, so a row on the
/// wrong side of the heading reads as something else. A heading of its own (Auto-zoom) runs to its
/// section's end; a heading that is a setting's own row (an animation's switch over its Speed, stage
/// B5) holds only the rows drawn right after it, up to the next of its section's other settings.
#[test]
fn every_grouped_setting_is_drawn_under_its_heading() {
    let panel = PANEL_SOURCES[0];
    let line_of = |p: &str| {
        let at: Vec<usize> = panel
            .lines()
            .enumerate()
            .filter(|(_, l)| l.contains(p) && !l.trim_start().starts_with("//"))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(at.len(), 1, "`{p}` is on {} lines of panels.rs", at.len());
        at[0]
    };
    let mut groups: Vec<Msg> = SETTINGS.iter().filter_map(|s| s.group).collect();
    groups.dedup();
    let mut grouped = 0;
    let mut outside = 0;
    for g in groups {
        let heading = line_of(&format!("tr!({})", msg_name(g).replace('-', "_")));
        // The heading's section's other settings, each where it is drawn. Headings inside a
        // section are the panel's; a window's groups are its sections.
        let mut rows = Vec::new();
        let mut section_end = None;
        for st in SETTINGS {
            if st.name == st.section.name_id() || st.section.host() != Host::Panel || st.name == g {
                continue;
            }
            let end = line_of(&format!("note_section(ui, Section::{:?}, &", st.section));
            let start = line_of(&format!("id_salt(\"{}\")", st.section.key()));
            if !(start..end).contains(&heading) {
                continue;
            }
            section_end = Some(end);
            for (src, line) in mark_lines(msg_name(st.name)) {
                let mut at = Vec::new();
                drawn_at(src, line, 0, &mut at);
                rows.extend(at.into_iter().map(|(_, l)| (l, st)));
            }
        }
        let section_end = section_end.expect("a heading outside every panel section");
        let end = if SETTINGS.iter().any(|st| st.name == g) {
            rows.iter()
                .filter(|(l, st)| *l > heading && st.group != Some(g))
                .map(|(l, _)| *l)
                .min()
                .unwrap_or(section_end)
        } else {
            section_end
        };
        for (l, st) in rows {
            let under = heading < l && l < end;
            let (l, h) = (l + 1, heading + 1);
            if st.group == Some(g) {
                assert!(
                    under,
                    "{}: drawn at line {l}, not under its heading (line {h}) and before the section's next row",
                    st.id
                );
                grouped += 1;
            } else {
                assert!(
                    !under,
                    "{}: drawn at line {l}, under line {h}'s heading: no `group`",
                    st.id
                );
                outside += 1;
            }
        }
    }
    // Anti-vacuity: Auto-zoom's four rows, the live render panel's Opacity, the palette's, the
    // light's and the glow's Speed, edge shading's five rows and the lines' five, and the other rows
    // of their sections. A setting that loses its `under` is not checked here at all: the count, and
    // the test after this one, catch it.
    assert!(
        grouped >= 18 && outside >= 20,
        "{grouped} grouped (18 expected: has a setting lost its `under`?) and {outside} other rows checked"
    );
}

/// Settings whose labels read alike (the animations' "Speed", edge shading's and the lines' Width,
/// Strength and Color) are each shown under the row they belong to, so the palette never lists two
/// rows that look the same: a label that more than one setting has must come with a `group`, and no
/// two may share both.
#[test]
fn settings_that_read_alike_are_told_apart_by_their_heading() {
    let english = crate::i18n::english();
    let mut by_label: std::collections::HashMap<String, Vec<&Setting>> = Default::default();
    for st in SETTINGS {
        by_label
            .entry(english.text(st.name).trim().to_lowercase())
            .or_default()
            .push(st);
    }
    let mut alike = 0;
    let mut untold = Vec::new();
    for (label, sts) in by_label.iter().filter(|(_, sts)| sts.len() > 1) {
        let mut headings = HashSet::new();
        for st in sts {
            alike += 1;
            if !st.group.is_some_and(|g| headings.insert(g.0)) {
                untold.push(format!("{} (\"{label}\")", st.id));
            }
        }
    }
    untold.sort();
    assert!(
        untold.is_empty(),
        "labeled as other settings are, with no `under` (or the same one) to tell them apart: {untold:?}"
    );
    // Anti-vacuity: the three Speeds and the two Widths, Strengths and Colors.
    assert!(alike >= 9, "only {alike} settings read alike: is the English catalog read?");
}

#[test]
fn every_section_key_is_its_headers_id_salt() {
    let panel = PANEL_SOURCES[0];
    for s in [
        Section::Navigate,
        Section::Quality,
        Section::Coloring,
        Section::Masses,
        Section::Effects,
        Section::Overlays,
    ] {
        assert_eq!(s.host(), Host::Panel, "{s:?}");
        assert!(
            panel.contains(&format!("id_salt(\"{}\")", s.key())),
            "{s:?}: no header keeps its state under {}",
            s.key()
        );
        assert!(
            panel.contains(&format!("Section::{s:?}, &")),
            "{s:?}: its header does not note its state"
        );
    }
}
