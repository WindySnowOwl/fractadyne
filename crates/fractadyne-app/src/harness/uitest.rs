//! `--uitest` — a scripted walk through the UI and the live-render path that captures a screenshot
//! per screen, checks each frame, and writes a review bundle (screenshots + `log.txt` +
//! `report.md`/`report.json`).
//!
//! It runs INSIDE the real eframe loop (so it validates the actual composited UI and the on-screen
//! live GPU render, not an offscreen approximation), driven one step per frame by a small state
//! machine in [`FractadyneApp::uitest_frame`], called from `update()`. Capture uses egui's
//! `ViewportCommand::Screenshot` round-trip — the reply arrives a frame later as
//! `Event::Screenshot`. Headless boxes run it under `xvfb-run` (a window/surface is still needed).
//!
//! The bundle is for HUMAN review — the screenshots are the real validation. The per-step verdicts
//! (screenshot captured, frame not blank, live RenderMode matches the depth, a real iterate ran)
//! are supporting evidence, flagged PASS/WARN/FAIL so a reviewer knows where to look first.

use std::path::PathBuf;
use std::time::Instant;

use crate::{FractadyneApp, RenderMode};

/// Which screen a step forces on. Each is opened in isolation (all other dialogs closed first) so
/// the screenshot shows exactly one thing.
#[derive(Clone, Copy, Debug)]
// `SnapshotScreen` is the screen-snapshot feature's own name, not a repeat of the enum's.
#[allow(clippy::enum_variant_names)]
enum Screen {
    Home,          // the plain view — menu bar, status bar, central fractal, no dialog
    RightPanel,    // the controls panel open over the view
    /// The Settings window (File ▸ Settings…, design/command-palette.md §4.1), with its Rendering
    /// group's Second graphics card. ⚠Seeded: a two-card machine with the other card in use — the
    /// walk opens no second device, and a one-card machine would photograph an empty list.
    Settings,
    Minimap,       // the minimap overview on
    /// The live-render front panel (design/blinkenlights.md, key `B`) at each size, over a deep
    /// view so its instruments have a reference, a walk and a settle to show.
    LivePanelStrip,
    LivePanel,
    LivePanelFull,
    /// The panel with a help card held open (the tiles instrument's, the longest card).
    LivePanelHelp,
    /// The full panel after the interface changes to a language of another script under it
    /// (Japanese; English when the walk is in Japanese): the new fonts rebuild egui's font atlas,
    /// and the panel's kept static layer must be redrawn against it (a user's Japanese panel
    /// showed garbage glyphs). The next step switches back.
    LivePanelLanguage,
    Help,
    /// Help opened AT the coordinate-expression reference — the section the Go-to dialog's `?`
    /// jumps to, and the one page whose tables are rendered from core data rather than prose.
    HelpExpressions,
    /// Help opened at the fractals page, scrolled to its end: the masses.
    HelpMasses,
    /// Help opened at the credits, scrolled to their end (the newest ones).
    HelpAcknowledgments,
    /// The command palette (design/command-palette.md §6), through egui's own key and text input:
    /// Ctrl+P opens it with the recent entries first; a word finds its command; Enter runs one; an
    /// entry that cannot run says why and Enter does nothing; a German word finds the German name,
    /// and an English word the same entry while the interface is German.
    PaletteOpen,
    PaletteFind,
    PaletteRun,
    PaletteUnavailable,
    PaletteLanguage,
    PaletteEnglish,
    /// Stage A2 (design/command-palette.md §3.6, §4.7): a setting in a closed section shown where it
    /// lives; a setting the coloring method hides showing the Method row instead; Ctrl+Enter
    /// switching a setting with the palette left open; a section kept closed in the session staying
    /// closed when the panel first draws.
    PaletteReveal,
    PaletteRevealInstead,
    PaletteFlip,
    PanelSectionsKept,
    /// Stage B2 (design/command-palette.md §4.2): a dive limit found from the palette shown in
    /// Navigate's Auto-zoom group, Navigate closed before.
    PaletteRevealAutozoom,
    /// Stage B1 (design/command-palette.md §4.1): a setting of the Settings window, and the Export
    /// window's glitch correction, found from the palette: Enter opens the window and rings the row.
    PaletteRevealSettings,
    PaletteRevealExport,
    /// Stage B4 (design/command-palette.md §4.4): the live render panel's opacity, a View menu
    /// slider before, found from the palette in the Overlays section, Overlays closed before.
    PaletteRevealOverlay,
    /// Stage B5 (design/command-palette.md §4.5): the glow's own Speed, found from the palette by
    /// its switch's name and its own ("glow speed"), Effects closed before.
    PaletteRevealSpeed,
    /// Stage B5: the relief light, the glow's bands and the palette animating at once, each at its
    /// own speed (4 : 2 : 1), the Effects section open on their Speed rows.
    AnimationSpeeds,
    /// Stage B10 (design/command-palette.md §4.10): five animations on (the palette, the light, the
    /// glow, a trap's phase, the orbit's dot), then P, the status bar's list open: every clock held
    /// for the rest of the step and none asking for a frame.
    AnimatingPause,
    /// The same five, P, a hold, P again: each runs on from where it was held.
    AnimatingResume,
    /// The masses playing, then held and let go the same way.
    AnimatingMasses,
    /// A Life universe running, held and let go.
    AnimatingLife,
    /// Stage B11 (design/command-palette.md §4.11): the home view with every extra off, its picture
    /// kept for the steps after.
    ExtrasPlain,
    /// The same view with the layers and the effects on: its picture kept too, and different.
    ExtrasOn,
    /// Those and an overlay and two animations on, then Color ▸ Turn off extras from the palette:
    /// every switch off, every other value kept, the picture the plain one.
    ExtrasOff,
    /// The layers and the effects, Turn off extras, Turn extras back on: every switch as it was, the
    /// picture the one with them on.
    ExtrasBackOn,
    /// All seven animations, the orbit overlay and the masses' grid and trails: off, then back on.
    ExtrasAnimations,
    /// A Life universe running: stopped, then running again.
    ExtrasLife,
    /// A view opened after Turn off extras drops the undo at once; so does a switch changed by hand
    /// (edge shading, from the palette), for good: switched off again, nothing comes back.
    ExtrasDropped,
    /// After Turn off extras, the palette open on "extras": its entry reads Turn extras back on.
    ExtrasPalette,
    /// Stage A3 (design/command-palette.md §3.8): a menu of the menu bar (File 0 to Help 6) opened by
    /// a click on its title, its items drawn from the command palette's table, on the home view.
    Menu(usize),
    /// View ▸ Minimap overview clicked: the switch turns the minimap on, and the menu stays open.
    MenuSwitch,
    /// Help ▸ Diagnostics… clicked: its window opens, and the menu closes.
    MenuCommand,
    Welcome,
    /// The offer to turn off the second graphics device after a session it was in use for ended
    /// unexpectedly (seeded: the walk ends no session).
    SecondDevicePrompt,
    /// The notice that the previous session's iteration setting was set aside after it did not end
    /// cleanly (W7; seeded: the walk ends no session).
    IterationQuarantine,
    Bookmarks,
    BenchConfig,
    BenchResults,  // seeded with a synthetic report so the populated layout renders
    Gallery,
    Goto,
    /// The Go-to dialog after a FAILED Go: every field wrong in a different way (a typographic
    /// minus and a decimal comma in Re, an imaginary suffix in Im, a word in Zoom), so the
    /// screenshot shows the per-field verdict with positions — the thing the old "Invalid input"
    /// line could not, and the thing a passing test cannot show is legible.
    GotoError,
    /// The first-press Snapshot choice: screen capture or full render, with the remember box.
    SnapshotChoice,
    /// The accelerated build's "MPFR libraries not found" notice: names the folder to copy the DLLs
    /// into, one URL per line, and a "don't show again" box. Forced here so its layout is reviewable
    /// (the standard build never hits it).
    BackendNotice,
    /// The screen-capture snapshot itself, END TO END: request → screenshot reply → cropped PNG on
    /// disk → the "Saved screen snapshot" toast in this step's capture. Writes into a scratch
    /// folder under the OS temp dir (`last_dir` is redirected there first), never into Pictures.
    SnapshotScreen,
    MisiurewiczExplorer,
    /// Drive the explorer's REAL jump path: select the antenna tip, solve it to 1e6×, land.
    /// The capture waits for the landing; the check pins where the viewport ended up.
    MisiurewiczJump,
    Share,
    Report,
    Diagnostics,
    Export,
    /// The export dialog with JPG chosen: its Quality slider and the note that it is lossy.
    ExportJpg,
    /// ...with AVIF: its Quality slider and note.
    ExportAvif,
    /// ...and with GIF: its Colors slider, Dither box and note.
    ExportGif,
    ScriptExport,
    TourRender,
    /// Tools ▸ Render zoom video…, ⚠SEEDED with a deep view and a render in progress, so the walk
    /// photographs the summary and the progress bar (it starts no render).
    ZoomVideo,
    /// The same dialog SEEDED with a video no card can hold (7680x4320 at 3x, ~50 GB), so the walk
    /// photographs the refusal and the disabled Render.
    ZoomVideoRefused,
    /// The same dialog with its "How it works, and when to use Render tour instead" section open
    /// (seeded), so the walk checks the explanation fits the window.
    ZoomVideoAbout,
    /// The same dialog refusing a coloring with the band texture and the inside colored by the
    /// orbit trap, by name (seeded from the dialog's own rule; the coloring is put back at once).
    ZoomVideoStats,
    /// The same dialog refusing the inside colored by the period, shaded by the trap (seeded the
    /// same way): the cycle is what it names, not the trap's statistic.
    ZoomVideoPeriod,
    ZoomVideoAngle,
    /// File ▸ Render client… and Tools ▸ Render on farm…, ⚠SEEDED with a sample status (a client
    /// mid-job; a job with machines of two GPU classes and one removed): no farm is started in the
    /// walk, and the empty windows would photograph forms around no data.
    FarmClient,
    /// The Render client of a two-card machine running one session per card (seeded).
    FarmClientGpus,
    /// The Render client before connecting, after Find answered (seeded: two controllers).
    FarmClientFind,
    FarmController,
    /// Tools ▸ Render on farm… with a zoom video as its job (seeded): strips mid-render on two
    /// machines, then the video being assembled here.
    FarmControllerZoom,
    FarmControllerZoomAssembling,
    ResetConfirm,
    /// File ▸ Open view or location on a `.txt` that parses as BOTH formats: the "which program
    /// saved this location?" prompt (seeded through the real reader: UTF-16 with CRLF endings).
    TxtChoice,
    /// The same on one that parses as NEITHER: "not a location Fractadyne can read", with what was
    /// inferred (seeded: Windows-1252, converted twice to CR + CRLF, a `.kfr` missing its Zoom).
    TxtUnreadable,
    /// File ▸ Settings ▸ Reference cache… — the on-disk orbit cache's controls. ⚠Seeded with
    /// one real entry first, so the usage bar, the rows and the Clear button all render
    /// populated: a screenshot of the empty state would photograph chrome around no data.
    OrbitCache,
    /// Languages ▸ More languages…: every installed language in its own name, with its English name,
    /// coverage and source. Run with `FRACTADYNE_LANG_DIR=i18n` to list the repository's files: the
    /// names of Japanese and Chinese draw from the bundled names fonts in any interface language.
    Languages,
    Notice,
    /// The speed check's notice, as it stands while its re-check stops the window (OpenGL).
    SpeedNotice,
    /// An export's notice, as it stands while the export renders on the UI thread (OpenGL).
    ExportNotice,
    PaletteEditor,
    /// The same editor in RING view. ⭐A palette is cycled, so the ring is the only place the
    /// SEAM is visible — and it is a whole second interaction geometry (hit-testing by arc
    /// rather than by x), so a screenshot of the bar says nothing about it.
    PaletteEditorRing,
    /// The color picker popup, which no walk can reach by clicking.
    ColorPicker,
    /// The Custom formula dialog with a formula APPLIED — the dialog, its parameter row and depth
    /// note, and the custom formula rendering behind it.
    Formula,
    /// The same dialog holding a formula with a syntax error: the positioned message, Apply off.
    FormulaError,
    /// The dialog's keypad on its functions tab (the `123` tab shows on the Formula screen).
    FormulaFunctions,
    /// Apply a formula no earlier step compiled, through the dialog's path: its pipelines compile
    /// off the render thread while the view keeps rendering, then the view switches. Checked: it
    /// switched to exactly that formula, and no frame of the step took anywhere near the ~0.8 s the
    /// compile costs on the render thread.
    FormulaApplyAsync,
    /// The formula field's parentheses: three depths, one inside a comment (dimmed, not counted), one
    /// unmatched (error color), and the pair at the cursor highlighted.
    FormulaParens,
    /// The formula field completing a name: `co` typed at the end, its list open.
    FormulaComplete,
    /// The textbook layout's type specimen: one formula per construct, in Fractadyne Math.
    TextbookSpecimen,
    /// A Life universe edited with the Draw tool through egui's own input: a drag draws a line of
    /// cells, a click on its first cell flips it back. Synthetic pointer events, fed into the app's
    /// own input (`raw_input_hook`) — nothing reaches the desktop. The toolbar's Life group, the
    /// grid lines and the outlined cell under the pointer are in the screenshot.
    LifeDraw,
    /// The A key on a Life universe (the gun, framed): auto-zoom has no fractal edge to dive into
    /// there, so A does not start it and says why, the view stays put, and the palette and the
    /// Tools menu gray it with that reason (the Life and L-system top bar, 2026-12-18). A dive
    /// started on the Mandelbrot set just before stops when the view turns to Life.
    LifeAutoZoom,
    /// An L-system (the dragon) with its panel open: the toolbar's L-system group, the walk drawn
    /// through the segment pass, the status bar's order and segment readouts.
    LSystem,
    /// A plant drawn on 45% of the way (the draw-on animation, paused there): the trunk and the
    /// branches the turtle reaches first, the rest not yet drawn.
    LSystemDrawOn,
    /// The Custom formula dialog in Textbook view: several statements aligned at `=`, a comment, a
    /// fraction, functions in their notation, and a line that does not read.
    FormulaTextbook,
    /// Textbook editing: an exponent just typed on a parenthesised denominator, its empty box
    /// holding the caret; `p1` before it typeset as 𝑝₁ again now the caret has left it.
    FormulaTextbookCaret,
    /// Textbook editing: a fraction selected (Shift+←), the selection behind it, and the name being
    /// typed (`pix`) shown as typed.
    FormulaTextbookSelect,
    /// Textbook editing: `co` typed after `t*`, the completion list open under the caret.
    FormulaTextbookComplete,
    /// A formula written with `ln` and `cot`: the syntax check names `log`, and a button offers to
    /// rewrite both.
    FormulaRespell,
    /// The formula library with the formula dialog in Textbook mode: its rows typeset, one that
    /// does not read as text.
    FormulaLibraryTypeset,
    /// The formula library's Collection tab: the formulas that come with the app, by category.
    FormulaCollection,
    /// A collection formula applied at its starting view (the Celtic Julia set): rendered on the
    /// GPU where the collection's CPU gate judged it.
    FormulaCollectionApplied,
    /// A Fractint classic with sections applied at its view (Magnet I: its own bailout test,
    /// escape or the fixed point 1), on the GPU's init and bailout slots.
    FormulaClassicApplied,
    /// The library after a `.frm` import: each entry's note of what the reading changed, and past
    /// the row cap, how many more the filter finds.
    FormulaLibraryFrm,
    /// The same list filtered.
    FormulaLibraryFiltered,
    /// The toolbar's family dropdown open, Burning Ship 4 showing: the power families one family to
    /// a row ("Burning Ship  3 4 5"), the showing family's label strong and its power selected.
    FractalDropdown,
    /// The right panel's palette dropdown open: every preset and saved gradient beside its swatch,
    /// as Color ▸ Palette shows them, scrolling past the popup's height.
    PaletteDropdown,
    /// Color ▸ Browse palettes…, Diwali chosen: every palette over the view as a thumbnail, the
    /// tag filters above, Diwali's tags below (a built-in palette's, so none to edit).
    PaletteBrowser,
    /// The browser filtered to warm palettes, with the saved gradient the editor steps left in the
    /// library chosen: its own tags removable, the field to add one, and the theme and purpose tags
    /// it lacks one click away.
    PaletteBrowserTags,
    /// The browser over the deep view the step before left (1e12×, perturbation): its thumbnails are
    /// THAT view recolored, so a deep view's structure shows in every palette.
    PaletteBrowserDeep,
    /// The same list opened with Holi chosen, a holiday palette below the list's first screenful:
    /// it opens scrolled to Holi, with the "Holidays" heading above the holiday palettes.
    PaletteDropdownHolidays,
    /// The same list opened with Amethyst chosen, the first of the collections after the holidays:
    /// it opens scrolled down to it, with the "Rocks and minerals" heading just above.
    PaletteDropdownCollections,
    /// The same list open on Mondrian with the pointer resting on Ice, through egui's own input
    /// (`UiPointer::OnPaletteRow`): the view shows Ice, the hover preview, while Mondrian stays the
    /// chosen palette.
    PalettePreview,
    /// The list closed without a choice (the step's reset closes it, as anything might): the view
    /// is Mondrian again.
    PalettePreviewRevert,
    /// "Edit gradient…" on Ember with an older custom gradient lying unseen (Ice, named "Old ice"):
    /// the editor opens on EMBER's stops, with an empty name.
    PaletteEditCurrent,
    /// The same opening, then the editor's Cancel (`cancel_gradient_edit`, the button's own
    /// function): Ember chosen again, the old custom gradient and its name back.
    PaletteEditCancel,
    /// The formula library window, seeded in memory: a parameterized formula SHOWING (its row
    /// marked), a two-statement one, one that does not read in this version (its reason in red), and
    /// a name long enough to need truncating.
    FormulaLibrary,
    /// Dual view on one formula, then the SAME dual view on another — checklist steps 45-46, and
    /// the field report behind them: switching formula while dual left the parameter pane showing
    /// the previous formula. The pair is the check; neither screen means anything alone.
    DualFormulaA,
    DualFormulaB,
    /// The dual view's second pane closes one frame after its pass ran, so that pass's reading can
    /// never arrive (a pane's readings are published only while it is drawn)...
    DualCloseMidPass,
    /// ...and opens again: its readings must come back.
    DualReopen,
    /// Field report 2026-08-30: panning FROM THE MINIMAP leaves rectangular blocks of stale
    /// image. The minimap moves the viewport with `pan_complex` and never marks the view as
    /// interacting, so `view_gen` — the only part of the settle key that stands for the center —
    /// does not move, and a completed tile grid keeps holding tiles drawn for the old view.
    ///
    /// Three steps, because the assertion is a comparison: settle a view, pan it the way the
    /// minimap does, then force an honest re-render of the SAME view. The last two must agree.
    MinimapBase,
    MinimapPan,
    MinimapPanVerify,
    /// The maintainer's dual view (2026-11-13): a pan drag over a DIRECT view that had settled in
    /// tiles was sized as a frame that re-samples the held texture (native resolution, the grid's
    /// unbounded budget) and then iterated, because the frame drops a caller's reprojection in
    /// direct mode: 2885×2060 passes of 1.0–1.8 s at 251,261 iterations, and the dead-man and the
    /// emergency retreats cut the view to 63×45. Two steps: settle a direct view in tiles (an
    /// orbit-statistics coloring, so no chunked walk takes the grid's place), then drag it with
    /// egui's own input and read the frame record: every drag frame that iterates was sized
    /// against a finite budget and fits its admission. Auto iterations capped at 20,000, so a build
    /// with the defect runs its unbounded drag passes (one sample a pixel) in a fraction of a
    /// second, not seconds.
    PanDragBase,
    PanDrag,
    /// "Fit to view", from the panel's own code, at a deep view in the point trap: it waits for the
    /// view, tries every length on its thread, and takes 32 (`selftest`'s `trap-fit-view` has the rest).
    TrapTailFit,
    /// A custom formula's slider, dragged with the pointer (`ui::formula_sliders`): two steps at home
    /// and two at the corpus's 3.9e12x view, where every value needs a reference of its own. The
    /// `Base` one shows the value it starts from, which the next drags the slider's track away
    /// from, its last move a long one, so that a reference is being built for an older value as
    /// the drag ends. The live picture must then be a fresh export's, whose reference is its own,
    /// and not the first value's; and no shader may have been compiled. In the deep pair the value
    /// shifts the picture, so one drawn from an older value's reference is out of place.
    FormulaSliderBase,
    FormulaSlider,
    FormulaSliderDeepBase,
    FormulaSliderDeep,
    /// Another value applied over a settled view, as the dialog's Apply does when only a value
    /// changed: the same module, and nothing moving, so only the keys that tell two pictures apart
    /// can have the new one drawn (a drag draws it anyway). Two formulas, as each of two keys can
    /// hide the other: one whose frame is a walk in chunks, which the app's key starts again, and
    /// one whose sections keep it in a single pass, which the GPU's key draws again.
    FormulaValue,
    FormulaValueSections,
    /// A tour (format 4) whose formula values glide, played live: at home, where no reference is
    /// needed, and in the corpus's 3.9e12x view, where each value needs its own.
    TourValuesHome,
    TourValuesDeep,
    /// A long drag of the slider, [`UITEST_LONG_DRAG`] frames of it, from a picture that is up: at
    /// home (the control) and in the deep view, counting the pictures drawn while it moves.
    FormulaSliderLong,
    FormulaSliderDeepLong,
    /// Stage 3, step 4 (local/deep-value-motion-2026-11-30/stage3-plan.md): the deep long drag with a slider
    /// that moves the whole view inside the main cardioid ([`UITEST_SLIDER_INSIDE`]): nothing escapes, so
    /// every pass does all its work. The view must not be held, and no pass may run long.
    FormulaSliderDeepInside,
    /// Stage 3, step 4: the deep long drag in a floatexp view ([`UITEST_SLIDER_FE`] at the corpus's 8.9e43x),
    /// where no card has a calibration: its value refreshes' passes stay at the start-up size, each timed.
    FormulaSliderDeepFe,
    /// Stage 3, step 4 case 7: the deep long drag ([`UITEST_SLIDER_DEEP`]) with the UI thread held on purpose
    /// ([`UiHold`]): [`UITEST_HOLD_FRAME_MS`] on every frame from the press on, as other work on the PC slows each
    /// frame (`Slow`), or [`UITEST_HOLD_MS`] on every [`UITEST_HOLD_EVERY`]th move and on the [`UITEST_HOLD_AFTER`]
    /// frames after the release, as a screen that stops updating holds them (`Held`). No pass may go on top of another.
    FormulaSliderDeepSlow,
    FormulaSliderDeepHeld,
    /// Stage 3, step 4 case 4: the deep long drag ([`UITEST_SLIDER_DEEP`]) in the dual view, the set's pane deep (stage 3
    /// draws its values) and the Julia pane at its home view. The walk's crops and exports take the set's pane
    /// (`uitest_view_rect_px`); each view's values must be its own.
    FormulaSliderDeepDual,
    /// A custom formula's slice, set through the panel's own function: flat (slope 0), which must
    /// draw what the formula draws; a tilted parameter; and a tilted start, which is drawn directly.
    /// The panel's Slice section is in the screenshots.
    FormulaSliceFlat,
    FormulaSliceParam,
    FormulaSliceStart,
    /// The Custom formula dialog's slider editor: two sliders, one with numbers of 1e-13, which must
    /// fit their fields, a line that does not read and a slider for a parameter the formula does not use.
    FormulaSliderEditor,
    /// A turned view in the window (design/view-rotation.md, R3), five steps on one shallow view:
    /// the live picture against an export of the view unturned (the CONTROL: how far the two
    /// differ anyway) and turned 30 degrees (no further off, and the wrong angle far more); a drag
    /// through egui's input carrying the plane point under the press to the release; a click-to-zoom
    /// landing on the point clicked; the minimap's frame drawn turned (for the eye).
    TurnedLiveBase,
    TurnedLive,
    TurnedDrag,
    TurnedClick,
    TurnedMinimap,
    /// The Navigate section's rotation dial (R4): a press on its left edge turns the view a quarter
    /// turn counterclockwise (the picture's top to the left); a double-click puts it back to 0.
    TurnedDial,
    TurnedDialReset,
    /// Ctrl+drag (R4) through egui's input, Ctrl held: from right of the view's center to above
    /// it, the view turns a quarter turn counterclockwise and its center stays where it was.
    TurnedCtrlDrag,
    /// The keys (R4): `[`, `[` and Shift+`]` turn the view 15 + 15 - 1 = 29 degrees.
    TurnedKeys,
    /// The masses' markers (design/masses.md §15): one mass on a shallow view, no pointer (the base,
    /// for the eye; first in the walk its mass is off the drag's start). ⛔Not for nothing: a walk's
    /// first step is set up before the window has its size. The drag step, first, placed its mass by
    /// a view 1280x720 px that was 976x735 at the press, missed the marker and panned the view
    /// (2026-12-11)...
    MassMarkerBase,
    /// ...then the same with the marker pressed and dragged through egui's input ([`MASS_DRAG`]). The
    /// mass ends under the release and the view stays where it was (direct arithmetic: the picture
    /// follows the drag)...
    MassMarkerDrag,
    /// ...the same on a view turned by [`MASS_TURN`]...
    MassMarkerDragTurned,
    /// ...and the same at [`MASS_DRAG_DEEP_MAG`], past direct arithmetic, where the marker follows the
    /// drag and the release puts the mass there.
    MassMarkerDragDeep,
    /// The masses in orbit (design/masses.md §18): the figure eight at time [`MASS_MOTION_T`], with its
    /// markers, their velocity arrows and trails, for the eye; the window's masses are the core's at
    /// that time, bit for bit...
    MassMotionEight,
    /// The same, its trails drawn like comets in the Ice palette and fading (design/masses.md §21): read
    /// from the screenshot, each trail is the palette's color over the picture at each point, and wider
    /// at the mass than toward the tail.
    MassTrailComet,
    /// ...then playing for two seconds at speed 1: the time moves on with the wall clock...
    MassMotionPlay,
    /// ...and at time 5, paused, mass 1's marker dragged through egui's input: the drag picks the mass
    /// up where it is (the time 0 again, the other masses where they were at 5 and every velocity what
    /// it was then) and puts it under the release, the view still.
    MassMotionDrag,
    /// The mirrors and lenses (design/optics.md step 6): one of each kind, two of them one-way, beside a
    /// mass on the home view, with the panel's section open at their rows, for the eye: each drawn on
    /// the view with its handles and its letter, a one-way one hatched on the side it lets through...
    ElementPanel,
    /// ...a line mirror dragged by its body through egui's input ([`MASS_DRAG`]): its middle under the
    /// release, the view still...
    ElementDrag,
    /// ...by its first end: that end under the release, the other where it was...
    ElementDragEnd,
    /// ...a lens by its focal point's handle: its focal length the release's distance from its middle
    /// along its axis (the handle moves on the axis alone)...
    ElementDragShape,
    /// ...and a line mirror by its body at [`MASS_DRAG_DEEP_MAG`], past direct arithmetic, where the
    /// marker follows the drag and the release puts the element there: the line through the release.
    ElementDragDeep,
    /// The distortion grid (design/masses.md §18 item 8; the user, 2026-12-12) round a pull, a push and
    /// a swirl standing, at strength 3, for the eye: it pinches in toward the pull, bulges away from
    /// the push and twists round the swirl.
    MassGrid,
    /// A playing tour held on the figure eight at [`MASS_MOTION_T`] with its markers and its distortion
    /// grid on (`mass_markers`, `mass_grid`; design/masses.md §19 items 4 and 5): in the screenshot a
    /// ring with a plus in it at each mass, none of the window's handles, and the grid's lines where
    /// they should be.
    MassTourMarkers,
    /// ...and the tour on the dual view, the set's pane turned by [`MASS_TURN`]: the markers in both
    /// panes, each where that pane has the masses.
    MassTourDual,
    /// The orbits a mass bends (design/masses.md §20), in the screenshot: a playing tour's, several as
    /// dots in a Julia view...
    MassTourOrbits,
    /// ...and the window's own overlay of the orbit under the pointer, a path. Each shows where the
    /// orbit with the mass goes, and nothing where it would go without.
    MassOrbitCursor,
    /// The same orbit under the pointer with a hard mirror across its first steps (design/optics.md step
    /// 7): its path bends where the mirror turned it, so it shows along the path through the corners
    /// and nothing along the straight lines between the same steps.
    ElementOrbitCursor,
    /// Stage B8 (design/command-palette.md §4.8): three masses and two mirrors, none selected: each
    /// shows its header row alone.
    MassesFolded,
    /// A click (no drag) on a mass's marker, click-to-zoom on, the section closed: the mass is
    /// selected, the section opens on its rows, and the view does not zoom.
    MassesPickMarker,
    /// The first mass open, a click on a mirror's name: the mirror opens, the mass folds.
    MassesPickHeader,
    /// The mirror open, a click on its name: it folds, and none is open.
    MassesFoldHeader,
    /// The autopilot's Misiurewicz dive holds the spiral still (R4b): a dive near `i`, captured
    /// twice ~15 s apart for the eye (the spiral's arms point the same way at both depths), the
    /// second checking that the view turned `arg λ` for every `log2|λ|` octaves dived, over more
    /// than one repeat.
    MisiDiveA,
    MisiDiveB,
    /// Coloring plan A4: turning on Stripe's "Tail only" over a settled view must re-iterate it.
    /// The tail changes what the iteration accumulates, but the GPU's `IterKey` did not carry it,
    /// so the view kept the statistics of the setting before the toggle: the toggled frame
    /// matched the tail-off frame pixel for pixel (2026-11-08, with a settle grid in force).
    ///
    /// Four steps, because an honest tail-on render needs the key to change: settle with the tail
    /// off, toggle it exactly as the checkbox does, move to another view, come back. The toggled
    /// frame must match the one that came back, and the first must differ from it.
    StripeTailOff,
    StripeTailToggle,
    StripeTailAway,
    StripeTailOn,
    /// Coloring plan B2: Smooth and Distance accumulate nothing, so a switch between them keeps
    /// the iteration and only recolors. The four steps of the stripe tail's check: settle with
    /// Smooth, switch to Distance exactly as the method box does, move away, come back. The
    /// switched frame must match the honest Distance render that came back (a recolor that missed
    /// a texel, or no recolor at all, would not), and the Smooth frame must differ from it.
    DistanceRecolorSmooth,
    DistanceRecolorSwitch,
    DistanceRecolorAway,
    DistanceRecolorOn,
    /// The settled Distance view switched to the fringe (coloring plan C9), as the method box does:
    /// a recolor from the main lane (no pass), and a picture unlike Distance's.
    FringeRecolors,
    /// Coloring plan B3: in floatexp a stripe frame carries the whole G-buffer, so a switch to the
    /// orbit trap only recolors, and the trap lane it finds must be for the trap shape set NOW.
    /// Settle Stripe at a floatexp view with the point trap, change the shape to the cross while
    /// Stripe is still shown (nothing on screen changes), switch to the trap, move away, come back,
    /// and set the point trap again. The switched frame must match the honest cross render that came
    /// back; Stripe must differ from it, and so must the honest point render (the CONTROL: a trap
    /// lane left for the old shape would look like it).
    TrapRecolorStripe,
    TrapRecolorShape,
    TrapRecolorSwitch,
    TrapRecolorAway,
    TrapRecolorOn,
    TrapRecolorPoint,
    /// Coloring plan A3: Burning Ship, which keeps no derivative, with Distance chosen and relief
    /// lighting and the glow on, the Effects section open. The panel grays out relief and glow
    /// (and Distance in the method list), and says under the Method box and at the top of Effects
    /// that they do nothing here. The view is one color, as the note says, and the step holds it to
    /// that.
    NoDerivative,
    /// Newton, which records no orbit statistics, with Stripe chosen: the panel grays out the
    /// statistics methods in the list and says under the Method box that this one colors the view
    /// one color, which the step holds the canvas to (the 2026-11-11 coloring matrix finding).
    NoStatistics,
    /// The palette browser in the dual view, the thumbnails showing both panes side by side, then
    /// only the Julia pane (`BrowserPanes`).
    PaletteBrowserDual,
    PaletteBrowserDualJulia,
    /// "Both, linked" with the grayed-out auto-zoom button's tooltip shown: why it is off there,
    /// and how to get it back.
    AutopilotDualTooltip,
    /// The panel's method list open on the home view (coloring plan B6): the headings.
    MethodList,
    /// The same on Burning Ship, which has no distance estimate: Distance grayed out.
    MethodListNoDerivative,
    /// The list open on the home view with Decomposition's tooltip shown: what it costs to switch
    /// from Smooth (the view is calculated again) and what it gives up.
    MethodTooltipRecalculates,
    /// The list open at the deep recolor view under Stripe with the orbit trap's tooltip shown: a
    /// switch there recolors.
    MethodTooltipRecolors,
    /// The `method-switch-cost` steps: the deep recolor view (floatexp) under Stripe, then the trap,
    /// Smooth and Distance; then a df32 view under Stripe and the trap. Each step records what the
    /// list claims a switch to each method would do and the last pass the GPU ran; the check holds
    /// each claim against whether the next step's switch ran a pass.
    MethodCostStripe,
    MethodCostTrap,
    MethodCostSmooth,
    MethodCostDistance,
    MethodCostDf32Stripe,
    MethodCostDf32Trap,
    /// A finished walk, another calculation, and back: the deep recolor view under Smooth, at more
    /// iterations than one dispatch may ever carry at this size, so a card that can walk it does
    /// whatever its budget has learned...
    WalkBackSmooth,
    /// ...then under Orbit trap, which no walk can calculate: the GPU frees the walk's state...
    WalkBackTrap,
    /// ...and under Smooth again, the walk's own signature. The picture must be the first one, and
    /// no pass may have resumed the state that is gone (black on 2026-11-29: the finished walk's
    /// empty tail ran on a blank state).
    WalkBackAgain,
    /// The method sheet (coloring plan B7) on the home view: the count and the distance recolor,
    /// every statistic waits for a calculation of its own.
    MethodSheet,
    /// The sheet at the deep recolor view under Stripe (the G-buffer): most cells recolor. Reads
    /// back the Triangle and Stripe cells...
    MethodSheetDeep,
    /// ...then switches the view to Triangle (a recolor) and reads the Triangle cell again, now the
    /// view's own coloring: the `sheet-cell-is-the-view` check.
    MethodSheetDeepTriangle,
    /// Back under Stripe at the same view, the pointer rests on the Triangle cell: the view shows
    /// Triangle and Stripe stays chosen, with no pass run (a recolor cell's preview)...
    MethodSheetPreview,
    /// ...on the Decomposition cell, which needs a calculation of its own: no preview, no pass...
    MethodSheetPreviewRender,
    /// ...and with the sheet closed, the chosen method is back.
    MethodSheetPreviewRevert,
    /// The home view's sheet calculated every cell that needs its own calculation (step 4) in
    /// `method-sheet`; now the view itself is in Triangle (calculated again, live), and the Triangle
    /// cell calculated then must be that picture: `sheet-calculated-cell-is-the-method`.
    MethodSheetCalculated,
    /// The deep view under Stripe with a budget of 0: every cell that needs its own calculation is
    /// priced, none calculated, each shows its estimate and a Render button...
    MethodSheetDeepPriced,
    /// ...the Decomposition cell's Render, captured without waiting for it (a cell in progress)...
    MethodSheetDeepAsked,
    /// ...and once it is done: that cell, and no other...
    MethodSheetDeepAskedDone,
    /// ...and with the pointer resting on the sheet, a cell past the budget starts with no Render
    /// pressed, captured without waiting for it (the user's request, 2026-12-07). The steps before
    /// are its control: the same sheet, the pointer elsewhere, nothing past the budget started.
    MethodSheetDeepRest,
    /// The home view in Smooth with the inside solid (coloring plan B5): the picture, and what the
    /// Inside list says choosing the trap would cost...
    InsideSolid,
    /// ...the solid inside in a color of its own (C1): exactly that color inside, the outside as
    /// it was, and no pass (a recolor)...
    InsideColor,
    /// ...the trap colors the inside (the outside palette): the inside changes, the outside not,
    /// and the calculation the list said it would take ran...
    InsideTrap,
    /// ...in a palette of its own: a recolor, and an export of the view is the screen...
    InsidePalette,
    /// ...fitted to its measured range (C4): wider in the palette, still a recolor, the export the
    /// screen...
    InsideFit,
    /// The palette browser choosing the INSIDE's palette, the pointer resting on Mondrian's tile:
    /// each tile keeps the view's outside and changes its inside, and the view previews Mondrian
    /// inside while Ice stays chosen.
    InsidePaletteBrowser,
    /// ...and the trap method with a solid inside: one color where its own inside varies.
    InsideSolidUnderTrap,
    /// The home view under Orbit shape's Path length with a solid inside (coloring plan §15): the
    /// control, and what the Inside list says choosing the orbit's shape would do...
    InsideShapeSolid,
    /// ...the inside colored by the orbit's shape: it changes and varies, the outside does not move,
    /// and no pass runs (the frame holds the shape already), as the list said.
    InsideShape,
    /// A Julia set's inside colored by its basins (coloring plan D4): the rabbit filling the window,
    /// its inside solid, the control...
    BasinSolid,
    /// ...then by how quickly each orbit settles onto the attracting cycle: the inside changes and
    /// varies, the outside does not, what the Inside list said (a calculation) is what ran, and an
    /// export of the view is the screen...
    Basin,
    /// ...and the parameter plane under Basins (D4 point 4): each pixel's count from its own cycle,
    /// the inside no longer the one color it was.
    BasinPlane,
    /// The inside by its period (coloring plan D3): the home view, its inside solid, the control...
    PeriodSolid,
    /// ...then colored by the period of each orbit's cycle: the inside changes and varies, the outside
    /// does not, what the Inside list said (a calculation) is what ran, and an export of the view is
    /// the screen...
    Period,
    /// ...and shaded by the trap instead of the multiplier: the inside changes again, the outside not.
    PeriodTrap,
    /// ...and the inside by its distance to each component's edge (coloring plan G1): the inside
    /// changes from the period's and varies, the outside not.
    PeriodDistance,
    /// The orbit's shape (coloring plan F3): the seahorse valley under its spikes, the control, with
    /// the panel's Shape row...
    OrbitShapeSpike,
    /// ...then its area: another picture, through a calculation of its own (the lane holds another
    /// sum)...
    OrbitShapeArea,
    /// ...and the area over a 16-iteration tail: another picture again; the panel's Tail only box and
    /// its length.
    OrbitShapeTail,
    /// The palette anti-aliased (C8), on the same view: first the control, Smooth with a solid
    /// inside and the anti-aliasing off...
    PaletteAaBase,
    /// ...then on: a recolor, the inside untouched, the outside changed, and an export of the view
    /// is the screen.
    PaletteAa,
    /// The palette's saturation at 0 on the same view (`fractadyne_color::adjust`): every pixel
    /// gray, the step before's colored (the control), an export gray too, and no pass.
    PaletteAdjust,
    /// Blend in OKLab (coloring plan C7) on the palette-aa view, the adjustment neutral again:
    /// another picture than palette-aa's, no pass (a recolor), and an export follows the switch.
    PaletteOklab,
    /// Cycle at 0.6, then one click on the Cycle slider's track near its left end, through egui's
    /// input: the value follows the click (the CONTROL: the pointer reaches the slider)...
    SliderClick,
    /// ...and Cycle at 0.6 again, then a double-click there: Cycle back at a new session's value.
    /// egui's slider senses only drags on its track, so its own `double_clicked` never fired there
    /// and only the number reset (`panels::slider_double_clicked`, user 2026-11-20).
    SliderDoubleClick,
    /// The dual view at c = -0.75+0.2i, each pane centered on c in its own plane at 100x, the
    /// classic map, the Julia pane on its own map: its center a step of the palette from the set's
    /// (the CONTROL)...
    JuliaLinkedOff,
    /// ...linked (coloring plan C11): the Julia pane on the set's map, one iteration on, its center
    /// the set's color...
    JuliaLinked,
    /// ...and under a fitted range, the set's window coloring both.
    JuliaLinkedFit,
    /// The palette map's curve (coloring plan C2): the home view in Smooth, its range fitted, Linear
    /// (the base)...
    PaletteScaleLinear,
    /// ...Square root: another picture (the control that the curve ran), and no pass (a recolor)...
    PaletteScale,
    /// ...then Mirror and 6 steps: another picture again, still no pass.
    PaletteWrapSteps,
    /// Equalize colors (coloring plan C6): the PaletteScaleLinear view with Equalize at 75%, against
    /// it: another picture, and no pass (a recolor from the distribution already held).
    Equalize,
    /// The same view under the orbit trap, its values fitted by "Always fit range" (C6c's base)...
    TrapFit,
    /// ...then Equalize at 75% (coloring plan C6c): another picture, no pass, a table on the map.
    EqualizeTrap,
    /// The trap placed (coloring plan F4), the same view with Equalize off: the cross moved and
    /// turned, for the panel's center and rotation rows (no size row: the cross has none)...
    TrapPlaceCross,
    /// ...then the circle moved and sized: the center and size rows, no rotation row...
    TrapPlaceCircle,
    /// ...then Place on the cycle (F4 part 2) pressed once at the trap-shape study's view U, the edge
    /// of the period-2 bulb, with the point trap and the inside colored by it: the trap on z+, the
    /// inside a field of rays, and the message naming period 2, point 1...
    TrapOnCycle,
    /// ...then the inside's own trap: the method's trap a cross at the origin colors the outside, the
    /// inside a point of its own placed on the cycle; the panel's Inside trap rows. Leaves the traps
    /// placed; no later screen uses the trap (one that does sets its own).
    InsideOwnTrap,
    /// The overview under the point trap...
    TrapShapePoint,
    /// ...then the star (F4 part 3): another picture, the live view's iterate pipeline built with the
    /// shapes compiled in (`TRAP_EXTRA`; without them the star would measure as the point).
    TrapShapeStar,
    /// ...then the outline (F4 part 4): a drawing's, set as Load SVG... sets one, drawn live (the
    /// outline in the reference buffer's last section); the panel's Drawing row with its name, and
    /// the view's text carrying the outline.
    TrapShapeOutline,
    /// ...then text's outline (F4 part 4's second source): "Fd" in the app's own font, set as the
    /// Text… window's Use sets it, with the window open over its preview; another picture than the
    /// drawing's, and the view's text carrying it with the text and the font as its name.
    TrapShapeText,
    /// ...then the point again with the trap's tail on, 4 iterations (F4 part 5): another picture
    /// than the point without it (`trap-shape-point`), the tail reaching the live view's iteration;
    /// the panel's Tail only box and its length.
    TrapTail,
    /// The sine wave trap at phase 0...
    TrapSinePhase0,
    /// ...then shifted a quarter wave (user 2026-11-25): another picture, the phase reaching the
    /// live view's iteration; the panel's Phase row and its Animate box.
    TrapSinePhase,
    /// The square wave trap of one harmonic, a sine wave...
    TrapSquareWave1,
    /// ...then of twelve (user 2026-11-25): another picture, the count reaching the live view's
    /// iteration through the waves' own pipelines (`TRAP_WAVES`; without them the square wave would
    /// measure as the point); the panel's Harmonics row.
    TrapSquareWave,
    /// The sine wave with four of its harmonics overlaid (user 2026-11-25): another picture than the
    /// wave alone (`trap-sine-phase-0`), drawn live through the waves' pipelines.
    TrapSineHarmonics,
    /// The point trap at the standing-wave shapes' view (coloring plan §12), which each of them is
    /// told apart from...
    TrapWavePoint,
    /// ...the vibrating ring, the ripples and the vibrating polygon at their defaults, the round drum,
    /// the square plate and the round drum with two modes (step 8: its radial table in the reference
    /// buffer), each with its panel rows: another picture than the point (each tier's pipelines, which
    /// without them would measure it as the point), drawn live.
    TrapWaveShape(crate::TrapType, WaveShapeKind),
    /// The sine wave with Animate the phase on (user 2026-11-25, "it seems to be blocky"): the phase
    /// turns, and every frame of it is drawn at the panel's resolution, none shrunk.
    TrapPhaseAnimating,
    /// Smooth at the edge-shading steps' view, no band texture...
    BandTextureOff,
    /// ...then the stripe band texture (coloring plan E1): another picture, the statistic reaching
    /// the live view's color pass; the panel's Band texture row with its Strength.
    BandTexture,
    /// ...then no band texture and the stripe statistic layer in hard light (coloring plan E3):
    /// another picture than `band-texture-off`, the layer reaching the live color pass; the panel's
    /// Layer row with its Blend, Contrast and Opacity...
    StatLayer,
    /// ...then its blend switched to Multiply: another picture, and no pass (a recolor: the
    /// statistic the frame holds is the same).
    StatLayerBlend,
    /// ...then no layer and the stripe statistic bump lit alone (coloring plan E4, the relief light
    /// off): another picture than `band-texture-off`, the bump reaching the live color pass; the
    /// panel's Bump row with its Height.
    StatBump,
    /// ...then no bump and the relief light on with its slope from the distance and the highlight at
    /// their defaults, no gloss (coloring plan E5, the base)...
    StatGlossOff,
    /// ...then the stripe gloss at its default amount: another picture than `stat-gloss-off`, the
    /// gloss reaching the live color pass; the panel's Gloss row with its Amount.
    StatGloss,
    /// Edge shading (coloring plan C3): the Julia-link point in Smooth, point sampled, the shading
    /// off (the base)...
    EdgeShadeOff,
    /// ...on, toward white at 2 px: another picture, and no pass (a recolor)...
    EdgeShade,
    /// ...toward the inside's near-black: another picture again (the control that the inside's
    /// color, not the edge color, is mixed in), still no pass...
    EdgeShadeInside,
    /// ...then the same with the Effects section open, for its rows (no comparison: opening the
    /// section can widen the panel, and the picture with it).
    EdgeShadePanel,
    /// Equipotential lines (coloring plan C10): the Julia-link point in Smooth, point sampled, the
    /// lines off (the base)...
    EquipotentialsOff,
    /// ...on at their defaults: another picture, and no pass (a recolor)...
    Equipotentials,
    /// ...then the same with the Effects section open, for its rows (no comparison).
    EquipotentialsPanel,
    /// The angle colorings (coloring plan D1): the equipotential steps' view with none of them, the
    /// base (no lines either)...
    AngleOff,
    /// ...Angle phase at 1: another picture, and a pass (the frame carries the angle from here)...
    AnglePhase,
    /// ...no phase but Binary decomposition at its default: another picture, and no pass (the frame
    /// already holds the angle)...
    AngleBinary,
    /// ...neither but the rays alone: another picture, no pass...
    AngleRays,
    /// ...then Angle phase at 1 alone, and a click on the line under its slider that says it is on:
    /// the phase at 0, and the line gone...
    AngleNoteClick,
    /// ...then the slider dragged from 0 in Triangle inequality, whose rows have Angle phase right
    /// under Method (user, 2026-12-09: the line, then above the slider, appeared as the drag left 0
    /// and the drag stopped): the phase where the drag ended, and the line under the slider...
    AnglePhaseDrag,
    /// "Normalize deep colors" on and "Always fit range" off, and a click on each in the panel (user,
    /// 2026-11-29): in Distance both are grayed out and nothing changes...
    NormalizeBoxesDistance,
    /// ...in Orbit trap the first is, and the second turns on...
    NormalizeBoxesTrap,
    /// ...and in Smooth both change (the control: the clicks land).
    NormalizeBoxesSmooth,
    /// The pointer rests on a control of the panel, for what it says: why it is grayed out, or, where
    /// it is not, what it does (user, 2026-11-29).
    PanelTip(PanelTip),
    /// A click on Scale in this method, with both Normalize boxes ticked: its list opens only where
    /// Scale applies (Smooth, the control).
    ScaleClick(crate::ColorMethod),
    /// ...then all three with the Effects section open, for their rows (no comparison).
    AnglePanel,
    /// The relief light's surface and highlight (coloring plan C5): the Julia-link point in Smooth,
    /// point sampled, the classic relief (the base)...
    ReliefClassic,
    /// ...its slope from the distance with the default highlight: another picture, and no pass (a
    /// recolor)...
    ReliefSteep,
    /// ...then the same with the Effects section open, for its rows (no comparison).
    ReliefPanel,
    /// The relief light's dial (user, 2026-11-22), the Effects section open: the light at 0 (from
    /// the right), a press at the dial's bottom left and a drag to its top: the light from the top
    /// (π/2; a press alone leaves 5π/4, a dial upside down 3π/2)...
    LightDialDrag,
    /// ...then a double-click on its right edge: a new session's light angle (a press alone, 0).
    LightDialDoubleClick,
    /// Custom coloring (coloring plan B10): the home view in Smooth, point sampled, the dialog open
    /// with no hook (the base)...
    ColorHookOff,
    /// ...the Smooth example: the method's own Smooth to the level, and no pass (a recolor)...
    ColorHookSmooth,
    /// ...the fringe example: another picture (the CONTROL that the hook runs), still no pass, and
    /// its two sliders...
    ColorHookFringe,
    /// ...a save that does not build: the error in the dialog and the panel, the fringe still on
    /// screen...
    ColorHookError,
    /// ...and Turn off: the base picture again.
    ColorHookTurnedOff,
}

/// Which form a standing-wave walk step draws its shape in (`Screen::TrapWaveShape`): its defaults, or
/// the drum as a square plate, or with a second mode.
#[derive(Clone, Copy, Debug, PartialEq)]
enum WaveShapeKind {
    Plain,
    Square,
    TwoModes,
}

/// The method sheet cell the `method-sheet-deep-asked` steps ask for: Decomposition, which no
/// frame accumulates (B7 step 4).
const UITEST_ASKED_CELL: crate::ui::method_sheet::SheetCell = crate::ui::method_sheet::SheetCell {
    method: crate::ColorMethod::Decomposition,
    trap: None,
    stripe_freq: None,
    shape: None,
};

/// Whether a step's record exports a custom formula's view (its time is then left out of the frame).
fn step_exports_a_formula(kind: &StepKind) -> bool {
    matches!(
        kind,
        StepKind::Screen(
            Screen::FormulaSliderBase
                | Screen::FormulaSlider
                | Screen::FormulaSliderDeepBase
                | Screen::FormulaSliderDeep
                | Screen::FormulaValue
                | Screen::FormulaValueSections
                | Screen::TourValuesHome
                | Screen::TourValuesDeep
                | Screen::FormulaSliderLong
                | Screen::FormulaSliderDeepLong
                | Screen::FormulaSliderDeepInside
                | Screen::FormulaSliderDeepFe
                | Screen::FormulaSliderDeepSlow
                | Screen::FormulaSliderDeepHeld
                | Screen::FormulaSliderDeepDual
                | Screen::FormulaSliceFlat
                | Screen::FormulaSliceParam
                | Screen::FormulaSliceStart
        )
    )
}

/// What the `tour-values-*` and `formula-slider-*long` steps saw while their tour or drag ran: its frames, how many values it set
/// and how many frames started a new picture (the key changed), and while the values glided, the
/// longest time between two of those. And the longest a changed value waited for a new picture
/// (a value that stays put owes none), and when the first pictures started, seconds after it began.
#[derive(Clone, Default)]
struct TourSeen {
    frames: u32,
    values: u32,
    pictures: u32,
    last_value: Option<u64>,
    passes: u64,
    last_picture: Option<Instant>,
    longest_ms: f64,
    started: Option<Instant>,
    took_s: f64,
    owed_since: Option<Instant>,
    owed_ms: f64,
    starts: Vec<f32>,
    /// Stage 3 (`VALUE_REFRESH` 2), the deep steps: the value refresh running at the last frame (its
    /// values and resolution) and the values on screen then; the capture asked for when a value
    /// refresh's picture came up while the values moved, and those made (at most [`VALUE_SHOTS`]),
    /// held against exports at their own values once the step is over; captures whose reply never
    /// came; and the formula the step began with, for the control. Then, for each capture, its
    /// distance from the export at its own values, from the one at the step's first values, and the
    /// two exports' from each other ([`FractadyneApp::uitest_value_exports`]).
    value_pin: Option<(u64, [u32; 2])>,
    value_shown: Option<u64>,
    value_shot: Option<ValueShot>,
    value_shots: Vec<ValueShot>,
    value_lost: u32,
    first_formula: Option<std::sync::Arc<crate::custom_formula::CustomFormula>>,
    value_diffs: Vec<[Option<f64>; 3]>,
    /// The captures and their exports as pictures, written after the step's screenshot
    /// ([`FractadyneApp::uitest_save_value_pictures`]): name, size, RGBA8.
    value_pngs: Vec<(String, [u32; 2], Vec<u8>)>,
}

/// The most value pictures a step captures (`TourSeen::value_shots`).
const VALUE_SHOTS: usize = 8;

/// Stage 3: the deep steps whose value pictures are captured while the values move and held against exports at their
/// own values ([`FractadyneApp::uitest_value_pictures_check`]).
fn deep_value_step(kind: &StepKind) -> bool {
    matches!(
        kind,
        StepKind::Screen(
            Screen::TourValuesDeep
                | Screen::FormulaSliderDeepLong
                | Screen::FormulaSliderDeepInside
                | Screen::FormulaSliderDeepFe
                | Screen::FormulaSliderDeepSlow
                | Screen::FormulaSliderDeepHeld
                | Screen::FormulaSliderDeepDual
        )
    )
}

/// The main view's rect in a screenshot ([`FractadyneApp::uitest_view_rect_px`]): the canvas `central`,
/// or in the dual view the set's pane, at the canvas's top left and the size `view` (physical px) the
/// pane gave its viewport, rounded and kept inside the canvas.
fn main_view_rect_px(central: [u32; 4], dual: bool, view: [f64; 2]) -> [u32; 4] {
    let [x, y, w, h] = central;
    if !dual {
        return central;
    }
    let [vw, vh] = view.map(|v| v.round().max(0.0) as u32);
    [x, y, vw.min(w), vh.min(h)]
}

#[cfg(test)]
#[path = "../../tests/unit/harness/uitest/view_rect_tests.rs"]
mod view_rect_tests;

/// Steps the full walk leaves out, run only when `FRACTADYNE_UITEST_ONLY` names them: stage 3's step 4
/// cases that do not fit the gate. `formula-slider-deep-held` holds the UI thread a second at a time
/// on purpose, which the log check reads as passes in the lethal band and a blind frame budget, with
/// stage 3 off too. `formula-slider-deep-dual` read its final picture 3.22 levels from its export in
/// the full walk's layout (the set's pane 469 px wide), with stage 3 off and on, on both of this PC's
/// cards, where run alone (485 px) it read 1.32 (2026-12-06; TODO.md).
const NAMED_ONLY: &[&str] = &["formula-slider-deep-held", "formula-slider-deep-dual"];

/// `Perf::gpu_ran_why`'s reasons by index: the passes a change forced, and the ones its key caused
/// (the others: tile, chunk, probe, split, empty). The walk's "did a pass run since step X" reads
/// these two.
const RAN_WHY_FORCED: usize = 0;
const RAN_WHY_KEY: usize = 1;

/// The passes a change caused since `base`'s capture: the forced and the key-caused ones, each
/// difference saturating. ⛔Not plain subtraction: the harness ships in a release build, where a
/// counter behind the base's (a view recreated) wrapped to ~1.8e19 and every "a pass ran" check
/// passed; one of sixteen copies had noticed (hygiene review 2026-12-19, HRN-16).
fn passes_since(now: [u64; 7], base: [u64; 7]) -> u64 {
    now[RAN_WHY_FORCED].saturating_sub(base[RAN_WHY_FORCED]) + now[RAN_WHY_KEY].saturating_sub(base[RAN_WHY_KEY])
}

/// The verdict of a check whose earlier step is missing ("no preceding X step to compare against").
/// In a full walk the order is the walk's own, so a missing step is a FAIL; under a step filter
/// (`FRACTADYNE_UITEST_ONLY`) the step was left out on purpose and the check is a WARN. It was a
/// WARN in both cases before 2026-12-19, and a WARN never fails a run, so a renamed step turned
/// these redraw checks permanently green (HRN-15).
fn precondition_verdict() -> Verdict {
    precondition_verdict_for(std::env::var("FRACTADYNE_UITEST_ONLY").ok().is_some_and(|v| !v.trim().is_empty()))
}

fn precondition_verdict_for(filtered: bool) -> Verdict {
    if filtered {
        Verdict::Warn
    } else {
        Verdict::Fail
    }
}

/// Whether the walk takes the step `name`: with `only` (`FRACTADYNE_UITEST_ONLY`, comma-separated),
/// a step whose name contains one of its entries; without it, every step but [`NAMED_ONLY`].
fn step_wanted(name: &str, only: Option<&str>) -> bool {
    match only.map(str::trim).filter(|v| !v.is_empty()) {
        Some(only) => only
            .split(',')
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .any(|w| name.contains(w)),
        None => !NAMED_ONLY.contains(&name),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/harness/uitest/step_wanted_tests.rs"]
mod step_wanted_tests;

/// Stage 3, step 4 case 7 (`formula-slider-deep-slow`): the hold on every frame from the press on, ms, as other work on
/// the PC slows each frame (PLUTO's RTX 3070 drew ~47 ms frames in the deep drag).
const UITEST_HOLD_FRAME_MS: u64 = 30;
/// Case 7 (`formula-slider-deep-held`): a screen that stops updating, as an occluded window presents about once a second:
/// a hold this long, ms, on every [`UITEST_HOLD_EVERY`]th move of the drag and on each of the [`UITEST_HOLD_AFTER`]
/// frames right after the release (the stop's value refresh in flight).
const UITEST_HOLD_MS: u64 = 1_000;
const UITEST_HOLD_EVERY: usize = 30;
const UITEST_HOLD_AFTER: u32 = 3;
/// How long the walk waits for a screenshot's reply, ms of wall clock (but for the held step's holds: [`shot_deadline`]).
const UITEST_SHOT_REPLY_MS: u64 = 2_000;
/// How long a step must be quiet before its screenshot, ms (but for the held step's holds: [`quiet_ms`]).
const UITEST_QUIET_MS: f64 = 350.0;
/// How long a [`timed_after_keys`] step may take to feed its key batches, ms, before its windows
/// run anyway: about 50 batches at 2 frames a second.
const UITEST_KEYS_FED_MS: u64 = 25_000;

/// The steps whose capture is TIMED (animations running never settle) and which press keys: their
/// windows start once the last key batch is fed, so what the keys lead to gets the same time on a
/// card drawing 15 frames a second as on one drawing 60.
fn timed_after_keys(kind: &StepKind) -> bool {
    matches!(
        kind,
        StepKind::Screen(
            Screen::AnimatingPause
                | Screen::AnimatingResume
                | Screen::AnimatingMasses
                | Screen::AnimatingLife
                | Screen::ExtrasAnimations
                | Screen::ExtrasLife
        )
    )
}

/// The UI thread held on purpose by a case 7 step: in `raw_input_hook`, before the frame's own work, so the hold falls
/// between one frame's present and the next frame's body, where a slow present or other work on the PC puts it. The
/// frame's body does not include it; the walk's frame gap leaves it out (`Phase::Settle`), so "the app kept up" is the
/// app's own.
#[derive(Clone, Debug, Default)]
pub(crate) struct UiHold {
    every_frame_ms: u64,
    every_moves: usize,
    after_release: u32,
    pressed: bool,
    moves: usize,
    left_after: u32,
    /// The holds made, and their measured total, ms.
    pub(crate) holds: u32,
    pub(crate) held_ms: f64,
    /// Held ms the walk's frame gap has not yet left out.
    pub(crate) unseen_ms: f64,
    /// The walk's waits (its quiet window, its screenshot reply) leave the holds out: the held step's only. Its holds are
    /// a second long, and a wait counted in wall time ends inside them, on frames the app has hardly drawn (2026-12-05:
    /// with stage 3 on, the step was quiet at the release, one held frame "settled" it and two more used up the reply
    /// wait, so the walk never had its screenshot). The slow step's 30 ms holds stay in its waits, as the slowness of
    /// its frames.
    waits_leave_out: bool,
    /// Each hold's end and length, ms ([`Self::held_out_of_waits`]).
    ends: Vec<(Instant, f64)>,
}

impl UiHold {
    /// The step's holds, if it is one of case 7's.
    fn for_step(kind: &StepKind) -> Option<Self> {
        match kind {
            StepKind::Screen(Screen::FormulaSliderDeepSlow) => Some(Self {
                every_frame_ms: UITEST_HOLD_FRAME_MS,
                ..Default::default()
            }),
            StepKind::Screen(Screen::FormulaSliderDeepHeld) => Some(Self {
                every_moves: UITEST_HOLD_EVERY,
                after_release: UITEST_HOLD_AFTER,
                waits_leave_out: true,
                ..Default::default()
            }),
            _ => None,
        }
    }

    /// How long to hold this frame, ms, given the pointer event it feeds (None: nothing left to feed).
    pub(crate) fn frame(&mut self, fed: Option<crate::UiPointer>) -> u64 {
        use crate::UiPointer::{FormulaTrackMove, FormulaTrackPress, FormulaTrackRelease};
        let mut ms = 0;
        match fed {
            Some(FormulaTrackPress(_)) => self.pressed = true,
            Some(FormulaTrackMove(_)) if self.pressed => {
                self.moves += 1;
                if self.every_moves > 0 && self.moves.is_multiple_of(self.every_moves) {
                    ms = UITEST_HOLD_MS;
                }
            }
            Some(FormulaTrackRelease(_)) => self.left_after = self.after_release,
            None if self.left_after > 0 => {
                self.left_after -= 1;
                ms = UITEST_HOLD_MS;
            }
            _ => {}
        }
        if self.pressed {
            ms = ms.max(self.every_frame_ms);
        }
        if ms > 0 {
            self.holds += 1;
        }
        ms
    }

    /// A hold made: how long it took, ms.
    pub(crate) fn took(&mut self, ms: f64) {
        self.took_at(Instant::now(), ms);
    }

    /// A hold made that ended at `end`.
    fn took_at(&mut self, end: Instant, ms: f64) {
        self.held_ms += ms;
        self.unseen_ms += ms;
        self.ends.push((end, ms));
    }

    /// The held ms the walk's waits leave out since `t`: the holds that ended after it, if this step's waits leave
    /// them out ([`Self::waits_leave_out`]), else none.
    pub(crate) fn held_out_of_waits(&self, t: Instant) -> f64 {
        if !self.waits_leave_out {
            return 0.0;
        }
        self.ends
            .iter()
            .filter(|(end, _)| *end > t)
            .map(|(_, ms)| ms)
            .sum()
    }
}

/// How long a step has been quiet, ms: since `since`, less the holds its waits leave out ([`UiHold`]).
fn quiet_ms(now: Instant, since: Instant, hold: Option<&UiHold>) -> f64 {
    let held = hold.map_or(0.0, |h| h.held_out_of_waits(since));
    now.duration_since(since).as_secs_f64() * 1000.0 - held
}

/// When the walk stops waiting for a screenshot's reply that was asked for with `deadline` (then + the reply wait):
/// later by the holds since then that the step's waits leave out ([`UiHold`]), as the reply comes frames later.
fn shot_deadline(deadline: Instant, hold: Option<&UiHold>) -> Instant {
    let asked = deadline
        .checked_sub(std::time::Duration::from_millis(UITEST_SHOT_REPLY_MS))
        .unwrap_or(deadline);
    let held = hold.map_or(0.0, |h| h.held_out_of_waits(asked));
    deadline + std::time::Duration::from_secs_f64(held / 1000.0)
}

#[cfg(test)]
#[path = "../../tests/unit/harness/uitest/hold_tests.rs"]
mod hold_tests;

/// Mean |difference| of the luma of two exports of `res` pixels on [`value_grid`] (what
/// [`FractadyneApp::uitest_cells_diff`] reads): how far apart two values' pictures are.
fn exports_apart(a: &[u8], b: &[u8], res: [u32; 2]) -> Option<f64> {
    let n = res[0] as usize * res[1] as usize;
    if a.len() < n * 4 || b.len() < n * 4 {
        return None;
    }
    value_grid_diff(&rgba_luma(&a[..n * 4]), &rgba_luma(&b[..n * 4]), res)
}

/// The luma of each RGBA8 pixel.
fn rgba_luma(p: &[u8]) -> Vec<f64> {
    p.chunks_exact(4).map(|q| 0.299 * f64::from(q[0]) + 0.587 * f64::from(q[1]) + 0.114 * f64::from(q[2])).collect()
}

/// The most cells across that a value picture is judged on ([`value_grid`]).
const VALUE_GRID_COLS: usize = 32;

/// The grid a value picture of `res` pixels is judged on: at most [`VALUE_GRID_COLS`] cells across,
/// the picture's own aspect down, each cell the mean of the texels it covers. A picture of 32 pixels
/// or fewer across is judged texel by texel, as before. A larger one is averaged down (the user,
/// 2026-12-02, "a"): single texels in the deepest filaments differ between a value picture and its
/// export, a larger picture has more of them, and texel by texel they grew its measure with its size
/// alone (RX 6800 XT: 1.0-2.0 levels at 32, 2.4-2.7 at 128, by look each its own values' picture).
fn value_grid(res: [u32; 2]) -> [usize; 2] {
    let (w, h) = (res[0] as usize, res[1] as usize);
    let cols = w.min(VALUE_GRID_COLS);
    let rows = if cols == w { h } else { ((h * cols + w / 2) / w.max(1)).clamp(1, h.max(1)) };
    [cols, rows]
}

/// Mean |difference| of two pictures' luma (one value per pixel of `res`, row by row) on
/// [`value_grid`], across the middle 60% of each axis. Both are averaged over the same pixels in
/// each cell. The window keeps out the app's panels at the canvas's edges: one starts ~78.5% across,
/// and a 128-pixel grid's window took a sliver of it in (2026-12-02).
fn value_grid_diff(a: &[f64], b: &[f64], res: [u32; 2]) -> Option<f64> {
    let (w, h) = (res[0] as usize, res[1] as usize);
    if w < 5 || h < 5 || a.len() < w * h || b.len() < w * h {
        return None;
    }
    let [gw, gh] = value_grid(res);
    let (mut sum, mut n) = (0.0, 0usize);
    for gy in gh / 5..gh * 4 / 5 {
        for gx in gw / 5..gw * 4 / 5 {
            let (mut sa, mut sb, mut m) = (0.0, 0.0, 0usize);
            for y in gy * h / gh..(gy + 1) * h / gh {
                for x in gx * w / gw..(gx + 1) * w / gw {
                    sa += a[y * w + x];
                    sb += b[y * w + x];
                    m += 1;
                }
            }
            if m > 0 {
                sum += (sa - sb).abs() / m as f64;
                n += 1;
            }
        }
    }
    (n > 0).then(|| sum / n as f64)
}

#[cfg(test)]
#[path = "../../tests/unit/harness/uitest/value_grid_tests.rs"]
mod value_grid_tests;

/// A value refresh's picture on screen while the values moved (stage 3): its formula, its resolution,
/// the frame its capture was asked on, the screenshot, the grid and color that frame was drawn with,
/// and whether it is the second card's frame of those values (`--worker-gpu`), whose size `res` is.
#[derive(Clone)]
struct ValueShot {
    formula: std::sync::Arc<crate::custom_formula::CustomFormula>,
    res: [u32; 2],
    asked: u64,
    image: Option<std::sync::Arc<egui::ColorImage>>,
    drawn: Option<DrawnFrame>,
    worker: bool,
}

/// The grid and color of a frame the window drew, beside its values: its span on each axis, and its
/// palette map as it was drawn (gliding between windows, with the phase it carries), equalization, a
/// dissolve under way, and the box and palette footprint it was colored through. A value picture's
/// exports are made with these ([`FractadyneApp::uitest_export_drawn`]), so they differ from it by the
/// values alone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawnFrame {
    frame: u64,
    span: fractadyne_core::SpanMantissa,
    delta_exp: i32,
    cycle: f32,
    offset: f32,
    norm_mode: u32,
    norm_lo: f32,
    equalize: Option<fractadyne_gpu::Equalize>,
    palette_fade: fractadyne_gpu::PaletteFade,
    aa_filter: u32,
    aa_palette: fractadyne_gpu::PaletteAa,
    aa_sample: u32,
}

impl DrawnFrame {
    /// The frame's color onto `r`.
    fn color_onto(&self, r: &mut fractadyne_gpu::ExportRequest) {
        r.cycle = self.cycle;
        r.offset = self.offset;
        r.norm_mode = self.norm_mode;
        r.norm_lo = self.norm_lo;
        r.equalize = self.equalize;
        r.palette_fade = self.palette_fade;
        r.aa_filter = self.aa_filter;
        r.aa_palette = self.aa_palette;
        r.aa_sample = self.aa_sample;
    }

    /// The frame's span in `r`'s exponent.
    fn span_in(&self, r: &fractadyne_gpu::ExportRequest) -> fractadyne_core::SpanMantissa {
        let k = 2f64.powi(self.delta_exp - r.delta_exp);
        fractadyne_core::SpanMantissa::new(self.span.x * k, self.span.y * k)
    }
}

/// Save `bytes` (RGBA8 of `size`) as `dir/name`, a picture of a UI test to look at; a failure is logged.
fn uitest_save_rgba(dir: &std::path::Path, name: &str, size: [u32; 2], bytes: &[u8]) {
    if let Err(e) = fractadyne_export::write_png_rgba8(&dir.join(name), size[0], size[1], bytes, None) {
        crate::diag::log_line("harness", &format!("uitest: {name} not saved: {e}"));
    }
}

/// The `tour-values-*` steps' tour: held 0.5 s at the first value, gliding until 3 s, held 0.5 s at
/// the last.
fn uitest_values_tour(deep: bool) -> String {
    use crate::harness::corpus_view::{corpus_field, SEAHORSE_4E12};
    let field = |k| corpus_field(SEAHORSE_4E12, k);
    let (re, im, zoom, iters, formula, first, last) = if deep {
        (field("center_re"), field("center_im"), field("zoom"), field("max_iter"), UITEST_SLIDER_DEEP, "[1e-13, 0.0]", "[-4e-13, 2e-13]")
    } else {
        ("-0.5", "0", "1", "2000", UITEST_SLIDER_HOME, "[0.2, 0.0]", "[0.6, 0.2]")
    };
    format!(
        "format_version = 4\nname = \"The values glide\"\n\
         [[keyframe]]\nt = 0\nre = \"{re}\"\nim = \"{im}\"\nzoom = \"{zoom}\"\nmax_iter = {iters}\n\
         formula = '''\n{formula}'''\nformula_params = [{first}]\nhold = 0.5\n\
         [[keyframe]]\nt = 3\nease = \"linear\"\nformula_params = [{last}]\nhold = 0.5\n"
    )
}

/// The `formula-slider*` steps' formulas, each with one slider: at home a blend with the Tricorn, and
/// deep (the corpus's 3.9e12x view, 1e-12 tall) a constant added to every step, which shifts the
/// picture by that much.
const UITEST_SLIDER_HOME: &str = "z = z^2 + p1*conj(z) + c\n; @param p1 \"Blend\" -1 1 0.2";
const UITEST_SLIDER_DEEP: &str = "z = z^2 + c + p1\n; @param p1 \"Shift\" -5e-13 5e-13 1e-13";
/// The `formula-slider-deep-inside` step's: the same shift from 0 to 0.5 (default 0, the deep view). From about
/// 0.045 on (0.09 of the track; there |1 - sqrt(1 - 4c)| = 0.96) it moves the whole view, 1e-12 tall at
/// -0.7436+0.1318i, inside the main cardioid:
/// the long drag (0.6 to 0.85 to 0.25 of the track) sets only such values, ending at 0.125, where
/// |1 - sqrt(1 - 4c)| = 0.88 < 1.
const UITEST_SLIDER_INSIDE: &str = "z = z^2 + c + p1\n; @param p1 \"Shift\" 0 0.5 0";
/// The `formula-slider-deep-fe` step's: the deep shift at the corpus's 8.9e43x view, 4.5e-44 tall.
const UITEST_SLIDER_FE: &str = "z = z^2 + c + p1\n; @param p1 \"Shift\" -2e-44 2e-44 4e-45";
/// How far along the slider's track they press (about where both defaults are) and let go.
const UITEST_SLIDER_DRAG: (f32, f32) = (0.6, 0.1);
/// The `angle-phase-drag` step's, on Angle phase's track (-4 to 4): pressed in the middle, at 0, and
/// let go at 0.8 of it, about 2.4 to 2.9 by where egui insets the handle's ends. Where the phase may
/// end: the first of the 15 moves, 0.02 along, takes it to about 0.2, so a drag that stops there
/// is far outside.
const UITEST_ANGLE_DRAG: (f32, f32) = (0.5, 0.8);
const UITEST_ANGLE_DRAG_ENDS: (f32, f32) = (2.2, 3.2);
/// The `formula-slider-*long` steps' drag: how many moves, one a frame (2.7 s of them at 18 ms a
/// frame), how far along the track it turns back, and where it is let go. ⚠Both are clear of the
/// track's ends by more than the handle's radius, 9% of an 80-point track (a fresh panel's): at 0.1
/// and 0.95 the value stood at its ends, 2026-11-30.
const UITEST_LONG_DRAG: usize = 150;
const UITEST_LONG_DRAG_TURN: f32 = 0.85;
const UITEST_LONG_DRAG_END: f32 = 0.25;
/// The `formula-slice-*` steps' slope.
const UITEST_SLICE_SLOPE: (f64, f64) = (0.5, 0.25);
/// The `formula-value-sections` step's formula, whose init section and bailout keep it in one pass,
/// and the value both `formula-value*` steps apply second.
const UITEST_VALUE_SECTIONS: &str = "w = p1:\nt = z*z - |w| + c\nw = 2*real(z)*w\nz = t\n|z| + |w| <= 64\n; @param p1 \"Start along j\" -1 1 0.2";
const UITEST_SECOND_VALUE: f64 = 0.7;
/// The `formula-slider-editor` step's text: see there.
const UITEST_SLIDER_EDITOR: &str = "z = z^2 + p1*conj(z) + p2*c\n; @param p1 \"Blend\" -1 1 0.2\n; @param p1.im \"Imaginary part\" -5e-13 5e-13 1e-13\n; @param p2 \"Turned round\" 1 0\n; @param p4 \"Not used\" 0 1";

/// Cycle as the `slider-*` steps set it before they click: away from the default and from where a
/// click near the track's left end puts it.
const UITEST_SLIDER_FROM: f32 = 0.6;

/// The turned steps' angle, degrees (design/view-rotation.md, R3).
const TURNED_DEG: f64 = 30.0;
/// The turned drag, from and to, as fractions of the view's rect.
const TURNED_DRAG: ((f32, f32), (f32, f32)) = ((0.40, 0.40), (0.55, 0.52));
/// The turned click-to-zoom's point, as fractions of the view's rect, and its factor.
const TURNED_CLICK: (f32, f32) = (0.30, 0.65);
const TURNED_CLICK_FACTOR: f32 = 4.0;
/// The Ctrl+drag, from right of the view's center to above it, as fractions of the view's rect: a
/// quarter turn counterclockwise whatever the rect's shape.
const TURNED_CTRL_DRAG: ((f32, f32), (f32, f32)) = ((0.80, 0.50), (0.50, 0.20));
/// The mass-marker steps' drag, from the mass's marker to where it is let go, as fractions of the
/// view's rect.
const MASS_DRAG: ((f32, f32), (f32, f32)) = ((0.40, 0.40), (0.60, 0.55));
/// The element a drag step places, by the view's pixels about [`MASS_DRAG`]'s press: a line mirror whose
/// middle (`element-drag`) or first end (`element-drag-end`) is there; an upright lens 40 px to the left
/// whose focal point's handle is there (`element-drag-shape`); past direct arithmetic, a line through the
/// press a thousandth each way (`element-drag-deep`): long enough for the arithmetic, its ends far off
/// the view, and short enough to leave the view's orbits free (half a unit each way trapped every one
/// there: the picture was one flat color, as the truth has it). None for the panel's step, which places
/// one of each kind.
fn element_drag_setup(
    s: Screen,
    vp: &fractadyne_core::Viewport,
) -> Vec<fractadyne_core::optics::Element> {
    use fractadyne_core::optics::{Element, Shape, Side};
    let ((x0, y0), _) = MASS_DRAG;
    let press = (f64::from(x0) * vp.width_px, f64::from(y0) * vp.height_px);
    let at = |dx: f64, dy: f64| vp.complex_at_pixel_f64(press.0 + dx, press.1 + dy);
    let element = |shape: Shape| Element {
        shape,
        strength: 1.0,
        side: Side::Both,
        bounce: 0.0,
    };
    let line = |a: (f64, f64), b: (f64, f64)| {
        element(Shape::Line {
            ax: a.0,
            ay: a.1,
            bx: b.0,
            by: b.1,
        })
    };
    match s {
        Screen::ElementDrag => vec![line(at(-60.0, 0.0), at(60.0, 0.0))],
        Screen::ElementDragEnd => vec![line(at(0.0, 0.0), at(120.0, 30.0))],
        Screen::ElementDragShape => {
            let (a, b, mid, p) = (
                at(-40.0, 70.0),
                at(-40.0, -70.0),
                at(-40.0, 0.0),
                at(0.0, 0.0),
            );
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx.hypot(dy);
            let n = (-dy / l, dx / l);
            vec![element(Shape::Lens {
                ax: a.0,
                ay: a.1,
                bx: b.0,
                by: b.1,
                focal: (p.0 - mid.0) * n.0 + (p.1 - mid.1) * n.1,
            })]
        }
        Screen::ElementDragDeep => {
            let (p, q) = (at(0.0, 0.0), at(100.0, 25.0));
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let l = dx.hypot(dy);
            let (ux, uy) = (1e-3 * dx / l, 1e-3 * dy / l);
            vec![line((p.0 - ux, p.1 - uy), (p.0 + ux, p.1 + uy))]
        }
        _ => Vec::new(),
    }
}
/// The `mass-marker-drag-deep` step's magnification: past direct arithmetic (1e4x), short of where
/// the markers hide (2^43).
const MASS_DRAG_DEEP_MAG: f64 = 1.0e9;
/// The turned mass steps' rotation, degrees.
const MASS_TURN: f64 = 30.0;
/// The `mass-motion-eight` step's time (no short decimal), and the `mass-motion-drag` step's.
const MASS_MOTION_T: f64 = 0.3 + 7.0;
/// Stage B11's pictures, as mean luma levels apart over 12-pixel blocks: two of one view and one
/// set of switches at most `EXTRAS_SAME`, the plain view and the one with extras at least
/// `EXTRAS_APART` (so the first can tell them apart).
const EXTRAS_SAME: f64 = 1.5;
const EXTRAS_APART: f64 = 8.0;

/// A switch off, as `uitest_extras_switches` writes it: a list's None, a box unticked, the palette
/// animation's Off.
fn extras_off_text(v: &str) -> bool {
    matches!(v, "None" | "false" | "Off")
}
/// The `mass-trail-comet` step's trails: their fade and width (points).
const MASS_TRAIL_FADE: f64 = 0.6;
const MASS_TRAIL_WIDTH: f64 = 12.0;
const MASS_MOTION_DRAG_T: f64 = 5.0;
/// The `mass-motion-drag` step's release, from mass 1's place, as fractions of the view's rect.
const MASS_MOTION_DRAG_BY: (f32, f32) = (0.08, 0.06);

/// The `mass-tour-orbits` step: the golden-mean Siegel disk's c, the orbits' first and last points and
/// how many, their steps, and a pull strong enough to move them many pixels in so few.
const MASS_ORBITS_C: (f64, f64) = (-0.3905408702184, -0.5867879073469687);
const MASS_ORBITS_FROM: (f64, f64) = (-0.3391897, -0.3107255);
const MASS_ORBITS_TO: (f64, f64) = (-0.1622210, -0.1486076);
const MASS_ORBITS: (u32, usize) = (7, 60);
const MASS_ORBITS_MASS: [f64; 3] = [-0.02, -0.18, 0.01];
/// The `mass-orbit-cursor` step: the point under the pointer, inside the main cardioid, and the mass.
const MASS_CURSOR_AT: (f64, f64) = (0.2, 0.4);
const MASS_CURSOR_MASS: [f64; 3] = [0.3, 0.15, 0.03];

/// A standing mass that only pulls.
/// The `element-orbit-cursor` step's elements: a short hard line mirror across the first step of the
/// orbit of [`MASS_CURSOR_AT`] (a long one kept it bouncing under it, a fan too thick to tell a bent
/// path from a straight one).
fn element_cursor_masses() -> fractadyne_core::masses::Masses {
    use fractadyne_core::optics::{Element, Optics, Shape, Side};
    fractadyne_core::masses::Masses::default().with_optics(Optics::new(
        [Element {
            shape: Shape::Line {
                ax: 0.0,
                ay: 0.2,
                bx: 0.15,
                by: 0.2,
            },
            strength: 1.0,
            side: Side::Both,
            bounce: 0.0,
        }],
        0.0,
    ))
}

fn puller([x, y, pull]: [f64; 3]) -> fractadyne_core::masses::Masses {
    use fractadyne_core::masses::{Falloff, Mass, Masses};
    Masses::new([Mass { x, y, pull, swirl: 0.0, soft: 0.05 }], Falloff::Plane, 0.0)
}

/// The `mass-motion-drag` step's press and release, as fractions of the view's rect: mass 1 of the
/// figure eight where it is at [`MASS_MOTION_DRAG_T`], and that moved by [`MASS_MOTION_DRAG_BY`].
fn mass_motion_drag(vp: &fractadyne_core::Viewport) -> ((f32, f32), (f32, f32)) {
    use fractadyne_core::masses::motion::{Preset, Track};
    let s = Track::new(&Preset::Eight.setup()).state_at(MASS_MOTION_DRAG_T);
    let (px, py) = vp.pixel_of_f64(s.p[0]);
    let from = ((px / vp.width_px) as f32, (py / vp.height_px) as f32);
    let (dx, dy) = MASS_MOTION_DRAG_BY;
    (from, (from.0 + dx, from.1 + dy))
}

/// The `julia-linked*` steps' c: outside the set, its critical orbit escaping after 17 iterations
/// (`--render-iter`: the set's count at c 16.90, the Julia count at z = c 15.90).
const UITEST_JULIA_LINK_C: (f64, f64) = (-0.75, 0.2);
/// The basin steps' Julia constant: Douady's rabbit, a period-3 cycle that attracts with |λ| near
/// 0.77, its three pools wide at 1x.
const UITEST_BASIN_C: (f64, f64) = (-0.1, 0.72);

/// The `inside-color` step's solid inside (C1).
const UITEST_INSIDE_COLOR: [f32; 3] = [0.9, 0.2, 0.6];
/// The `color-hook-error` step's save with a typo (`colour`): it does not build, and the hook before
/// it stays in use.
const UITEST_BROKEN_HOOK: &str = "fn custom_color(l: Lanes) -> vec3<f32> {\n    return l.colour;\n}\n";

/// `palette-aa`: the least the view's picture must change (mean |Δ| a channel, 0-255) when the
/// palette is anti-aliased by the seahorse valley. Measured 3.65 on the RTX 3080 (2026-11-13); the
/// home view changes by 0.05.
const UITEST_PALETTE_AA_CHANGE: f64 = 1.5;

/// `sheet-calculated-cell-is-the-method`: the most two pictures of the same view in the same
/// method, by two renderers, may differ as 8x8 block means (0-255 a channel).
const UITEST_SAME_BLOCKS: f64 = 6.0;

/// The mean absolute difference of two RGBA8 images' 8x8 block means, RGB only: what the two show,
/// without the sampling's grain. `None` when the sizes disagree.
fn block_mean_diff(a: &[u8], b: &[u8], size: [u32; 2]) -> Option<f64> {
    let (w, h) = (size[0] as usize, size[1] as usize);
    if a.len() != w * h * 4 || b.len() != a.len() || w < 8 || h < 8 {
        return None;
    }
    let (mut sum, mut n) = (0.0, 0usize);
    for by in 0..h / 8 {
        for bx in 0..w / 8 {
            for ch in 0..3 {
                let (mut sa, mut sb) = (0.0, 0.0);
                for y in by * 8..by * 8 + 8 {
                    for x in bx * 8..bx * 8 + 8 {
                        let i = (y * w + x) * 4 + ch;
                        sa += a[i] as f64;
                        sb += b[i] as f64;
                    }
                }
                sum += ((sa - sb) / 64.0).abs();
                n += 1;
            }
        }
    }
    (n > 0).then(|| sum / n as f64)
}

/// The standard deviation of an RGBA8 image's luma (0-255): 0 for a flat picture.
fn luma_spread(px: &[u8]) -> f64 {
    let l: Vec<f64> = px.chunks_exact(4).map(|p| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64).collect();
    if l.is_empty() {
        return 0.0;
    }
    let m = l.iter().sum::<f64>() / l.len() as f64;
    (l.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / l.len() as f64).sqrt()
}

/// The stripe-tail steps' view (the seahorse valley at 2e3x, direct), and how far they pan away
/// and back (complex units, a few view heights). ⚠A PAN and its reverse, not two jumps: they keep
/// the scale, so the frame that comes back is the same view to well under a pixel. Two jumps put
/// the first step at 1,959x and the last at 2,000x, because the first ran while the window was
/// still taking its size.
const STRIPE_TAIL_AT: (f64, f64) = (-0.743_643_887_037_158_7, 0.131_825_904_205_311_97);
const STRIPE_TAIL_PAN: f64 = 0.004;
/// The deep recolor steps' view: the coloring matrix's `mandelbrot-corpus07-1e30` (floatexp with
/// BLA, every pixel escapes; the point and cross traps there are two different colors), and its
/// pan, a few view heights as the stripe tail's is.
const TRAP_RECOLOR_AT: (&str, &str) =
    ("-1.178853950372678747911373866849720956148855", "0.1853420232408490265512092752061929308714979");
const TRAP_RECOLOR_LOG2MAG: f64 = 99.657_842_846_620_87; // log2(1e30)
const TRAP_RECOLOR_PAN: f64 = 7.5e-30;
/// The largest fingerprint distance between the toggled frame and the honest re-render that still
/// counts as the same picture. Calibrated 2026-11-08 on the RTX 3080, two runs each: fixed 0.0 and
/// 0.0, broken (no tail in the GPU key) 72.7 and 72.7. The minimap check's 9.5 sits far from both.
const STRIPE_TAIL_STALE_MAX: f64 = 9.5;

/// A `tip-*` step: the pointer rests on `spot`, under `method`, with "Normalize deep colors" and
/// "Always fit range" set to `boxes`, and the tooltip must read `says`.
#[derive(Clone, Copy, Debug)]
struct PanelTip {
    spot: crate::life_view::PanelSpot,
    method: crate::ColorMethod,
    boxes: (bool, bool),
    says: fn() -> String,
}

/// A live-render step: jump to a view and let the on-screen live path render it, then screenshot.
#[derive(Clone, Debug)]
struct LiveView {
    decades: f64, // log10 magnification
    expect: RenderMode,
}

/// A window-sizing step: resize the window, then capture the home view — validates layout and,
/// specifically, the bottom status bar's wrap behavior (and stability) at that width.
#[derive(Clone, Copy, Debug)]
struct WindowSize {
    w: f32,
    h: f32,
    /// Whether the status bar is expected to fit on ONE line at this width. Narrow windows are
    /// allowed to wrap to two (by design); a fixed reasonable width should not.
    expect_single_line: bool,
    /// What else this step does before it settles.
    action: WindowAction,
}

/// What a window step does beyond setting a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowAction {
    /// Just the resize.
    Resize,
    /// Maximize, then restore — checklist step 13. The frame after each must still be complete,
    /// which is what the per-step blank/layout checks already assert; what this adds is that the
    /// round trip happens at all and the layout survives it.
    MaximizeRestore,
    /// ~50 size changes in quick succession — checklist step 14. The failure it hunts is a crash
    /// or a wedged frame under resize churn, not a wrong pixel.
    RapidResize,
    /// Hide the control panel and show it again — checklist step 10. The canvas must reflow to
    /// use the space and the settings must be unchanged.
    TogglePanel,
}

#[derive(Clone, Debug)]
enum StepKind {
    Screen(Screen),
    Live(LiveView),
    Window(WindowSize),
}

#[derive(Clone, Debug)]
struct Step {
    name: String,
    kind: StepKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    Pass,
    Warn,
    Fail,
}

impl Verdict {
    fn tag(self) -> &'static str {
        match self {
            Verdict::Pass => "PASS",
            Verdict::Warn => "WARN",
            Verdict::Fail => "FAIL",
        }
    }
}

struct Check {
    name: String,
    verdict: Verdict,
    detail: String,
}

struct StepResult {
    name: String,
    kind: &'static str, // "screen" | "live"
    file: String,       // screenshot filename, or "" if none
    width: u32,
    height: u32,
    checks: Vec<Check>,
    // Live-render evidence (None for pure screens).
    mode: Option<String>,
    eff_iter: Option<u32>,
    orbit_len: Option<u32>,
    precision: Option<usize>,
    mag_log10: Option<f64>,
    frame_ms: Option<f64>,
    // Content-region image stats (center crop): mean luma, its stddev, non-empty luma buckets/32.
    mean_luma: f64,
    luma_stddev: f64,
    buckets: usize,
    /// A 16x16 luma thumbnail of the LEFT pane's area, so one step can be compared against the
    /// one before it. Whole-frame statistics are too coarse for that: two different fractals can
    /// share a mean and a spread, and the panel chrome dominates either way.
    left_fp: Vec<u8>,
    /// The same over the middle band (45–75% across), which the formula dialog — docked left —
    /// does not cover, so two formula steps can be told apart by their pictures.
    mid_fp: Vec<u8>,
    /// Whether view 0 held a tiled settle grid when this step was captured.
    ///
    /// ⭐Recorded so a check whose PRECONDITION is "a grid completed" can assert it rather than
    /// assume it. Written because the minimap-pan check first passed at meanD 0.0 on a view that
    /// never tiled at all — a clean, confident, meaningless zero.
    tiled: bool,
    /// In the pseudo-language: the text on screen that is not the English file's (no brackets),
    /// for `untranslated.txt`.
    untranslated: Vec<String>,
    /// What the method list said, at capture, a switch to each method would do (coloring plan B6).
    switch_costs: Vec<(crate::ColorMethod, crate::ui::method_list::SwitchCost)>,
    /// The method sheet's calculated cells at capture, with their texels (RGBA8) and size (B7).
    sheet_calculated: Vec<(crate::ui::method_sheet::SheetCell, Vec<u8>, [u32; 2])>,
    /// The Inside steps (B5): the view as its own coloring draws it (RGBA8) and its size, and what
    /// the Inside list said choosing the trap, and the basins (D4), would do.
    inside_view: Option<(Vec<u8>, [u32; 2])>,
    inside_trap_cost: Option<crate::ui::method_list::SwitchCost>,
    inside_basin_cost: Option<crate::ui::method_list::SwitchCost>,
    /// ...and the period (D3).
    inside_period_cost: Option<crate::ui::method_list::SwitchCost>,
    /// ...and the orbit's shape (§15).
    inside_shape_cost: Option<crate::ui::method_list::SwitchCost>,
    /// View 0's passes so far by reason (`Perf::gpu_ran_why`), at capture.
    ran_why: [u64; 7],
    /// View 0's iterations at capture (`Perf::last_eff_iter`): with automatic iterations the
    /// budget keeps moving after the first pictures, and each move is a pass (KEY) of its own.
    /// Every step's (`eff_iter` is the live steps' alone).
    iter_at_capture: u32,
    /// View 0's palette map at capture: the live window it is fitted to (`live_norm_window`, `None`
    /// for the classic map) and the map's cycle, offset and curve, so two steps whose pictures
    /// differ in color alone can be told apart from a stale frame (minimap-pan-verify, 2026-11-23).
    palette_map: (Option<(f32, f32)>, f32, f32, u32),
    /// The turned steps (R3): the live picture's mean luma difference from an export of its view.
    live_export_diff: Option<f64>,
    /// A formula slider's base step: an export of its view, its module's key, and the panel's width.
    slider_base: Option<(Vec<u8>, u64, f32)>,
    /// `extras-plain` and `extras-on` (stage B11): the view's canvas from the screenshot, its size,
    /// tagged "plain" or "on", for the later `extras-*` steps to hold theirs against.
    extras_canvas: Option<(&'static str, [u32; 2], Vec<u8>)>,
    /// Both views' passes so far that resumed a walk with no state (`Perf::walk_no_state`), and
    /// whether view 0's picture is a finished walk's, at capture.
    no_state: u64,
    walked: bool,
    /// What a frame of this screen costs: the frames seen while the step settled, its wall from its
    /// start to the capture (ms), the longest gap between two of its frames (ms), and the smoothed
    /// CPU time of a frame (`Perf::cpu_ms`) at the capture. Written to `report.json` for every step,
    /// so a change to what a frame builds (the hygiene round's stage 2, design/code-hygiene.md) is
    /// measured on the steps that hold that screen open.
    frames: u32,
    step_ms: f64,
    max_gap_ms: f64,
    cpu_ms: f64,
}

/// A 16x16 luma thumbnail of the left ~45% of the frame, vertically inset past the toolbar and
/// status bar. That region is the dual view's PARAMETER pane — the half the field report was
/// about — and cropping to it keeps the Julia pane and the chrome out of the comparison.
fn left_pane_fingerprint(px: &[egui::Color32], w: usize, h: usize) -> Vec<u8> {
    band_fingerprint(px, w, h, w / 40, (w * 45) / 100)
}

/// The same thumbnail over the columns `x0..x1`.
fn band_fingerprint(px: &[egui::Color32], w: usize, h: usize, x0: usize, x1: usize) -> Vec<u8> {
    let (y0, y1) = (h / 8, (h * 7) / 8);
    if x1 <= x0 + 16 || y1 <= y0 + 16 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(256);
    for ty in 0..16 {
        for tx in 0..16 {
            let sx = x0 + (x1 - x0) * tx / 16;
            let sy = y0 + (y1 - y0) * ty / 16;
            let c = px[sy * w + sx];
            out.push(
                ((0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) as u32)
                    .min(255) as u8,
            );
        }
    }
    out
}

/// Mean absolute difference between two fingerprints (255 when either is missing).
fn fp_distance(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 255.0;
    }
    a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum::<u64>() as f64
        / a.len() as f64
}

impl StepResult {
    /// Worst verdict across this step's checks.
    fn worst(&self) -> Verdict {
        self.checks.iter().fold(Verdict::Pass, |acc, c| match (acc, c.verdict) {
            (Verdict::Fail, _) | (_, Verdict::Fail) => Verdict::Fail,
            (Verdict::Warn, _) | (_, Verdict::Warn) => Verdict::Warn,
            _ => Verdict::Pass,
        })
    }
}

/// Per-step phase of the driver.
enum Phase {
    Setup,   // apply the step's mutation, then start settling
    Settle,  // let the frame(s) render/stabilize
    Shot,    // screenshot requested; poll input for the reply
    Done,    // walk finished; write the bundle and exit
}

pub(crate) struct UiTest {
    out_dir: PathBuf,
    steps: Vec<Step>,
    idx: usize,
    phase: Phase,
    results: Vec<StepResult>,
    // Timing gates for the current step (wall-clock, so deep live builds get enough time).
    step_start: Instant,
    /// Mouse-wheel events and button presses egui saw since the step started: input the walk did
    /// not send (it drives the pointer through `UiPointer`, never the wheel), such as a person's
    /// hand on the test window, tells a moved view from a wrong landing.
    input_seen: [u32; 2],
    settle_until: Instant,
    hard_until: Instant,
    /// A timed step's two windows (settle, hard cap), held until its key batches are all fed
    /// (`timed_after_keys`); `None` once they run.
    after_keys: Option<(u64, u64)>,
    gpu_name: Option<String>,
    // Status-bar height range observed across the current step's settle frames — a spread means the
    // bar wavered between one and two lines at a fixed width (a repaint storm).
    sb_min: f32,
    sb_max: f32,
    // Reference-orbit length last seen, and when it last changed — a live view screenshots only
    // once this stops growing AND no build is in flight (see the gate below; the length alone is
    // not enough, because the progressive build parks at the coarse cap while the full orbit is
    // still being computed). This is what makes a deep band land on the same resolved frame
    // regardless of how fast the machine builds it.
    ref_len_seen: u32,
    ref_changed_at: Instant,
    // When the render pipeline was last observed BUSY (grid pending or AA ramp mid-climb) for the
    // current step. A screen capture requires this to be a quiet period old: between settle stages
    // both pending flags read false for a frame while the next, sharper stage has not yet
    // dispatched, and a capture that fires in that gap lands on a mid-ramp frame — the
    // meanD-9.9-under-load minimap-pan false red (fixed population 0.0-2.2 against a 9.5 gate).
    quiet_since: Instant,
    /// The current step's settle frames, and how many of them the live view drew smaller than its
    /// panel (`trap-phase-animating`).
    frames_seen: u32,
    frames_shrunk: u32,
    /// Crash reports already on disk when the walk started. Anything not in this list at the end
    /// appeared DURING the run — which is the only version of "no crash reports" that means
    /// anything on a config dir that is not wiped.
    crashes_at_start: Vec<String>,
    /// Control-panel width measured during the toggle step's OPEN phase (`None` until then).
    panel_w: Option<f32>,
    /// A screenshot was requested this frame: read the text it shows once the frame is drawn
    /// (`uitest_note_text`, at the end of `update`).
    capture_text: bool,
    /// The text the captured frame painted, and the screen it was painted on.
    text_items: Option<(egui::Rect, Vec<crate::harness::text_layout::TextItem>)>,
    /// On the captured frame, whether the live panel's kept static layer belonged to the font
    /// atlas in use (`None`: the panel was closed). Its text is meshes, not text shapes, so the
    /// text checks cannot see it.
    panel_atlas: Option<bool>,
    /// The longest gap between two harness ticks (= frames) in the current step, and the last
    /// tick — a frozen frame shows here whatever froze it.
    max_gap_ms: f64,
    last_tick: Instant,
    /// Whether the session BEFORE this one left its unclean-exit marker armed — i.e. it did not
    /// shut down through `crate::exit`. Read at construction, because reporting clears the marker.
    prev_unclean: bool,
    /// What the PREVIOUS walk in this profile left behind: `Some(true)` = it finished and wrote
    /// its own completion marker, `Some(false)` = it started and never finished, `None` = there
    /// was no previous walk.
    ///
    /// ⚠The app's general unclean-exit marker cannot answer this on its own: its absence means
    /// either "exited cleanly" or "never ran", and `--uitest` suppresses the session autosave, so
    /// there is no session file to tell the two apart either. A marker owned by the harness is
    /// unambiguous — and it is the only way a harness can testify about its OWN exit.
    prev_walk_clean: Option<bool>,
    /// The language the walk was in before the live-panel-language step switched it: the next
    /// step's setup switches back.
    restore_language: Option<String>,
    /// The palette the walk showed before the palette-dropdown step picked one to show selected:
    /// the next step's setup puts it back, so no later screenshot is in that step's colors.
    restore_palette: Option<usize>,
    /// The frame record's next sequence number when the pan-drag step queued its drag: the check
    /// reads the records from here (`frame_record::since`).
    pan_rec_from: u64,
    /// The view before a turned step's gesture (its drag or click), for its check.
    turned_before: Option<crate::Viewport>,
    /// A `formula-value*` step: the value still to apply once the first one's picture is
    /// finished, then an export of that picture.
    second_value: Option<f64>,
    first_export: Option<Vec<u8>>,
    /// `dual-close-mid-pass` and `dual-reopen`: the frame the step began, and, once its pane has
    /// closed, the frame it closed, that pass's frame, and how often the fallback had turned on by
    /// then (for `dual-reopen`, by the time that step began).
    pane_step: u64,
    pane_closed: Option<(u64, u64, u32)>,
    /// The iterations (automatic or not, and how many) and anti-aliasing before those two steps: the
    /// next step's setup puts them back.
    restore_render: Option<(bool, u32, u32)>,
    /// A `tour-values-*` step: its tour, until it starts (once an export of its first picture is
    /// made), and what it saw while it played.
    tour_text: Option<String>,
    tour_seen: Option<TourSeen>,
    /// A `formula-slider-*long` step: its drag has not begun (it waits for the first picture too).
    long_drag: bool,
}

/// Where a walk records that it started, and then that it finished.
fn walk_marker_path() -> Option<std::path::PathBuf> {
    crate::diag::logs_dir().map(|d| d.join("uitest-last-walk.txt"))
}

// The canonical Seahorse-Valley deep-zoom point, to ~33 digits — self-similar structure from the
// surface down past ~1e30×, so every live band below lands on real detail, not empty space.
const LIVE_CX: &str = "-0.743643887037158704752191506114774";
const LIVE_CY: &str = "0.131825904205311970493132056385139";

impl UiTest {
    /// Build the harness. `out_base` is an optional base directory (`--uitest DIR`); otherwise the
    /// `$FRACTADYNE_SHARE/uitest` is preferred, else `logs/`. A timestamped run folder is created under it.
    pub(crate) fn new(out_base: Option<PathBuf>) -> Self {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let stamp = crate::FractadyneApp::file_stamp(secs);
        let base = out_base.unwrap_or_else(default_out_base);
        let out_dir = base.join(format!("uitest-{stamp}"));
        // Every message text handed out from here on, so the text-layout check knows the
        // interface's own text in any language.
        crate::i18n::record_texts();
        // Create it up front — screenshots are written during the walk, long before `uitest_finish`.
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("--uitest: could not create {}: {e}", out_dir.display());
        }

        // `FRACTADYNE_UITEST_ONLY=formula,welcome`: only the steps whose names contain one of these
        // (a quick re-run of the screens a change touches; the full walk is the gate). Without it, all
        // but the named-only ones (`step_wanted`).
        let mut steps = build_steps();
        let only = std::env::var("FRACTADYNE_UITEST_ONLY").ok();
        steps.retain(|s| step_wanted(&s.name, only.as_deref()));

        Self {
            out_dir,
            steps,
            idx: 0,
            phase: Phase::Setup,
            results: Vec::new(),
            step_start: Instant::now(),
            input_seen: [0, 0],
            settle_until: Instant::now(),
            hard_until: Instant::now(),
            after_keys: None,
            gpu_name: None,
            sb_min: f32::INFINITY,
            sb_max: 0.0,
            ref_len_seen: 0,
            ref_changed_at: Instant::now(),
            frames_seen: 0,
            frames_shrunk: 0,
            quiet_since: Instant::now(),
            crashes_at_start: crate::diag::crash_report_names(),
            panel_w: None,
            capture_text: false,
            text_items: None,
            panel_atlas: None,
            max_gap_ms: 0.0,
            last_tick: Instant::now(),
            prev_unclean: crate::diag::previous_session_unclean(),
            prev_walk_clean: {
                // Read the previous walk's verdict, then claim the marker for this one.
                let prev = walk_marker_path()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .map(|t| t.trim() == "finished");
                if let Some(p) = walk_marker_path() {
                    if let Some(parent) = p.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(&p, "started");
                }
                prev
            },
            restore_language: None,
            restore_palette: None,
            pan_rec_from: 0,
            turned_before: None,
            second_value: None,
            first_export: None,
            pane_step: 0,
            pane_closed: None,
            restore_render: None,
            tour_text: None,
            tour_seen: None,
            long_drag: false,
        }
    }
}

/// `--juliadive [DIR]` — dev harness for the DUAL-VIEW JULIA motion path (reported 2026-08-13:
/// blockiness + a center artifact while zooming the Julia panel). Boots into dual view with a
/// pinned spiral `c` and the reporter's settings (explicit 2000 iterations, prefer-detail on),
/// then zooms the Julia viewport in-app at ~2 octaves/s to ~2^11 (≈2000×), screenshotting every
/// octave IN MOTION plus a stopped and a settled frame. In-app because synthetic OS input
/// (wheel/focus routing) proved unreliable; this drives the same viewport + interaction stamps
/// the real wheel path does.
pub(crate) struct JuliaDive {
    out_dir: PathBuf,
    frame: u64,
    /// Next log2-magnification at which to take an in-motion screenshot.
    next_shot_l2: f64,
    /// A screenshot request is in flight (the reply arrives as `Event::Screenshot` next frame).
    pending: Option<String>,
    /// Set when the target depth is reached: the settle clock for the final two shots.
    stopped_at: Option<Instant>,
    settled_shot_done: bool,
    /// `--juliadive-keep`: dive the LOADED session's Julia panel (its c, center, depth and
    /// settings) instead of the reporter's boundary setup — a crossing where a user met it.
    keep: bool,
    /// `--juliadive-to-l2`: the depth the dive stops at (default 15, ≈ 32,000×).
    to_l2: f64,
    /// `--juliadive-rate`: octaves per second (default 2).
    rate: f64,
    /// `--juliadive-settle-s`: seconds from the stop to the settled shot and the exit (default 3).
    settle_s: f64,
}

impl JuliaDive {
    pub(crate) fn new(out_base: Option<PathBuf>) -> Self {
        let base = out_base.unwrap_or_else(|| PathBuf::from("logs"));
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let out_dir = base.join(format!("juliadive-{}", crate::FractadyneApp::file_stamp(secs)));
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("--juliadive: could not create {}: {e}", out_dir.display());
        }
        Self {
            out_dir,
            frame: 0,
            next_shot_l2: 3.0,
            pending: None,
            stopped_at: None,
            settled_shot_done: false,
            keep: false,
            to_l2: 15.0,
            rate: 2.0,
            settle_s: 3.0,
        }
    }

    /// The dive's options (`--juliadive-keep`, `-to-l2`, `-rate`, `-settle-s`); `None` keeps a default.
    pub(crate) fn with_opts(mut self, keep: bool, to_l2: Option<f64>, rate: Option<f64>, settle_s: Option<f64>) -> Self {
        self.keep = keep;
        self.to_l2 = to_l2.filter(|v| v.is_finite()).unwrap_or(self.to_l2);
        self.rate = rate.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(self.rate);
        self.settle_s = settle_s.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(self.settle_s);
        self
    }
}

/// `--dualsettle [DIR]` — dev harness for the field report of 2026-09-04: in dual view,
/// after moving the cursor over the Mandelbrot pane (which drives the Julia `c` live), the
/// Julia pane sometimes stays BLURRY (a reduced-resolution stage, upscaled) or lands on a
/// flat plane instead of settling to full quality. This drives the EXACT live path — the
/// same `julia_c` assignment, `settle_t[1]` stamp, `ref_cache[1]` clear and repaint the
/// cursor hover performs (`ui/central.rs`) — through a few seconds of c-motion shaped like
/// a user tracing the boundary, then goes idle and screenshots the settled state at fixed
/// times, so the capture can be compared against what "settled" should mean.
pub(crate) struct DualSettle {
    out_dir: PathBuf,
    frame: u64,
    started: Option<Instant>,
    /// Set when the c-motion phase ends: the settle clock for the timed shots.
    stopped_at: Option<Instant>,
    /// Which timed settled shots (seconds after stop) have been taken.
    shots_done: u32,
    pending: Option<String>,
}

impl DualSettle {
    pub(crate) fn new(out_base: Option<PathBuf>) -> Self {
        let base = out_base.unwrap_or_else(|| PathBuf::from("logs"));
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let out_dir = base.join(format!("dualsettle-{}", crate::FractadyneApp::file_stamp(secs)));
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("--dualsettle: could not create {}: {e}", out_dir.display());
        }
        Self { out_dir, frame: 0, started: None, stopped_at: None, shots_done: 0, pending: None }
    }
}

impl FractadyneApp {
    pub(crate) fn dualsettle_frame(&mut self, ctx: &egui::Context) {
        const MOTION_S: f64 = 3.0; // c-motion phase length
        const SHOT_AT_S: [f64; 3] = [1.0, 4.0, 10.0]; // settled shots, seconds after stop
        let Some(ds) = self.harness.dualsettle.as_mut() else { return };
        ds.frame += 1;
        let first = ds.frame == 1;
        if first {
            // The reporter's shape (2026-09-04 screenshot): dual view, UNPINNED c (the cursor
            // drives it), auto-iter with a high base, 2x AA, the Mandelbrot pane at ~82x on a
            // boundary region so the driven c values cross dense structure.
            self.dual = true;
            self.julia_pin = None;
            self.render_cfg.auto_iter = true;
            self.render_cfg.max_iter = 1_500_000;
            self.render_cfg.aa = 2;
            // Start SHALLOW; the motion phase performs the reporter's 100x click-zoom jump
            // onto this center (their panel: click-to-zoom on, factor 100x, M ~82x).
            self.viewport.set_center_mag(
                fractadyne_core::BigFloat::from_f64(-0.032_98, 64),
                fractadyne_core::BigFloat::from_f64(0.772_92, 64),
                1.0,
            );
            self.julia_viewport.reset();
            self.invalidate_refs();
            self.harness.dualsettle.as_mut().unwrap().started = Some(Instant::now());
            ctx.request_repaint();
            return;
        }
        // Harvest a pending screenshot reply (same shape as --juliadive).
        if let Some(name) = self.harness.dualsettle.as_ref().and_then(|d| d.pending.clone()) {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
                for px in &image.pixels {
                    bytes.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                }
                let ds = self.harness.dualsettle.as_mut().unwrap();
                let path = ds.out_dir.join(&name);
                if let Err(e) = fractadyne_export::write_png_rgba8(&path, w, h, &bytes, None) {
                    eprintln!("--dualsettle: write {name}: {e}");
                } else {
                    println!("--dualsettle: {name}");
                }
                let last = ds.shots_done as usize >= SHOT_AT_S.len();
                ds.pending = None;
                if last {
                    println!("--dualsettle: done -> {}", ds.out_dir.display());
                    crate::exit(0);
                }
            } else {
                ctx.request_repaint();
                return;
            }
        }
        let ds = self.harness.dualsettle.as_ref().unwrap();
        let t = ds.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        if ds.stopped_at.is_none() {
            if t < MOTION_S {
                // Trace an arc across the M pane's complex plane — the live-hover path,
                // VERBATIM (ui/central.rs): assign c, stamp view 1's interaction, drop the
                // Julia reference point, schedule the repaint. This is the real actuator,
                // not a copy of it.
                let ph = t * 2.2;
                // ⚠The c-arc crosses INTERIOR c values on purpose (the 2026-09-04 log: the
                // lethal band fired with c ≈ −0.050+0.631i, where the Julia set has large
                // interior basins — every interior pixel runs the FULL iteration ask, which
                // is what makes a shallow Julia frame cost seconds under a 1.5M base).
                let coord = egui::vec2(
                    (-0.050_25 + 0.012 * ph.cos()) as f32,
                    (0.630_56 + 0.012 * ph.sin()) as f32,
                );
                self.julia_c = (coord.x as f64, coord.y as f64);
                self.pointer.settle_t[1] = ctx.input(|i| i.time);
                self.ref_cache[1].ref_pt = None;
                // The reporter's other gesture (their panel: click-to-zoom, factor 100x): one
                // big M-pane jump mid-motion — a drastic simultaneous view change on BOTH
                // panes (new M frame AND new c), which is the heavy case a gentle c-arc
                // never exercises. Same actuator the click path uses: zoom_at + the view-0
                // interaction stamp.
                if t >= 1.0 && self.viewport.log2_magnification() < 3.0 {
                    let (w, h) = (self.viewport.width_px, self.viewport.height_px);
                    self.viewport.zoom_at(w * 0.5, h * 0.5, 0.01);
                    self.pointer.settle_t[0] = ctx.input(|i| i.time);
                }
                self.schedule_repaint(ctx);
            } else {
                self.harness.dualsettle.as_mut().unwrap().stopped_at = Some(Instant::now());
                println!("--dualsettle: motion stopped, watching the settle");
            }
            ctx.request_repaint();
            return;
        }
        let since = ds.stopped_at.map_or(0.0, |s| s.elapsed().as_secs_f64());
        let n = ds.shots_done as usize;
        if n < SHOT_AT_S.len() && since >= SHOT_AT_S[n] && ds.pending.is_none() {
            let name = format!("settled-{:04.1}s.png", SHOT_AT_S[n]);
            let ds = self.harness.dualsettle.as_mut().unwrap();
            ds.pending = Some(name.clone());
            ds.shots_done += 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        // Keep the clock observable even if nothing else repaints — the defect under test is
        // precisely "the settle stops being driven", so the harness must not mask it by
        // repainting every frame: request only at shot boundaries plus a slow heartbeat.
        crate::diag::repaint_after(ctx, std::time::Duration::from_millis(250));
    }

    pub(crate) fn juliadive_frame(&mut self, ctx: &egui::Context) {
        // Default ≈ 32,000× — crosses PERT_JULIA_THRESHOLD (1e2) and 1e4.
        let Some(jd) = self.harness.juliadive.as_mut() else { return };
        let (target_l2, octaves_per_s) = (jd.to_l2, jd.rate);
        jd.frame += 1;
        if jd.frame == 1 && jd.keep {
            // The loaded session's dual view as it was, its c pinned so the cursor cannot move it;
            // in-motion shots from the next whole octave.
            jd.next_shot_l2 = self.julia_viewport.log2_magnification().floor() + 1.0;
            self.dual = true;
            self.julia_pin = Some(self.julia_c);
            ctx.request_repaint();
            return;
        }
        if jd.frame == 1 {
            // The reporter's setup: dual view, a BOUNDARY Julia c (dense structure at every
            // depth — a bulb-interior c goes smooth by ~1000× and hides resolution artifacts),
            // PINNED so the cursor is irrelevant, explicit 2000 iterations, prefer-detail on.
            self.dual = true;
            self.julia_c = (-0.743643887037158, 0.131825904205311);
            self.julia_pin = Some(self.julia_c);
            self.render_cfg.max_iter = 2000;
            self.render_cfg.auto_iter = false;
            self.render_cfg.prefer_detail = true;
            self.julia_viewport.reset();
            self.julia_viewport.center_x = fractadyne_core::BigFloat::from_f64(0.0, 64);
            self.julia_viewport.center_y = fractadyne_core::BigFloat::from_f64(0.0, 64);
            self.invalidate_refs();
            ctx.request_repaint();
            return;
        }
        // Harvest a pending screenshot reply.
        if let Some(name) = self.harness.juliadive.as_ref().and_then(|j| j.pending.clone()) {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
                for px in &image.pixels {
                    bytes.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                }
                let jd = self.harness.juliadive.as_mut().unwrap();
                let path = jd.out_dir.join(&name);
                if let Err(e) = fractadyne_export::write_png_rgba8(&path, w, h, &bytes, None) {
                    eprintln!("--juliadive: write {name}: {e}");
                } else {
                    println!("--juliadive: {name}");
                }
                let was_settled = name.starts_with("settled");
                jd.pending = None;
                if was_settled {
                    println!("--juliadive: done → {}", jd.out_dir.display());
                    crate::exit(0);
                }
            } else {
                ctx.request_repaint();
                return; // wait for the reply before advancing the zoom (shot = one moment)
            }
        }
        let l2 = self.julia_viewport.log2_magnification();
        let jd = self.harness.juliadive.as_mut().unwrap();
        if jd.stopped_at.is_none() {
            if l2 < target_l2 {
                // Zoom about the Julia panel center, with the same interaction stamp the real
                // wheel/Space path applies (settle_t[1] ⇒ view 1 is "interacting").
                let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1);
                let factor = (-(octaves_per_s * std::f64::consts::LN_2) * dt).exp();
                let (w, h) = (self.julia_viewport.width_px, self.julia_viewport.height_px);
                self.julia_viewport.zoom_at(w * 0.5, h * 0.5, factor);
                self.pointer.settle_t[1] = ctx.input(|i| i.time);
                let jd = self.harness.juliadive.as_mut().unwrap();
                if l2 >= jd.next_shot_l2 && jd.pending.is_none() {
                    let name = format!("mid-l2-{:04.1}.png", l2);
                    jd.pending = Some(name);
                    jd.next_shot_l2 += 1.0;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                }
            } else {
                jd.stopped_at = Some(Instant::now());
                jd.pending = Some("stopped.png".into());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        } else if !jd.settled_shot_done
            && jd.pending.is_none()
            && jd.stopped_at.is_some_and(|t| t.elapsed().as_secs_f64() > jd.settle_s)
        {
            jd.settled_shot_done = true;
            jd.pending = Some("settled.png".into());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint();
    }
}

/// Default staging base: `$FRACTADYNE_SHARE/uitest` when that variable names a directory (a
/// mounted file share the dev box reads directly), else the repo/cwd `logs/` dir.
fn default_out_base() -> PathBuf {
    match std::env::var_os("FRACTADYNE_SHARE").map(PathBuf::from) {
        Some(share) if share.is_dir() => share.join("uitest"),
        _ => PathBuf::from("logs"),
    }
}

/// The scripted walk: every UI screen, then the live-render bands (one per RenderMode).
fn build_steps() -> Vec<Step> {
    use crate::life_view::PanelSpot;
    use crate::ColorMethod;
    let screen = |name: &str, s: Screen| Step { name: name.to_string(), kind: StepKind::Screen(s) };
    let tip = |name: &str, spot: PanelSpot, method: ColorMethod, boxes: (bool, bool), says: fn() -> String| {
        screen(name, Screen::PanelTip(PanelTip { spot, method, boxes, says }))
    };
    let live = |name: &str, decades: f64| Step {
        name: name.to_string(),
        // Mode is whatever the app itself would pick at this depth — asserted, not forced.
        kind: StepKind::Live(LiveView { decades, expect: RenderMode::select(true, false, 10f64.powf(decades)) }),
    };
    vec![
        // --- UI screens ---
        screen("home", Screen::Home),
        screen("right-panel", Screen::RightPanel),
        screen("settings-window", Screen::Settings),
        screen("minimap", Screen::Minimap),
        screen("help", Screen::Help),
        screen("help-expressions", Screen::HelpExpressions),
        screen("help-masses", Screen::HelpMasses),
        screen("help-acknowledgments", Screen::HelpAcknowledgments),
        screen("welcome", Screen::Welcome),
        screen("second-device-prompt", Screen::SecondDevicePrompt),
        screen("iteration-quarantine", Screen::IterationQuarantine),
        screen("bookmarks", Screen::Bookmarks),
        screen("benchmark-config", Screen::BenchConfig),
        screen("benchmark-results", Screen::BenchResults),
        screen("gallery", Screen::Gallery),
        screen("goto", Screen::Goto),
        screen("goto-error", Screen::GotoError),
        screen("snapshot-choice", Screen::SnapshotChoice),
        screen("backend-notice", Screen::BackendNotice),
        screen("snapshot-screen", Screen::SnapshotScreen),
        screen("misiurewicz-explorer", Screen::MisiurewiczExplorer),
        screen("misiurewicz-jump", Screen::MisiurewiczJump),
        screen("share", Screen::Share),
        screen("report-issue", Screen::Report),
        screen("diagnostics", Screen::Diagnostics),
        screen("export", Screen::Export),
        screen("export-jpg", Screen::ExportJpg),
        screen("export-avif", Screen::ExportAvif),
        screen("export-gif", Screen::ExportGif),
        screen("script-to-view", Screen::ScriptExport),
        screen("tour-render", Screen::TourRender),
        screen("zoom-video", Screen::ZoomVideo),
        screen("zoom-video-refused", Screen::ZoomVideoRefused),
        screen("zoom-video-about", Screen::ZoomVideoAbout),
        screen("zoom-video-stats", Screen::ZoomVideoStats),
        screen("zoom-video-period", Screen::ZoomVideoPeriod),
        screen("zoom-video-angle", Screen::ZoomVideoAngle),
        screen("farm-client", Screen::FarmClient),
        screen("farm-client-gpus", Screen::FarmClientGpus),
        screen("farm-client-find", Screen::FarmClientFind),
        screen("farm-controller", Screen::FarmController),
        screen("farm-controller-zoom", Screen::FarmControllerZoom),
        screen("farm-controller-zoom-assembling", Screen::FarmControllerZoomAssembling),
        screen("reset-confirm", Screen::ResetConfirm),
        screen("txt-choice", Screen::TxtChoice),
        screen("txt-unreadable", Screen::TxtUnreadable),
        screen("reference-cache", Screen::OrbitCache),
        screen("languages", Screen::Languages),
        screen("notice", Screen::Notice),
        screen("speed-notice", Screen::SpeedNotice),
        screen("export-notice", Screen::ExportNotice),
        screen("palette-editor", Screen::PaletteEditor),
        screen("palette-editor-ring", Screen::PaletteEditorRing),
        screen("color-picker", Screen::ColorPicker),
        screen("formula", Screen::Formula),
        screen("formula-error", Screen::FormulaError),
        screen("formula-functions", Screen::FormulaFunctions),
        screen("formula-apply-async", Screen::FormulaApplyAsync),
        screen("formula-parens", Screen::FormulaParens),
        screen("formula-complete", Screen::FormulaComplete),
        screen("textbook-specimen", Screen::TextbookSpecimen),
        screen("formula-textbook", Screen::FormulaTextbook),
        screen("formula-textbook-caret", Screen::FormulaTextbookCaret),
        screen("formula-textbook-select", Screen::FormulaTextbookSelect),
        screen("formula-textbook-complete", Screen::FormulaTextbookComplete),
        screen("formula-respell", Screen::FormulaRespell),
        screen("formula-library", Screen::FormulaLibrary),
        screen("formula-library-typeset", Screen::FormulaLibraryTypeset),
        screen("formula-collection", Screen::FormulaCollection),
        screen("formula-collection-applied", Screen::FormulaCollectionApplied),
        screen("formula-classic-applied", Screen::FormulaClassicApplied),
        screen("formula-library-frm", Screen::FormulaLibraryFrm),
        screen("formula-library-filtered", Screen::FormulaLibraryFiltered),
        screen("fractal-dropdown", Screen::FractalDropdown),
        screen("palette-dropdown", Screen::PaletteDropdown),
        screen("palette-preview", Screen::PalettePreview),
        screen("palette-preview-revert", Screen::PalettePreviewRevert),
        screen("palette-edit-current", Screen::PaletteEditCurrent),
        screen("palette-edit-cancel", Screen::PaletteEditCancel),
        // After the preview steps: it leaves the list scrolled down, egui keeps a list's scroll, and
        // palette-preview's pointer, aimed at Ice near the top, would find Ice out of view.
        screen("palette-dropdown-holidays", Screen::PaletteDropdownHolidays),
        screen("palette-dropdown-collections", Screen::PaletteDropdownCollections),
        screen("palette-browser", Screen::PaletteBrowser),
        screen("palette-browser-tags", Screen::PaletteBrowserTags),
        // The command palette (design/command-palette.md §6). ⚠After the fractal and palette
        // dropdowns: its list hands out every fractal's name, and the text check counts a painted
        // text as the interface's own once it holds a text handed out earlier in the walk, so before
        // them it turned the formula library's descriptions (data, cut on purpose) into interface
        // text cut to fit.
        screen("palette-open", Screen::PaletteOpen),
        screen("palette-find", Screen::PaletteFind),
        screen("palette-run", Screen::PaletteRun),
        screen("palette-unavailable", Screen::PaletteUnavailable),
        screen("palette-language", Screen::PaletteLanguage),
        screen("palette-english", Screen::PaletteEnglish),
        screen("palette-reveal", Screen::PaletteReveal),
        screen("palette-reveal-instead", Screen::PaletteRevealInstead),
        screen("palette-flip", Screen::PaletteFlip),
        screen("panel-sections-kept", Screen::PanelSectionsKept),
        screen("palette-reveal-autozoom", Screen::PaletteRevealAutozoom),
        screen("palette-reveal-settings", Screen::PaletteRevealSettings),
        screen("palette-reveal-export", Screen::PaletteRevealExport),
        screen("palette-reveal-overlay", Screen::PaletteRevealOverlay),
        screen("palette-reveal-speed", Screen::PaletteRevealSpeed),
        screen("animation-speeds", Screen::AnimationSpeeds),
        screen("animating-pause", Screen::AnimatingPause),
        screen("animating-resume", Screen::AnimatingResume),
        screen("animating-masses", Screen::AnimatingMasses),
        screen("animating-life", Screen::AnimatingLife),
        screen("extras-plain", Screen::ExtrasPlain),
        screen("extras-on", Screen::ExtrasOn),
        screen("extras-off", Screen::ExtrasOff),
        screen("extras-back-on", Screen::ExtrasBackOn),
        screen("extras-animations", Screen::ExtrasAnimations),
        screen("extras-life", Screen::ExtrasLife),
        screen("extras-dropped", Screen::ExtrasDropped),
        screen("extras-palette", Screen::ExtrasPalette),
        screen("menu-file", Screen::Menu(0)),
        screen("menu-fractal", Screen::Menu(1)),
        screen("menu-view", Screen::Menu(2)),
        screen("menu-color", Screen::Menu(3)),
        screen("menu-tools", Screen::Menu(4)),
        screen("menu-navigate", Screen::Menu(5)),
        screen("menu-help", Screen::Menu(6)),
        screen("menu-switch", Screen::MenuSwitch),
        screen("menu-command", Screen::MenuCommand),
        screen("life-draw", Screen::LifeDraw),
        screen("life-auto-zoom", Screen::LifeAutoZoom),
        screen("lsystem", Screen::LSystem),
        screen("lsystem-draw-on", Screen::LSystemDrawOn),
        // --- live render, one per mode (Direct <1e4, Df32Pert <1e28, Floatexp ≥1e28) ---
        // The live-render panel over a deep view: here, among the deep steps, because the view it
        // leaves behind (1e30×) is what every following step would otherwise inherit.
        screen("live-panel-strip", Screen::LivePanelStrip),
        screen("live-panel", Screen::LivePanel),
        screen("live-panel-full", Screen::LivePanelFull),
        screen("live-panel-help", Screen::LivePanelHelp),
        screen("live-panel-language", Screen::LivePanelLanguage),
        live("live-direct-1e2", 2.0),
        live("live-df32-1e6", 6.0),
        live("live-df32-1e12", 12.0),
        screen("palette-browser-deep", Screen::PaletteBrowserDeep),
        live("live-floatexp-1e30", 30.0),
        // --- window sizing: the status bar wraps to a 2nd line when narrow (by design) but must
        //     stay stable at a fixed width (a waver between one and two lines = a repaint storm) ---
        Step {
            name: "window-wide".into(),
            kind: StepKind::Window(WindowSize {
                w: 1500.0, h: 850.0, expect_single_line: true, action: WindowAction::Resize,
            }),
        },
        Step {
            name: "window-medium".into(),
            // Not asserted single-line: the wrap threshold is content- and DPI-dependent, so this
            // width just reports its line count. The load-bearing check is height STABILITY.
            kind: StepKind::Window(WindowSize {
                w: 1100.0, h: 800.0, expect_single_line: false, action: WindowAction::Resize,
            }),
        },
        Step {
            name: "window-narrow".into(),
            kind: StepKind::Window(WindowSize {
                w: 680.0, h: 780.0, expect_single_line: false, action: WindowAction::Resize,
            }),
        },
        Step {
            name: "window-maximize-restore".into(),
            kind: StepKind::Window(WindowSize {
                w: 1280.0, h: 800.0, expect_single_line: false, action: WindowAction::MaximizeRestore,
            }),
        },
        Step {
            name: "window-rapid-resize".into(),
            kind: StepKind::Window(WindowSize {
                w: 1280.0, h: 800.0, expect_single_line: false, action: WindowAction::RapidResize,
            }),
        },
        // LAST, and deliberately so: this pair adopts the REPORTER'S settings (an explicit
        // iteration count, 2x AA) rather than the harness defaults, and those leaked forward the
        // first time it was written — the deep live step became heavy enough to miss its
        // screenshot timeout. Nothing follows them now, so nothing can inherit them.
        // Adjacent and in this order: the second step's check compares against the first's image.
        Step {
            name: "panel-toggle".into(),
            kind: StepKind::Window(WindowSize {
                w: 1280.0, h: 800.0, expect_single_line: false, action: WindowAction::TogglePanel,
            }),
        },
        screen("dual-formula-a", Screen::DualFormulaA),
        screen("dual-formula-b", Screen::DualFormulaB),
        screen("minimap-base", Screen::MinimapBase),
        screen("minimap-pan", Screen::MinimapPan),
        screen("minimap-pan-verify", Screen::MinimapPanVerify),
        // Here, not last: they leave the Julia pane's last frame at 8x, and the single-view steps
        // after them never redraw it, so palette-browser-dual turns the dual view back on and draws
        // the pane's thumbnails from that 8x texture. Until the thumbnails read at most 2×2 samples a
        // pixel (`atlas_tap_stride`) that was ~2e9 colorings, two ~1 s frames and a `budget-blind`
        // log-check failure in every walk (4 of 4, 2026-11-13..15). The walk is what catches it.
        screen("pan-drag-base", Screen::PanDragBase),
        screen("pan-drag", Screen::PanDrag),
        screen("stripe-tail-off", Screen::StripeTailOff),
        screen("stripe-tail-toggle", Screen::StripeTailToggle),
        screen("stripe-tail-away", Screen::StripeTailAway),
        screen("stripe-tail-on", Screen::StripeTailOn),
        screen("distance-recolor-smooth", Screen::DistanceRecolorSmooth),
        screen("distance-recolor-switch", Screen::DistanceRecolorSwitch),
        screen("distance-recolor-away", Screen::DistanceRecolorAway),
        screen("distance-recolor-on", Screen::DistanceRecolorOn),
        screen("fringe-recolors", Screen::FringeRecolors),
        screen("trap-recolor-stripe", Screen::TrapRecolorStripe),
        screen("trap-recolor-shape", Screen::TrapRecolorShape),
        screen("trap-recolor-switch", Screen::TrapRecolorSwitch),
        screen("trap-recolor-away", Screen::TrapRecolorAway),
        screen("trap-recolor-on", Screen::TrapRecolorOn),
        screen("trap-recolor-point", Screen::TrapRecolorPoint),
        screen("no-derivative", Screen::NoDerivative),
        screen("no-statistics", Screen::NoStatistics),
        // Before method-list, which puts the single view back: the dual view would otherwise stay
        // on for every step after.
        screen("palette-browser-dual", Screen::PaletteBrowserDual),
        screen("palette-browser-dual-julia", Screen::PaletteBrowserDualJulia),
        screen("autopilot-dual-tooltip", Screen::AutopilotDualTooltip),
        screen("method-list", Screen::MethodList),
        screen("method-list-no-derivative", Screen::MethodListNoDerivative),
        screen("method-tooltip-recalculates", Screen::MethodTooltipRecalculates),
        screen("method-tooltip-recolors", Screen::MethodTooltipRecolors),
        screen("method-cost-stripe", Screen::MethodCostStripe),
        screen("method-cost-trap", Screen::MethodCostTrap),
        screen("method-cost-smooth", Screen::MethodCostSmooth),
        screen("method-cost-distance", Screen::MethodCostDistance),
        screen("method-cost-df32-stripe", Screen::MethodCostDf32Stripe),
        screen("method-cost-df32-trap", Screen::MethodCostDf32Trap),
        screen("method-sheet", Screen::MethodSheet),
        screen("method-sheet-calculated", Screen::MethodSheetCalculated),
        screen("method-sheet-deep", Screen::MethodSheetDeep),
        screen("method-sheet-deep-triangle", Screen::MethodSheetDeepTriangle),
        screen("method-sheet-preview", Screen::MethodSheetPreview),
        screen("method-sheet-preview-render", Screen::MethodSheetPreviewRender),
        screen("method-sheet-preview-revert", Screen::MethodSheetPreviewRevert),
        screen("method-sheet-deep-priced", Screen::MethodSheetDeepPriced),
        screen("method-sheet-deep-asked", Screen::MethodSheetDeepAsked),
        screen("method-sheet-deep-asked-done", Screen::MethodSheetDeepAskedDone),
        screen("method-sheet-deep-rest", Screen::MethodSheetDeepRest),
        // Here because the step after sets its own iterations. Before method-sheet, their large
        // count let its automatic one climb on past 5,000, each change starting the sheet over: on
        // an RTX 3070 it had calculated 2 of its 15 cells by the cap, where it had 12 (2026-11-29).
        screen("walk-back-smooth", Screen::WalkBackSmooth),
        screen("walk-back-trap", Screen::WalkBackTrap),
        screen("walk-back-again", Screen::WalkBackAgain),
        screen("inside-solid", Screen::InsideSolid),
        screen("inside-color", Screen::InsideColor),
        screen("inside-trap", Screen::InsideTrap),
        screen("inside-palette", Screen::InsidePalette),
        screen("inside-fit", Screen::InsideFit),
        screen("inside-solid-under-trap", Screen::InsideSolidUnderTrap),
        screen("inside-palette-browser", Screen::InsidePaletteBrowser),
        screen("basin-solid", Screen::BasinSolid),
        screen("basin", Screen::Basin),
        screen("basin-plane", Screen::BasinPlane),
        screen("period-solid", Screen::PeriodSolid),
        screen("period", Screen::Period),
        screen("period-trap", Screen::PeriodTrap),
        screen("period-distance", Screen::PeriodDistance),
        screen("orbit-shape-spike", Screen::OrbitShapeSpike),
        screen("orbit-shape-area", Screen::OrbitShapeArea),
        screen("orbit-shape-tail", Screen::OrbitShapeTail),
        screen("inside-shape-solid", Screen::InsideShapeSolid),
        screen("inside-shape", Screen::InsideShape),
        screen("palette-aa-base", Screen::PaletteAaBase),
        screen("palette-aa", Screen::PaletteAa),
        screen("palette-adjust", Screen::PaletteAdjust),
        screen("palette-oklab", Screen::PaletteOklab),
        screen("palette-scale-linear", Screen::PaletteScaleLinear),
        screen("palette-scale", Screen::PaletteScale),
        screen("palette-wrap-steps", Screen::PaletteWrapSteps),
        screen("equalize", Screen::Equalize),
        screen("trap-fit", Screen::TrapFit),
        screen("equalize-trap", Screen::EqualizeTrap),
        screen("trap-place-cross", Screen::TrapPlaceCross),
        screen("trap-place-circle", Screen::TrapPlaceCircle),
        screen("trap-on-cycle", Screen::TrapOnCycle),
        screen("inside-own-trap", Screen::InsideOwnTrap),
        screen("trap-shape-point", Screen::TrapShapePoint),
        screen("trap-shape-star", Screen::TrapShapeStar),
        screen("trap-shape-outline", Screen::TrapShapeOutline),
        screen("trap-shape-text", Screen::TrapShapeText),
        screen("trap-tail", Screen::TrapTail),
        screen("trap-sine-phase-0", Screen::TrapSinePhase0),
        screen("trap-sine-phase", Screen::TrapSinePhase),
        screen("trap-square-wave-1", Screen::TrapSquareWave1),
        screen("trap-square-wave", Screen::TrapSquareWave),
        screen("trap-sine-harmonics", Screen::TrapSineHarmonics),
        // The standing-wave shapes (coloring plan §12), each against the point at their view.
        screen("trap-wave-point", Screen::TrapWavePoint),
        screen("trap-ring-wave", Screen::TrapWaveShape(crate::TrapType::RingWave, WaveShapeKind::Plain)),
        screen("trap-ripples", Screen::TrapWaveShape(crate::TrapType::Ripples, WaveShapeKind::Plain)),
        screen("trap-polygon-wave", Screen::TrapWaveShape(crate::TrapType::PolygonWave, WaveShapeKind::Plain)),
        screen("trap-drum", Screen::TrapWaveShape(crate::TrapType::Drum, WaveShapeKind::Plain)),
        screen("trap-drum-square", Screen::TrapWaveShape(crate::TrapType::Drum, WaveShapeKind::Square)),
        screen("trap-drum-two-modes", Screen::TrapWaveShape(crate::TrapType::Drum, WaveShapeKind::TwoModes)),
        screen("trap-phase-animating", Screen::TrapPhaseAnimating),
        screen("band-texture-off", Screen::BandTextureOff),
        screen("band-texture", Screen::BandTexture),
        screen("stat-layer", Screen::StatLayer),
        screen("stat-layer-blend", Screen::StatLayerBlend),
        screen("stat-bump", Screen::StatBump),
        screen("stat-gloss-off", Screen::StatGlossOff),
        screen("stat-gloss", Screen::StatGloss),
        screen("edge-shade-off", Screen::EdgeShadeOff),
        screen("edge-shade", Screen::EdgeShade),
        screen("edge-shade-inside", Screen::EdgeShadeInside),
        screen("edge-shade-panel", Screen::EdgeShadePanel),
        screen("equipotentials-off", Screen::EquipotentialsOff),
        screen("equipotentials", Screen::Equipotentials),
        screen("equipotentials-panel", Screen::EquipotentialsPanel),
        screen("angle-off", Screen::AngleOff),
        screen("angle-phase", Screen::AnglePhase),
        screen("angle-binary", Screen::AngleBinary),
        screen("angle-rays", Screen::AngleRays),
        screen("angle-note-click", Screen::AngleNoteClick),
        screen("angle-phase-drag", Screen::AnglePhaseDrag),
        screen("normalize-boxes-distance", Screen::NormalizeBoxesDistance),
        screen("normalize-boxes-trap", Screen::NormalizeBoxesTrap),
        screen("normalize-boxes-smooth", Screen::NormalizeBoxesSmooth),
        tip("tip-normalize-distance", PanelSpot::Normalize, ColorMethod::Distance, (true, false), || tr!(panel_normalize_method_hover)),
        tip("tip-fit-range-distance", PanelSpot::FitRange, ColorMethod::Distance, (true, false), || tr!(panel_fit_range_method_hover)),
        tip("tip-scale-distance", PanelSpot::Scale, ColorMethod::Distance, (true, true), || tr!(panel_scale_method_hover)),
        tip("tip-scale-trap", PanelSpot::Scale, ColorMethod::OrbitTrap, (true, false), || tr!(panel_scale_trap_off_hover)),
        tip("tip-scale-trap-fit", PanelSpot::Scale, ColorMethod::OrbitTrap, (false, true), || tr!(panel_scale_hover)),
        tip("tip-scale-smooth-off", PanelSpot::Scale, ColorMethod::Smooth, (false, false), || tr!(panel_scale_off_hover)),
        // Last, so no tooltip stays up into the next step: egui shows none after a click.
        screen("scale-click-distance", Screen::ScaleClick(ColorMethod::Distance)),
        screen("scale-click-smooth", Screen::ScaleClick(ColorMethod::Smooth)),
        screen("angle-panel", Screen::AnglePanel),
        screen("relief-classic", Screen::ReliefClassic),
        screen("relief-steep", Screen::ReliefSteep),
        screen("relief-panel", Screen::ReliefPanel),
        // ⭐The dial's steps BEFORE the slider's, on purpose: egui counts a click within 0.6 s of the
        // click before last as a triple wherever it lands, so slider-click's one click half a second
        // after the dial's double-click reset Cycle (the full walk, 2026-11-22). A double-click now
        // counts on a slider only if both clicks landed on it (`panels::slider_double_clicked`), and
        // this order keeps slider-click asking that. The dial's drag is no click.
        screen("light-dial-drag", Screen::LightDialDrag),
        screen("light-dial-double-click", Screen::LightDialDoubleClick),
        screen("slider-click", Screen::SliderClick),
        screen("slider-double-click-reset", Screen::SliderDoubleClick),
        screen("julia-linked-off", Screen::JuliaLinkedOff),
        screen("julia-linked", Screen::JuliaLinked),
        screen("julia-linked-fit", Screen::JuliaLinkedFit),
        screen("color-hook-off", Screen::ColorHookOff),
        screen("color-hook-smooth", Screen::ColorHookSmooth),
        screen("color-hook-fringe", Screen::ColorHookFringe),
        screen("color-hook-error", Screen::ColorHookError),
        screen("color-hook-turned-off", Screen::ColorHookTurnedOff),
        // Last: they leave the view turned and click-to-zoom on, which nothing after should inherit.
        screen("trap-tail-fit", Screen::TrapTailFit),
        screen("formula-slider-base", Screen::FormulaSliderBase),
        screen("formula-slider", Screen::FormulaSlider),
        screen("formula-slider-deep-base", Screen::FormulaSliderDeepBase),
        screen("formula-slider-deep", Screen::FormulaSliderDeep),
        screen("formula-value", Screen::FormulaValue),
        screen("formula-value-sections", Screen::FormulaValueSections),
        screen("tour-values-home", Screen::TourValuesHome),
        screen("tour-values-deep", Screen::TourValuesDeep),
        screen("formula-slider-long", Screen::FormulaSliderLong),
        screen("formula-slider-deep-long", Screen::FormulaSliderDeepLong),
        screen("formula-slider-deep-inside", Screen::FormulaSliderDeepInside),
        screen("formula-slider-deep-fe", Screen::FormulaSliderDeepFe),
        screen("formula-slider-deep-slow", Screen::FormulaSliderDeepSlow),
        screen("formula-slider-deep-held", Screen::FormulaSliderDeepHeld),
        screen("formula-slider-deep-dual", Screen::FormulaSliderDeepDual),
        screen("formula-slice-flat", Screen::FormulaSliceFlat),
        screen("formula-slice-param", Screen::FormulaSliceParam),
        screen("formula-slice-start", Screen::FormulaSliceStart),
        screen("formula-slider-editor", Screen::FormulaSliderEditor),
        screen("dual-close-mid-pass", Screen::DualCloseMidPass),
        screen("dual-reopen", Screen::DualReopen),
        screen("turned-live-base", Screen::TurnedLiveBase),
        screen("turned-live", Screen::TurnedLive),
        screen("turned-drag", Screen::TurnedDrag),
        screen("turned-click", Screen::TurnedClick),
        screen("turned-minimap", Screen::TurnedMinimap),
        screen("turned-dial", Screen::TurnedDial),
        screen("turned-dial-reset", Screen::TurnedDialReset),
        screen("turned-ctrl-drag", Screen::TurnedCtrlDrag),
        screen("turned-keys", Screen::TurnedKeys),
        screen("mass-marker-base", Screen::MassMarkerBase),
        screen("mass-marker-drag", Screen::MassMarkerDrag),
        screen("mass-marker-drag-turned", Screen::MassMarkerDragTurned),
        screen("mass-marker-drag-deep", Screen::MassMarkerDragDeep),
        screen("mass-motion-eight", Screen::MassMotionEight),
        screen("mass-motion-play", Screen::MassMotionPlay),
        screen("mass-motion-drag", Screen::MassMotionDrag),
        screen("mass-trail-comet", Screen::MassTrailComet),
        screen("mass-grid", Screen::MassGrid),
        screen("mass-tour-markers", Screen::MassTourMarkers),
        screen("mass-tour-dual", Screen::MassTourDual),
        screen("mass-tour-orbits", Screen::MassTourOrbits),
        screen("mass-orbit-cursor", Screen::MassOrbitCursor),
        screen("element-panel", Screen::ElementPanel),
        screen("element-drag", Screen::ElementDrag),
        screen("element-drag-end", Screen::ElementDragEnd),
        screen("element-drag-shape", Screen::ElementDragShape),
        screen("element-drag-deep", Screen::ElementDragDeep),
        screen("element-orbit-cursor", Screen::ElementOrbitCursor),
        screen("masses-folded", Screen::MassesFolded),
        screen("masses-pick-marker", Screen::MassesPickMarker),
        screen("masses-pick-header", Screen::MassesPickHeader),
        screen("masses-fold-header", Screen::MassesFoldHeader),
        // Last of all: they leave the autopilot diving.
        screen("misi-dive-a", Screen::MisiDiveA),
        screen("misi-dive-b", Screen::MisiDiveB),
    ]
}

impl FractadyneApp {
    /// Whether a `--uitest` walk is active (used to suppress autosave etc.).
    pub(crate) fn uitest_active(&self) -> bool {
        self.harness.uitest.is_some()
    }

    /// One frame of the `--uitest` state machine. Called early in `update()` once the GPU is up.
    /// Drives the walk to completion, then writes the bundle and exits the process.
    pub(crate) fn uitest_frame(&mut self, ctx: &egui::Context, gpu_name: Option<&str>) {
        // Keep the loop spinning without user input (headless has no events to wake it).
        ctx.request_repaint();

        let Some(mut ut) = self.harness.uitest.take() else { return };
        if ut.gpu_name.is_none() {
            ut.gpu_name = gpu_name.map(|s| s.to_string());
        }

        match ut.phase {
            Phase::Setup => {
                if let Some(tag) = ut.restore_language.take() {
                    self.language.choose(&tag);
                }
                if let Some(i) = ut.restore_palette.take() {
                    self.coloring.palette_idx = i;
                }
                let step = ut.steps[ut.idx].clone();
                if matches!(step.kind, StepKind::Screen(Screen::DualCloseMidPass | Screen::DualReopen)) {
                    let c = &self.render_cfg;
                    ut.restore_render.get_or_insert((c.auto_iter, c.max_iter, c.aa));
                    ut.pane_step = self.perf.frame_idx;
                    if let Some((.., trips)) = ut.pane_closed.as_mut() {
                        *trips = self.perf.starve_trips;
                    }
                } else if let Some((auto, iter, aa)) = ut.restore_render.take() {
                    (self.render_cfg.auto_iter, self.render_cfg.max_iter, self.render_cfg.aa) = (auto, iter, aa);
                    self.set_show_mode(crate::ShowMode::Set);
                }
                if matches!(step.kind, StepKind::Screen(Screen::DualCloseMidPass)) {
                    ut.pane_closed = None;
                }
                let palette_before = self.coloring.palette_idx;
                // No key held over from the step before (`turned-ctrl-drag` holds Ctrl).
                self.harness.uitest_modifiers = egui::Modifiers::NONE;
                // A tour the last step played stays up once it ends, and holds its settings.
                if self.playback.is_some() {
                    self.stop_playback();
                }
                self.uitest_apply(ctx, &step);
                ut.tour_seen = None;
                ut.tour_text = match step.kind {
                    StepKind::Screen(Screen::TourValuesHome) => Some(uitest_values_tour(false)),
                    StepKind::Screen(Screen::TourValuesDeep) => Some(uitest_values_tour(true)),
                    _ => None,
                };
                ut.long_drag = matches!(
                    step.kind,
                    StepKind::Screen(
                        Screen::FormulaSliderLong
                            | Screen::FormulaSliderDeepLong
                            | Screen::FormulaSliderDeepInside
                            | Screen::FormulaSliderDeepFe
                            | Screen::FormulaSliderDeepSlow
                            | Screen::FormulaSliderDeepHeld
                            | Screen::FormulaSliderDeepDual
                    )
                );
                self.harness.uitest_hold = None;
                ut.first_export = None;
                ut.second_value =
                    matches!(step.kind, StepKind::Screen(Screen::FormulaValue | Screen::FormulaValueSections)).then_some(UITEST_SECOND_VALUE);
                if matches!(step.kind, StepKind::Screen(Screen::PanDrag)) {
                    ut.pan_rec_from = crate::diag::frame_record::since(0).1;
                }
                if matches!(
                    step.kind,
                    StepKind::Screen(
                        Screen::TurnedDrag
                            | Screen::TurnedClick
                            | Screen::TurnedCtrlDrag
                            | Screen::MassMarkerDrag
                            | Screen::MassMarkerDragTurned
                            | Screen::MassMarkerDragDeep
                            | Screen::MassMotionDrag
                            | Screen::ElementDrag
                            | Screen::ElementDragEnd
                            | Screen::ElementDragShape
                            | Screen::ElementDragDeep
                            | Screen::MassesPickMarker
                            | Screen::LifeAutoZoom
                    )
                ) {
                    ut.turned_before = Some(self.viewport.clone());
                }
                if matches!(
                    step.kind,
                    StepKind::Screen(
                        Screen::PaletteDropdown
                            | Screen::PaletteDropdownHolidays
                            | Screen::PaletteDropdownCollections
                            | Screen::PaletteBrowser
                            | Screen::PaletteBrowserTags
                            | Screen::PalettePreview
                            | Screen::PalettePreviewRevert
                            | Screen::PaletteEditCurrent
                            | Screen::PaletteEditCancel
                    )
                ) {
                    ut.restore_palette = Some(palette_before);
                }
                // Under the panel the previous step left drawn: Japanese, whose system font
                // rebuilds the font atlas (English when the walk is in Japanese).
                if matches!(step.kind, StepKind::Screen(Screen::LivePanelLanguage)) {
                    ut.restore_language = Some(self.language.tag.clone());
                    let other = if crate::i18n::active().script == "Jpan" { "en" } else { "ja" };
                    self.language.choose(other);
                }
                // The command palette in German: a German word, then an English one.
                if matches!(
                    step.kind,
                    StepKind::Screen(Screen::PaletteLanguage | Screen::PaletteEnglish)
                ) {
                    ut.restore_language = Some(self.language.tag.clone());
                    self.language.choose("de");
                }
                // Screens settle fast; a live view must build its reference + settle its tiles; a
                // window resize needs a few frames for winit to apply the new size and egui to
                // re-lay-out. Hard caps keep a wedged build from ever hanging the harness.
                let (settle_ms, hard_ms) = match step.kind {
                    // The minimap trio renders an expensive view on purpose; give its grid time
                    // to finish, or the capture races the settle (see the `settling` gate below).
                    StepKind::Screen(
                        Screen::MinimapBase
                        | Screen::MinimapPan
                        | Screen::MinimapPanVerify
                        | Screen::PanDragBase
                        | Screen::PanDrag
                        | Screen::TurnedLiveBase
                        | Screen::TurnedLive
                        | Screen::TurnedDrag
                        | Screen::TurnedClick
                        | Screen::TurnedMinimap
                        | Screen::TurnedDial
                        | Screen::TurnedDialReset
                        | Screen::TurnedCtrlDrag
                        | Screen::TurnedKeys
                        | Screen::MassMarkerBase
                        | Screen::MassMarkerDrag
                        | Screen::MassMarkerDragTurned
                        | Screen::MassMarkerDragDeep
                        | Screen::MassMotionEight
                        | Screen::MassTrailComet
                        | Screen::MassMotionDrag
                        | Screen::MassGrid
                        | Screen::ElementPanel
                        | Screen::ElementDrag
                        | Screen::ElementDragEnd
                        | Screen::ElementDragShape
                        | Screen::MassesFolded
                        | Screen::MassesPickMarker
                        | Screen::MassesPickHeader
                        | Screen::MassesFoldHeader
                        | Screen::WalkBackSmooth
                        | Screen::WalkBackTrap
                        | Screen::WalkBackAgain,
                    ) => (500u64, 30_000u64),
                    // The first deep frame with an element waits for the mirrors' deep pipelines, which a
                    // worker builds once a shallow one is drawn (design/optics.md §15): on a cold driver
                    // cache over a minute, which the drag's events wait behind.
                    StepKind::Screen(Screen::ElementDragDeep) => (500u64, 150_000u64),
                    // A dive never settles: capture after this long.
                    StepKind::Screen(Screen::MisiDiveA | Screen::MisiDiveB) => (15_000u64, 15_000u64),
                    // Nor do masses playing: two seconds of play. A tour's hold, for as long.
                    StepKind::Screen(
                        Screen::MassMotionPlay
                        | Screen::MassTourMarkers
                        | Screen::MassTourDual
                        | Screen::MassTourOrbits
                        | Screen::MassOrbitCursor
                        | Screen::ElementOrbitCursor
                        // Nor do three animations: two seconds of them. Nor does Pause all's step
                        // (two seconds held: nothing must move) or a resume (two seconds running),
                        // from its last key (`timed_after_keys`).
                        | Screen::AnimationSpeeds
                        | Screen::AnimatingPause
                        | Screen::AnimatingResume
                        | Screen::AnimatingMasses
                        | Screen::AnimatingLife,
                    ) => (2_000u64, 2_000u64),
                    // Turn off extras (stage B11): the two pictures the later steps are held against
                    // wait for the finished picture; a step that presses keys waits for them to be
                    // fed and for the picture they lead to; animations running again never settle,
                    // so those take three seconds, after both presses.
                    StepKind::Screen(Screen::ExtrasPlain | Screen::ExtrasOn | Screen::ExtrasPalette) => (500u64, 20_000u64),
                    // A menu opened by a click (stage A3): after the click's events and the picture.
                    StepKind::Screen(Screen::Menu(_) | Screen::MenuSwitch | Screen::MenuCommand) => (500u64, 20_000u64),
                    StepKind::Screen(Screen::ExtrasOff | Screen::ExtrasBackOn | Screen::ExtrasDropped) => {
                        (1_500u64, 20_000u64)
                    }
                    StepKind::Screen(Screen::ExtrasAnimations | Screen::ExtrasLife) => (3_000u64, 3_000u64),
                    // The explorer generates its gallery (a threaded Newton sweep) and then
                    // renders one thumbnail per frame; the capture waits for the populated
                    // gallery (`misi_gallery_ready` joins the busy condition below).
                    StepKind::Screen(Screen::MisiurewiczExplorer | Screen::MisiurewiczJump) => {
                        (1_000u64, 60_000u64)
                    }
                    // The turning phase: long enough for several finished pictures, each its grid.
                    StepKind::Screen(Screen::TrapPhaseAnimating) => (8_000u64, 12_000u64),
                    // The method sheet calculates its cells after the view has held still: 15 since
                    // the sinc and the square wave, 2.6 s on the RX 6800 XT, which the 3 s cap cut
                    // short at 9-11 (PLUTO dev.11/dev.12, 2026-11-26). It captures once they are done.
                    StepKind::Screen(Screen::MethodSheet) => (250u64, 10_000u64),
                    // The palette browser draws its thumbnails a few at a time, the next once the last
                    // are seen to be back (`ui::sheet_fill`). Where frames are slow that is slow too:
                    // on PLUTO's RTX 3070 (2026-11-30) the 3 s cap came first. With that card's delays
                    // on an RTX 3080 and the panes at 6 to 8 times supersampling it took 12.5 s.
                    StepKind::Screen(
                        Screen::PaletteBrowser
                        | Screen::PaletteBrowserTags
                        | Screen::PaletteBrowserDeep
                        | Screen::PaletteBrowserDual
                        | Screen::PaletteBrowserDualJulia
                        | Screen::InsidePaletteBrowser,
                    ) => (250u64, 20_000u64),
                    // Its view's reference and picture, then a device of its own and eleven pictures.
                    StepKind::Screen(Screen::TrapTailFit) => (500u64, 60_000u64),
                    StepKind::Screen(
                        Screen::FormulaSliderBase
                        | Screen::FormulaSlider
                        | Screen::FormulaSliderDeepBase
                        | Screen::FormulaSliderDeep
                        | Screen::FormulaValue
                        | Screen::FormulaValueSections
                        | Screen::TourValuesHome
                        | Screen::TourValuesDeep
                        | Screen::FormulaSliderLong
                        | Screen::FormulaSliderDeepLong
                        | Screen::FormulaSliderDeepInside
                        | Screen::FormulaSliderDeepFe
                        | Screen::FormulaSliderDeepSlow
                        | Screen::FormulaSliderDeepHeld
                        | Screen::FormulaSliderDeepDual
                        | Screen::FormulaSliceFlat
                        | Screen::FormulaSliceParam
                        | Screen::FormulaSliceStart,
                    ) => (1_500u64, 60_000u64),
                    // The pointer waits for the panel's scroll, then rests half a second (egui's delay).
                    StepKind::Screen(Screen::PanelTip(_)) => (2_500u64, 6_000u64),
                    StepKind::Screen(Screen::DualCloseMidPass | Screen::DualReopen) => (500u64, 20_000u64),
                    // Their deep view at its full size (see `busy`): `method-sheet-preview`, the next
                    // step, counts every pass from here on. On PLUTO's RTX 3070 the 3 s cap came while
                    // it was still smaller, and the redraw at full size counted against the preview (4
                    // of 13 walks that reached it, 2026-11-30).
                    StepKind::Screen(Screen::MethodSheetDeep) => (500u64, 30_000u64),
                    // At least as long as its old 3 s cap gave it: ended 0.8 s in, once the view was
                    // already done, its `sheet-cell-is-the-view` check once read the view before its own
                    // colors had settled (1 of 3 runs on PLUTO's RTX 3070, dev.44, 2026-11-30).
                    StepKind::Screen(Screen::MethodSheetDeepTriangle) => (2_500u64, 30_000u64),
                    StepKind::Screen(_) => (250u64, 3_000u64),
                    // Live: a generous hard cap so even a slow box's progressive reference build can
                    // finish (ref-settled gate) before the cap forces a capture.
                    StepKind::Live(_) => (2_500, 30_000),
                    StepKind::Window(_) => (1_800, 5_000),
                };
                ut.step_start = Instant::now();
                ut.input_seen = [0, 0];
                ut.settle_until = ut.step_start + std::time::Duration::from_millis(settle_ms);
                ut.hard_until = ut.step_start + std::time::Duration::from_millis(hard_ms);
                // ⭐A timed step that presses keys times what the keys lead to, so its windows start
                // once the last batch is fed (one a frame): from the step's start, slower cards fed
                // them inside the windows or never (PLUTO's RTX 3070 and RX 6800 XT, 0.4.0-beta.5:
                // 48 batches in 2 s wants 24 frames a second). The feeding has its own cap.
                ut.after_keys = None;
                if timed_after_keys(&ut.steps[ut.idx].kind) {
                    ut.after_keys = Some((settle_ms, hard_ms));
                    ut.settle_until = ut.step_start + std::time::Duration::from_millis(UITEST_KEYS_FED_MS);
                    ut.hard_until = ut.settle_until;
                }
                ut.sb_min = f32::INFINITY;
                ut.sb_max = 0.0;
                ut.ref_len_seen = 0;
                ut.ref_changed_at = ut.step_start;
                ut.quiet_since = ut.step_start;
                (ut.frames_seen, ut.frames_shrunk) = (0, 0);
                ut.panel_w = None;
                ut.max_gap_ms = 0.0;
                ut.last_tick = ut.step_start;
                ut.phase = Phase::Settle;
            }
            Phase::Settle => {
                let now = Instant::now();
                // A timed step's windows, from the frame its last key batch went in.
                if let Some((settle_ms, hard_ms)) = ut.after_keys {
                    if self.harness.uitest_keys.is_empty() {
                        ut.after_keys = None;
                        ut.settle_until = now + std::time::Duration::from_millis(settle_ms);
                        ut.hard_until = now + std::time::Duration::from_millis(hard_ms);
                    }
                }
                // A case 7 step's holds are its own, not the app's (`UiHold`): left out of the gap.
                let held = self
                    .harness
                    .uitest_hold
                    .as_mut()
                    .map_or(0.0, |h| std::mem::take(&mut h.unseen_ms));
                ut.max_gap_ms = ut
                    .max_gap_ms
                    .max(now.duration_since(ut.last_tick).as_secs_f64() * 1000.0 - held);
                ut.last_tick = now;
                // The frame the live view last put on screen, against its panel: one drawn smaller
                // and shown as it was drawn (not a held finished picture while the next one forms).
                let rec = &self.perf.rec[0];
                let panel = [self.viewport.width_px.round() as u32, self.viewport.height_px.round() as u32];
                ut.frames_seen += 1;
                if rec.present == crate::diag::frame_record::present::LIVE
                    && rec.res_w > 0
                    && (rec.res_w < panel[0] || rec.res_h < panel[1])
                {
                    ut.frames_shrunk += 1;
                }
                // Track the status-bar height range, but ONLY after a transition guard: a window
                // resize legitimately changes the height for a frame or two while winit applies the
                // new size, and that must not count as a waver. Past the guard, the width is fixed,
                // so any remaining spread is a genuine one-line/two-line oscillation at a constant
                // width (the repaint-storm the user reported).
                let sb = self.perf.status_bar_h;
                if sb > 0.0 && now >= ut.step_start + std::time::Duration::from_millis(700) {
                    ut.sb_min = ut.sb_min.min(sb);
                    ut.sb_max = ut.sb_max.max(sb);
                }
                // Track the progressive reference build: note when its length last changed, so we
                // can tell when it has stopped growing (build finished).
                let ol = self.perf.last_orbit_len;
                if ol != ut.ref_len_seen {
                    ut.ref_len_seen = ol;
                    ut.ref_changed_at = now;
                }
                // A step is ready to screenshot once its minimum settle has elapsed AND, for a
                // perturbation live view, the reference orbit has FINISHED building — its length
                // has held steady for ~700ms. Waiting on build completeness (not on capped
                // fraction) makes the deep bands machine-independent: a slower box just takes longer
                // to reach the same resolved frame instead of screenshotting a half-built black one.
                // Direct mode has no reference and escapes immediately; screens/windows just wait
                // out the settle. The hard cap forces progress so a wedge can never hang the harness.
                // "Length stopped changing" is NOT sufficient on its own, and believing it was
                // produced the long-running "the deep view is hardware-dependent" mystery. The
                // reference build is PROGRESSIVE: it installs a coarse preview capped at
                // `COARSE_ITER` (16,384) and then keeps building the full orbit in the worker. At
                // 1e30x the full build takes many seconds, so the length sits at exactly 16,385
                // for far longer than this quiet period — the gate fires, and the harness
                // screenshots the ITERATION-CAPPED PREVIEW, which at a deep interior field is
                // solid black. Which stage you capture is then a race between one machine's build
                // speed and a fixed 700 ms window, which is exactly what "same view, different
                // result per machine" looked like. (Measured: 3070/Linux captured len 16,385 and
                // scored the band black; the 3080 captured 32,117 and scored it rich.)
                // So also require that NO reference build is in flight for this view — the worker
                // channel is the authoritative "still working" signal, the same lesson as the
                // beta.88 pacer fix (an in-flight build is progress the quiet-period can't see).
                // The control-panel toggle: once the OPEN layout has been drawn, record the two
                // widths and hide the panel. The rest of the settle then measures the reflow.
                if let StepKind::Window(w) = &ut.steps[ut.idx].kind {
                    if w.action == WindowAction::TogglePanel && ut.panel_w.is_none() {
                        if let (Some(p), Some(c)) =
                            (self.perf.layout.right_panel, self.perf.layout.central)
                        {
                            ut.panel_w = Some(p.width());
                            self.harness.uitest_panel_w = Some(p.width());
                            self.harness.uitest_central_w = Some(c.width());
                            self.dialogs.right_panel_open = false;
                            // Give the hidden layout its own settle rather than screenshotting
                            // the frame the toggle happened on.
                            ut.settle_until = now + std::time::Duration::from_millis(800);
                        }
                    }
                }
                // The gradient editor's Cancel, pressed once the editor has opened and taken its
                // baseline (its first frame), through the function the button itself calls. Once:
                // Cancel closes it.
                if matches!(ut.steps[ut.idx].kind, StepKind::Screen(Screen::PaletteEditCancel))
                    && self.coloring.palette_editor_open
                    && self.coloring.editor_baseline.is_some()
                {
                    self.cancel_gradient_edit();
                    ctx.request_repaint();
                    ut.settle_until = now + std::time::Duration::from_millis(400);
                }
                let deep_values = deep_value_step(&ut.steps[ut.idx].kind);
                if let Some(seen) = ut.tour_seen.as_mut() {
                    self.uitest_watch_tour(seen, now);
                    if deep_values {
                        self.uitest_watch_value_pictures(ctx, seen);
                    }
                }
                // This runs after the frame's readings were checked and before its panes are drawn.
                if matches!(ut.steps[ut.idx].kind, StepKind::Screen(Screen::DualCloseMidPass)) && ut.pane_closed.is_none() {
                    let (ran, read) = (self.uitest_second_pane_pass(), self.perf.ts_reading_frame[1]);
                    if ran > ut.pane_step && ran == self.perf.frame_idx && ran > read {
                        ut.pane_closed = Some((self.perf.frame_idx, ran, self.perf.starve_trips));
                        self.set_show_mode(crate::ShowMode::Set);
                    }
                }
                let ref_building = self.recompute_rx[0].is_some();
                let ref_settled = ol > 0
                    && !ref_building
                    && now.duration_since(ut.ref_changed_at) >= std::time::Duration::from_millis(700);
                // ⚠A SCREEN STEP MUST NOT SCREENSHOT MID-SETTLE. The minimap-pan pair renders a
                // deliberately expensive view (an explicit 400,000 iterations at 2x AA), whose
                // tiled settle takes far longer than the 250 ms minimum — so the capture landed
                // on whatever fraction of the grid had completed, and a check comparing two such
                // frames read 2.8, 3.1 and 17.8 on successive runs of the SAME build. A flaky
                // gate is worse than no gate. Wait for the grid to drain (bounded, as ever, by
                // the hard cap, so a wedge still cannot hang the harness).
                //
                // ⚠⚠AND A CLEARED PENDING FLAG IS NOT "FULLY RESOLVED". The AA ramp
                // (`aa_ramp`) advances only between grids: the frame a grid drains, both
                // pending flags read false while the next, SHARPER stage has not yet
                // dispatched — and the ramp then re-arms a fresh grid one frame later. A
                // capture firing inside that gap lands on a mid-ramp frame (ss=1 against the
                // other step's ss=2), which is the meanD-9.9-under-load false red
                // minimap-pan-redraws produced (its fixed population is 0.0–2.2 against a
                // 9.5 gate; machine load WIDENS the gap, it does not create it). So
                // "resolved" means: no grid pending AND the AA ramp at target on every
                // rendered view — held for a QUIET PERIOD, so no stage handoff the flags
                // cannot see slips a capture through (the same lesson as the reference
                // gate's 700 ms). The remedy quiets the measurement; the 9.5 gate stands.
                let ramp_done = |v: usize| {
                    crate::aa_ramp(self.pointer.settle_frame[v], self.render_cfg.aa)
                        >= self.render_cfg.aa.max(1)
                };
                let busy = self.perf.tile_pending[0]
                    || self.perf.chunk_pending[0]
                    || self.perf.tile_pending[1]
                    || self.perf.chunk_pending[1]
                    || !ramp_done(0)
                    || (self.dual && !ramp_done(1))
                    // …and its COLORS settled: a settled view's normalization is decided on its
                    // completed walk, so the switch it makes can start a 0.4 s dissolve just as the
                    // grid drains, and a capture inside it held a blend of two palettes (the
                    // minimap pan read 11.3 and 13.8 against the 9.5 gate, 2026-10-21).
                    || self.palette_moving(0)
                    || (self.dual && self.palette_moving(1))
                    || !self.misi_gallery_ready()
                    || self.misi_jump_busy()
                    || self.formula_dialog.pending.is_some()
                    || !self.harness.uitest_pointer.is_empty()
                    || !self.harness.uitest_keys.is_empty()
                    // An L-system walk still on its thread: the picture is the last walk's.
                    || (self.fractal == crate::FractalKind::LSystem && self.lsystem.busy())
                    // The method sheet's cells that calculate by themselves (B7 step 4), but in the
                    // steps that capture one in progress: the rest step waits for its cell to start.
                    || (self.method_sheet.open
                        && match ut.steps[ut.idx].kind {
                            StepKind::Screen(Screen::MethodSheetDeepAsked) => false,
                            StepKind::Screen(Screen::MethodSheetDeepRest) => !self.method_sheet.render.rest_in_flight(),
                            _ => {
                                let s = self.sheet_cell_size();
                                self.method_sheet.render.busy(s[0] as u64 * s[1] as u64, self.sheet_budget_s())
                            }
                        })
                    // The thumbnails of both windows, drawn a few at a time.
                    || self.browser_filling()
                    || self.method_sheet_filling()
                    // The steps before `method-sheet-preview`: their view drawn below its full size,
                    // which a redraw at full size follows.
                    || (matches!(ut.steps[ut.idx].kind, StepKind::Screen(Screen::MethodSheetDeep | Screen::MethodSheetDeepTriangle))
                        && {
                            let (rec, vp) = (&self.perf.rec[0], &self.viewport);
                            rec.res_w > 0 && (rec.res_w < vp.width_px.round() as u32 || rec.res_h < vp.height_px.round() as u32)
                        })
                    // "Fit to view", which waits for the view and then tries eleven settings.
                    || self.trap_fit.busy()
                    // Past the frames the check for lost readings waits (30), twice over; a pane opened
                    // again, its reading too.
                    || match &ut.steps[ut.idx].kind {
                        StepKind::Screen(Screen::DualCloseMidPass) => {
                            !ut.pane_closed.is_some_and(|(f, ..)| self.perf.frame_idx >= f + 60)
                        }
                        StepKind::Screen(Screen::DualReopen) => {
                            self.perf.frame_idx < ut.pane_step + 60 || self.perf.ts_reading_frame[1] <= ut.pane_step
                        }
                        _ => false,
                    }
                    // A `tour-values-*` step's tour, until it ends.
                    || (ut.tour_seen.is_some() && self.playback.as_ref().is_some_and(|p| !p.finished))
                    // A long drag, until its release is fed.
                    || (ut.tour_seen.is_some() && !self.harness.uitest_pointer.is_empty())
                    // A deep view after its formula's values moved: the reference for the last ones.
                    || (matches!(
                        ut.steps[ut.idx].kind,
                        StepKind::Screen(
                            Screen::FormulaSliderDeepBase
                                | Screen::FormulaSliderDeep
                                | Screen::TourValuesDeep
                                | Screen::FormulaSliderDeepLong
                                | Screen::FormulaSliderDeepInside
                                | Screen::FormulaSliderDeepFe
                                | Screen::FormulaSliderDeepSlow
                                | Screen::FormulaSliderDeepHeld
                                | Screen::FormulaSliderDeepDual
                        )
                    )
                        && (self.recompute_rx[0].is_some() || self.ref_cache[0].ref_pt.is_none()))
                    // ⭐The switch-cost steps also wait for a reference build: a method switch that
                    // changes the statistics set rebuilds the reference's tree in the background
                    // (`same_reference` asks the set), and its pass, landing after the capture, was
                    // counted against the NEXT step's switch (Smooth to Distance read "forced 1",
                    // 2026-11-13).
                    || (self.recompute_rx[0].is_some()
                        && matches!(
                            ut.steps[ut.idx].kind,
                            StepKind::Screen(
                                Screen::MethodCostStripe
                                    | Screen::MethodCostTrap
                                    | Screen::MethodCostSmooth
                                    | Screen::MethodCostDistance
                                    | Screen::MethodCostDf32Stripe
                                    | Screen::MethodCostDf32Trap
                            )
                        ));
                if busy {
                    ut.quiet_since = now;
                }
                ctx.input(|i| {
                    for e in &i.events {
                        match e {
                            egui::Event::MouseWheel { .. } => ut.input_seen[0] += 1,
                            egui::Event::PointerButton { pressed: true, .. } => ut.input_seen[1] += 1,
                            _ => {}
                        }
                    }
                });
                let hold = self.harness.uitest_hold.as_ref();
                let settling = busy || quiet_ms(now, ut.quiet_since, hold) < UITEST_QUIET_MS;
                if !settling && now >= ut.settle_until {
                    if let Some(v) = ut.second_value.take() {
                        let exporting = Instant::now();
                        ut.first_export = self.uitest_export_view(self.uitest_canvas_size());
                        self.perf.startup_probe_ms += exporting.elapsed().as_secs_f64() * 1000.0;
                        match self.custom.clone().map(|c| c.with_params(&[(v, 0.0)])) {
                            Some(Ok(c)) => self.apply_custom_formula_async(c, None),
                            other => self.pending_toast = Some(format!("formula-value: {:?}", other.map(|o| o.err()))),
                        }
                        ut.settle_until = now + std::time::Duration::from_millis(1_500);
                        ut.quiet_since = now;
                    }
                    // The first value's picture is up: export it, then play the tour.
                    if let Some(text) = ut.tour_text.take() {
                        let exporting = Instant::now();
                        ut.first_export = self.uitest_export_view(self.uitest_canvas_size());
                        self.perf.startup_probe_ms += exporting.elapsed().as_secs_f64() * 1000.0;
                        match crate::scripting::parse_tour_text(&text) {
                            Ok(pb) => {
                                self.begin_playback(pb);
                                let why = self.perf.gpu_ran_why[0];
                                ut.tour_seen = Some(TourSeen {
                                    started: Some(Instant::now()),
                                    passes: (why[0] + why[1]),
                                    first_formula: self.custom.clone(),
                                    ..Default::default()
                                });
                            }
                            Err(e) => self.pending_toast = Some(format!("tour-values: {e}")),
                        }
                        (ut.max_gap_ms, ut.last_tick) = (0.0, Instant::now());
                        ut.settle_until = now + std::time::Duration::from_millis(1_500);
                        ut.quiet_since = now;
                    }
                    if std::mem::take(&mut ut.long_drag) {
                        let exporting = Instant::now();
                        ut.first_export = self.uitest_export_view(self.uitest_canvas_size());
                        self.perf.startup_probe_ms += exporting.elapsed().as_secs_f64() * 1000.0;
                        self.uitest_queue_long_drag();
                        self.harness.uitest_hold = UiHold::for_step(&ut.steps[ut.idx].kind);
                        ctx.request_repaint();
                        let why = self.perf.gpu_ran_why[0];
                        ut.tour_seen = Some(TourSeen {
                            started: Some(Instant::now()),
                            passes: (why[0] + why[1]),
                            first_formula: self.custom.clone(),
                            ..Default::default()
                        });
                        (ut.max_gap_ms, ut.last_tick) = (0.0, Instant::now());
                        ut.settle_until = now + std::time::Duration::from_millis(1_500);
                        ut.quiet_since = now;
                    }
                }
                let ready = now >= ut.settle_until
                    && match &ut.steps[ut.idx].kind {
                        // ⚠**A SETTLED REFERENCE IS NOT A FINISHED PICTURE.** This waited only on
                        // `ref_settled`, which says the bignum orbit has stopped changing — it says
                        // nothing about whether the chunked PIXEL walk has drawn anything yet. At
                        // 1e6 the walk needs minutes when the budget is wrong (see the adaptive-seed
                        // bug in TODO.md, found by this very step), so the capture landed on a frame
                        // where almost nothing had escaped: one flat color, graded "looks flat",
                        // red on every build for weeks. The walk's own flags are already in `busy`,
                        // so a live step now waits for the same quiet period every other step does —
                        // still bounded by the hard cap, so a genuinely slow view still captures and
                        // is still graded.
                        StepKind::Live(v) => {
                            (v.expect == RenderMode::Direct || ref_settled) && !settling
                        }
                        _ => !settling,
                    };
                if ready || now >= ut.hard_until {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                    ut.hard_until = now + std::time::Duration::from_millis(UITEST_SHOT_REPLY_MS);
                    ut.phase = Phase::Shot;
                    // The screenshot shows THIS frame: its text is read once it is drawn.
                    ut.capture_text = true;
                    ut.text_items = None;
                    ut.panel_atlas = None;
                }
            }
            Phase::Shot => {
                let shot = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(image) = shot {
                    let step = ut.steps[ut.idx].clone();
                    let recording = Instant::now();
                    self.uitest_value_exports(&mut ut, &step);
                    let res = self.uitest_record(&ut, &step, &image);
                    self.uitest_save_value_pictures(&mut ut);
                    // ⚠The formula steps' record exports the view, here on the UI thread, and an export
                    // of a custom formula compiles its own pipelines first: over a second when
                    // the driver has none of them cached. The app does neither, so that time is left
                    // out of its frame, as its own compiles are. (Counted, a build's first walk
                    // failed the log check: an RTX 3070's frame budget saw a 1.1 s frame its GPU
                    // timing could not explain, 2026-11-30.) ⛔Not `ui_compile_ms` itself: this runs
                    // before the frame's interval is measured, so that came off the one before.
                    if step_exports_a_formula(&step.kind) {
                        self.perf.startup_probe_ms += recording.elapsed().as_secs_f64() * 1000.0;
                    }
                    ut.results.push(res);
                    ut.advance();
                } else if Instant::now()
                    >= shot_deadline(ut.hard_until, self.harness.uitest_hold.as_ref())
                {
                    // Reply never came — record a timeout (no image) and move on rather than hang.
                    let step = ut.steps[ut.idx].clone();
                    ut.results.push(timeout_result(&step));
                    ut.advance();
                }
            }
            Phase::Done => {
                // The probe reads the bookmark the dual-formula-a step adds: a walk filtered by
                // FRACTADYNE_UITEST_ONLY without that step has nothing for it to read.
                if ut.steps.iter().any(|s| s.name == "dual-formula-a") {
                    let probe = self.uitest_thumb_probe_result();
                    ut.results.push(probe);
                }
                let code = self.uitest_finish(&ut);
                crate::exit(code);
            }
        }

        self.harness.uitest = Some(ut);
    }

    /// The `sheet-cell-is-the-view` probe: one atlas over view 0's texture at one size, three cells
    /// (the view's own coloring; Triangle and Stripe as method sheet cells color it), read back.
    fn uitest_sheet_probe(&self) -> Option<[Vec<u8>; 3]> {
        let [x, y, z]: [Vec<u8>; 3] =
            self.uitest_atlas_read(&[None, Some(crate::ColorMethod::TriangleIneq), Some(crate::ColorMethod::Stripe)], [256, 160])?.try_into().ok()?;
        Some([x, y, z])
    }

    /// One atlas over view 0's texture, a cell per entry (`None`: the view's own coloring; a method:
    /// that method as a method sheet cell colors it), each `size`, read back as RGBA8.
    fn uitest_atlas_read(&self, methods: &[Option<crate::ColorMethod>], size: [u32; 2]) -> Option<Vec<Vec<u8>>> {
        use fractadyne_gpu::atlas::{self, AtlasCell, AtlasPalette, CellColoring};
        let rs = self.render_state.as_ref()?;
        let lut = self.bake_palette(&self.active_gradient());
        let palette = AtlasPalette { lut: lut.entries, smooth: lut.smooth };
        let cells: Vec<AtlasCell> = methods
            .iter()
            .map(|m| AtlasCell {
                palette: &palette,
                coloring: m.map(|m| CellColoring { method: m, cycle: self.color_cycle_for(m), interior: self.interior_shading_for(m) }),
                inside: None,
            })
            .collect();
        let a = atlas::render_atlas(rs, 0, &cells, size, methods.len() as u32, None).ok()?;
        let read: Vec<Option<Vec<u8>>> = (0..methods.len()).map(|k| atlas::read_cell(rs, &a, k)).collect();
        atlas::free_palette_atlas(rs, a);
        read.into_iter().collect()
    }

    /// The size the Inside steps read the view at.
    /// The view as inside tiles of the palette browser at `size`: each of `presets` as the inside's
    /// palette, the outside as the view has it (`atlas::render_inside_palette_atlas`), as RGBA8.
    fn uitest_inside_atlas_read(&self, presets: &[usize], size: [u32; 2]) -> Option<Vec<Vec<u8>>> {
        use fractadyne_gpu::atlas::{self, AtlasPalette};
        let rs = self.render_state.as_ref()?;
        let palettes: Vec<AtlasPalette> = presets
            .iter()
            .map(|i| {
                let p = &fractadyne_color::PRESETS[*i];
                let l = self.bake_palette(&fractadyne_color::segment::Gradient::from_stops(p.name, p.stops));
                AtlasPalette { lut: l.entries, smooth: l.smooth }
            })
            .collect();
        let m = self.shown_method();
        let shading = fractadyne_core::coloring::InteriorShading::for_view(
            self.coloring.interior_of(m),
            m,
            true,
            self.coloring.period_shade,
        );
        let a = atlas::render_inside_palette_atlas(rs, 0, &palettes, shading, size, presets.len() as u32, None).ok()?;
        let cells: Option<Vec<Vec<u8>>> = (0..presets.len()).map(|k| atlas::read_cell(rs, &a, k)).collect();
        atlas::free_palette_atlas(rs, a);
        cells
    }

    /// The view as an outside tile of the palette browser at `size`, preset `preset` as the
    /// outside's palette, as RGBA8.
    fn uitest_outside_atlas_read(&self, preset: usize, size: [u32; 2]) -> Option<Vec<u8>> {
        use fractadyne_gpu::atlas::{self, AtlasPalette};
        let rs = self.render_state.as_ref()?;
        let p = &fractadyne_color::PRESETS[preset];
        let l = self.bake_palette(&fractadyne_color::segment::Gradient::from_stops(p.name, p.stops));
        let a = atlas::render_palette_atlas(rs, 0, &[AtlasPalette { lut: l.entries, smooth: l.smooth }], size, 1, None).ok()?;
        let cell = atlas::read_cell(rs, &a, 0);
        atlas::free_palette_atlas(rs, a);
        cell
    }

    /// The size the steps that compare pictures read the view at: 320 wide and the view's aspect in
    /// rows, keeping the last such step's height while it is within a row of the view's. Rounded
    /// afresh each step, it flipped at a view near 942 wide: 942.3125 gave 242 rows and 942.0 gave
    /// 243, when a step's panel rows changed the panel's width by a third of a pixel, and every
    /// comparison with an earlier step then found two sizes (stage B2's walk, 2026-12-17: four
    /// standing-wave steps, twice). Coarser rows do not do: an export at the size is framed by its
    /// own aspect and the view's read is stretched to it, so `basin-export-is-the-view` went from
    /// 1.67 to 3.23 (of 3.0 allowed) at 240 rows, 1% off; within a row it is 0.4% at most.
    fn uitest_inside_size(&self, ut: &UiTest) -> [u32; 2] {
        let aspect = (self.viewport.height_px / self.viewport.width_px.max(1.0)).clamp(0.2, 5.0);
        let rows = 320.0 * aspect;
        let last = ut
            .results
            .iter()
            .rev()
            .find_map(|r| r.inside_view.as_ref().map(|v| v.1));
        match last {
            Some(s) if s[0] == 320 && (s[1] as f64 - rows).abs() < 1.0 => s,
            _ => [320, rows.round().max(8.0) as u32],
        }
    }

    /// An export of the view at `size`, one sample a pixel, on the window's device (as the
    /// Misiurewicz thumbnails render), as RGBA8: the export path's coloring, held against the screen's.
    fn uitest_export_view(&self, size: [u32; 2]) -> Option<Vec<u8>> {
        self.uitest_export_view_with(size, |_| {})
    }

    /// [`Self::uitest_export_view`] with the request changed by `edit` after it is built.
    fn uitest_export_view_with(&self, size: [u32; 2], edit: impl FnOnce(&mut fractadyne_gpu::ExportRequest)) -> Option<Vec<u8>> {
        self.uitest_export_on(&self.sheet_cell_viewport(size), size, edit)
    }

    /// An export of `vp` at `size`, one sample a pixel, on the window's device, the request changed by
    /// `edit` after it is built, as RGBA8.
    fn uitest_export_on(
        &self,
        vp: &fractadyne_core::Viewport,
        size: [u32; 2],
        edit: impl FnOnce(&mut fractadyne_gpu::ExportRequest),
    ) -> Option<Vec<u8>> {
        let rs = self.render_state.as_ref()?;
        let mut req = self.current_export_request_for(vp, self.julia_mode && !self.dual);
        req.width = size[0];
        req.height = size[1];
        req.ss = 1;
        edit(&mut req);
        let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
        let r = fractadyne_gpu::render_export(&rs.device, &rs.queue, &req, &progress, &cancel).ok()?;
        Some(fractadyne_export::to_srgb8(&r.pixels))
    }

    /// The canvas's size (in the dual view, the set's pane's), as an export of it is made.
    fn uitest_canvas_size(&self) -> [u32; 2] {
        let [_, _, w, h] = self.uitest_view_rect_px();
        [w, h]
    }

    /// The main view's rect in a screenshot, physical px `[x, y, w, h]`: the canvas, or in the dual
    /// view its first pane, the set's (stage 3 step 4 case 4), which starts where the canvas does
    /// and is `self.viewport`'s size. Every crop the walk holds against an export of the view.
    fn uitest_view_rect_px(&self) -> [u32; 4] {
        let size = [self.viewport.width_px, self.viewport.height_px];
        main_view_rect_px(self.central_rect_px, self.dual, size)
    }

    /// Mean |difference| of the luma averaged over 12-pixel blocks, across the canvas's middle 60%,
    /// the screenshot against an export of the canvas's size. Blocks, not pixels: at depth a view is
    /// mostly sub-pixel dust, where the two drawings' sampling alone differs by tens of levels a
    /// pixel (25 measured, the turned steps' view unturned), while a picture that is turned or out of
    /// place moves whole blocks.
    fn uitest_canvas_diff(&self, image: &egui::ColorImage, e: &[u8]) -> Option<f64> {
        const B: usize = 12;
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(|v| v as usize);
        let iw = image.size[0];
        if cw < 10 * B || ch < 10 * B || e.len() < cw * ch * 4 {
            return None;
        }
        let luma = |r: u8, g: u8, b: u8| 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
        let (mut sum, mut n) = (0.0, 0usize);
        for by in (ch / 5..ch * 4 / 5 - B).step_by(B) {
            for bx in (cw / 5..cw * 4 / 5 - B).step_by(B) {
                let (mut a, mut b) = (0.0, 0.0);
                for y in by..by + B {
                    for x in bx..bx + B {
                        let p = *image.pixels.get((cy + y) * iw + cx + x)?;
                        let q = &e[(y * cw + x) * 4..][..4];
                        a += luma(p.r(), p.g(), p.b());
                        b += luma(q[0], q[1], q[2]);
                    }
                }
                sum += (a - b).abs() / (B * B) as f64;
                n += 1;
            }
        }
        Some(sum / n.max(1) as f64)
    }

    /// The formula slider steps' checks. A base step returns an export of its view, which the drag
    /// after it is held against too (the value it started from), and how far the live picture is
    /// from it (the CONTROL: how far the two differ anyway).
    fn uitest_formula_slider_checks(&self, sc: Screen, ut: &UiTest, image: &egui::ColorImage, checks: &mut Vec<Check>) -> (Option<f64>, Option<(Vec<u8>, u64, f32)>) {
        let deep = matches!(sc, Screen::FormulaSliderDeepBase | Screen::FormulaSliderDeep);
        let verdict = |ok: bool| if ok { Verdict::Pass } else { Verdict::Fail };
        let (value, key, sliders) = match self.custom.as_ref() {
            Some(c) => (c.params[0].0, c.shader.key, self.shown_formula_sliders()),
            None => (f64::NAN, 0, Vec::new()),
        };
        let now = self.uitest_export_view(self.uitest_canvas_size());
        let off = now.as_deref().and_then(|e| self.uitest_canvas_diff(image, e));
        let mode = self.render_mode(self.fractal, false, self.viewport.magnification());
        let right_mode = mode.is_direct() != deep;
        let track = self.perf.layout.formula_track;
        // ⭐No value widens the panel: every one of the four steps has the first one's width. (A long
        // number beside the deep slider's did, so a drag could resize the picture, 2026-11-30.)
        let width = self.perf.layout.right_panel.map_or(f32::NAN, |r| r.width());
        let first_w = ut.results.iter().find_map(|r| r.slider_base.as_ref().map(|b| b.2)).unwrap_or(width);
        checks.push(Check {
            name: "formula-slider-panel-width".into(),
            verdict: verdict((width - first_w).abs() < 0.5),
            detail: format!("the panel is {width:.1} points wide at {value:e}; it was {first_w:.1} at the first slider step"),
        });
        if matches!(sc, Screen::FormulaSliderBase | Screen::FormulaSliderDeepBase) {
            // The text's default, as no value was given, on the one slider it names.
            let ok = sliders.len() == 1 && value == sliders[0].default && track.is_some() && right_mode && off.is_some_and(|d| d.is_finite());
            checks.push(Check {
                name: "formula-slider-shown".into(),
                verdict: verdict(ok),
                detail: format!("sliders {sliders:?}; value {value:e}; the track at {track:?}; {mode:?}; the live picture against an export of it: {off:?} levels (the control)"),
            });
            return (off, now.map(|e| (e, key, width)));
        }
        let base = if deep { "formula-slider-deep-base" } else { "formula-slider-base" };
        let base = ut.results.iter().rev().find(|r| r.name == base);
        let control = base.and_then(|r| r.live_export_diff);
        let (first, first_key) = base.and_then(|r| r.slider_base.as_ref()).map_or((None, 0), |(e, k, _)| (Some(e.as_slice()), *k));
        let old = first.and_then(|e| self.uitest_canvas_diff(image, e));
        // Where it was let go, along the range, to within a tenth of it (the handle's own width).
        let along = sliders.first().map(|s| (value - s.min) / (s.max - s.min));
        let moved = along.is_some_and(|a| (a - f64::from(UITEST_SLIDER_DRAG.1)).abs() < 0.1);
        let right = matches!((off, old, control), (Some(a), Some(o), Some(c)) if a <= 2.0 * c + 3.0 && o >= 4.0 * a.max(1.0));
        checks.push(Check {
            name: "formula-slider-drag".into(),
            verdict: verdict(moved && right && right_mode),
            detail: format!(
                "dragged to {along:?} of its range (let go at {}), value {value:e}, {} pointer events left; {mode:?}; the live picture against a fresh export {off:?} levels, \
                 against the first value's {old:?}, the control {control:?}; {} references thrown away for older values",
                UITEST_SLIDER_DRAG.1,
                self.harness.uitest_pointer.len(),
                self.perf.other_values_refs[0],
            ),
        });
        let ready = self.custom.as_ref().zip(self.render_state.as_ref()).is_some_and(|(c, rs)| fractadyne_gpu::custom_ready(rs, &c.shader));
        let gap = ut.max_gap_ms;
        checks.push(Check {
            name: "formula-slider-no-compile".into(),
            verdict: verdict(first_key != 0 && key == first_key && ready && gap < 400.0),
            detail: format!("the module {key:x} (it was {first_key:x}), its pipelines ready: {ready}; the longest gap between frames {gap:.0} ms"),
        });
        (off, None)
    }

    /// Down on the slider's track where its value is, [`UITEST_LONG_DRAG`] moves by way of
    /// [`UITEST_LONG_DRAG_TURN`], and up at [`UITEST_LONG_DRAG_END`].
    fn uitest_queue_long_drag(&mut self) {
        use crate::UiPointer::{FormulaTrackMove, FormulaTrackPress, FormulaTrackRelease};
        let (from, to) = (UITEST_SLIDER_DRAG.0, UITEST_LONG_DRAG_END);
        let turn = UITEST_LONG_DRAG_TURN;
        let (out, back) = (turn - from, turn - to);
        let along = |k: usize| {
            let d = k as f32 / UITEST_LONG_DRAG as f32 * (out + back);
            if d < out { from + d } else { turn - (d - out) }
        };
        let mut q: std::collections::VecDeque<_> = [FormulaTrackMove(from), FormulaTrackPress(from)].into_iter().collect();
        q.extend((1..=UITEST_LONG_DRAG).map(|k| FormulaTrackMove(along(k))));
        q.extend([FormulaTrackMove(to), FormulaTrackRelease(to)]);
        self.harness.uitest_dial_seen = None;
        self.harness.uitest_dial_waits = 0;
        self.harness.uitest_pointer = q;
    }

    /// Whether the values of a `tour-values-*` step's tour or a `formula-slider-*long` step's drag
    /// are moving now; None once it is over.
    fn uitest_values_moving(&self) -> Option<bool> {
        if let Some(pb) = self.playback.as_ref() {
            return (!pb.finished).then_some(pb.cur_t > 0.5 && pb.cur_t < 3.0);
        }
        // Moving from the press to the release (the two events before it are the move and the press).
        let left = self.harness.uitest_pointer.len();
        (left > 0).then_some(left <= UITEST_LONG_DRAG + 2)
    }

    /// One frame of a `tour-values-*` step's tour, or of a `formula-slider-*long` step's drag, before
    /// it is drawn ([`TourSeen`]).
    fn uitest_watch_tour(&self, seen: &mut TourSeen, now: Instant) {
        let Some(gliding) = self.uitest_values_moving() else {
            if seen.took_s == 0.0 {
                seen.took_s = seen.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
            }
            return;
        };
        seen.frames += 1;
        let value = self.custom.as_ref().map(|c| c.shader.picture);
        if value != seen.last_value {
            seen.values += 1;
            seen.last_value = value;
            seen.owed_since.get_or_insert(now);
        }
        let why = self.perf.gpu_ran_why[0];
        let passes = why[0] + why[1];
        let started = passes > seen.passes;
        seen.passes = passes;
        seen.pictures += u32::from(started);
        if started && seen.starts.len() < 12 {
            seen.starts.push(seen.started.map_or(0.0, |s| now.duration_since(s).as_secs_f32()));
        }
        if let Some(at) = seen.owed_since {
            seen.owed_ms = seen.owed_ms.max(now.duration_since(at).as_secs_f64() * 1000.0);
        }
        if started {
            seen.owed_since = None;
        }
        if let Some(at) = seen.last_picture.filter(|_| gliding) {
            seen.longest_ms = seen.longest_ms.max(now.duration_since(at).as_secs_f64() * 1000.0);
        }
        // Outside the glide nothing changes, so nothing is owed a picture.
        if started || !gliding {
            seen.last_picture = Some(now);
        }
    }

    /// Stage 3 (`VALUE_REFRESH` 2), the deep steps: a value refresh's picture that came up while the values
    /// moved is captured (at most [`VALUE_SHOTS`]): the values the refresh running at the last frame drew
    /// are the ones on screen now. The screenshot comes back next frame, while the screen still shows
    /// that picture (the next refresh's display gate holds it); the export it is held against waits for
    /// the step's end ([`Self::uitest_value_exports`]), off the frames being watched.
    fn uitest_watch_value_pictures(&self, ctx: &egui::Context, seen: &mut TourSeen) {
        // The grid and color of the frame a capture was asked on, noted as its panes were drawn
        // (`uitest_note_drawn`), here by the next frame's hook. ⚠`update` runs this hook, then steps
        // `frame_idx`, then draws the panes: the frame asked at N is noted as N + 1.
        if let Some(shot) = seen.value_shot.as_mut().filter(|s| s.drawn.is_none()) {
            shot.drawn = self.harness.uitest_drawn.filter(|d| d.frame == shot.asked + 1);
        }
        if seen.value_shot.as_ref().is_some_and(|s| s.image.is_none()) {
            let reply = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            match (reply, seen.value_shot.take()) {
                // Without its frame's grid there is nothing fair to hold it against: lost.
                (Some(_), Some(shot)) if shot.drawn.is_none() => seen.value_lost += 1,
                (Some(image), Some(mut shot)) => {
                    shot.image = Some(image);
                    seen.value_shots.push(shot);
                }
                (None, Some(shot)) if self.perf.frame_idx <= shot.asked + 10 => seen.value_shot = Some(shot),
                (None, Some(_)) => seen.value_lost += 1,
                _ => {}
            }
        }
        let shown = self.ref_cache[0].shown_values;
        let came_up = seen.value_pin.filter(|&(values, _)| shown == Some(values) && seen.value_shown != shown);
        if let Some((values, pass_res)) = came_up {
            // ⛔A picture of these values that came up as the second card's frame is that frame, at ITS
            // size: the window's pass of the same values gave way to it (`supersedes_values`).
            // Exported at the pass's 243x183 against a sharp 975x735 frame on screen, two of eight
            // pictures read 2.8 and 3.0 levels from their own values' export, the rest 1.7-1.9 at
            // 487x367 (RTX 3070 window, RTX 3080 worker, 2026-12-06).
            let worker = self.uitest_worker_shown();
            let res = worker.unwrap_or(pass_res);
            let formula = self.drawn[0].formula.clone().filter(|f| f.shader.picture == values);
            let room = seen.value_shot.is_none() && seen.value_shots.len() < VALUE_SHOTS;
            if let (Some(formula), true, Some(true)) = (formula, room, self.uitest_values_moving()) {
                let asked = self.perf.frame_idx;
                seen.value_shot = Some(ValueShot {
                    formula,
                    res,
                    asked,
                    image: None,
                    drawn: None,
                    worker: worker.is_some(),
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
        seen.value_shown = shown;
        seen.value_pin = self.perf.pin[0].as_ref().filter(|p| p.value).map(|p| (p.values, p.resolution.get()));
    }

    /// Stage 3: each picture [`Self::uitest_watch_value_pictures`] captured, against an export at its
    /// own values and one at the values the step began with, both on the grid of the frame it shows
    /// ([`Self::uitest_export_drawn`], [`Self::uitest_cells_diff`]), and the two exports against each
    /// other ([`exports_apart`]), once the step is over ([`Self::uitest_value_pictures_check`] reads
    /// them). The pictures are kept to be written after the step's screenshot.
    ///
    /// ⛔Each export builds ITS OWN reference. In a deep view a formula's values are in its reference
    /// orbit, and `z^2 + c + p1`'s p1 ONLY there (the step of the pixels' differences from it has
    /// none). An export that swapped only the shader kept the reference of the step's last values, so
    /// both came out the last values' picture: 57.7 levels from the RX 6800 XT's first capture, each,
    /// 2026-12-01. So `self.custom` is swapped for each export and put back after:
    /// [`Self::current_export_request_for`] builds a fresh reference from it and leaves the live
    /// view's alone.
    fn uitest_value_exports(&mut self, ut: &mut UiTest, step: &Step) {
        if !deep_value_step(&step.kind) {
            return;
        }
        let idx = ut.idx;
        let Some(seen) = ut.tour_seen.as_mut() else { return };
        let saved = self.custom.clone();
        let first_formula = seen.first_formula.clone();
        let mut diffs = Vec::new();
        for (i, s) in seen.value_shots.iter().enumerate() {
            let (Some(image), Some(drawn)) = (s.image.as_deref(), s.drawn) else { continue };
            let mut export = |f: &std::sync::Arc<crate::custom_formula::CustomFormula>| {
                self.custom = Some(f.clone());
                crate::diag::alive();
                self.uitest_export_drawn(s.res, &drawn)
            };
            let own = export(&s.formula);
            let first = first_formula.as_ref().and_then(&mut export);
            let diff = |e: &Option<Vec<u8>>| e.as_deref().and_then(|e| self.uitest_cells_diff(image, e, s.res));
            let apart = own.as_deref().zip(first.as_deref()).and_then(|(a, b)| exports_apart(a, b, s.res));
            diffs.push([diff(&own), diff(&first), apart]);
            let name = |what: &str| format!("{idx:02}-{}-value{i}-{what}.png", step.name);
            if let Some((size, canvas, cells)) = self.uitest_canvas_cells(image, s.res) {
                seen.value_pngs.push((name("screen"), size, canvas));
                seen.value_pngs.push((name("cells"), s.res, cells));
            }
            for (what, e) in [("export-own", own), ("export-first", first)] {
                if let Some(e) = e {
                    seen.value_pngs.push((name(what), s.res, e));
                }
            }
        }
        self.custom = saved;
        seen.value_diffs = diffs;
    }

    /// An export of the view at `res` on the grid of a frame the window drew, colored as it was.
    /// ⛔Not [`Self::uitest_export_view`]'s square pixels: a reduced frame fills the canvas on both
    /// axes (the GPU's step is the span over the texture's size, each axis), its texels not square.
    /// Square pixels fitted to the height were 1.85% wider at 32x23 on a 975x714 canvas, their
    /// columns drifted off the frame's, and the dust of a right picture read 2.4-7.3 levels off it,
    /// the more the farther from the center column (RTX 3080, 2026-12-02; on the frame's grid,
    /// 0.9-1.7). The request is built over a region that holds the frame's on both axes, so its
    /// reference serves it, then narrowed to the frame's; a frame wider than that is not compared
    /// (logged; the check then reads it as off).
    fn uitest_export_drawn(&self, res: [u32; 2], d: &DrawnFrame) -> Option<Vec<u8>> {
        let mut vp = self.viewport.clone();
        vp.set_size(f64::from(res[0]), f64::from(res[1]));
        let fit = (self.viewport.width_px / f64::from(res[0].max(1))).max(self.viewport.height_px / f64::from(res[1].max(1)));
        vp.units_per_pixel = self.viewport.units_per_pixel * fractadyne_core::FloatExp::from_f64(fit);
        let wide = std::cell::Cell::new(false);
        let e = self.uitest_export_on(&vp, res, |r| {
            let span = d.span_in(r);
            if span.x <= r.span_mantissa.x * 1.000_001 && span.y <= r.span_mantissa.y * 1.000_001 {
                r.span_mantissa = span;
            } else {
                crate::diag::log_line(
                    "harness",
                    &format!("uitest: a value picture's frame spans {span:?}, past its export's {:?}: not compared", r.span_mantissa),
                );
                wide.set(true);
            }
            d.color_onto(r);
        });
        e.filter(|_| !wide.get())
    }

    /// Note the size of a second card's frame the main view takes in (`render.rs`, after `live_take`),
    /// for a `--uitest` value picture's exports ([`Self::uitest_worker_shown`]). Nothing outside a UI
    /// test.
    pub(crate) fn uitest_note_worker_frame(&mut self, v: usize, res: [u32; 2]) {
        if v == 0 && self.harness.uitest.is_some() {
            self.harness.uitest_worker_res = Some(res);
        }
    }

    /// The size of the second card's frame on the main view's screen, if the texture's latest picture
    /// is one (`frozen_by_worker`: a frame of its own or a pin's latch clears it), noted as it was
    /// taken in ([`Self::uitest_note_worker_frame`]).
    fn uitest_worker_shown(&self) -> Option<[u32; 2]> {
        self.harness
            .uitest_worker_res
            .filter(|_| self.ref_cache[0].frozen_by_worker)
    }

    /// Note the grid and color of the frame the window is drawing ([`DrawnFrame`]), for a `--uitest`
    /// value picture's exports. Nothing outside a UI test.
    pub(crate) fn uitest_note_drawn(&mut self, p: &fractadyne_gpu::MandelbrotParams) {
        if self.harness.uitest.is_none() {
            return;
        }
        self.harness.uitest_drawn = Some(DrawnFrame {
            frame: self.perf.frame_idx,
            span: p.span_mantissa,
            delta_exp: p.delta_exp,
            cycle: p.cycle,
            offset: p.offset,
            norm_mode: p.norm_mode,
            norm_lo: p.norm_lo,
            equalize: p.equalize,
            palette_fade: p.palette_fade,
            aa_filter: p.aa_filter,
            aa_palette: p.aa_palette,
            aa_sample: p.aa_sample,
        });
    }

    /// The screenshot's canvas (its size, RGBA8) and its average over the cells one pixel of `res`
    /// covers (RGBA8: what [`Self::uitest_cells_diff`] holds against an export).
    fn uitest_canvas_cells(&self, image: &egui::ColorImage, res: [u32; 2]) -> Option<([u32; 2], Vec<u8>, Vec<u8>)> {
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(|v| v as usize);
        let (rw, rh) = (res[0] as usize, res[1] as usize);
        let iw = image.size[0];
        if rw == 0 || rh == 0 || cw < rw || ch < rh || cx + cw > iw || (cy + ch) * iw > image.pixels.len() {
            return None;
        }
        let px = |x: usize, y: usize| image.pixels[(cy + y) * iw + cx + x];
        let mut canvas = Vec::with_capacity(cw * ch * 4);
        for y in 0..ch {
            for x in 0..cw {
                let p = px(x, y);
                canvas.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
        }
        let mut cells = Vec::with_capacity(rw * rh * 4);
        for y in 0..rh {
            for x in 0..rw {
                let (mut a, mut m) = ([0.0f64; 3], 0usize);
                for py in y * ch / rh..(y + 1) * ch / rh {
                    for qx in x * cw / rw..(x + 1) * cw / rw {
                        let p = px(qx, py);
                        a[0] += f64::from(p.r());
                        a[1] += f64::from(p.g());
                        a[2] += f64::from(p.b());
                        m += 1;
                    }
                }
                let m = m.max(1) as f64;
                cells.extend_from_slice(&[(a[0] / m).round() as u8, (a[1] / m).round() as u8, (a[2] / m).round() as u8, 255]);
            }
        }
        Some(([cw as u32, ch as u32], canvas, cells))
    }

    /// Write the pictures [`Self::uitest_value_exports`] kept, after the step's screenshot: the
    /// window's checker (`onright.py`) reads the oldest picture as the window's.
    fn uitest_save_value_pictures(&self, ut: &mut UiTest) {
        let dir = ut.out_dir.clone();
        if let Some(seen) = ut.tour_seen.as_mut() {
            for (name, size, bytes) in std::mem::take(&mut seen.value_pngs) {
                uitest_save_rgba(&dir, &name, size, &bytes);
            }
        }
    }

    /// Stage 3's check of the pictures [`Self::uitest_watch_value_pictures`] captured, from
    /// [`Self::uitest_value_exports`], each judged on its own (the user, 2026-12-02): every one within
    /// 3 levels of the export at its own values ([`value_grid`]). It also counts the ones the step's first values are
    /// at least four times as far from: only those can tell values apart (one taken before the values
    /// moved far cannot, nor two exports that came out the same). With none of those it still passes
    /// and says so; the runs that read it treat that like none captured. With none captured (the
    /// setting off, or none came up while the values moved) there is nothing to hold, and it says so.
    fn uitest_value_pictures_check(&self, ut: &UiTest) -> Check {
        let seen = ut.tour_seen.clone().unwrap_or_default();
        let own: Vec<Option<f64>> = seen.value_diffs.iter().map(|d| d[0]).collect();
        let other: Vec<Option<f64>> = seen.value_diffs.iter().map(|d| d[1]).collect();
        let apart: Vec<Option<f64>> = seen.value_diffs.iter().map(|d| d[2]).collect();
        let worst = own.iter().map(|d| d.unwrap_or(f64::INFINITY)).fold(0.0, f64::max);
        let tell = seen.value_diffs.iter().filter(|d| matches!((d[0], d[1]), (Some(o), Some(f)) if f >= 4.0 * o.max(1.0))).count();
        let pass = worst <= 3.0;
        let list = |v: &[Option<f64>]| v.iter().map(|d| d.map_or("-".to_string(), |d| format!("{d:.1}"))).collect::<Vec<_>>().join(", ");
        let workers: Vec<usize> = seen
            .value_shots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.worker)
            .map(|(i, _)| i)
            .collect();
        Check {
            name: "value-pictures-own".into(),
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{} value pictures captured while the values moved ({} captures lost), at {:?}; against exports at their own values \
                 and size [{}] levels, at the values the step began with [{}]; the two exports apart [{}]; {} of them tell the values \
                 apart; judged on grids of {:?} cells; the second card's frames among them {:?}",
                own.len(),
                seen.value_lost,
                seen.value_shots.iter().map(|s| s.res).collect::<Vec<_>>(),
                list(&own),
                list(&other),
                list(&apart),
                tell,
                seen.value_shots.iter().map(|s| value_grid(s.res)).collect::<Vec<_>>(),
                workers,
            ),
        }
    }

    /// Mean |difference| of the luma between an export of `res` pixels and the screenshot's canvas
    /// averaged over the cells one of its pixels covers, on [`value_grid`] across the middle 60% of
    /// each axis: a picture a value refresh drew at 32 pixels, against the same 32 pixels, not against
    /// a full-size export that its own coarseness would put tens of levels away; a larger one, both
    /// averaged down to at most 32 cells across.
    fn uitest_cells_diff(&self, image: &egui::ColorImage, e: &[u8], res: [u32; 2]) -> Option<f64> {
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(|v| v as usize);
        let (rw, rh) = (res[0] as usize, res[1] as usize);
        let iw = image.size[0];
        if rw < 5 || rh < 5 || cw < rw || ch < rh || e.len() < rw * rh * 4 {
            return None;
        }
        let luma = |r: u8, g: u8, b: u8| 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
        let mut screen = Vec::with_capacity(rw * rh);
        for y in 0..rh {
            for x in 0..rw {
                let (mut a, mut m) = (0.0, 0usize);
                for py in y * ch / rh..(y + 1) * ch / rh {
                    for px in x * cw / rw..(x + 1) * cw / rw {
                        let p = *image.pixels.get((cy + py) * iw + cx + px)?;
                        a += luma(p.r(), p.g(), p.b());
                        m += 1;
                    }
                }
                screen.push(a / m.max(1) as f64);
            }
        }
        value_grid_diff(&screen, &rgba_luma(&e[..rw * rh * 4]), res)
    }

    /// The `tour-values-*` steps' check: the tour set many values, at home new pictures followed them,
    /// and the last one's is on screen at the end.
    fn uitest_tour_values_check(&self, deep: bool, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let name = if deep { "a deep tour's gliding values end on the last one's picture" } else { "a tour's gliding values are drawn" };
        let seen = ut.tour_seen.clone().unwrap_or_default();
        let off = self.uitest_export_view(self.uitest_canvas_size()).and_then(|e| self.uitest_canvas_diff(image, &e));
        let old = ut.first_export.as_deref().and_then(|e| self.uitest_canvas_diff(image, e));
        let last = if deep { (-4e-13, 2e-13) } else { (0.6, 0.2) };
        let value = self.custom.as_ref().map(|c| c.params[0]);
        let mode = self.render_mode(self.fractal, false, self.viewport.magnification());
        let right = matches!((off, old), (Some(a), Some(o)) if a <= 3.0 && o >= 4.0 * a.max(1.0));
        let ended = value == Some(last) && self.playback.as_ref().is_some_and(|p| p.finished) && mode.is_direct() != deep;
        // ⚠A view that needs a reference for each value draws almost none of them while they glide (3
        // or 4 pictures in 2.5 s, 2026-11-30, TODO.md): the next one comes before its picture. It must
        // still end on the last value's picture (`right`), and the app keep up.
        let moved = seen.values >= 20
            && ut.max_gap_ms <= 250.0
            && (deep || (seen.pictures >= 20 && seen.longest_ms <= 250.0));
        Check {
            name: name.into(),
            verdict: if right && ended && moved { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{mode:?}; {} frames in {:.1} s set {} values and started {} pictures; while they glided, at most {:.0} ms between two; \
                 the longest gap between frames {:.0} ms; it ended at {value:?}; the live picture against an export of it {off:?} \
                 levels, against the first value's {old:?}; {} references thrown away for older values",
                seen.frames, seen.took_s, seen.values, seen.pictures, seen.longest_ms, ut.max_gap_ms, self.perf.other_values_refs[0]
            ),
        }
    }

    /// The `formula-slider-*long` steps' check: the drag set many values, at home new pictures
    /// followed them, the app kept up, and the last value's picture is on screen at the end. In the
    /// deep view the pictures are only counted: each value needs its own reference.
    fn uitest_long_drag_check(&self, deep: bool, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let seen = ut.tour_seen.clone().unwrap_or_default();
        let off = self.uitest_export_view(self.uitest_canvas_size()).and_then(|e| self.uitest_canvas_diff(image, &e));
        let old = ut.first_export.as_deref().and_then(|e| self.uitest_canvas_diff(image, e));
        let value = self.custom.as_ref().map(|c| c.params[0].0);
        let mode = self.render_mode(self.fractal, false, self.viewport.magnification());
        let along = self.shown_formula_sliders().first().zip(value).map(|(s, v)| (v - s.min) / (s.max - s.min));
        let let_go = along.is_some_and(|a| (a - f64::from(UITEST_LONG_DRAG_END)).abs() < 0.1);
        let right = matches!((off, old), (Some(a), Some(o)) if a <= 3.0 && o >= 4.0 * a.max(1.0));
        let moved = seen.values >= 20
            && ut.max_gap_ms <= 250.0
            && (deep || (seen.pictures >= 20 && seen.owed_ms <= 100.0));
        Check {
            name: if deep { "a long deep slider drag ends on the last value's picture" } else { "a long slider drag is drawn" }.into(),
            verdict: if right && let_go && moved && mode.is_direct() != deep { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{mode:?}; {} frames in {:.1} s set {} values and started {} pictures, at {:?} s; a changed value waited at most \
                 {:.0} ms for one; the longest gap between frames {:.0} ms; let go at {along:?} of its range, value {value:?}, {} pointer events left; \
                 the live picture against an export of it {off:?} levels, against the first value's {old:?}; {} references thrown \
                 away for older values (since the app started)",
                seen.frames,
                seen.took_s,
                seen.values,
                seen.pictures,
                seen.starts,
                seen.owed_ms,
                ut.max_gap_ms,
                self.harness.uitest_pointer.len(),
                self.perf.other_values_refs[0]
            ),
        }
    }

    /// The `formula-slider-deep-inside` step's check: the long drag's (the last value's picture on screen,
    /// far from the first value's; let go where meant; the app kept up), and the step tests what it is
    /// named after: the last values' export is one color, the inside's (nothing escaped). Its own name, so
    /// a judge can tell it from the deep long drag's.
    fn uitest_inside_drag_check(&self, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let mut c = self.uitest_long_drag_check(true, ut, image);
        let export = self.uitest_export_view(self.uitest_canvas_size());
        let inside = export.as_deref().is_some_and(|e| e.len() >= 4 && e.chunks_exact(4).all(|p| p == &e[..4]));
        c.name = "a deep slider drag over values that put the whole view inside ends on its picture".into();
        if !inside {
            c.verdict = Verdict::Fail;
        }
        c.detail = format!("the last values' export one color (all inside): {inside}; {}", c.detail);
        c
    }

    /// The `formula-slider-deep-fe` step's check: the long drag's, and the view was floatexp (what the step is
    /// named after). Its passes' sizes and times are the judge's, from the frame records.
    fn uitest_fe_drag_check(&self, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let mut c = self.uitest_long_drag_check(true, ut, image);
        let fe = self.render_mode(self.fractal, false, self.viewport.magnification()).is_floatexp();
        c.name = "a deep slider drag in a floatexp view ends on the last value's picture".into();
        if !fe {
            c.verdict = Verdict::Fail;
        }
        c.detail = format!("floatexp: {fe}; {}", c.detail);
        c
    }

    /// Case 7's check (`formula-slider-deep-slow` and `-held`): the long drag's, with the step's own holds left out of its
    /// frame gap, and the step did what it is named after: it held the UI thread as planned ([`UiHold`]), on every frame
    /// of the drag, or exactly once per [`UITEST_HOLD_EVERY`] moves and on the [`UITEST_HOLD_AFTER`] frames after the
    /// release. Its own name, so a judge can tell it from the deep long drag's.
    fn uitest_held_drag_check(&self, sc: Screen, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let mut c = self.uitest_long_drag_check(true, ut, image);
        let h = self.harness.uitest_hold.clone().unwrap_or_default();
        let slow = matches!(sc, Screen::FormulaSliderDeepSlow);
        let planned = if slow {
            h.holds as usize > UITEST_LONG_DRAG
        } else {
            h.holds as usize == UITEST_LONG_DRAG / UITEST_HOLD_EVERY + UITEST_HOLD_AFTER as usize
        };
        c.name = if slow {
            "a deep slider drag with every frame held ends on the last value's picture"
        } else {
            "a deep slider drag with frames held a second ends on the last value's picture"
        }
        .into();
        if !planned {
            c.verdict = Verdict::Fail;
        }
        c.detail = format!(
            "{} holds, {:.0} ms in all, as planned: {planned}; {}",
            h.holds, h.held_ms, c.detail
        );
        c
    }

    /// Case 4's check (`formula-slider-deep-dual`): the long drag's, on the set's pane (the walk's
    /// crops and exports take it in the dual view, [`Self::uitest_view_rect_px`]), and the view was
    /// dual (what the step is named after). Each view's values, from the frame records, are the
    /// judge's.
    fn uitest_dual_drag_check(&self, ut: &UiTest, image: &egui::ColorImage) -> Check {
        let mut c = self.uitest_long_drag_check(true, ut, image);
        let dual = self.dual;
        c.name =
            "a deep slider drag in the dual view ends on the last value's picture in the set's pane"
                .into();
        if !dual {
            c.verdict = Verdict::Fail;
        }
        let pane = self.uitest_view_rect_px();
        c.detail = format!("dual: {dual}, the set's pane {pane:?} px; {}", c.detail);
        c
    }

    /// The `formula-slice-*` steps' check: the live picture is the slice's, against an export of it
    /// and one of the formula without it. Flat, the two are the same.
    fn uitest_slice_check(&self, sc: Screen, image: &egui::ColorImage) -> Check {
        use fractadyne_core::ir::slice::Axis;
        let size = self.uitest_canvas_size();
        let own = self.uitest_export_view(size).and_then(|e| self.uitest_canvas_diff(image, &e));
        let plain = self.custom.as_ref().and_then(|c| c.with_slice(None).ok()).map(|c| c.shader);
        let without = plain.and_then(|s| self.uitest_export_view_with(size, |r| r.custom = Some(s))).and_then(|e| self.uitest_canvas_diff(image, &e));
        let (flat, start) = (matches!(sc, Screen::FormulaSliceFlat), matches!(sc, Screen::FormulaSliceStart));
        let slice = self.custom.as_ref().and_then(|c| c.slice.clone());
        let asked = slice.as_ref().is_some_and(|s| {
            s.axis == if start { Axis::Start } else { Axis::Param(0) } && s.slope == if flat { (0.0, 0.0) } else { UITEST_SLICE_SLOPE }
        });
        let right = match (own, without) {
            (Some(a), Some(b)) => a <= 3.0 && if flat { b <= 3.0 } else { b >= 4.0 * a.max(1.0) },
            _ => false,
        };
        let deep = self.custom.as_ref().map(|c| c.shader.perturbation.is_ok());
        Check {
            name: "a slice is drawn".into(),
            verdict: if asked && right && deep == Some(!start) && self.formula_dialog.pending.is_none() { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{:?}; the live picture against an export of it {own:?} levels, against one without the slice {without:?}; it may go deep: {deep:?}",
                slice.map(|s| s.line())
            ),
        }
    }

    /// The `formula-value*` steps' check: the second value's picture is on screen, the same module's.
    fn uitest_formula_value_checks(&self, sc: Screen, ut: &UiTest, image: &egui::ColorImage, checks: &mut Vec<Check>) {
        let (value, resumable) = self.custom.as_ref().map_or((f64::NAN, false), |c| (c.params[0].0, c.shader.resumable));
        let ready = self.custom.as_ref().zip(self.render_state.as_ref()).is_some_and(|(c, rs)| fractadyne_gpu::custom_ready(rs, &c.shader));
        let off = self.uitest_export_view(self.uitest_canvas_size()).and_then(|e| self.uitest_canvas_diff(image, &e));
        let old = ut.first_export.as_deref().and_then(|e| self.uitest_canvas_diff(image, e));
        let right = matches!((off, old), (Some(a), Some(o)) if a <= 3.0 && o >= 4.0 * a.max(1.0));
        let kind = resumable == matches!(sc, Screen::FormulaValue);
        let ok = right && kind && ready && value == UITEST_SECOND_VALUE && self.formula_dialog.pending.is_none();
        checks.push(Check {
            name: "formula-value-applied".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "value {value}, in chunks: {resumable}, its pipelines ready: {ready}; the live picture against a fresh export {off:?} levels, against the first value's {old:?}"
            ),
        });
    }

    /// The turned steps' checks (design/view-rotation.md, R3), on the view the step leaves:
    /// - `turned-live-base`: the live picture's mean luma difference (12-pixel blocks) from an export
    ///   of the same view at the canvas's size (the CONTROL: how far the two differ anyway), returned
    ///   for the next;
    /// - `turned-live`: at 30 degrees, no more than twice that (plus 3 levels), and an export at 0
    ///   degrees at least four times as far (so the comparison can tell the angle at all);
    /// - `turned-drag`: the plane point under the press is under the release, within 2 pixels;
    /// - `turned-click`: the clicked plane point is the new center, within 0.75 of the old view's
    ///   pixels, the view `TURNED_CLICK_FACTOR` times deeper.
    fn uitest_turned_checks(&self, sc: Screen, ut: &UiTest, image: &egui::ColorImage, checks: &mut Vec<Check>) -> Option<f64> {
        let step = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
        let vp = &self.viewport;
        let at = |f: (f32, f32)| (f64::from(f.0) * vp.width_px, f64::from(f.1) * vp.height_px);
        let verdict = |ok: bool| if ok { Verdict::Pass } else { Verdict::Fail };
        match sc {
            Screen::TurnedLiveBase | Screen::TurnedLive => {
                let against = |e: &[u8]| self.uitest_canvas_diff(image, e);
                let size = self.uitest_canvas_size();
                let at_angle = self.uitest_export_view(size).and_then(|e| against(&e));
                if matches!(sc, Screen::TurnedLiveBase) {
                    checks.push(Check {
                        name: "turned-live-control".into(),
                        verdict: verdict(at_angle.is_some_and(|d| d.is_finite())),
                        detail: format!("unturned, the live picture against an export of it: {at_angle:?} levels (the control)"),
                    });
                    return at_angle;
                }
                let wrong = self.uitest_export_view_with(size, |r| r.rotation = 0.0).and_then(|e| against(&e));
                let base = step("turned-live-base").and_then(|r| r.live_export_diff);
                let ok = match (at_angle, wrong, base) {
                    (Some(a), Some(w), Some(b)) => a <= 2.0 * b + 3.0 && w >= 4.0 * a.max(1.0),
                    _ => false,
                };
                checks.push(Check {
                    name: "turned-live-matches-its-export".into(),
                    verdict: verdict(ok),
                    detail: format!(
                        "turned {TURNED_DEG}: the live picture against an export at its angle {at_angle:?} levels, at 0 {wrong:?}; unturned the two differ by {base:?}"
                    ),
                });
                at_angle
            }
            Screen::TurnedDrag => {
                let Some(before) = ut.turned_before.as_ref() else {
                    checks.push(Check { name: "turned-drag-follows-the-pointer".into(), verdict: Verdict::Fail, detail: "no view recorded before the drag".into() });
                    return None;
                };
                let (p0, p1) = (at(TURNED_DRAG.0), at(TURNED_DRAG.1));
                let c = before.pixel_to_complex(p0.0, p0.1);
                let (x, y) = vp.complex_to_pixel(&c.0, &c.1);
                let off = (x - p1.0).hypot(y - p1.1);
                let moved = {
                    let (bx, by) = before.complex_to_pixel(&vp.center_x, &vp.center_y);
                    (bx - before.width_px * 0.5).hypot(by - before.height_px * 0.5)
                };
                checks.push(Check {
                    name: "turned-drag-follows-the-pointer".into(),
                    verdict: verdict(off < 2.0 && moved > 50.0),
                    detail: format!(
                        "turned {}: the point under the press at ({:.1}, {:.1}) is now at ({x:.1}, {y:.1}), the release at ({:.1}, {:.1}): {off:.2} px off; the view moved {moved:.0} px",
                        vp.rotation, p0.0, p0.1, p1.0, p1.1
                    ),
                });
                None
            }
            Screen::TurnedClick => {
                let Some(before) = ut.turned_before.as_ref() else {
                    checks.push(Check { name: "turned-click-lands-on-the-point".into(), verdict: Verdict::Fail, detail: "no view recorded before the click".into() });
                    return None;
                };
                let p = at(TURNED_CLICK);
                let (x, y) = before.complex_to_pixel(&vp.center_x, &vp.center_y);
                let off = (x - p.0).hypot(y - p.1);
                let deeper = vp.log2_magnification() - before.log2_magnification();
                let want = f64::from(TURNED_CLICK_FACTOR).log2();
                checks.push(Check {
                    name: "turned-click-lands-on-the-point".into(),
                    verdict: verdict(off < 0.75 && (deeper - want).abs() < 0.01 && vp.rotation == before.rotation),
                    detail: format!(
                        "turned {}: the new center is at ({x:.2}, {y:.2}) of the view before, the click at ({:.2}, {:.2}): {off:.3} px off; {deeper:.3} octaves deeper (want {want:.3})",
                        vp.rotation, p.0, p.1
                    ),
                });
                None
            }
            Screen::MisiDiveB => {
                let m = self.autopilot.misi.as_ref();
                let lam = m.and_then(|m| Some((m.repeat_oct?, m.twist_deg?)));
                let anchor = self.autopilot.misi_turn_anchor;
                let l2 = vp.log2_magnification();
                let (ok, detail) = match (lam, anchor) {
                    (Some((repeat, twist)), Some((rot0, l20))) => {
                        let want = crate::autopilot::misi_counter_turn(rot0, l20, l2, repeat, twist).unwrap_or(f64::NAN);
                        let off = fractadyne_core::wrap_rotation(vp.rotation - want).abs();
                        let dived = l2 - l20;
                        (
                            off < 0.5 && dived > repeat,
                            format!(
                                "({:?}) twist {twist:.2} degrees every {repeat:.3} octaves; dived {dived:.2} octaves from the lock-on (2^{l20:.2}, {rot0:.2} degrees): the view at {:.2} degrees, the counter-rotation's {want:.2} ({off:.3} off)",
                                m.map(|m| (m.preperiod, m.period)),
                                vp.rotation
                            ),
                        )
                    }
                    _ => (false, format!("no target with a multiplier ({:?}) or no lock-on ({anchor:?}) after 30 s", m.map(|m| (m.preperiod, m.period)))),
                };
                checks.push(Check { name: "misi-dive-holds-the-spiral".into(), verdict: verdict(ok), detail });
                None
            }
            Screen::TurnedKeys => {
                checks.push(Check {
                    name: "turned-keys".into(),
                    verdict: verdict((vp.rotation - 29.0).abs() < 1e-9),
                    detail: format!("[, [ and Shift+]: the view at {} degrees (want 29)", vp.rotation),
                });
                None
            }
            Screen::TurnedCtrlDrag => {
                let Some(before) = ut.turned_before.as_ref() else {
                    checks.push(Check { name: "turned-ctrl-drag".into(), verdict: Verdict::Fail, detail: "no view recorded before the drag".into() });
                    return None;
                };
                let turned = fractadyne_core::wrap_rotation(vp.rotation - before.rotation);
                let still = vp.center_x == before.center_x && vp.center_y == before.center_y && vp.units_per_pixel == before.units_per_pixel;
                checks.push(Check {
                    name: "turned-ctrl-drag".into(),
                    verdict: verdict((turned - 90.0).abs() < 1.0 && still),
                    detail: format!("Ctrl+drag from right of the center to above it: turned {turned:.3} degrees (want 90, within 1), the center and depth unchanged: {still}"),
                });
                None
            }
            Screen::TurnedDial | Screen::TurnedDialReset => {
                let (want, what) = if matches!(sc, Screen::TurnedDial) { (90.0, "a press on the dial's left edge turns the view a quarter turn") } else { (0.0, "a double-click puts it back upright") };
                let ok = (vp.rotation - want).abs() < 3.0 && self.perf.layout.view_dial.is_some();
                checks.push(Check {
                    name: if matches!(sc, Screen::TurnedDial) { "turned-dial-press".into() } else { "turned-dial-double-click".into() },
                    verdict: verdict(ok),
                    detail: format!("{what}: the view at {:.2} degrees (want {want}, within 3); the dial drawn at {:?}", vp.rotation, self.perf.layout.view_dial),
                });
                None
            }
            _ => None,
        }
    }

    /// The `walk-back-again` step's check (2026-11-29): its picture is `walk-back-smooth`'s to well
    /// under a level, where `walk-back-trap`'s is another (the control that the trap was drawn
    /// between them). Both Smooth pictures must be a finished walk's and the trap's must not, or the
    /// step never met what it is for. A card that cannot walk this view has nothing to lose: a
    /// warning says so.
    fn uitest_walk_back_check(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, walked: bool, checks: &mut Vec<Check>) {
        let step = |name: &str| ut.results.iter().rev().find(|r| r.name == name);
        let mean = |r: Option<&StepResult>| -> Option<f64> {
            let (px, _) = view?;
            let (prev, _) = r?.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.iter().zip(prev).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (a, b))| (*a as f64 - *b as f64).abs()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        };
        let (smooth, trap) = (step("walk-back-smooth"), step("walk-back-trap"));
        let (same, other) = (mean(smooth), mean(trap));
        let walks = (smooth.map(|r| r.walked), trap.map(|r| r.walked), walked);
        let can = crate::render::actuators::can_chunk(self.perf.actuators.as_ref(), RenderMode::Floatexp);
        let ok = walks == (Some(true), Some(false), true) && same.is_some_and(|d| d < 0.5) && other.is_some_and(|d| d >= 4.0);
        checks.push(Check {
            name: "walk-back-is-the-same-picture".into(),
            verdict: match (can, ok) {
                (false, _) => Verdict::Warn,
                (true, true) => Verdict::Pass,
                (true, false) => Verdict::Fail,
            },
            detail: format!(
                "{} iterations; mean difference in levels from walk-back-smooth {same:?} (want under 0.5), from walk-back-trap {other:?} (want 4 or more); \
                 a finished walk's picture at smooth, trap, here: {walks:?} (want Some(true), Some(false), true){}",
                self.render_cfg.max_iter,
                if can { "" } else { "; this card cannot walk a floatexp view" }
            ),
        });
    }

    /// The `palette-aa` step's checks (C8), against `palette-aa-base`: ticking the box recolors the
    /// view, and an export of it is anti-aliased too, nearer its own supersampled picture than one
    /// point sampled (the CONTROL, which has to alias at this view for the check to judge anything).
    /// The palette's saturation at 0 (`palette-adjust`): the view gray, the step before's view
    /// colored (the control), an export of the view gray too, and no pass (a recolor).
    /// The C2 steps, each against the step before: another picture (mean difference 4 levels or more,
    /// the control that the curve, the wrap and the steps ran), and no pass (they recolor).
    /// The frame the GPU last ran a pass of the second pane, 0 if none (or one that iterated nothing,
    /// which has no reading to wait for).
    fn uitest_second_pane_pass(&self) -> u64 {
        let word = self.perf.gpu_ran[1].load(std::sync::atomic::Ordering::SeqCst);
        if word & fractadyne_gpu::ran_why::EMPTY == 0 { word >> 8 } else { 0 }
    }

    /// `dual-close-mid-pass` (the second pane closed on an unread pass) and `dual-reopen`: the
    /// wall-clock fallback has not turned on since it closed, and the pane's readings come back.
    fn uitest_closed_pane_check(&self, reopened: bool, ut: &UiTest) -> Check {
        let name = if reopened { "a pane opened again has its readings back" } else { "a pane closed mid-pass starves nothing" };
        let Some((frame, ran, trips)) = ut.pane_closed else {
            return Check {
                name: name.into(),
                verdict: Verdict::Warn,
                detail: "the second pane ran no pass to close it on: nothing was tested".into(),
            };
        };
        let (on, read, now) = (self.perf.starve_trips - trips, self.perf.ts_reading_frame[1], self.perf.frame_idx);
        // Closed: the pass must still be unread, or it proved nothing. Opened again: read since.
        let exercised = if reopened { read > ut.pane_step } else { ran > read && now >= frame + 45 };
        let verdict = match (on, exercised) {
            (0, true) => Verdict::Pass,
            (0, false) if !reopened => Verdict::Warn,
            _ => Verdict::Fail,
        };
        Check {
            name: name.into(),
            verdict,
            detail: format!(
                "closed at frame {frame}, its last pass ran at {ran}; the second pane's last reading came at {read}; now \
                 frame {now}; the wall-clock fallback turned on {on} times since {}",
                if reopened { "it opened again" } else { "the close" }
            ),
        }
    }

    fn uitest_palette_scale_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = if matches!(sc, Screen::PaletteScale) { "palette-scale-linear" } else { "palette-scale" };
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let name = if matches!(sc, Screen::PaletteScale) { "palette-scale-recolors" } else { "palette-wrap-steps-recolor" };
        let ok = r.is_some_and(|(d, ran)| d >= 4.0 && ran == 0);
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; curve {:?}, wrap {:?}, steps {}", self.coloring.transfer, self.coloring.wrap, self.coloring.steps),
        });
    }

    /// The Equalize step (C6) against palette-scale-linear, the same view and map without it: another
    /// picture (mean difference 4 levels or more, the control that it ran), no pass (a recolor: the
    /// distribution was fed while the view settled, whatever the share), and a table on the map.
    /// The trap-fit step (C6c, the base): the equalize step's view under the orbit trap, its values
    /// fitted ("Always fit range"), not equalized: the drawn map is the trap's window, no table.
    fn uitest_trap_fit_checks(&self, checks: &mut Vec<Check>) {
        let window = self.live_norm_window(0);
        let table = self.perf.view_map[0].is_some_and(|(m, _)| m.eq.is_some());
        let ok = self.shown_method() == crate::ColorMethod::OrbitTrap && window.is_some() && !table;
        checks.push(Check {
            name: "trap-fit-engaged".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("the trap's fitted window {window:?}; the drawn map has a table: {table}"),
        });
    }

    /// The equalize-trap step (C6c) against trap-fit, the same view and fitted map without it:
    /// another picture (mean difference 4 levels or more, the control that it ran), no pass (a
    /// recolor: the trap's distribution was fed with its window while the view settled), a table
    /// on the drawn map, and the trap's own distribution held.
    fn uitest_equalize_trap_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = "trap-fit";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let table = self.perf.view_map[0].is_some_and(|(m, _)| m.eq.is_some());
        let held = self.perf.trap_eq_shown[0].is_some();
        let ok = r.is_some_and(|(d, ran)| d >= 4.0 && ran == 0) && table && held;
        checks.push(Check {
            name: "equalize-trap-recolors".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "against {before} (mean difference in levels, passes caused): {r:?}; the drawn map has a table: {table}; the trap's distribution held: {held}; share {}",
                self.coloring.equalize
            ),
        });
    }

    /// The trap-shape-star step against trap-shape-point, the same view: another picture (mean
    /// difference 3 levels or more; the star drew 7.7, the point as itself near 0). A live iterate pipeline built without the shapes of F4 part 3
    /// would measure the star as the point and draw the same picture.
    fn uitest_trap_shape_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "trap-shape-point";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        checks.push(Check {
            name: "trap-shape-star-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before}, the mean difference in levels: {d:?}"),
        });
    }

    /// A standing-wave shape (coloring plan §12) draws another picture live than the point at its view
    /// (`trap-wave-point`; a mean difference of 3 levels or more): without its tier's pipelines it
    /// would measure as the point. And the trap carries the shape and its form.
    fn uitest_trap_wave_shape_checks(
        &self,
        shape: crate::TrapType,
        kind: WaveShapeKind,
        ut: &UiTest,
        view: Option<&(Vec<u8>, [u32; 2])>,
        checks: &mut Vec<Check>,
    ) {
        use fractadyne_core::coloring::DrumShape;
        let before = "trap-wave-point";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        // Why `d` is None, when it is: the two pictures' sizes.
        let sizes = (
            view.map(|v| v.1),
            b.and_then(|b| b.inside_view.as_ref().map(|v| v.1)),
        );
        let t = self.coloring.trap();
        let form = match kind {
            WaveShapeKind::Plain => true,
            WaveShapeKind::Square => t.place.waves.drum == DrumShape::Square,
            WaveShapeKind::TwoModes => t.place.waves.mode2.is_some(),
        };
        checks.push(Check {
            name: "trap-wave-shape-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && t.shape == shape && form { Verdict::Pass } else { Verdict::Fail },
            detail: format!("{shape:?} {kind:?} against {before}, the mean difference in levels: {d:?} (sizes, this step's and {before}'s: {sizes:?}; the view {}x{}); the trap {:?}, its form held: {form}", self.viewport.width_px, self.viewport.height_px, t.shape),
        });
    }

    /// The sine wave a quarter wave on draws another picture live than at phase 0 (a mean
    /// difference of 3 levels or more), and the trap carries the phase.
    fn uitest_trap_phase_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "trap-sine-phase-0";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let phase = self.coloring.trap().place.phase;
        checks.push(Check {
            name: "trap-sine-phase-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && phase == 90.0 { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the trap's phase {phase}"),
        });
    }

    /// The turning phase (user 2026-11-25, "it seems to be blocky"): it moved during the step, and no
    /// more than a tenth of the step's frames were shown smaller than the panel. ⚠A working check,
    /// not that bug's detector: on the RTX 3080 the walk's panel is small enough that every frame fits
    /// one pass, and stepped every frame as it was the phase passed too (0 of 446 shrunk). The user's
    /// session in a 1880x1000 window is what showed it (1042x632 of 1575x956 every frame, against
    /// all 1575x956 with the step on finished pictures); a slower card may show it here.
    fn uitest_trap_phase_animating_checks(&self, ut: &UiTest, checks: &mut Vec<Check>) {
        let phase = self.coloring.trap().place.phase;
        let (frames, shrunk) = (ut.frames_seen, ut.frames_shrunk);
        let ok = phase.abs() > 0.5 && frames >= 5 && shrunk * 10 <= frames;
        checks.push(Check {
            name: "trap-phase-animating-full-resolution".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("the phase now {phase:.1} (from 0); {shrunk} of {frames} frames shown smaller than the panel"),
        });
    }

    /// Stage B5: three animations ran side by side, each at its own speed, so what each ran in the
    /// step keeps their speeds' ratio, light : glow : palette = 4 : 2 : 1 (each frame adds its speed
    /// times the same frame time to each). At one shared speed, as before B5, it is 1 : 1 : 1.
    fn uitest_animation_speeds_checks(&self, checks: &mut Vec<Check>) {
        let light = self.effects.light_angle / 360.0;
        let glow = self.effects.de_phase;
        let palette = self.coloring.offset;
        let near = |ran: f32, want: f32| ((ran / palette) / want - 1.0).abs() < 0.02;
        let ok = palette >= 0.005 && near(light, 4.0) && near(glow, 2.0);
        checks.push(Check {
            name: "each-animation-runs-at-its-own-speed".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "from 0: the light turned {light:.4} turns, the glow's bands {glow:.4} cycles, the palette {palette:.4} \
                 (at 0.04, 0.02 and 0.01 a second: 4 : 2 : 1 wanted, {:.3} : {:.3} : 1 seen)",
                light / palette,
                glow / palette
            ),
        });
    }

    /// The sine wave with four harmonics overlaid draws another picture live than the wave alone at the
    /// same view and phase (`trap-sine-phase-0`; a mean difference of 3 levels or more), and the trap
    /// carries the count.
    fn uitest_trap_sine_harmonics_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "trap-sine-phase-0";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let n = self.coloring.trap().place.sine_harmonics;
        checks.push(Check {
            name: "trap-sine-harmonics-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && n == 4 { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the sine wave's harmonics {n}"),
        });
    }

    /// The square wave of twelve harmonics draws another picture live than of one (a mean difference
    /// of 3 levels or more), and the trap carries the count.
    fn uitest_trap_harmonics_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "trap-square-wave-1";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let harmonics = self.coloring.trap().place.harmonics;
        checks.push(Check {
            name: "trap-square-wave-harmonics-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && harmonics == 12 { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the trap's harmonics {harmonics}"),
        });
    }

    /// The stripe band texture draws another picture live than Smooth without it at the same view
    /// (`band-texture-off`; a mean difference of 3 levels or more), and the coloring carries it.
    fn uitest_band_texture_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "band-texture-off";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let tex = self.coloring.band_texture;
        checks.push(Check {
            name: "band-texture-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && tex == fractadyne_core::coloring::BandTexture::Stripe {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the band texture {tex:?}"),
        });
    }

    /// The point with the trap's tail draws another picture live than without it at the same view
    /// (`trap-shape-point`; a mean difference of 3 levels or more), and the trap carries the tail.
    /// The orbit's shape (coloring plan F3): its area draws another picture live than its spikes
    /// (`orbit-shape-spike`; 3 levels or more at the mean), through a calculation of its own, since
    /// the lane holds another sum; the area over a 16-iteration tail another again (1 level or more).
    fn uitest_orbit_shape_checks(
        &self,
        sc: Screen,
        ut: &UiTest,
        view: Option<&(Vec<u8>, [u32; 2])>,
        ran_why: [u64; 7],
        checks: &mut Vec<Check>,
    ) {
        let area = matches!(sc, Screen::OrbitShapeArea);
        let before = if area {
            "orbit-shape-spike"
        } else {
            "orbit-shape-area"
        };
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px
                .chunks_exact(4)
                .zip(prev.chunks_exact(4))
                .map(|(p, q)| {
                    (0..3)
                        .map(|k| (p[k] as f64 - q[k] as f64).abs())
                        .sum::<f64>()
                })
                .sum();
            let ran =
                passes_since(ran_why, b.ran_why);
            Some((s / (3 * (px.len() / 4)).max(1) as f64, ran))
        });
        let c = &self.coloring;
        let (name, ok) = if area {
            (
                "orbit-shape-kind-recalculates",
                r.is_some_and(|(d, ran)| d >= 3.0 && ran > 0)
                    && c.orbit_shape == fractadyne_core::coloring::ShapeKind::Area,
            )
        } else {
            (
                "orbit-shape-tail-drawn-live",
                r.is_some_and(|(d, _)| d >= 1.0) && c.shape_tail && c.shape_tail_len == 16,
            )
        };
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "against {before} (mean difference in levels, passes caused): {r:?}; the shape {:?}, its tail {} of {}",
                c.orbit_shape, c.shape_tail, c.shape_tail_len
            ),
        });
    }

    fn uitest_trap_tail_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "trap-shape-point";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let tail = self.coloring.trap().tail;
        checks.push(Check {
            name: "trap-tail-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && tail == 4 { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the trap's tail {tail}"),
        });
    }

    /// The statistic layer (coloring plan E3): the stripe layer in hard light draws another picture
    /// live than Smooth without it at the same view (`band-texture-off`; a mean difference of 3 levels
    /// or more), and the coloring carries it; then Multiply another picture again (1 level or more)
    /// with no pass, a recolor.
    fn uitest_stat_layer_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = if matches!(sc, Screen::StatLayer) { "band-texture-off" } else { "stat-layer" };
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let layer = self.coloring.stat_layering();
        let (name, ok) = if matches!(sc, Screen::StatLayer) {
            (
                "stat-layer-drawn-live",
                r.is_some_and(|(d, _)| d >= 3.0) && layer.statistic == fractadyne_core::coloring::BandTexture::Stripe,
            )
        } else {
            (
                "stat-layer-blend-recolors",
                r.is_some_and(|(d, ran)| d >= 1.0 && ran == 0) && layer.blend == fractadyne_core::coloring::BlendMode::Multiply,
            )
        };
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; the layer {layer:?}"),
        });
    }

    /// The statistic bump (coloring plan E4): the stripe bump lit alone draws another picture live
    /// than Smooth without it at the same view (`band-texture-off`; a mean difference of 3 levels or
    /// more), and the coloring carries it.
    fn uitest_stat_bump_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "band-texture-off";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let bump = self.coloring.stat_bumping();
        checks.push(Check {
            name: "stat-bump-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && bump.statistic == fractadyne_core::coloring::BandTexture::Stripe && !self.effects.light {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the bump {bump:?}, the relief light {}", self.effects.light),
        });
    }

    /// The gloss (coloring plan E5): the stripe gloss draws another picture live than the highlight
    /// without it at the same view (`stat-gloss-off`; a mean difference of 1 level or more), with the
    /// highlight drawn, and the coloring carries it.
    fn uitest_stat_gloss_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let before = "stat-gloss-off";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        let gloss = self.coloring.stat_glossing();
        let e = &self.effects;
        let drawn = e.light && e.light_steep && e.light_highlight > 0.0;
        checks.push(Check {
            name: "stat-gloss-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 1.0) && gloss.statistic == fractadyne_core::coloring::BandTexture::Stripe && drawn {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!("against {before}, the mean difference in levels: {d:?}; the gloss {gloss:?}, the highlight drawn {drawn}"),
        });
    }

    /// The outline draws another picture live than the point and the star do (a mean difference of
    /// 3 levels or more from each: without the outline on the GPU it would measure as the point),
    /// and the view's text carries it (`trap_outline=`, with its name).
    fn uitest_trap_outline_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, checks: &mut Vec<Check>) {
        let diff = |before: &str| {
            let b = ut.results.iter().rev().find(|r| r.name == before);
            view.zip(b).and_then(|((px, _), b)| {
                let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
                let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
                Some(s / (3 * (px.len() / 4)).max(1) as f64)
            })
        };
        let (point, star) = (diff("trap-shape-point"), diff("trap-shape-star"));
        checks.push(Check {
            name: "trap-shape-outline-drawn-live".into(),
            verdict: if point.is_some_and(|d| d >= 3.0) && star.is_some_and(|d| d >= 3.0) { Verdict::Pass } else { Verdict::Fail },
            detail: format!("the mean difference in levels against trap-shape-point {point:?}, against trap-shape-star {star:?}"),
        });
        let text = self.view_metadata();
        let carried = text.lines().any(|l| l.starts_with("trap_outline=M ")) && text.lines().any(|l| l == "trap_outline_name=heart.svg");
        checks.push(Check {
            name: "trap-shape-outline-in-the-view".into(),
            verdict: if carried { Verdict::Pass } else { Verdict::Fail },
            detail: format!("the view's text carries the outline and its name: {carried} ({} bytes)", text.len()),
        });
    }

    /// Text's outline (F4 part 4): another picture live than the drawing's (`trap-shape-outline`; 3
    /// levels or more at the mean), the Text… window open, and the view's text carrying the outline
    /// with the text and the font as its name.
    fn uitest_trap_text_checks(
        &self,
        ut: &UiTest,
        view: Option<&(Vec<u8>, [u32; 2])>,
        checks: &mut Vec<Check>,
    ) {
        let before = "trap-shape-outline";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let d = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px
                .chunks_exact(4)
                .zip(prev.chunks_exact(4))
                .map(|(p, q)| {
                    (0..3)
                        .map(|k| (p[k] as f64 - q[k] as f64).abs())
                        .sum::<f64>()
                })
                .sum();
            Some(s / (3 * (px.len() / 4)).max(1) as f64)
        });
        checks.push(Check {
            name: "trap-shape-text-drawn-live".into(),
            verdict: if d.is_some_and(|d| d >= 3.0) && self.trap_text_dialog.open {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!(
                "against {before}, the mean difference in levels: {d:?}; the Text window open: {}",
                self.trap_text_dialog.open
            ),
        });
        let text = self.view_metadata();
        let name = "trap_outline_name=\u{201c}Fd\u{201d} (Spline Sans)";
        let carried = text.lines().any(|l| l.starts_with("trap_outline=M "))
            && text.lines().any(|l| l == name);
        checks.push(Check {
            name: "trap-shape-text-in-the-view".into(),
            verdict: if carried {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!(
                "the view's text carries the outline and {name}: {carried} ({} bytes)",
                text.len()
            ),
        });
    }

    fn uitest_equalize_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = "palette-scale-linear";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let table = self.perf.view_map[0].is_some_and(|(m, _)| m.eq.is_some());
        let ok = r.is_some_and(|(d, ran)| d >= 4.0 && ran == 0) && table;
        checks.push(Check {
            name: "equalize-recolors".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; the drawn map has a table: {table}; share {}", self.coloring.equalize),
        });
    }

    /// The edge shading steps (C3), each against the step before: another picture (mean difference
    /// 1 level or more), and no pass (they recolor).
    fn uitest_edge_shade_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = if matches!(sc, Screen::EdgeShade) { "edge-shade-off" } else { "edge-shade" };
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let name = if matches!(sc, Screen::EdgeShade) { "edge-shade-recolors" } else { "edge-shade-inside-recolors" };
        let ok = r.is_some_and(|(d, ran)| d >= 1.0 && ran == 0);
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; edge {:?}", self.effects.edge_shade()),
        });
    }

    /// The equipotential lines step (C10) against the step before: another picture (mean difference
    /// 1 level or more), and no pass (a recolor).
    fn uitest_equipotential_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = "equipotentials-off";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let ok = r.is_some_and(|(d, ran)| d >= 1.0 && ran == 0);
        checks.push(Check {
            name: "equipotentials-recolor".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; lines {:?}", self.effects.grid_lines(self.coloring.rays)),
        });
    }

    /// The angle coloring steps (D1), each picture against the plain one (`angle-off`), so it is its
    /// own option's alone: another picture (mean difference 1 level or more). Angle phase has the
    /// frame calculated again, to carry the angle (a pass, and the texture then has it); Binary
    /// decomposition and the rays after it recolor what is there (no pass since the step before).
    /// ⛔Against the step before, as the pictures were until 2026-12-06, Binary decomposition passed
    /// with none of it drawn, Angle phase going off changing the picture, and the rays would have by
    /// Binary decomposition going off (a sabotaged build whose color pass had neither compiled in).
    fn uitest_angle_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let (before, name) = match sc {
            Screen::AnglePhase => ("angle-off", "angle-phase-drawn-live"),
            Screen::AngleBinary => ("angle-phase", "angle-binary-recolors"),
            _ => ("angle-binary", "angle-rays-recolor"),
        };
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let plain = ut.results.iter().rev().find(|r| r.name == "angle-off");
        let r = view.zip(plain.zip(b)).and_then(|((px, _), (o, b))| {
            let (prev, _) = o.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let calculates = matches!(sc, Screen::AnglePhase);
        let ok = r.is_some_and(|(d, ran)| d >= 1.0 && (ran > 0) == calculates);
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "against angle-off (mean difference in levels), passes caused since {before} (a pass expected: {calculates}): {r:?}; {:?}, rays {}",
                self.coloring.angle_coloring(),
                self.coloring.rays
            ),
        });
    }

    /// The relief step (C5) against the classic relief: another picture (mean difference 1 level or
    /// more), and no pass (a recolor).
    fn uitest_relief_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = "relief-classic";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            let s: f64 = px.chunks_exact(4).zip(prev.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            Some((s / (3 * (px.len() / 4)).max(1) as f64, passes_since(ran_why, b.ran_why)))
        });
        let ok = r.is_some_and(|(d, ran)| d >= 1.0 && ran == 0);
        checks.push(Check {
            name: "relief-steep-recolor".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!("against {before} (mean difference in levels, passes caused): {r:?}; relief {:?}", self.effects.relief_light()),
        });
    }

    /// The custom coloring steps (B10), each against a step before: the Smooth example is the view's
    /// own Smooth, the fringe example another picture (the CONTROL), a save that does not build
    /// keeps the fringe on screen and says so, and Turn off gives back the method's colors. None of
    /// them calculates anything (the examples read no statistic): passes caused, 0.
    fn uitest_color_hook_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let step = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
        // Mean |difference| in 8-bit levels over the color channels.
        let mean = |a: &[u8], b: &[u8]| -> f64 {
            let s: f64 = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            s / (3 * (a.len() / 4)).max(1) as f64
        };
        // Against the step `name`: (mean difference, passes caused since).
        let against = |name: &str| -> Option<(f64, u64)> {
            let (px, _) = view?;
            let b = step(name)?;
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            Some((mean(px, prev), passes_since(ran_why, b.ran_why)))
        };
        let hook = &self.coloring.hook;
        let sliders = hook.active.as_ref().map(|h| (0..fractadyne_gpu::color_hook::MAX_PARAMS).filter(|&i| h.used[i] || h.named(i)).count());
        let (name, detail, ok) = match sc {
            Screen::ColorHookOff => (
                "color-hook-off",
                format!("a picture of the view: {}; a hook in use: {}", view.is_some(), hook.active.is_some()),
                view.is_some() && hook.active.is_none(),
            ),
            Screen::ColorHookSmooth => {
                let r = against("color-hook-off");
                (
                    "color-hook-smooth-is-smooth",
                    format!("against the method's own Smooth (mean difference in levels, passes caused): {r:?}; sliders {sliders:?}"),
                    hook.active.is_some() && sliders == Some(0) && r.is_some_and(|(d, ran)| d <= 0.5 && ran == 0),
                )
            }
            Screen::ColorHookFringe => {
                let r = against("color-hook-smooth");
                (
                    "color-hook-fringe-recolors",
                    format!("against the Smooth example (the CONTROL: another picture, nothing calculated): {r:?}; sliders {sliders:?}"),
                    sliders == Some(2) && r.is_some_and(|(d, ran)| d >= 8.0 && ran == 0),
                )
            }
            Screen::ColorHookError => {
                let r = against("color-hook-fringe");
                (
                    "color-hook-error-keeps-the-last",
                    format!("against the fringe step: {r:?}; the error: {:?}; the fringe still in use: {:?}", hook.error, sliders),
                    hook.error.is_some() && sliders == Some(2) && r.is_some_and(|(d, ran)| d <= 0.5 && ran == 0),
                )
            }
            Screen::ColorHookTurnedOff => {
                let r = against("color-hook-off");
                (
                    "color-hook-turned-off",
                    format!("against the first step, which had none: {r:?}; a hook in use: {}", hook.active.is_some()),
                    hook.active.is_none() && r.is_some_and(|(d, ran)| d <= 0.5 && ran == 0),
                )
            }
            _ => return,
        };
        checks.push(Check { name: name.into(), verdict: if ok { Verdict::Pass } else { Verdict::Fail }, detail });
    }

    /// The `palette-oklab` step (C7) against `palette-aa`, the same view and settings with the
    /// palettes blended between their display values: another picture (mean difference 1 level or
    /// more, the control that the blend ran), no pass (a recolor), and an export of the view follows
    /// the switch (its picture apart from the same export with the plain bake's table).
    fn uitest_palette_oklab_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = "palette-aa";
        let b = ut.results.iter().rev().find(|r| r.name == before);
        let mean = |p: &[u8], q: &[u8]| -> f64 {
            let s: f64 = p.chunks_exact(4).zip(q.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            s / (3 * (p.len() / 4)).max(1) as f64
        };
        let r = view.zip(b).and_then(|((px, _), b)| {
            let (prev, _) = b.inside_view.as_ref().filter(|p| p.0.len() == px.len())?;
            Some((mean(px, prev), passes_since(ran_why, b.ran_why)))
        });
        let export = view.and_then(|(_, size)| {
            let on = self.uitest_export_view(*size)?;
            let plain = self.bake_palette_plain(&self.active_gradient());
            let off = self.uitest_export_view_with(*size, |req| req.lut = std::sync::Arc::new(plain))?;
            (on.len() == off.len()).then(|| mean(&on, &off))
        });
        let ok = self.coloring.palette_oklab && r.is_some_and(|(d, ran)| d >= 1.0 && ran == 0) && export.is_some_and(|d| d >= 1.0);
        checks.push(Check {
            name: "palette-oklab-recolors".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "against {before} (mean difference in levels, passes caused): {r:?}; an export of the view against it with the plain bake: {export:?}; the switch on: {}",
                self.coloring.palette_oklab
            ),
        });
    }

    /// The `element-drag-*` steps' check (design/optics.md step 6): what the drag held is where the
    /// release put it, in pixels (the body's middle, the end, the focal point's handle on the lens's axis,
    /// the deep line through the release), the view still, the arithmetic the step means, every pointer
    /// event spent and no drag held.
    fn uitest_element_drag_check(&self, sc: Screen, ut: &UiTest) -> Check {
        use fractadyne_core::optics::Shape;
        let vp = &self.viewport;
        let (_, (x1, y1)) = MASS_DRAG;
        let release = (f64::from(x1) * vp.width_px, f64::from(y1) * vp.height_px);
        let rel = vp.complex_at_pixel_f64(release.0, release.1);
        let upp = vp.complex_at_pixel_f64(release.0 + 1.0, release.1);
        let upp = (upp.0 - rel.0).hypot(upp.1 - rel.1);
        let placed = element_drag_setup(sc, vp);
        let now = self
            .masses
            .as_ref()
            .and_then(|m| m.optics().list().first().copied());
        let off = now.zip(placed.first().copied()).map(|(e, was)| {
            let px = |p: (f64, f64)| vp.pixel_of_f64(p);
            let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
            match (sc, e.shape, was.shape) {
                (Screen::ElementDrag, Shape::Line { ax, ay, bx, by }, _) => {
                    d(px(((ax + bx) * 0.5, (ay + by) * 0.5)), release)
                }
                (
                    Screen::ElementDragEnd,
                    Shape::Line { ax, ay, bx, by },
                    Shape::Line { bx: wx, by: wy, .. },
                ) => d(px((ax, ay)), release).max(d(px((bx, by)), px((wx, wy)))),
                (
                    Screen::ElementDragShape,
                    Shape::Lens {
                        ax,
                        ay,
                        bx,
                        by,
                        focal,
                    },
                    _,
                ) => {
                    let (dx, dy) = (bx - ax, by - ay);
                    let l = dx.hypot(dy);
                    let n = (-dy / l, dx / l);
                    let mid = ((ax + bx) * 0.5, (ay + by) * 0.5);
                    let want = (rel.0 - mid.0) * n.0 + (rel.1 - mid.1) * n.1;
                    (focal - want).abs() / upp
                }
                (Screen::ElementDragDeep, Shape::Line { ax, ay, bx, by }, _) => {
                    // The release's distance from the (long) line, in pixels.
                    let (dx, dy) = (bx - ax, by - ay);
                    ((rel.0 - ax) * dy - (rel.1 - ay) * dx).abs() / dx.hypot(dy) / upp
                }
                _ => f64::INFINITY,
            }
        });
        let still = ut.turned_before.as_ref().is_some_and(|b| {
            b.center_x == vp.center_x
                && b.center_y == vp.center_y
                && b.units_per_pixel == vp.units_per_pixel
                && b.rotation == vp.rotation
        });
        let deep = matches!(sc, Screen::ElementDragDeep);
        let direct = self
            .live_render_mode(self.fractal, false, vp.magnification())
            .is_direct();
        let left = self.harness.uitest_pointer.len();
        let held = self.pointer.element_drag.is_some();
        let what = match sc {
            Screen::ElementDrag => "a mirror dragged by its body puts its middle under the release",
            Screen::ElementDragEnd => "a mirror dragged by an end puts that end under the release, the other end kept",
            Screen::ElementDragShape => "a lens dragged by its focal point's handle takes the release's distance as its focal length",
            _ => "a mirror dragged past direct arithmetic lies through the release",
        };
        Check {
            name: format!("{what}, the view still"),
            verdict: if off.is_some_and(|o| o < 1.5) && still && direct != deep && left == 0 && !held {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            detail: format!(
                "{:.3e}x, {}: {} px off; the view stayed put: {still}; {left} pointer events left; a drag still held: {held}",
                vp.magnification(),
                if direct { "direct" } else { "perturbation" },
                off.map_or_else(|| "none (no element)".to_string(), |o| format!("{o:.2}")),
            ),
        }
    }

    /// The `mass-motion-*` steps' checks (design/masses.md §18).
    fn uitest_mass_motion_checks(&self, sc: Screen, ut: &UiTest, checks: &mut Vec<Check>) {
        use fractadyne_core::masses::motion::{Motion, Preset, Track};
        let eight = Preset::Eight.setup();
        let bits = |m: &fractadyne_core::masses::Masses| -> Vec<u64> {
            m.list()
                .iter()
                .flat_map(|m| [m.x, m.y])
                .map(f64::to_bits)
                .collect()
        };
        let motion = self.mass_motion();
        match sc {
            Screen::MassMotionEight => {
                let want = eight
                    .clone()
                    .with_motion(Motion {
                        t: MASS_MOTION_T,
                        ..*eight.motion()
                    })
                    .moved();
                let got = self.masses_now();
                let same = got.as_ref().is_some_and(|m| bits(m) == bits(&want));
                let trail = self.mass_trail().map_or(0, |t| t.len());
                let shown = self.mass_markers_shown(false);
                checks.push(Check {
                    name: "the window's masses at a time are the core's, with their trails and markers".into(),
                    verdict: if same && trail > 1 && shown && !self.mass_play.playing { Verdict::Pass } else { Verdict::Fail },
                    detail: format!(
                        "time {}: the masses the core's at it, bit for bit: {same}; a trail of {trail} points; markers shown: {shown}; playing: {}",
                        motion.t, self.mass_play.playing
                    ),
                });
            }
            Screen::MassMotionPlay => {
                // Two seconds of play at speed 1, less the frames before the first tick.
                let t = motion.t;
                let ok =
                    self.mass_play.playing && t > MASS_MOTION_T + 1.0 && t < MASS_MOTION_T + 4.0;
                checks.push(Check {
                    name: "playing moves the masses' time on with the wall clock".into(),
                    verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                    detail: format!(
                        "from {MASS_MOTION_T} at speed {}: at {t:.3} after two seconds; still playing: {}",
                        self.mass_play.speed, self.mass_play.playing
                    ),
                });
            }
            Screen::MassMotionDrag => {
                let vp = &self.viewport;
                let s = Track::new(&eight).state_at(MASS_MOTION_DRAG_T);
                let (_, (x1, y1)) = mass_motion_drag(vp);
                let release = (f64::from(x1) * vp.width_px, f64::from(y1) * vp.height_px);
                let list = self
                    .masses
                    .as_ref()
                    .map(|m| m.list().to_vec())
                    .unwrap_or_default();
                let off = list.first().map(|m| {
                    let (x, y) = vp.pixel_of_f64((m.x, m.y));
                    (x - release.0).hypot(y - release.1)
                });
                // The other masses where they were at 5, and every velocity what it was, bit for bit.
                let others = list.len() == 3
                    && list[1..].iter().zip(&s.p[1..3]).all(|(m, p)| {
                        m.x.to_bits() == p.0.to_bits() && m.y.to_bits() == p.1.to_bits()
                    });
                let velocities = motion.bodies[..3].iter().zip(&s.v[..3]).all(|(b, v)| {
                    b.vx.to_bits() == v.0.to_bits() && b.vy.to_bits() == v.1.to_bits()
                });
                let still = ut.turned_before.as_ref().is_some_and(|b| {
                    b.center_x == vp.center_x
                        && b.center_y == vp.center_y
                        && b.units_per_pixel == vp.units_per_pixel
                });
                let left = self.harness.uitest_pointer.len();
                let held = self.pointer.mass_drag.is_some();
                let ok = off.is_some_and(|o| o < 1.5)
                    && motion.t == 0.0
                    && others
                    && velocities
                    && still
                    && left == 0
                    && !held
                    && !self.mass_play.playing;
                checks.push(Check {
                    name: "a mass dragged at a time picks it up where it is and puts it under the release".into(),
                    verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                    detail: format!(
                        "mass 1 {} px from the release; the time now {}; the others where they were at {MASS_MOTION_DRAG_T}: {others}; every velocity its own then: {velocities}; the view stayed put: {still}; {left} pointer events left; a drag still held: {held}; playing: {}",
                        off.map_or_else(|| "none (no mass)".to_string(), |o| format!("{o:.2}")),
                        motion.t,
                        self.mass_play.playing
                    ),
                });
            }
            _ => {}
        }
    }

    /// The `mass-tour-markers` step's grid, in the screenshot: on the plain outside (its darkest channel
    /// near 0) the grid's lines are grayer than the picture a third of a cell beside them.
    /// The `mass-trail-comet` step's check (design/masses.md §21), from the screenshot: along each mass's
    /// trail, clear of the markers and where the picture on both sides of the trail is plain, the trail's
    /// middle is the palette's color at that point laid over the picture at the fade's cover, and the
    /// trail is as wide there as the comet is at that point (to 2.5 pixels or 30%) at three of four points
    /// (one crossing another trail is wider), over a span of widths: a trail of one width, or none, fails.
    fn uitest_mass_trail_check(&self, image: &egui::ColorImage) -> Check {
        use crate::mass_markers::{marker_reach, trail_color};
        let fail = |detail: String| Check {
            name: "the window draws the trails in their palette, fading and like comets".into(),
            verdict: Verdict::Fail,
            detail,
        };
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(f64::from);
        let ppp = image.size[0] as f64
            / f64::from(self.perf.layout.window.map_or(0.0, |w| w.width()).max(1.0));
        let look = self.mass_play.trail_look;
        let pal = self.trail_lut(look.colors);
        let (Some(trail), Some(masses)) = (self.mass_trail(), self.masses_moved()) else {
            return fail("no trail or no masses".into());
        };
        let rgb = |x: f64, y: f64| -> Option<[f64; 3]> {
            if !(x > 4.0 && y > 4.0 && x < cw - 4.0 && y < ch - 4.0) {
                return None;
            }
            let p = image
                .pixels
                .get((cy + y) as usize * image.size[0] + (cx + x) as usize)?;
            Some([p.r(), p.g(), p.b()].map(f64::from))
        };
        let clear = |x: f64, y: f64| {
            masses.list().iter().all(|o| {
                let (ox, oy) = self.viewport.pixel_of_f64((o.x, o.y));
                (ox - x).hypot(oy - y) > (f64::from(marker_reach(o)) + 12.0) * ppp
            })
        };
        let n = trail.len();
        let (mut tried, mut matched, mut worst) = (0usize, 0usize, 0.0f64);
        let mut widths: Vec<(f64, f64, f64)> = Vec::new();
        for j in 0..masses.list().len() {
            let path: Vec<(f64, f64)> = trail.iter().map(|p| self.viewport.pixel_of_f64(p[j])).collect();
            for k in (2..n.saturating_sub(2)).step_by(2) {
                let u = k as f64 / (n - 1) as f64;
                let ((x0, y0), (x, y), (x2, y2)) = (path[k - 1], path[k], path[k + 1]);
                let l = (x2 - x0).hypot(y2 - y0);
                if l < 1.0e-6 || !clear(x, y) {
                    continue;
                }
                let (nx, ny) = (-(y2 - y0) / l, (x2 - x0) / l);
                let off = 0.5 * look.width_at(u) * ppp + 6.0;
                let (Some(c), Some(a), Some(b)) = (
                    rgb(x, y),
                    rgb(x + nx * off, y + ny * off),
                    rgb(x - nx * off, y - ny * off),
                ) else {
                    continue;
                };
                if (0..3).any(|i| (a[i] - b[i]).abs() > 8.0) {
                    continue;
                }
                let bg = [0, 1, 2].map(|i| 0.5 * (a[i] + b[i]));
                let (col, alpha) = trail_color(&look, pal.as_ref(), u);
                let miss = (0..3)
                    .map(|i| {
                        (c[i]
                            - (bg[i] * (1.0 - f64::from(alpha))
                                + 255.0 * f64::from(col[i] * alpha)))
                        .abs()
                    })
                    .fold(0.0, f64::max);
                tried += 1;
                matched += usize::from(miss <= 40.0);
                worst = worst.max(miss);
                let lit = (-80..=80)
                    .filter(|&t| {
                        let t = f64::from(t) * 0.25;
                        t.abs() < off
                            && rgb(x + nx * t, y + ny * t)
                                .is_some_and(|p| (0..3).any(|i| (p[i] - bg[i]).abs() > 24.0))
                    })
                    .count() as f64
                    * 0.25;
                widths.push((look.width_at(u) * ppp, lit, u));
            }
        }
        let fit = |want: f64, got: f64| (got - want).abs() <= 2.5f64.max(0.3 * want);
        let fits = widths
            .iter()
            .filter(|&&(want, got, _)| fit(want, got))
            .count();
        let misses: Vec<String> = widths
            .iter()
            .filter(|&&(want, got, _)| !fit(want, got))
            .map(|(want, got, u)| format!("{got:.1} for {want:.1} at {u:.2}"))
            .collect();
        let (lo, hi) = widths
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), &(w, _, _)| {
                (lo.min(w), hi.max(w))
            });
        let ok = tried >= 30
            && matched * 100 >= tried * 85
            && fits * 100 >= widths.len() * 75
            && hi - lo >= 2.0;
        Check {
            name: "the window draws the trails in their palette, fading and like comets".into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{matched} of {tried} points along the trails the palette's color over the picture (the worst {worst:.0} of 255 off); \
                 {fits} of {} as wide as the comet there, which runs from {lo:.1} to {hi:.1} px across them (off: {}); {:?}",
                widths.len(),
                misses.join(", "),
                look
            ),
        }
    }

    fn uitest_mass_tour_grid_check(&self, image: &egui::ColorImage) -> Check {
        use crate::mass_markers::{tour_grid_lines, tour_scale};
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(f64::from);
        let scale = f64::from(tour_scale(ch as f32));
        let lines = self.masses_moved().map_or_else(Vec::new, |m| {
            tour_grid_lines(&self.viewport, &m, self.mass_play.tour_grid, scale)
        });
        // The darkest channel at a point of the view, the most of the nine pixels round it; none off the
        // view or near its edges and the player's bar.
        let dark = |x: f64, y: f64| -> Option<u8> {
            let inside = x > 40.0 && y > ch * 0.2 && x < cw - 40.0 && y < ch - 60.0;
            inside.then(|| {
                (0..9)
                    .filter_map(|k| {
                        let (x, y) = (cx + x + f64::from(k % 3 - 1), cy + y + f64::from(k / 3 - 1));
                        let p = image.pixels.get(y as usize * image.size[0] + x as usize)?;
                        Some(p.r().min(p.g()).min(p.b()))
                    })
                    .max()
                    .unwrap_or(0)
            })
        };
        let (mut on, mut n, beside) = (0, 0, 14.0 * scale);
        for line in lines.iter().filter(|l| l.alpha == 1.0) {
            for s in line.points.windows(2).step_by(5) {
                let (x, y) = s[0];
                let (dx, dy) = (s[1].0 - x, s[1].1 - y);
                let l = dx.hypot(dy).max(1.0e-9);
                let side = |f: f64| dark(x - dy / l * beside * f, y + dx / l * beside * f);
                // Only where the picture on both sides is plain: the fractal's own light is no line.
                if let (Some(at), Some(a), Some(b)) = (dark(x, y), side(1.0), side(-1.0)) {
                    if a < 12 && b < 12 {
                        n += 1;
                        on += usize::from(at > 40);
                    }
                }
            }
        }
        Check {
            name: "a playing tour draws its distortion grid".into(),
            verdict: if n >= 200 && on * 20 >= n * 19 { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "{on} of {n} points along the grid's lines are lit where the picture beside them is plain; strength {}",
                self.mass_play.tour_grid
            ),
        }
    }

    /// The `mass-tour-*` steps: at each mass of the tour's figure eight, in the screenshot, the middle
    /// of a plus, its ring and the middles of its four arrows white and the picture between the plus and
    /// the ring not, on the pane at `rect` (x, y, width and height in the screenshot's pixels) showing
    /// `vp`.
    fn uitest_mass_tour_check(
        &self,
        image: &egui::ColorImage,
        pane: &str,
        rect: [f64; 4],
        vp: &fractadyne_core::Viewport,
    ) -> Check {
        use crate::mass_markers::{force_arrows, tour_scale, MARKER_R};
        use fractadyne_core::masses::motion::{Preset, Track};
        let [cx, cy, cw, ch] = rect;
        let r = f64::from(MARKER_R * tour_scale(ch as f32));
        let eight = Preset::Eight.setup();
        let want = Track::new(&eight).state_at(MASS_MOTION_T);
        // The middles of the arrows' shafts, about a mass: the eight's three are as strong.
        let shafts: Vec<egui::Vec2> = force_arrows(&eight.list()[0], tour_scale(ch as f32))
            .chunks(2)
            .map(|arrow| (arrow[0][0] + arrow[0][1]) * 0.5)
            .collect();
        // The darkest channel at a point of the view, in its pixels.
        let white = |x: f64, y: f64| -> u8 {
            let (x, y) = ((cx + x) as usize, (cy + y) as usize);
            match image.pixels.get(y * image.size[0] + x) {
                Some(p) if x < image.size[0] => p.r().min(p.g()).min(p.b()),
                _ => 0,
            }
        };
        let diag = std::f64::consts::FRAC_1_SQRT_2;
        let seen: Vec<[u8; 4]> = want.p[..3]
            .iter()
            .map(|&p| {
                let (x, y) = vp.pixel_of_f64(p);
                let (x, y) = (x * cw / vp.width_px, y * ch / vp.height_px);
                // The lines are about two pixels wide: the whitest of the nine round a point.
                let near = |x: f64, y: f64| -> u8 {
                    (0..9)
                        .map(|k| white(x + f64::from(k % 3 - 1), y + f64::from(k / 3 - 1)))
                        .max()
                        .unwrap_or(0)
                };
                let between = 0.55 * r * diag;
                let arrows = shafts
                    .iter()
                    .map(|d| near(x + f64::from(d.x), y + f64::from(d.y)))
                    .min();
                [
                    near(x + r * diag, y + r * diag),
                    white(x, y),
                    white(x + between, y + between),
                    arrows.unwrap_or(0),
                ]
            })
            .collect();
        let marked = seen.iter().all(|&[ring, plus, between, arrows]| {
            ring > 160 && plus > 200 && between < 120 && arrows > 160
        });
        let (playing, handles) = (self.tour_playing(), self.mass_markers_shown(false));
        Check {
            name: format!("a playing tour marks where its masses are{pane}"),
            verdict: if marked && playing && !handles { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "the darkest channel on each mass's ring, its plus, between them and on the faintest of its arrows: {seen:?}; a tour plays: {playing}; the window's own markers: {handles}; ring {r:.1} px in {cw}x{ch}"
            ),
        }
    }

    /// The `mass-*orbit*` steps: the screenshot lit at the places `bent` (the view's pixels) and dark at
    /// those of `plain`. Only places inside the set or the Julia set count, which are black under the
    /// overlay: `at_inside` says whether the orbit that belongs to a plane point stays. A `plain` place
    /// near a `bent` one, or either near the mass's marker, tells nothing and is left out.
    fn uitest_orbits_check(
        &self,
        image: &egui::ColorImage,
        name: &str,
        (bent, plain): (crate::orbit_marks::Points, crate::orbit_marks::Points),
        masses: &fractadyne_core::masses::Masses,
        at_inside: impl Fn((f64, f64)) -> bool,
    ) -> Check {
        use crate::mass_markers::{marker_reach, tour_scale};
        let [cx, cy, cw, ch] = self.uitest_view_rect_px().map(f64::from);
        // Away from the mass's marker, where there is one (the mirrors' step has none).
        let mark = masses
            .list()
            .first()
            .map(|m| (self.viewport.pixel_of_f64((m.x, m.y)), *m));
        // The marker's size in the screenshot: a tour's goes by the view's height, the window's by the
        // pixels to a point.
        let scale = if self.tour_playing() {
            tour_scale(ch as f32)
        } else {
            let points = self.perf.layout.window.map_or(0.0, |w| w.width());
            image.size[0] as f32 / points.max(1.0)
        };
        let clear = mark.map_or(0.0, |(_, m)| f64::from(marker_reach(&m) * scale) + 4.0);
        let far = |a: (f64, f64), b: (f64, f64), d: f64| (a.0 - b.0).hypot(a.1 - b.1) > d;
        let counts = |p: &(f64, f64)| {
            let inside = p.0 > 10.0 && p.1 > ch * 0.15 && p.0 < cw - 10.0 && p.1 < ch - 60.0;
            inside
                && mark.is_none_or(|(at, _)| far(*p, at, clear))
                && at_inside(self.viewport.complex_at_pixel_f64(p.0, p.1))
        };
        // The brightest channel near a place, the most of the nine pixels round it.
        let light = |p: &(f64, f64)| -> u8 {
            (0..9)
                .filter_map(|k| {
                    let (x, y) = (cx + p.0 + f64::from(k % 3 - 1), cy + p.1 + f64::from(k / 3 - 1));
                    let q = image.pixels.get(y as usize * image.size[0] + x as usize)?;
                    Some(q.r().max(q.g()).max(q.b()))
                })
                .max()
                .unwrap_or(0)
        };
        let on: Vec<u8> = bent.iter().filter(|p| counts(p)).map(light).collect();
        let off: Vec<u8> = plain
            .iter()
            .filter(|p| counts(p) && bent.iter().all(|b| far(**p, *b, 7.0)))
            .map(light)
            .collect();
        let lit = |v: &[u8]| v.iter().filter(|&&l| l > 90).count();
        let (a, b) = (lit(&on), lit(&off));
        let ok = on.len() >= 25 && a * 20 >= on.len() * 19 && off.len() >= 15 && b * 10 <= off.len();
        Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "lit at {a} of {} places along the orbits with the mass, and at {b} of {} along them without it (and away from the bent ones)",
                on.len(),
                off.len()
            ),
        }
    }

    /// The `mass-tour-orbits` and `mass-orbit-cursor` steps' checks ([`Self::uitest_orbits_check`]), the
    /// places reckoned here from the core's own steps.
    fn uitest_mass_orbit_checks(&self, sc: Screen, image: &egui::ColorImage) -> Check {
        use fractadyne_core::{formula::MANDELBROT, orbit_points};
        let px = |z: &(f64, f64)| self.viewport.pixel_of_f64(*z);
        if matches!(sc, Screen::MassTourOrbits) {
            let m = puller(MASS_ORBITS_MASS);
            let (n, steps) = MASS_ORBITS;
            let starts = (0..n).map(|k| {
                let t = f64::from(k) / f64::from(n - 1);
                let (a, b) = (MASS_ORBITS_FROM, MASS_ORBITS_TO);
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            });
            let (mut bent, mut plain) = (Vec::new(), Vec::new());
            for z in starts {
                bent.extend(m.orbit_points(z, MASS_ORBITS_C, MANDELBROT, steps, 16.0).iter().map(px));
                plain.extend(orbit_points(z, MASS_ORBITS_C, MANDELBROT, steps, 16.0).iter().map(px));
            }
            let stays = |z| m.orbit_points(z, MASS_ORBITS_C, MANDELBROT, 500, 16.0).len() == 501;
            let mut c = self.uitest_orbits_check(
                image,
                "a playing tour draws the orbits as its mass bends them",
                (bent, plain),
                &m,
                stays,
            );
            if !(self.tour_playing() && self.julia_mode) {
                c.verdict = Verdict::Fail;
                c.detail += &format!("; a tour plays: {}; a Julia view: {}", self.tour_playing(), self.julia_mode);
            }
            return c;
        }
        // The path between the steps, a few places along each of the first dozen.
        let m = puller(MASS_CURSOR_MASS);
        let along = |zs: Vec<(f64, f64)>| -> Vec<(f64, f64)> {
            zs.windows(2)
                .flat_map(|s| {
                    let (a, b) = (px(&s[0]), px(&s[1]));
                    [0.2, 0.35, 0.5, 0.65, 0.8].map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
                })
                .collect()
        };
        let stays = |c| m.orbit_points((0.0, 0.0), c, MANDELBROT, 500, 16.0).len() == 501;
        self.uitest_orbits_check(
            image,
            "the orbit under the pointer is the one the mass bends",
            (
                along(m.orbit_points((0.0, 0.0), MASS_CURSOR_AT, MANDELBROT, 12, 16.0)),
                along(orbit_points((0.0, 0.0), MASS_CURSOR_AT, MANDELBROT, 12, 16.0)),
            ),
            &m,
            stays,
        )
    }

    /// The `element-orbit-cursor` step's check ([`Self::uitest_orbits_check`]): places along each of the
    /// first dozen steps' paths through their corners against places along the straight line of each
    /// step that turned, which the overlay drew before step 7.
    fn uitest_element_orbit_check(&self, image: &egui::ColorImage) -> Check {
        use fractadyne_core::formula::MANDELBROT;
        let px = |z: &(f64, f64)| self.viewport.pixel_of_f64(*z);
        let m = element_cursor_masses();
        let (pts, corners) = m.orbit_path((0.0, 0.0), MASS_CURSOR_AT, MANDELBROT, 12, 16.0);
        let places = |l: &[(f64, f64)]| -> Vec<(f64, f64)> {
            l.windows(2)
                .flat_map(|s| {
                    let (a, b) = (px(&s[0]), px(&s[1]));
                    [0.2, 0.35, 0.5, 0.65, 0.8]
                        .map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
                })
                .collect()
        };
        let bent: Vec<(f64, f64)> = pts
            .windows(2)
            .enumerate()
            .flat_map(|(n, s)| {
                let mut l = vec![s[0]];
                l.extend(corners.get(n).into_iter().flatten());
                l.push(s[1]);
                places(&l)
            })
            .collect();
        let turned = corners.iter().filter(|c| !c.is_empty()).count();
        // The straight line of each step that turned, finely: where the overlay drew before step 7.
        let straight: Vec<(f64, f64)> = pts
            .windows(2)
            .enumerate()
            .filter(|(n, _)| corners.get(*n).is_some_and(|c| !c.is_empty()))
            .flat_map(|(_, s)| {
                let (a, b) = (px(&s[0]), px(&s[1]));
                (1..40).map(move |k| {
                    let t = f64::from(k) / 40.0;
                    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
                })
            })
            .collect();
        // Away from what is drawn: the bent paths themselves (not only their sampled places) and the
        // mirror's own marker.
        let mut drawn: Vec<((f64, f64), (f64, f64))> = Vec::new();
        for (n, s) in pts.windows(2).enumerate() {
            let mut l = vec![px(&s[0])];
            l.extend(corners.get(n).into_iter().flatten().map(px));
            l.push(px(&s[1]));
            drawn.extend(l.windows(2).map(|w| (w[0], w[1])));
        }
        for e in m.optics().list() {
            if let fractadyne_core::optics::Shape::Line { ax, ay, bx, by } = e.shape {
                drawn.push((px(&(ax, ay)), px(&(bx, by))));
            }
        }
        let to_segment = |p: (f64, f64), (a, b): ((f64, f64), (f64, f64))| {
            let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
            let t = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1).max(1e-12))
                .clamp(0.0, 1.0);
            (ap.0 - ab.0 * t).hypot(ap.1 - ab.1 * t)
        };
        let straight: Vec<(f64, f64)> = straight
            .into_iter()
            .filter(|&p| drawn.iter().all(|&seg| to_segment(p, seg) > 8.0))
            .collect();
        let stays = |c| m.orbit_points((0.0, 0.0), c, MANDELBROT, 500, 16.0).len() == 501;
        let mut check = self.uitest_orbits_check(
            image,
            "the orbit under the pointer bends where a mirror turned it",
            (bent, straight),
            &m,
            stays,
        );
        if turned < 1 {
            check.verdict = Verdict::Fail;
        }
        check.detail += &format!("; {turned} of its first steps turned");
        check
    }

    fn uitest_palette_adjust_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let before = ut.results.iter().rev().find(|r| r.name == "palette-aa");
        let (Some((px, size)), Some(b)) = (view, before) else {
            checks.push(Check { name: "palette-adjust".into(), verdict: Verdict::Fail, detail: "no picture of this step or no palette-aa step".into() });
            return;
        };
        // The share of pixels whose channels are within 4 levels of each other (the solid inside's
        // near-black is 3 apart).
        let gray = |a: &[u8]| {
            let n = a.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) <= 4).count();
            n as f64 / (a.len() / 4).max(1) as f64
        };
        let control = b.inside_view.as_ref().map(|v| gray(&v.0));
        let ran = passes_since(ran_why, b.ran_why);
        let export = self.uitest_export_view(*size).map(|e| gray(&e));
        let g = gray(px);
        let detail = format!("gray pixels: the view {g:.3}, an export of it {export:?}; the step before (control) {control:?}; passes caused {ran}");
        let ok = g >= 0.99 && export.is_some_and(|e| e >= 0.99) && control.is_some_and(|c| c <= 0.5) && ran == 0;
        checks.push(Check { name: "palette-adjust".into(), verdict: if ok { Verdict::Pass } else { Verdict::Fail }, detail });
    }

    /// The `julia-linked*` steps (C11): the color at the center of each dual pane in the screenshot,
    /// where each pane's center is c in its own plane, and the map each pane was drawn under
    /// (`Perf::view_map`).
    fn uitest_julia_link_checks(&self, sc: Screen, image: &egui::ColorImage, checks: &mut Vec<Check>) {
        let [w, h] = image.size;
        // The mean of a 5x5 block at each pane's center, in the screenshot's physical pixels.
        let centers = self.perf.layout.dual_panes.zip(self.perf.layout.window).map(|(panes, win)| {
            let ppp = w as f32 / win.width().max(1.0);
            panes.map(|r| {
                let c = r.center();
                let (cx, cy) = ((c.x * ppp) as i64, (c.y * ppp) as i64);
                let (mut sum, mut n) = ([0.0f64; 3], 0.0f64);
                for y in cy - 2..=cy + 2 {
                    for x in cx - 2..=cx + 2 {
                        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                            let p = image.pixels[y as usize * w + x as usize];
                            sum[0] += p.r() as f64;
                            sum[1] += p.g() as f64;
                            sum[2] += p.b() as f64;
                            n += 1.0;
                        }
                    }
                }
                sum.map(|s| (s / n.max(1.0) * 10.0).round() / 10.0)
            })
        });
        let apart = centers.map(|[a, b]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max));
        let maps = self.perf.view_map;
        let follows = match maps {
            [Some((set, _)), Some((julia, _))] => Some(julia == set.one_iteration_on()),
            _ => None,
        };
        let fitted = maps[0].is_some_and(|(_, window)| window.is_some());
        let (name, ok) = match sc {
            Screen::JuliaLinkedOff => (
                "unlinked, the Julia pane on its own map: z = c a step of the palette from c (control)",
                apart.is_some_and(|a| a >= 12.0) && follows == Some(false),
            ),
            Screen::JuliaLinked => (
                "linked: the Julia pane colors z = c as the set colors c",
                apart.is_some_and(|a| a <= 6.0) && follows == Some(true) && !fitted,
            ),
            _ => (
                "linked under a fitted range: the Julia pane takes the set's",
                apart.is_some_and(|a| a <= 6.0) && follows == Some(true) && fitted,
            ),
        };
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "pane centers (set, Julia) {centers:?}, largest channel difference {apart:?}; the Julia map is the set's one iteration on: {follows:?}; \
                 maps: set {:?}, Julia {:?}",
                maps[0], maps[1]
            ),
        });
    }

    fn uitest_palette_aa_checks(&self, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        let fail = |name: &str, detail: String| Check { name: name.into(), verdict: Verdict::Fail, detail };
        let base = ut.results.iter().rev().find(|r| r.name == "palette-aa-base");
        let (Some((px, size)), Some(b)) = (view, base) else {
            checks.push(fail("palette-aa", "no picture of this step or no palette-aa-base step".into()));
            return;
        };
        let Some((prev, _)) = b.inside_view.as_ref().filter(|p| p.1 == *size && p.0.len() == px.len()) else {
            checks.push(fail("palette-aa", "no picture from palette-aa-base at this step's size".into()));
            return;
        };
        // Mean |difference| over every pixel, RGB, 0-255.
        let diff = |a: &[u8], b: &[u8]| -> f64 {
            let s: f64 = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(p, q)| (0..3).map(|k| (p[k] as f64 - q[k] as f64).abs()).sum::<f64>()).sum();
            s / (3 * (a.len() / 4).max(1)) as f64
        };
        // Passes the box caused (KEY or FORCED; a probe's do not count).
        let ran = passes_since(ran_why, b.ran_why);
        let changed = diff(px, prev);
        let detail = format!("the view changed by {changed:.2}; passes caused {ran}");
        let ok = changed >= UITEST_PALETTE_AA_CHANGE && ran == 0;
        checks.push(if ok { pass("palette-aa", detail) } else { fail("palette-aa", detail) });
        // The export: as the app builds it (the box ticked), point sampled, and 8x8 supersampled.
        let app = self.uitest_export_view(*size);
        let off = self.uitest_export_view_with(*size, |r| r.aa_palette = fractadyne_gpu::PaletteAa::Off);
        let truth = self.uitest_export_view_with(*size, |r| {
            r.aa_palette = fractadyne_gpu::PaletteAa::Off;
            r.ss = 8;
        });
        let (detail, ok) = match (&app, &off, &truth) {
            (Some(a), Some(o), Some(t)) if a.len() == t.len() && o.len() == t.len() => {
                let (ea, eo) = (diff(a, t), diff(o, t));
                (format!("against 8x8 samples: an export of the view {ea:.2}, point sampled {eo:.2}"), eo >= 2.0 && ea <= 0.6 * eo)
            }
            _ => ("an export failed".into(), false),
        };
        checks.push(if ok { pass("palette-aa-export", detail) } else { fail("palette-aa-export", detail) });
    }

    /// The basin steps' checks (D4), on the view as its own coloring draws it:
    /// - `basin`: against `basin-solid` (the inside: its default color exactly there), the inside
    ///   changed and varies (bands, not one color), the outside did not move, the Inside list's claim
    ///   is what ran, and an export of the view is the screen over the inside's core.
    /// - `basin-plane`: the parameter plane's inside colored by each pixel's own count (D4 point 4):
    ///   next to none of it the inside's solid color, which it all was before (the self-test `basins`
    ///   holds the counts to the CPU's).
    fn uitest_basin_checks(&self, sc: Screen, ut: &UiTest, view: Option<&(Vec<u8>, [u32; 2])>, ran_why: [u64; 7], checks: &mut Vec<Check>) {
        use crate::ui::method_list::SwitchCost;
        let fail = |name: &str, detail: String| Check { name: name.into(), verdict: Verdict::Fail, detail };
        let ic = fractadyne_state::default_interior_color();
        let ic8 = [0, 1, 2].map(|k| (ic[k].clamp(0.0, 1.0) * 255.0 + 0.5) as i32);
        let is_ic = |p: &[u8]| (0..3).all(|k| (p[k] as i32 - ic8[k]).abs() <= 2);
        let Some((px, size)) = view else {
            checks.push(fail("basin", "no picture of this step".into()));
            return;
        };
        let (w, h) = (size[0] as usize, size[1] as usize);
        if matches!(sc, Screen::BasinPlane) {
            let n_in = px.chunks_exact(4).filter(|p| is_ic(p)).count();
            let detail = format!("{n_in} of {} pixels the inside's solid color {ic8:?}", w * h);
            // The home view's inside is 6.9% of the frame here (2026-11-28), all of it the solid
            // color while the plane had no count; with each pixel's own, only the rim where no
            // period was found within the iterations keeps it.
            checks.push(if n_in * 50 < w * h {
                pass("basin-plane-inside-counted", detail)
            } else {
                fail("basin-plane-inside-counted", detail)
            });
            return;
        }
        let step = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
        let Some(before) = step("basin-solid") else {
            checks.push(fail("basin", "no basin-solid step to compare against".into()));
            return;
        };
        let Some((solid_px, _)) = before.inside_view.as_ref().filter(|b| b.1 == *size && b.0.len() == px.len()) else {
            checks.push(fail("basin", format!("no picture from basin-solid at this step's size {size:?}")));
            return;
        };
        let inside: Vec<bool> = solid_px.chunks_exact(4).map(is_ic).collect();
        let within = |i: usize, r: i64, all: bool| {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let hit = |dx: i64, dy: i64| {
                let (u, v) = (x + dx, y + dy);
                u >= 0 && v >= 0 && (u as usize) < w && (v as usize) < h && inside[v as usize * w + u as usize]
            };
            let mut it = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)));
            if all { it.all(|(dx, dy)| hit(dx, dy)) } else { it.any(|(dx, dy)| hit(dx, dy)) }
        };
        let is_in = |i: usize| inside[i];
        let is_out = |i: usize| !within(i, 2, false);
        let core = |i: usize| within(i, 2, true);
        let diff = |a: &[u8], b: &[u8], pick: &dyn Fn(usize) -> bool| -> (f64, usize) {
            let (mut s, mut n) = (0.0, 0usize);
            for i in (0..w * h).filter(|i| pick(*i)) {
                for k in 0..3 {
                    s += (a[i * 4 + k] as f64 - b[i * 4 + k] as f64).abs();
                }
                n += 1;
            }
            (if n > 0 { s / (3 * n) as f64 } else { 0.0 }, n)
        };
        let l: Vec<f64> = (0..w * h).filter(|i| is_in(*i)).map(|i| 0.299 * px[i * 4] as f64 + 0.587 * px[i * 4 + 1] as f64 + 0.114 * px[i * 4 + 2] as f64).collect();
        let m = l.iter().sum::<f64>() / l.len().max(1) as f64;
        let spread = (l.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / l.len().max(1) as f64).sqrt();
        let n_in = l.len();
        let (d_in, _) = diff(px, solid_px, &is_in);
        let (d_out, n_out) = diff(px, solid_px, &is_out);
        let claimed = before.inside_basin_cost;
        let ran = passes_since(ran_why, before.ran_why);
        let detail = format!(
            "{n_in} inside pixels of {}: changed by {d_in:.1}, luma spread {spread:.1}; {n_out} outside pixels changed by {d_out:.2}; the list said {claimed:?}, passes caused {ran}",
            w * h
        );
        let ok = n_in * 20 >= w * h && d_in >= 8.0 && spread >= 2.0 && d_out <= 1.0;
        checks.push(if ok { pass("basin-colors-the-inside", detail.clone()) } else { fail("basin-colors-the-inside", detail.clone()) });
        let honest = matches!(claimed, Some(SwitchCost::Recalculates)) && ran > 0;
        checks.push(if honest { pass("basin-switch-cost", detail) } else { fail("basin-switch-cost", detail) });
        // The export path's basins: an export of the view is the screen over the inside's core, as
        // 8x8 block means. ⭐Not pixel by pixel: the screen's picture averages about 3x3 live texels
        // a pixel and the export takes one sample, and the bands are sharp (black to white within a
        // pixel or two of Ember): pixel by pixel the two read 6.1 apart, median 3.0, 99th 51
        // (2026-11-28), where the trap's smooth inside reads under 3. CONTROL: the solid inside of
        // the step before.
        let blocks = |a: &[u8]| -> Vec<[f64; 3]> {
            let mut out = Vec::new();
            for by in 0..h / 8 {
                for bx in 0..w / 8 {
                    let ids: Vec<usize> = (0..64).map(|k| (by * 8 + k / 8) * w + bx * 8 + k % 8).collect();
                    if ids.iter().all(|i| core(*i)) {
                        out.push([0, 1, 2].map(|c| ids.iter().map(|i| a[i * 4 + c] as f64).sum::<f64>() / 64.0));
                    }
                }
            }
            out
        };
        let block_diff = |a: &[[f64; 3]], b: &[[f64; 3]]| a.iter().zip(b).map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).abs()).sum::<f64>() / 3.0).sum::<f64>() / a.len().max(1) as f64;
        let export = self.uitest_export_view(*size).filter(|e| e.len() == px.len());
        let (detail, ok) = match &export {
            Some(e) => {
                let (be, bv, bs) = (blocks(e), blocks(px), blocks(solid_px));
                let (same, control) = (block_diff(&be, &bv), block_diff(&be, &bs));
                let (each, _) = diff(e, px, &core);
                (
                    format!("over {} 8x8 blocks of the inside's core: an export vs the view {same:.2}, vs the solid inside {control:.1} (pixel by pixel vs the view {each:.2})", be.len()),
                    be.len() >= 10 && same <= 3.0 && control >= 10.0,
                )
            }
            None => ("no export of the view".into(), false),
        };
        checks.push(if ok { pass("basin-export-is-the-view", detail) } else { fail("basin-export-is-the-view", detail) });
    }

    /// The period's steps (coloring plan D3), against `period-solid`'s picture (its inside the solid
    /// color exactly, its outside what is more than two pixels from that):
    /// - `period`: the inside changed and varies (each component its period's color, shaded), the
    ///   outside did not; what the Inside list said (a calculation) is what ran; an export of the view
    ///   is the screen over the inside's core (8x8 block means, as the basins' step: the screen
    ///   averages its texels, the export takes one sample a pixel).
    /// - `period-trap`: the trap's shading changes the inside from `period`'s, and not the outside.
    /// - `period-distance`: the distance (G1) changes the inside from `period`'s and varies over its
    ///   core, and does not change the outside.
    fn uitest_period_checks(
        &self,
        sc: Screen,
        ut: &UiTest,
        view: Option<&(Vec<u8>, [u32; 2])>,
        ran_why: [u64; 7],
        checks: &mut Vec<Check>,
    ) {
        use crate::ui::method_list::SwitchCost;
        let fail = |name: &str, detail: String| Check {
            name: name.into(),
            verdict: Verdict::Fail,
            detail,
        };
        let ic = fractadyne_state::default_interior_color();
        let ic8 = [0, 1, 2].map(|k| (ic[k].clamp(0.0, 1.0) * 255.0 + 0.5) as i32);
        let is_ic = |p: &[u8]| (0..3).all(|k| (p[k] as i32 - ic8[k]).abs() <= 2);
        let Some((px, size)) = view else {
            checks.push(fail("period", "no picture of this step".into()));
            return;
        };
        let (w, h) = (size[0] as usize, size[1] as usize);
        let step = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
        let Some(before) = step("period-solid") else {
            checks.push(fail(
                "period",
                "no period-solid step to compare against".into(),
            ));
            return;
        };
        let Some((solid_px, _)) = before
            .inside_view
            .as_ref()
            .filter(|b| b.1 == *size && b.0.len() == px.len())
        else {
            checks.push(fail(
                "period",
                format!("no picture from period-solid at this step's size {size:?}"),
            ));
            return;
        };
        let inside: Vec<bool> = solid_px.chunks_exact(4).map(is_ic).collect();
        let within = |i: usize, r: i64, all: bool| {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let hit = |dx: i64, dy: i64| {
                let (u, v) = (x + dx, y + dy);
                u >= 0
                    && v >= 0
                    && (u as usize) < w
                    && (v as usize) < h
                    && inside[v as usize * w + u as usize]
            };
            let mut it = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)));
            if all {
                it.all(|(dx, dy)| hit(dx, dy))
            } else {
                it.any(|(dx, dy)| hit(dx, dy))
            }
        };
        let is_in = |i: usize| inside[i];
        let is_out = |i: usize| !within(i, 2, false);
        let core = |i: usize| within(i, 2, true);
        let diff = |a: &[u8], b: &[u8], pick: &dyn Fn(usize) -> bool| -> (f64, usize) {
            let (mut s, mut n) = (0.0, 0usize);
            for i in (0..w * h).filter(|i| pick(*i)) {
                for k in 0..3 {
                    s += (a[i * 4 + k] as f64 - b[i * 4 + k] as f64).abs();
                }
                n += 1;
            }
            (if n > 0 { s / (3 * n) as f64 } else { 0.0 }, n)
        };
        if matches!(sc, Screen::PeriodTrap) {
            let Some((period_px, _)) = step("period")
                .and_then(|r| r.inside_view.as_ref())
                .filter(|b| b.1 == *size && b.0.len() == px.len())
            else {
                checks.push(fail(
                    "period-trap",
                    "no picture from the period step at this size".into(),
                ));
                return;
            };
            let (d_in, n_in) = diff(px, period_px, &core);
            let (d_out, n_out) = diff(px, period_px, &is_out);
            let detail = format!("{n_in} inside pixels changed from the multiplier's shading by {d_in:.1}; {n_out} outside pixels by {d_out:.2}");
            let ok = n_in * 50 >= w * h && d_in >= 2.0 && d_out <= 1.0;
            checks.push(if ok {
                pass("period-trap-shades-the-inside", detail)
            } else {
                fail("period-trap-shades-the-inside", detail)
            });
            return;
        }
        // The inside by its distance (coloring plan G1): changed from the period's colors over the
        // inside's core, varying there (a gradient toward each component's edge, not one color), and
        // the outside as it was.
        if matches!(sc, Screen::PeriodDistance) {
            let Some((period_px, _)) = step("period")
                .and_then(|r| r.inside_view.as_ref())
                .filter(|b| b.1 == *size && b.0.len() == px.len())
            else {
                checks.push(fail(
                    "period-distance",
                    "no picture from the period step at this size".into(),
                ));
                return;
            };
            let (d_in, n_in) = diff(px, period_px, &core);
            let (d_out, n_out) = diff(px, period_px, &is_out);
            let luma: Vec<f64> = (0..w * h)
                .filter(|i| core(*i))
                .map(|i| {
                    0.299 * px[i * 4] as f64
                        + 0.587 * px[i * 4 + 1] as f64
                        + 0.114 * px[i * 4 + 2] as f64
                })
                .collect();
            let m = luma.iter().sum::<f64>() / luma.len().max(1) as f64;
            let spread = (luma.iter().map(|v| (v - m) * (v - m)).sum::<f64>()
                / luma.len().max(1) as f64)
                .sqrt();
            let detail = format!(
                "{n_in} inside pixels changed from the period's colors by {d_in:.1}, their luma spread {spread:.1}; {n_out} outside pixels by {d_out:.2}"
            );
            let ok = n_in * 50 >= w * h && d_in >= 2.0 && spread >= 4.0 && d_out <= 1.0;
            checks.push(if ok {
                pass("period-distance-shades-the-inside", detail)
            } else {
                fail("period-distance-shades-the-inside", detail)
            });
            return;
        }
        let l: Vec<f64> = (0..w * h)
            .filter(|i| is_in(*i))
            .map(|i| {
                0.299 * px[i * 4] as f64
                    + 0.587 * px[i * 4 + 1] as f64
                    + 0.114 * px[i * 4 + 2] as f64
            })
            .collect();
        let m = l.iter().sum::<f64>() / l.len().max(1) as f64;
        let spread =
            (l.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / l.len().max(1) as f64).sqrt();
        let n_in = l.len();
        let (d_in, _) = diff(px, solid_px, &is_in);
        let (d_out, n_out) = diff(px, solid_px, &is_out);
        let claimed = before.inside_period_cost;
        let ran = passes_since(ran_why, before.ran_why);
        let detail = format!(
            "{n_in} inside pixels of {}: changed by {d_in:.1}, luma spread {spread:.1}; {n_out} outside pixels changed by {d_out:.2}; the list said {claimed:?}, passes caused {ran}",
            w * h
        );
        let ok = n_in * 20 >= w * h && d_in >= 8.0 && spread >= 2.0 && d_out <= 1.0;
        checks.push(if ok {
            pass("period-colors-the-inside", detail.clone())
        } else {
            fail("period-colors-the-inside", detail.clone())
        });
        let honest = matches!(claimed, Some(SwitchCost::Recalculates)) && ran > 0;
        checks.push(if honest {
            pass("period-switch-cost", detail)
        } else {
            fail("period-switch-cost", detail)
        });
        let blocks =
            |a: &[u8]| -> Vec<[f64; 3]> {
                let mut out = Vec::new();
                for by in 0..h / 8 {
                    for bx in 0..w / 8 {
                        let ids: Vec<usize> = (0..64)
                            .map(|k| (by * 8 + k / 8) * w + bx * 8 + k % 8)
                            .collect();
                        if ids.iter().all(|i| core(*i)) {
                            out.push([0, 1, 2].map(|c| {
                                ids.iter().map(|i| a[i * 4 + c] as f64).sum::<f64>() / 64.0
                            }));
                        }
                    }
                }
                out
            };
        let block_diff = |a: &[[f64; 3]], b: &[[f64; 3]]| {
            a.iter()
                .zip(b)
                .map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).abs()).sum::<f64>() / 3.0)
                .sum::<f64>()
                / a.len().max(1) as f64
        };
        let export = self
            .uitest_export_view(*size)
            .filter(|e| e.len() == px.len());
        let (detail, ok) = match &export {
            Some(e) => {
                let (be, bv, bs) = (blocks(e), blocks(px), blocks(solid_px));
                let (same, control) = (block_diff(&be, &bv), block_diff(&be, &bs));
                (
                    format!("over {} 8x8 blocks of the inside's core: an export vs the view {same:.2}, vs the solid inside {control:.1}", be.len()),
                    be.len() >= 10 && same <= 3.0 && control >= 10.0,
                )
            }
            None => ("no export of the view".into(), false),
        };
        checks.push(if ok {
            pass("period-export-is-the-view", detail)
        } else {
            fail("period-export-is-the-view", detail)
        });
    }

    /// The Inside steps' checks (B5), each against the step before.
    fn uitest_inside_checks(
        &self,
        sc: Screen,
        ut: &UiTest,
        view: Option<&(Vec<u8>, [u32; 2])>,
        ran_why: [u64; 7],
        checks: &mut Vec<Check>,
    ) {
        use crate::ui::method_list::SwitchCost;
        let fail = |name: &str, detail: String| Check { name: name.into(), verdict: Verdict::Fail, detail };
        let step = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
        // The solid control: inside-solid's (Smooth), or for the orbit's shape (§15) its own, the
        // same view under Orbit shape.
        let solid_step = if matches!(sc, Screen::InsideShape) { "inside-shape-solid" } else { "inside-solid" };
        let solid = step(solid_step).and_then(|r| r.inside_view.clone());
        // The inside, as the solid step drew it: the interior color exactly. The outside: what is
        // more than two pixels from it (an edge pixel blends the two).
        let Some((solid_px, size)) = solid else {
            checks.push(fail("inside", format!("no picture from {solid_step}")));
            return;
        };
        let (w, h) = (size[0] as usize, size[1] as usize);
        // The color the solid step drew its inside with: the default, not this step's (`inside-color`
        // changes it; read from the app, its mask found no inside at all).
        let ic = fractadyne_state::default_interior_color();
        let ic8 = [0, 1, 2].map(|k| (ic[k].clamp(0.0, 1.0) * 255.0 + 0.5) as i32);
        let inside: Vec<bool> = solid_px.chunks_exact(4).map(|p| (0..3).all(|k| (p[k] as i32 - ic8[k]).abs() <= 2)).collect();
        let near: Vec<bool> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                (-2..=2).any(|dy| (-2..=2).any(|dx| {
                    let (u, v) = (x + dx, y + dy);
                    u >= 0 && v >= 0 && (u as usize) < w && (v as usize) < h && inside[v as usize * w + u as usize]
                }))
            })
            .collect();
        // Mean |difference| over the pixels `pick` keeps, and their count.
        let diff = |a: &[u8], b: &[u8], pick: &dyn Fn(usize) -> bool| -> (f64, usize) {
            let (mut s, mut n) = (0.0, 0usize);
            for i in (0..w * h).filter(|i| pick(*i)) {
                for k in 0..3 {
                    s += (a[i * 4 + k] as f64 - b[i * 4 + k] as f64).abs();
                }
                n += 1;
            }
            (if n > 0 { s / (3 * n) as f64 } else { 0.0 }, n)
        };
        let spread = |a: &[u8], pick: &dyn Fn(usize) -> bool| -> f64 {
            let l: Vec<f64> = (0..w * h).filter(|i| pick(*i)).map(|i| 0.299 * a[i * 4] as f64 + 0.587 * a[i * 4 + 1] as f64 + 0.114 * a[i * 4 + 2] as f64).collect();
            let m = l.iter().sum::<f64>() / l.len().max(1) as f64;
            (l.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / l.len().max(1) as f64).sqrt()
        };
        let Some((px, _)) = view.filter(|v| v.1 == size && v.0.len() == solid_px.len()) else {
            let got = view.map(|v| (v.1, v.0.len()));
            checks.push(fail("inside", format!("no picture of this step at the solid step's size {size:?} ({} bytes): {got:?}", solid_px.len())));
            return;
        };
        let n_in = inside.iter().filter(|b| **b).count();
        let is_in = |i: usize| inside[i];
        let is_out = |i: usize| !near[i];
        // Passes a change caused since `before` (KEY or FORCED; a probe's do not count).
        let caused = |before: &str| step(before).map(|r| passes_since(ran_why, r.ran_why));
        // The inside's core: inside pixels two clear of its edge (an edge pixel blends, and a dark
        // outside pixel can pass for the inside's near-black: 2 of 5,211 did, 2026-11-13).
        let core = |i: usize| {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            (-2..=2).all(|dy| (-2..=2).all(|dx| {
                let (u, v) = (x + dx, y + dy);
                u >= 0 && v >= 0 && (u as usize) < w && (v as usize) < h && inside[v as usize * w + u as usize]
            }))
        };
        match sc {
            Screen::InsideShape => {
                // Path length inside (§15), against the same view with a solid inside: the inside's
                // core changes and varies (rings in the main cardioid), the outside does not move,
                // its fitted window was measured, and no pass ran: the Orbit shape frame held the
                // shape, so the list's "recolors" was right.
                let (d_out, n_out) = diff(px, &solid_px, &is_out);
                let (d_in, _) = diff(px, &solid_px, &is_in);
                let sp = spread(px, &core);
                let claimed = step("inside-shape-solid").and_then(|r| r.inside_shape_cost);
                let ran = caused("inside-shape-solid");
                let win = self.inside_window(0);
                let detail = format!(
                    "{n_in} inside pixels of {}: changed by {d_in:.1}, the core's luma spread {sp:.1}; {n_out} outside pixels changed by {d_out:.2}; window {win:?}; the list said {claimed:?}, passes caused {ran:?}",
                    w * h
                );
                let ok = n_in * 20 >= w * h && d_in >= 8.0 && sp >= 2.0 && d_out <= 1.0 && win.is_some();
                checks.push(if ok { pass("inside-shape-colors-the-inside", detail.clone()) } else { fail("inside-shape-colors-the-inside", detail.clone()) });
                let honest = claimed == Some(SwitchCost::Recolors) && ran == Some(0);
                checks.push(if honest { pass("inside-shape-recolors", detail) } else { fail("inside-shape-recolors", detail) });
            }
            Screen::InsideColor => {
                // Every pixel of the inside's core the chosen color (display space: bytes ×255).
                let want = UITEST_INSIDE_COLOR.map(|v| (v * 255.0 + 0.5) as i32);
                let n_core = (0..w * h).filter(|i| core(*i)).count();
                let off = (0..w * h).filter(|i| core(*i) && (0..3).any(|k| (px[i * 4 + k] as i32 - want[k]).abs() > 2)).count();
                let (d_out, _) = diff(px, &solid_px, &is_out);
                let ran = caused("inside-solid");
                // Which passes, by reason, and the iterations at both captures: a pass here that the
                // solid step's change still owed (its automatic iterations still moving, say) is not
                // the color's (PLUTO's two cards counted one, 2026-11-25..26; the 3080 none).
                let why = step("inside-solid").map(|r| {
                    let names = ["forced", "key", "tile", "chunk", "probe", "split", "empty"];
                    let by: Vec<String> = names
                        .iter()
                        .enumerate()
                        .filter(|&(i, _)| ran_why[i] > r.ran_why[i])
                        .map(|(i, n)| format!("{n} {}", ran_why[i] - r.ran_why[i]))
                        .collect();
                    format!("{}; iterations {} at inside-solid, {} here", if by.is_empty() { "none".into() } else { by.join(", ") }, r.iter_at_capture, self.perf.last_eff_iter)
                });
                let detail = format!("{n_core} pixels of the inside's core ({n_in} inside), {off} not {want:?}; the outside changed by {d_out:.2}; passes caused {ran:?} ({})", why.unwrap_or_default());
                let ok = n_core * 25 >= w * h && off == 0 && d_out <= 0.5 && ran == Some(0);
                checks.push(if ok { pass("inside-color", detail) } else { fail("inside-color", detail) });
            }
            Screen::InsideFit => {
                // Against the step before (the same inside, unfitted): the core spreads wider, the
                // outside does not move, and no pass ran (the trap was counted already).
                let before = step("inside-palette").and_then(|r| r.inside_view.clone());
                let Some((prev, _)) = before.filter(|b| b.0.len() == px.len()) else {
                    checks.push(fail("inside-fit", "no picture from inside-palette".into()));
                    return;
                };
                let (sp_fit, sp_before) = (spread(px, &core), spread(&prev, &core));
                let (d_out, _) = diff(px, &prev, &is_out);
                let ran = caused("inside-palette");
                let win = self.inside_window(0);
                let detail = format!(
                    "the inside's core spreads {sp_fit:.1} fitted, {sp_before:.1} before; window {win:?}; the outside changed by {d_out:.2}; passes caused {ran:?}"
                );
                let ok = win.is_some() && sp_fit >= 1.5 * sp_before && d_out <= 0.5 && ran == Some(0);
                checks.push(if ok { pass("inside-fit", detail) } else { fail("inside-fit", detail) });
                // An export of the view takes the same window: it is the screen over the core.
                // CONTROL: the unfitted inside of the step before.
                let export = self.uitest_export_view(size).filter(|e| e.len() == px.len());
                let detail = match &export {
                    Some(e) => {
                        let ((same, n), (control, _)) = (diff(e, px, &core), diff(e, &prev, &core));
                        format!("over {n} inside pixels: an export vs the view {same:.2}; vs the unfitted inside {control:.1}")
                    }
                    None => "no export of the view".into(),
                };
                let ok = export.as_ref().is_some_and(|e| diff(e, px, &core).0 <= 3.0 && diff(e, &prev, &core).0 >= 10.0);
                checks.push(if ok { pass("inside-fit-export-is-the-view", detail) } else { fail("inside-fit-export-is-the-view", detail) });
                // (Whether a fitted inside lets the supersampling converge cannot be asked here: it
                // runs only past 2^33 and never under a harness. A `--shot` of a deep view asks it.)
            }
            Screen::InsideTrap => {
                let (d_out, n_out) = diff(px, &solid_px, &is_out);
                let (d_in, _) = diff(px, &solid_px, &is_in);
                let sp = spread(px, &is_in);
                let claimed = step("inside-solid").and_then(|r| r.inside_trap_cost);
                let ran = caused("inside-solid");
                let detail = format!(
                    "{n_in} inside pixels of {}: changed by {d_in:.1}, luma spread {sp:.1}; {n_out} outside pixels changed by {d_out:.2}; the list said {claimed:?}, passes caused {ran:?}",
                    w * h
                );
                // A solid inside spreads 0; the trap's in Ember at home, 4.9 (2026-11-13).
                let ok = n_in * 20 >= w * h && d_in >= 8.0 && sp >= 2.0 && d_out <= 1.0;
                checks.push(if ok { pass("inside-trap-colors-the-inside", detail.clone()) } else { fail("inside-trap-colors-the-inside", detail.clone()) });
                // The Inside list's claim, against the GPU's own record (B6's rule).
                let honest = matches!((claimed, ran), (Some(SwitchCost::Recalculates), Some(n)) if n > 0)
                    || matches!((claimed, ran), (Some(SwitchCost::Recolors), Some(0)));
                checks.push(if honest { pass("inside-switch-cost", detail) } else { fail("inside-switch-cost", detail) });
            }
            Screen::InsidePalette => {
                let before = step("inside-trap").and_then(|r| r.inside_view.clone());
                let Some((prev, _)) = before.filter(|b| b.0.len() == px.len()) else {
                    checks.push(fail("inside-palette-recolors", "no picture from inside-trap".into()));
                    return;
                };
                let (d_out, _) = diff(px, &prev, &is_out);
                let (d_in, _) = diff(px, &prev, &is_in);
                let ran = caused("inside-trap");
                let detail = format!("inside changed by {d_in:.1}, outside by {d_out:.2}; passes caused since inside-trap {ran:?}");
                let ok = d_in >= 8.0 && d_out <= 0.5 && ran == Some(0);
                checks.push(if ok { pass("inside-palette-recolors", detail) } else { fail("inside-palette-recolors", detail) });
                // The export path's second LUT: an export of the view is the screen, over the inside's
                // core (inside pixels two clear of its edge, where an export's one sample and the
                // screen's two agree). CONTROL: the step before's inside, in the outside palette.
                // (Over the whole picture, as block means, the inside's 7% read 0.27 against 2.95.)
                let export = self.uitest_export_view(size).filter(|e| e.len() == px.len());
                let detail = match &export {
                    Some(e) => {
                        let ((same, n), (control, _)) = (diff(e, px, &core), diff(e, &prev, &core));
                        let detail = format!("over {n} inside pixels: an export vs the view {same:.2}; vs the inside in the outside palette {control:.1}");
                        checks.push(if n > 100 && same <= 3.0 && control >= 20.0 {
                            pass("inside-export-is-the-view", detail.clone())
                        } else {
                            fail("inside-export-is-the-view", detail.clone())
                        });
                        detail
                    }
                    None => String::new(),
                };
                if export.is_none() {
                    checks.push(fail("inside-export-is-the-view", format!("no export of the view {detail}")));
                }
            }
            Screen::InsidePaletteBrowser => {
                use crate::palette_preview::InsideRow;
                let (ice, mondrian) = (fractadyne_color::preset_by_id("ice"), fractadyne_color::preset_by_id("mondrian"));
                // The preview: shown on the view, chosen nowhere.
                let shown = self.coloring.interior_preview.shown();
                let ok = self.palette_browser.target == crate::ui::palette_browser::BrowserTarget::Inside
                    && self.browser_drawn_views().contains(&0)
                    && shown == mondrian.map(InsideRow::Preset)
                    && self.shown_interior_palette() == mondrian
                    && self.coloring.interior_palette == ice;
                let tile = mondrian.and_then(|m| self.coloring.interior_preview.row_rect(InsideRow::Preset(m)));
                let detail = format!(
                    "target {:?}, thumbnails of views {:?}; previewing {shown:?}, the screen's inside {:?}, chosen {:?}; {} pointer events left; \
                     Mondrian's tile drawn at {tile:?}",
                    self.palette_browser.target,
                    self.browser_drawn_views(),
                    self.shown_interior_palette(),
                    self.coloring.interior_palette,
                    self.harness.uitest_pointer.len()
                );
                checks.push(if ok {
                    pass("inside-browser-previews-and-chooses-nothing", detail)
                } else {
                    fail("inside-browser-previews-and-chooses-nothing", detail)
                });
                // The tiles: Mondrian's is the screen (previewing it) inside and out; Ice's differs
                // inside only. CONTROL: an OUTSIDE tile in Ice, which changes the outside.
                let (Some(ice), Some(mondrian)) = (ice, mondrian) else {
                    checks.push(fail("inside-browser-tiles", "no Ice or Mondrian preset".into()));
                    return;
                };
                let cells = self.uitest_inside_atlas_read(&[mondrian, ice], size);
                let outside_ice = self.uitest_outside_atlas_read(ice, size);
                let detail = match (cells.as_deref(), outside_ice.as_ref()) {
                    (Some([m, i]), Some(o)) if m.len() == px.len() && i.len() == px.len() && o.len() == px.len() => {
                        let ((m_in, _), (m_out, _)) = (diff(m, px, &is_in), diff(m, px, &is_out));
                        let ((i_in, _), (i_out, _)) = (diff(i, px, &is_in), diff(i, px, &is_out));
                        let (o_out, _) = diff(o, px, &is_out);
                        let ok = m_in <= 1.0 && m_out <= 0.5 && i_in >= 8.0 && i_out <= 0.5 && o_out >= 8.0;
                        let detail = format!(
                            "Mondrian's tile vs the screen: inside {m_in:.2}, outside {m_out:.2}; Ice's: inside {i_in:.1}, outside {i_out:.2}; \
                             control, an outside tile in Ice: outside {o_out:.1}"
                        );
                        checks.push(if ok { pass("inside-browser-tiles", detail.clone()) } else { fail("inside-browser-tiles", detail.clone()) });
                        detail
                    }
                    _ => {
                        let detail = "the tiles did not render at the view's size".to_string();
                        checks.push(fail("inside-browser-tiles", detail.clone()));
                        detail
                    }
                };
                let _ = detail;
            }
            _ => {
                // The trap method, the inside solid: the solid step's inside, one color again, where
                // the trap method's own inside (CONTROL: the view's cell with the trap's own interior)
                // varies.
                let (d_in, _) = diff(px, &solid_px, &is_in);
                let own = self.render_state.as_ref().and_then(|rs| {
                    use fractadyne_gpu::atlas::{self, AtlasCell, AtlasPalette, CellColoring};
                    let lut = self.bake_palette(&self.active_gradient());
                    let palette = AtlasPalette { lut: lut.entries, smooth: lut.smooth };
                    let m = crate::ColorMethod::OrbitTrap;
                    let cell = AtlasCell {
                        palette: &palette,
                        coloring: Some(CellColoring { method: m, cycle: self.color_cycle_for(m), interior: crate::InteriorShading::Method }),
                        inside: None,
                    };
                    let a = atlas::render_atlas(rs, 0, &[cell], size, 1, None).ok()?;
                    let b = atlas::read_cell(rs, &a, 0);
                    atlas::free_palette_atlas(rs, a);
                    b
                });
                let sp_own = own.as_ref().map(|o| spread(o, &is_in));
                let detail = format!("inside vs the solid step's: {d_in:.2}; the trap's own inside spreads {sp_own:?}");
                let ok = d_in <= 1.0 && sp_own.is_some_and(|s| s >= 2.0);
                checks.push(if ok { pass("inside-solid-under-trap", detail) } else { fail("inside-solid-under-trap", detail) });
            }
        }
    }

    /// The method sheet's calculated cells (coloring plan B7, step 4), step by step.
    fn uitest_sheet_render_checks(&self, sc: Screen, ut: &UiTest, calculated: &[(crate::ui::method_sheet::SheetCell, Vec<u8>, [u32; 2])], checks: &mut Vec<Check>) {
        let r = &self.method_sheet.render;
        let (done, priced) = r.counts();
        let wanted = crate::ui::method_sheet::sheet_plan(self.fractal.caps(), self.sheet_frame())
            .into_iter()
            .flat_map(|(_, cs)| cs)
            .filter(|(_, s)| *s == crate::ui::method_sheet::CellSource::Render)
            .count();
        let fail = |name: &str, detail: String| Check {
            name: name.into(),
            verdict: Verdict::Fail,
            detail,
        };
        match sc {
            // Home: every such cell calculated by itself, and they differ (ANTI-VACUITY: a cell
            // colored by the wrong method, or one picture for all, would not).
            Screen::MethodSheet => {
                let find = |m: crate::ColorMethod, f: Option<f32>| {
                    calculated
                        .iter()
                        .find(|(c, _, _)| c.method == m && (f.is_none() || c.stripe_freq == f))
                        .map(|(_, b, s)| (b, *s))
                };
                let d = |a: Option<(&Vec<u8>, [u32; 2])>, b: Option<(&Vec<u8>, [u32; 2])>| {
                    a.zip(b)
                        .filter(|(a, b)| a.1 == b.1)
                        .and_then(|(a, b)| block_mean_diff(a.0, b.0, a.1))
                };
                let s3 = find(crate::ColorMethod::Stripe, Some(3.0));
                let s6 = find(crate::ColorMethod::Stripe, Some(6.0));
                let tri = find(crate::ColorMethod::TriangleIneq, None);
                let (d36, d3t) = (d(s3, s6), d(s3, tri));
                let detail = format!("{done} of {wanted} calculated, {priced} priced; Stripe 3 vs 6 {d36:?}, Stripe 3 vs Triangle {d3t:?}");
                checks.push(match (d36, d3t) {
                    (Some(a), Some(b)) if done == wanted && wanted > 0 && r.all_rendered() && a >= 4.0 && b >= 4.0 => pass("sheet-calculates-cells", detail),
                    _ => fail("sheet-calculates-cells", detail),
                });
                // The orbit's shape cells (F3), each fitted to its own values on the sheet's thread:
                // a picture, not nearly one color as at a fixed rate; saved to look at.
                let shapes: Vec<_> = calculated
                    .iter()
                    .filter(|(c, _, _)| c.method == crate::ColorMethod::OrbitShape)
                    .collect();
                for (c, px, size) in &shapes {
                    let kind = c.shape.map_or("none", |k| k.key());
                    uitest_save_rgba(
                        &ut.out_dir,
                        &format!("sheet-cell-orbit-shape-{kind}.png"),
                        *size,
                        px,
                    );
                }
                let spreads: Vec<(&str, f64)> = shapes
                    .iter()
                    .map(|(c, px, _)| (c.shape.map_or("none", |k| k.key()), luma_spread(px)))
                    .collect();
                // One a kind (Mean |z| the fifth, coloring plan §14).
                let kinds = fractadyne_core::coloring::ShapeKind::ALL.len();
                let detail = format!(
                    "{} of {kinds} calculated; luma spreads {spreads:?}",
                    shapes.len()
                );
                checks.push(
                    if shapes.len() == kinds && spreads.iter().all(|(_, s)| *s >= 20.0) {
                        pass("sheet-shape-cells-fitted", detail)
                    } else {
                        fail("sheet-shape-cells-fitted", detail)
                    },
                );
            }
            // The Triangle cell calculated on the export path against the live view now in
            // Triangle, as the sheet's recolor colors it (same rate, no range mapping), compared as
            // 8x8 block means (the two renderers sample a filament at different points). CONTROL:
            // the Stripe cell calculated then, against the same picture.
            Screen::MethodSheetCalculated => {
                let before = ut.results.iter().rev().find(|x| x.name == "method-sheet");
                let get = |m: crate::ColorMethod| {
                    before.and_then(|x| x.sheet_calculated.iter().find(|(c, _, _)| c.method == m && c.stripe_freq.is_none_or(|f| f == self.coloring.stripe_freq)))
                };
                let (tri, stripe) = (get(crate::ColorMethod::TriangleIneq), get(crate::ColorMethod::Stripe));
                let live = tri.and_then(|t| self.uitest_atlas_read(&[Some(crate::ColorMethod::TriangleIneq)], t.2)).and_then(|mut v| v.pop());
                let same = tri.zip(live.as_ref()).and_then(|(t, l)| block_mean_diff(&t.1, l, t.2));
                let control = stripe.zip(live.as_ref()).zip(tri).filter(|((s, _), t)| s.2 == t.2).and_then(|((s, l), t)| block_mean_diff(&s.1, l, t.2));
                let detail = format!("the calculated Triangle cell vs the view in Triangle: {same:?}; the calculated Stripe cell vs it: {control:?}");
                checks.push(match (same, control) {
                    (Some(a), Some(c)) if a <= UITEST_SAME_BLOCKS && c >= 2.0 * a.max(2.0) => pass("sheet-calculated-cell-is-the-method", detail),
                    _ => fail("sheet-calculated-cell-is-the-method", detail),
                });
            }
            Screen::MethodSheetDeepPriced => {
                let detail = format!("{priced} of {wanted} priced, {done} calculated, budget 0");
                checks.push(if wanted > 0 && priced == wanted && done == 0 { pass("sheet-prices-cells", detail) } else { fail("sheet-prices-cells", detail) });
                // Every cell where the last frame drew it, none over another: a widget placed
                // inside a cell (its Render button) once moved the row's cursor back.
                let plan = crate::ui::method_sheet::sheet_plan(self.fractal.caps(), self.sheet_frame());
                let rects: Vec<_> = plan.iter().flat_map(|(_, cs)| cs.iter()).map(|(c, _)| (*c, self.method_sheet.preview.row_rect(*c))).collect();
                let missing = rects.iter().filter(|(_, r)| r.is_none()).count();
                let mut overlaps = Vec::new();
                for (i, (a, ra)) in rects.iter().enumerate() {
                    for (b, rb) in &rects[i + 1..] {
                        if let (Some(ra), Some(rb)) = (ra, rb) {
                            // ⚠Not `intersect(..).area() > 0`: two rects apart on both axes
                            // "intersect" in a rect of negative width AND height, whose area is
                            // positive (the first version of this check flagged every diagonal pair).
                            let i = ra.intersect(*rb);
                            if i.width() > 1.0 && i.height() > 1.0 {
                                overlaps.push(format!("{a:?} at {ra:?} over {b:?} at {rb:?}"));
                            }
                        }
                    }
                }
                let detail = format!("{} cells, {missing} not drawn, overlapping: {overlaps:?}", rects.len());
                checks.push(if missing == 0 && overlaps.is_empty() { pass("sheet-cells-apart", detail) } else { fail("sheet-cells-apart", detail) });
            }
            // Held (`uitest_sheet_hold`): the cell must be under way, as the screenshot shows it.
            Screen::MethodSheetDeepAsked => {
                let going = r.asked_in_flight(UITEST_ASKED_CELL);
                let detail = format!("the asked cell under way: {going}; {done} calculated");
                checks.push(if going && done == 0 { pass("sheet-asked-cell-starts", detail) } else { fail("sheet-asked-cell-starts", detail) });
            }
            // Held too: a cell past the budget under way, started by the pointer resting on the sheet
            // (no Render pressed). Its control is `sheet-prices-cells`: the pointer elsewhere, none.
            // The sheet stays open from the step before (each step closes it and this one opens it in
            // the same frame), so the asked cell is there, calculated: one, and no other yet.
            Screen::MethodSheetDeepRest => {
                let going = r.rest_in_flight();
                let detail = format!("a cell past the budget under way, started by the pointer resting on the sheet: {going}; {done} calculated (the asked step's), {priced} of {wanted} priced, budget 0");
                checks.push(if going && done <= 1 && wanted > 0 {
                    pass("sheet-rest-starts-cell", detail)
                } else {
                    fail("sheet-rest-starts-cell", detail)
                });
            }
            _ => {
                // That cell, no other; and it is a picture of this view (ANTI-VACUITY: against the
                // view's own coloring, Stripe, it must differ, and it must not be flat).
                let mine = r.rgba(UITEST_ASKED_CELL);
                let own = mine.and_then(|(_, s)| self.uitest_atlas_read(&[None], *s)).and_then(|mut v| v.pop());
                let vs_view = mine.zip(own.as_ref()).and_then(|((b, s), o)| block_mean_diff(b, o, *s));
                let spread = mine.map(|(b, _)| luma_spread(b));
                let detail = format!("{done} calculated; the asked cell vs the view in Stripe {vs_view:?}, its luma spread {spread:?}");
                let ok = done == 1 && vs_view.is_some_and(|d| d >= 4.0) && spread.is_some_and(|s| s >= 4.0);
                checks.push(if ok { pass("sheet-asked-cell", detail) } else { fail("sheet-asked-cell", detail) });
            }
        }
    }

    /// Put the app into the state a step wants to capture.
    fn uitest_apply(&mut self, ctx: &egui::Context, step: &Step) {
        // ⚠A POPUP IS NOT A WINDOW: `uitest_close_all` shuts the app's windows, but egui keeps a
        // combo box's popup open on its own, and the fractal-dropdown step's stayed open over every
        // step after it — the five live bands included. Its chrome is what let the 1e30 band's
        // black, iteration-capped frame grade "not blank" (stddev 20.6 from the menu, 0.0 without
        // it; the same flat frame graded WARN in every bundle where the popup had closed, back to
        // 2026-09-08). Close it here, so each screenshot shows one thing.
        ctx.memory_mut(|m| m.close_popup());
        // ...nor is a menu the `menu-*` steps opened (stage A3): the bar keeps it open on its own.
        if let Some(id) = self.menu_bar_id {
            if egui::menu::BarState::load(ctx, id).is_some() {
                egui::menu::BarState::default().store(ctx, id);
            }
        }
        self.uitest_close_all();
        match &step.kind {
            StepKind::Screen(s) => self.uitest_open_screen(ctx, *s),
            StepKind::Live(v) => self.uitest_set_live(ctx, v.decades),
            StepKind::Window(win) => {
                // Home view (so the status bar shows a normal center readout), then resize. winit
                // applies the new inner size over the next frame or two — hence the longer settle.
                self.uitest_open_screen(ctx, Screen::Home);
                // ⭐**The minimap is ON for the resize steps, because the two faults meet there.**
                // The status bar wraps to a second line only when the window is narrow, and the
                // minimap is anchored above it — so a minimap sitting on top of the readouts is
                // invisible at any width these steps used to run at, and invisible to the minimap
                // step, which runs wide. Neither step could see it alone (user-reported,
                // 2026-09-07).
                self.dialogs.minimap = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(win.w, win.h)));
                match win.action {
                    WindowAction::Resize => {}
                    WindowAction::MaximizeRestore => {
                        // Maximize and come back. The settle that follows re-lays out the window,
                        // and every per-step check (layout, status bar, not-blank) then applies to
                        // the RESTORED frame — which is what checklist step 13 asks about.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(win.w, win.h)));
                    }
                    WindowAction::RapidResize => {
                        // ~50 size changes with no settle between them. The failure this hunts is
                        // a crash or a wedged frame under churn, so the sizes only have to be
                        // varied and legal; the frame that gets checked is the one after it all.
                        for i in 0..50u32 {
                            let w = win.w - (i % 17) as f32 * 20.0;
                            let h = win.h - (i % 11) as f32 * 15.0;
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(win.w, win.h)));
                    }
                    WindowAction::TogglePanel => {
                        // OPEN it here; the settle loop measures the layout it produces and only
                        // then hides it. Measuring at this instant would read the PREVIOUS step's
                        // layout — and every window step opens the home screen, which closes the
                        // panel, so the widths were simply absent (measured: "no before/after
                        // canvas width recorded").
                        self.harness.uitest_panel_w = None;
                        self.harness.uitest_central_w = None;
                        self.dialogs.right_panel_open = true;
                    }
                }
            }
        }
    }

    /// Close every dialog/overlay so each screenshot shows one screen only.
    fn uitest_close_all(&mut self) {
        // No step inherits the palette-adjust step's gray palette...
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        // ...or the palette-oklab step's blend (C7)...
        self.coloring.palette_oklab = false;
        // ...or the palette-scale steps' curve, wrap and steps (C2)...
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        self.coloring.wrap = fractadyne_core::coloring::Wrap::Repeat;
        self.coloring.steps = 0;
        // ...or Equalize colors (the `equalize` step sets its own, C6)...
        self.coloring.equalize = 0.0;
        // ...or a Julia link (each `julia-linked*` step sets its own)...
        self.coloring.julia_linked = false;
        // ...or the edge shading (each `edge-shade*` step sets its own, C3)...
        self.effects.edge = false;
        self.effects.edge_inside = false;
        // ...or the equipotential lines (each `equipotentials*` step sets its own, C10)...
        self.effects.grid = false;
        // ...or an angle coloring or the rays (each `angle-*` step sets its own, D1)...
        self.coloring.angle_phase = 0.0;
        self.coloring.binary_decomposition = false;
        self.coloring.rays = false;
        // ...or the relief's slope from the distance (each `relief-*` step sets its own, C5)...
        self.effects.light_steep = false;
        // ...or masses (each `mass-marker-*` and `mass-motion-*` step sets its own), their motion
        // playing, or their distortion grid (`mass-grid`).
        self.masses = None;
        self.pointer.element_drag = None;
        self.play_masses(false);
        self.mass_play.grid = false;
        self.blinken.size = crate::blinken::Size::Off;
        self.blinken.pinned_help = None;
        self.dialogs.help_open = false;
        self.dialogs.welcome_open = false;
        self.dialogs.second_device_prompt = None;
        self.dialogs.iteration_quarantine = None;
        self.dialogs.bookmarks_open = false;
        self.palette_browser.close();
        self.palette_browser.filter.clear();
        self.dialogs.bench_open = false;
        self.dialogs.bench_dialog_open = false;
        self.dialogs.reset_confirm_open = false;
        self.dialogs.pending_txt = None;
        self.dialogs.orbit_cache_open = false;
        self.dialogs.orbit_cache_confirm = false;
        self.dialogs.script_export_open = false;
        self.dialogs.notice = None;
        self.dialogs.speed_notice = None;
        self.dialogs.export_notice = false;
        self.gallery.open = false;
        self.goto.open = false;
        self.share.open = false;
        self.report.open = false;
        self.export.open = false;
        // ...and its format (the export-jpg and export-gif steps choose theirs).
        self.export.format = crate::ExportFormat::Png;
        self.tour_render.open = false;
        self.zoom_video.open = false;
        self.farm_client.open = false;
        self.farm_controller.open = false;
        self.farm_client.uitest_live = false;
        self.farm_client.uitest_sessions.clear();
        self.farm_controller.uitest_live = false;
        // The Settings window, and its screen's seeded second card below: the walk applies no
        // setting (`drive_worker_setting`), so only the window's state goes back.
        self.dialogs.settings_open = false;
        // The no-derivative screen's Effects section and the coloring it set, ONCE as the walk
        // leaves it: a later step pair carries its coloring from one step to the next.
        self.dialogs.uitest_effects_scroll = false;
        self.dialogs.uitest_masses_scroll = false;
        self.dialogs.uitest_inside_trap_scroll = false;
        self.dialogs.uitest_navigate_scroll = false;
        self.dialogs.uitest_angle_scroll = false;
        self.dialogs.uitest_normalize_scroll = false;
        if self.dialogs.uitest_effects_open == Some(true) {
            self.dialogs.uitest_effects_open = Some(false);
            self.coloring.color_method = crate::ColorMethod::Smooth;
            self.effects.light = false;
            self.effects.de = false;
            self.set_fractal(crate::FractalKind::Mandelbrot);
        }
        self.render_cfg.worker_gpu.clear();
        self.worker_state = crate::gpu_worker::WorkerState::Off;
        self.worker_cards = None;
        // …and any listing still on its way: a real one-card answer arriving during a later seeded
        // screen replaced its two cards (the Export screen photographed no "Use all graphics cards").
        self.worker_cards_rx = None;
        self.update_prompt_open = false;
        self.language.window_open = false;
        // The editor's own close, not just its flag: the flag alone left its Cancel baseline
        // behind for the next screen that opens it.
        self.close_gradient_editor();
        // ⚠**Three windows this list had missed**, found by narrowing the gradient editor in P3′:
        // the Diagnostics window opened at step 14 was still standing behind every screenshot from
        // 15 onward, and simply happened to be covered. "Each screenshot shows one screen only" is
        // the contract this function exists to keep, and nothing was checking it — a stowaway
        // window is invisible in review precisely when the window in front is wide enough.
        self.diagnostics.open = false;
        self.misi.open = false;
        self.dialogs.uitest_method_tooltip = None;
        self.dialogs.uitest_autopilot_tooltip = false;
        self.method_sheet.open = false;
        // The Custom coloring window, and its hook: each `color-hook-*` step sets its own.
        self.color_hook_dialog.open = false;
        // The trap's Text… window (`trap-shape-text` opens it).
        self.trap_text_dialog.open = false;
        self.coloring.hook.turn_off();
        self.harness.uitest_sheet_budget = None;
        self.harness.uitest_sheet_hold = false;
        self.coloring.interior = None;
        self.coloring.interior_palette = None;
        self.coloring.interior_color = fractadyne_state::default_interior_color();
        self.dialogs.minimap = false;
        // The Snapshot choice is a window too (found standing behind the snapshot-screen step).
        self.dialogs.snapshot_choice_open = false;
        self.dialogs.backend_notice = None;
        // The Reference cache screen turns the (task-invocation-disabled) orbit cache on against a
        // scratch store; no later step may render from it, so it goes back off with the window.
        crate::refcache_persist::set_enabled(false);
        // The Formula screen SHOWS a custom formula; the steps after it assert Mandelbrot's render
        // modes, which a custom formula (direct only) would fail. Leave it with the window.
        self.formula_dialog.open = false;
        self.formula_dialog.tab = Default::default();
        self.formula_dialog.completion = Default::default();
        self.formula_dialog.specimen = false;
        self.formula_dialog.textbook = false;
        self.formula_dialog.editor = Default::default();
        self.formula_library = Default::default();
        // So does a power family (the dropdown screen shows Burning Ship 4): the live steps render
        // Mandelbrot's deep point and read a flat frame as a failure (measured: both df32 bands).
        // …and so does a Life universe (the life-draw screen).
        if self.fractal == crate::FractalKind::Custom
            || self.fractal.power_family().is_some()
            || self.fractal == crate::FractalKind::Life
            || self.fractal == crate::FractalKind::LSystem
        {
            // A collection formula may have been shown as a Julia set, at its own view.
            self.julia_mode = false;
            self.set_fractal(crate::FractalKind::Mandelbrot);
        }
        self.life.tool = crate::life_view::LifeTool::Pan;
        self.harness.uitest_pointer.clear();
        self.anim.show_orbits = false;
        // The command palette's steps: their keys, the palette, and the dual view the
        // `palette-unavailable` step showed it over.
        self.harness.uitest_keys.clear();
        if self.cmd_palette.open && self.dual {
            self.set_show_mode(crate::ShowMode::Set);
        }
        self.cmd_palette.open = false;
        self.cmd_palette.query.clear();
        // ...the reveal, and what the stage A2 steps changed: the sections as they were (applied
        // again on the panel's next drawing) and the switch `palette-flip` turned.
        self.cmd_palette.reveal = None;
        if let Some(sections) = self.harness.uitest_sections.take() {
            self.panel_sections.open = sections;
            self.panel_sections.applied = false;
        }
        if let Some(v) = self.harness.uitest_finish_sound.take() {
            self.render_cfg.finish_sound = v;
        }
        // ...and the animations `animation-speeds` ran (stage B5), after the Effects restore above.
        if let Some(h) = self.harness.uitest_animations.take() {
            (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset) = h.palette;
            (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed) =
                h.light;
            (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed) = h.glow;
            if let Some(o) = h.orbit {
                (self.anim.show_orbits, self.anim.orbit_anim) = o;
            }
            if let Some(t) = h.trap {
                (
                    self.coloring.color_method,
                    self.coloring.trap_type,
                    self.coloring.trap_place,
                    self.coloring.trap_phase_anim,
                    self.anim.trap_phase_speed,
                ) = t;
            }
        }
        // ...and Pause all (the `animating-*` steps, stage B10): no later step starts held.
        self.anim.held = crate::animating::Held::default();
        self.harness.uitest_held_clocks = None;
        // ...and Turn off extras (the `extras-*` steps, stage B11): the switches and the method as
        // they were before, and no undo left over for a later step.
        if let Some(x) = self.harness.uitest_extras.take() {
            self.set_extras(x.restore);
            self.coloring.color_method = x.method;
        }
        self.extras_undo = None;
        // ...and the menu item the `menu-*` steps aimed at (stage A3).
        self.harness.uitest_menu_target = None;
        self.perf.layout.menu_item = None;
        // ...and the masses' selection and the click-to-zoom tool (the `masses-*` steps, stage B8).
        self.masses_selected = None;
        if let Some(on) = self.harness.uitest_click_zoom.take() {
            self.click_zoom = on;
        }
    }

    /// The extras' switches by name, read field by field (stage B11's walk steps): not through
    /// `extras`, which is under test. The masses' only with masses, Life's only in a Life view, as
    /// Turn off extras has them.
    fn uitest_extras_switches(&self) -> crate::harness::modes::Named {
        let (c, e, a) = (&self.coloring, &self.effects, &self.anim);
        let b = |on: bool| on.to_string();
        let mut v = vec![
            ("band texture", format!("{:?}", c.band_texture)),
            ("layer", format!("{:?}", c.stat_layer)),
            ("bump", format!("{:?}", c.stat_bump)),
            ("gloss", format!("{:?}", c.stat_gloss)),
            ("binary decomposition", b(c.binary_decomposition)),
            ("relief lighting", b(e.light)),
            ("distance glow", b(e.de)),
            ("edge shading", b(e.edge)),
            ("equipotential lines", b(e.grid)),
            ("rays", b(c.rays)),
            ("palette animation", format!("{:?}", a.palette_anim)),
            ("rotate light", b(e.light_anim)),
            ("animate glow", b(e.de_anim)),
            ("trap phase", b(c.trap_phase_anim)),
            ("orbit dot", b(a.orbit_anim)),
            ("orbit overlay", b(a.show_orbits)),
        ];
        if self.masses.is_some() {
            v.push(("masses playing", b(self.mass_play.playing)));
            v.push(("distortion grid", b(self.mass_play.grid)));
            v.push(("trails", b(self.mass_play.trails)));
        }
        if self.fractal == crate::FractalKind::Life {
            v.push(("Life playing", b(self.life.playing)));
        }
        v
    }

    /// Everything Turn off extras must leave as it is, by name (stage B11's walk steps): the fractal,
    /// the view, the method, the palette, the inside, iterations, every extra's tuned values and
    /// speeds, the masses and the instruments. `moving`: animations run during the step, so the light's
    /// angle and the palette's offset they move are left out.
    fn uitest_extras_kept(&self, moving: bool) -> crate::harness::modes::Named {
        let (c, e, a) = (&self.coloring, &self.effects, &self.anim);
        let mut v = vec![
            ("fractal", format!("{:?} {}", self.fractal, self.dual)),
            // The view as set, its scale and center: the zoom the status bar reads moves with the
            // canvas's height (a Life view's top bar is two rows at 1280 px).
            (
                "view",
                format!(
                    "{:?} {} {}",
                    self.viewport.units_per_pixel,
                    fractadyne_core::to_f64(&self.viewport.center_x),
                    fractadyne_core::to_f64(&self.viewport.center_y)
                ),
            ),
            ("method", format!("{:?} {:?}", c.color_method, c.trap_type)),
            ("palette", format!("{} {} {} {}", c.palette_idx, c.use_custom_palette, c.use_duotone, c.use_binary)),
            ("inside", format!("{:?} {:?}", c.interior, c.interior_palette)),
            ("iterations", format!("{}", self.render_cfg.max_iter)),
            ("cycle", format!("{}", c.cycle)),
            (
                "relief",
                format!(
                    "{} {} {} {} {} {:?}",
                    e.light_height, e.light_steep, e.light_steep_px, e.light_highlight, e.light_shininess, e.light_highlight_color
                ),
            ),
            ("glow", format!("{} {}", e.de_strength, e.de_width)),
            ("edge", format!("{} {} {:?} {:?} {}", e.edge_width, e.edge_strength, e.edge_curve, e.edge_color, e.edge_inside)),
            ("lines", format!("{} {} {} {:?}", e.grid_spacing, e.grid_width, e.grid_strength, e.grid_color)),
            ("band texture", format!("{} {}", c.band_texture_amount, c.band_texture_near)),
            ("layer", format!("{:?} {} {}", c.stat_layer_blend, c.stat_layer_contrast, c.stat_layer_opacity)),
            ("bump", format!("{}", c.stat_bump_height)),
            ("gloss", format!("{}", c.stat_gloss_amount)),
            ("binary decomposition", format!("{}", c.binary_strength)),
            (
                "speeds",
                format!(
                    "{} {} {} {} {}",
                    a.palette_anim_speed, a.light_spin_speed, a.glow_flow_speed, a.trap_phase_speed, a.orbit_anim_speed
                ),
            ),
            (
                "masses",
                format!(
                    "{:?} {} {}",
                    self.masses.as_ref().map(|m| m.list().len()),
                    self.mass_play.speed,
                    self.mass_play.grid_strength
                ),
            ),
            ("instruments", format!("{} {} {}", self.dialogs.minimap, self.perf.enabled, self.render_cfg.show_timestamp)),
        ];
        if !moving {
            v.push(("light angle", format!("{}", e.light_angle)));
            v.push(("offset", format!("{}", c.offset)));
        }
        v
    }

    /// A stage B11 step's set-up: the home view with every extra off, switched off here field by
    /// field; then the step's own on; then the presses, from the command palette as a user makes
    /// them, one key batch a frame.
    fn uitest_extras_setup(&mut self, s: Screen) {
        use crate::harness::modes::{HeldAnimations, UitestExtras};
        use fractadyne_core::coloring::BandTexture;
        let restore = self.extras();
        let method = self.coloring.color_method;
        self.extras_undo = None;
        self.anim.held = crate::animating::Held::default();
        if matches!(s, Screen::ExtrasAnimations) {
            self.harness.uitest_animations.get_or_insert(HeldAnimations {
                palette: (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset),
                light: (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed),
                glow: (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed),
                orbit: Some((self.anim.show_orbits, self.anim.orbit_anim)),
                trap: Some((
                    self.coloring.color_method,
                    self.coloring.trap_type,
                    self.coloring.trap_place,
                    self.coloring.trap_phase_anim,
                    self.anim.trap_phase_speed,
                )),
            });
        }
        self.set_show_mode(crate::ShowMode::Set);
        if matches!(s, Screen::ExtrasLife) {
            self.life_open_library("Gosper glider gun");
        } else {
            // The whole set, at one scale whatever the canvas's height when the step starts: Home
            // sizes the view to the canvas then, and after a Life view (its top bar two rows at
            // 1280 px) the steps' pictures came out 3% apart in scale.
            self.set_fractal(crate::FractalKind::Mandelbrot);
            self.viewport.reset_to(-0.5, 0.0);
            self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0 / 180.0);
            self.center_expr = None;
            self.pointer.zoom_vel = 0.0;
            self.invalidate_refs();
            self.coloring.color_method = crate::ColorMethod::Smooth;
        }
        // Every extra off, by hand.
        let c = &mut self.coloring;
        (c.band_texture, c.stat_layer, c.stat_bump, c.stat_gloss) =
            (BandTexture::None, BandTexture::None, BandTexture::None, BandTexture::None);
        (c.binary_decomposition, c.rays, c.trap_phase_anim) = (false, false, false);
        let e = &mut self.effects;
        (e.light, e.de, e.edge, e.grid, e.light_anim, e.de_anim) = (false, false, false, false, false, false);
        // The glow's bands where every step finds them: `extras-off` flows them a moment, and
        // `extras-back-on`'s glow came back 7.4 levels from `extras-on`'s, its rings moved on.
        e.de_phase = 0.0;
        self.anim.palette_anim = crate::PaletteAnim::Off;
        (self.anim.show_orbits, self.anim.orbit_anim) = (false, false);
        // The step's own.
        let layers_and_effects = |app: &mut Self| {
            let c = &mut app.coloring;
            (c.band_texture, c.stat_layer, c.stat_bump, c.stat_gloss) =
                (BandTexture::Stripe, BandTexture::Triangle, BandTexture::Stripe, BandTexture::Triangle);
            (c.binary_decomposition, c.rays) = (true, true);
            let e = &mut app.effects;
            (e.light, e.de, e.edge, e.grid) = (true, true, true, true);
        };
        let mut view_dropped = None;
        match s {
            Screen::ExtrasOn | Screen::ExtrasBackOn => layers_and_effects(self),
            Screen::ExtrasPalette => {
                // Turned off as the menu item does it; the palette then shows what a click now does.
                layers_and_effects(self);
                self.press_extras();
            }
            Screen::ExtrasOff => {
                // And what changes no picture once off: an overlay, the glow's flow, the orbit's dot,
                // and a trap phase's switch with no trap drawn.
                layers_and_effects(self);
                self.effects.de_anim = true;
                (self.anim.show_orbits, self.anim.orbit_anim) = (true, true);
                self.coloring.trap_phase_anim = true;
            }
            Screen::ExtrasAnimations => {
                // The figure eight playing with its grid and trails, as `animating-masses` has it,
                // and the five of `animating-pause`, the palette's as Ping-pong (it must come back as
                // that, not as Forward).
                use fractadyne_core::masses::motion::{Motion, Preset};
                let eight = Preset::Eight.setup();
                let motion = Motion { t: MASS_MOTION_T, ..*eight.motion() };
                self.masses = Some(eight.with_motion(motion));
                self.mass_play.speed = crate::mass_motion::SPEED_DEFAULT;
                self.play_masses(true);
                (self.mass_play.grid, self.mass_play.trails) = (true, true);
                self.invalidate_refs();
                (self.anim.palette_anim, self.anim.palette_anim_speed) = (crate::PaletteAnim::PingPong, 0.15);
                (self.effects.light, self.effects.light_anim, self.anim.light_spin_speed) = (true, true, 0.15);
                (self.effects.de, self.effects.de_anim, self.anim.glow_flow_speed) = (true, true, 0.15);
                (self.anim.show_orbits, self.anim.orbit_anim) = (true, true);
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.trap_type = crate::TrapType::Sine;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                (self.coloring.trap_phase_anim, self.anim.trap_phase_speed) = (true, 0.15);
            }
            Screen::ExtrasLife => self.life.playing = true,
            Screen::ExtrasDropped => {
                // Turn off extras, then the view as it is opened again: the undo must go at once,
                // whatever the frame after makes of the switches. Then the relief light and the glow
                // on again for the step's presses.
                (self.effects.light, self.effects.de) = (true, true);
                self.press_extras();
                let had = self.extras_undo.is_some();
                let meta = self.view_metadata();
                self.load_view_metadata(&meta);
                view_dropped = Some(had && self.extras_undo.is_none());
                self.extras_undo = None;
                (self.effects.light, self.effects.de) = (true, true);
            }
            _ => {}
        }
        self.dialogs.right_panel_open = true;
        let moving = matches!(s, Screen::ExtrasAnimations | Screen::ExtrasLife);
        self.harness.uitest_extras = Some(UitestExtras {
            set: self.uitest_extras_switches(),
            kept: self.uitest_extras_kept(moving),
            seen_off: None,
            on_again: false,
            view_dropped,
            restore,
            method,
        });
        // The presses: the palette opened, the words typed, Enter (Ctrl+Enter flips a switch and
        // keeps the palette open: Ctrl+P closes it).
        let key = |k: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let q = &mut self.harness.uitest_keys;
        let press = |q: &mut std::collections::VecDeque<Vec<egui::Event>>, typed: &str, flip: bool| {
            q.push_back(vec![key(egui::Key::P, egui::Modifiers::COMMAND)]);
            q.extend(std::iter::repeat_with(Vec::new).take(2));
            q.push_back(vec![egui::Event::Text(typed.into())]);
            q.push_back(Vec::new());
            let enter = if flip { egui::Modifiers::COMMAND } else { egui::Modifiers::NONE };
            q.push_back(vec![key(egui::Key::Enter, enter)]);
            q.push_back(Vec::new());
            if flip {
                q.push_back(vec![key(egui::Key::P, egui::Modifiers::COMMAND)]);
                q.push_back(Vec::new());
            }
        };
        let wait = |q: &mut std::collections::VecDeque<Vec<egui::Event>>, n: usize| q.extend(std::iter::repeat_with(Vec::new).take(n));
        match s {
            Screen::ExtrasPlain | Screen::ExtrasOn => return,
            Screen::ExtrasPalette => {
                // Open, "extras" typed, left open for the screenshot.
                q.push_back(vec![key(egui::Key::P, egui::Modifiers::COMMAND)]);
                q.extend(std::iter::repeat_with(Vec::new).take(2));
                q.push_back(vec![egui::Event::Text("extras".into())]);
                q.push_back(Vec::new());
            }
            Screen::ExtrasOff => {
                wait(q, 15);
                press(q, "turn off extras", false);
            }
            Screen::ExtrasDropped => {
                // Edge shading on by hand and off again: every switch is as Turn off extras left
                // it once more, and the undo must still be gone (the menu's own check alone would
                // offer it again). The last press then has nothing to do.
                wait(q, 15);
                press(q, "turn off extras", false);
                wait(q, 10);
                press(q, "edge shading", true);
                wait(q, 10);
                press(q, "edge shading", true);
                wait(q, 10);
                press(q, "turn off extras", false);
            }
            _ => {
                // Short waits: with the masses playing under every animation a frame can take
                // 50 ms (the animation steps' three seconds start after the last key).
                wait(q, 5);
                press(q, "turn off extras", false);
                wait(q, 10);
                press(q, "extras back", false);
            }
        }
        q.push_back(Vec::new());
    }

    /// Once a frame in the walk, before the frame runs (stage B11's steps): the switches and the
    /// animations on at the first frame after Turn off extras kept its undo, and whether a switch was
    /// on again after that.
    pub(crate) fn uitest_note_extras(&mut self) {
        let Some(x) = self.harness.uitest_extras.as_ref() else {
            return;
        };
        let first = x.seen_off.is_none() && self.extras_undo.is_some();
        let again = x.seen_off.is_some() && !x.on_again;
        if !first && !again {
            return;
        }
        let now = self.uitest_extras_switches();
        let on = self.animations_on();
        let any_on = now.iter().any(|(_, v)| !extras_off_text(v));
        let x = self.harness.uitest_extras.as_mut().unwrap();
        if first {
            x.seen_off = Some((now, on));
        } else if any_on {
            x.on_again = true;
        }
    }

    /// Stage B11's checks (design/command-palette.md §4.11): every switch off and every other value
    /// kept; the pictures those give against the two kept by `extras-plain` and `extras-on`; what
    /// Turn extras back on gives back; and what drops the undo.
    fn uitest_extras_checks(&self, s: Screen, ut: &UiTest, image: &egui::ColorImage, checks: &mut Vec<Check>) {
        let verdict = |ok: bool| if ok { Verdict::Pass } else { Verdict::Fail };
        let Some(x) = self.harness.uitest_extras.as_ref() else {
            checks.push(Check { name: "extras-step-set-up".into(), verdict: Verdict::Fail, detail: "no record of the step".into() });
            return;
        };
        let now = self.uitest_extras_switches();
        let on_list = |v: &crate::harness::modes::Named| -> Vec<&'static str> {
            v.iter().filter(|(_, t)| !extras_off_text(t)).map(|(n, _)| *n).collect()
        };
        let changed = |a: &crate::harness::modes::Named, b: &crate::harness::modes::Named| -> Vec<String> {
            a.iter().zip(b).filter(|(p, q)| p != q).map(|((n, p), (_, q))| format!("{n}: {p} -> {q}")).collect()
        };
        let set_on = on_list(&x.set);
        // The picture against one an earlier step kept: mean |luma difference| over 12-pixel blocks.
        let against = |tag: &str| -> Option<f64> {
            let (size, canvas) = ut.results.iter().rev().find_map(|r| r.extras_canvas.as_ref().filter(|c| c.0 == tag).map(|c| (c.1, &c.2)))?;
            let [_, _, cw, ch] = self.uitest_view_rect_px();
            if size != [cw, ch] {
                return None;
            }
            self.uitest_canvas_diff(image, canvas)
        };
        let kept = changed(&x.kept, &self.uitest_extras_kept(matches!(s, Screen::ExtrasAnimations | Screen::ExtrasLife)));
        let kept_check = |checks: &mut Vec<Check>| {
            checks.push(Check {
                name: "turn-off-extras-keeps-everything-else".into(),
                verdict: verdict(kept.is_empty()),
                detail: format!("{} values compared (the view, method, palette, inside, iterations, every slider and speed, the masses, the instruments); changed: {kept:?}", x.kept.len()),
            });
        };
        match s {
            Screen::ExtrasPlain => {
                let on = on_list(&now);
                checks.push(Check {
                    name: "extras-plain-has-none-on".into(),
                    verdict: verdict(on.is_empty()),
                    detail: format!("on: {on:?}"),
                });
            }
            Screen::ExtrasOn => {
                let d = against("plain");
                checks.push(Check {
                    name: "extras-change-the-picture".into(),
                    verdict: verdict(d.is_some_and(|d| d >= EXTRAS_APART)),
                    detail: format!(
                        "{} on ({set_on:?}); the picture {} luma levels from extras-plain's (at least {EXTRAS_APART} for the later steps to tell them apart)",
                        set_on.len(),
                        d.map_or("-".into(), |d| format!("{d:.2}"))
                    ),
                });
            }
            Screen::ExtrasOff => {
                let on = on_list(&now);
                checks.push(Check {
                    name: "turn-off-extras-switches-off-every-extra".into(),
                    verdict: verdict(set_on.len() >= 14 && on.is_empty() && self.extras_undo.is_some()),
                    detail: format!(
                        "{} on before ({set_on:?}); on after: {on:?}; an undo kept: {}",
                        set_on.len(),
                        self.extras_undo.is_some()
                    ),
                });
                kept_check(checks);
                let d = against("plain");
                checks.push(Check {
                    name: "turn-off-extras-gives-the-plain-picture".into(),
                    verdict: verdict(d.is_some_and(|d| d <= EXTRAS_SAME)),
                    detail: format!(
                        "{} luma levels from extras-plain's picture (at most {EXTRAS_SAME})",
                        d.map_or("-".into(), |d| format!("{d:.2}"))
                    ),
                });
            }
            Screen::ExtrasBackOn | Screen::ExtrasAnimations | Screen::ExtrasLife => {
                let (off, anims) = x.seen_off.clone().unwrap_or_default();
                let off_on = on_list(&off);
                checks.push(Check {
                    name: "turn-off-extras-stops-every-one".into(),
                    verdict: verdict(x.seen_off.is_some() && off_on.is_empty() && anims.is_empty()),
                    detail: format!(
                        "{} on before ({set_on:?}); the frame after Turn off extras: {} ({off_on:?} on, animating {anims:?})",
                        set_on.len(),
                        if x.seen_off.is_some() { "seen" } else { "never came" }
                    ),
                });
                // ⭐Only after they were off: with no press at all the switches are "as before" too.
                let diff = changed(&x.set, &now);
                let left = self.harness.uitest_keys.len();
                checks.push(Check {
                    name: "turn-extras-back-on-restores-every-switch".into(),
                    verdict: verdict(
                        !set_on.is_empty() && x.seen_off.is_some() && left == 0 && diff.is_empty() && self.extras_undo.is_none(),
                    ),
                    detail: format!(
                        "turned off first: {}; key batches not yet fed: {left}; not as before: {diff:?}; the undo spent: {}",
                        x.seen_off.is_some(),
                        self.extras_undo.is_none()
                    ),
                });
                kept_check(checks);
                if matches!(s, Screen::ExtrasBackOn) {
                    let d = against("on");
                    checks.push(Check {
                        name: "turn-extras-back-on-gives-the-picture-back".into(),
                        verdict: verdict(d.is_some_and(|d| d <= EXTRAS_SAME)),
                        detail: format!(
                            "{} luma levels from extras-on's picture (at most {EXTRAS_SAME})",
                            d.map_or("-".into(), |d| format!("{d:.2}"))
                        ),
                    });
                }
            }
            Screen::ExtrasDropped => {
                checks.push(Check {
                    name: "opening-a-view-drops-the-undo".into(),
                    verdict: verdict(x.view_dropped == Some(true)),
                    detail: format!("an undo kept by Turn off extras, gone once the view was opened: {:?}", x.view_dropped),
                });
                // The relief light and the glow stay off: edge shading switched on and off again by
                // hand dropped the undo for good, and the last press found nothing to do.
                let on = on_list(&now);
                let item = self.extras_item();
                checks.push(Check {
                    name: "a-switch-changed-by-hand-drops-the-undo".into(),
                    verdict: verdict(
                        x.seen_off.is_some()
                            && x.on_again
                            && self.harness.uitest_keys.is_empty()
                            && on.is_empty()
                            && self.extras_undo.is_none()
                            && item == crate::extras::ExtrasItem::NothingOn,
                    ),
                    detail: format!(
                        "on before: {set_on:?}; off at the first press: {}; a switch on again after: {}; on at the end: {on:?}; \
                         an undo left: {}; the item: {item:?}",
                        x.seen_off.is_some(),
                        x.on_again,
                        self.extras_undo.is_some()
                    ),
                });
                kept_check(checks);
            }
            Screen::ExtrasPalette => {
                // The palette's first entry for "extras", as the open list ranks it now.
                use crate::ui::command_palette::rank;
                let entries = self.palette_entries();
                let first = rank(&entries, "extras", &self.cmd_palette.recent).first().map(|&i| &entries[i]);
                let want = tr!(menu_color_extras_back_on);
                let ok = self.cmd_palette.open
                    && self.cmd_palette.query == "extras"
                    && first.is_some_and(|e| e.id == "color.extras" && e.name == want && e.unavailable.is_none());
                checks.push(Check {
                    name: "the-palette-then-offers-turn-extras-back-on".into(),
                    verdict: verdict(ok),
                    detail: format!(
                        "open on {:?}: {}; first: {:?}, want {want:?}",
                        self.cmd_palette.query,
                        self.cmd_palette.open,
                        first.map(|e| (&e.id, &e.name, &e.unavailable))
                    ),
                });
            }
            _ => {}
        }
    }

    /// A stage B8 step's set-up: three masses and two mirrors on the home view (one mass for the
    /// marker click, where the mass drags start), the selection the step starts from, and its clicks.
    fn uitest_masses_pick_setup(&mut self, s: Screen) {
        use crate::life_view::PanelSpot::Head;
        use crate::ui::mass_pick::Pick;
        use crate::ui::masses_panel::new_mass;
        use crate::ui::optics_panel::new_element;
        use crate::UiPointer::{Gone, SpotMove, SpotPress, SpotRelease, ViewMove, ViewPress, ViewRelease};
        use fractadyne_core::masses::{Falloff, Mass, Masses};
        use fractadyne_core::optics::{Kind, Optics};
        self.set_show_mode(crate::ShowMode::Set);
        self.set_fractal(crate::FractalKind::Mandelbrot);
        (self.render_cfg.aa, self.render_cfg.auto_iter, self.render_cfg.max_iter) = (1, false, 2_000);
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.normalize_live = false;
        self.effects.light = false;
        self.dialogs.minimap = false;
        self.dialogs.right_panel_open = true;
        self.harness.uitest_click_zoom.get_or_insert(self.click_zoom);
        // The marker click with the click-to-zoom tool on: the click must select, not zoom.
        self.click_zoom = matches!(s, Screen::MassesPickMarker);
        self.viewport.set_center_mag(
            fractadyne_core::BigFloat::from_f64(-0.5, 64),
            fractadyne_core::BigFloat::from_f64(0.0, 64),
            1.0,
        );
        self.viewport.rotation = 0.0;
        let ((x0, y0), _) = MASS_DRAG;
        let list: Vec<Mass> = if matches!(s, Screen::MassesPickMarker) {
            let (x, y) = self
                .viewport
                .complex_at_pixel_f64(f64::from(x0) * self.viewport.width_px, f64::from(y0) * self.viewport.height_px);
            vec![Mass { x, y, ..Mass::NEW }]
        } else {
            let mut l = Vec::new();
            for _ in 0..3 {
                let m = new_mass(&l);
                l.push(m);
            }
            l
        };
        let mut elements = Vec::new();
        for k in [Kind::Line, Kind::Lens] {
            let e = new_element(k, &elements);
            elements.push(e);
        }
        self.masses = Some(Masses::new(list, Falloff::Plane, 0.0).with_optics(Optics::new(elements, 0.25)));
        self.invalidate_refs();
        self.pointer.settle_t = [-1.0e9, -1.0e9];
        self.masses_selected = match s {
            Screen::MassesPickHeader => Some(Pick::Mass(0)),
            Screen::MassesFoldHeader => Some(Pick::Element(0)),
            _ => None,
        };
        let mut q = std::collections::VecDeque::new();
        if matches!(s, Screen::MassesPickMarker) {
            // The section closed: the click must open it.
            self.harness.uitest_sections.get_or_insert_with(|| self.panel_sections.open.clone());
            let key = crate::ui::command_palette::Section::Masses.key().to_string();
            self.panel_sections.open.insert(key, false);
            self.panel_sections.applied = false;
            q.extend([ViewMove(x0, y0), ViewPress(x0, y0), ViewRelease(x0, y0), Gone]);
        } else {
            // Open and scrolled to; the header clicked once it has stayed put (a target the last frame
            // did not draw is skipped, and the scroll to it is animated).
            self.dialogs.uitest_masses_scroll = true;
            if !matches!(s, Screen::MassesFolded) {
                let head = Head(Pick::Element(0));
                q.extend(std::iter::repeat_n(Gone, 30));
                q.extend([SpotMove(head), SpotPress(head), SpotRelease(head), Gone]);
            }
        }
        self.harness.uitest_pointer = q;
    }

    /// Stage B8's checks: which rows the panel drew, against the selection the step should leave.
    fn uitest_masses_pick_checks(&self, s: Screen, ut: &UiTest, checks: &mut Vec<Check>) {
        use crate::ui::mass_pick::Pick;
        let verdict = |ok: bool| if ok { Verdict::Pass } else { Verdict::Fail };
        let l = &self.perf.layout;
        let heads = |r: &[Option<egui::Rect>]| r.iter().filter(|h| h.is_some()).count();
        let (masses, elements) = (heads(&l.mass_heads), heads(&l.element_heads));
        let left = self.harness.uitest_pointer.len();
        let (name, want) = match s {
            Screen::MassesFolded => ("masses-show-their-header-rows-alone", None),
            Screen::MassesPickMarker => ("a-click-on-a-marker-opens-its-mass", Some(Pick::Mass(0))),
            Screen::MassesPickHeader => ("a-click-on-a-header-opens-it-alone", Some(Pick::Element(0))),
            _ => ("a-click-on-the-open-header-folds-it", None),
        };
        // The marker click's step scrolls to its mass, its rows open: the mirrors' rows may be under
        // the panel's edge.
        let all_heads = match s {
            Screen::MassesPickMarker => masses == 1,
            _ => masses == 3 && elements == 2,
        };
        checks.push(Check {
            name: name.into(),
            verdict: verdict(left == 0 && all_heads && self.masses_selected == want && l.masses_rows == want),
            detail: format!(
                "selected {:?}, rows drawn for {:?}, want {want:?}; header rows on screen: {masses} masses, {elements} mirrors; \
                 pointer events not yet fed: {left}",
                self.masses_selected, l.masses_rows
            ),
        });
        if matches!(s, Screen::MassesPickMarker) {
            let vp = &self.viewport;
            let still = ut.turned_before.as_ref().is_some_and(|b| {
                b.center_x == vp.center_x && b.center_y == vp.center_y && b.units_per_pixel == vp.units_per_pixel
            });
            checks.push(Check {
                name: "a-click-on-a-marker-does-not-zoom".into(),
                verdict: verdict(still && self.click_zoom),
                detail: format!(
                    "click-to-zoom on: {}; the view where the step put it: {still} (zoom {:.3})",
                    self.click_zoom,
                    vp.log2_magnification()
                ),
            });
        }
    }

    /// Each animation's clock now (`--uitest`'s `animating-*` steps, stage B10).
    pub(crate) fn uitest_clocks(&self) -> crate::harness::modes::Clocks {
        crate::harness::modes::Clocks {
            palette: self.coloring.offset,
            light: self.effects.light_angle,
            glow: self.effects.de_phase,
            phase: self.coloring.trap_place.phase,
            dot: self.anim.orbit_phase,
            masses: self.masses.as_ref().map_or(-1.0, |m| m.motion().t),
            life: self.life.generation(),
        }
    }

    /// Once a frame in the walk, before the frame runs: while Pause all holds something, the clocks
    /// as they were held, first and last (stage B10). The first is taken on the third frame held: a
    /// Life step already on the GPU when P came may still land on the next one or two.
    pub(crate) fn uitest_note_held_clocks(&mut self) {
        if self.anim.held.is_empty() {
            return;
        }
        let now = self.uitest_clocks();
        let rec = &mut self.harness.uitest_held_clocks;
        *rec = Some(match *rec {
            Some((first, _, n)) => (if n < 3 { now } else { first }, now, n + 1),
            None => (now, now, 1),
        });
    }

    /// Stage B10's checks: held, each clock stays put and nothing asks for a frame; let go, each one
    /// runs on.
    fn uitest_animating_checks(&self, s: Screen, checks: &mut Vec<Check>) {
        use crate::animating::{Animation as A, Item};
        let want: &[A] = match s {
            Screen::AnimatingMasses => &[A::Masses],
            Screen::AnimatingLife => &[A::Life],
            _ => &[A::Palette, A::Light, A::Glow, A::TrapPhase, A::OrbitDot],
        };
        let on = self.animations_on();
        let now = self.uitest_clocks();
        let rec = self.harness.uitest_held_clocks;
        let all_on = want.iter().all(|a| on.contains(a));
        // Held for long enough to have moved, and not moved.
        let frozen = rec.is_some_and(|(first, last, n)| {
            n >= 10 && want.iter().all(|a| first.of(*a) == last.of(*a))
        });
        let item = self.anim.held.item(&on);
        let shown = self.perf.layout.animating_item.is_some();
        let (name, ok) = if matches!(s, Screen::AnimatingPause) {
            let still = rec.is_some_and(|(first, ..)| want.iter().all(|a| first.of(*a) == now.of(*a)));
            let held = want.iter().all(|a| self.animation_held(*a));
            (
                "pause-all-holds-every-animation-and-asks-for-no-frame",
                all_on && held && frozen && still && !self.on_a_clock() && item == Item::Paused && shown,
            )
        } else {
            let moved = rec.is_some_and(|(_, last, _)| want.iter().all(|a| now.of(*a) != last.of(*a)));
            (
                match s {
                    Screen::AnimatingMasses => "pause-all-holds-the-masses-and-resume-runs-them-on",
                    Screen::AnimatingLife => "pause-all-holds-a-life-universe-and-resume-runs-it-on",
                    _ => "resume-runs-every-held-animation-on",
                },
                all_on && self.anim.held.is_empty() && frozen && moved && item == Item::Animating && shown,
            )
        };
        checks.push(Check {
            name: name.into(),
            verdict: if ok { Verdict::Pass } else { Verdict::Fail },
            detail: format!(
                "on {on:?} (wanted {want:?}); held {:?}; item {item:?}, shown {shown}; on a clock {}; held clocks (first, last, frames) {rec:?}; now {now:?}",
                A::ALL.iter().filter(|a| self.animation_held(**a)).collect::<Vec<_>>(),
                self.on_a_clock()
            ),
        });
    }

    /// Scroll the Controls panel to its bottom. Nothing to scroll before its first frame, so a walk of
    /// these steps alone starts its first at the top; the deep base, and the full walk, do not.
    fn uitest_scroll_panel_down(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.perf.layout.panel_scroll {
            let mut state = egui::scroll_area::State::load(ctx, id).unwrap_or_default();
            state.offset.y = 1.0e4;
            state.store(ctx, id);
        }
    }

    /// A formula slider or value step's formula, with its slider's default value, and its view.
    fn uitest_show_slider_formula(&mut self, source: &str, deep: bool) {
        self.set_show_mode(crate::ShowMode::Set);
        self.dialogs.right_panel_open = true;
        self.formula_dialog.open = false;
        self.viewport.rotation = 0.0;
        // As the turned steps' base: the live frame and an export of it then differ only by how each
        // is drawn.
        (self.render_cfg.aa, self.render_cfg.auto_iter, self.render_cfg.max_iter) = (1, false, 2_000);
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = None;
        self.coloring.normalize_live = false;
        self.effects.light = false;
        self.dialogs.minimap = false;
        self.click_zoom = false;
        match crate::custom_formula::CustomFormula::compile(source, &[]) {
            Ok(c) => self.apply_custom_formula(c),
            Err(e) => self.pending_toast = Some(format!("formula-slider: {e}")),
        }
        if deep {
            let v = crate::harness::corpus_view::corpus_view(crate::harness::corpus_view::SEAHORSE_4E12);
            self.render_cfg.max_iter = v.iters;
            self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
        } else {
            let at = |x: f64| fractadyne_core::BigFloat::from_f64(x, 64);
            self.viewport.set_center_mag(at(-0.5), at(0.0), 1.0);
        }
        self.invalidate_refs();
        self.pointer.settle_t = [-1.0e9, -1.0e9];
    }

    fn uitest_open_screen(&mut self, ctx: &egui::Context, s: Screen) {
        match s {
            Screen::Home => {
                // Reset to the full set — a fresh, recognizable home. Without this, a step after a
                // deep live dive would inherit that (often black) camera instead of the fractal.
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.dialogs.right_panel_open = false;
                self.dialogs.minimap = false;
            }
            Screen::RightPanel => self.dialogs.right_panel_open = true,
            Screen::Settings => {
                self.dialogs.settings_open = true;
                let other = "AMD Radeon RX 6800 XT".to_string();
                self.worker_cards = Some(vec![(1, self.gpu_name.clone()), (2, other.clone())]);
                self.worker_cards_rx = None;
                // The same-card choice (the one every one-card machine can take), as the setting shows it in use.
                self.render_cfg.worker_gpu = crate::gpu_worker::SAME_CARD.into();
                self.worker_state =
                    crate::gpu_worker::WorkerState::Running(tr!(app_worker_same_card, name = format!("{} · Vulkan", self.gpu_name)));
            }
            Screen::Minimap => self.dialogs.minimap = true,
            Screen::LivePanelStrip | Screen::LivePanel | Screen::LivePanelFull | Screen::LivePanelHelp | Screen::LivePanelLanguage => {
                self.uitest_set_live(ctx, 30.0);
                self.blinken.size = match s {
                    Screen::LivePanelStrip => crate::blinken::Size::Strip,
                    Screen::LivePanel | Screen::LivePanelHelp => crate::blinken::Size::Panel,
                    _ => crate::blinken::Size::Full,
                };
                if matches!(s, Screen::LivePanelHelp) {
                    // The longest card (1,478 characters in English, 1,838 in German): the one that
                    // could run off the screen in some language, which the text check would catch.
                    self.blinken.pinned_help = Some("tiles");
                }
            }
            Screen::Help => self.dialogs.help_open = true,
            // The command palette, driven by its keys (design/command-palette.md §6): Ctrl+P, a
            // frame for the field to take the focus, then what is typed, then Enter where the step
            // runs one. Empty batches keep the window counted as focused between them.
            Screen::PaletteOpen
            | Screen::PaletteFind
            | Screen::PaletteRun
            | Screen::PaletteUnavailable
            | Screen::PaletteLanguage
            | Screen::PaletteEnglish
            | Screen::PaletteReveal
            | Screen::PaletteRevealInstead
            | Screen::PaletteFlip
            | Screen::PaletteRevealAutozoom
            | Screen::PaletteRevealSettings
            | Screen::PaletteRevealExport
            | Screen::PaletteRevealOverlay
            | Screen::PaletteRevealSpeed => {
                let key = |k: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
                    key: k,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                };
                let typed = match s {
                    Screen::PaletteFind => "minibrot",
                    Screen::PaletteRun => "export im",
                    Screen::PaletteUnavailable => "auto-zoom",
                    Screen::PaletteLanguage => "galerie",
                    Screen::PaletteEnglish => "gallery",
                    Screen::PaletteReveal => "relief lighting",
                    Screen::PaletteRevealInstead => "trap shape",
                    Screen::PaletteFlip => "sound when",
                    Screen::PaletteRevealAutozoom => "dive limit",
                    Screen::PaletteRevealSettings => "series approx",
                    Screen::PaletteRevealExport => "glitch",
                    Screen::PaletteRevealOverlay => "opacity",
                    // Its switch's name and its own: three other rows say "Speed" too.
                    Screen::PaletteRevealSpeed => "glow speed",
                    _ => "",
                };
                if matches!(
                    s,
                    Screen::PaletteReveal
                        | Screen::PaletteRevealInstead
                        | Screen::PaletteRevealAutozoom
                        | Screen::PaletteRevealOverlay
                        | Screen::PaletteRevealSpeed
                ) {
                    // The sections as they are, put back once the step is done (`uitest_close_all`).
                    self.harness.uitest_sections = Some(self.panel_sections.open.clone());
                    self.dialogs.right_panel_open = true;
                }
                if let Screen::PaletteRevealAutozoom | Screen::PaletteRevealOverlay | Screen::PaletteRevealSpeed = s {
                    // The section the row now lives in closed, applied at the panel's next
                    // drawing, so the reveal has to open it.
                    use crate::ui::command_palette::Section;
                    let sec = match s {
                        Screen::PaletteRevealAutozoom => Section::Navigate,
                        Screen::PaletteRevealOverlay => Section::Overlays,
                        _ => Section::Effects,
                    };
                    self.panel_sections.open.insert(sec.key().to_string(), false);
                    self.panel_sections.applied = false;
                }
                if matches!(s, Screen::PaletteFlip) {
                    self.harness.uitest_finish_sound = Some(self.render_cfg.finish_sound);
                }
                if matches!(s, Screen::PaletteOpen) {
                    // Two recent entries, so the screen shows the list an empty field opens on.
                    self.cmd_palette.recent =
                        vec!["file.export".into(), "tools.find-minibrot".into()];
                }
                if matches!(s, Screen::PaletteUnavailable) {
                    // Auto-zoom steers one view: in the dual view it cannot run, and says why.
                    self.set_show_mode(crate::ShowMode::Both);
                }
                let q = &mut self.harness.uitest_keys;
                q.push_back(vec![key(egui::Key::P, egui::Modifiers::COMMAND)]);
                q.push_back(Vec::new());
                q.push_back(Vec::new());
                if !typed.is_empty() {
                    q.push_back(vec![egui::Event::Text(typed.into())]);
                    q.push_back(Vec::new());
                }
                if matches!(
                    s,
                    Screen::PaletteRun
                        | Screen::PaletteUnavailable
                        | Screen::PaletteReveal
                        | Screen::PaletteRevealInstead
                        | Screen::PaletteRevealAutozoom
                        | Screen::PaletteRevealSettings
                        | Screen::PaletteRevealExport
                        | Screen::PaletteRevealOverlay
                        | Screen::PaletteRevealSpeed
                ) {
                    q.push_back(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
                    q.push_back(Vec::new());
                }
                if matches!(s, Screen::PaletteFlip) {
                    q.push_back(vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)]);
                    q.push_back(Vec::new());
                }
                q.push_back(Vec::new());
            }
            // Three animations at once, each at its own speed (stage B5): the relief light turning at
            // 0.04 turns a second, the glow's bands flowing at 0.02 cycles, the palette at 0.01, each
            // from 0 so what each has run reads back whole. Effects open on their Speed rows.
            Screen::AnimationSpeeds => {
                self.harness.uitest_animations.get_or_insert(crate::harness::modes::HeldAnimations {
                    palette: (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset),
                    light: (
                        self.effects.light,
                        self.effects.light_anim,
                        self.effects.light_angle,
                        self.anim.light_spin_speed,
                    ),
                    glow: (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed),
                    orbit: None,
                    trap: None,
                });
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_effects_open = Some(true);
                self.dialogs.uitest_effects_scroll = true;
                (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset) =
                    (crate::PaletteAnim::Forward, 0.01, 0.0);
                (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed) =
                    (true, true, 0.0, 0.04);
                (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed) =
                    (true, true, 0.0, 0.02);
            }
            // Pause all (stage B10, design/command-palette.md §4.10): animations running a moment, P,
            // held for the rest of the step (`animating-pause`), or for 30 frames and then P again
            // (the others). One key batch a frame, as the palette steps feed theirs.
            Screen::AnimatingPause | Screen::AnimatingResume | Screen::AnimatingMasses | Screen::AnimatingLife => {
                self.harness.uitest_held_clocks = None;
                self.anim.held = crate::animating::Held::default();
                match s {
                    Screen::AnimatingMasses => {
                        // The figure eight playing on the home view, as `mass-motion-play` has it.
                        use fractadyne_core::masses::motion::{Motion, Preset};
                        self.set_show_mode(crate::ShowMode::Set);
                        self.set_fractal(crate::FractalKind::Mandelbrot);
                        let eight = Preset::Eight.setup();
                        let motion = Motion { t: MASS_MOTION_T, ..*eight.motion() };
                        self.masses = Some(eight.with_motion(motion));
                        self.mass_play.speed = crate::mass_motion::SPEED_DEFAULT;
                        self.play_masses(true);
                        self.invalidate_refs();
                    }
                    Screen::AnimatingLife => {
                        self.life_open_library("Gosper glider gun");
                        self.life.playing = true;
                    }
                    _ => {
                        // Five at once, from 0: the palette, the light, the glow, the orbit's dot, and
                        // the sine wave trap's phase under the Orbit trap method.
                        self.harness.uitest_animations.get_or_insert(crate::harness::modes::HeldAnimations {
                            palette: (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset),
                            light: (
                                self.effects.light,
                                self.effects.light_anim,
                                self.effects.light_angle,
                                self.anim.light_spin_speed,
                            ),
                            glow: (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed),
                            orbit: Some((self.anim.show_orbits, self.anim.orbit_anim)),
                            trap: Some((
                                self.coloring.color_method,
                                self.coloring.trap_type,
                                self.coloring.trap_place,
                                self.coloring.trap_phase_anim,
                                self.anim.trap_phase_speed,
                            )),
                        });
                        (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset) =
                            (crate::PaletteAnim::Forward, 0.15, 0.0);
                        (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed) =
                            (true, true, 0.0, 0.15);
                        (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed) =
                            (true, true, 0.0, 0.15);
                        (self.anim.show_orbits, self.anim.orbit_anim, self.anim.orbit_phase) = (true, true, 0.0);
                        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                        self.coloring.trap_type = crate::TrapType::Sine;
                        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                        (self.coloring.trap_phase_anim, self.anim.trap_phase_speed) = (true, 0.15);
                    }
                }
                self.dialogs.right_panel_open = true;
                // The status bar's list open on the paused step, so its screenshot shows it.
                if matches!(s, Screen::AnimatingPause) {
                    ctx.memory_mut(|m| m.open_popup(egui::Id::new("fractadyne.animating")));
                }
                let p = || {
                    vec![egui::Event::Key {
                        key: egui::Key::P,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                };
                let q = &mut self.harness.uitest_keys;
                q.extend(std::iter::repeat_with(Vec::new).take(15));
                q.push_back(p());
                if !matches!(s, Screen::AnimatingPause) {
                    q.extend(std::iter::repeat_with(Vec::new).take(30));
                    q.push_back(p());
                }
                q.push_back(Vec::new());
            }
            // Turn off extras (stage B11, design/command-palette.md §4.11).
            Screen::ExtrasPlain
            | Screen::ExtrasOn
            | Screen::ExtrasOff
            | Screen::ExtrasBackOn
            | Screen::ExtrasAnimations
            | Screen::ExtrasLife
            | Screen::ExtrasDropped
            | Screen::ExtrasPalette => self.uitest_extras_setup(s),
            // A menu of the bar, opened by a click on its title once the bar has been drawn (stage
            // A3): the title's place is the last frame's, and an event aimed at one not drawn yet is
            // dropped.
            Screen::Menu(_) | Screen::MenuSwitch | Screen::MenuCommand => {
                use crate::life_view::PanelSpot::{MenuItem, MenuTitle};
                use crate::ui::command_palette::Cmd;
                use crate::UiPointer::{Gone, SpotMove, SpotPress, SpotRelease};
                self.uitest_open_screen(ctx, Screen::Home);
                let (title, item) = match s {
                    Screen::Menu(i) => (i, None),
                    Screen::MenuSwitch => (2, Some(Cmd::Minimap)),
                    _ => (6, Some(Cmd::Diagnostics)),
                };
                self.dialogs.minimap = false;
                self.harness.uitest_menu_target = item;
                self.perf.layout.menu_item = None;
                let mut q: std::collections::VecDeque<_> = std::iter::repeat_n(Gone, 10).collect();
                q.extend([SpotMove(MenuTitle(title)), SpotPress(MenuTitle(title)), SpotRelease(MenuTitle(title))]);
                if item.is_some() {
                    // Once the menu has drawn the item where the click goes.
                    q.extend(std::iter::repeat_n(Gone, 10));
                    q.extend([SpotMove(MenuItem), SpotPress(MenuItem), SpotRelease(MenuItem)]);
                }
                self.harness.uitest_pointer = q;
            }
            // A section the session kept closed: as at start-up, the panel's first drawing applies
            // it (design/command-palette.md §4.7). Navigate is open before the step.
            Screen::PanelSectionsKept => {
                self.harness.uitest_sections = Some(self.panel_sections.open.clone());
                self.dialogs.right_panel_open = true;
                self.panel_sections.open.insert(
                    crate::ui::command_palette::Section::Navigate
                        .key()
                        .to_string(),
                    false,
                );
                self.panel_sections.applied = false;
            }
            Screen::HelpExpressions => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::EXPRESSIONS_SECTION);
                self.dialogs.help_open = true;
            }
            Screen::HelpMasses => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::FRACTALS_SECTION);
                self.dialogs.help_scroll_to_end = true;
                self.dialogs.help_open = true;
            }
            Screen::HelpAcknowledgments => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::ACKNOWLEDGMENTS_SECTION);
                self.dialogs.help_scroll_to_end = true;
                self.dialogs.help_open = true;
            }
            Screen::Welcome => self.dialogs.welcome_open = true,
            Screen::SecondDevicePrompt => {
                self.dialogs.second_device_prompt = Some(tr!(app_worker_same_card, name = format!("{} · Vulkan", self.gpu_name)));
            }
            Screen::IterationQuarantine => {
                // The 2026-09-10 shape: auto-iterations from a base of 10,000,000 at a deep minibrot.
                // Through the one path a launch takes, then the walk's own setting put back.
                let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter);
                let _ = self.apply_session_outcome(crate::session_outcome::SessionOutcome {
                    end: crate::session_outcome::SessionEnd::DeviceLost,
                    at_log2mag: 269.0,
                    ask: crate::session_outcome::Ask { max_iter: 10_000_000, auto_iter: true },
                    admitted_budget: Some(400_000_000),
                    mode_rate: None,
                });
                (self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved;
            }
            Screen::Bookmarks => self.dialogs.bookmarks_open = true,
            Screen::BenchConfig => self.dialogs.bench_dialog_open = true,
            Screen::BenchResults => {
                // Synthetic fixture so the populated results layout (Copy/Save/Run-again) renders.
                self.bench.report = Some(
                    "Fractadyne benchmark (synthetic UI-test fixture)\n\
                     iterate  12.3 ms   color  1.1 ms   1920x1080 ss1\n\
                     (values are placeholder — this screen validates layout, not perf)"
                        .to_string(),
                );
                self.dialogs.bench_open = true;
            }
            Screen::Gallery => {
                // ⚠**Opening the window is not opening the gallery.** `scan_gallery` runs from the
                // menu item, the toolbar button and Refresh — every real way in — but not from
                // setting `open`, so this step screenshotted an empty pane reading "No Fractadyne
                // images in this folder" even on a machine with a folder full of them. It could
                // not have caught a regression in the entry list, the thumbnails, the sort or the
                // metadata filter: the only state it ever rendered was the empty one.
                self.gallery.open = true;
                self.scan_gallery();
            }
            Screen::Goto => {
                self.goto.open = true;
                // Show the POLAR entry mode — the newer, busier half of the dialog (mode toggle +
                // offset/radius/angle fields + unit selector); the plain x/y mode is trivial.
                self.goto.polar = true;
                self.goto.polar_x0 = "-0.5".into();
                self.goto.polar_r = "0.25".into();
                self.goto.polar_theta = "45".into();
            }
            Screen::GotoError => {
                self.goto.open = true;
                self.goto.polar = false;
                self.goto.x = "\u{2212}0.5 + 0,25\u{d7}cos(pi/4)".into(); // − and , and ×
                self.goto.y = "0.25i".into();
                self.goto.zoom = "abc".into();
                self.apply_goto(); // fails, and leaves its verdict in the dialog
            }
            Screen::SnapshotChoice => self.dialogs.snapshot_choice_open = true,
            Screen::BackendNotice => {
                let dir = std::path::Path::new("C:\\Users\\you\\Downloads\\fractadyne-accelerated");
                self.dialogs.backend_notice = Some(fractadyne_core::mpfr_missing_message(Some(dir)));
                self.dialogs.backend_notice_suppress = false;
            }
            Screen::SnapshotScreen => {
                let dir = std::env::temp_dir().join("fractadyne-uitest-snapshots");
                let _ = std::fs::create_dir_all(&dir);
                self.export.last_dir = Some(dir);
                self.quick_screenshot();
            }
            Screen::MisiurewiczExplorer => self.open_misiurewicz_explorer(),
            Screen::MisiurewiczJump => {
                self.open_misiurewicz_explorer();
                self.misi.uitest_jump = true;
            }
            // ⚠⚠**Through `open_share`, not by flipping the flag.** Setting `share.open`
            // directly opened the window with an EMPTY text box, so every walk since this step
            // existed has photographed the chrome around a control carrying no data — the one
            // failure a screenshot gate is least able to notice, because the window IS there.
            Screen::Share => self.open_share(),
            Screen::Report => self.report.open = true,
            // Opened only — the walk must NOT start a test. A self-test child inside the UI walk
            // would contend for the same GPU the walk is rendering with, and turn a UI check into
            // a flaky performance test.
            Screen::Diagnostics => self.diagnostics.open = true,
            Screen::Export | Screen::ExportJpg | Screen::ExportAvif | Screen::ExportGif => {
                self.export.open = true;
                self.export.format = match s {
                    Screen::ExportJpg => crate::ExportFormat::Jpeg,
                    Screen::ExportAvif => crate::ExportFormat::Avif,
                    Screen::ExportGif => crate::ExportFormat::Gif,
                    _ => crate::ExportFormat::Png,
                };
                // A two-card machine, so the walk photographs "Use all graphics cards".
                self.worker_cards = Some(vec![(1, self.gpu_name.clone()), (2, "AMD Radeon RX 6800 XT".into())]);
                self.worker_cards_rx = None;
            }
            Screen::ScriptExport => self.dialogs.script_export_open = true,
            // ⚠⚠Seeded: opening the flag alone photographed an EMPTY screen and passed — the
            // dialog read its tour from the player, and the walk plays none (found 2026-10-04).
            Screen::TourRender => self.uitest_seed_tour_render(),
            Screen::ZoomVideo => self.uitest_seed_zoom_video(),
            Screen::ZoomVideoRefused => self.uitest_seed_zoom_video_refused(),
            Screen::ZoomVideoAbout => self.uitest_seed_zoom_video_about(),
            Screen::ZoomVideoStats => self.uitest_seed_zoom_video_stats(),
            Screen::ZoomVideoPeriod => self.uitest_seed_zoom_video_period(),
            Screen::ZoomVideoAngle => self.uitest_seed_zoom_video_angle(),
            Screen::FarmClient => self.uitest_seed_farm_client(),
            Screen::FarmClientGpus => self.uitest_seed_farm_client_gpus(),
            Screen::FarmClientFind => self.uitest_seed_farm_client_find(),
            Screen::FarmController => self.uitest_seed_farm_controller(),
            Screen::FarmControllerZoom => self.uitest_seed_farm_controller_zoom(false),
            Screen::FarmControllerZoomAssembling => self.uitest_seed_farm_controller_zoom(true),
            Screen::ResetConfirm => self.dialogs.reset_confirm_open = true,
            Screen::TxtChoice => self.dialogs.pending_txt = Some(txt_seed(true)),
            Screen::TxtUnreadable => self.dialogs.pending_txt = Some(txt_seed(false)),
            Screen::Languages => self.language.window_open = true,
            Screen::OrbitCache => {
                // The walk runs as a task invocation, so the cache is OFF and empty. Point it at
                // a scratch directory holding one real (shallow) orbit for the duration, so the
                // window photographs the populated layout. `uitest_close_all` restores nothing
                // here on purpose: the walk's config dir is a throwaway, and the store is put
                // back when the process ends.
                let scratch = std::env::temp_dir().join("fractadyne-uitest-orbits");
                let _ = std::fs::remove_dir_all(&scratch);
                crate::refcache_persist::set_dir_override(Some(scratch));
                crate::refcache_persist::set_enabled(true);
                let mut vp = fractadyne_core::Viewport::new(256.0, 256.0);
                vp.set_center_log2mag(
                    fractadyne_core::parse_bf("-0.7436438870371587047521915061147707").unwrap(),
                    fractadyne_core::parse_bf("0.131825904205311970493132056385139").unwrap(),
                    100.0,
                );
                if let Some(inp) = self.export_reference_inputs_for(
                    &vp,
                    false,
                    crate::render::IterBudget { max_iter: 20_000, auto_iter: false },
                ) {
                    crate::render::selfcheck::seed_orbit_cache_for_uitest(inp);
                }
                self.dialogs.orbit_cache_open = true;
            }
            Screen::Notice => {
                self.dialogs.notice = Some((
                    "UI-test notice".to_string(),
                    "This is the generic titled-message dialog, shown by the UI walk.".to_string(),
                ));
            }
            Screen::SpeedNotice => {
                self.dialogs.speed_notice = Some(crate::render::speed_probe::SpeedNotice::Checking);
            }
            Screen::ExportNotice => {
                self.dialogs.export_notice = true;
            }
            // Dual view, first formula. `set_fractal` resets the view to that formula's own
            // default center, which is the state a user is in after picking from the dropdown.
            Screen::DualFormulaA => {
                // The REPORTER'S SETTINGS, not the defaults. This matters: the settle grid arms
                // far more eagerly under an EXPLICIT iteration count ("an explicit count arms
                // whenever the view is settled, converged or not"), and a completed grid is the
                // precondition for a pane that holds instead of redrawing. Auto-iter — the
                // harness default — waits for budget convergence and so may never be sitting in
                // the state the report describes.
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 30_000;
                self.render_cfg.aa = 2;
                self.coloring.normalize_live = true;
                self.coloring.transfer = fractadyne_core::coloring::Transfer::Log;
                self.set_fractal(crate::FractalKind::BurningShip);
                self.set_show_mode(crate::ShowMode::Both);
                // Regression probe (field report 2026-09-01): a bookmark added IN DUAL VIEW must
                // still capture a real thumbnail. The dual path used to return before writing
                // `central_rect_px`, so a dual-since-launch session cropped every thumbnail to a
                // 1x1 chrome pixel. The capture rides this step's ordinary frames; the verdict
                // (file exists, decodes, is not degenerate) and the cleanup happen at finish.
                self.add_bookmark("uitest-thumb-probe");
            }
            // ...and now switch the formula WITHOUT touching the canvas. Nothing else changes:
            // still dual, still settled. This is the reported gesture exactly.
            Screen::DualFormulaB => self.set_fractal(crate::FractalKind::Celtic),
            // Both panes at home at `dual-formula-a`'s iterations and anti-aliasing: the second has
            // passes to run. (`uitest_frame` closes it, on the frame after one ran.)
            Screen::DualCloseMidPass => {
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 30_000;
                self.render_cfg.aa = 2;
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            Screen::DualReopen => {
                self.set_show_mode(crate::ShowMode::Both);
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            // A detailed single view, reached the ordinary way, and left to settle completely —
            // a COMPLETED tile grid is the precondition for the bug.
            Screen::MinimapBase => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Buffalo);
                // ⚠⚠A TILED SETTLE IS THE PRECONDITION, and forcing it took two attempts.
                // The default budget rendered the frame in one cheap dispatch — `tiling=false,
                // geo=None` under FRACTADYNE_TRACE=tile — so no grid existed to go stale and the
                // check passed at meanD 0.0 while proving nothing. Raising the budget under
                // AUTO-iter did not help either: the live cap held the dispatch at gpu_iter=3173,
                // and an auto-budgeted view only arms a grid once its budget has CONVERGED.
                // An EXPLICIT count arms whenever the view is settled, which is the state the
                // report was in. `tiled` below asserts it actually happened.
                // ⚠What arms the grid is the EXPLICIT count, not a large one: `!auto_iter` arms
                // whenever the view is settled. The reporter's 400,000 made the settle so long it
                // could not finish inside the step's cap, so the capture raced it and the check
                // read 2.8, 3.1, 6.6 and 14.6 across runs of one build. 50,000 still tiles (the
                // `tiled` assertion proves it) and settles with room to spare.
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 50_000;
                self.render_cfg.aa = 2;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.139_634_789_365_238, 64),
                    fractadyne_core::BigFloat::from_f64(0.450_279_899_250_188, 64),
                    24.0,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the minimap's drag does, and nothing else: move the center, cancel the
            // glide. No settle_t, no invalidate — that omission IS the bug under test.
            Screen::MinimapPan => {
                // THE REAL ACTION, not a copy of it: `minimap_pan` is what a drag on the overview
                // map calls. Re-implementing the gesture here would have tested the harness.
                let (cw, _) = self.viewport.complex_span();
                // ⚠The SAME clock `settle_t` is compared against — `ctx.input().time`, seconds
                // since start. A frame counter would read as an interaction that never ends.
                let now = ctx.input(|i| i.time);
                self.minimap_pan(cw * 0.35, 0.0, now);
            }
            // Same viewport, but now say the view was touched, which forces an honest full
            // re-render. Whatever this draws is what the step before it SHOULD have drawn.
            Screen::MinimapPanVerify => {
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            // The maintainer's settings, but Stripe where the maintainer had Decomposition (orbit
            // statistics: no chunked walk; Decomposition walks since coloring plan B8, and then the
            // settle needs no grid and the step tests nothing), AUTO
            // iterations; 8× AA where the maintainer had 4×. ⚠Auto, as the maintainer's were: an explicit count bounds every
            // dispatch by its own ceiling (`EXPLICIT_STEPS_CEIL`), the held texture's too, and a
            // build with the defect passed under it. ⚠Seahorse valley at the period-2 cusp, not the
            // maintainer's spot: there the auto count settled near 3,300, the budget reached the
            // dispatch ceiling (7.48e10 on the RTX 3080) in the full walk, the 16-sample settle fit
            // one dispatch, the grid stepped aside, and the check had nothing to test. Here the
            // cusp's slow pixels take the count to ~8,100, and at 64 samples a pixel the settle
            // (~1.9e11) stays past the ceiling whatever the budget learned (at 16 it was ~4.6e10).
            // A drag frame takes one sample, so the AA costs the drag nothing. The check asserts the
            // grid at the press.
            // ⚠The grid must STILL be in force at the drag: the held texture's budget is unbounded
            // only while the settled frame exceeds the budget. At 2× AA the budget grew to cover
            // the whole frame, the grid stepped aside, and a build with the defect passed. The
            // maintainer's 4× keeps the settle (16 samples a pixel) far past the explicit ceiling;
            // a drag frame takes one sample, so even the defect's unbounded drag passes stay small.
            // ⚠IN THE DUAL VIEW, as the maintainer's was: a single view's first drag frame is not yet
            // a reprojection (its `interacting` is the frame before's), so it renders, and its
            // finite admission replaces the grid's unbounded `frozen_budget` before any drag frame
            // reads it; the dual view's drag reprojects from its first frame (`nav_and_draw`).
            Screen::PanDragBase => {
                self.set_show_mode(crate::ShowMode::Both);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.auto_iter = true;
                self.render_cfg.max_iter = 20_000;
                self.render_cfg.aa = 8;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                // `palette-aa` left its map fixed (the default is live).
                self.coloring.normalize_live = true;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.75, 64),
                    fractadyne_core::BigFloat::from_f64(0.02, 64),
                    30.0,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // A drag across the set's pane (the dual view's left) through egui's input, one event a
            // frame: down, 30 moves left and down (the maintainer's dx -52, dy 138 a frame, scaled),
            // up.
            Screen::PanDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                let at = |k: usize| (0.25 - 0.004 * k as f32, 0.35 + 0.01 * k as f32);
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(0.25, 0.35));
                q.push_back(ViewPress(0.25, 0.35));
                for k in 1..=30 {
                    let (x, y) = at(k);
                    q.push_back(ViewMove(x, y));
                }
                let (x, y) = at(30);
                q.push_back(ViewRelease(x, y));
                self.harness.uitest_pointer = q;
            }
            Screen::TrapTailFit => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.dialogs.right_panel_open = true;
                self.viewport.rotation = 0.0;
                self.render_cfg.aa = 1;
                let v = crate::harness::corpus_view::corpus_view(crate::harness::corpus_view::DIVE_1E77);
                (self.render_cfg.auto_iter, self.render_cfg.max_iter) = (false, v.iters);
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                (self.coloring.trap_tail, self.coloring.trap_tail_len) = (true, 256);
                self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                self.ask_trap_fit();
            }
            // From the bottom of the panel, as someone left it there: the formula's sliders, at its
            // top, must come into view with the formula. (The full walk's earlier steps leave the panel
            // scrolled, and all four steps failed in it with nothing on screen to drag, 2026-11-30.)
            Screen::FormulaSliderBase | Screen::FormulaSliderDeepBase => {
                let deep = matches!(s, Screen::FormulaSliderDeepBase);
                self.uitest_scroll_panel_down(ctx);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
            }
            Screen::FormulaValue => {
                self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false);
                self.render_cfg.max_iter = 20_000;
            }
            Screen::FormulaSliderEditor => {
                self.open_formula_dialog();
                self.formula_dialog.textbook = false;
                self.formula_dialog.source = UITEST_SLIDER_EDITOR.into();
                self.formula_dialog.params[0] = ("0.2".into(), "0".into());
                self.formula_dialog.params[1] = ("1".into(), "0".into());
            }
            Screen::FormulaValueSections => self.uitest_show_slider_formula(UITEST_VALUE_SECTIONS, false),
            // The tour's first picture; `uitest_frame` starts the tour once it is up.
            Screen::TourValuesHome => self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false),
            Screen::TourValuesDeep => self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true),
            // The same for a long drag, with the sliders in view (see `FormulaSliderBase`).
            Screen::FormulaSliderLong | Screen::FormulaSliderDeepLong => {
                let deep = matches!(s, Screen::FormulaSliderDeepLong);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
            }
            Screen::FormulaSliderDeepInside => self.uitest_show_slider_formula(UITEST_SLIDER_INSIDE, true),
            Screen::FormulaSliderDeepSlow | Screen::FormulaSliderDeepHeld => {
                self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true)
            }
            Screen::FormulaSliderDeepDual => {
                self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true);
                self.set_show_mode(crate::ShowMode::Both);
            }
            Screen::FormulaSliderDeepFe => {
                self.uitest_show_slider_formula(UITEST_SLIDER_FE, true);
                let v = crate::harness::corpus_view::corpus_view(crate::harness::corpus_view::DEEP_9E43);
                self.render_cfg.max_iter = v.iters;
                self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
                self.invalidate_refs();
            }
            Screen::FormulaSliceFlat | Screen::FormulaSliceParam | Screen::FormulaSliceStart => {
                use fractadyne_core::ir::slice::Axis;
                self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false);
                let axis = if matches!(s, Screen::FormulaSliceStart) { Axis::Start } else { Axis::Param(0) };
                let mut slice = crate::formula_slice::Slice::flat(axis, self.center_anchor());
                if !matches!(s, Screen::FormulaSliceFlat) {
                    slice.slope = UITEST_SLICE_SLOPE;
                }
                let params = self.custom.as_ref().map(|c| c.params.clone()).unwrap_or_default();
                self.set_formula_slice(Some(slice), &params, ctx);
            }
            // Down on the track where its value is, 20 small moves, one long one to where it is let go.
            // ⚠The base's formula and view again: every step begins on Mandelbrot
            // (`uitest_close_all`), and a drag without them drew that instead.
            Screen::FormulaSlider | Screen::FormulaSliderDeep => {
                use crate::UiPointer::{FormulaTrackMove, FormulaTrackPress, FormulaTrackRelease};
                // (Not from the panel's bottom: the same formula again doesn't scroll it, by design.)
                let deep = matches!(s, Screen::FormulaSliderDeep);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
                let (from, to) = UITEST_SLIDER_DRAG;
                let mut q: std::collections::VecDeque<_> = [FormulaTrackMove(from), FormulaTrackPress(from)].into_iter().collect();
                q.extend((1..=20).map(|k| FormulaTrackMove(from - 0.01 * k as f32)));
                q.extend([FormulaTrackMove(to), FormulaTrackRelease(to)]);
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
                self.harness.uitest_pointer = q;
            }
            Screen::TurnedLiveBase | Screen::TurnedLive => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                // One sample a pixel, a fixed count, Smooth on the fixed map, no light: the live
                // frame and an export of it then differ only by how each is drawn.
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.743_643_887_037_158_7, 64),
                    fractadyne_core::BigFloat::from_f64(0.131_825_904_205_311_9, 64),
                    300.0,
                );
                self.viewport.rotation = if matches!(s, Screen::TurnedLive) { TURNED_DEG } else { 0.0 };
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            Screen::TurnedDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                let ((x0, y0), (x1, y1)) = TURNED_DRAG;
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(x0, y0));
                q.push_back(ViewPress(x0, y0));
                for k in 1..=15 {
                    let f = k as f32 / 15.0;
                    q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                }
                q.push_back(ViewRelease(x1, y1));
                self.harness.uitest_pointer = q;
            }
            Screen::TurnedClick => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                self.click_zoom = true;
                self.click_zoom_snap = false;
                self.render_cfg.snap_zoom = false;
                self.render_cfg.click_zoom_factor = TURNED_CLICK_FACTOR;
                let (x, y) = TURNED_CLICK;
                self.harness.uitest_pointer = [ViewMove(x, y), ViewPress(x, y), ViewRelease(x, y)].into_iter().collect();
            }
            Screen::TurnedDial | Screen::TurnedDialReset => {
                use crate::UiPointer::{ViewDialMove as M, ViewDialPress as P, ViewDialRelease as R};
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_navigate_scroll = true;
                self.dialogs.minimap = false;
                let mut q = Vec::new();
                if matches!(s, Screen::TurnedDial) {
                    self.viewport.rotation = 0.0;
                    q.extend([M(0.02, 0.5); 6]);
                    q.extend([P(0.02, 0.5), R(0.02, 0.5)]);
                } else {
                    q.extend([M(0.9, 0.5); 6]);
                    q.extend([P(0.9, 0.5), R(0.9, 0.5), P(0.9, 0.5), R(0.9, 0.5)]);
                }
                self.harness.uitest_pointer = q.into_iter().collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            Screen::TurnedCtrlDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                self.harness.uitest_modifiers = egui::Modifiers::COMMAND;
                let ((x0, y0), (x1, y1)) = TURNED_CTRL_DRAG;
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(x0, y0));
                q.push_back(ViewPress(x0, y0));
                for k in 1..=20 {
                    let f = k as f32 / 20.0;
                    q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                }
                q.push_back(ViewRelease(x1, y1));
                self.harness.uitest_pointer = q;
            }
            // One mass where the drag starts, on a plain view of the set: the home view, or 1e9x at
            // the turned steps' point, unturned but for its own step; the base without the drag.
            Screen::MassMarkerBase
            | Screen::MassMarkerDrag
            | Screen::MassMarkerDragTurned
            | Screen::MassMarkerDragDeep => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                let deep = matches!(s, Screen::MassMarkerDragDeep);
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                let (cx, cy, mag) = if deep {
                    (
                        -0.743_643_887_037_158_7,
                        0.131_825_904_205_311_9,
                        MASS_DRAG_DEEP_MAG,
                    )
                } else {
                    (-0.5, 0.0, 1.0)
                };
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(cx, 64),
                    fractadyne_core::BigFloat::from_f64(cy, 64),
                    mag,
                );
                self.viewport.rotation = if matches!(s, Screen::MassMarkerDragTurned) {
                    MASS_TURN
                } else {
                    0.0
                };
                let ((x0, y0), (x1, y1)) = MASS_DRAG;
                let (mx, my) = self.viewport.complex_at_pixel_f64(
                    f64::from(x0) * self.viewport.width_px,
                    f64::from(y0) * self.viewport.height_px,
                );
                self.masses = Some(Masses::new(
                    vec![Mass {
                        x: mx,
                        y: my,
                        ..Mass::NEW
                    }],
                    Falloff::Plane,
                    0.0,
                ));
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if !matches!(s, Screen::MassMarkerBase) {
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            // The mirrors and lenses (design/optics.md step 6): one of each kind and a mass for the
            // panel, or one element where the drag starts, on the home view (1e9x for the deep step).
            Screen::ElementPanel
            | Screen::ElementDrag
            | Screen::ElementDragEnd
            | Screen::ElementDragShape
            | Screen::ElementDragDeep => {
                use crate::ui::optics_panel::new_element;
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                use fractadyne_core::optics::{Element, Kind, Optics, Side};
                let deep = matches!(s, Screen::ElementDragDeep);
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                let (cx, cy, mag) = if deep {
                    (
                        -0.743_643_887_037_158_7,
                        0.131_825_904_205_311_9,
                        MASS_DRAG_DEEP_MAG,
                    )
                } else {
                    (-0.5, 0.0, 1.0)
                };
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(cx, 64),
                    fractadyne_core::BigFloat::from_f64(cy, 64),
                    mag,
                );
                self.viewport.rotation = 0.0;
                let ((x0, y0), (x1, y1)) = MASS_DRAG;
                let list = element_drag_setup(s, &self.viewport);
                let list = if matches!(s, Screen::ElementPanel) {
                    let mut l = Vec::new();
                    for (k, side) in [
                        (Kind::Line, Side::Front),
                        (Kind::Arc, Side::Both),
                        (Kind::Parabola, Side::Back),
                        (Kind::Lens, Side::Both),
                    ] {
                        let e = new_element(k, &l);
                        l.push(Element { side, ..e });
                    }
                    l
                } else {
                    list
                };
                let masses = if matches!(s, Screen::ElementPanel) {
                    Masses::new(
                        [Mass {
                            x: 0.35,
                            y: 0.0,
                            ..Mass::NEW
                        }],
                        Falloff::Plane,
                        0.0,
                    )
                } else {
                    Masses::default()
                };
                self.masses = Some(masses.with_optics(Optics::new(list, 0.25)));
                // The panel's section open at the elements' rows, for the eye: the parabolic mirror's
                // open, the rest folded to their header rows (stage B8).
                self.dialogs.uitest_masses_scroll = matches!(s, Screen::ElementPanel);
                if matches!(s, Screen::ElementPanel) {
                    self.masses_selected = Some(crate::ui::mass_pick::Pick::Element(2));
                }
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if !matches!(s, Screen::ElementPanel) {
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            // One mass or mirror open at a time (stage B8).
            Screen::MassesFolded | Screen::MassesPickMarker | Screen::MassesPickHeader | Screen::MassesFoldHeader => {
                self.uitest_masses_pick_setup(s);
            }
            // The distortion grid round a pull, a push and a swirl standing, on the home view.
            Screen::MassGrid => {
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.5, 64),
                    fractadyne_core::BigFloat::from_f64(0.0, 64),
                    1.0,
                );
                self.viewport.rotation = 0.0;
                let mass = |x: f64, y: f64, pull: f64, swirl: f64| Mass {
                    x,
                    y,
                    pull,
                    swirl,
                    soft: 0.05,
                };
                self.masses = Some(Masses::new(
                    [
                        mass(-0.1, 0.55, 0.05, 0.0),
                        mass(-1.1, -0.3, -0.04, 0.0),
                        mass(0.2, -0.5, 0.0, 0.05),
                    ],
                    Falloff::Plane,
                    0.0,
                ));
                self.mass_play.grid = true;
                self.mass_play.grid_strength = 3.0;
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // A tour held on the figure eight, its markers on: with its grid, or on the turned dual view.
            Screen::MassTourMarkers | Screen::MassTourDual => {
                self.set_show_mode(crate::ShowMode::Set);
                self.render_cfg.aa = 1;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.masses = None;
                let rest = if matches!(s, Screen::MassTourDual) {
                    format!(
                        "rotate = {MASS_TURN:?}\ndual = true\njulia_re = -0.4\njulia_im = 0.55\n"
                    )
                } else {
                    "mass_grid = 3\n".to_string()
                };
                let text = format!(
                    "format_version = 9\nname = \"Marked masses\"\n\
                     [[keyframe]]\nt = 0\nre = \"-0.5\"\nim = \"0\"\nzoom = 1\nmax_iter = 2000\n\
                     masses_preset = \"eight\"\nmasses_time = {MASS_MOTION_T:?}\nmass_markers = true\n{rest}hold = 600\n"
                );
                match crate::scripting::parse_tour_text(&text) {
                    Ok(pb) => self.begin_playback(pb),
                    Err(e) => self.pending_toast = Some(format!("mass-tour-markers: {e}")),
                }
            }
            // A tour held on a Siegel disk's orbits under a pull, as dots.
            Screen::MassTourOrbits => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.masses = None;
                let ((cr, ci), (a, b), (c, d)) = (MASS_ORBITS_C, MASS_ORBITS_FROM, MASS_ORBITS_TO);
                let ((n, steps), [x, y, pull]) = (MASS_ORBITS, MASS_ORBITS_MASS);
                let text = format!(
                    "format_version = 10\nname = \"Bent orbits\"\n\
                     [[keyframe]]\nt = 0\nre = \"-0.36\"\nim = \"-0.33\"\nzoom = 2.9\nmax_iter = 2000\n\
                     julia = true\njulia_re = {cr:?}\njulia_im = {ci:?}\nmasses = [[{x:?}, {y:?}, {pull:?}]]\n\
                     orbits = true\norbit_re = {a:?}\norbit_im = {b:?}\norbit_to = [{c:?}, {d:?}]\n\
                     orbit_count = {n}\norbit_steps = {steps}\norbit_style = \"dots\"\nhold = 600\n"
                );
                match crate::scripting::parse_tour_text(&text) {
                    Ok(pb) => self.begin_playback(pb),
                    Err(e) => self.pending_toast = Some(format!("mass-tour-orbits: {e}")),
                }
            }
            // The window's own orbit overlay, the pointer on a point whose orbit a mass bends.
            Screen::MassOrbitCursor | Screen::ElementOrbitCursor => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.julia_mode = false;
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.1, 64),
                    fractadyne_core::BigFloat::from_f64(0.25, 64),
                    1.6,
                );
                self.viewport.rotation = 0.0;
                self.masses = Some(if matches!(s, Screen::ElementOrbitCursor) {
                    element_cursor_masses()
                } else {
                    puller(MASS_CURSOR_MASS)
                });
                (self.anim.show_orbits, self.anim.orbit_normalize, self.anim.orbit_anim) = (true, false, false);
                let (x, y) = self.viewport.pixel_of_f64(MASS_CURSOR_AT);
                let at = ((x / self.viewport.width_px) as f32, (y / self.viewport.height_px) as f32);
                self.harness.uitest_pointer = [crate::UiPointer::ViewMove(at.0, at.1)].into_iter().collect();
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // The masses in orbit (design/masses.md §18): the figure eight on the home view, at a time,
            // trails on; playing from it; or at time 5 with mass 1's marker dragged.
            Screen::MassMotionEight
            | Screen::MassMotionPlay
            | Screen::MassMotionDrag
            | Screen::MassTrailComet => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::motion::{Motion, Preset};
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.5, 64),
                    fractadyne_core::BigFloat::from_f64(0.0, 64),
                    1.0,
                );
                self.viewport.rotation = 0.0;
                let t = if matches!(s, Screen::MassMotionDrag) {
                    MASS_MOTION_DRAG_T
                } else {
                    MASS_MOTION_T
                };
                let eight = Preset::Eight.setup();
                let motion = Motion {
                    t,
                    ..*eight.motion()
                };
                self.masses = Some(eight.with_motion(motion));
                self.mass_play.speed = crate::mass_motion::SPEED_DEFAULT;
                self.mass_play.trails = true;
                // The comet in Ice, fading; the other steps the window's plain line.
                self.mass_play.trail_look = if matches!(s, Screen::MassTrailComet) {
                    crate::mass_motion::TrailLook {
                        colors: crate::mass_motion::TrailColors::Preset(
                            fractadyne_color::preset_by_spec("ice").unwrap_or(0),
                        ),
                        fade: MASS_TRAIL_FADE,
                        width: MASS_TRAIL_WIDTH,
                        comet: true,
                    }
                } else {
                    crate::mass_motion::TrailLook::default()
                };
                // The comet's check reads the picture on both sides of each trail, so the step sets the
                // coloring it was measured on: the session's default map, in Ember. In a full walk the
                // julia-linked steps leave a cycle of 1.0 (a whole palette in 16 iterations), and the
                // trails then cross bands too busy to read: 8 points of the 30 the check needs, 0 straight
                // after those steps, 33 with the step alone (2026-12-16).
                if matches!(s, Screen::MassTrailComet) {
                    let d = fractadyne_state::ColoringSpec::default();
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx =
                        fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    self.coloring.cycle = d.cycle;
                    self.coloring.iter_div = d.iter_div;
                    self.coloring.offset = d.offset;
                    self.coloring.normalize_fit = d.normalize_fit;
                    self.coloring.palette_aa = d.palette_aa;
                    self.anim.palette_anim = crate::PaletteAnim::Off;
                }
                self.play_masses(matches!(s, Screen::MassMotionPlay));
                // The panel's Masses section open at its Motion rows, for the eye.
                self.dialogs.uitest_masses_scroll = matches!(s, Screen::MassMotionEight);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if matches!(s, Screen::MassMotionDrag) {
                    let ((x0, y0), (x1, y1)) = mass_motion_drag(&self.viewport);
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            Screen::MisiDiveA => {
                self.set_show_mode(crate::ShowMode::Set);
                self.dialogs.minimap = false;
                self.render_cfg.auto_iter = true;
                self.viewport.rotation = 0.0;
                self.viewport.set_center_mag(fractadyne_core::BigFloat::from_f64(0.004, 64), fractadyne_core::BigFloat::from_f64(1.003, 64), 64.0);
                self.invalidate_refs();
                self.autopilot.target = crate::autopilot::AutopilotTarget::Misiurewicz;
                if !self.autopilot.active {
                    self.toggle_autopilot(ctx);
                }
            }
            // The dive goes on.
            Screen::MisiDiveB => {}
            Screen::TurnedKeys => {
                use crate::UiPointer::Key;
                self.viewport.rotation = 0.0;
                let (none, shift) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
                self.harness.uitest_pointer =
                    [Key(egui::Key::OpenBracket, none), Key(egui::Key::OpenBracket, none), Key(egui::Key::CloseBracket, shift)].into_iter().collect();
            }
            Screen::TurnedMinimap => {
                self.click_zoom = false;
                self.dialogs.minimap = true;
                // Shallow enough that the minimap draws the view's frame (a turned quad), not the
                // deep view's crosshair.
                self.viewport.set_center_mag(fractadyne_core::BigFloat::from_f64(-0.75, 64), fractadyne_core::BigFloat::from_f64(0.1, 64), 4.0);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            Screen::StripeTailOff => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                // ⚠Anti-aliasing OFF: progressive supersampling puts a jitter in the GPU key, and
                // the restart a coloring change causes would re-iterate for that reason alone,
                // hiding the defect. An explicit count, so the steps cannot differ by an
                // auto-scaled budget.
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 1_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.coloring.stripe_tail = false;
                // The shortest tail, so tail on and off look clearly different.
                self.coloring.stripe_tail_len = 4;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.0, 64),
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.1, 64),
                    2.0e3,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the "Tail only" checkbox does (`ui/panels.rs`): flip the setting.
            Screen::StripeTailToggle => self.coloring.stripe_tail = true,
            Screen::StripeTailAway => self.viewport.pan_complex(STRIPE_TAIL_PAN, 0.0),
            Screen::StripeTailOn => self.viewport.pan_complex(-STRIPE_TAIL_PAN, 0.0),
            // The stripe tail's setup and view, with Smooth (anti-aliasing off for the same reason).
            Screen::DistanceRecolorSmooth => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 1_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.0, 64),
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.1, 64),
                    2.0e3,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the method box does (`ui/panels.rs`): set the method.
            Screen::DistanceRecolorSwitch => self.coloring.color_method = crate::ColorMethod::Distance,
            Screen::DistanceRecolorAway => self.viewport.pan_complex(STRIPE_TAIL_PAN, 0.0),
            Screen::DistanceRecolorOn => self.viewport.pan_complex(-STRIPE_TAIL_PAN, 0.0),
            Screen::FringeRecolors => self.coloring.color_method = crate::ColorMethod::Fringe,
            // The stripe tail's setup at the floatexp view (the count the matrix gives it), with the
            // point trap.
            Screen::TrapRecolorStripe => {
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
            }
            // EXACTLY what the trap-shape box does (`ui/panels.rs`): set the shape.
            Screen::TrapRecolorShape => self.coloring.trap_type = crate::TrapType::Cross,
            Screen::TrapRecolorSwitch => self.coloring.color_method = crate::ColorMethod::OrbitTrap,
            Screen::TrapRecolorAway => self.viewport.pan_complex(TRAP_RECOLOR_PAN, 0.0),
            Screen::TrapRecolorOn => self.viewport.pan_complex(-TRAP_RECOLOR_PAN, 0.0),
            Screen::TrapRecolorPoint => self.coloring.trap_type = crate::TrapType::Point,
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
            Screen::AutopilotDualTooltip => {
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.dialogs.uitest_autopilot_tooltip = true;
            }
            Screen::PaletteBrowserDual | Screen::PaletteBrowserDualJulia => {
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.palette_idx = fractadyne_color::preset_by_id("diwali").unwrap_or(0);
                self.palette_browser.panes = if matches!(s, Screen::PaletteBrowserDualJulia) {
                    crate::ui::palette_browser::BrowserPanes::Julia
                } else {
                    crate::ui::palette_browser::BrowserPanes::Both
                };
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside);
                self.perf.other_work.take_worst_ms();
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
            // By the seahorse valley, where the palette aliases at the default density (the self-test
            // `palette-aa`'s view): the control, then the palette anti-aliased.
            Screen::PaletteAaBase | Screen::PaletteAa => {
                if matches!(s, Screen::PaletteAaBase) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.viewport.set_center_mag(
                        fractadyne_core::BigFloat::from_f64(-0.7435, 64),
                        fractadyne_core::BigFloat::from_f64(0.1315, 64),
                        800.0,
                    );
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 6000;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                // A fixed palette map: with "Normalize deep colors" on, the window was still gliding
                // after the jump here when the control was captured, and the background's change
                // passed for the anti-aliasing's (2026-11-13).
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = matches!(s, Screen::PaletteAa);
                self.dialogs.right_panel_open = true;
            }
            // Custom coloring (B10). Point sampled: a hook's `palette()` is not anti-aliased, so with
            // the palette's anti-aliasing on the Smooth example would not be the method's Smooth.
            Screen::ColorHookOff | Screen::ColorHookSmooth | Screen::ColorHookFringe | Screen::ColorHookError | Screen::ColorHookTurnedOff => {
                if matches!(s, Screen::ColorHookOff) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.reset_view();
                    self.render_cfg.auto_iter = true;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                // ⛔The classic map, set here: inherited from julia-linked-fit, "Always fit range"
                // engaged at the home view or not by timing (C2), and color-hook-off could show a
                // carried fit that the later steps had lost (2026-11-21: 4.2 levels in a full walk,
                // 39.8 in a subset), failing a comparison of two identical colorings.
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.color_hook_dialog.open = true;
                let example = |n: &str| fractadyne_gpu::color_hook::EXAMPLES.iter().find(|(f, _)| *f == n).map_or("", |(_, t)| *t);
                match s {
                    Screen::ColorHookSmooth => {
                        let _ = self.coloring.hook.set_text(example("smooth.wgsl"), None, None);
                    }
                    Screen::ColorHookFringe => {
                        let _ = self.coloring.hook.set_text(example("fringe.wgsl"), None, None);
                    }
                    Screen::ColorHookError => {
                        let _ = self.coloring.hook.set_text(example("fringe.wgsl"), None, None);
                        let _ = self.coloring.hook.set_text(UITEST_BROKEN_HOOK, None, None);
                    }
                    _ => self.coloring.hook.turn_off(),
                }
            }
            // C2: the Julia-link steps' point as a single view (at the home view no gradient reading
            // lands in a step's time, so "Always fit range" never engages: `[fd-palette]` drawn=None),
            // its range always fitted so the curve applies; then the curve, then the wrap and steps,
            // each step one change from the one before.
            Screen::PaletteScaleLinear | Screen::PaletteScale | Screen::PaletteWrapSteps | Screen::Equalize => {
                if matches!(s, Screen::PaletteScaleLinear) {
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
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = true;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.coloring.transfer = if matches!(s, Screen::PaletteScaleLinear | Screen::Equalize) { fractadyne_core::coloring::Transfer::Linear } else { fractadyne_core::coloring::Transfer::Sqrt };
                // C6: the PaletteScaleLinear view with Equalize colors at 75%.
                self.coloring.equalize = if matches!(s, Screen::Equalize) { 0.75 } else { 0.0 };
                if matches!(s, Screen::PaletteWrapSteps) {
                    self.coloring.wrap = fractadyne_core::coloring::Wrap::Mirror;
                    self.coloring.steps = 6;
                }
            }
            // C6c: the equalize step's view under the orbit trap, its values fitted by "Always fit
            // range", point sampled, linear; then Equalize colors at 75%.
            Screen::TrapFit | Screen::EqualizeTrap => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = true;
                self.coloring.palette_aa = false;
                self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
                self.coloring.equalize = if matches!(s, Screen::EqualizeTrap) { 0.75 } else { 0.0 };
                self.dialogs.right_panel_open = true;
            }
            // F4: the same view under a placed trap, Equalize off; the cross moved and turned, then
            // the circle moved and sized.
            Screen::TrapPlaceCross | Screen::TrapPlaceCircle => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.equalize = 0.0;
                let d = crate::TrapPlace::DEFAULT;
                (self.coloring.trap_type, self.coloring.trap_place) = if matches!(s, Screen::TrapPlaceCross) {
                    (crate::TrapType::Cross, crate::TrapPlace { center: [-0.2, 0.15], rotation: 35.0, ..d })
                } else {
                    (crate::TrapType::Circle, crate::TrapPlace { center: [0.1, 0.4], size: 0.3, ..d })
                };
                self.dialogs.right_panel_open = true;
            }
            // F4 part 2: view U, the point trap coloring the inside, Place on the cycle pressed once.
            Screen::TrapOnCycle => {
                let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.viewport.set_center_mag(at(-0.9173735445860097), at(0.22966943698602013), 45.7);
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 3_000;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                let placed = self.place_trap_on_cycle();
                let msg = self.trap_cycle_message(placed);
                self.queue_toast(msg);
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
            // F4 part 3: the overview under the point trap, then the star.
            Screen::TrapShapePoint | Screen::TrapShapeStar => {
                if matches!(s, Screen::TrapShapePoint) {
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(-0.6), at(0.0), 1.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 1_000;
                }
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = if matches!(s, Screen::TrapShapeStar) { crate::TrapType::Star } else { crate::TrapType::Point };
                self.dialogs.right_panel_open = true;
            }
            // The star's view, the sine wave at phase 0 and then a quarter wave on; the animation off
            // (a clock: the step must settle).
            Screen::TrapSinePhase0 | Screen::TrapSinePhase => {
                // The tail `trap-tail` turned on, off again.
                self.coloring.trap_tail = false;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                let phase = if matches!(s, Screen::TrapSinePhase) { 90.0 } else { 0.0 };
                self.coloring.trap_place = crate::TrapPlace { phase, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The sine wave turning: Animate the phase at the default Speed, as the user's session that
            // looked blocky had it (2026-11-25): automatic iterations from 400 and supersampling 4x.
            // An automatic count holds no finished picture while its budget settles, and stepped
            // every frame the phase showed a shrunk one each time (1042x632 of 1575x956).
            Screen::TrapPhaseAnimating => {
                self.render_cfg.auto_iter = true;
                self.render_cfg.max_iter = 400;
                self.harness.uitest_held_aa.get_or_insert(self.render_cfg.aa);
                self.render_cfg.aa = 4;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_phase_anim = true;
                self.anim.trap_phase_speed = 0.15;
                self.dialogs.right_panel_open = true;
            }
            // The sine wave's view with four harmonics overlaid; the phase at 0, its animation off.
            Screen::TrapSineHarmonics => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                self.coloring.trap_place = crate::TrapPlace { sine_harmonics: 4, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The standing-wave shapes' view (coloring plan §12): the point, then each shape at its
            // defaults, the drum also as a square plate and with a second mode at an even blend (45°).
            Screen::TrapWavePoint | Screen::TrapWaveShape(..) => {
                use fractadyne_core::coloring::{DrumShape, TrapWaves, DRUM_MODE2_DEFAULT};
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                let (shape, waves, phase) = match s {
                    Screen::TrapWaveShape(t, WaveShapeKind::Square) => {
                        (t, TrapWaves { drum: DrumShape::Square, ..TrapWaves::DEFAULT }, 0.0)
                    }
                    Screen::TrapWaveShape(t, WaveShapeKind::TwoModes) => {
                        (t, TrapWaves { mode2: Some(DRUM_MODE2_DEFAULT), ..TrapWaves::DEFAULT }, 45.0)
                    }
                    Screen::TrapWaveShape(t, WaveShapeKind::Plain) => (t, TrapWaves::DEFAULT, 0.0),
                    _ => (crate::TrapType::Point, TrapWaves::DEFAULT, 0.0),
                };
                self.coloring.trap_type = shape;
                self.coloring.trap_place = crate::TrapPlace { phase, waves, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The same view under the square wave, of one harmonic and then of twelve; the phase's
            // animation off (a clock).
            Screen::TrapSquareWave1 | Screen::TrapSquareWave => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::SquareWave;
                let harmonics = if matches!(s, Screen::TrapSquareWave) { 12 } else { 1 };
                self.coloring.trap_place = crate::TrapPlace { harmonics, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // F4 part 4: the star's view, the outline of a heart-like drawing (two arcs as polylines
            // and a point), as an SVG file's would be set.
            Screen::TrapShapeOutline => {
                let arc = |cx: f64, a0: f64| -> Vec<[f64; 2]> {
                    (0..=12).map(|k| a0 + std::f64::consts::PI * k as f64 / 12.0).map(|a| [cx + 0.5 * a.cos(), 0.5 * a.sin()]).collect()
                };
                let paths = [arc(0.5, 0.0), arc(-0.5, 0.0), vec![[-1.0, 0.0], [0.0, -1.2], [1.0, 0.0]]];
                let o = fractadyne_core::outline::Outline::from_paths(&paths).expect("the walk's outline");
                self.coloring.set_outline(Some(o), "heart.svg".into());
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = crate::TrapType::Outline;
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The drawing's view and trap, with text's outline as the Text… window's Use sets it.
            Screen::TrapShapeText => {
                self.trap_text_dialog.text = "Fd".into();
                self.trap_text_dialog.font = crate::trap_text::FontChoice::default();
                let (o, name) =
                    crate::trap_text::text_outline_in("Fd", &self.trap_text_dialog.font)
                        .expect("the walk's text");
                self.coloring.set_outline(Some(o), name);
                self.coloring.trap_type = crate::TrapType::Outline;
                self.trap_text_dialog.open = true;
                self.dialogs.right_panel_open = true;
            }
            // F4 part 5: the point at the same view with the trap's tail on, the shortest, to show at
            // this depth: most orbits here escape within a few dozen iterations, and at 8 the frame
            // moved 2.9 levels, the inside most (RTX 3080, 2026-11-26).
            Screen::TrapTail => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_tail = true;
                self.coloring.trap_tail_len = 4;
                self.coloring.trap_phase_anim = false;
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
            // The view as palette-aa left it, the palette's saturation at 0.
            Screen::PaletteAdjust => {
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = true;
                self.coloring.palette_adjust =
                    fractadyne_color::adjust::PaletteAdjust { saturation: 0.0, ..fractadyne_color::adjust::PaletteAdjust::NEUTRAL };
                self.dialogs.right_panel_open = true;
            }
            // The view as palette-aa left it (the adjustment neutral again), Blend in OKLab on (C7).
            Screen::PaletteOklab => {
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = true;
                self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
                self.coloring.palette_oklab = true;
                self.dialogs.right_panel_open = true;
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
            Screen::PaletteEditor => {
                self.coloring.palette_editor_open = true;
                // ⭐⭐**Seed a real custom gradient, or this step screenshots the EMPTY STATE.**
                // It did exactly that until P3′: with no custom palette the editor has nothing to
                // select, so the strip, the segment ribbon and the selected-segment canvas — the
                // whole surface this screen exists to review — were all absent from the one
                // screenshot that was supposed to show them, and the walk still passed.
                self.coloring.custom_palette = self.preset_as_stops(0);
                self.coloring.custom_palette_flat = false;
                self.rebuild_segments_from_palette();
                self.coloring.use_custom_palette = true;
                // ⚠Kept CONSISTENT: segment `i`'s left endpoint is stop `i`, and the click
                // handlers maintain that. Seeding them apart would screenshot a state the UI
                // cannot actually reach — "Segment 3" over a stop belonging to neither of its
                // ends, which is the very incoherence beta.42 fixed.
                self.coloring.sel_stop = 1;
                self.coloring.sel_segment = 1;
                // Non-default curves on a few segments, so the ribbon shows VARIETY rather than a
                // row of identical diagonals — a ribbon of linear cells cannot show whether the
                // per-segment curve is being drawn at all.
                // ⚠Segment 2 is kind 5 (Bézier) with hand-set control points, so the walk
                // screenshots the CONTROL POINTS and not only the five named curves — the two
                // handles are a different widget, and a canvas showing a midpoint ring says
                // nothing about whether they draw or where they sit.
                for (i, (blend, space, params)) in [
                    (2u8, 0u8, [0.0; 4]),
                    (5, 0, [0.15, 0.95, 0.7, 0.25]),
                    (1, 1, [0.0; 4]),
                    (4, 0, [0.0; 4]),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(s) = self.coloring.custom_segments.get_mut(i) {
                        s.blend = blend;
                        s.space = space;
                        s.blend_params = params;
                    }
                }
                // Select the Bézier segment, so the detail panel below the strip is showing the
                // thing this step was extended to cover, and keep the stop selection on that
                // segment's own left endpoint — the invariant the click handlers maintain.
                self.coloring.sel_segment = 1;
                self.coloring.sel_stop = 1;
                // Expand the paste-import section and seed it, so the walk covers that UI too
                // rather than only the stop rows it shares with every other run.
                self.coloring.paste_open = true;
                self.coloring.paste_text = "#000000, #8b1a1a, #ff8800, #ffe6b3".to_string();
                self.coloring.ring_view = false;
                self.coloring.gradient_name = "Ember rework".to_string();
                // ⚠**Seed the LIBRARY too, or "Saved (0) ▾" is all this walk has ever shown of
                // it** — the same empty-state trap that let this step photograph an editor with no
                // gradient in it for months. In memory only: `save_gradient_library` is not called,
                // so the harness writes nothing to the user's config.
                //
                // ⚠⚠**Promote FIRST, through the editor's own call.** Opening the editor promotes
                // Linear segments to identity Béziers, so a library entry cloned from the
                // pre-promotion segments would not match the live gradient a frame later — and the
                // "which saved gradient is this?" tick, which compares SEGMENTS, would correctly
                // report none. Seeding the post-promotion state is what makes this step show a
                // library entry that is actually selected; going through
                // `promote_linear_to_bezier` rather than hand-writing the result means the seed
                // cannot drift from what the editor does.
                //
                // ⚠**Unconditional, both halves.** Guarding on "the library is empty" made this
                // seed correct only on the FIRST editor step: every later one rebuilds
                // `custom_segments` from the preset again (unpromoted), so the promoted library
                // entry no longer matched and the ring step photographed "Custom" where the bar
                // step showed the gradient's name.
                if let Some(mut g) = self.editable_gradient() {
                    g.promote_linear_to_bezier();
                    self.store_segments(&g);
                }
                self.saved_gradients = vec![crate::SavedGradient {
                    name: "Ember rework".to_string(),
                    segment: self.coloring.custom_segments.clone(),
                    tags: vec!["favorites".to_string(), "aesthetic".to_string()],
                }];
            }
            // The same seeded gradient, shown as a ring. ⚠The paste box stays SHUT here so the
            // ring is what the screenshot is of — the bar step already covers that section, and a
            // step that shows two things at once reviews neither.
            Screen::PaletteEditorRing => {
                self.uitest_open_screen(ctx, Screen::PaletteEditor);
                self.coloring.paste_open = false;
                self.coloring.ring_view = true;
            }
            // ⭐The color picker is a POPUP — nothing in the walk can click a swatch, so
            // the one surface whose labels this step exists to review would never appear.
            // Opened directly by its (deliberately stable) id.
            Screen::ColorPicker => {
                self.uitest_open_screen(ctx, Screen::PaletteEditor);
                self.coloring.paste_open = false;
                ctx.memory_mut(|m| {
                    m.open_popup(egui::Id::new("stop_color").with("popup"));
                });
            }
            Screen::Formula => {
                // Applied the direct way (as a session, a view file or `--formula` does), with a
                // per-run nonce as `formula-apply-async` has, so its pipelines compile COLD on
                // every run: with the driver's own shader cache warm this step compiled in ~20 ms,
                // and only the first run of a build showed the 1.6 s compile the live stall guards
                // then read as a GPU pass in the lethal band (`Perf::ui_compile_ms`).
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.subsec_nanos() % 1_000_000) as f64
                    * 1.0e-12;
                let src = "z = z^3 - p1*z + c";
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                self.formula_dialog.params[0] = ("0.5".into(), "0".into());
                match crate::custom_formula::CustomFormula::compile(src, &[(0.5 + nonce, 0.0)]) {
                    Ok(c) => self.apply_custom_formula(c),
                    Err(e) => self.formula_dialog.error = Some(e),
                }
            }
            Screen::FormulaError => {
                self.open_formula_dialog();
                self.formula_dialog.source = "z = z^3 - p1*z +\nfn1(z)".into();
            }
            Screen::FormulaFunctions => {
                self.open_formula_dialog();
                self.formula_dialog.source = "z = sin(z) + cos(z)*cos(z) + c".into();
                self.formula_dialog.tab = crate::ui::formula_keypad::Tab::Functions;
            }
            Screen::FormulaApplyAsync => {
                // A number in the TEXT that no step and NO EARLIER RUN used, so this module has never
                // been compiled: the driver keeps its own on-disk shader cache, and with a fixed
                // formula a second walk recompiled the module in ~20 ms — measured when a
                // planted render-thread compile passed the freeze check below. A per-run nonce
                // (sub-1e-6, invisible) changes a literal in it, hence the module. ⛔Not a
                // parameter's value: the module holds none (2026-11-30).
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.subsec_nanos() % 1_000_000) as f64
                    * 1.0e-12;
                let (src, p) = (format!("z = z^4 - p1*z + {:?}*c", 1.0 + nonce), [(0.3125, -0.0625)]);
                let src = src.as_str();
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                self.formula_dialog.params[0] = (p[0].0.to_string(), p[0].1.to_string());
                match crate::custom_formula::CustomFormula::compile(src, &p) {
                    Ok(c) => {
                        self.harness.uitest_async_key = Some(c.shader.key);
                        self.apply_custom_formula_async(c, None);
                    }
                    Err(e) => self.formula_dialog.error = Some(e),
                }
            }
            Screen::FormulaParens | Screen::FormulaComplete => {
                let parens = matches!(s, Screen::FormulaParens);
                let src = if parens {
                    "t = sqr((z + p1)*(z - c)) ; a (comment)\nz = flip(abs(t)) + (c"
                } else {
                    "t = sqr(z)\nz = t*co"
                };
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                // The cursor just past `sqr(…)`'s closing parenthesis, or at the end after `co`.
                let at = if parens { src.find("))").map_or(0, |i| i + 2) } else { src.chars().count() };
                let id = egui::Id::new("formula_source");
                crate::ui::formula_editor::store_cursor(ctx, id, at);
                ctx.memory_mut(|m| m.request_focus(id));
            }
            Screen::TextbookSpecimen => self.formula_dialog.specimen = true,
            Screen::FormulaTextbook => {
                self.open_formula_dialog();
                self.formula_dialog.source = "; a hybrid, typeset\nt = sqr(z), w = (t - p1*conj(t))/(t^2 + 1)\n\
                     z = w + sqrt(|t| + cabs(z)) - exp(-z/2) + (0.25, -0.1)*c\nz = z + ("
                    .into();
                self.formula_dialog.textbook = true;
            }
            Screen::FormulaTextbookCaret | Screen::FormulaTextbookSelect => {
                use crate::ui::textbook::edit::{Dir, Editor};
                self.open_formula_dialog();
                let src = "t = sqr(z) ; square\nz = t + c";
                let mut ed = Editor::new(src);
                ed.place_at(src.len());
                if matches!(s, Screen::FormulaTextbookCaret) {
                    // c/(1 + p1), out of the parentheses, then ^: the caret in the empty exponent.
                    for ch in "/(1+p1".chars() {
                        ed.type_char(ch);
                    }
                    ed.step(Dir::Right, false);
                    ed.type_char('^');
                } else {
                    for ch in "/(1+p1".chars() {
                        ed.type_char(ch);
                    }
                    ed.step(Dir::Right, false);
                    ed.step(Dir::Right, false);
                    for ch in "+pix".chars() {
                        ed.type_char(ch);
                    }
                    // Back over `pix` and the `+`, then the fraction whole.
                    for _ in 0..5 {
                        ed.step(Dir::Left, true);
                    }
                }
                self.formula_dialog.source = ed.synced.clone();
                self.formula_dialog.editor = ed;
                self.formula_dialog.textbook = true;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("formula_textbook")));
            }
            Screen::FormulaTextbookComplete => {
                self.open_formula_dialog();
                let src = "t = sqr(z)\nz = t*co";
                let mut ed = crate::ui::textbook::edit::Editor::new(src);
                ed.place_at(src.len());
                self.formula_dialog.source = ed.synced.clone();
                self.formula_dialog.editor = ed;
                self.formula_dialog.textbook = true;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("formula_textbook")));
            }
            Screen::FormulaCollection => {
                self.saved_formulas = Vec::new();
                self.formula_library.shelf = Some(crate::ui::formula_library::Shelf::Collection);
                self.formula_library.open = true;
            }
            Screen::FormulaLibraryFrm | Screen::FormulaLibraryFiltered => {
                // A `.frm` file of our own, imported as Import does, then 150 more entries: past the
                // row cap. In memory only: nothing is saved.
                let frm = b"; a sample, written for this screen\n\
                    Mandel (XAXIS) { z = 0: z = sqr(z) + pixel, |z| <= 4 }\n\
                    Trig { z = pixel: z = fn1(z)*fn2(z) + pixel, |z| < 64 }\n\
                    Newt { z = pixel: f1 = z^3 - 1, z = z - f1/(3*z^2 - f3*f1), |f1| > 1e-10 }\n\
                    Screen { z = pixel: z = z*z + whitesq, |z| <= 4 }\n";
                let got = crate::formula_library::from_frm(frm, "sample.frm");
                self.saved_formulas = Vec::new();
                crate::formula_library::merge(&mut self.saved_formulas, got.formulas.clone());
                let many: Vec<_> = (1..=150)
                    .map(|k| crate::formula_library::SavedFormula {
                        name: format!("Power {k:03}"),
                        source: format!("z = z^{} + c", k + 1),
                        ..Default::default()
                    })
                    .collect();
                crate::formula_library::merge(&mut self.saved_formulas, many);
                self.pending_toast = got.sentence();
                self.formula_dialog.textbook = false;
                self.formula_library.shelf = Some(crate::ui::formula_library::Shelf::Mine);
                if matches!(s, Screen::FormulaLibraryFiltered) {
                    self.formula_library.set_filter("power 12");
                }
                self.formula_library.open = true;
            }
            Screen::FractalDropdown => {
                self.set_fractal(crate::FractalKind::BurningShip4);
                self.dialogs.open_fractal_dropdown = true;
            }
            // The view stays as the live step before left it: only the browser opens.
            Screen::PaletteBrowserDeep => self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside),
            Screen::PaletteBrowser | Screen::PaletteBrowserTags => {
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                if matches!(s, Screen::PaletteBrowser) {
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("diwali").unwrap_or(0);
                } else {
                    self.palette_browser.filter = vec!["warm".to_string()];
                    // The editor steps leave one saved gradient, tagged by hand (in memory only).
                    if !self.saved_gradients.is_empty() {
                        self.apply_saved_gradient(0);
                    }
                }
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside);
            }
            Screen::PaletteDropdown | Screen::PaletteDropdownHolidays | Screen::PaletteDropdownCollections => {
                self.dialogs.right_panel_open = true;
                self.coloring.palette_idx = match s {
                    Screen::PaletteDropdownHolidays => fractadyne_color::HOLIDAY_PRESETS.start + 3, // Holi: past the first screenful
                    Screen::PaletteDropdownCollections => fractadyne_color::preset_by_id("amethyst").unwrap_or(0),
                    _ => 10, // Mondrian: a banded swatch, part way down the list
                };
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.dialogs.open_palette_dropdown = true;
            }
            Screen::PalettePreview | Screen::PalettePreviewRevert => {
                self.dialogs.right_panel_open = true;
                self.coloring.palette_idx = 10; // Mondrian chosen, as the step before
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                use crate::palette_preview::PaletteRow;
                use crate::UiPointer::{Gone, OnPaletteRow};
                if matches!(s, Screen::PalettePreview) {
                    self.dialogs.open_palette_dropdown = true;
                    // Onto Ice, the list's second row: a cool ramp against Mondrian's primaries.
                    // One event a frame, and the first land before the list has drawn and are
                    // dropped (`life_pointer_event`), hence several; they all put the pointer in
                    // the same place, and the step's quiet period outlasts the preview's pause.
                    self.harness.uitest_pointer = std::iter::repeat_n(OnPaletteRow(PaletteRow::Preset(1)), 6).collect();
                } else {
                    // Nothing open (`uitest_apply` closed the list): the pointer leaves as well.
                    self.harness.uitest_pointer = [Gone].into_iter().collect();
                }
            }
            Screen::PaletteEditCurrent | Screen::PaletteEditCancel => {
                // An older custom gradient, NOT on screen: Ice, saved under a name. Ember chosen.
                let ice = &fractadyne_color::PRESETS[1];
                self.store_segments(&fractadyne_color::segment::Gradient::from_stops(ice.name, ice.stops));
                self.coloring.custom_palette_flat = false;
                self.coloring.gradient_name = "Old ice".into();
                self.coloring.palette_idx = 0;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
                self.dialogs.right_panel_open = true;
                // What both "Edit gradient…" buttons do, and all they do. The Cancel step's Cancel
                // is pressed by the step driver once the editor has taken its baseline.
                self.coloring.palette_editor_open = true;
            }
            Screen::LifeDraw => {
                // The gun at generation 0, 12 px a cell, the Draw tool on, the panel open.
                self.life_open_library("Gosper glider gun");
                self.life.tool = crate::life_view::LifeTool::Draw;
                self.dialogs.right_panel_open = true;
                self.viewport.reset_to(14.5, 3.5);
                self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0 / 12.0);
                // A drag from cell (2, −6) to (6, −6), then a click on (2, −6). One event a frame.
                // Then it leaves: every later step was written for a harness with no pointer.
                use crate::UiPointer::{Gone, Move, Press, Release};
                self.harness.uitest_pointer =
                    [Move(2, -6), Press(2, -6), Move(4, -6), Move(6, -6), Release(6, -6), Move(2, -6), Press(2, -6), Release(2, -6), Gone]
                        .into_iter()
                        .collect();
            }
            Screen::LifeAutoZoom => {
                // A dive started on the Mandelbrot set, then the view turned to a Life universe: the
                // dive stops there (`autopilot_step`). The gun, framed, the Pan tool, the panel open;
                // a moment, then A, then a moment for a dive to show if one started. One key batch a
                // frame, as the palette steps feed theirs.
                // (One view: the dual view would stop the dive itself.)
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                if !self.autopilot.active {
                    self.toggle_autopilot(ctx);
                }
                self.life_open_library("Gosper glider gun");
                self.life.tool = crate::life_view::LifeTool::Pan;
                self.dialogs.right_panel_open = true;
                let q = &mut self.harness.uitest_keys;
                q.extend(std::iter::repeat_with(Vec::new).take(10));
                q.push_back(vec![egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                q.extend(std::iter::repeat_with(Vec::new).take(30));
            }
            Screen::LSystem => {
                // The dragon, framed, the order following the zoom; the panel open.
                self.lsystem_open_library("Heighway dragon");
                self.dialogs.right_panel_open = true;
            }
            Screen::LSystemDrawOn => {
                // ABOP's fractal plant, drawn on to 45% (paused there: a still to judge).
                self.lsystem_open_library("Plant (ABOP 1.24f)");
                self.lsystem.progress = 0.45;
                self.dialogs.right_panel_open = true;
            }
            Screen::FormulaClassicApplied => {
                let e = crate::formula_library::collection().iter().find(|e| e.name == "Magnet I").cloned();
                match e.map(|e| (crate::custom_formula::CustomFormula::compile(&e.source, &[]), e.view)) {
                    Some((Ok(c), Some(view))) => {
                        self.apply_custom_formula(c);
                        self.apply_start_view(&view);
                    }
                    other => self.pending_toast = Some(format!("formula-classic-applied: {:?}", other.map(|o| o.0.err()))),
                }
            }
            Screen::FormulaCollectionApplied => {
                // At once, not off the render thread as Apply does: the step's settle then waits on
                // the render as for any view.
                let e = crate::formula_library::collection().iter().find(|e| e.name == "Celtic Julia").cloned();
                match e.map(|e| (crate::custom_formula::CustomFormula::compile(&e.source, &[]), e.view)) {
                    Some((Ok(c), Some(view))) => {
                        self.apply_custom_formula(c);
                        self.apply_start_view(&view);
                    }
                    other => self.pending_toast = Some(format!("formula-collection-applied: {:?}", other.map(|o| o.0.err()))),
                }
            }
            Screen::FormulaRespell => {
                self.open_formula_dialog();
                self.formula_dialog.source = "; ln as a textbook writes it\nz = ln(z^2 + c) + cot(z)*p1".into();
            }
            Screen::FormulaLibrary | Screen::FormulaLibraryTypeset => {
                self.formula_dialog.textbook = matches!(s, Screen::FormulaLibraryTypeset);
                // In memory only, as the gradient screen seeds its library: nothing is saved.
                let entry = |name: &str, source: &str, params: &[(&str, &str)]| crate::formula_library::SavedFormula {
                    name: name.into(),
                    source: source.into(),
                    params: params.iter().map(|(re, im)| [re.to_string(), im.to_string()]).collect(),
                    ..Default::default()
                };
                self.saved_formulas = vec![
                    entry("Cubic with a parameter", "z = z^3 - p1*z + c", &[("0.5", "0")]),
                    entry("From a newer build", "z = z^2 + fn9(z) + c", &[]),
                    entry("Hybrid square", "t = sqr(z)\nz = t + p1*conj(t) + c ; hybrid", &[("0.25", "-0.125")]),
                    entry(
                        "Perpendicular Burning Ship, the variant with the flipped imaginary part and a long name",
                        "z = (real(z) - flip(abs(imag(z))))^2 + c",
                        &[],
                    ),
                    entry("Sine", "z = sin(z) + c", &[]),
                ];
                crate::formula_library::sort(&mut self.saved_formulas);
                match crate::custom_formula::CustomFormula::compile("z = z^3 - p1*z + c", &[(0.5, 0.0)]) {
                    Ok(c) => self.apply_custom_formula(c),
                    Err(e) => self.formula_dialog.error = Some(e),
                }
                self.formula_library.open = true;
            }
        }
    }

    /// Jump the live view to a magnification band on the canonical deep point and let the on-screen
    /// live path render it. Precision is sized for the depth; the mode is auto-picked downstream.
    pub(crate) fn uitest_set_live(&mut self, ctx: &egui::Context, decades: f64) {
        use std::f64::consts::LOG2_10;
        let log2mag = decades * LOG2_10;
        let prec = fractadyne_core::precision_for_octaves(log2mag.ceil() as u64) as usize;
        let cx = fractadyne_core::parse_bf_prec(LIVE_CX, prec)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(-0.75, prec));
        let cy = fractadyne_core::parse_bf_prec(LIVE_CY, prec)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(0.1, prec));
        // Fresh, dialog-free single view on the ADAPTIVE budget — the real, TDR-safe live path.
        // (Forcing a large explicit iteration count here risks a single heavy dispatch tripping the
        // GPU watchdog — the very device-loss class this app guards against; the harness must never
        // crash the GPU it is validating.) The settle loop instead waits for the adaptive budget to
        // climb until the view actually shows escaped structure (low capped fraction), bounded by a
        // hard cap, so the screenshot lands on detail rather than a mid-ramp black frame.
        self.uitest_open_screen(ctx, Screen::Home);
        self.playback = None;
        self.render_cfg.auto_iter = true;
        self.viewport.set_center_log2mag(cx, cy, log2mag);
        // Reset the live perf evidence so this step reads THIS view's numbers, not the last one's.
        self.perf.last_orbit_len = 0;
    }

    /// Capture a step: save the screenshot PNG and evaluate the checks.
    fn uitest_record(&self, ut: &UiTest, step: &Step, image: &egui::ColorImage) -> StepResult {
        let [w, h] = image.size;
        let (w, h) = (w as u32, h as u32);
        let file = format!("{:02}-{}.png", ut.idx, step.name);

        // sRGB8 bytes straight from the composited framebuffer (already display-space).
        let mut bytes = Vec::with_capacity(w as usize * h as usize * 4);
        for px in &image.pixels {
            bytes.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
        }
        let meta = format!(
            "Fractadyne --uitest step {} ({})",
            step.name,
            env!("CARGO_PKG_VERSION")
        );
        let mut checks = Vec::new();
        match fractadyne_export::write_png_rgba8(&ut.out_dir.join(&file), w, h, &bytes, Some(&meta)) {
            Ok(()) => checks.push(pass("screenshot captured", format!("{w}x{h}"))),
            Err(e) => checks.push(Check {
                name: "screenshot captured".into(),
                verdict: Verdict::Fail,
                detail: format!("write failed: {e}"),
            }),
        }

        // Content-region stats: the central 60%, so menu/status chrome doesn't mask a blank view.
        let (mean_luma, luma_stddev, buckets) = centre_stats(&image.pixels, w as usize, h as usize);
        let left_fp = left_pane_fingerprint(&image.pixels, w as usize, h as usize);
        let mid_fp = band_fingerprint(&image.pixels, w as usize, h as usize, (w as usize * 45) / 100, (w as usize * 75) / 100);
        let tiled = self.tile_state_present(0);
        let ran_why = self.perf.gpu_ran_why[0];
        let no_state = self.perf.walk_no_state[0] + self.perf.walk_no_state[1];
        let walked = self.perf.chunk_governed[0]
            && !self.perf.chunk_pending[0]
            && self.perf.chunk_walk_end[0] > 0
            && self.perf.chunk_cursor[0] >= self.perf.chunk_walk_end[0];
        let iter_at_capture = self.perf.last_eff_iter;
        let palette_map = {
            let m = self.export_map(false);
            (self.live_norm_window(0), m.cycle, m.offset, m.mode)
        };
        let switch_costs: Vec<_> = crate::ColorMethod::ALL.iter().map(|m| (*m, self.switch_cost(*m))).collect();
        let inside_step = matches!(
            step.kind,
            StepKind::Screen(
                Screen::InsideSolid
                    | Screen::InsideColor
                    | Screen::InsideTrap
                    | Screen::InsidePalette
                    | Screen::InsideFit
                    | Screen::InsideSolidUnderTrap
                    | Screen::InsidePaletteBrowser
                    | Screen::InsideShapeSolid
                    | Screen::InsideShape
                    | Screen::BasinSolid
                    | Screen::Basin
                    | Screen::BasinPlane
                    | Screen::PeriodSolid
                    | Screen::Period
                    | Screen::PeriodTrap
                    | Screen::PeriodDistance
                    | Screen::OrbitShapeSpike
                    | Screen::OrbitShapeArea
                    | Screen::OrbitShapeTail
                    | Screen::PaletteAaBase
                    | Screen::PaletteAa
                    | Screen::PaletteAdjust
                    | Screen::PaletteOklab
                    | Screen::PaletteScaleLinear
                    | Screen::PaletteScale
                    | Screen::PaletteWrapSteps
                    | Screen::Equalize
                    | Screen::TrapFit
                    | Screen::EqualizeTrap
                    | Screen::TrapShapePoint
                    | Screen::TrapShapeStar
                    | Screen::TrapSinePhase0
                    | Screen::TrapSinePhase
                    | Screen::TrapSquareWave1
                    | Screen::TrapSquareWave
                    | Screen::TrapSineHarmonics
                    | Screen::TrapWavePoint
                    | Screen::TrapWaveShape(..)
                    | Screen::TrapPhaseAnimating
                    | Screen::TrapShapeOutline
                    | Screen::TrapShapeText
                    | Screen::TrapTail
                    | Screen::BandTextureOff
                    | Screen::BandTexture
                    | Screen::StatLayer
                    | Screen::StatLayerBlend
                    | Screen::StatBump
                    | Screen::StatGlossOff
                    | Screen::StatGloss
                    | Screen::EdgeShadeOff
                    | Screen::EdgeShade
                    | Screen::EdgeShadeInside
                    | Screen::EdgeShadePanel
                    | Screen::EquipotentialsOff
                    | Screen::Equipotentials
                    | Screen::EquipotentialsPanel
                    | Screen::AngleOff
                    | Screen::AnglePhase
                    | Screen::AngleBinary
                    | Screen::AngleRays
                    | Screen::AngleNoteClick
                    | Screen::NormalizeBoxesDistance
                    | Screen::NormalizeBoxesTrap
                    | Screen::NormalizeBoxesSmooth
                    | Screen::AnglePanel
                    | Screen::ReliefClassic
                    | Screen::ReliefSteep
                    | Screen::ReliefPanel
                    | Screen::ColorHookOff
                    | Screen::ColorHookSmooth
                    | Screen::ColorHookFringe
                    | Screen::ColorHookError
                    | Screen::ColorHookTurnedOff
                    | Screen::WalkBackSmooth
                    | Screen::WalkBackTrap
                    | Screen::WalkBackAgain
            )
        );
        let inside_view = inside_step.then(|| self.uitest_inside_size(ut)).and_then(|s| {
            self.uitest_atlas_read(&[None], s).and_then(|mut v| v.pop()).map(|b| (b, s))
        });
        let inside_trap_cost = inside_step.then(|| self.inside_switch_cost(crate::InteriorMode::Trap));
        let inside_basin_cost = inside_step.then(|| self.inside_switch_cost(crate::InteriorMode::Basin));
        let inside_period_cost =
            inside_step.then(|| self.inside_switch_cost(crate::InteriorMode::Period));
        let inside_shape_cost = inside_step.then(|| self.inside_switch_cost(crate::InteriorMode::Shape));
        let sheet_calculated: Vec<_> = if matches!(step.kind, StepKind::Screen(Screen::MethodSheet)) {
            let plan = crate::ui::method_sheet::sheet_plan(self.fractal.caps(), self.sheet_frame());
            plan.iter()
                .flat_map(|(_, cs)| cs.iter())
                .filter_map(|(c, _)| self.method_sheet.render.rgba(*c).map(|(b, s)| (*c, b.clone(), *s)))
                .collect()
        } else {
            Vec::new()
        };

        let is_live = matches!(step.kind, StepKind::Live(_));
        // "Not blank": a rendered UI or fractal has tonal spread, so a flat one is a bug (FAIL). On
        // the canvas alone: the control panel stands inside the image's central 60%, and a deep view
        // calculated black passed every walk with it (2026-11-29: spread 14 with the panel, 0
        // without; of 236 steps only the two flat by design below and the deep live view were flat;
        // a third flat by design came later).
        // A deep Floatexp live view can legitimately be dark near an interior minibrot, and the
        // adaptive budget may not fully ramp within the settle — ambiguous, so WARN.
        let deep_ambiguous =
            matches!(&step.kind, StepKind::Live(v) if v.expect == RenderMode::Floatexp);
        let (_, canvas_sd, canvas_buckets) = canvas_stats(&image.pixels, w as usize, h as usize, self.central_rect_px);
        let blank = canvas_sd < 3.0 && canvas_buckets <= 2;
        if let StepKind::Screen(sc @ (Screen::NoDerivative | Screen::NoStatistics | Screen::FormulaSliderDeepInside)) = step.kind {
            // Flat by design: Distance on a family without a distance estimate, or a statistics
            // method on one that records none, colors the whole view one color. The note under the
            // Method box says so, and this holds it to that, on the canvas alone (the panel stands
            // inside the image's central 60% here). So does a view whose formula puts all of it
            // inside, as every value of `formula-slider-deep-inside`'s drag does.
            let (sd, b, one_color) = (canvas_sd, canvas_buckets, blank);
            let inside = matches!(sc, Screen::FormulaSliderDeepInside);
            checks.push(Check {
                name: match sc {
                    Screen::NoDerivative => "distance without a derivative is one color".into(),
                    Screen::NoStatistics => "stripe without orbit statistics is one color".into(),
                    _ => "a view all inside is one color".into(),
                },
                verdict: if one_color { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "canvas stddev {sd:.1}, {b} luma buckets{}",
                    match (one_color, inside) {
                        (true, _) => "",
                        (false, true) => ": the values put the whole view inside, and the view is not one color",
                        (false, false) => ": the panel's note says one color, and the view is not",
                    }
                ),
            });
        } else if blank {
            checks.push(Check {
                name: "frame not blank".into(),
                verdict: if deep_ambiguous { Verdict::Warn } else { Verdict::Fail },
                detail: format!("canvas stddev {canvas_sd:.1}, {canvas_buckets} luma buckets — looks flat"),
            });
        } else {
            checks.push(pass("frame not blank", format!("canvas stddev {canvas_sd:.1}, {canvas_buckets} buckets")));
        }

        // ---- no pass resumed a walk whose state the GPU had freed (2026-11-29) ----
        // Passes since the last step that was captured (a timed-out one records 0). Said on every
        // step it happens in, and on the walk-back steps, which are there for it, either way.
        let walk_back = matches!(step.kind, StepKind::Screen(Screen::WalkBackSmooth | Screen::WalkBackTrap | Screen::WalkBackAgain));
        let before = ut.results.iter().map(|r| r.no_state).max().unwrap_or(0);
        if walk_back || no_state > before {
            checks.push(Check {
                name: "walk-resumes-its-own-state".into(),
                verdict: if no_state == before { Verdict::Pass } else { Verdict::Fail },
                detail: format!("{} passes resumed a walk with no state since the last step", no_state - before),
            });
        }
        if let StepKind::Screen(Screen::WalkBackAgain) = step.kind {
            self.uitest_walk_back_check(ut, inside_view.as_ref(), walked, &mut checks);
        }

        if matches!(step.kind, StepKind::Screen(Screen::LifeDraw)) {
            // The two strokes, through egui's real input path: a drag drew cells 2–6 of row −6
            // (empty space above the gun), and a click on cell 2 — the press seen once, however
            // many layout passes saw it — flipped it back. The gun itself is untouched.
            let u = &self.life.loaded;
            let row: Vec<u8> = (1..=7).map(|x| u.get(x, -6)).collect();
            let ok = row == [0, 0, 1, 1, 1, 1, 0] && u.population() == 36 + 4 && u.generation() == 0 && !self.life.playing;
            checks.push(Check {
                name: "drawing edits the cells under the pointer".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "row −6, cells 1–7: {row:?} (want [0, 0, 1, 1, 1, 1, 0]); population {} (want 40); generation {}, playing {}; {} pointer events left",
                    u.population(),
                    u.generation(),
                    self.life.playing,
                    self.harness.uitest_pointer.len()
                ),
            });
        }
        // A on a Life universe (the Life and L-system top bar, 2026-12-18): no dive, the view where
        // the step framed it, and the reason said, by A's toast (which proves the key arrived) and
        // by auto-zoom's entry (the palette's and the Tools menu's).
        if matches!(step.kind, StepKind::Screen(Screen::LifeAutoZoom)) {
            let reason = tr!(menu_autopilot_none, name = self.fractal.display_name());
            let toast = self.toast.as_ref().map(|t| t.0.as_str());
            let grayed = self.cmd_entry(crate::ui::command_palette::Cmd::AutoZoom).unavailable;
            let vp = &self.viewport;
            let still = ut.turned_before.as_ref().is_some_and(|b| {
                b.center_x == vp.center_x && b.center_y == vp.center_y && b.units_per_pixel == vp.units_per_pixel
            });
            let left = self.harness.uitest_keys.len();
            let ok = !self.autopilot.active
                && still
                && left == 0
                && toast == Some(reason.as_str())
                && grayed.as_deref() == Some(reason.as_str());
            checks.push(Check {
                name: "auto-zoom-does-not-dive-into-a-life-universe".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "autopilot on {}; the view where the step framed it {still} (zoom {:.3}); toast {toast:?}; \
                     auto-zoom's entry grayed with {grayed:?}; want {reason:?}; key batches not yet fed {left}",
                    self.autopilot.active,
                    vp.log2_magnification()
                ),
            });
        }

        // The palette pickers' hover preview and "Edit gradient…", judged on the BAKED palettes —
        // what the view draws with — not only on the flags that choose them.
        let preset_lut = |i: usize| {
            let p = &fractadyne_color::PRESETS[i];
            fractadyne_color::segment::Gradient::from_stops(p.name, p.stops)
                .bake(fractadyne_color::segment::LUT_SIZE)
                .entries
        };
        let lut_diff = |a: &[[f32; 4]], b: &[[f32; 4]]| -> f32 {
            if a.len() != b.len() {
                return f32::INFINITY;
            }
            a.iter().zip(b).flat_map(|(x, y)| x.iter().zip(y).map(|(p, q)| (p - q).abs())).fold(0.0, f32::max)
        };
        if let StepKind::Screen(s @ (Screen::PalettePreview | Screen::PalettePreviewRevert)) = step.kind {
            use crate::palette_preview::PaletteRow;
            let preview = matches!(s, Screen::PalettePreview);
            let (view, _) = self.view_lut();
            let (chosen, _) = self.active_lut();
            let c = &self.coloring;
            let mondrian_chosen = c.palette_idx == 10 && !c.use_custom_palette && !c.use_duotone && !c.use_binary;
            let shown = self.previewed_row();
            let (ice, mondrian) = (preset_lut(1), preset_lut(10));
            let view_is = if lut_diff(&view, &ice) == 0.0 {
                "Ice"
            } else if lut_diff(&view, &mondrian) == 0.0 {
                "Mondrian"
            } else {
                "neither"
            };
            let ok = mondrian_chosen
                && lut_diff(&chosen, &mondrian) == 0.0
                && if preview {
                    shown == Some(PaletteRow::Preset(1)) && view_is == "Ice"
                } else {
                    shown.is_none() && view_is == "Mondrian"
                };
            checks.push(Check {
                name: if preview {
                    "resting on a palette row previews it, and chooses nothing".into()
                } else {
                    "closing the list without a choice puts the chosen palette back".into()
                },
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "previewing {shown:?}; the view draws {view_is}; chosen: preset {} (custom {}, duotone {}, binary {}); {} pointer events left",
                    c.palette_idx,
                    c.use_custom_palette,
                    c.use_duotone,
                    c.use_binary,
                    self.harness.uitest_pointer.len()
                ),
            });
        }
        if matches!(step.kind, StepKind::Screen(Screen::PaletteEditCurrent)) {
            // Opened on Ember with Ice lying unseen as the custom gradient: the editor must hold
            // EMBER, and the name that went with Ice must be gone.
            let c = &self.coloring;
            let d = lut_diff(&self.custom_gradient().bake(fractadyne_color::segment::LUT_SIZE).entries, &preset_lut(0));
            let ok = c.palette_editor_open
                && c.editor_baseline.is_some()
                && c.use_custom_palette
                && !c.use_duotone
                && !c.use_binary
                && c.gradient_name.is_empty()
                && d < 1e-5;
            checks.push(Check {
                name: "Edit gradient… starts from the gradient on screen".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "editor open {}, baseline {}; custom {} (duotone {}, binary {}); name {:?}; editing Ember to within {d:.1e}",
                    c.palette_editor_open,
                    c.editor_baseline.is_some(),
                    c.use_custom_palette,
                    c.use_duotone,
                    c.use_binary,
                    c.gradient_name
                ),
            });
        }
        if matches!(step.kind, StepKind::Screen(Screen::PaletteEditCancel)) {
            // …and Cancel puts back the moment before it opened: Ember chosen, Ice and its name
            // back as the (unseen) custom gradient, the editor closed with no baseline left over.
            let c = &self.coloring;
            let (chosen, _) = self.active_lut();
            let d_ice = lut_diff(&self.custom_gradient().bake(fractadyne_color::segment::LUT_SIZE).entries, &preset_lut(1));
            let d_view = lut_diff(&chosen, &preset_lut(0));
            let ok = !c.palette_editor_open
                && c.editor_baseline.is_none()
                && !c.use_custom_palette
                && c.palette_idx == 0
                && c.gradient_name == "Old ice"
                && d_ice < 1e-5
                && d_view == 0.0;
            checks.push(Check {
                name: "Cancel puts the palette back as it was before Edit gradient…".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "editor open {}, baseline {}; chosen preset {} (custom {}); view vs Ember {d_view:.1e}; custom vs Ice {d_ice:.1e}; name {:?}",
                    c.palette_editor_open,
                    c.editor_baseline.is_some(),
                    c.palette_idx,
                    c.use_custom_palette,
                    c.gradient_name
                ),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::LSystem)) {
            // The walk for the view landed and drew: segments, at the order that follows the zoom.
            let want_order = self.lsystem.order_at(&self.viewport);
            let ok = match self.lsystem.last_walk() {
                Some(w) => w.order == want_order && w.segments > 1000 && !w.stopped,
                None => false,
            };
            checks.push(Check {
                name: "the dragon is walked and drawn".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!("last walk {:?}; the view's order {want_order}", self.lsystem.last_walk()),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::LSystemDrawOn)) {
            // Drawn on part of the way: the walk holds segments on both sides of the progress (the
            // pass hides those past it), and roughly in proportion.
            let split = self.lsystem.drawn_split();
            let ok = split.is_some_and(|(drawn, hidden)| {
                let f = drawn as f64 / (drawn + hidden).max(1) as f64;
                drawn > 100 && hidden > 100 && (0.25..0.65).contains(&f)
            });
            checks.push(Check {
                name: "the plant is drawn on to 45%".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!("(drawn, not yet) segments {split:?} at progress {}", self.lsystem.progress),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::ZoomVideoPeriod)) {
            // The period's inside, shaded by the trap: the dialog names the cycle (D3), not the
            // trap's statistic, which that shading reads too.
            let why = self.zoom_video.unsupported.clone().unwrap_or_default();
            let want = tr!(zoom_video_no_period);
            checks.push(Check {
                name: "the dialog refuses the period inside for its cycle".into(),
                verdict: if why == want {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
                detail: format!("{why:?}"),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::ZoomVideoAngle)) {
            // Coloring plan §11, item 4b: a zoom video's strips keep the final angle, so the dialog
            // takes the colorings by it (Decomposition, Angle phase, Binary decomposition, the rays),
            // and the window it prices holds the angle with them and not without.
            let why = self.zoom_video.unsupported.clone();
            let held = self.harness.uitest_zoom_angle;
            checks.push(Check {
                name: "the dialog takes the colorings by the final angle, its window holding the angle".into(),
                verdict: if why.is_none() && held == Some((true, false)) {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
                detail: format!("refusal {why:?}; the window holds the angle (with them, under Smooth without them): {held:?}"),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::ZoomVideoStats)) {
            // A zoom video's strips keep no statistic of the orbits, so the dialog refuses what
            // reads one beside the method, each by the name the panel gives it.
            let why = self.zoom_video.unsupported.clone().unwrap_or_default();
            let texture = tr!(panel_band_texture);
            let inside = format!(
                "{}: {}",
                tr!(panel_inside),
                crate::ui::method_list::inside_label(crate::InteriorMode::Trap)
            );
            let ok = why.contains(&texture) && why.contains(&inside);
            checks.push(Check {
                name: "the dialog refuses the band texture and the trap inside by name".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!("{why:?}"),
            });
        }

        if matches!(step.kind, StepKind::Screen(Screen::FormulaApplyAsync)) {
            // The formula took — exactly the one applied, the compile no longer pending.
            let want = self.harness.uitest_async_key;
            let got = self.custom.as_ref().map(|c| c.shader.key);
            let switched = self.fractal == crate::FractalKind::Custom
                && want.is_some()
                && got == want
                && self.formula_dialog.pending.is_none();
            checks.push(Check {
                name: "formula applied after an off-thread compile".into(),
                verdict: if switched { Verdict::Pass } else { Verdict::Fail },
                detail: format!("want key {want:x?}, showing {got:x?} ({:?}), pending {}", self.fractal, self.formula_dialog.pending.is_some()),
            });
            // ~0.8 s is what the compile costs on the render thread (design/custom-formulas.md §5.1);
            // a frame anywhere near it means the window froze for it. ⚠On OpenGL it does, on purpose:
            // there the compile runs on the render thread (`compile_custom_async` returns `None`,
            // as a worker holding the GL context lock for seconds crashed the app on Eris), so a
            // long gap is reported, not failed.
            let gap = ut.max_gap_ms;
            let gl = self.render_state.as_ref().is_some_and(|rs| rs.adapter.get_info().backend == eframe::wgpu::Backend::Gl);
            checks.push(Check {
                name: "no frame froze for the compile".into(),
                verdict: match (gap < 300.0, gl) {
                    (true, _) => Verdict::Pass,
                    (false, true) => Verdict::Warn,
                    (false, false) => Verdict::Fail,
                },
                detail: format!(
                    "longest frame gap {gap:.0} ms (a render-thread compile is ~800){}",
                    if gl { "; OpenGL compiles on the render thread" } else { "" }
                ),
            });
            // ⭐And the PICTURE is the new formula's. The two checks above passed on a frame that
            // still showed the `formula` step's z³ − 0.5z + c: the chunk walk's signature did not
            // cover the formula, so at the same home view the finished walk of the earlier formula
            // was resumed, not redone. Compared on the band right of the dialog, which covers the
            // left side of both screenshots. Measured: 0.0 for the stale frame (the same texture),
            // 5.4 for z⁴ − 0.3125z + c against it.
            let earlier = ut.results.iter().rev().find(|r| r.name == "formula");
            let d = earlier.map_or(255.0, |r| fp_distance(&r.mid_fp, &mid_fp));
            checks.push(Check {
                name: "the view shows the new formula".into(),
                verdict: if earlier.is_some() && d > 1.5 { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "picture differs from the z³ step's by {d:.1} (mean luma, middle band){}",
                    if earlier.is_none() { " — no z³ step to compare" } else { "" }
                ),
            });
        }

        let mut mode = None;
        let mut eff_iter = None;
        let mut orbit_len = None;
        let mut precision = None;
        let mut mag_log10 = None;
        let mut frame_ms = None;
        if let StepKind::Live(v) = &step.kind {
            let got = RenderMode::from_u32(self.perf.last_mode);
            mode = Some(format!("{got:?}"));
            eff_iter = Some(self.perf.last_eff_iter);
            orbit_len = Some(self.perf.last_orbit_len);
            precision = Some(self.perf.last_precision);
            mag_log10 = Some(self.viewport.log2_magnification() / std::f64::consts::LOG2_10);
            frame_ms = Some(self.perf.frame_ms);

            // The mode the app chose must match the mode this depth band exists to exercise — in the
            // df32 band, floatexp wherever the live view runs the band with BLA (`band_bla`,
            // `BAND_FLOATEXP`). The blank-frame rule above still reads the band as shallow.
            let want = if v.expect == RenderMode::Df32Pert && self.band_bla(self.fractal, false) { RenderMode::Floatexp } else { v.expect };
            if got == want {
                checks.push(pass("render mode matches depth", format!("{got:?}")));
            } else {
                checks.push(Check {
                    name: "render mode matches depth".into(),
                    verdict: Verdict::Fail,
                    detail: format!("expected {want:?}, got {got:?}"),
                });
            }
            // A real iterate must have run. Perturbation modes build a reference orbit
            // (orbit_len > 0); Direct has none by design, so its absence is expected there.
            if v.expect == RenderMode::Direct {
                checks.push(pass("live iterate ran", "direct path — no reference orbit".into()));
            } else if self.perf.last_orbit_len > 0 {
                checks.push(pass("live iterate ran", format!("orbit_len {}", self.perf.last_orbit_len)));
            } else {
                checks.push(Check {
                    name: "live iterate ran".into(),
                    verdict: Verdict::Warn,
                    detail: "no reference orbit recorded within the settle window".into(),
                });
            }
        }

        // ---- layout invariants (checklist step 5) ----
        // The regions must exist, occupy real area, sit inside the window, and not overlap. These
        // hold on EVERY step, including the ones that open a dialog over the view, so a dialog
        // that pushed a panel off the window would be caught wherever it happened.
        let win = self.perf.layout;
        let regions = win.present();
        let screen = win.window;
        let mut layout_problems: Vec<String> = Vec::new();
        for (n, r) in &regions {
            if r.width() <= 1.0 || r.height() <= 1.0 {
                layout_problems.push(format!("{n} has no area ({:.0}x{:.0})", r.width(), r.height()));
            }
            if let Some(sc) = screen {
                // A half-pixel of slack: panel rects are laid out in points and rounded.
                if r.min.x < sc.min.x - 0.5
                    || r.min.y < sc.min.y - 0.5
                    || r.max.x > sc.max.x + 0.5
                    || r.max.y > sc.max.y + 0.5
                {
                    layout_problems.push(format!(
                        "{n} spills outside the window ({:.1}..{:.1} x {:.1}..{:.1} in {:.0}x{:.0})",
                        r.min.x,
                        r.max.x,
                        r.min.y,
                        r.max.y,
                        sc.width(),
                        sc.height()
                    ));
                }
            }
        }
        for i in 0..regions.len() {
            for j in (i + 1)..regions.len() {
                let (a, b) = (regions[i].1, regions[j].1);
                let overlap = a.intersect(b);
                if overlap.width() > 0.5 && overlap.height() > 0.5 {
                    layout_problems.push(format!("{} overlaps {}", regions[i].0, regions[j].0));
                }
            }
        }
        // The two that must ALWAYS be there. The control panel is toggleable and the top bar can
        // be suppressed in fullscreen, so their absence is not automatically a fault — but a
        // window with no canvas or no status bar is.
        for must in ["central", "status bar"] {
            if !regions.iter().any(|(n, _)| *n == must) {
                layout_problems.push(format!("{must} did not draw"));
            }
        }
        if layout_problems.is_empty() {
            checks.push(pass(
                "layout-regions",
                format!(
                    "{} regions, none overlapping: {}",
                    regions.len(),
                    regions
                        .iter()
                        .map(|(n, r)| format!("{n} {:.0}x{:.0}", r.width(), r.height()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        } else {
            checks.push(Check {
                name: "layout-regions".into(),
                verdict: Verdict::Fail,
                detail: layout_problems.join("; "),
            });
        }

        // ---- status-bar readouts (checklist step 8) ----
        // Read from what the bar actually DREW this frame, not rebuilt here: a check that
        // re-derives the strings it is validating agrees with itself whatever the bar shows.
        let texts = &self.perf.status_bar_texts;
        let find = |prefix: &str| texts.iter().find(|t| t.trim_start().starts_with(prefix));
        // The readouts' words as the language in use writes them (the walk may run translated).
        let spaced = |word: String| format!("{word} ");
        let (center, cursor, zoom, iter, period) =
            (spaced(tr!(status_center)), spaced(tr!(status_cursor)), tr!(status_zoom), spaced(tr!(status_iter)), spaced(tr!(status_period)));
        let (scale, gen, pop, order, drawn) =
            (spaced(tr!(status_scale)), spaced(tr!(status_generation)), spaced(tr!(status_population)), spaced(tr!(status_order)), spaced(tr!(status_drawn)));
        let mut sb_problems: Vec<String> = Vec::new();
        // `period ` is the ambient minibrot-period slot: always drawn (transparent when no period
        // applies), so its RESERVED presence is itself the reflow invariant to assert — the harness
        // has no pointer or M-key, so it is exercised in exactly that empty-but-present state.
        // A Life universe has its own three readouts in the zoom / iteration / period slots.
        let life_bar = self.fractal == crate::FractalKind::Life;
        let wants: [&str; 5] = if life_bar {
            [&center, &cursor, &scale, &gen, &pop]
        } else if self.fractal == crate::FractalKind::LSystem {
            [&center, &cursor, &zoom, &order, &drawn]
        } else {
            [&center, &cursor, &zoom, &iter, &period]
        };
        for want in wants {
            if find(want).is_none() {
                sb_problems.push(format!("no {want:?} readout"));
            }
        }
        // The center is two coordinates. It is never absent — unlike the cursor, which reads `—`
        // when the pointer is off the canvas, and legitimately does here (the harness has no
        // pointer): what matters for that one is that its RESERVED FIELD is still drawn, since
        // the field appearing and disappearing is what wrapped the bar in the field report.
        if let Some(c) = find(&center) {
            if !c.contains(',') || c.trim_end().ends_with(',') {
                sb_problems.push(format!("center readout is incomplete: {c:?}"));
            }
        }
        if let Some(c) = find(&cursor) {
            if c.len() < 40 {
                sb_problems.push(format!("cursor field is not reserved at its full width: {c:?}"));
            }
        }
        // Zoom and iteration must be numbers, and the iteration count must be a real budget.
        let num = |t: &str| -> Option<f64> {
            let digits: String = t
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == ' ')
                .filter(|c| *c != ',' && *c != ' ')
                .collect();
            digits.parse().ok()
        };
        if life_bar {
            for want in [&gen, &pop] {
                if find(want).and_then(|t| num(t)).is_none() {
                    sb_problems.push(format!("{want:?} does not read as a number"));
                }
            }
        } else if self.fractal == crate::FractalKind::LSystem {
            // A drawing has no iteration count: its zoom, order and what it drew.
            for want in [&zoom, &order, &drawn] {
                if find(want).and_then(|t| num(t)).is_none() {
                    sb_problems.push(format!("{want:?} does not read as a number"));
                }
            }
        } else {
            match find(&zoom).and_then(|t| num(t)) {
                Some(z) if z > 0.0 => {}
                other => sb_problems.push(format!("zoom does not read as a number: {other:?}")),
            }
            match find(&iter).and_then(|t| num(t)) {
                Some(i) if i >= 1.0 => {}
                other => sb_problems.push(format!("iteration count does not read as a number: {other:?}")),
            }
        }
        if sb_problems.is_empty() {
            checks.push(pass("status-bar-populated", format!("{} readouts, all parse", texts.len())));
        } else {
            checks.push(Check {
                name: "status-bar-populated".into(),
                verdict: Verdict::Fail,
                detail: sb_problems.join("; "),
            });
        }

        // ---- the Performance readout (checklist step 67) ----
        // Only on a live step: these are measurements of a render, and on a dialog screen an
        // empty value is the truth rather than a fault.
        if is_live {
            let p = &self.perf;
            let mut perf_problems: Vec<String> = Vec::new();
            if !(p.frame_ms.is_finite() && p.frame_ms > 0.0) {
                perf_problems.push(format!("frame time {:.3}ms", p.frame_ms));
            }
            if !(p.cpu_ms.is_finite() && p.cpu_ms >= 0.0) {
                perf_problems.push(format!("cpu time {:.3}ms", p.cpu_ms));
            }
            if p.last_eff_iter == 0 {
                perf_problems.push("effective iterations 0".into());
            }
            if p.last_precision < 64 {
                perf_problems.push(format!("precision {} bits", p.last_precision));
            }
            if RenderMode::from_u32(p.last_mode) != RenderMode::Direct && p.last_orbit_len == 0 {
                perf_problems.push("orbit length 0 in a perturbation mode".into());
            }
            if perf_problems.is_empty() {
                checks.push(pass(
                    "perf-fields-populated",
                    format!(
                        "frame {:.1}ms, cpu {:.1}ms, eff_iter {}, precision {}b, orbit {}",
                        p.frame_ms, p.cpu_ms, p.last_eff_iter, p.last_precision, p.last_orbit_len
                    ),
                ));
            } else {
                checks.push(Check {
                    name: "perf-fields-populated".into(),
                    verdict: Verdict::Fail,
                    detail: perf_problems.join("; "),
                });
            }
        }

        // ---- switching formula in the dual view actually redraws the pane (steps 45-46) ----
        //
        // FIELD REPORT (2026-08-30): in dual view, picking a different formula left the LEFT pane
        // drawing the previous one — the dropdown, the panel heading and the minimap all updated,
        // the pane did not. A differential is the whole check: the two formulas are rendered at
        // their own default centers, so a working app cannot produce the same picture twice.
        if matches!(step.kind, StepKind::Screen(Screen::DualFormulaB)) {
            let before = ut.results.last().filter(|r| r.name == "dual-formula-a");
            match before {
                Some(a) => {
                    let d = fp_distance(&a.left_fp, &left_fp);
                    // Both frames must be non-flat as well, or "they differ" would be satisfied by
                    // one of them being blank — which is a different bug wearing this one's hat.
                    let both_real = luma_stddev >= 3.0 && a.luma_stddev >= 3.0;
                    if d >= 8.0 && both_real {
                        checks.push(pass(
                            "dual-formula-switch-redraws",
                            format!("left pane changed: meanD {d:.1} between the two formulas"),
                        ));
                    } else {
                        checks.push(Check {
                            name: "dual-formula-switch-redraws".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "left pane meanD {d:.1} after switching formula in dual view \
                                 (stddev {:.1} then {luma_stddev:.1}) — the pane is showing the \
                                 previous formula",
                                a.luma_stddev
                            ),
                        });
                    }
                }
                None => checks.push(Check {
                    name: "dual-formula-switch-redraws".into(),
                    verdict: precondition_verdict(),
                    detail: "no preceding dual-formula-a step to compare against".into(),
                }),
            }
        }

        // ---- a second pane closed while its pass is out starves nothing (2026-11-30) ----
        // Its reading never arrives, and the check for lost readings went on counting from its pass:
        // the wall-clock fallback turned on 30 frames later, and again after every reading of the
        // first view (35 times in 8 s on PLUTO's RTX 3070).
        if let StepKind::Screen(sc @ (Screen::DualCloseMidPass | Screen::DualReopen)) = step.kind {
            checks.push(self.uitest_closed_pane_check(matches!(sc, Screen::DualReopen), ut));
        }

        // ---- the explorer's solve-and-jump actually lands on the point (user feature) ----
        //
        // The step drove the REAL path: gallery generation, selecting the first entry (the
        // antenna tip, c = −2 — the one Misiurewicz point with an exact closed form), a
        // Newton solve at the asked depth, and the navigation. The check pins the viewport
        // the walk ended on: center at −2+0i to a millionth of the view width, depth 1e6×.
        if matches!(step.kind, StepKind::Screen(Screen::MisiurewiczJump)) {
            let (cx, cy) = self.viewport.center_f64();
            let l2 = self.viewport.log2_magnification();
            let want_l2 = 1.0e6f64.log2();
            let pos_ok = (cx + 2.0).abs() < 1.0e-6 && cy.abs() < 1.0e-6;
            let depth_ok = (l2 - want_l2).abs() < 0.01;
            if pos_ok && depth_ok {
                checks.push(pass(
                    "misiurewicz-jump-lands",
                    format!("landed on the antenna tip: center ({cx:.9}, {cy:.9}), {l2:.2} oct"),
                ));
            } else {
                checks.push(Check {
                    name: "misiurewicz-jump-lands".into(),
                    verdict: Verdict::Fail,
                    detail: format!(
                        "expected the antenna tip (−2, 0) at 1e6× — got ({cx:.9}, {cy:.9}) at                          {l2:.2} oct (want {want_l2:.2}); the jump landed {}; during the step {} wheel events and {} presses",
                        self.misi.landed.as_ref().map_or("never".to_string(), |(n, d)| format!("on {n} at {d:.2} oct")),
                        ut.input_seen[0],
                        ut.input_seen[1]
                    ),
                });
            }
        }

        // ---- panning from the minimap must actually redraw (field report 2026-08-30) ----
        if matches!(step.kind, StepKind::Screen(Screen::MinimapPanVerify)) {
            let panned = ut.results.last().filter(|r| r.name == "minimap-pan");
            match panned {
                Some(a) => {
                    let d = fp_distance(&a.left_fp, &left_fp);
                    // ⭐ANTI-VACUITY FIRST. The bug needs a tiled settle to have been in force;
                    // without one there is no grid to hold a stale tile, and "the frames match"
                    // is true for a reason that has nothing to do with the defect.
                    if !a.tiled {
                        checks.push(Check {
                            name: "minimap-pan-redraws".into(),
                            verdict: Verdict::Warn,
                            detail: format!(
                                "no settle grid was in force at the pan (meanD {d:.1}) — this run \
                                 did not exercise the defect, so its pass means nothing"
                            ),
                        });
                    // Threshold calibrated on samples, after the noise was removed at its source
                    // rather than absorbed by widening the gate:
                    //   fixed:  0.0, 1.0, 1.0, 2.2        broken: 40.1, 43.0
                    // A 20x separation, so 9.5 is nowhere near either population. ⚠Getting there
                    // took two goes — at the reporter's 400,000 iterations the settle could not
                    // finish inside the step's cap, the capture raced it, and the same build read
                    // 2.8, 3.1, 6.6 and 14.6. The lesson is the one the gate itself embodies: when
                    // a differential is noisy, quiet the measurement; never raise the threshold
                    // until the check can no longer fail.
                    } else if d <= 9.5 && luma_stddev >= 3.0 {
                        checks.push(pass(
                            "minimap-pan-redraws",
                            format!("panned frame matches an honest re-render (meanD {d:.1}, tiled)"),
                        ));
                    } else {
                        checks.push(Check {
                            name: "minimap-pan-redraws".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "panning from the minimap left a stale frame: meanD {d:.1} against \
                                 an honest re-render of the SAME view (stddev {luma_stddev:.1}); the \
                                 palette map (window, cycle, offset, curve) {:?} at the pan, {:?} here",
                                a.palette_map,
                                (self.live_norm_window(0), self.export_map(false).cycle, self.export_map(false).offset, self.export_map(false).mode)
                            ),
                        });
                    }
                }
                None => checks.push(Check {
                    name: "minimap-pan-redraws".into(),
                    verdict: precondition_verdict(),
                    detail: "no preceding minimap-pan step to compare against".into(),
                }),
            }
        }

        // ---- a pan drag over a direct view's tiles iterates frames sized for it (2026-11-13) ----
        if matches!(step.kind, StepKind::Screen(Screen::PanDrag)) {
            let (recs, _, lost) = crate::diag::frame_record::since(ut.pan_rec_from);
            // The precondition at the drag itself: view 0's last frame before the button went down
            // was tiled (a grid in force), not just the base step's capture.
            let base_tiled = recs
                .iter()
                .filter(|r| r.view == 0)
                .take_while(|r| !r.in_primary_down)
                .last()
                .map(|r| r.tiled);
            let motion = crate::render::frame_plan::FrameKind::Motion.code();
            // ⚠The DRAG's frames: the button held, the view moving. Interacting alone counted the
            // frames a view change leaves moving, and passed a run whose pointer never arrived.
            let drag: Vec<_> = recs
                .iter()
                .filter(|r| r.view == 0 && r.in_primary_down && r.interacting && r.frame_kind == motion)
                .collect();
            // An iterating drag frame planned against the held texture's unbounded budget, or
            // carrying more than its admission (past the 16-pixel floor every shrink keeps).
            let unbounded = drag.iter().filter(|r| r.tdr_steps == u64::MAX).count();
            let floor = |r: &crate::diag::frame_record::FrameRecord| {
                16u64 * 16 * (r.ss.max(1) as u64).pow(2) * (r.gpu_iter.max(1) as u64)
            };
            let over = drag.iter().filter(|r| r.nominal_steps > (r.admitted + r.admitted / 20).max(floor(r))).count();
            let worst = drag.iter().max_by_key(|r| r.nominal_steps);
            let detail = format!(
                "{} drag frames (records lost {lost}): {unbounded} planned unbounded, {over} over their admission; \
                 the largest {} at {}x{} (admitted {:.3e}); a grid in force at the press: {base_tiled:?}",
                drag.len(),
                worst.map_or("none".into(), |r| format!("{:.3e} steps", r.nominal_steps as f64)),
                worst.map_or(0, |r| r.res_w),
                worst.map_or(0, |r| r.res_h),
                worst.map_or(0.0, |r| r.admitted as f64),
            );
            checks.push(if base_tiled != Some(true) {
                // ⭐ANTI-VACUITY: without a grid the held texture's budget is bounded, and the drag
                // proves nothing (the minimap check's lesson).
                Check {
                    name: "pan-drag-bounded".into(),
                    verdict: Verdict::Warn,
                    detail: format!("no settle grid before the drag, so it did not exercise the defect: {detail}"),
                }
            } else if drag.len() < 3 {
                Check { name: "pan-drag-bounded".into(), verdict: Verdict::Fail, detail: format!("the drag did not move the view: {detail}") }
            } else if unbounded > 0 || over > 0 {
                Check { name: "pan-drag-bounded".into(), verdict: Verdict::Fail, detail }
            } else {
                pass("pan-drag-bounded", detail)
            });
        }

        // ---- turning on the stripe tail over a settled view redraws it (coloring plan A4) ----
        if matches!(step.kind, StepKind::Screen(Screen::StripeTailOn)) {
            let find = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
            match (find("stripe-tail-off"), find("stripe-tail-toggle")) {
                (Some(off), Some(toggled)) => {
                    // The toggled frame against an honest tail-on render of the same view, and the
                    // tail-off frame against it (how much the tail changes this view at all).
                    let stale = fp_distance(&toggled.left_fp, &left_fp);
                    let effect = fp_distance(&off.left_fp, &left_fp);
                    let real = luma_stddev >= 3.0 && off.luma_stddev >= 3.0;
                    // Reported, not required: the frame stayed stale WITH a settle grid in force
                    // too (2026-11-08, both runs tiled), so the app's key re-arming the grid did
                    // not cover it, and the check holds either way.
                    let grid = if toggled.tiled { "tiled" } else { "untiled" };
                    // ⭐ANTI-VACUITY: a view the tail barely changes cannot show a stale frame.
                    if effect < 8.0 || !real {
                        checks.push(Check {
                            name: "stripe-tail-redraws".into(),
                            verdict: Verdict::Warn,
                            detail: format!(
                                "the tail changes this view too little to tell (meanD {effect:.1}, \
                                 stddev {luma_stddev:.1}) — this run proves nothing"
                            ),
                        });
                    } else if stale <= STRIPE_TAIL_STALE_MAX {
                        checks.push(pass(
                            "stripe-tail-redraws",
                            format!(
                                "the toggled frame matches an honest re-render (meanD {stale:.1}; the \
                                 tail itself moves the view by {effect:.1}, {grid})"
                            ),
                        ));
                    } else {
                        checks.push(Check {
                            name: "stripe-tail-redraws".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "turning on the stripe tail left a stale frame: meanD {stale:.1} \
                                 against an honest re-render of the SAME view (the tail moves it by \
                                 {effect:.1}, {grid})"
                            ),
                        });
                    }
                }
                _ => checks.push(Check {
                    name: "stripe-tail-redraws".into(),
                    verdict: precondition_verdict(),
                    detail: "no stripe-tail-off and stripe-tail-toggle steps to compare against".into(),
                }),
            }
        }

        // ---- Smooth to Distance recolors the settled view correctly (coloring plan B2) ----
        if matches!(step.kind, StepKind::Screen(Screen::DistanceRecolorOn)) {
            let find = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
            match (find("distance-recolor-smooth"), find("distance-recolor-switch")) {
                (Some(smooth), Some(switched)) => {
                    let stale = fp_distance(&switched.left_fp, &left_fp);
                    let effect = fp_distance(&smooth.left_fp, &left_fp);
                    let real = luma_stddev >= 3.0 && smooth.luma_stddev >= 3.0;
                    let grid = if switched.tiled { "tiled" } else { "untiled" };
                    // ⭐ANTI-VACUITY: Distance must look unlike Smooth here, or a frame left as it
                    // was would pass.
                    if effect < 8.0 || !real {
                        checks.push(Check {
                            name: "distance-recolors".into(),
                            verdict: Verdict::Warn,
                            detail: format!(
                                "Distance and Smooth look too alike here to tell (meanD {effect:.1}, \
                                 stddev {luma_stddev:.1}) — this run proves nothing"
                            ),
                        });
                    } else if stale <= STRIPE_TAIL_STALE_MAX {
                        checks.push(pass(
                            "distance-recolors",
                            format!(
                                "the switched frame matches an honest Distance render (meanD {stale:.1}; \
                                 Smooth differs by {effect:.1}, {grid})"
                            ),
                        ));
                    } else {
                        checks.push(Check {
                            name: "distance-recolors".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "switching Smooth to Distance left a wrong frame: meanD {stale:.1} \
                                 against an honest Distance render of the SAME view (Smooth differs \
                                 by {effect:.1}, {grid})"
                            ),
                        });
                    }
                }
                _ => checks.push(Check {
                    name: "distance-recolors".into(),
                    verdict: precondition_verdict(),
                    detail: "no distance-recolor-smooth and distance-recolor-switch steps to compare against".into(),
                }),
            }
        }

        // ---- Distance to the fringe recolors (coloring plan C9) ----
        if matches!(step.kind, StepKind::Screen(Screen::FringeRecolors)) {
            checks.push(match ut.results.iter().rev().find(|r| r.name == "distance-recolor-on") {
                Some(before) => {
                    // Passes the switch caused: none, both methods color from the main lane.
                    let ran = passes_since(ran_why, before.ran_why);
                    // ANTI-VACUITY: the fringe must look unlike Distance here.
                    let effect = fp_distance(&before.left_fp, &left_fp);
                    let ok = ran == 0 && effect >= 8.0 && luma_stddev >= 3.0;
                    Check {
                        name: "fringe-recolors".into(),
                        verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                        detail: format!(
                            "passes the switch caused {ran}; the frame {effect:.1} from Distance's (meanD), stddev {luma_stddev:.1}; \
                             the method on screen {:?}",
                            self.shown_method()
                        ),
                    }
                }
                None => Check {
                    name: "fringe-recolors".into(),
                    verdict: precondition_verdict(),
                    detail: "no distance-recolor-on step to compare against".into(),
                },
            });
        }

        // ---- a deep switch to the trap recolors, with the trap shape set now (coloring plan B3) ----
        if matches!(step.kind, StepKind::Screen(Screen::TrapRecolorPoint)) {
            let find = |n: &str| ut.results.iter().rev().find(|r| r.name == n);
            match (find("trap-recolor-stripe"), find("trap-recolor-switch"), find("trap-recolor-on")) {
                (Some(stripe), Some(switched), Some(honest)) => {
                    let stale = fp_distance(&switched.left_fp, &honest.left_fp);
                    let effect = fp_distance(&stripe.left_fp, &honest.left_fp);
                    // The control: the honest POINT render (this step) against the honest cross one.
                    let control = fp_distance(&left_fp, &honest.left_fp);
                    let grid = if switched.tiled { "tiled" } else { "untiled" };
                    // ⭐ANTI-VACUITY: the trap must look unlike Stripe, and the old shape unlike the
                    // new one, or a frame left as it was, or a lane left for the point, would pass.
                    if effect < 8.0 || control < 8.0 {
                        checks.push(Check {
                            name: "trap-recolors".into(),
                            verdict: Verdict::Warn,
                            detail: format!(
                                "too alike here to tell: Stripe vs the cross trap meanD {effect:.1}, the \
                                 point trap vs the cross {control:.1} — this run proves nothing"
                            ),
                        });
                    } else if stale <= STRIPE_TAIL_STALE_MAX {
                        checks.push(pass(
                            "trap-recolors",
                            format!(
                                "the switched frame matches an honest cross-trap render (meanD {stale:.1}; \
                                 Stripe differs by {effect:.1}, the point trap by {control:.1}, {grid})"
                            ),
                        ));
                    } else {
                        checks.push(Check {
                            name: "trap-recolors".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "a deep switch from Stripe to the trap, after the shape changed under \
                                 Stripe, left a wrong frame: meanD {stale:.1} against an honest cross-trap \
                                 render of the SAME view (Stripe differs by {effect:.1}, the point trap by \
                                 {control:.1}, {grid})"
                            ),
                        });
                    }
                }
                _ => checks.push(Check {
                    name: "trap-recolors".into(),
                    verdict: precondition_verdict(),
                    detail: "no trap-recolor-stripe, -switch and -on steps to compare against".into(),
                }),
            }
        }

        // ---- what colors the inside of the set (coloring plan B5) ----
        if let StepKind::Screen(
            sc @ (Screen::InsideColor
            | Screen::InsideTrap
            | Screen::InsidePalette
            | Screen::InsideFit
            | Screen::InsideSolidUnderTrap
            | Screen::InsidePaletteBrowser
            | Screen::InsideShape),
        ) = step.kind
        {
            self.uitest_inside_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- a Julia set's inside colored by its basins (coloring plan D4) ----
        if let StepKind::Screen(sc @ (Screen::Basin | Screen::BasinPlane)) = step.kind {
            self.uitest_basin_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the inside by its period (coloring plan D3) ----
        if let StepKind::Screen(
            sc @ (Screen::Period | Screen::PeriodTrap | Screen::PeriodDistance),
        ) = step.kind
        {
            self.uitest_period_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the dual view's Julia pane on the set's map (coloring plan C11) ----
        if let StepKind::Screen(sc @ (Screen::JuliaLinkedOff | Screen::JuliaLinked | Screen::JuliaLinkedFit)) = step.kind {
            self.uitest_julia_link_checks(sc, image, &mut checks);
        }

        // ---- a double-click on a slider's track resets it (user, 2026-11-20) ----
        if let StepKind::Screen(sc @ (Screen::SliderClick | Screen::SliderDoubleClick)) = step.kind {
            let v = self.coloring.cycle;
            let d = fractadyne_state::ColoringSpec::default().cycle;
            let (name, ok) = if matches!(sc, Screen::SliderClick) {
                // Near the track's left end: well below both the 0.6 it started at and the default.
                ("a click on the Cycle slider's track sets it there (control)", v < 0.15)
            } else {
                ("a double-click on the Cycle slider's track resets it", v == d)
            };
            checks.push(Check {
                name: name.into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "Cycle {v} (it was {UITEST_SLIDER_FROM}; a new session's {d}); the slider at {:?}; {} pointer events left; presses (P) and releases (R) fed at {}",
                    self.perf.layout.cycle_slider,
                    self.harness.uitest_pointer.len(),
                    self.harness
                        .uitest_slider_times
                        .iter()
                        .map(|(down, t)| format!("{}{t:.3}", if *down { "P" } else { "R" }))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            });
        }

        // ---- the relief light's dial (user, 2026-11-22) ----
        if let StepKind::Screen(sc @ (Screen::LightDialDrag | Screen::LightDialDoubleClick)) = step.kind {
            let a = self.effects.light_angle;
            let (name, want) = if matches!(sc, Screen::LightDialDrag) {
                ("a press on the light's dial and a drag to its top light the picture from the top (90 degrees)", 90.0)
            } else {
                ("a double-click on the light's dial resets the light angle", fractadyne_state::ColoringSpec::default().light_angle)
            };
            checks.push(Check {
                name: name.into(),
                // Degrees since 2026-11-28 (the panel's unit), within the 1e-3 rad the check had.
                verdict: if (a - want).abs() < 0.06 { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "light angle {a:.3} degrees (want {want:.3}); the dial at {:?}; {} pointer events left; {} frames waited for the dial to stay put",
                    self.perf.layout.light_dial,
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- the masses' markers (design/masses.md §15) ----
        if let StepKind::Screen(
            sc @ (Screen::MassMarkerDrag
            | Screen::MassMarkerDragTurned
            | Screen::MassMarkerDragDeep),
        ) = step.kind
        {
            let deep = matches!(sc, Screen::MassMarkerDragDeep);
            let turned = matches!(sc, Screen::MassMarkerDragTurned);
            let vp = &self.viewport;
            let (_, (x1, y1)) = MASS_DRAG;
            let release = (f64::from(x1) * vp.width_px, f64::from(y1) * vp.height_px);
            let off = self
                .masses
                .as_ref()
                .and_then(|m| m.list().first().copied())
                .map(|m| {
                    let (x, y) = vp.pixel_of_f64((m.x, m.y));
                    (x - release.0).hypot(y - release.1)
                });
            let still = ut.turned_before.as_ref().is_some_and(|b| {
                b.center_x == vp.center_x
                    && b.center_y == vp.center_y
                    && b.units_per_pixel == vp.units_per_pixel
                    && b.rotation == vp.rotation
                    && turned == (vp.rotation != 0.0)
            });
            // The arithmetic the step means to drag in, asked, not assumed.
            let direct = self
                .live_render_mode(self.fractal, false, vp.magnification())
                .is_direct();
            let left = self.harness.uitest_pointer.len();
            let held = self.pointer.mass_drag.is_some();
            // The view's size its mass was placed by, against the one pressed (`MassMarkerBase`).
            let placed_by = ut.turned_before.as_ref().map_or_else(
                || "?".to_string(),
                |b| format!("{}x{}", b.width_px, b.height_px),
            );
            checks.push(Check {
                name: if deep {
                    "a mass's marker dragged past direct arithmetic puts the mass under the release, the view still".into()
                } else if turned {
                    "a mass's marker dragged on a turned view puts the mass under the release, the view still".into()
                } else {
                    "a mass's marker dragged puts the mass under the release, the view still".into()
                },
                verdict: if off.is_some_and(|o| o < 1.5) && still && direct != deep && left == 0 && !held { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "{:.3e}x, {}: the mass {} px from the release at ({:.1}, {:.1}); the view stayed put: {still}; {left} pointer events left; a drag still held: {held}; the view {placed_by} px as its mass was placed, {}x{} now",
                    vp.magnification(),
                    if direct { "direct" } else { "perturbation" },
                    off.map_or_else(|| "none (no mass)".to_string(), |o| format!("{o:.2}")),
                    release.0,
                    release.1,
                    vp.width_px,
                    vp.height_px
                ),
            });
        }

        // ---- the mirrors and lenses (design/optics.md step 6) ----
        if let StepKind::Screen(
            sc @ (Screen::ElementDrag
            | Screen::ElementDragEnd
            | Screen::ElementDragShape
            | Screen::ElementDragDeep),
        ) = step.kind
        {
            checks.push(self.uitest_element_drag_check(sc, ut));
        }

        // ---- the masses in orbit (design/masses.md §18) ----
        if let StepKind::Screen(
            sc @ (Screen::MassMotionEight | Screen::MassMotionPlay | Screen::MassMotionDrag),
        ) = step.kind
        {
            self.uitest_mass_motion_checks(sc, ut, &mut checks);
        }
        if let StepKind::Screen(Screen::MassTrailComet) = step.kind {
            checks.push(self.uitest_mass_trail_check(image));
        }
        if let StepKind::Screen(Screen::MassTourMarkers) = step.kind {
            let rect = self.uitest_view_rect_px().map(f64::from);
            checks.push(self.uitest_mass_tour_check(image, "", rect, &self.viewport));
            checks.push(self.uitest_mass_tour_grid_check(image));
        }
        if let StepKind::Screen(sc @ (Screen::MassTourOrbits | Screen::MassOrbitCursor)) = step.kind {
            checks.push(self.uitest_mass_orbit_checks(sc, image));
        }
        if let StepKind::Screen(Screen::ElementOrbitCursor) = step.kind {
            checks.push(self.uitest_element_orbit_check(image));
        }
        if let StepKind::Screen(Screen::MassTourDual) = step.kind {
            let panes = self.perf.layout.dual_panes.zip(self.perf.layout.window);
            let turned = self.viewport.rotation == MASS_TURN;
            match panes.filter(|_| self.dual && turned) {
                Some((panes, win)) => {
                    let ppp = image.size[0] as f64 / f64::from(win.width().max(1.0));
                    let views = [&self.viewport, &self.julia_viewport];
                    for (i, name) in [", the set's pane", ", the Julia set's pane"]
                        .iter()
                        .enumerate()
                    {
                        let p = panes[i];
                        let rect =
                            [p.min.x, p.min.y, p.width(), p.height()].map(|v| f64::from(v) * ppp);
                        checks.push(self.uitest_mass_tour_check(image, name, rect, views[i]));
                    }
                }
                None => checks.push(Check {
                    name: "a playing tour marks its masses in both panes".into(),
                    verdict: Verdict::Fail,
                    detail: format!("dual view: {}; turned: {turned}", self.dual),
                }),
            }
        }

        // ---- the palette anti-aliased (coloring plan C8) ----
        if let StepKind::Screen(Screen::PaletteAdjust) = step.kind {
            self.uitest_palette_adjust_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        // ---- Blend in OKLab (coloring plan C7) ----
        if let StepKind::Screen(Screen::PaletteOklab) = step.kind {
            self.uitest_palette_oklab_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        if let StepKind::Screen(Screen::PaletteAa) = step.kind {
            self.uitest_palette_aa_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the palette map's curve, wrap and steps (coloring plan C2) ----
        if let StepKind::Screen(sc @ (Screen::PaletteScale | Screen::PaletteWrapSteps)) = step.kind {
            self.uitest_palette_scale_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        // ---- Equalize colors (coloring plan C6) ----
        if let StepKind::Screen(Screen::Equalize) = step.kind {
            self.uitest_equalize_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        // ...for the orbit trap's fitted values (C6c).
        if let StepKind::Screen(Screen::TrapFit) = step.kind {
            self.uitest_trap_fit_checks(&mut checks);
        }
        if let StepKind::Screen(Screen::EqualizeTrap) = step.kind {
            self.uitest_equalize_trap_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        if let StepKind::Screen(Screen::TrapShapeStar) = step.kind {
            self.uitest_trap_shape_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapSinePhase) = step.kind {
            self.uitest_trap_phase_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapSquareWave) = step.kind {
            self.uitest_trap_harmonics_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapSineHarmonics) = step.kind {
            self.uitest_trap_sine_harmonics_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapWaveShape(shape, kind)) = step.kind {
            self.uitest_trap_wave_shape_checks(shape, kind, ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapPhaseAnimating) = step.kind {
            self.uitest_trap_phase_animating_checks(ut, &mut checks);
        }
        if let StepKind::Screen(Screen::AnimationSpeeds) = step.kind {
            self.uitest_animation_speeds_checks(&mut checks);
        }
        if let StepKind::Screen(
            s @ (Screen::MassesFolded | Screen::MassesPickMarker | Screen::MassesPickHeader | Screen::MassesFoldHeader),
        ) = step.kind
        {
            self.uitest_masses_pick_checks(s, ut, &mut checks);
        }
        // Stage A3: the click on its title opened the menu, whose items the bar drew this frame.
        if let StepKind::Screen(Screen::Menu(i)) = step.kind {
            let open = self.perf.layout.menu_open;
            let left = self.harness.uitest_pointer.len();
            checks.push(Check {
                name: "the-menu-opens".into(),
                verdict: if open == Some(i) && left == 0 { Verdict::Pass } else { Verdict::Fail },
                detail: format!("drawn: menu {open:?} of 0..6, want {i}; pointer events not yet fed: {left}"),
            });
        }
        // ...and an item drawn from the table, clicked, did what its command does: a switch switched
        // and its menu stayed open; a command ran and its menu closed.
        if let StepKind::Screen(s @ (Screen::MenuSwitch | Screen::MenuCommand)) = step.kind {
            let open = self.perf.layout.menu_open;
            let left = self.harness.uitest_pointer.len();
            let aimed = self.perf.layout.menu_item.is_some();
            let (name, did, menu_ok) = match s {
                Screen::MenuSwitch => ("a-menu-switch-switches-and-stays-open", self.dialogs.minimap, open == Some(2)),
                _ => ("a-menu-command-runs-and-closes", self.diagnostics.open, open.is_none()),
            };
            checks.push(Check {
                name: name.into(),
                verdict: if aimed && left == 0 && did && menu_ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "the item drawn: {aimed}; did its command: {did}; menu open after: {open:?}; pointer events not yet fed: {left}"
                ),
            });
        }
        if let StepKind::Screen(
            s @ (Screen::AnimatingPause | Screen::AnimatingResume | Screen::AnimatingMasses | Screen::AnimatingLife),
        ) = step.kind
        {
            self.uitest_animating_checks(s, &mut checks);
        }
        if let StepKind::Screen(Screen::TrapShapeOutline) = step.kind {
            self.uitest_trap_outline_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapShapeText) = step.kind {
            self.uitest_trap_text_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::TrapTail) = step.kind {
            self.uitest_trap_tail_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(sc @ (Screen::OrbitShapeArea | Screen::OrbitShapeTail)) = step.kind
        {
            self.uitest_orbit_shape_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        if let StepKind::Screen(Screen::BandTexture) = step.kind {
            self.uitest_band_texture_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(sc @ (Screen::StatLayer | Screen::StatLayerBlend)) = step.kind {
            self.uitest_stat_layer_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }
        if let StepKind::Screen(Screen::StatBump) = step.kind {
            self.uitest_stat_bump_checks(ut, inside_view.as_ref(), &mut checks);
        }
        if let StepKind::Screen(Screen::StatGloss) = step.kind {
            self.uitest_stat_gloss_checks(ut, inside_view.as_ref(), &mut checks);
        }

        // ---- edge shading (coloring plan C3) ----
        if let StepKind::Screen(sc @ (Screen::EdgeShade | Screen::EdgeShadeInside)) = step.kind {
            self.uitest_edge_shade_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- equipotential lines (coloring plan C10) ----
        // ---- a turned view in the window (design/view-rotation.md, R3) ----
        if let StepKind::Screen(sc @ (Screen::FormulaValue | Screen::FormulaValueSections)) = step.kind {
            self.uitest_formula_value_checks(sc, ut, image, &mut checks);
        }
        if let StepKind::Screen(sc @ (Screen::TourValuesHome | Screen::TourValuesDeep)) = step.kind {
            checks.push(self.uitest_tour_values_check(matches!(sc, Screen::TourValuesDeep), ut, image));
        }
        if let StepKind::Screen(sc @ (Screen::FormulaSliderLong | Screen::FormulaSliderDeepLong)) = step.kind {
            checks.push(self.uitest_long_drag_check(matches!(sc, Screen::FormulaSliderDeepLong), ut, image));
        }
        if let StepKind::Screen(Screen::FormulaSliderDeepInside) = step.kind {
            checks.push(self.uitest_inside_drag_check(ut, image));
        }
        if let StepKind::Screen(Screen::FormulaSliderDeepFe) = step.kind {
            checks.push(self.uitest_fe_drag_check(ut, image));
        }
        if let StepKind::Screen(
            sc @ (Screen::FormulaSliderDeepSlow | Screen::FormulaSliderDeepHeld),
        ) = step.kind
        {
            checks.push(self.uitest_held_drag_check(sc, ut, image));
        }
        if let StepKind::Screen(Screen::FormulaSliderDeepDual) = step.kind {
            checks.push(self.uitest_dual_drag_check(ut, image));
        }
        // Stage 3: the value pictures a deep drag or tour put up while the values moved.
        if deep_value_step(&step.kind) {
            checks.push(self.uitest_value_pictures_check(ut));
        }
        if let StepKind::Screen(sc @ (Screen::FormulaSliceFlat | Screen::FormulaSliceParam | Screen::FormulaSliceStart)) = step.kind {
            checks.push(self.uitest_slice_check(sc, image));
        }
        // Turn off extras (stage B11): the checks, and the two pictures the later steps hold theirs
        // against.
        let mut extras_canvas = None;
        if let StepKind::Screen(
            sc @ (Screen::ExtrasPlain
            | Screen::ExtrasOn
            | Screen::ExtrasOff
            | Screen::ExtrasBackOn
            | Screen::ExtrasAnimations
            | Screen::ExtrasLife
            | Screen::ExtrasDropped
            | Screen::ExtrasPalette),
        ) = step.kind
        {
            self.uitest_extras_checks(sc, ut, image, &mut checks);
            let tag = match sc {
                Screen::ExtrasPlain => Some("plain"),
                Screen::ExtrasOn => Some("on"),
                _ => None,
            };
            extras_canvas = tag.and_then(|t| self.uitest_canvas_cells(image, [1, 1]).map(|(size, canvas, _)| (t, size, canvas)));
        }
        let mut slider_base = None;
        let live_export_diff = match step.kind {
            StepKind::Screen(sc @ (Screen::FormulaSliderBase | Screen::FormulaSlider | Screen::FormulaSliderDeepBase | Screen::FormulaSliderDeep)) => {
                let (diff, base) = self.uitest_formula_slider_checks(sc, ut, image, &mut checks);
                slider_base = base;
                diff
            }
            StepKind::Screen(sc @ (Screen::TurnedLiveBase | Screen::TurnedLive | Screen::TurnedDrag | Screen::TurnedClick | Screen::TurnedDial | Screen::TurnedDialReset | Screen::TurnedCtrlDrag | Screen::TurnedKeys | Screen::MisiDiveB)) => {
                self.uitest_turned_checks(sc, ut, image, &mut checks)
            }
            _ => None,
        };

        if let StepKind::Screen(Screen::Equipotentials) = step.kind {
            self.uitest_equipotential_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the Normalize boxes grayed out where they do nothing (user, 2026-11-29) ----
        // Both boxes must be on screen: a click that missed changes nothing too.
        if let StepKind::Screen(sc @ (Screen::NormalizeBoxesDistance | Screen::NormalizeBoxesTrap | Screen::NormalizeBoxesSmooth)) = step.kind {
            let got = (self.coloring.normalize_live, self.coloring.normalize_fit);
            let want = match sc {
                Screen::NormalizeBoxesDistance => (true, false),
                Screen::NormalizeBoxesTrap => (true, true),
                _ => (false, true),
            };
            let (normalize, fit) = (self.perf.layout.normalize_box, self.perf.layout.fit_range_box);
            let ok = got == want && normalize.is_some() && fit.is_some() && self.harness.uitest_pointer.is_empty();
            checks.push(Check {
                name: "normalize-boxes-answer-only-where-they-do-something".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "{:?}, a click on each, from (true, false): (Normalize deep colors, Always fit range) {got:?}, want {want:?}; drawn at {normalize:?} and {fit:?}; {} pointer events left; {} frames waited for them to stay put",
                    self.coloring.color_method,
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- what a control of the panel says when the pointer rests on it (user, 2026-11-29) ----
        // Every tooltip the frame drew, read back from it: egui shows `on_hover_text` only on an
        // enabled control, so a grayed-out one whose reason is attached that way says nothing (the
        // Scale's, until then).
        if let StepKind::Screen(Screen::PanelTip(t)) = step.kind {
            let want = (t.says)();
            let shown: Vec<&str> = ut
                .text_items
                .iter()
                .flat_map(|(_, items)| items)
                .filter(|i| i.layer.order == egui::Order::Tooltip)
                .map(|i| i.text.as_str())
                .collect();
            let drawn = self.perf.layout.spot(t.spot);
            let ok = shown == [want.as_str()] && drawn.is_some() && self.harness.uitest_pointer.is_empty();
            checks.push(Check {
                name: "panel-control-says-why-or-what".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "the pointer on {:?} in {:?}, (Normalize deep colors, Always fit range) {:?}: says {shown:?}, want {want:?}; drawn at {drawn:?}; {} pointer events left; {} frames waited for it to stay put",
                    t.spot,
                    t.method,
                    t.boxes,
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- Scale's list opens only where Scale applies (user, 2026-11-29) ----
        // Scale must be on screen: a click that missed opens nothing too.
        if let StepKind::Screen(Screen::ScaleClick(method)) = step.kind {
            let (drawn, open) = (self.perf.layout.scale_box, self.perf.layout.scale_open);
            let want = method == crate::ColorMethod::Smooth;
            let ok = open == want && drawn.is_some() && self.harness.uitest_pointer.is_empty();
            checks.push(Check {
                name: "scale-opens-only-where-it-applies".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "a click on Scale in {method:?}, both boxes ticked: its list open {open}, want {want}; Scale drawn at {drawn:?}; {} pointer events left; {} frames waited for it to stay put",
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- the line under Angle phase while it is on (user, 2026-11-29) ----
        // The events are placed by where the line was drawn, so without it nothing is clicked and the
        // phase stays at 1. Gone afterwards counts only with the slider above it on screen: with the
        // panel scrolled past both (the first walk, 2026-11-29) a line still drawn would pass too.
        if let StepKind::Screen(Screen::AngleNoteClick) = step.kind {
            let (note, track) = (self.perf.layout.phase_note, self.perf.layout.angle_track);
            let phase = self.coloring.angle_phase;
            let ok = phase == 0.0
                && note.is_none()
                && track.is_some()
                && self.harness.uitest_pointer.is_empty();
            checks.push(Check {
                name: "angle-note-click-sets-the-phase-to-0".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "Angle phase {phase} (it was 1); the line at {note:?}, the Angle phase slider at {track:?}; {} pointer events left; {} frames waited for the line to stay put",
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- a drag of Angle phase from 0 goes on to where it is let go (user, 2026-12-09) ----
        // The line that says the phase is on appears as the drag leaves 0. Above the slider, it moved
        // the slider down a row and the drag stopped there, a little past 0; under it, the drag ends
        // where it was let go.
        if let StepKind::Screen(Screen::AnglePhaseDrag) = step.kind {
            let (note, track) = (self.perf.layout.phase_note, self.perf.layout.angle_track);
            let phase = self.coloring.angle_phase;
            let (lo, hi) = UITEST_ANGLE_DRAG_ENDS;
            let reached = (lo..=hi).contains(&phase);
            let under = matches!((track, note), (Some(t), Some(n)) if n.top() >= t.bottom());
            let ok = reached && under && self.harness.uitest_pointer.is_empty();
            checks.push(Check {
                name: "angle-phase-drag-from-0-goes-on".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "Angle phase {phase} after a drag in Triangle inequality from the middle of its track (0) to {} of it, want {lo} to {hi}; the slider's track at {track:?}, the line that says it is on at {note:?}, want it under the track; {} pointer events left; {} frames waited for the slider to stay put",
                    UITEST_ANGLE_DRAG.1,
                    self.harness.uitest_pointer.len(),
                    self.harness.uitest_dial_waits
                ),
            });
        }

        // ---- the angle colorings and the rays (coloring plan D1) ----
        if let StepKind::Screen(sc @ (Screen::AnglePhase | Screen::AngleBinary | Screen::AngleRays)) = step.kind {
            self.uitest_angle_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the relief's surface and highlight (coloring plan C5) ----
        if let StepKind::Screen(Screen::ReliefSteep) = step.kind {
            self.uitest_relief_checks(ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // Quality above Coloring (design/command-palette.md §4.6): with the panel's sections as they
        // first open, Iterations is wholly on screen at the walk's 1280x800 without scrolling.
        if let StepKind::Screen(Screen::RightPanel) = step.kind {
            let row = self.perf.layout.iterations_row;
            checks.push(Check {
                name: "iterations-on-screen-without-scrolling".into(),
                verdict: if row.is_some() {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
                detail: format!(
                    "iterations row {row:?}, panel {:?}",
                    self.perf.layout.right_panel
                ),
            });
        }
        // The top bar on one row at the walk's 1280 px: its last item, the language menu, shrinks to
        // its icon when the name does not fit (design/command-palette.md §10; the name had wrapped
        // onto a row of its own since the search button joined the bar). A Life universe's and an
        // L-system's bar too, with their own wider group in Julia's slot: theirs leaves out
        // Auto-zoom and Reset view (`Cmd::off_toolbar_for`; the icon had wrapped there, 2026-12-18).
        if let StepKind::Screen(
            Screen::Home
            | Screen::LifeDraw
            | Screen::LifeAutoZoom
            | Screen::AnimatingLife
            | Screen::LSystem
            | Screen::LSystemDrawOn,
        ) = step.kind
        {
            let one = self.perf.layout.top_bar_one_row;
            checks.push(Check {
                name: "top-bar-one-row".into(),
                verdict: if one == Some(true) {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
                detail: format!(
                    "language menu on the first row {one:?}, top bar {:?}",
                    self.perf.layout.top_bar
                ),
            });
            // The row the bar's gaps were chosen for is the row drawn (`ui::menus::TopBarFit`): its
            // width from the tally, at the gaps drawn, is its width on screen, to a point. Not so,
            // and the gaps chosen fit some other row: an item left out of the tally, or counted
            // twice. And the language menu, counted at its icon's width, is that wide where it
            // shows its icon alone.
            let m = self.perf.layout.top_bar_measure;
            let ok = m.is_some_and(|m| {
                (m.drawn - m.tallied).abs() <= 1.0
                    && ((m.lang_w - m.lang_icon_w).abs() <= 0.5 || m.lang_w > m.lang_icon_w + 4.0)
            });
            checks.push(Check {
                name: "top-bar-tally".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: match m {
                    Some(m) => format!(
                        "drawn {:.1} pt, tallied {:.1} pt, room {:.1} pt; gaps {} pt, separators {} pt; language menu {:.1} pt (its icon {:.1} pt)",
                        m.drawn, m.tallied, m.room, m.gap, m.sep, m.lang_w, m.lang_icon_w
                    ),
                    None => "no one-row frame to measure".into(),
                },
            });
        }
        // The Settings window (design/command-palette.md §4.1): wholly inside the window at the
        // walk's 1280x800, every row in view without scrolling.
        if let StepKind::Screen(Screen::Settings) = step.kind {
            let w = self.perf.layout.settings_window;
            let screen = self.perf.layout.window;
            let ok = matches!((w, screen), (Some((r, true)), Some(s)) if s.contains_rect(r));
            checks.push(Check {
                name: "settings-window-fits".into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!("window and whether its rows fit {w:?}, screen {screen:?}"),
            });
        }

        // ---- the command palette (design/command-palette.md §6) ----
        // Each step's keys went through egui's own input; what the palette listed and did is read
        // from the app.
        if let StepKind::Screen(
            sc @ (Screen::PaletteOpen
            | Screen::PaletteFind
            | Screen::PaletteRun
            | Screen::PaletteUnavailable
            | Screen::PaletteLanguage
            | Screen::PaletteEnglish
            | Screen::PaletteReveal
            | Screen::PaletteRevealInstead
            | Screen::PaletteFlip
            | Screen::PanelSectionsKept
            | Screen::PaletteRevealAutozoom
            | Screen::PaletteRevealSettings
            | Screen::PaletteRevealExport
            | Screen::PaletteRevealOverlay
            | Screen::PaletteRevealSpeed),
        ) = step.kind
        {
            let p = &self.cmd_palette;
            let first = p.shown.first().map(String::as_str);
            let left = self.harness.uitest_keys.len();
            let seen = format!(
                "open {}, field focused {}, query {:?}, listed {} (first {:?}), recent {:?}, {left} key frames left",
                p.open,
                p.field_focused,
                p.query,
                p.shown.len(),
                &p.shown[..p.shown.len().min(3)],
                &p.recent[..p.recent.len().min(3)],
            );
            let (name, ok) = match sc {
                // An empty field: the recent entries first, then every command.
                Screen::PaletteOpen => (
                    "ctrl-p-opens-the-palette-with-the-recent-first",
                    // `shown` keeps the first 40.
                    p.open
                        && p.field_focused
                        && p.shown.len() == 40
                        && p.shown.get(..2)
                            == Some(
                                &["file.export".to_string(), "tools.find-minibrot".to_string()][..],
                            ),
                ),
                // First where the language in use names the command with the word. Where only its
                // English name has it (Japanese, Korean, Russian, Ukrainian, Chinese), that match
                // ranks a little lower by design and the places named in English in every language
                // ("Seahorse minibrot") come first: listed among the first three then.
                Screen::PaletteFind => {
                    use crate::ui::command_palette::{fold, Cmd};
                    let own = fold(&self.cmd_entry(Cmd::FindMinibrot).name).contains("minibrot");
                    let at = p.shown.iter().position(|i| i == "tools.find-minibrot");
                    (
                        "a-word-finds-its-command-first",
                        p.open && p.query == "minibrot" && if own { at == Some(0) } else { at.is_some_and(|i| i < 3) },
                    )
                }
                // Enter ran Export image… exactly as File ▸ Export image… does, closed the palette
                // and noted it as used.
                Screen::PaletteRun => (
                    "enter-runs-the-command-and-closes",
                    !p.open
                        && self.export.open
                        && p.recent.first().map(String::as_str) == Some("file.export"),
                ),
                // Listed, grayed with the menu's own reason; Enter left the autopilot off and the
                // palette open.
                Screen::PaletteUnavailable => {
                    let why = p
                        .shown_unavailable
                        .iter()
                        .find(|(i, _)| i == "tools.auto-zoom")
                        .map(|(_, w)| w.clone());
                    (
                        "an-entry-that-cannot-run-says-why-and-does-not-run",
                        p.open
                            && self.dual
                            && !self.autopilot.active
                            && first == Some("tools.auto-zoom")
                            && why == Some(tr!(menu_autopilot_dual_hover)),
                    )
                }
                Screen::PaletteLanguage => (
                    "a-word-in-the-language-in-use-finds-its-entry",
                    p.open
                        && crate::i18n::active().tag == "de"
                        && p.query == "galerie"
                        && first == Some("file.gallery"),
                ),
                Screen::PaletteEnglish => (
                    "an-english-word-finds-it-in-another-language",
                    p.open
                        && crate::i18n::active().tag == "de"
                        && p.query == "gallery"
                        && first == Some("file.gallery"),
                ),
                // The setting's section (closed before) open, its row ringed and wholly in the
                // panel's view, the palette closed.
                Screen::PaletteReveal => {
                    let effects = crate::ui::command_palette::Section::Effects.key();
                    (
                        "enter-shows-a-setting-where-it-lives",
                        !p.open
                            && self.panel_sections.open.get(effects) == Some(&true)
                            && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::panel_relief_lighting),
                    )
                }
                // Hidden by Smooth: listed with the reason, and Enter rings the Method row.
                Screen::PaletteRevealInstead => {
                    let why = tr!(
                        cmd_palette_needs_method,
                        method = crate::ColoringLabel::label(crate::ColorMethod::OrbitTrap)
                    );
                    (
                        "a-hidden-setting-shows-the-row-that-brings-it-back",
                        !p.open
                            && p.shown_unavailable
                                .iter()
                                .any(|(i, w)| i == "setting.trap-shape" && *w == why)
                            && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::panel_method),
                    )
                }
                // Ctrl+Enter switched it and left the palette open on it.
                Screen::PaletteFlip => (
                    "ctrl-enter-switches-a-setting-and-stays",
                    p.open
                        && first == Some("setting.finish-sound")
                        && self
                            .harness
                            .uitest_finish_sound
                            .is_some_and(|before| self.render_cfg.finish_sound != before),
                ),
                // Auto-zoom's dive limit lives in Navigate now (stage B2): Navigate opened, its row
                // ringed and wholly in view.
                Screen::PaletteRevealAutozoom => {
                    let navigate = crate::ui::command_palette::Section::Navigate.key();
                    (
                        "a-dive-limit-is-shown-in-navigate",
                        !p.open
                            && self.panel_sections.open.get(navigate) == Some(&true)
                            && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::panel_dive_limit),
                    )
                }
                // A setting of the Settings window (stage B1): the window opened, the row ringed and
                // wholly in its view.
                Screen::PaletteRevealSettings => (
                    "a-setting-is-shown-in-the-settings-window",
                    !p.open
                        && self.dialogs.settings_open
                        && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::panel_series_approx),
                ),
                // The live render panel's opacity, a View menu slider before, in Overlays (stage B4):
                // Overlays opened, the row ringed and wholly in view.
                Screen::PaletteRevealOverlay => {
                    let overlays = crate::ui::command_palette::Section::Overlays.key();
                    (
                        "the-live-panel-opacity-is-shown-in-overlays",
                        !p.open
                            && self.panel_sections.open.get(overlays) == Some(&true)
                            && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::menu_view_live_opacity),
                    )
                }
                // The glow's own Speed, under its switch (stage B5): "glow speed" finds it first,
                // Effects opened, the row ringed and wholly in view.
                Screen::PaletteRevealSpeed => {
                    let effects = crate::ui::command_palette::Section::Effects.key();
                    (
                        "an-animations-speed-is-shown-under-its-switch",
                        !p.open
                            && self.panel_sections.open.get(effects) == Some(&true)
                            && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::panel_glow_flow_speed),
                    )
                }
                // Glitch correction, an export option, in the Export window alone (stage B1).
                Screen::PaletteRevealExport => (
                    "glitch-correction-is-shown-in-the-export-window",
                    !p.open
                        && self.export.open
                        && matches!(p.revealed, Some((m, _, true)) if m == crate::i18n::id::dlg_export_glitch),
                ),
                // The kept state applied at the panel's first drawing: the header's own openness, which
                // `note_section` reads back every frame, says closed.
                _ => {
                    let navigate = crate::ui::command_palette::Section::Navigate.key();
                    (
                        "a-section-kept-closed-stays-closed",
                        self.panel_sections.applied
                            && self.panel_sections.open.get(navigate) == Some(&false),
                    )
                }
            };
            checks.push(Check {
                name: name.into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: seen,
            });
        }

        // ---- custom coloring (coloring plan B10) ----
        if let StepKind::Screen(
            sc @ (Screen::ColorHookOff | Screen::ColorHookSmooth | Screen::ColorHookFringe | Screen::ColorHookError | Screen::ColorHookTurnedOff),
        ) = step.kind
        {
            self.uitest_color_hook_checks(sc, ut, inside_view.as_ref(), ran_why, &mut checks);
        }

        // ---- the method sheet's calculated cells (coloring plan B7, step 4) ----
        if let StepKind::Screen(
            sc @ (Screen::MethodSheet
            | Screen::MethodSheetCalculated
            | Screen::MethodSheetDeepPriced
            | Screen::MethodSheetDeepAsked
            | Screen::MethodSheetDeepAskedDone
            | Screen::MethodSheetDeepRest),
        ) = step.kind
        {
            self.uitest_sheet_render_checks(sc, ut, &sheet_calculated, &mut checks);
        }

        // ---- the method sheet's hover preview (coloring plan B7) ----
        // Each step against the one before: no pass may run (`ran_frame`), the chosen method stays
        // Stripe, and the view shows Triangle only while the pointer rests on the Triangle cell.
        if let StepKind::Screen(sc @ (Screen::MethodSheetPreview | Screen::MethodSheetPreviewRender | Screen::MethodSheetPreviewRevert)) = step.kind {
            let (name, before, want) = match sc {
                Screen::MethodSheetPreview => ("a recolor cell previews its method, chooses nothing, runs no pass", "method-sheet-deep-triangle", crate::ColorMethod::TriangleIneq),
                Screen::MethodSheetPreviewRender => ("a cell that needs a calculation is not previewed", "method-sheet-preview", crate::ColorMethod::Stripe),
                _ => ("closing the sheet puts the chosen method back", "method-sheet-preview-render", crate::ColorMethod::Stripe),
            };
            // Passes a change caused (the key changed, or there was none): a probe's do not count.
            let prev = ut.results.iter().rev().find(|r| r.name == before).map(|r| r.ran_why);
            let caused = prev.map(|a| passes_since(ran_why, a));
            let shown = self.shown_method();
            let chosen = self.coloring.color_method;
            let ok = caused == Some(0) && chosen == crate::ColorMethod::Stripe && shown == want;
            checks.push(Check {
                name: name.into(),
                verdict: if ok { Verdict::Pass } else { Verdict::Fail },
                detail: format!(
                    "the view shows {shown:?} (wanted {want:?}); chosen {chosen:?}; passes a change caused since {before}: {caused:?}; {} pointer events left",
                    self.harness.uitest_pointer.len()
                ),
            });
        }

        // ---- a method sheet cell is the view in that method (coloring plan B7) ----
        // With the view in Triangle (a recolor of the Stripe frame: the G-buffer holds it), one
        // probe atlas over its texture at one size: the view's own coloring, Triangle as a sheet
        // cell colors it, and Stripe as a cell (ANTI-VACUITY: it must differ).
        if matches!(step.kind, StepKind::Screen(Screen::MethodSheetDeepTriangle)) {
            let mean_diff = |a: &[u8], b: &[u8]| -> Option<f64> {
                (a.len() == b.len() && !a.is_empty()).then(|| a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64)
            };
            checks.push(match self.uitest_sheet_probe() {
                Some([view, tri, stripe]) => {
                    let (same, control) = (mean_diff(&view, &tri), mean_diff(&view, &stripe));
                    let detail = format!("the view in Triangle vs the Triangle cell: meanD {same:?}; vs the Stripe cell {control:?}");
                    match (same, control) {
                        (Some(d), Some(c)) if d <= 0.5 && c >= 4.0 => pass("sheet-cell-is-the-view", detail),
                        (Some(_), Some(c)) if c < 4.0 => Check { name: "sheet-cell-is-the-view".into(), verdict: Verdict::Warn, detail: format!("too alike to tell: {detail}") },
                        _ => Check { name: "sheet-cell-is-the-view".into(), verdict: Verdict::Fail, detail },
                    }
                }
                None => Check { name: "sheet-cell-is-the-view".into(), verdict: Verdict::Fail, detail: "the probe atlas was not drawn or read".into() },
            });
        }

        // ---- the palette browser in the dual view: an atlas for each pane it shows ----
        if let StepKind::Screen(sc @ (Screen::PaletteBrowserDual | Screen::PaletteBrowserDualJulia)) = step.kind {
            let want: &[usize] = if matches!(sc, Screen::PaletteBrowserDual) { &[0, 1] } else { &[1] };
            let drawn = self.browser_drawn_views();
            checks.push(if self.dual && drawn == want {
                pass("browser-panes", format!("thumbnails drawn for views {drawn:?}"))
            } else {
                Check {
                    name: "browser-panes".into(),
                    verdict: Verdict::Fail,
                    detail: format!("dual {}: thumbnails drawn for views {drawn:?}, wanted {want:?}", self.dual),
                }
            });
            // The thumbnails never hold the GPU: 400 ms is the frame-stall tripwire's own limit
            // (`budget-blind`). With all of a pane's in one submission, right after the steps that
            // leave the panes at 7 or 8 times supersampling (`pan-drag`; a walk of just these steps
            // shows it best), the slowest came back after 1969 ms on an RTX 3070 and 976 ms on an
            // RTX 3080. In batches: 16 to 39 ms, and 32 to 111 ms (2026-11-30).
            // (The Julia step may have none to draw: the step before drew them.)
            let worst = self.perf.other_work.take_worst_ms();
            let some = worst > 0.0 || matches!(sc, Screen::PaletteBrowserDualJulia);
            checks.push(if some && worst < 400.0 {
                pass("browser-no-stall", format!("the slowest batch of thumbnails came back {worst:.0} ms after it was sent"))
            } else {
                Check {
                    name: "browser-no-stall".into(),
                    verdict: Verdict::Fail,
                    detail: format!("the slowest batch of thumbnails came back {worst:.0} ms after it was sent (0: none came back; at most 400)"),
                }
            });
            // Drawn in batches and in strips, each thumbnail is up to date, its own palette's, and to
            // the byte what drawing it alone and undivided gives. Two on screen, and six all over the
            // list. A warning if the card was too slow for the ones off the screen, so that they were
            // given up (`ui::sheet_fill`). ⚠Out of date any other way is a fault: on PLUTO's RTX 3070,
            // whose frames alone made every batch look late, this found the ones off the screen out
            // of date for good, and then still waiting to be drawn (2026-11-30).
            if matches!(sc, Screen::PaletteBrowserDual) {
                let last = fractadyne_color::PRESETS.len() - 1;
                let mut ks: Vec<usize> = self.browser_on_screen().iter().copied().filter(|k| *k <= last).take(2).collect();
                let on_screen = ks.clone();
                ks.extend([0, 1, last / 3, last / 2, last - 1, last]);
                let now = crate::app_micros();
                let (mut same, mut seen, mut given_up) = (0, 0, true);
                for v in [0, 1] {
                    let pairs: Vec<_> = ks.iter().filter_map(|k| self.browser_cell_and_alone(v, *k, *k)).collect();
                    seen += pairs.len();
                    same += pairs.iter().filter(|(a, b)| a == b).count();
                    given_up &= pairs.len() == ks.len() || self.palette_browser.fill[v].rest(now).is_none();
                }
                let want = 2 * ks.len();
                let k = on_screen.first().copied().unwrap_or(0);
                let of = if k == last { 0 } else { last };
                let other = self.browser_cell_and_alone(0, k, of).is_some_and(|(a, b)| a != b);
                let detail = format!(
                    "{same} of {seen} thumbnails match the same palette drawn alone, undivided, in the same place; {} out of date{}; \
                     another palette there: {}",
                    want - seen,
                    if seen < want && given_up { " (too slow here, and given up)" } else { "" },
                    if other { "different" } else { "the same, or not read" }
                );
                let right = same == seen && seen >= 2 * on_screen.len() && !on_screen.is_empty() && other;
                let verdict = match (right, seen == want, given_up) {
                    (true, true, _) => Verdict::Pass,
                    (true, false, true) => Verdict::Warn,
                    _ => Verdict::Fail,
                };
                checks.push(Check { name: "browser-cells".into(), verdict, detail });
            }
        }

        // ---- "Fit to view": every length was tried, and 32 taken ----
        if let StepKind::Screen(Screen::TrapTailFit) = step.kind {
            let c = &self.coloring;
            let tried = self.trap_fit.last.as_ref().map_or(0, |s| s.len());
            let detail = format!(
                "{tried} of {} settings scored, {:?} the best; Tail only {}, length {}; under way: {}",
                crate::trap_fit::TAILS.len(),
                self.trap_fit.last.as_deref().and_then(crate::trap_fit::choose),
                if c.trap_tail { "on" } else { "off" },
                c.trap_tail_len,
                self.trap_fit.busy()
            );
            let ok = tried == crate::trap_fit::TAILS.len() && c.trap_tail && c.trap_tail_len == 32 && !self.trap_fit.busy();
            checks.push(Check { name: "trap-tail-fit".into(), verdict: if ok { Verdict::Pass } else { Verdict::Fail }, detail });
        }

        // ---- what the method list says a switch costs, against the GPU (coloring plan B6) ----
        // Each pair of steps changes only the method; the earlier step recorded what the list said
        // a switch to the later step's method would do, and both recorded the last pass the GPU
        // ran. "Recolors" must run no pass; "calculates again" must run one.
        if matches!(step.kind, StepKind::Screen(Screen::MethodCostDf32Trap)) {
            use crate::ui::method_list::SwitchCost;
            let find = |n: &str| -> Option<([u64; 7], &[(crate::ColorMethod, SwitchCost)])> {
                if n == step.name {
                    return Some((ran_why, &switch_costs[..]));
                }
                ut.results.iter().rev().find(|r| r.name == n).map(|r| (r.ran_why, &r.switch_costs[..]))
            };
            // A pass the switch caused: the iteration's key changed (KEY), or it had no key to
            // compare with (FORCED). A probe's, a walk's next chunk or a tile's pass is not one.
            const WHY: [&str; 7] = ["forced", "key", "tile", "chunk", "probe", "split", "empty"];
            let caused = |a: &[u64; 7], b: &[u64; 7]| (b[0] - a[0]) + (b[1] - a[1]);
            let reasons = |a: &[u64; 7], b: &[u64; 7]| -> String {
                let r: Vec<String> = (0..7).filter(|i| b[*i] > a[*i]).map(|i| format!("{} {}", WHY[i], b[i] - a[i])).collect();
                if r.is_empty() { "none".into() } else { r.join(", ") }
            };
            let pairs = [
                ("method-cost-stripe", "method-cost-trap", crate::ColorMethod::OrbitTrap),
                ("method-cost-trap", "method-cost-smooth", crate::ColorMethod::Smooth),
                ("method-cost-smooth", "method-cost-distance", crate::ColorMethod::Distance),
                ("method-cost-df32-stripe", "method-cost-df32-trap", crate::ColorMethod::OrbitTrap),
            ];
            let mut lines = Vec::new();
            let (mut wrong, mut missing, mut saw_recolor, mut saw_pass) = (0, 0, false, false);
            for (from, to, m) in pairs {
                match (find(from), find(to)) {
                    (Some((why_a, costs)), Some((why_b, _))) => {
                        let claim = costs.iter().find(|(c, _)| *c == m).map(|(_, k)| *k);
                        let ran = caused(&why_a, &why_b) > 0;
                        let right = match claim {
                            Some(SwitchCost::Recolors) => !ran,
                            Some(SwitchCost::Recalculates) => ran,
                            _ => false,
                        };
                        saw_recolor |= right && claim == Some(SwitchCost::Recolors);
                        saw_pass |= right && ran;
                        if !right {
                            wrong += 1;
                        }
                        lines.push(format!(
                            "{from} -> {to}: said {claim:?}, the switch {} (passes: {})",
                            if ran { "ran one" } else { "ran none" },
                            reasons(&why_a, &why_b)
                        ));
                    }
                    _ => missing += 1,
                }
            }
            let detail = lines.join("; ");
            checks.push(if missing > 0 {
                Check {
                    name: "method-switch-cost".into(),
                    verdict: Verdict::Warn,
                    detail: format!("{missing} of the four step pairs missing: {detail}"),
                }
            } else if wrong > 0 {
                Check { name: "method-switch-cost".into(), verdict: Verdict::Fail, detail }
            } else if !(saw_recolor && saw_pass) {
                // ANTI-VACUITY: a run where every switch recolored (or every one ran a pass) cannot
                // show that the record tells the two apart.
                Check {
                    name: "method-switch-cost".into(),
                    verdict: Verdict::Warn,
                    detail: format!("no recolor and a pass both seen, so this run proves nothing: {detail}"),
                }
            } else {
                pass("method-switch-cost", detail)
            });
        }

        // ---- the Diagnostics dialog's system facts (checklist step 88) ----
        if matches!(step.kind, StepKind::Screen(Screen::Diagnostics)) {
            let si = &self.sysinfo;
            let mut d: Vec<String> = Vec::new();
            if si.cpu.trim().is_empty() {
                d.push("CPU brand is blank".into());
            }
            if si.physical == 0 || si.logical == 0 {
                d.push(format!("core count {}/{}", si.physical, si.logical));
            }
            // The arithmetic line must name a real backend list, never a placeholder.
            let arith = fractadyne_core::built_in_backends();
            if !arith.contains("astro-float") {
                d.push(format!("arithmetic line names no known backend: {arith:?}"));
            }
            if d.is_empty() {
                checks.push(pass(
                    "diagnostics-populated",
                    format!(
                        "CPU {:?}, {}/{} cores, arithmetic {arith}",
                        si.cpu, si.physical, si.logical
                    ),
                ));
            } else {
                checks.push(Check {
                    name: "diagnostics-populated".into(),
                    verdict: Verdict::Fail,
                    detail: d.join("; "),
                });
            }
        }

        // Window-sizing steps: report the status-bar height, whether it wrapped, and — the point
        // of the user's report — whether it WAVERED (height changed across a fixed-width settle).
        if let StepKind::Window(win) = &step.kind {
            // ⚠NO ASPECT CHECK HERE, deliberately. One was written and removed the same
            // hour: `complex_span` is `(units_per_pixel * width_px, units_per_pixel *
            // height_px)` — ONE scalar for both axes — so comparing the complex aspect
            // against the pixel aspect is identically 1 by construction and can never
            // fail. It ran green on all three window sizes and proved nothing. A real
            // check for checklist steps 11-12 has to measure the RENDERED IMAGE, because
            // a stretch could only enter in the shader or the present path, neither of
            // which the viewport can see.
            let one_line = if ut.sb_min.is_finite() { ut.sb_min } else { self.perf.status_bar_h };
            let waver = ut.sb_max - if ut.sb_min.is_finite() { ut.sb_min } else { ut.sb_max };
            if waver <= 1.5 {
                checks.push(pass("status bar height stable", format!("{:.0}px steady", ut.sb_max)));
            } else {
                checks.push(Check {
                    name: "status bar height stable".into(),
                    verdict: Verdict::Fail,
                    detail: format!(
                        "wavered {:.0}→{:.0}px at a fixed {}px width (repaint storm)",
                        ut.sb_min, ut.sb_max, win.w as u32
                    ),
                });
            }
            // Checklist step 10: hiding the control panel must hand its width to the canvas.
            // Measured against the rects the two layouts actually produced, so a panel that
            // "hid" by drawing itself transparently (or a canvas that did not reflow) fails.
            if win.action == WindowAction::TogglePanel {
                let now_w = self.perf.layout.central.map(|r| r.width());
                match (self.harness.uitest_central_w, self.harness.uitest_panel_w, now_w) {
                    (Some(before), Some(panel), Some(after)) => {
                        let gained = after - before;
                        // Within a couple of points of the panel's width: the divider and the
                        // panel's own frame are part of the space that comes back.
                        let ok = (gained - panel).abs() <= 4.0;
                        checks.push(if ok {
                            pass(
                                "panel-toggle-reflows",
                                format!("canvas {before:.0} -> {after:.0}px, panel was {panel:.0}px"),
                            )
                        } else {
                            Check {
                                name: "panel-toggle-reflows".into(),
                                verdict: Verdict::Fail,
                                detail: format!(
                                    "canvas gained {gained:.0}px when a {panel:.0}px panel was hidden"
                                ),
                            }
                        });
                        // ...and the panel must be genuinely gone, not merely narrow.
                        if self.perf.layout.right_panel.is_some() {
                            checks.push(Check {
                                name: "panel-toggle-reflows".into(),
                                verdict: Verdict::Fail,
                                detail: "the control panel still laid out after being hidden".into(),
                            });
                        }
                    }
                    _ => checks.push(Check {
                        name: "panel-toggle-reflows".into(),
                        verdict: Verdict::Warn,
                        detail: "no before/after canvas width recorded".into(),
                    }),
                }
            }

            // A "single line" is ~one text row + panel padding (~28px here). Two lines roughly
            // doubles it; use 40px as the split. Narrow windows are allowed to wrap.
            let two_lines = one_line > 40.0;
            if win.expect_single_line && two_lines {
                checks.push(Check {
                    name: "status bar fits one line".into(),
                    verdict: Verdict::Warn,
                    detail: format!("{one_line:.0}px — wrapped at {}px width", win.w as u32),
                });
            } else {
                checks.push(pass(
                    "status bar line count",
                    format!("{one_line:.0}px ({} line)", if two_lines { "2nd" } else { "single" }),
                ));
            }
        }

        let untranslated = match &ut.text_items {
            Some((screen, items)) => text_layout_checks(*screen, items, &mut checks),
            None => Vec::new(),
        };
        match ut.panel_atlas {
            Some(true) => checks.push(pass("panel glyphs", "the live panel's kept text is of the font atlas in use".into())),
            Some(false) => checks.push(Check {
                name: "panel glyphs".into(),
                verdict: Verdict::Fail,
                detail: "the live panel replays text tessellated against a font atlas egui has replaced: its titles, \
                         labels and numerals draw as other glyphs"
                    .into(),
            }),
            None => {}
        }

        StepResult {
            name: step.name.clone(),
            kind: match step.kind {
                StepKind::Live(_) => "live",
                StepKind::Window(_) => "window",
                StepKind::Screen(_) => "screen",
            },
            file,
            width: w,
            height: h,
            checks,
            mode,
            eff_iter,
            orbit_len,
            precision,
            mag_log10,
            frame_ms,
            mean_luma,
            luma_stddev,
            buckets,
            left_fp,
            mid_fp,
            tiled,
            untranslated,
            switch_costs,
            sheet_calculated,
            inside_view,
            inside_trap_cost,
            inside_basin_cost,
            inside_period_cost,
            inside_shape_cost,
            ran_why,
            iter_at_capture,
            palette_map,
            live_export_diff,
            slider_base,
            extras_canvas,
            no_state,
            walked,
            frames: ut.frames_seen,
            step_ms: ut.step_start.elapsed().as_secs_f64() * 1000.0,
            max_gap_ms: ut.max_gap_ms,
            cpu_ms: self.perf.cpu_ms,
        }
    }

    /// End of `update`: while a screenshot is on its way, read the text each frame painted
    /// (`harness::text_layout`), so the last one read before the reply is the frame the screenshot
    /// shows. ⚠Not only the frame that asked: the screenshot is of a LATER frame, and a window still
    /// growing to fit its content was 40 pt narrower in the asking frame than in the picture, which
    /// read as text cut off at its edge. A pass egui will discard is not the one shown.
    pub(crate) fn uitest_note_text(&mut self, ctx: &egui::Context) {
        if let Some(ut) = self.harness.uitest.as_mut() {
            if (ut.capture_text || matches!(ut.phase, Phase::Shot)) && !ctx.will_discard() {
                let mut items = crate::harness::text_layout::collect(ctx);
                // The live panel's static text is replayed as meshes on all but the frame it is
                // drawn: read it as it was laid out (a copy already in the lists is not added).
                if let Some((layer, shapes)) = self.blinken.static_texts() {
                    for k in crate::harness::text_layout::collect_shapes(layer, shapes) {
                        if !items.iter().any(|i| i.layer == k.layer && i.text == k.text && i.rect == k.rect) {
                            items.push(k);
                        }
                    }
                }
                ut.text_items = Some((ctx.screen_rect(), items));
                ut.panel_atlas = self.blinken.static_layer_of_atlas_in_use(ctx);
                ut.capture_text = false;
            }
        }
    }

    /// Write the bundle (log.txt + report.md + report.json) and return the process exit code
    /// (0 = no FAIL, 1 = at least one FAIL).
    /// Verdict for the dual-view bookmark-thumbnail probe added by the DualFormulaA step, and
    /// its cleanup (the probe bookmark and its thumbnail file are removed so a run against a
    /// real profile leaves no residue). Fails when the thumbnail never captured, or captured
    /// degenerate -- the 1x1-chrome-pixel regression this exists to pin.
    fn uitest_thumb_probe_result(&mut self) -> StepResult {
        let mut checks = Vec::new();
        let idx = self.bookmarks.iter().position(|b| b.name == "uitest-thumb-probe");
        match idx {
            None => checks.push(Check {
                name: "probe bookmark exists".into(),
                verdict: Verdict::Fail,
                detail: "the DualFormulaA step's add_bookmark left no bookmark".into(),
            }),
            Some(i) => {
                let id = self.bookmarks[i].thumb.clone();
                if id.is_empty() {
                    checks.push(Check {
                        name: "thumbnail captured".into(),
                        verdict: Verdict::Fail,
                        detail: "no thumbnail id -- the capture round-trip never completed".into(),
                    });
                } else {
                    match Self::bookmark_thumb_path(&id)
                        .ok_or_else(|| "no config dir".to_string())
                        .and_then(|p| {
                            fractadyne_export::read_png_rgba8(&p).map_err(|e| e.to_string())
                        }) {
                        Ok((w, h, _)) if w >= 8 && h >= 8 => checks.push(pass(
                            "thumbnail captured",
                            format!("{w}x{h} px (dual view)"),
                        )),
                        Ok((w, h, _)) => checks.push(Check {
                            name: "thumbnail captured".into(),
                            verdict: Verdict::Fail,
                            detail: format!(
                                "DEGENERATE {w}x{h} px -- the 1x1 chrome-pixel regression"
                            ),
                        }),
                        Err(e) => checks.push(Check {
                            name: "thumbnail captured".into(),
                            verdict: Verdict::Fail,
                            detail: format!("thumb id set but file unreadable: {e}"),
                        }),
                    }
                }
                // Cleanup: never leave the probe in a real profile.
                if let Some(old) = crate::take_bookmark(&mut self.bookmarks, i) {
                    if let Some(p) = Self::bookmark_thumb_path(&old) {
                        let _ = std::fs::remove_file(p);
                    }
                }
                self.save_bookmarks();
            }
        }
        StepResult {
            name: "dual-bookmark-thumb".into(),
            kind: "probe",
            file: String::new(),
            width: 0,
            height: 0,
            checks,
            mode: None,
            eff_iter: None,
            orbit_len: None,
            precision: None,
            mag_log10: None,
            frame_ms: None,
            mean_luma: 0.0,
            luma_stddev: 0.0,
            buckets: 0,
            left_fp: Vec::new(),
            mid_fp: Vec::new(),
            tiled: false,
            untranslated: Vec::new(),
            switch_costs: Vec::new(),
            sheet_calculated: Vec::new(),
            inside_view: None,
            inside_trap_cost: None,
            inside_basin_cost: None,
            inside_period_cost: None,
            inside_shape_cost: None,
            ran_why: [0; 7],
            iter_at_capture: 0,
            palette_map: (None, 0.0, 0.0, 0),
            live_export_diff: None,
            slider_base: None,
            extras_canvas: None,
            no_state: 0,
            walked: false,
            frames: 0,
            step_ms: 0.0,
            max_gap_ms: 0.0,
            cpu_ms: 0.0,
        }
    }

    fn uitest_finish(&self, ut: &UiTest) -> i32 {
        let (mut pass_n, mut warn_n, mut fail_n) = (0u32, 0u32, 0u32);
        for r in &ut.results {
            match r.worst() {
                Verdict::Pass => pass_n += 1,
                Verdict::Warn => warn_n += 1,
                Verdict::Fail => fail_n += 1,
            }
        }
        // Checklist steps 1 and 102: no crash report may APPEAR during the walk. Taken as a
        // DIFFERENCE against the census at start, so a report an earlier session left in a
        // non-wiped config dir is not blamed on this run — and one written by this run cannot
        // hide behind it either.
        let new_crashes: Vec<String> = crate::diag::crash_report_names()
            .into_iter()
            .filter(|n| !ut.crashes_at_start.contains(n))
            .collect();
        // Checklist step 100, "the app exits cleanly — no hang, no crash dialog, no lingering
        // process". A harness cannot watch its own exit, but the NEXT launch can: every
        // deliberate shutdown goes through `crate::exit`, which disarms the unclean-exit marker,
        // so a marker still armed at startup means the previous session died. ⚠It only binds on a
        // profile that HAS a previous session — a wiped one has nothing to say, which is why this
        // reports three states rather than two.
        // This walk is about to exit deliberately, so record that before saying anything about
        // the previous one.
        if let Some(p) = walk_marker_path() {
            let _ = std::fs::write(p, "finished");
        }
        let exit_line = match (ut.prev_unclean, ut.prev_walk_clean) {
            (true, _) => "clean-exit-marker: FAIL — the previous session did not shut down cleanly",
            (_, Some(false)) => "clean-exit-marker: FAIL — the previous walk never reached its exit",
            (_, Some(true)) => "clean-exit-marker: PASS (the previous walk in this profile exited cleanly)",
            (_, None) => "clean-exit-marker: (no previous walk in this profile — nothing to check)",
        };
        let plat = format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH);
        let gpu = ut.gpu_name.clone().unwrap_or_else(|| "(unknown)".into());
        let version = env!("CARGO_PKG_VERSION");

        let _ = std::fs::create_dir_all(&ut.out_dir);
        let mut log = String::new();
        log.push_str(&format!(
            "Fractadyne UI validation — v{version}\nplatform: {plat}\nGPU: {gpu}\n\
             steps: {} ({pass_n} pass / {warn_n} warn / {fail_n} fail)\n\
             no-crash-files: {}\n{exit_line}\n\n",
            ut.results.len(),
            if new_crashes.is_empty() {
                "PASS".to_string()
            } else {
                format!("FAIL — {}", new_crashes.join(", "))
            },
        ));
        for r in &ut.results {
            log.push_str(&format!("[{}] {} ({})  {}\n", r.worst().tag(), r.name, r.kind, r.file));
            if let Some(m) = &r.mode {
                log.push_str(&format!(
                    "    mode={m} eff_iter={} orbit_len={} precision={} mag=1e{:.1} frame={:.1}ms\n",
                    r.eff_iter.unwrap_or(0),
                    r.orbit_len.unwrap_or(0),
                    r.precision.unwrap_or(0),
                    r.mag_log10.unwrap_or(0.0),
                    r.frame_ms.unwrap_or(0.0),
                ));
            }
            log.push_str(&format!(
                "    luma mean={:.1} stddev={:.1} buckets={}/32\n",
                r.mean_luma, r.luma_stddev, r.buckets
            ));
            for c in &r.checks {
                log.push_str(&format!("    - {:<26} [{}] {}\n", c.name, c.verdict.tag(), c.detail));
            }
            log.push('\n');
        }
        let _ = std::fs::write(ut.out_dir.join("log.txt"), &log);
        // In a language other than English: what each screen showed that no message holds.
        if crate::i18n::active().tag != "en" {
            let mut u = String::from("Text on screen that holds no message the walk handed out: data, names, or text still\nwritten in the code.\n\n");
            for r in ut.results.iter().filter(|r| !r.untranslated.is_empty()) {
                u.push_str(&format!("{} ({})\n", r.name, r.file));
                for t in &r.untranslated {
                    u.push_str(&format!("    {t}\n"));
                }
            }
            let _ = std::fs::write(ut.out_dir.join("untranslated.txt"), u);
        }
        let _ = std::fs::write(ut.out_dir.join("report.md"), render_md(ut, version, &plat, &gpu, pass_n, warn_n, fail_n));
        let _ = std::fs::write(ut.out_dir.join("report.json"), render_json(ut, version, &plat, &gpu));

        eprintln!(
            "\n=== --uitest complete: {} steps, {pass_n} pass / {warn_n} warn / {fail_n} fail ===",
            ut.results.len()
        );
        eprintln!("{exit_line}");
        if new_crashes.is_empty() {
            eprintln!("no-crash-files: PASS (no crash report appeared during the walk)");
        } else {
            eprintln!("no-crash-files: FAIL — {}", new_crashes.join(", "));
        }
        eprintln!("bundle: {}", ut.out_dir.display());
        // A crash report that appeared during the walk fails the RUN, not just a step: the
        // harness's own exit code is what a gate script reads, and steps can all pass while the
        // app panicked on a worker thread.
        if fail_n > 0 || !new_crashes.is_empty() || ut.prev_unclean || ut.prev_walk_clean == Some(false) {
            1
        } else {
            0
        }
    }
}

impl UiTest {
    fn advance(&mut self) {
        self.idx += 1;
        self.phase = if self.idx < self.steps.len() { Phase::Setup } else { Phase::Done };
    }
}

fn pass(name: &str, detail: String) -> Check {
    Check { name: name.to_string(), verdict: Verdict::Pass, detail }
}

fn timeout_result(step: &Step) -> StepResult {
    StepResult {
        name: step.name.clone(),
        kind: match step.kind {
            StepKind::Live(_) => "live",
            StepKind::Window(_) => "window",
            StepKind::Screen(_) => "screen",
        },
        file: String::new(),
        width: 0,
        height: 0,
        checks: vec![Check {
            name: "screenshot captured".into(),
            verdict: Verdict::Fail,
            detail: "no Event::Screenshot reply within the timeout".into(),
        }],
        mode: None,
        eff_iter: None,
        orbit_len: None,
        precision: None,
        mag_log10: None,
        frame_ms: None,
        mean_luma: 0.0,
        luma_stddev: 0.0,
        buckets: 0,
        left_fp: Vec::new(),
        mid_fp: Vec::new(),
        tiled: false,
        untranslated: Vec::new(),
        switch_costs: Vec::new(),
        sheet_calculated: Vec::new(),
        inside_view: None,
        inside_trap_cost: None,
        inside_basin_cost: None,
        inside_period_cost: None,
        inside_shape_cost: None,
        ran_why: [0; 7],
        iter_at_capture: 0,
        palette_map: (None, 0.0, 0.0, 0),
        live_export_diff: None,
        slider_base: None,
        extras_canvas: None,
        no_state: 0,
        walked: false,
        frames: 0,
        step_ms: 0.0,
        max_gap_ms: 0.0,
        cpu_ms: 0.0,
    }
}

/// The step's text-layout checks (design/multilingual.md §10), from the text its frame painted.
/// A fault on the interface's own text FAILS, in any language: it is a message the walk handed out
/// (`text_layout::Messages`), or the pseudo-language's bracketed text. A fault on other text WARNS,
/// since a field holding data longer than itself (a coordinate, a path) is cut on purpose.
/// Shortening to "…" WARNS. Returns, in a language other than English, the text on screen that
/// holds words but no message: text still written in the code, or data.
fn text_layout_checks(screen: egui::Rect, items: &[crate::harness::text_layout::TextItem], checks: &mut Vec<Check>) -> Vec<String> {
    use crate::harness::text_layout::{analyse, describe, is_pseudo, Fault, Messages};
    let english = crate::i18n::active().tag == "en";
    let messages = Messages::new(crate::i18n::recorded_texts());
    let ours = |t: &str| is_pseudo(t) || messages.holds(t);
    let findings = analyse(screen, items);
    let (shortened, faults): (Vec<_>, Vec<_>) = findings.iter().partition(|f| f.fault == Fault::Elided);
    let (mine, data): (Vec<_>, Vec<_>) = faults.into_iter().partition(|f| ours(&f.text));
    let list = |v: &[&crate::harness::text_layout::Finding]| {
        let mut lines: Vec<String> = v.iter().map(|f| describe(f)).collect();
        lines.dedup();
        lines.join("; ")
    };
    if mine.is_empty() && data.is_empty() {
        checks.push(pass("text fits", format!("{} texts, none cut off, off screen or overlapping", items.len())));
    } else if !mine.is_empty() {
        checks.push(Check {
            name: "text fits".into(),
            verdict: Verdict::Fail,
            detail: format!("{} of {} texts: {}", mine.len(), items.len(), list(&mine)),
        });
    } else {
        checks.push(Check {
            name: "text fits".into(),
            verdict: Verdict::Warn,
            detail: format!("only data cut, {} of {} texts: {}", data.len(), items.len(), list(&data)),
        });
    }
    let shortened: Vec<_> = shortened.into_iter().filter(|f| ours(&f.text)).collect();
    if shortened.is_empty() {
        checks.push(pass("text not shortened", "no interface text shortened to fit".into()));
    } else {
        checks.push(Check {
            name: "text not shortened".into(),
            verdict: Verdict::Warn,
            detail: format!("{}: {}", shortened.len(), list(&shortened)),
        });
    }
    if english {
        return Vec::new();
    }
    // Words, not data: three or more letters in a row, and no message in it.
    let mut out: Vec<String> = items
        .iter()
        .filter(|t| !ours(&t.text) && t.text.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() >= 3))
        .map(|t| t.text.chars().take(80).collect())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Luma statistics over the central 60% of the image (crops out menu/status-bar chrome), so a
/// blank fractal isn't masked by a populated frame border. Returns (mean, stddev, non-empty
/// buckets out of 32).
fn centre_stats(pixels: &[egui::Color32], w: usize, h: usize) -> (f64, f64, usize) {
    let (x0, x1) = ((w as f64 * 0.2) as usize, (w as f64 * 0.8) as usize);
    let (y0, y1) = ((h as f64 * 0.2) as usize, (h as f64 * 0.8) as usize);
    region_stats(pixels, w, h, x0..x1, y0..y1)
}

/// [`centre_stats`] over the middle 60% of the canvas (`central_rect_px`, physical pixels), for a
/// step that judges the fractal alone: at a narrow window the image's own central 60% reaches into
/// the control panel.
fn canvas_stats(pixels: &[egui::Color32], w: usize, h: usize, canvas: [u32; 4]) -> (f64, f64, usize) {
    let [cx, cy, cw, ch] = canvas.map(|v| v as usize);
    let (x0, x1) = ((cx + cw / 5).min(w), (cx + cw * 4 / 5).min(w));
    let (y0, y1) = ((cy + ch / 5).min(h), (cy + ch * 4 / 5).min(h));
    region_stats(pixels, w, h, x0..x1, y0..y1)
}

fn region_stats(
    pixels: &[egui::Color32],
    w: usize,
    h: usize,
    xs: std::ops::Range<usize>,
    ys: std::ops::Range<usize>,
) -> (f64, f64, usize) {
    if w == 0 || h == 0 || pixels.len() < w * h {
        return (0.0, 0.0, 0);
    }
    let (x0, x1, y0, y1) = (xs.start, xs.end, ys.start, ys.end);
    let mut sum = 0.0f64;
    let mut sum2 = 0.0f64;
    let mut n = 0u64;
    let mut buckets = [false; 32];
    for y in y0..y1 {
        for x in x0..x1 {
            let p = pixels[y * w + x];
            let l = 0.299 * p.r() as f64 + 0.587 * p.g() as f64 + 0.114 * p.b() as f64;
            sum += l;
            sum2 += l * l;
            n += 1;
            buckets[((l / 256.0 * 32.0) as usize).min(31)] = true;
        }
    }
    if n == 0 {
        return (0.0, 0.0, 0);
    }
    let mean = sum / n as f64;
    let var = (sum2 / n as f64 - mean * mean).max(0.0);
    (mean, var.sqrt(), buckets.iter().filter(|b| **b).count())
}

fn render_md(
    ut: &UiTest,
    version: &str,
    plat: &str,
    gpu: &str,
    pass_n: u32,
    warn_n: u32,
    fail_n: u32,
) -> String {
    let mut s = String::new();
    s.push_str(&format!("# Fractadyne UI validation — v{version}\n\n"));
    s.push_str(&format!(
        "- **platform**: {plat}\n- **GPU**: {gpu}\n- **result**: {pass_n} pass / {warn_n} warn / {fail_n} fail across {} steps\n\n",
        ut.results.len()
    ));
    s.push_str("| # | step | kind | verdict | mode | size | screenshot |\n");
    s.push_str("|---|------|------|---------|------|------|------------|\n");
    for (i, r) in ut.results.iter().enumerate() {
        let img = if r.file.is_empty() { "—".to_string() } else { format!("![{0}]({0})", r.file) };
        s.push_str(&format!(
            "| {i} | {} | {} | {} | {} | {}x{} | {img} |\n",
            r.name,
            r.kind,
            r.worst().tag(),
            r.mode.clone().unwrap_or_else(|| "—".into()),
            r.width,
            r.height,
        ));
    }
    s.push_str("\n## Checks\n\n");
    for r in &ut.results {
        s.push_str(&format!("### {} — {}\n\n", r.name, r.worst().tag()));
        for c in &r.checks {
            s.push_str(&format!("- **{}** [{}] {}\n", c.name, c.verdict.tag(), c.detail));
        }
        s.push('\n');
    }
    s
}

fn render_json(ut: &UiTest, version: &str, plat: &str, gpu: &str) -> String {
    // Hand-rolled JSON (no serde derive needed for this flat shape).
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut s = String::from("{\n");
    s.push_str(&format!("  \"version\": \"{}\",\n", esc(version)));
    s.push_str(&format!("  \"platform\": \"{}\",\n", esc(plat)));
    s.push_str(&format!("  \"gpu\": \"{}\",\n", esc(gpu)));
    s.push_str("  \"steps\": [\n");
    for (i, r) in ut.results.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!("      \"name\": \"{}\",\n", esc(&r.name)));
        s.push_str(&format!("      \"kind\": \"{}\",\n", r.kind));
        s.push_str(&format!("      \"verdict\": \"{}\",\n", r.worst().tag()));
        s.push_str(&format!("      \"file\": \"{}\",\n", esc(&r.file)));
        s.push_str(&format!("      \"width\": {}, \"height\": {},\n", r.width, r.height));
        if let Some(m) = &r.mode {
            s.push_str(&format!("      \"mode\": \"{}\",\n", esc(m)));
            s.push_str(&format!("      \"eff_iter\": {},\n", r.eff_iter.unwrap_or(0)));
            s.push_str(&format!("      \"orbit_len\": {},\n", r.orbit_len.unwrap_or(0)));
            s.push_str(&format!("      \"precision\": {},\n", r.precision.unwrap_or(0)));
            s.push_str(&format!("      \"mag_log10\": {:.3},\n", r.mag_log10.unwrap_or(0.0)));
            s.push_str(&format!("      \"frame_ms\": {:.3},\n", r.frame_ms.unwrap_or(0.0)));
        }
        s.push_str(&format!(
            "      \"luma_mean\": {:.2}, \"luma_stddev\": {:.2}, \"buckets\": {},\n",
            r.mean_luma, r.luma_stddev, r.buckets
        ));
        s.push_str(&format!(
            "      \"frames\": {}, \"step_ms\": {:.1}, \"max_gap_ms\": {:.1}, \"cpu_ms\": {:.3},\n",
            r.frames, r.step_ms, r.max_gap_ms, r.cpu_ms
        ));
        s.push_str("      \"checks\": [\n");
        for (j, c) in r.checks.iter().enumerate() {
            let comma = if j + 1 < r.checks.len() { "," } else { "" };
            s.push_str(&format!(
                "        {{ \"name\": \"{}\", \"verdict\": \"{}\", \"detail\": \"{}\" }}{comma}\n",
                esc(&c.name),
                c.verdict.tag(),
                esc(&c.detail)
            ));
        }
        s.push_str("      ]\n");
        let comma = if i + 1 < ut.results.len() { "," } else { "" };
        s.push_str(&format!("    }}{comma}\n"));
    }
    s.push_str("  ]\n}\n");
    s
}

/// The `.txt` location window's state, made by the real reader and gates from bytes a forum
/// download could hold: `both` = a text that parses as both formats, UTF-16 with CRLF endings;
/// else a `.kfr` missing its Zoom line, in Windows-1252, converted twice (CR + CRLF endings).
fn txt_seed(both: bool) -> crate::PendingTxt {
    let bytes: Vec<u8> = if both {
        let t = "app=Fractadyne\r\ncenter_re=-0.75\r\ncenter_im=0.1\r\nRe: -0.75\r\nIm: 0.1\r\nZoom: 1E10\r\n";
        let mut b = vec![0xFF, 0xFE];
        for u in t.encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b
    } else {
        b"Comment: caf\xE9\r\r\nRe: -0.75\r\r\nIm: 0.1\r\r\nIterations: 50000\r\r\n".to_vec()
    };
    let d = crate::txt_location::decode_location_bytes(&bytes).expect("the seed is text");
    let findings = crate::txt_location::findings(&d.text);
    crate::PendingTxt {
        text: d.text,
        source: r"C:\Users\robin\Downloads\spiral-1e60.fdn.txt".into(),
        info: d.info,
        findings,
        ask: both,
    }
}
