# Command palette and control regrouping

The user, 2026-12-17: "let's evaluate the UI. It's gotten quite a few controls. Do a deep analysis of
the UI controls, how they are organized, what are most used, are related controls close to each other.
Would it make sense to have a search box or command dialog where you can type in a command to find it
in the UI?" After the review (§1), the user asked for this design before any code.

Two parts: **A**, a command palette that finds any command or setting and shows where it lives;
**B**, regrouping so that related controls sit together and each setting has one home. Search finds
things; it does not put related things together, so neither part replaces the other.

Inventory: the UI source on main `920eb578` and a full `--uitest` walk on build 8554 (1280x800, 277
steps). Points marked ⚑ are the user's to decide (§9).

## 1. What the review found

| Surface        | Size                                                                                                      |
| -------------- | --------------------------------------------------------------------------------------------------------- |
| Menu bar       | 7 menus, 6 submenus, 73 fixed items plus lists (fractals, methods, palettes, landmarks, bookmarks)        |
| Toolbar        | 20 items, 16 of them icon-only                                                                            |
| Control panel  | up to 11 sections, about 200 controls; Coloring alone is 25 rows at Smooth and over 45 with an orbit trap |
| Windows        | about 45                                                                                                  |
| Keyboard       | about 14 shortcuts                                                                                        |
| Session        | 255 saved settings                                                                                        |
| Interface text | 2,938 messages in 15 languages, 532 of them hover descriptions                                            |

What works: inside a section, related rows are together (each effect's rows sit under its checkbox;
Coloring's method, palette and mapping groups are split by separators); a grayed control says why on
hover; a fractal's own section appears only for that fractal; menus and dialogs follow written
standards (`UI-DESIGN.md` §8.1-8.3).

What does not:

1. **Six settings have a control in two places**, bound to the same value: orbit overlay (Tools menu,
   Overlays), auto-zoom priority and target (Tools menu as radio buttons, Advanced as selectable
   labels), minimap (View menu, Overlays), glitch correction (Export window, Advanced), update track
   (Welcome, File ▸ Settings). The Color menu repeats the panel's method, palette, fit range, scale and
   equalize. The copies drift: the orbit overlay has a different hover text in each place.
2. **Features are split across surfaces.** Auto-zoom is in four places (toolbar and A, Tools, View, and
   the panel's Advanced section, where its dive limit is the only copy). One Speed slider in Coloring
   drives the palette animation, the light's rotation, the glow's flow and the trap's phase, in three
   sections; with a drum trap the slider is 25 rows below the trap's own checkbox. The Overlays section
   has 2 of the 7 overlays. The Navigate menu and the Navigate section hold different things, and Find
   minibrot (M) is under Tools (on purpose since beta.85: §4.3).
3. **App preferences live in the picture panel.** Sound, prefer detail while zooming, live render
   budget, minimum motion resolution, second graphics card and the accelerators are in Advanced; frame
   rate, UI scale, theme, updates, snapshot and the reference cache are in File ▸ Settings; watermark,
   live render panel and timestamp in View; theme, watermark and updates in the Welcome window too;
   language on the toolbar.
4. **Iterations is off screen** at 1280x800: Quality sits below the 25-row Coloring section.
5. **Sections forget being open.** eframe is built without `persistence`, so Effects, Overlays and
   Advanced start closed every launch, even with an effect on.
6. **The masses section grows to about 70 rows** with three masses and four mirrors or lenses (7 rows a
   mass, 7-9 an element), more than three screens, though each one can already be dragged on the
   picture.

Most used: the app records no usage, and this design adds none. Inferred from the workflows: every
session uses pan and zoom, the fractal, palette and method, iterations, home or undo, snapshot or export
and bookmarks; these are well placed except iterations. Frequent but buried: relief lighting (Effects,
closed at start), the auto-zoom settings (Advanced), masses and mirrors (long).

The palette was planned from the start: `UI-DESIGN.md` §3, §6, §8 and §11 make a Ctrl+P command palette
"the primary way advanced features stay discoverable", and the mockups have one (`design/mockups/`
screen 08, `design/Fractadyne.dc.html`). It was never built.

## 2. Principles

1. **One home per setting.** A setting's control, with its options, lives in one place. A menu may
   carry the same on/off as a shortcut only when both are drawn from one definition (same label, same
   hover text), so they cannot drift; sliders and lists never get a second copy.
2. **The control panel holds what changes the picture; a Settings window holds how the app behaves.**
3. **Things that work together sit together**: an animation's speed under the animation, a feature's
   settings beside the button that starts it.
4. **Nothing to relearn for someone who never presses Ctrl+P.** Every move is listed in the CHANGELOG,
   and searching an old name finds the new place.

## 3. Part A: the command palette

### 3.1 Opening and closing

- Ctrl+P (⚑ §9.1), a search button on the toolbar right after the Help menu (⚑ §9.2), and Help ▸ Find a
  command… with the shortcut beside it. The search glyph is Lucide `search`, added through
  `scripts/subset_lucide.py` (never by hand in `icons.rs`).
- An `egui::Modal` (egui 0.31.1 has it) at the top center, below the top bar, about 560 pt wide: a text
  field and up to 12 result rows in a `ScrollArea` capped against `ctx.screen_rect()`, never a constant.
- Esc, a click outside, or running an entry closes it. Reopening starts empty.
- The single-key shortcuts (A, M, B, [, ], Space) already stand down while a text field has focus
  (`ctx.wants_keyboard_input()`), so typing in the field triggers none of them.

### 3.2 What it finds

| Kind    | Entries                                                                           | Enter                    |
| ------- | --------------------------------------------------------------------------------- | ------------------------ |
| Command | every menu and toolbar action, about 80 (Export image…, Find minibrot, Undo view) | runs it                  |
| Setting | every control panel row, about 200                                                | shows it (§3.6)          |
| Fractal | the families, custom formulas, the formula library's entries                      | switches to it           |
| Method  | the coloring methods                                                              | switches to it           |
| Palette | presets, collections, custom gradients                                            | switches to it           |
| Place   | landmarks (Navigate menu) and bookmarks                                           | goes there               |
| Help    | the Help window's topics                                                          | opens Help at that topic |

Lists are read when the palette opens, so a new bookmark or palette is found at once.

### 3.3 A result row

The name in the language in use; a small tag for its kind; where it lives (Controls ▸ Effects, Tools
menu, toolbar); its shortcut; its state for a setting (on, off, or the value); and the first line of its
hover text, dimmed. An entry that is not available now is grayed with its reason: the same text its
control shows on hover (`menu_autopilot_dual_hover`, `masses_no_solver`, `no_derivative_reason`), so
there is one reason per condition.

### 3.4 Matching

- Folded for comparison: lowercase, and Latin accents removed by a small table (é → e, ł → l, ß → ss);
  no new dependency (`unicode-normalization` is not in the tree, and the app's languages need only
  this).
- Score, best first: the query starts a word of the name; the query is inside the name; the query's
  letters appear in order in the name, at least two; the query is inside the hover text. Ties: recently
  used first, then shorter names.
- The English name is searched too when the language is not English, so a name read on a forum or in
  the CHANGELOG is found. It follows the state as the name shown does (Turn extras back on, Resume
  animations, Stop auto-zoom), and a tie found in English goes by the English text's length (§23).
- Japanese, Korean and Chinese names have no word spaces: substring only there.
- About 400 entries plus bookmarks: a linear scan per keystroke, well under a millisecond.

### 3.5 Recent entries

An empty field lists up to eight recently used entries, newest first, kept by their stable ids in
`SessionState::palette_recent`. They stay on this machine; nothing about use is ever sent. An id a later
version no longer has is dropped on load.

### 3.6 Showing a setting where it lives

Enter on a setting closes the palette, opens the control panel if it is hidden, opens the setting's
section, scrolls the row to the middle of the panel and draws a ring around it that fades over 1.5 s.

- The section opens the way the UI walk opens Effects today (`CollapsingHeader::open(Some(true))` on
  one frame), and stays open (§4.7).
- Each row that can be shown calls `reveal_mark(ui, id::<label>, &response)` after drawing: one line per
  row. When the mark matches the pending target it scrolls to the response's rect and paints the ring.
- ⛔The ring is painted on the decoration layer and adds no layout: a line that appears above a slider
  in mid-drag ends the drag (2026-12-09), and a highlight that took space would move the rows.
- A setting that its context hides (the trap's rows with another method; Effects without a distance
  estimate; the Julia color link outside the dual view) is listed grayed with its reason. Enter shows
  the control that turns it on (the Method row) rather than switching it (⚑ §9.4).
- A simple on/off can be flipped from the list with Ctrl+Enter, without leaving (⚑ §9.3).

### 3.7 Running an entry

The palette never runs anything while it lays out. Enter stores the entry's id as a target, and
`update()` runs it once after the UI pass. ⛔egui may lay out a frame twice and paint it once, so a
request consumed during layout can be lost in the discarded pass (the Life step lesson). A command does
exactly what its menu item does: the table calls the same functions and sets the same flags
(`self.export.open = true`, `self.find_minibrot(ctx)`, `self.toggle_autopilot(ctx)`).

### 3.8 The command table

`crates/fractadyne-app/src/ui/commands.rs`:

```rust
pub(crate) struct Entry {
    /// Stable, kept in `palette_recent`: "file.export", "effects.relief", "navigate.autozoom".
    pub id: &'static str,
    /// The label its menu item or panel row shows, so both say the same thing in every language.
    pub name: Msg,
    /// Its hover text.
    pub hint: Option<Msg>,
    pub place: Place,             // Menu(&[Msg]), Toolbar, Panel(Section)
    pub keys: Option<&'static str>, // "Ctrl+S", "M"
    pub kind: Kind,
}

pub(crate) enum Kind {
    Run(fn(&mut FractadyneApp, &egui::Context)),
    Setting { section: Section, flip: Option<fn(&mut FractadyneApp) -> &mut bool> },
}

/// Ok, or why not, in the words the control itself uses on hover.
pub(crate) fn available(app: &FractadyneApp, e: &Entry) -> Result<(), String>;
```

The menus and the toolbar keep drawing themselves in stage A1. Stage A3 (⚑ §9.9) has them draw their
items from this table, which makes §2's "one definition" true by construction.

**Drift guard**: a unit test reads the panel and menu sources (`ui/panels.rs`, `ui/menus.rs`,
`ui/masses_panel.rs`, `ui/optics_panel.rs`), collects each message id used as the label of a button,
checkbox, labeled row or menu item, and requires it to be in the table or in a short `NOT_LISTED` list
with a reason (a dialog's Cancel, a section heading). A control added without an entry fails the test.

## 4. Part B: regrouping

### 4.1 B1: a Settings window

File ▸ Settings… opens a window in place of today's submenu. Its groups and what moves into them:

| Group     | Settings                                                                                                                    | From                           |
| --------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| Display   | theme, UI scale, frame-rate cap, language, the "Fd" watermark                                                               | File ▸ Settings, View, toolbar |
| Rendering | live render budget, minimum motion resolution, prefer detail while zooming, second graphics card, BLA, series approximation | Advanced                       |
| Files     | snapshot behavior, sound when a render finishes, reference cache…                                                           | File ▸ Settings, Advanced      |
| Updates   | stable or beta, check on launch (Help ▸ Check for updates stays)                                                            | File ▸ Settings                |
| Reset     | Reset application state… (red, last, its own confirmation unchanged)                                                        | File ▸ Settings                |

The language stays on the toolbar too (a person who cannot read the current language must find it
without reading); the Welcome window keeps its first-run choices as one definition each with this
window. Glitch correction moves to the Export window alone: it is an export option. The panel's
Advanced section is then empty and goes away (its auto-zoom rows move by §4.2).

### 4.2 B2: auto-zoom in one place

A group "Auto-zoom" at the end of the panel's Navigate section: dive limit, priority, target, and show
the target. The toolbar button and A start and stop it; the Tools menu keeps Start/Stop only (its radio
copies go). ⛔No slider goes into a menu: beta.85's review (2026-08-13) objected to a slider in a dropdown,
which is why the orbit overlay's speed stayed in the panel.

### 4.3 B3: the menus keep beta.85's structure (⚑ §9.6)

The menus were reorganized in beta.85 from an external review (CHANGELOG, "Menu reorganization"):
Navigate answers "where can I go?"; Color exists because coloring is what people do most; Tools leads with
the mathematical differentiators (Find minibrot, the Newton and Misiurewicz solver); the Fractal menu
holds the set, Julia or both, since that selects what renders; View holds view and panel concerns. That
reasoning still holds, and with the palette nobody has to guess a menu to find an item. So B3 changes
only what the principles require:

- Tools loses the auto-zoom priority and target radio buttons (§4.2).
- View loses the live render panel's opacity slider, a slider in a menu (§4.4).
- Show the auto-zoom target moves from View to the Auto-zoom group (§4.2).
- The on/off items the menus share with the panel (orbit overlay and Normalize in Tools; minimap in
  View) are drawn from the same table entries as the panel's rows (§2.1).

Considered and not recommended: one Navigate menu for everything that moves the view (adding home,
reset, undo and redo from View, and Find minibrot, the solver and auto-zoom from Tools). It is tidier,
but it undoes beta.85's choice to lead Tools with the solvers and moves the items people already know.

### 4.4 B4: one home for the overlays

The Overlays section holds every overlay and its options: orbit (normalize, racing dot, its speed),
minimap, timestamp, and the live render panel's mode and opacity (its opacity is a slider inside the View
menu today, against §4.2's rule). Showing the auto-zoom target stays with auto-zoom (§4.2). The View and
Tools menus keep their show and hide items, drawn from the same table entries (§2.1). The masses'
distortion grid and trails stay with the masses: they belong to them.

### 4.5 B5: each animation's speed under it (⚑ §9.5)

Rotate light, Animate glow and Animate the phase each get a Speed row under their own checkbox; the
palette animation keeps today's. New session keys `light_spin_speed`, `glow_flow_speed`,
`trap_phase_speed`, each defaulting to the stored `palette_anim_speed` when absent, so an old session
animates exactly as before. Tours and saved views carry no animation speed (checked: the view text and
the tour keys have none), so no format changes.

### 4.6 B6: Quality above Coloring

Order: Navigate, Quality, Coloring, Masses, Effects, Overlays, About, Performance. Quality is three rows,
so Iterations sits near the top, on screen at 1280x800 with the panel's default sections open.

### 4.7 B7: sections remember being open

`SessionState::panel_sections: BTreeMap<String, bool>`, keyed by each section's `id_salt`
(`fractadyne.panel.effects`). A section never stored opens when it is in use (Effects with any effect
on, Overlays with any overlay on, Masses with masses, as Masses already does) and otherwise as today.
App-owned state is the established way here (`right_panel_open`, `perf_panel`): ⛔eframe's
`persistence` feature is off, so egui keeps nothing across launches.

### 4.8 B8: one open mass or element at a time (⚑ §9.8)

Each mass and each mirror or lens shows one header row (its name, Pinned, delete, a one-line summary);
the selected one shows its rows. Selecting is a click on its header, or a press without a drag on its
marker in the picture. New state `masses_selected: Option<Pick>` (not saved). Motion, trails and the
mirrors' softness keep their rows.

### 4.9 B9: the remaining duplicates

| Setting                    | Today                                  | After                                                                |
| -------------------------- | -------------------------------------- | -------------------------------------------------------------------- |
| Orbit overlay              | Tools menu, Overlays (two hover texts) | Tools menu and Overlays, one definition                              |
| Auto-zoom priority, target | Tools (radio), Advanced (labels)       | Navigate ▸ Auto-zoom                                                 |
| Minimap                    | View menu, Overlays                    | View menu and Overlays, one definition                               |
| Glitch correction          | Export window, Advanced                | Export window                                                        |
| Update track               | Welcome, File ▸ Settings               | Welcome and the Settings window, one definition                      |
| Fit range, scale, equalize | Color menu, Coloring                   | Coloring (⚑ §9.7); the Color menu keeps the method and palette lists |

### 4.10 B10: one place to see and pause what is moving

The user, 2026-12-17: "should the play/start all be grouped together somewhere?" Seven things animate
the picture on their own, from four sections: the palette's colors (Coloring ▸ Animate), the light's
turn (Effects), the glow's bands (Effects), a wave trap's phase (Coloring), the orbit's racing dot
(Overlays), the masses' motion (Masses ▸ Motion) and a Life universe running (the Life section). Each
start control stays beside the feature it animates, as §4.5 has it: the light's turn belongs beside the
light's angle. What is added is one place that shows them all:

- **A status-bar item, "Animating"**, there only while one of the seven is on. A click opens a list of
  the ones that are on, each with its own switch (drawn from the same table entries as its panel row,
  §2.1), and **Pause all** or **Resume**.
- **Pause all freezes; it turns nothing off.** Each animation holds where it is (the palette's offset,
  the light's angle, the phase, the masses' time, the generation), and Resume goes on from there. While
  paused the app stops asking for frames for them, so the graphics card goes idle: the point of it at
  depth, where the trap's phase recalculates the whole picture at every step.
- **P** pauses and resumes (no other key uses it; Ctrl+P opens the palette), and the palette has both.
- The pause is not saved: a new launch starts with the animations as they were set.
- Tours and auto-zoom move the camera and keep their own controls (the tour's transport bar, A, Esc).

### 4.11 B11: turn off the extras

The user, 2026-12-17: "Is there an option to reset / turn off all extras (colorings, animations,
etc.)?" Today there is Color ▸ Reset coloring settings (the tuned numbers and the palette's animation
back to defaults; the method, palette, inside, trap and Effects kept), a double-click on a slider (that
slider), the view resets, and File ▸ Reset application state, which deletes everything, bookmarks
included. Nothing switches the extras off at once.

**Color ▸ Turn off extras** (and in the palette) switches off:

| Group      | Switched off                                                            |
| ---------- | ----------------------------------------------------------------------- |
| Layers     | band texture, layer, bump, gloss, binary decomposition                  |
| Effects    | relief lighting, distance glow, edge shading, equipotential lines, rays |
| Animations | all seven of §4.10                                                      |
| On top     | the orbit overlay, the masses' distortion grid and trails               |

It keeps the fractal, the view, the method, the palette, the inside, iterations and quality, the masses
and the mirrors and lenses themselves (they are the picture's subject, not an extra), and the instruments
(minimap, performance panel, timestamp).

- **The tuned values stay.** Switching a checkbox off does not reset its sliders, so turning one effect
  back on brings back its look exactly.
- **One click undoes it.** The item then reads **Turn extras back on**, which switches on exactly the ones
  that were on. It goes back to Turn off extras once any of them is switched by hand, the fractal changes,
  or a view is opened. Kept in memory only, not saved.
- A layer that is a choice in a list (band texture, layer, bump, gloss) is set to None and its choice is
  what the undo restores.

## 5. Stages

| Stage | Contents                                                                                                           |
| ----- | ------------------------------------------------------------------------------------------------------------------ |
| A1    | The table and the palette for commands, fractals, methods, palettes, places and help topics; Ctrl+P and the button |
| A2    | Settings in the table, `reveal_mark` in the panel rows, B7 (remembered sections, which A2's reveal needs)          |
| B6    | Quality above Coloring                                                                                             |
| B2+B3 | Auto-zoom group; the menu changes of §4.3                                                                          |
| B1    | The Settings window                                                                                                |
| B4    | Overlays                                                                                                           |
| B5    | Animation speeds                                                                                                   |
| B10   | The Animating item, Pause all, P                                                                                   |
| B11   | Turn off extras and its undo                                                                                       |
| B8    | Masses and elements one at a time                                                                                  |
| B9    | The rest of the duplicates                                                                                         |
| A3    | (⚑ §9.9) Menus and toolbar drawn from the table                                                                    |

Each stage is its own commit with its CHANGELOG entry and the moved items listed. The palette's paths
come from the table's sections, so the regrouping stages update them with no extra work.

## 6. Tests

Unit (`crates/fractadyne-app/tests/unit/ui/commands/`):

- Matching: a word start beats a substring, which beats letters in order, which beats the hover text;
  accents fold (`lumiere` finds Lumière); a Japanese substring; the English name found under another
  language; ties go to recent then shorter.
- The table: ids unique; every name and hint resolves in the English catalog; every setting's mark has
  exactly one `reveal_mark` call in the panel sources.
- The drift guard (§3.8).
- `palette_recent`: capped at eight, newest first, unknown ids dropped.
- Pause all (B10): every animation's clock holds while paused and goes on from the same value; nothing
  that was on is off after Resume.
- Turn off extras (B11): everything in §4.11's table is off, everything kept is unchanged, the sliders'
  values are untouched; the undo restores exactly the set that was on; a switch changed by hand drops
  the undo.
- Session round trip of the new keys; a session without them loads with today's behavior (the speeds take
  `palette_anim_speed`, sections take today's defaults).
- Keys, driven through a headless `egui::Context` with `RawInput` events as the formula editor's tests
  are: Tab and Esc held by the field (`set_focus_lock_filter` after the `TextEdit`), Up and Down move the
  selection, Enter taken on press; and with the window unfocused, since `Response::has_focus()` is false
  then (read `memory.has_focus`).

UI walk (`--uitest`), each sabotage-checked against a build that breaks what it measures:

| Step                  | Checks                                                                                                                                      |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `palette-open`        | the field has focus; the empty list shows recent entries                                                                                    |
| `palette-find`        | "relief" lists the Effects row first                                                                                                        |
| `palette-reveal`      | after Enter: the section is open, the row's rect is inside the panel's visible area, the ring is drawn (sabotage: skip opening the section) |
| `palette-run`         | "export" + Enter opens the Export window                                                                                                    |
| `palette-unavailable` | auto-zoom in the dual view is grayed with its reason                                                                                        |
| `palette-language`    | a query in another language finds its row                                                                                                   |
| `panel-sections-kept` | a section closed, the app restarted (state reloaded): still closed                                                                          |
| `animating-pause`     | with the palette animating and the light turning, P: two frames apart are identical; P again: they differ (sabotage: P that does nothing)   |
| `extras-off`          | relief and an orbit overlay on, Turn off extras: the picture equals the plain method's; Turn extras back on: equals the first picture       |

Every regrouping stage re-shoots the panel and menu screens; they are looked at, at 1280x800, before the
stage is called done.

## 7. Risks

- **Focus**: egui acts on Tab and Esc before any widget, and drops focus on a press elsewhere; the
  formula editor's fixes (§6) apply as they are.
- **A request lost to a discarded layout pass**: §3.7.
- **The table falling behind the panel**: the drift guard.
- **Rows that move under the pointer**: the ring adds no layout (§3.6).
- **Translation**: about 40 new messages (the palette's texts, tags, the Settings window's group names),
  drafted in all 15 languages as for earlier features; moved controls keep their messages.
- **Muscle memory**: menu items move (B3). The CHANGELOG lists each move, and the palette finds an item by
  its name wherever it went.
- **Old sessions**: every new key is optional with today's behavior as its default; `palette_anim_speed`
  stays.

## 8. Not in this design

Usage counting beyond the local recent list; macros or command chaining; a search inside the Help text
(its topics are indexed, not its paragraphs); dockable panels (`egui_dock`, `UI-DESIGN.md` §1.2).

## 9. Decisions

The user, 2026-12-17: "The recommendations look good", so each row below is decided as recommended; B10
and B11 were added at the user's questions and accepted ("yes, proceed").

| #    | Question                                                                              | Decided                                                  |
| ---- | ------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| 9.1  | The shortcut: Ctrl+P (as `UI-DESIGN.md` planned), Ctrl+K, or both                     | Ctrl+P                                                   |
| 9.2  | The search button: after the Help menu, or in the control panel's header              | after the Help menu                                      |
| 9.3  | Ctrl+Enter flips a simple on/off from the list                                        | yes                                                      |
| 9.4  | A setting its context hides: show the control that turns it on, or turn it on         | show the control; never change the picture from a search |
| 9.5  | Animation speeds: one per animation, or the shared Speed shown under each animation   | one per animation                                        |
| 9.6  | Keep beta.85's menus with §4.3's small changes, or one Navigate menu for all movement | keep beta.85's menus                                     |
| 9.7  | Drop fit range, scale and equalize from the Color menu                                | yes                                                      |
| 9.8  | Masses and elements one open at a time, picked on the picture                         | yes                                                      |
| 9.9  | Menus and toolbar drawn from the table (A3)                                           | yes, after B9                                            |
| 9.10 | Order: the palette first (A1, A2), then the regrouping                                | palette first                                            |

## 10. Built: stage A1 (2026-12-17, `feat/command-palette`)

`ui/command_palette.rs`: 64 commands (every menu item and toolbar button that runs something), the
three ways to show a fractal, the fractals, the coloring methods, the palettes (presets, saved
gradients, custom, duotone, binary), the Navigate menu's landmarks and exact points, the bookmarks and
the Help topics. Ctrl+P, a search button right after the Help menu, Help ▸ Find a command….
`SessionState::palette_recent`. 18 new messages in all 15 languages (drafts).

Where it differs from §3:

- **The row does not carry the description.** A row shows the name, its kind, its state and shortcut,
  and where it lives; the chosen row's whole hover text, and the reason it cannot run, are under the
  list, wrapped. A row cut to one line hid the end of long descriptions and reasons, and the walk's
  text check rightly warned about interface text shortened to fit.
- **The message ids are `cmd-palette-*`**: `palette-*` already names the color palettes' texts.
- **An on/off command's state is a box, ticked when on**, as its menu's checkbox shows it, not the words
  on and off. ⛔The words broke the walk: it counts a painted text as the interface's own when it holds
  any text the app has handed out, and German "an" (on) is inside "Elephant", "antenna" and "variant",
  so the Misiurewicz explorer's and the formula library's names, cut on purpose as data, turned into
  interface text shortened to fit (three new warnings in the full walk). A box needs no word in any
  language.
- **The palette's walk steps come after the fractal and palette dropdowns**, not at the start. For the
  same reason: the palette hands out every fractal's name, and early in the walk that made "Burning
  Ship" in a formula library entry's description (data, cut on purpose) count as interface text.
- **Not indexed yet**: the formula library's entries (§3.2). They come with stage A2.
- **⚠The toolbar at 1280 px**: the search button pushes the language menu onto a second row of the top
  bar at the walk's 1280x800 window (the bar had about 20 px to spare). Wider windows are unchanged.
  ✅Decided (the user, 2026-12-17: "go with the recommendation"): the language menu, the bar's last
  item, shows its icon alone, its name on hover, when the name does not fit on the row; the icon is
  what someone who cannot read the language looks for. The walk's `home` step checks the bar is one
  row (`top-bar-one-row`; sabotaged: the name kept whatever the room, the bar two rows, the check
  failed).
- ⛔**A walk on a `cargo build` exe needs `target/release/languages/`** (`fractadyne-<tag>.ftl`, as
  `scripts/build-accelerated.ps1` copies them). Without them a language switch sets the tag and keeps
  every text in English: `palette-language` failed that way before the files were copied.

Checks: unit tests `tests/unit/ui/command_palette/` (15: folding, the tiers, ranking, the recent list,
the commands' ids and names, the drift guard over the menu bar's source, and the keys through a bare
`egui::Context`: type, Down, Enter on its press, Ctrl+Enter, Tab held, Esc closes) and the state
crate's round trip of `palette_recent`. UI walk: `palette-open`, `-find`, `-run`, `-unavailable`,
`-language`, `-english`. Sabotaged: Enter not taken, English names not searched, a menu item
without an entry: the matching unit tests and walk steps failed; running an entry that cannot run, on
its own (Enter's break had hidden it): `palette-unavailable` failed.

## 11. Built: stage A2 (2026-12-17, `feat/palette-settings`)

`SETTINGS` in `ui/command_palette.rs`: 74 control panel rows, each with its section, when it is drawn
(`Shown`) and, for 25 of them, the on/off field Ctrl+Enter flips (`Flip`). Each row calls
`reveal_mark(ui, id::<its label>, &response)` once; a section's own entry (the masses) rings its
header through `note_section`. `SessionState::panel_sections` keeps each section open or closed
(B7, §4.7), applied at the panel's first drawing; Effects and Overlays open at start when something
in them is on, unless the session kept them closed. 4 new messages in all 15 languages.

Where it differs from §3.6 and §4.7:

- **The conditions are the panel's own.** `band_rows_shown`, `stripe_rows_shown`,
  `orbit_shape_rows_shown`, `trap_row_shown`, `angle_rows_shown` (`ui/panels.rs`) replaced the
  inline tests the panel had, and the palette calls the same functions, so it cannot list as shown
  a row the panel hides.
- **Only hidden rows are unavailable.** A row the panel draws grayed (Effects without a distance
  estimate, Speed while nothing animates) is shown as any other: the panel's own hover says why.
- **Not every row is a setting.** A choice's own rows (a trap shape's parameters, a texture's
  strength, a tail's length, the inside's palette) are found through the choice; the unit test lists
  each such label with why (`PANEL_NOT_LISTED`, 30), and fails on a new panel row in neither list.
- **Ties put a command first** (`kind_rank`): with settings indexed, "auto-zoom" matched the shorter
  "Auto-zoom target" before the Tools command, and `palette-unavailable` failed until it did.
- **Not indexed yet**: the masses' and the mirrors' own rows (one set per mass or element), and the
  formula library's entries (applying one is not a single call yet).

Checks: unit tests (every setting's id, name and mark; the panel's rows against the table; each
section's key; command before setting on a tie), the state crate's round trip of `panel_sections`,
and walk steps `palette-reveal`, `-reveal-instead`, `-flip`, `panel-sections-kept`. Sabotaged at
once, one break per check: a reveal not opening its section, a hidden setting not showing the Method
row, Ctrl+Enter not flipping, the kept sections not applied, Cycle's mark removed: each failed its
check, and only its check.

## 12. Built: stages B6 and B2+B3 (2026-12-17, `feat/regroup-quality-autozoom`)

B6 (§4.6): Quality is drawn after Navigate and before Coloring, and, as before, only for an
escape-time fractal (a Life universe has none of its rows). At 1280x800 with the sections as they
first open, the Iterations row's top is at y 377 of 800.

B2 (§4.2) and B3's auto-zoom items (§4.3): the group Auto-zoom closes the Navigate section under a
separator and a small heading (`panel-autozoom-group`, new in all 15 languages): dive limit,
priority, target (moved from Advanced) and Show auto-zoom target (from the View menu). The Tools menu
keeps Auto-zoom (start/stop) and loses its Priority and Target rows; six messages only they used went
from all 15 language files. In the palette, Show auto-zoom target is now a setting in Navigate
(Ctrl+Enter switches it) instead of a View command, and the three moved rows' settings say Navigate.
B3's other items wait for their stages: the live render panel's opacity slider (B4) and drawing the
menus' on/off items from the table (A3).

The moved rows first kept their labels ("Auto-zoom dive limit" under the Auto-zoom heading). The
user, 2026-12-17: "Trim auto zoom prefix": they read Dive limit, Priority, Target and Show target in
all 15 languages. A setting now has a `group` (`Setting::under`): the palette shows the heading in
its place (Controls ▸ Navigate ▸ Auto-zoom) and searches the heading and the label together
(`Entry::alias`, joined without a space in Japanese and Chinese, `heading_and_label`), so "auto-zoom
priority" still finds Priority, and the English alias does the same in another language. The Help
topic on auto-zoom said priority was "in the right panel (or under Tools)", stale since B2: it now
says where the group is, in all 15 languages. Unit tests: a grouped row found by the heading and
label; the join; every grouped setting drawn under its heading and the rest of its section above it.
Sabotaged: the alias not searched, and Show target's group dropped: each failed its own test, and
only that one.

Checks: a unit test that every setting's row is drawn inside the section its entry names, following
helper functions (and `method_list.rs`, `second_gpu.rs`) back to `draw_right_panel`, so a regrouping
stage that moves a row cannot leave the palette opening the old section. Walk: `right-panel` checks
that Iterations is wholly on screen, and `palette-reveal-autozoom` finds "dive limit" with Navigate
and Advanced closed and expects Navigate opened, the row ringed in view, Advanced left closed.
Sabotaged: Quality back below Coloring and the dive limit's entry left on Advanced, together: both walk
checks failed, each on its own break, and the unit test named the dive limit; the Inside row's entry
on Effects, alone (the unit test stops at its first wrong setting): the unit test named it, at its
`method_list.rs` row's caller in Coloring.

Found by the full walk: four standing-wave steps (`trap-polygon-wave`, `trap-drum` and its two
forms) compared pictures of two sizes and failed, twice. The walk reads the view at 320 wide and the
view's aspect in rows; the Auto-zoom rows made the panel 2 px wider, the view 942 px, which is 242.5
rows, and a third of a pixel more or less of panel (942.31 against 942.0, measured) gave 242 or 243.
`uitest_inside_size` now keeps the last such step's height while it is within a row of the view's;
the check prints both sizes and the view's when it fails. Rounding to 16 rows was tried first and
undone: an export at the size is framed by its own aspect while the view's read is stretched to it,
and at 240 rows (1% off) `basin-export-is-the-view` measured 3.23 against its 3.0 limit (1.67 before).

## 13. Built: stage B1 (2026-12-17, `feat/settings-window`)

`ui/settings_window.rs`: File ▸ Settings… opens a window in place of the submenu, with §4.1's
groups: Display (theme, UI scale, frame-rate cap, language, the "Fd" watermark), Rendering (live
render budget, minimum motion resolution, prefer detail while zooming, second graphics card, BLA,
series approximation), Files (snapshot, the finish sound, Reference cache…), Updates (the release
track, check on launch), then Reset application state…, red and last. The panel's Advanced section,
the File menu's submenu and its Reset application state, and View ▸ Show "Fd" watermark are gone.
Glitch correction is in the Export window alone. 6 new messages in all 15 languages, 9 dropped; the
Help text on series approximation, the second card's off notice and the snapshot dialog's note name
the new places, built from each language's own words.

Where it differs from §4.1:

- **The sound when a render finishes is in Files**, beside the snapshot: it was in Advanced, which
  §4.1's table did not list.
- **Reset application state came from the File menu itself**, not its Settings submenu (the table's
  "From"): it was a File item. The palette's command for it now says it lives in File ▸ Settings.
- **The Welcome window's controls are the Settings window's functions** (`theme_choice`,
  `watermark_checkbox`, `update_on_launch_checkbox`, `update_track_choice`, `language_combo`), so
  each is one control with one label. Its "More in File → Settings" line, a pointer while Settings
  was a submenu nothing could open, now opens the window.
- ⛔**The "Fd" mark had two saved switches**: View's (`watermark`) and the Welcome window's
  (`show_watermark`), and it showed only with both on, so after turning it off at first run the
  View menu's box stayed ticked and did nothing. One switch now: a session loads it as both, and
  saves it under both keys, so an older build reads it the same way.
- **A setting can live in a window.** `Section` gained the window's four groups and the Export
  window; `Section::host` says which surface Enter opens (`Host::Panel`, `Settings`, `Export`), and
  the palette shows "Settings ▸ Rendering" or "File ▸ Export image…" as the row's place. The
  update hover texts were two (the Welcome window's consent sentence, the submenu's "check by hand"):
  they are one, the two sentences together.

Checks: the unit tests follow a row from any source to the function that draws it (the panel's,
`settings_rows`, `draw_export_dialog`) and require it inside its section (a window group runs from
its heading to the next); the drift guard reads the Settings window too, so a row added there
without a setting fails it. Walk: `settings-window` expects the window wholly on screen with every
row in view; `palette-reveal-settings` ("series approx") expects the window opened and the row
ringed; `palette-reveal-export` ("glitch") the same in the Export window. Sabotaged: series
approximation's entry left on Files, and the export row not ringed (each unit test named its
setting); Enter not opening the window, and the window held to 120 points (each walk check failed,
the export step passed).

⛔Found by the walk on its first run: the window stopped at Release track, Check for updates on
launch and Reset below the fold, at 1280x800 with 660 points to spare. An egui window keeps the size
it had, and a scroll area takes only the height it is given, so the window never grew past where it
started. `min_scrolled_height` with the same limit as `max_height` makes the scroll area ask for its
content's height, up to the limit.

## 14. Built: stage B4 (2026-12-17, `feat/overlays`)

The Overlays section holds every overlay: the orbit overlay and its options, the minimap, Show
timestamp, and the live render panel's size (a drop-down: Off, Strip, Panel, Full, each with its menu
hover text) with its opacity under it, grayed while the panel is off. The View menu keeps its
switches (Show timestamp, the panel's sizes) and loses the opacity slider, the one slider left in a
menu. Overlays opens at start when any overlay is on (B7's rule, now with the timestamp and the
panel). No new messages: the rows use the View menu's.

In the palette, the opacity is a setting under the live render panel's row (`Setting::under`, as
the Auto-zoom group's rows are under their heading): its place reads Controls ▸ Overlays ▸ Live
render panel, and "live render panel opacity" finds it. The panel's other overlay rows were already
found through their menu commands (Orbit overlay, Minimap, Show timestamp, Live render panel), which
switch them.

Not done here, as §4.4 has it: drawing the menus' switches and the panel's rows from one table entry
is stage A3 (⚑ §9.9).

## 15. Built: stage B5 (2026-12-17, `feat/animation-speeds`)

Rotate light, Animate glow and Animate the phase each have a Speed row right under their switch,
grayed while it is off, on the same slider as the palette's (0.01 to 2 a second, logarithmic; a
double-click puts back 0.15). The Coloring section's Speed now sets the palette animation alone and
is grayed while Animate is Off; before, it stayed open while any of the four ran.

The session's new keys are `light_spin_speed`, `glow_flow_speed` and `trap_phase_speed`. Each is
optional: a session without it reads the stored `palette_anim_speed`
(`SessionState::anim_speed`), so an old session animates as before. `session_sanitize` holds each
one, when present, to the slider's range.

In the palette:

- The light's and the glow's Speed are settings under their switch's row (`Setting::under`), so
  their place reads Controls ▸ Effects ▸ Rotate light (or Animate glow), and "light speed" finds the
  first.
- The palette's own Speed moved under Animate for the same reason: four rows now say only "Speed".
- The phase's Speed is with the trap's other rows (PANEL_NOT_LISTED, through Trap shape), as Animate
  the phase is.

The group test now reads a heading that is itself a row as holding only the rows drawn right after
it. A new test requires a label that several settings share to come with a group each. It found
three such pairs from stage A2: edge shading's and the equipotential lines' Width, Strength and
Color, which the palette listed as identical rows ("Width, Controls ▸ Effects" twice). Edge shading's
five rows are now under Edge shading, and Rays with the four rows below it (they serve the lines and
the rays both) under Equipotential lines, where the panel draws them.

Six new messages in all 15 languages: for each new Speed row a label (the language's own word for
the palette's Speed) and a hover. The three switches' hovers dropped "uses the Speed slider".

## 16. Built: stage B10 (2026-12-18, `feat/animating-pause`)

`animating.rs`: the seven animations of §4.10, each "on" as its own clock reads it (its switch, its
speed above 0, and for a trap's phase a trap that has one drawn); Pause all's state (`Held`); the
status bar's item and its list.

- **The item** is last in the status bar: "Animating", or "Paused" when everything on is held. Its
  slot is always there, at the width of the wider word in this language, the word and its separator
  drawn transparent and deaf while nothing is on: an item that came and went would change where the
  bar wraps, and a bar that changes height resizes the picture (the limit slot's rule, `menus.rs`).
- **The list** shows each one on, with its switch ("paused" beside it while held), then Pause all or
  Resume. One switched off there stays listed until the list closes, so it can be switched on again;
  the palette's animation comes back as the kind it was.
- **What Pause all holds** is what is on at that moment. One switched off while held lets go, and
  something started after the pause runs: a Play button pressed during a pause must not look dead.
  The item reads Paused only when everything on is held.
- **While held** a clock neither moves nor asks for a frame (`on_a_clock` leaves it out); a trap's
  phase counts as still, so the picture settles in full. A Life universe stops at the generation on
  screen.
- **Resume** starts each clock that measures the time since its last step again from now: the
  masses' tick, Life's playback, the trap phase's step. ⚠The phase's first frame after Resume only
  starts its clock. A step of 0 there spent the finished picture the next step waits for, and a phase
  that does not change draws no new picture, so it stood still until `TRAP_PHASE_WAIT_MAX` (4 s). The
  walk's `animating-resume` step found it.
- **P** toggles it (not while typing), as does the palette's command, `status.pause-animations`,
  named by what it does now. Help ▸ Shortcuts lists P.

Walk steps: `animating-pause` (five animations, P: every clock the same for the rest of the step,
nothing on a clock, the item Paused, the list open for the screenshot), `animating-resume`,
`animating-masses` and `animating-life` (held 30 frames without moving, then each runs on). 19 new
messages in all 15 languages.

## 17. Built: stage B11 (2026-12-18, `feat/extras-off`)

`extras.rs`: the extras' switches as one value (`Extras`, twenty of them), what a click does
(`extras_item`, `press_extras`, pure and unit-tested) and the app's reading and setting of them.

- **The item** sits under Reset coloring settings in the Color menu: Turn off extras, grayed with the
  reason when no extra is on; after a click it reads Turn extras back on. The palette's command
  (`color.extras`) is named and described by what it does now, as the menu item is.
- **What counts as on** is every switch, one under a parent that is off included (Rotate light with
  the relief light off): turned off with the rest, the parent switched on later brings no animation
  back with it. The masses' switches count only with masses, Life's only in a Life view, as the
  Animating item has them.
- **The undo** is the extras as they were and the fractal they were on. It holds while every switch is
  as Turn off extras left it, on that fractal (checked once a frame, `forget_extras_undo`), and
  `load_view_metadata` drops it at once: a bookmark, a file, the gallery or a share link brings its own
  extras, which a later Turn extras back on would have laid the old ones over. A jump to a famous
  location moves the view only and keeps it.
- **The masses' motion and Life** are switched as their Play buttons do (`play_masses`,
  `life_toggle_play`), so their clocks start cleanly.

Walk steps: `extras-plain` and `extras-on` (their pictures kept, and at least 8 luma levels apart),
`extras-off` (fourteen switches on, Turn off extras from the palette: every one off, 21 other values
unchanged, the picture within 1.5 levels of the plain one), `extras-back-on` (back on: every switch as
before, the picture within 1.5 of extras-on's), `extras-animations` (the seven animations, the
overlay, the masses' grid and trails: none on the frame after, all back after), `extras-life`,
`extras-dropped` (a view opened drops the undo at once; edge shading switched on and off again from
the palette drops it for good, so the last press finds nothing to do and the relief light and the
glow stay off) and `extras-palette` (the palette's entry reads Turn extras back on). 5 new messages
in all 15 languages.

- ⚠**The undo is dropped once a frame, not only judged where it is shown.** The menu and the palette
  ask `holds` each time, so a switch changed by hand hides the undo without the per-frame drop; but
  switched back, every switch was as Turn off extras left it again, and Turn extras back on came
  back. The walk's sabotage found that `extras-dropped` did not notice the drop removed, and the step
  now switches edge shading back off.
- ⚠**Found on the way: a row under its switch came before the switch in the palette.** "edge shading"
  listed Edge shading ▸ Width first: the rows grouped under their switch in B5 match by their alias
  (the heading and the label), and equal matches went to the shorter label, Width's five letters. Ties
  now go to the shorter text that matched (`rank`; unit test
  `a_switch_comes_before_the_rows_under_it`).
- The walk's steps set their own view (a fixed scale, not Home): Home sizes the view to the canvas
  as the step starts, and after a Life view, whose top bar is two rows at 1280 px, the pictures came
  out 3% apart in scale.

## 18. Built: stage B8 (2026-12-18, `feat/masses-one-open`)

`ui/mass_pick.rs`: the selection (`Pick`, the app's `masses_selected`, not saved), its rules (pure,
unit-tested: a removal folds the one removed and moves a later one up; a selection past the list
names none; a header click opens or folds), the header's fold arrow and name, and its folded line.

- **Each mass and each mirror or lens** draws one header row: egui's own fold arrow (a painted
  triangle: the Lucide subset has none), its name, its Pinned box or its sides, its delete button,
  and while folded its line: where it starts and its pull (and swirl), or its two points (a
  parabolic mirror's vertex and focus). The line is never wrapped, so one that does not fit beside
  the buttons goes whole to the next line; wrapped, it ran on under the name (the walk's "text fits"
  saw it).
- **The selected one** draws its rows as before; Motion, trails, falloff, momentum, the grid and the
  mirrors' softness keep theirs. A new mass or mirror is selected, to be set; removing the selected
  one folds all.
- **A click on a marker** (a press with no drag, `marker_click` / `pick_marker_click`) selects it, opens
  the right panel and the section through the palette's reveal (scrolled to its header, ringed), and
  the pane's own click steps aside: click-to-zoom in either view, and the dual view's Julia point on
  the left pane. A drag still drags.
- Help's masses and mirrors paragraphs say a click shows the settings.
- **Delete removes the selected one** (the user, 2026-12-25; `delete_selected`), as its row's button does.
  Its marker is in the accent color with a white edge while it is selected (the color alone was lost on
  Ember), and only one that can be seen is removed
  (`selection_shown`: its rows open, or its marker on a pane): nothing brings it back, and the selection
  outlives the panel and a pan. Walk steps `masses-delete-mirror`, `masses-delete-unseen` and
  `masses-delete-mass`.

Walk steps: `masses-folded` (three masses, two mirrors, none open: headers alone), `masses-pick-marker`
(click-to-zoom on, the section closed: the click opens the mass's rows and the view stays),
`masses-pick-header` (a mirror's name clicked: it opens, the mass folds), `masses-fold-header` (the open
one's name clicked: none open); `element-panel` now shows its parabolic mirror open. 5 new messages
and 2 Help sentences in all 15 languages.

## 19. Built: stage B9 (2026-12-18, `feat/one-definition`)

§4.9's table, item by item, as the code stood:

| Setting                    | Found                                                | Done                                                                       |
| -------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------- |
| Orbit overlay              | Tools menu and Overlays, a hover text each           | `orbit_overlay_checkbox`, called by both; the panel's text kept            |
| Auto-zoom priority, target | Navigate ▸ Auto-zoom alone (stage B2)                | nothing left                                                               |
| Minimap                    | View menu and Overlays, a hover text each            | `minimap_checkbox`, called by both; the menu's text kept                   |
| Glitch correction          | the Export window alone (stage B1)                   | nothing left                                                               |
| Update track               | Welcome and Settings, one `update_track_choice` (B1) | nothing left                                                               |
| Fit range, scale, equalize | Color menu and Coloring                              | out of the Color menu (`scale_menu` gone); the menu's last line names them |

- The orbit overlay's one hover text is the panel's ("Draw the iteration path of the point under the
  cursor."): the menu's added where its animation options are, which the Overlays section shows
  under it. Kept under the menu's id, which the palette uses; `panel-orbits-hover` and
  `panel-minimap-hover` left all 15 catalogs.
- Unit test `a_switch_in_a_menu_and_the_panel_is_one_definition`: each shared label drawn in one
  place, both callers present, and the three rows not in the Color menu (sabotage: a second minimap
  checkbox, and fit range back in the menu, each caught).
- The walk opens no menu, so the Color, View and Tools menus were not seen after the change (stage
  A3's `menu-*` steps open them since).

## 20. Built: stage A3 (2026-12-18, `feat/menus-from-table`)

The table §3.8 describes is the palette's `Cmd`: its name, hover text, keys, home, state, reason and
`run_cmd`. A3 has the menus and the toolbar draw their commands from it, so §2's "one definition" holds
by construction, not by care.

- **`menu_cmd`** draws a command's menu item: its icon (`Cmd::menu_icon`), its name as the palette
  shows it now (Stop auto-zoom; "(connected)", "(rendering)", "(running)" on the render client's, the
  zoom video's, the tour render's and the farm's, now in `cmd_entry` for the palette too), its keys,
  its hover text, grayed with `cmd_unavailable`'s reason (or left out: Save Life pattern, Save and
  Export SVG of an L-system, Last benchmark), a checkbox when it is a switch (but Auto-zoom, a
  start/stop button as before). A click is `run_cmd`; a command closes the menu, a switch leaves it
  open.
- **`tool_cmd`** draws a toolbar button: its icon (`Cmd::tool_icon`), lit while a switch is on,
  grayed with the reason, and the toolbar's own hover text (`tool_hint`: the toolbar's messages,
  dynamic ones included, now in the table's module).
- **Drawn by hand**: the lists and pickers (methods, palettes, families, the Show group, famous places,
  exact points, the bookmarks, the live render panel's sizes), Help's Find a command (it opens the
  palette), the toolbar's Julia and dual toggles (Show entries), ▶ (it replays the last tour; Play
  tour… picks one), the tour speed and the language menu. The Fractal menu's and the fractal picker's
  Custom formula… stays a pick among the families, with the table's name and hover text.
- **Visible changes**: Open view or location… has the hover text the palette always gave it; a grayed
  command says why on hover; icons sit two spaces from their names in every menu; Undo and Redo's
  keys read "Ctrl+Z / Backspace" and "Ctrl+Y / Shift+Backspace" in the palette too.
- **Tests**: `every_menu_and_toolbar_command_is_drawn_from_the_table` (every command of a menu or the
  toolbar named in `menus.rs`, none also drawn by hand under its own label; `DRAWN_BY_HAND` holds the
  live render panel and the language menu with why; sabotage: a hand-drawn Benchmark and a dropped Go
  to location, each caught); the A1 drift guard's floor lowered to what is left drawn by hand.
- **Walk**: `menu-file` to `menu-help` open each menu by a click on its title (`PanelSpot::MenuTitle`,
  the bar recording its titles and the menu it drew); `menu-switch` clicks View ▸ Minimap overview (on,
  menu still open) and `menu-command` Help ▸ Diagnostics… (its window, menu closed), each
  sabotage-checked. A walk step now closes any menu the step before left open (`BarState`).

## 21. Built: the Life and L-system top bar (2026-12-18, `fix/life-top-bar`)

§10's one row at 1280 px held for the escape-time families only: a Life universe's group (run, step,
back to the start, draw) is about 46 px wider than Julia and the dual toggle, an L-system's (−, order,
+, auto, edit) about 117 px, and the Mandelbrot bar had about 31 px to spare. The language icon wrapped
onto a second row in Life; in an L-system the tour's ▶, full screen and the language menu did.

- **`Cmd::off_toolbar_for`**: the toolbar leaves out a command that does nothing in a family, or
  nothing a button beside it does not. For a Life universe and an L-system: **Auto-zoom**, which has
  no fractal edge to dive into (its probe is an escape-time render; on a Life universe the dive left
  the glider gun at (18, 4.5) for (−0.10, 0.95), a point of the Mandelbrot set's edge, at about 1.7
  million pixels a cell: the screen one cell's color), and **Reset view**, which is Zoom home there
  (`zoom_home` calls `reset_view` for both). `tool_cmd` returns nothing for these.
- **Auto-zoom unavailable there**: `cmd_unavailable` gives `menu-autopilot-none` ("Life has no
  fractal edge for auto-zoom to dive into."), so Tools ▸ Auto-zoom and its palette entry are grayed
  with it; `toggle_autopilot` refuses to start and shows it as a toast (the A key lands there);
  `autopilot_step` stops a dive when the family changes to one of these. The panel's Auto-zoom group
  is drawn for the escape-time families only, and its four rows in §3.6's table say `Shown::EscapeTime`.
- **The room for an L-system**: the fractal picker fits its name in these two views (an escape-time
  family's keeps egui's width, so its toolbar stays put from formula to formula), and the L-system's
  −, order and + sit 2 px apart, one stepper (the gap is set on the bar's own `Ui` and put back, not a
  nested one, which would be clipped instead of wrapping).
- **Measured** (the walk's 1280x800, English): Life's bar has room for the language menu's name again;
  an L-system's has about 5 px to spare (its order is padded to three digits, so the width holds to
  order 999). Another language's longer words may still wrap either, as they may an escape-time
  family's: unchecked.
- **Tests**: `a_life_or_lsystem_bar_leaves_out_only_auto_zoom_and_reset_view` (every family: an
  escape-time one's bar keeps every toolbar command, Life's and an L-system's leave out exactly those
  two). Walk: `top-bar-one-row` now on `life-draw`, `life-auto-zoom`, `animating-life`, `lsystem` and
  `lsystem-draw-on` too; the new `life-auto-zoom` presses A on the gun and expects no dive, the view
  where it was framed, and the reason both as A's toast (which shows the key arrived) and as auto-zoom's
  entry; it starts a dive on the Mandelbrot set first, which must stop when the view turns to Life.
  Sabotage (`archive/2026-12-21/local/ui-review-2026-12-17/sabotage_lifebar.py`), each caught: the two buttons kept (the
  unit test; `top-bar-one-row` on both L-system steps, the bar 43 px tall), A starting a dive (the toast
  read "Autopilot on"), a dive carrying on into Life (the view moved; A then stopped it: "Autopilot
  off") and the entry not grayed (no reason). ⚠With the two buttons kept, Life's steps still had one
  row: the narrower picker alone frees about 48 px there. Leaving the buttons out gives Life room for
  the language menu's name; an L-system needs it to fit at all.

## 22. Built: the top bar's gaps fit one row in every language (2026-12-18, `fix/top-bar-fit`)

§21 left other languages unchecked. Checked at the walk's 1280x800 in all fifteen (the `home`,
`life-draw` and `lsystem` steps with `--language`): the escape-time bar and the L-system's wrapped in
ten (de, es, fr, id, it, pl, pt-BR, ru, tr, uk), from the language icon alone (German) to full screen
and the language menu, and in an L-system the tour's ▶ too. Life's fitted in all fifteen; ja, ko and
both Chinese fitted everywhere. It predated §21: §10's icon-only language menu was checked in English
only.

The user chose to tighten the bar's gaps only as far as one row needs (2026-12-18), over dropping
the wordmark to its "Fd" mark when tight, an overflow menu, or two rows.

- **`TopBarFit`** (`ui/menus.rs`): as the row is drawn, each item's own width is tallied (the
  wordmark with its lead-in, the menu titles, search, the picker, Julia and the dual toggle or the
  Life or L-system group, the command buttons, bookmarks, ▶, the tour's speed while one plays, full
  screen, the language menu) with the separators counted apart. None of it depends on the gaps, so
  the next frame's choice depends only on the room and the bar's contents: a bar measured at the
  gaps it then chose would measure narrower, choose wider gaps and wrap again. Where the choice
  changes (the language or the bar's contents did), the next frame is asked for straight away.
- **`TopBarFit::choose`**: egui's own 8-point gaps and 6-point separators where the row fits with
  them (half a point in hand), so English at 1280 px is drawn as before; else one point off every gap
  and separator at a time, about 44 points a step on the escape-time bar, at most four steps (gaps of
  4, separators of 2), never below half the gap; and egui's own again where not even that fits,
  since the row wraps either way. Separators are `Separator::default().spacing(sep)` (egui's default
  is 6). Menus and drop-down lists open in an `Area` styled from the context, so the bar's narrower
  gaps do not reach their contents.
- **The language menu counts at its icon's width**, whether or not its name shows: it shows the name
  only in the room the row has left, so that choice cannot feed back into the gaps. The L-system's
  stepper keeps its own 2-point gaps, tallied as fixed room.
- **Measured** (`archive/2026-12-21/local/ui-review-2026-12-17/langfit1/`): one row on every step in all fifteen. Gaps
  chosen: 8 in en, ja, ko, zh-Hans and zh-Hant everywhere, and on every Life step; on the escape-time
  bar 7 (de, es, id, it, pl, pt-BR, ru, tr) or 6 (fr, uk); on an L-system's 7 (pl), 6 (de, es, fr, id,
  it, pt-BR, ru, tr) or 5 (uk). No language needed the tightest step. The tally and the row as drawn
  agreed to a tenth of a point on every step.
- **Tests**: `the_top_bar_tightens_its_gaps_only_as_far_as_one_row_needs` (a bar shaped like the
  English home bar: egui's own at 1280 px, one step past the half point in hand, three for 115 points
  over, the tightest for 176, egui's own past that) and `the_top_bar_never_tightens_below_half_its_gap`.
  Walk: the new `top-bar-tally` beside `top-bar-one-row` on the same steps: the row's width from the
  tally at the gaps drawn is its width on screen to a point, and the language menu, where it shows its
  icon alone, is the width the tally counts it at. Sabotage
  (`archive/2026-12-21/local/ui-review-2026-12-17/sabotage_topfit.py`), each caught: `choose` never tightening (both unit
  tests; French `home` and both L-system steps on two rows again); ▶ left out of the tally
  (`top-bar-tally` on every English step, 29 points apart: the button and a gap); the language menu
  tallied at its drawn width (`top-bar-tally` on `life-draw`, where its name shows). The L-system
  stepper's − tallied as an item ran in the same build: its steps failed by 48 points, the language
  menu's 44 and the stepper's 4 (the overcount had narrowed the gaps to 6, which left the menu room
  for its name); the stepper's 4 alone is past the check's one point, but was not run alone.

## 23. Fixed: what 0.4.0-beta.5's language walks found (2026-12-19, `fix/beta5-walk-findings`)

The full walk in the fourteen other languages on the release build (8586), and PLUTO's batteries on
its RTX 3070 and RX 6800 XT, found two faults in the palette, one in the status bar and three in the
walk. The user chose to fix them before the release (2026-12-19).

- **The English name followed the first name, not the state.** The walk types English words. A
  command's English name was always its first one, so where the name shown changes with the state
  (Turn extras back on, Resume animations, Stop auto-zoom) "extras back" found nothing in any language
  but English, and "turn off extras" found the item that turns them back on. `cmd_entry` now takes the
  name's message once and gives both the name and its English from it. The steps `extras-back-on`,
  `extras-animations`, `extras-life` and `extras-dropped` failed in all fourteen.
- **A tie found in English went by the translated name's length.** §17 fixed this for an alias; the
  English name had the same fault: in German "edge shading" put Breite and Farbe (Width, Color) before
  Randschattierung, the switch they are under. `rank`'s matched length is now the English text's when
  the English scored best.
- **The status bar was 1290 px wide in 1280** in Korean on an L-system. The Animating item's separator
  sat in a `ui.scope`: a child area, whose first widget is never wrapped, so where the readouts left
  under its width on the row it went past the window's edge (unseen: it is transparent while nothing
  animates). It is drawn in the bar itself now and wraps as the bar's other separators do. The layout
  check's message now gives the rect.
- **`palette-find`** wanted Find minibrot first for "minibrot" in every language. Where the language
  in use names it without the word (ja, ko, ru, uk, zh-Hans, zh-Hant) only its English name matches,
  ranked a little lower by design, and the places named in English everywhere ("Seahorse minibrot")
  come first. The check now wants it first where its name has the word, among the first three
  otherwise.
- **The timed steps' windows ran from the step's start** (`animating-*`, `extras-animations`,
  `extras-life`), while their keys went in one batch a frame inside them: 48 batches in 2 s wants 24
  frames a second, and PLUTO's cards drew these views slower (the RX 6800 XT never fed the resume; the
  RTX 3070 fed it too late for the clocks to move). The windows now start once the last batch is fed
  (`timed_after_keys`; the feeding has 25 s).
- **The share's zip had no `languages/`**, so on PLUTO `palette-language` and `palette-english` ran in
  English. `publish-share.ps1` packs them as `release.yml` does.

Tests: `a_switch_comes_before_the_rows_under_it_when_found_in_english`; sabotaged (the English branch
of the matched length off) it fails, Farbe first. The state names: the same steps failed in all
fourteen languages on build 8586 with every key fed, and pass in German, Korean and English now. Walks
of the fix's build: `lsystem` in Korean 2/2, the `extras-`, `animating-` and `palette-` steps in
German, Korean and English (all but `inside-palette-browser`, which needs `inside-solid` before it).
The timing fix's test is PLUTO's batteries on the rebuilt release: the RTX 3080 never fell behind.
