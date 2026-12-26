# Changelog

All notable changes to Fractadyne. Versioning is `MAJOR.MINOR.PATCH` (Cargo) plus an
auto-incrementing **build** number (bumped by `build.rs` on every recompile) shown as
`v0.2.0 (build N)` in the title bar, Help menu, and exported image metadata.

The project enters tracked versioning at **0.1.0**; entries below summarize the state
at that point and changes after it. From **0.1.1** on, the patch version is bumped for each
new functional enhancement; a **minor** bump (e.g. 0.2.0) marks a milestone that rolls up a
run of patch releases. The `0.2.0` entry summarizes **0.1.29 – 0.1.68** by theme — per-version
detail is in the git history.

## 0.4.0 (2026-12-26)

0.4.0 rolls up its pre-releases, `v0.4.0-beta.1` to `v0.4.0-beta.6`, and the fixes made after
beta.6. The themes:

- **New ways to color the outside.** Orbit shape, a new method, colors each point by one of seven
  measures of the path its orbit takes, such as how sharply it turns, the area it sweeps or how far
  it travels. Fringe, another, draws dark lines along the set on a light field whose colors turn once
  around every feature. Angle phase, Binary decomposition and Rays color by the angle at which each
  orbit escapes, over other methods. Under Smooth iteration, a statistic of each orbit can light and
  shade the colors (Layer), be lit as a surface (Bump), break up the highlight (Gloss) or feather the
  bands (Band texture). Custom coloring runs a short program of your own on the graphics card and
  recolors the view each time you save it.
- **New ways to color the inside.** By the period of the cycle each orbit settles onto, by how
  quickly it settles (Basins), by the distance from the edge, or by the orbit's shape. In the
  Mandelbrot set the first three work to about 1e28×; beyond that the inside keeps one color.
- **Orbit traps.** Thirteen new shapes join the point, the cross and the circle: a line, polygons, a
  star, waves, ripples, a vibrating ring, polygon and drum, and Outline, made from your own drawing
  or text. A trap can be moved, turned and sized, and its phase animated. Tail only lets a trap draw
  in deep views, which used to come out one color, and the inside can have a trap of its own.
- **More control over the colors.** Scale, Wrap, Steps and Equalize set where the palette's colors
  fall; Brightness, Contrast, Saturation and Blend in OKLab change how they look. Edge shading
  outlines the set, equipotential lines draw contours that hold at every depth, and relief lighting
  gains a highlight. The dual view can color its Julia set to match the set beside it. Every slider
  in Coloring and Effects goes back to its default on a double-click. One new palette, Dawn Meadow,
  brings them to 191.
- **Masses, mirrors and lenses.** Up to four masses pull or push the orbits, so the set grows hooks,
  curls and buds, and they can move in each other's pull while you watch. Up to four mirrors and
  lenses reflect or bend the orbits, so the set is mirrored, folded or magnified behind them. Both
  work at depth, more slowly, with the Mandelbrot set, the Multibrot sets, Burning Ship and their
  Julia sets.
- **Turn the view.** A dial, Ctrl+drag or the `[` and `]` keys turn the picture about its center, and
  exports, tours and zoom videos turn with it. An auto-zoom that aims at a Misiurewicz point turns the
  view as it goes down, so the spiral holds still on the screen.
- **Find anything with Ctrl+P.** One field finds every command, fractal, coloring method, palette,
  place, bookmark, setting and Help topic by name, and shows a setting where it lives. The app's own
  settings are one window, File ▸ Settings. The status bar lists what is animating, P pauses it all,
  and Color ▸ Turn off extras switches every effect and overlay off and back on. It also says what a
  view is working on, and about how long is left.
- **Tours.** A tour can change the coloring, turn the view, cycle the colors, move the masses, mirrors
  and lenses, draw orbits step by step, and frame the dual view's Julia pane. Three new showcase tours show
  every coloring method, the masses, and the mirrors and lenses.
- **Formulas and Life.** A custom formula can have sliders of its own that redraw even a deep view as
  you drag them, and its parameters can glide in a tour. Slice tilts a formula's picture into one of
  its parameters. Eight quaternion fractals and Newton's basins join the collection, 65 formulas in
  all. Life universes have colorings of their own, such as each cell's age or the trail it leaves.
- **Exports and zoom videos.** Images export to JPG, AVIF and GIF as well as PNG and OpenEXR, each
  with the view inside. Zoom videos draw Decomposition and the escape angle's colorings, and name the
  options they cannot draw before they start. Large exports with relief lighting have no seams.
- **Faster.** Deep Julia views with an inside draw many times faster (about 5 s to 0.07 s at one view),
  and so do deep Mandelbrot views colored by Decomposition (a minute to a third of a second at one). A
  small tour renders in a fraction of the time (4.4 s to 0.5 s for 61 frames at 480x270), and a new
  value of a custom formula's parameter no longer waits for a compile of about 1.4 s. All were timed
  on an RTX 3080.
- **Truer pictures.** Near deep minibrots, past about 1e77×, the distance to the set is now right, which
  changes every coloring and effect that reads it. Smooth colors stay smooth at millions of iterations.
  "Normalize deep colors" judges the finished picture at any depth, so some shallow Julia sets show
  clean rings where they were speckled, among them the one the dual view opens on. Two tilted formulas
  of the collection drew wrong deep pictures; load them from the collection again.
- **Steadier.** The first start after an update opens its window at once and says what it is waiting
  for. A view that needs a very long reference orbit no longer closes the app, deep views finish
  smoothing instead of starting over, and the dual view opens in its right colors. Zooming a Burning
  Ship, Tricorn, Celtic or Buffalo no longer flashes another picture, and Home is no longer drawn 8
  times too large. The window no longer freezes while the graphics driver prepares a shader. A view
  settles in the same colors every time, one just opened sharpens without being touched, and one with a
  mirror, lens or mass reaches full resolution in a large window and exports at high iteration counts.
  Supersampling is held to what the graphics card's memory can take. Packages with published security
  problems are updated.
- **What moved.** The control panel's Advanced section, the File menu's Settings items and Reset
  application state are now in File ▸ Settings. Auto-zoom's priority and target are in Controls ▸
  Navigate, and glitch correction is in the Export window alone. "Log color scale" is now Scale, with
  more curves. The relief light's angle is in degrees; older view files and tours keep their light, but
  a script that passes `--light-angle` in radians needs changing.

Every change since 0.3.0, newest first:

- **A view you open sharpens by itself.** Left alone after it opened, a view could stay on its rough
  first picture until the mouse moved over the window. It now always goes on to the finished one.
- **A view settles in the same colors every time.** The palette is fitted to the picture's values, and
  a view refined piece by piece was fitted to its rough first version, so the same view could come out
  in different colors each time it was opened, above all in Orbit shape, an orbit trap or with a layer.
  The fit now comes from the finished picture, so the colors may shift a little as it completes. A view
  opened in Orbit shape or an orbit trap no longer starts as one flat dark color either.
- **The status bar says what a view is working on.** While the spinner turns in a view's corner, the
  status bar names the work: "preparing shaders 12 s", "building reference", or "refining 12/64" with
  about how long is left. Hover over it for what each one means.
- **L-systems: a curve drawn only in part says so.** With Draw on below 100%, the panel and the status
  bar went on counting the whole curve as drawn, so it looked like a picture that had not finished. They
  now count the part on screen, and the panel says how much of the curve that is.
- **Life stops when nothing is left alive.** Play and Step now stop by themselves once the population
  reaches zero, instead of counting generations of an empty universe. Play, Step and Reset, with the
  speed, the generation and the population, are now the first controls in the panel's Life section.
- **Views with a mirror, lens or mass export at high iteration counts.** In a coloring that follows
  the whole orbit, such as stripes, an export with more than a few thousand iterations was refused
  ("Export failed: not run: with masses..."), even where hardly a point needed that many. The export
  now starts each part of the picture at a safe count and goes higher only where a point needs it.
  A view with points that would keep the graphics card busy too long in one go is still refused, and
  the message now names mirrors and lenses and says which iteration count works. A second graphics
  card that can't render such a view is no longer asked again every frame.
- **Delete removes the selected mass, mirror or lens.** Click its marker on the view, or open its
  settings in the Controls panel, and press Delete. The selected one's marker is now highlighted, so
  you can see which one goes. Delete does nothing while you type in a field, or when the selected one
  isn't on screen.
- **The window no longer freezes while graphics shaders are prepared.** The first time a view needs
  a shader, such as for a mirror or lens zoomed past about 15,000×, the graphics driver can take a
  minute to prepare it, and the window stopped responding until it was done. Now the last picture
  stays up and follows your zooming and panning, with the spinner beside it, and the new picture
  appears when its shaders are ready. This doesn't yet cover custom formulas or the OpenGL backend,
  where the window still waits.
- **Views in a coloring that follows the whole orbit, such as stripes or Orbit shape, sharpen fully.**
  With a mirror, lens or mass in the view, and a large window or a high iteration count, such a view
  could stop refining early and stay soft, or blocky, for good, above all after the window was made
  larger. It now goes on to full resolution, and the finished parts appear as they are ready when the
  picture on screen is still blocky. When the window changes shape, the last picture keeps its
  proportions instead of being stretched, and the new one fills in around it.
- **Palette and method previews no longer flash while the view refines.** At rest, a deep view is
  calculated up to 24 times over to smooth its edges. The thumbnails of Browse palettes and Preview
  methods could be drawn part-way through one of those, and went black, or half black, several times
  before they settled. Now they are drawn only from a finished picture and keep it while the view
  gets smoother. Opened part-way through, the palette browser shows its palettes as strips for the
  moment until there is one.
- **Help describes every coloring control.** Help ▸ Coloring & options listed the methods and
  effects of two releases ago. It now covers every coloring method, every choice for the inside,
  the palette's controls, relief, glow, edge shading and equipotential lines, in the words the
  controls' own tooltips use, in all 15 languages. A few outdated tooltips are corrected: relief
  and the distance glow also work on Phoenix, and an orbit trap can be any of its shapes. Seven
  texts whose translations had missed later additions, such as what "Always fit range" does with an
  orbit trap, are complete again in every language.
- **Packages with published security problems are updated.** The update check, the render farm's
  encrypted connection and the reading of JSON files rest on open-source packages, and the versions
  in use were on the RustSec list of security problems. The fixed versions are in.
- **"Normalize deep colors" judges the finished picture at shallow depth too.** The setting steps in
  where the palette would turn to speckle. A quickly drawn view was judged by the rough preview shown
  while it opened, so the same Julia set could come out normalized beside one Mandelbrot view and
  speckled beside another. It now gets the same colors at any depth, and the dual view's opening
  picture shows it: the Julia set's spirals are clean rings. A view near the limit also keeps its
  colors while it moves, where it could change them at each start and stop.
- **A deep view in a small window opens without a blank picture.** In a small window (640x480, say)
  a deep view could open on a blank picture, which stayed until the view had been calculated a
  second time. The app had counted parts of the calculation that were never sent to the graphics
  card. The same slip could leave an unfinished picture passing for the finished one when a tour or
  video render started while the view was still calculating.
- **Turning a setting off and on again redraws the whole picture.** While the app is still finding
  how much the graphics card can draw in a frame, a costly picture is drawn in tiles. Changing it to
  one that needs no tiles and then back (Turn off extras, then Turn extras back on) could redraw only
  the last tile, and the rest kept the other picture, gray and half done, until the view moved.
- **The "working" spinner stops when a shallow view is finished.** A view that started building a
  reference orbit and then no longer needed one (shallower than about 1e4) went on counting as
  busy: the spinner kept turning over a finished picture, and the app kept redrawing it. A saved
  view just past that depth did so every time it opened in the dual view, whose narrower pane shows
  it a little shallower.
- **The dual view opens in its right colors.** As the dual view opens, it first shows a quick
  preview that stops after a few hundred iterations. The color range measured from that preview
  could pass for the finished picture's, and the colors stayed squeezed into too short a range,
  with bands that should not be there, until the view moved. One saved view at 1e4 opened with
  the wrong range in both panes in all 12 tries, and the Julia pane beside a view at 1e148 in most.
  The range now comes from the finished picture.
- **A view that needs a very long reference no longer closes the app.** Since 0.3.0, a live view
  whose reference orbit passed about 6.1 million iterations wrote past the end of a graphics buffer
  and Fractadyne closed; so did a saved orbit of that length, on opening it again. The live view now
  stops the reference at the length the graphics card can hold (about 6.1 million with a 1 GiB
  buffer, less on cards that allow less), and the status bar says "depth limit" where that cuts the
  view short.
- **A deep view finishes smoothing instead of starting over without end.** A deep view is first
  drawn with a shortened reference while the whole one is computed. The colors measured from that
  first picture could pass for the finished picture's, and the smoothing then started over many
  times a second for as long as the view stayed open. At one test view (1e148, 800,000 iterations)
  this happened in 6 of 10 openings, and now in none of 10.
- **A right-drag zooms by a box in the dual view too.** In the view that shows the set and its
  Julia set side by side, a drag with the right button did nothing, though the README lists
  right-drag as a box zoom and the single view has it. On either pane it now draws the same box as
  Shift+drag and zooms to it on release.
- **Lighter frames with a palette list or the command palette open.** The preset palettes are
  baked once and kept rather than again every frame, so with the panel's Palette list open its
  CPU time drops from about 3.3 to 1.5 ms a frame (the holidays and the collections lists
  likewise, measured on an RTX 3080 machine). The command palette builds its list when it opens and ranks it again only when what
  is typed changes, and the status bar keeps its center readout until the view moves, which
  matters at deep zooms.
- **A formula nested too deep is refused instead of crashing the app.** A custom formula nested
  more than 64 levels (parentheses, bars, calls or signs) used to overflow the stack and close
  Fractadyne, from a view file, a PNG's saved view, a pasted location or a render farm's bundle;
  it now gets a formula error like any other.
- **A session value this version does not know is named at start-up.** A session file holding a
  choice this build does not recognize (a misspelled trap shape, say) used to load that setting as
  its default without a word. It now loads as a partial load, named in the start-up notice and the
  log, and the file is left as it was.
- **EXR files are written whole.** The EXR writer now writes to a temporary name and renames it
  when done, as the PNG writer does, so a killed render, or a second farm machine reading the
  folder, never sees a half-written frame.
- **Smaller fixes.** Folders and files whose path holds `#`, `%` or `?` open from the app (the
  `file:` links it hands the system are escaped). A malformed `.ggr` gradient can no longer ask for
  a huge allocation by its segment count. The render farm's controller holds at most 32 connections
  waiting for their handshake, 4 per address. `--selftest` counts a render that fails with a GPU
  error as a failed check on every card, rather than leaving the check out.
- **Path length, Mean step, the inside by the orbit's shape, and the Dawn Meadow palette.** Orbit
  shape's Shape list gains Mean step, how far each orbit moves a step on average, and Path length,
  the whole distance it travels, colored by its log. The Inside list gains Orbit shape: with the
  Orbit shape method, the inside is colored by the same measure through the inside palette, spread
  over the inside's own range. With Path length the main cardioid fills with rings by how far each
  orbit travels before it settles; in the bulbs, where orbits never stop moving, the iteration
  limit sets the length; deep in a minibrot, whose orbits all follow one cycle, the inside is one
  color. Under any other method the choice is grayed and says why, and a view that has it keeps a
  one-color inside. A new palette, Dawn Meadow, climbs from dark indigo through teal and green to
  yellow, for reading a measure from low to high; it sits last before the Holidays. Also
  `--orbit-shape step|path` and `--interior shape`.
- **The top bar fits one row in every language at 1280 px.** In German, Spanish, French,
  Indonesian, Italian, Polish, Portuguese, Russian, Turkish and Ukrainian, the top bar's last buttons
  dropped to a second row in a window 1280 px wide (the size a new window opens at), and in an
  L-system the tour's play button too. Where the bar would not fit, it now narrows the gaps between
  its buttons just enough to fit on one row; where it fits already, as in English, nothing changes.
  A window too narrow even for that still wraps the bar onto two rows, as before.
- **A Life universe's and an L-system's top bar fits one row.** In a window 1280 px wide, the
  language menu used to drop to a second row of the top bar in those two views (in an L-system, with
  the tour's play button and full screen). Their toolbar now leaves out two buttons that do nothing
  new there: Auto-zoom, which has no fractal edge to dive into (on a Life universe it left the
  pattern for a point of the Mandelbrot set and ended inside a single cell), and Reset view, which
  does what Zoom home does there. In those views Tools ▸ Auto-zoom is grayed with the reason, A says
  why instead of starting a dive, and the panel's Auto-zoom settings are left out. The fractal picker
  fits its name there, and the L-system's −, order and + sit together as one stepper.
- **The menus and the toolbar say what Ctrl+P says.** Each menu command and toolbar button now takes
  its name, shortcut, icon and hover text from the same list as the command palette, and runs the same
  way, so the three cannot drift apart. What you see is the same with a few small gains: a grayed
  item now says why when you hover it (Undo with nothing to undo, Close tour player with no tour),
  Open view or location… says what it opens, and Ctrl+P shows Backspace beside Ctrl+Z and Ctrl+Y.
- **Color menu: Always fit range, Scale and Equalize are in Controls ▸ Coloring only.** The menu
  keeps the methods, the palettes, Normalize deep colors, Reset coloring settings and Turn off
  extras; its last line now names the three that moved. The orbit overlay's switch reads the same in
  the Tools menu and Overlays, as the minimap's does in the View menu and Overlays (each had a
  hover text of its own).
- **One mass or mirror open at a time.** In Masses, mirrors and lenses, each mass and each mirror or
  lens now shows one header row: its name, its pin or its sides, its delete button and, folded, a
  line saying where it is. Only the one you choose shows its sliders, so four masses and four mirrors
  no longer fill the panel with some sixty rows. Click a name or its arrow to open it (the one open
  before folds), or click it again to fold it. A click on a mass's ring or a mirror's line in the
  picture opens it too, opening the section and bringing its rows into view; with click-to-zoom on,
  that click picks it instead of zooming. A new mass or mirror opens on its own, to be set.
  Dragging a marker works as before. Help's masses and mirrors pages say so.
- **Turn off extras, and back on.** Color ▸ Turn off extras switches off every layer, effect,
  animation and overlay at once, for a plain look at the fractal: band texture, layer, bump, gloss,
  binary decomposition, relief lighting, the glow, edge shading, equipotential lines, rays, the seven
  animations, the orbit overlay, and the masses' distortion grid and trails. Only the switches change:
  every slider keeps its value, so an effect switched back on looks as it did. The fractal, the view,
  the method, the palettes, the inside, iterations and quality, the masses, mirrors and lenses, and
  the minimap, performance panel and timestamp stay as they are. The item then reads Turn extras back
  on, which switches on exactly the ones that were on, the lists' own choices included, until you
  change a switch, change the fractal or open a view. Ctrl+P finds both. Nothing about it is saved.
- **Ctrl+P lists a switch before the rows under it.** Typing "edge shading" put Edge shading ▸ Width
  first, so Ctrl+Enter there showed the Width slider instead of switching edge shading on. The same
  went for equipotential lines and the other switches with rows grouped under them.
- **One place to see and pause what is moving.** Seven things animate the picture on their own: the
  palette's colors, the relief light, the glow's bands, a trap's phase, the orbit's racing dot, the
  masses' motion and a Life universe. While any of them is on, the status bar shows Animating; a click
  lists the ones that are, each with its own switch, and Pause all. Pause all freezes them where they
  are and turns nothing off, and while paused the graphics card rests: at depth, a turning trap
  phase recalculates the whole picture at every step. Resume goes on from where each stopped. P does
  the same from the keyboard, and Ctrl+P finds it as "Pause all animations" or "Resume animations".
  Something you start while the others are paused runs. The pause is not saved.
- **Each animation has its own speed.** Rotate light, Animate glow and Animate the phase ran at the
  palette animation's Speed, so slowing the light slowed the colors too. Each now has its own Speed
  row right under its switch, grayed while it is off, and the Coloring section's Speed sets the
  palette's animation alone. A session saved before this starts each of them at its saved palette
  speed, so nothing moves differently until you change one. Ctrl+P finds the light's and the glow's
  by the switch's name and "speed" ("light speed", "glow speed"); the phase's is with the trap's
  other rows, found through Trap shape.
- **Ctrl+P tells edge shading's rows from the equipotential lines'.** Both have a Width, a Strength
  and a Color, and the palette listed each pair as two identical rows. Each row now shows the switch
  it is under (Edge shading, Equipotential lines) in its place, and "edge width" or "line color"
  finds the one meant.
- **Every overlay in the control panel's Overlays section.** Besides the orbit overlay and the
  minimap, Overlays now holds Show timestamp and the live render panel: its size (Off, Strip, Panel,
  Full) and, under it, its opacity. What moved:
  - View ▸ Live render panel ▸ Opacity (a slider inside the menu): now Controls ▸ Overlays, under
    Live render panel. The View menu keeps the panel's sizes, and B still cycles them.
  - Show timestamp: also in Overlays; View ▸ Show timestamp stays.

  Overlays opens at start when any of them is on, unless you closed it. Ctrl+P finds the opacity in
  its new place, by "opacity" or "live render panel opacity".
- **The top bar fits on one row at 1280 px again.** Since the search button joined the bar, the
  language menu at its end wrapped onto a row of its own in a 1280 px wide window. When its name does
  not fit, it now shows its icon alone, with the language's name on hover; wider windows show both,
  as before.
- **File ▸ Settings… is a window, with the control panel's Advanced section in it.** The app's
  preferences were in a File submenu, the panel's Advanced section and the View menu; they are one
  window now, in groups. What moved:
  - Display: the theme, UI scale and frame-rate cap (from File ▸ Settings), the language (the
    toolbar's language menu stays), and Show "Fd" watermark (from the View menu).
  - Rendering: Live render budget, Min motion resolution, Prefer detail while zooming, Second
    graphics card, BLA acceleration and Series approximation (from Controls ▸ Advanced).
  - Files: Snapshot (from File ▸ Settings), Sound when a render finishes (from Controls ▸
    Advanced) and Reference cache… (from File ▸ Settings).
  - Updates: the release track, Stable or Beta, and Check for updates on launch (from File ▸
    Settings).
  - Reset application state…, red and last (from the File menu).

  Glitch correction is in the Export window alone; it was also in Advanced, though it only ever
  applied to exports. Ctrl+P finds every row of the window by its label, opens the window and rings
  the row; the theme, UI scale, frame-rate cap, snapshot and update rows could not be found before.
  The Welcome window's theme, "Fd" mark, update and language controls are now the Settings window's
  own, and its "More in File → Settings" line opens the window.
- **One switch for the "Fd" mark.** View ▸ Show "Fd" watermark and the Welcome window's Show "Fd"
  mark were two saved switches, and the mark showed only with both on: after turning it off in the
  Welcome window, the View menu's box stayed ticked and did nothing. It is one switch now, in the
  Settings window and the Welcome window; a session where either was off keeps the mark off.
- **The control panel: Quality above Coloring, and auto-zoom's settings in one place.** Quality now
  comes right after Navigate, so Iterations is on screen without scrolling past the coloring's rows.
  Auto-zoom's settings are one group, Auto-zoom, at the end of Navigate, and under that heading their
  labels leave out "Auto-zoom". What moved:
  - Controls ▸ Advanced ▸ Auto-zoom dive limit, Auto-zoom priority and Auto-zoom target: now
    Controls ▸ Navigate ▸ Auto-zoom ▸ Dive limit, Priority and Target.
  - View ▸ Show auto-zoom target: now Controls ▸ Navigate ▸ Auto-zoom ▸ Show target.
  - Tools ▸ Priority (Speed, Quality) and Target (Detail, Misiurewicz point): removed, as they were
    copies of the panel's rows.

  Ctrl+P finds each of them in its new place, by its new label or by the old one ("auto-zoom
  priority"), and shows the Auto-zoom heading in its place. Tools ▸ Auto-zoom, the A key and the
  toolbar's helm still start and stop it. The Help topic on auto-zoom now says where its settings
  are (it still sent priority to the Tools menu).
- **Find a setting (Ctrl+P), shown where it lives.** The command palette now also finds the control
  panel's settings, 74 of them, by their label in the language in use or in English. Enter opens
  the panel and the setting's section, scrolls to its row and rings it for a moment; Ctrl+Enter
  switches an on/off setting without leaving the palette. A setting the coloring method hides (the
  trap's shape under Smooth, the stripe's density under another method) is listed with why, and
  Enter rings the Method row where it is chosen; one the fractal or the view does not have says so.
  An equal match puts a command before a setting.
- **The control panel's sections remember being open or closed** from one session to the next.
  Effects and Overlays now open at start when something in them is on, unless you closed them.
- **Find a command (Ctrl+P).** A field over the window finds, by name, every command of the menus
  and the toolbar, the fractals, the three ways to show one (the set, its Julia set, both), the
  coloring methods, the palettes, the Navigate menu's places, your bookmarks and the Help topics.
  Enter runs the one chosen exactly as its menu item does; Ctrl+Enter switches an on/off command and
  leaves the field open. Each row says where the command lives in the menus, its shortcut, whether it
  is on, and why it cannot run now when it cannot (auto-zoom in the dual view, for one). It finds
  names in the language in use and in English, ignoring accents. Before anything is typed it lists
  the commands used most recently, kept on this machine only. Also on the toolbar (the magnifier
  after the menus) and in Help ▸ Find a command…. The first stage of `design/command-palette.md`;
  the control panel's settings come next.
- **Fixed: a mirror or lens added while the masses had moved did nothing.** Once the masses' motion
  had a time past 0, the picture took the masses from the motion as it was first worked out, and with
  them the mirrors, lenses and orbit momentum they had then. A mirror added afterwards showed its
  marker but did not act on the picture or the orbits drawn, and changing a mirror, a lens or the
  momentum changed nothing until a mass was moved or the app was restarted. Now the picture always
  takes the mirrors, lenses and momentum as they are set. The self-test checks both (`mass-motion`).
- **The mirrors and lenses showcase has a chapter of orbits through a lens** (`tours/optics-showcase.toml`,
  now 3 min 40 s). Every orbit starts at 0, so the first steps of nine orbits are rays from one point:
  as a lens across them gains power they leave it parallel, meet at a point beyond it, and then
  spread. The star-shaped orbit of the mirror's example is drawn in by a converging lens and thrown
  out by a spreading one, and a parabolic mirror sends the rays from its focus back parallel.
- **Fixed: a frame of a dual-view tour reopened with the wrong split and Julia pane.** A rendered
  frame carries its view, so opening it in the app goes to the same place. A dual-view frame
  carried the divider and the Julia pane of the session the tour was rendered from, not the ones
  the tour sets (`dual_split`, `julia_view_*`): a frame of the three-body film reopened with the
  session's divider and its Julia pane elsewhere, unturned. Now the frame's own go in. The self-test
  checks it (`tour-frame-view`).
- **Fixed: a render farm left a held shot to whichever card reached it first.** A still must come
  from one kind of graphics card, and in a four-card render of the optics showcase its closing still
  went to the slowest card for those frames: the other three stood idle for 92 minutes while a card
  four times faster waited. A held shot now goes to the cards that would finish it soonest, measured
  on the frames beside it; a card with no measurement there renders one frame of it to find out; and
  a shot already started moves, once, when another card would finish it in half the time, rendering
  again the frames the slower card did. In a simulation of that render, it now ends in 74 minutes
  instead of 108.
- **Fixed: a tour render whose frames take longer than 10 seconds reported failure.** Each deep
  frame logged "possible hang" while it rendered, and the run's log check turned a finished render's
  success into failure (a render farm counted such runs complete anyway). A tour render now shows the
  watchdog that its frames are working, and a frame that truly stops is still reported. The same for
  the first deep frame after an update, while the graphics driver compiles its shaders again: that
  can take a minute and a half, and the watchdog now allows five minutes for a compile.
- **Trails can have a palette, fade, and look like comets, and tours draw them.** Under Masses >
  Trails: Colors (white as before, the picture's own palette, or a palette from the list, running
  along each trail from its tail to the mass), Fade toward the tail, Width, and Comet, which draws a
  trail at full width at the mass and thinning to nothing at its tail. A tour draws the trails in its
  frames and in live playback from a keyframe's `mass_trails` on, with `mass_trail_colors`,
  `mass_trail_fade`, `mass_trail_width` and `mass_trail_comet` (tours format 12; the fade and the width
  glide).
- **A tour can frame the dual view's Julia pane**: `julia_view_re`, `julia_view_im`,
  `julia_view_zoom` and `julia_view_rotate` (format 12) center, zoom and turn it, gliding between
  keyframes as the camera does. Before, a rendered tour always showed the Julia set centered on 0 and
  unzoomed, whatever the window showed.
- **Fixed: a rendered dual-view tour drew the inside flat** where it was colored by the orbit trap
  with its fit, and the window spread the palette over it. Each pane is now fitted to its own values,
  as the window fits them; the same for a dual view rendered with `--render`.
- **Mirrors and lenses.** Up to four can be placed on the plane beside the masses, under Masses,
  mirrors and lenses in the Controls panel: a flat mirror, a curved mirror on a circle's arc, a
  parabolic mirror and a thin lens. Where a step of an orbit crosses one, the rest of the step is
  reflected by a mirror or bent by a lens, so the set is mirrored, folded or magnified behind it.
  Each has a strength, to fade it in, and a mirror has a bounce: above 0 an orbit leaves it faster,
  below 0 slower, down to sliding along it. A mirror or lens can act from one side only and let
  orbits from the other side straight through, like a one-way mirror. They take hold softly by
  default (Edge softness), so the picture has no cut where an orbit only just meets or misses one;
  at 0 the edges are hard. On the view each is drawn where it is: drag it to move it, an end to
  stretch it, and its filled handle to curve it, focus it or widen it. The orbit overlay turns where
  its orbit meets them. They work at depth (checked against high-precision orbits to 1e60x) with the
  Mandelbrot set, the Multibrot sets, Burning Ship and their Julia sets; with masses, the masses
  pull first. Also `--element` and `--element-softness`, and the same in view files (format 12),
  tours (format 11, where they glide from keyframe to keyframe) and the session.
- **A showcase tour for the mirrors and lenses** (`tours/optics-showcase.toml`, 2 min 46 s): each
  kind of mirror, a lens passing through zero power, one-way mirrors, bounce, an orbit bouncing along
  a mirror, a Julia set through a lens, and a dive to 1e20x beside a parabolic mirror.
- **The self-test checks the mirrors and lenses.** A new group, `optics`, checks deep pictures with
  them against orbits computed at high precision, in the window and in exports, and the fast
  shallow mode against a double-precision copy of the same arithmetic.
- **The orbit overlay follows the masses.** Show orbits drew the path a point has without them
  (0.4.0-beta.2), so with a mass placed the line and the picture did not belong together. It now
  draws the orbit the picture is made from, with the masses' pull, falloff and momentum, at any
  depth, as tours do. A rendered tour also draws the orbit of the fractal it shows (it was always
  the Mandelbrot set's) and as the window draws it, its line as wide on a large frame as on a
  small one.
- **Tours can show what a mass does to the orbits.** Five new keyframe settings (tour format 10):
  `orbit_steps` draws an orbit that many steps long and glides, so an orbit can draw itself on step
  by step; `orbit_unbent` adds the same orbit without the masses, faint and gray behind it;
  `orbit_count` and `orbit_to` draw up to 64 orbits at once, each its own color; and `orbit_style =
  "dots"` marks only where each step lands, for orbits that trace a curve. The masses showcase tour
  has a new chapter made with them: one orbit bent by a pull and a swirl and thrown out of the set by
  a push, then the rings of a Siegel disk, which the slightest pull winds into a spiral.
- **A mass's marker shows how strong it is.** Four arrows round it point the way the mass moves the
  orbits: in for a pull, out for a push, round it for a swirl, and between those for a mass with
  both. They grow with the strength, twice as long at four times the pull, on the view and in tours,
  live and rendered.
- **A swirl's marker turns the right way.** The arc round a mass with a swirl turned against the swirl
  (0.4.0-beta.2): counterclockwise for a positive one, which moves the orbits clockwise. The picture
  and the distortion grid were right.
- **A render on several cards from the command line reports its log check again.** `--render-tour`
  with `--gpus all` ended with "NO VERDICT" although the render was complete: the process that hands
  out the frames wrote into the same log. It now has a log of its own.

- **A new orbit trap shape: the vibrating ring.** A ring in one of its modes of vibration, with 2
  to 24 lobes swinging in and out (Lobes, Amplitude). As a standing wave, the phase swells and
  shrinks alternate lobes in place, passing through a plain circle at 90°. As a running wave, the
  lobes travel round the ring, one lobe every 360°. Animate the phase to watch either move. Also
  `--trap ring-wave` with `--trap-wave`, `--trap-lobes` and `--trap-amplitude`, and the same keys in
  view files and tours. The first of the standing-wave shapes planned for 0.4.0-beta.2.
- **Another new orbit trap shape: the ripples.** Rings at an even spacing from the trap's center,
  as many as you like within its size (Rings), going on out to the escape circle and stopping there,
  so the outside stays smooth. The phase moves them outward, one spacing every 360°, with a new ring
  growing from the center, so the animation never jumps. Also `--trap ripples` with `--trap-rings`.
- **A third new orbit trap shape: the vibrating polygon.** A regular polygon of 3 to 12 sides whose
  edges vibrate like plucked strings between corners that stay put, in their first to eighth mode
  (Sides, Edge mode, Amplitude). The edges swing together, alternately (with an even number of
  sides), or in turn, which sends the swing round the polygon as the phase runs. Also
  `--trap polygon-wave` with `--trap-sides`, `--trap-edge-mode`, `--trap-edges` (together,
  alternate, in-turn) and `--trap-amplitude`.
- **A fourth new orbit trap shape: the drum.** The still lines of a round drum ringing in one of its
  modes: up to 8 diameters and up to 4 circles, the rim among them (Diameters, Circles), where a
  drumhead dusted with sand would gather it. The circles sit at the zeros of the Bessel functions,
  computed once, so the trap costs about as much as the vibrating ring. The phase turns the drum
  through its symmetry. Also `--trap drum` with `--trap-mode M,N`.
- **The drum can be a square plate too.** Its Chladni figure, the lines where sand gathers on a
  vibrating metal plate, for any two different mode numbers up to 8 (Drum: Square, Mode m,
  Mode n). The phase moves it through its family: the classic figure, a straight grid at 45°, the
  other figure at 90°, the other grid at 135°. Turn on a second mode and the phase blends the two
  figures instead. Also `--trap-drum square` and `--trap-mode2 M,N`.
- **Either drum can blend two modes.** Turn on Second mode and the phase moves the drum's still
  lines from one mode's figure to the other's and back, as a drumhead does between two resonances:
  the round drum's diameters and circles bend into curves on the way. A Suggestions menu beside it
  offers pairs that blend well, six for each drum. A second mode is never the first again (on the
  square plate, nor the first with its numbers swapped), since that figure would vanish at one
  phase and leave the drum still.
- **Life has its own colorings.** A Life view's Coloring section now offers colorings that suit a
  universe, in place of the fractal methods, which never reached it. Age shows how long each live
  cell has been alive, so still lifes stand apart from blinking and moving cells. Trail fades dead
  cells by how long ago they died, a long exposure of where the pattern has been. Birth generation
  draws growth rings where a pattern grows. Neighbors and Distance from center color live cells by
  how crowded they are and how far out. State, the look before, stays the default. Ages are counted
  from when the pattern loads or the coloring is chosen. View files and the session keep the choice,
  and the section shows only what colors a Life view: the palette and its look, and Offset.
- **Masses that pull or push the orbits.** Controls ▸ Masses places up to four masses in the plane
  the orbits move in (or `--mass X,Y,PULL` on the command line); each step of every orbit is pulled
  toward them, so the set grows hooks, curls and buds toward an attractor, and a negative pull bites
  holes in it and turns parts of it to dust. A mass's swirl turns the pull sideways round it and its
  softness sets how close in it is strongest; the pull falls off as 1/r, or as 1/r² (`--mass-falloff
  2`). Momentum (`--mass-momentum`) lets an orbit keep part of its last pull, which spreads the
  masses' effect further and adds speckle. A ring on the view marks each mass: drag it to move the
  mass, shallower than about 1e13x. They apply to the Mandelbrot set, the Multibrot sets, Burning Ship
  and their Julia sets. The window and rendered images draw them at any depth, past about 1e5x more
  slowly than without them, and with momentum more slowly still. Distance
  colorings and lighting are off with masses, and so are the minibrot finder, Go to's features,
  Misiurewicz browsing and snap zoom, which find the plain set's features; each grayed-out control
  says the masses are why. The Basins inside colors a Julia set's inside one color (the masses move
  the cycle it is colored by). The session, saved views, bookmarks, shared locations and exported
  images keep the masses, every setting exactly, and a tour's keyframes can place them and move them
  (`masses`, `masses_falloff`, tour format 7; `masses_momentum`, format 8).
- **The masses can move in each other's pull.** Give a mass a velocity, or pick a preset in the
  Masses section's Motion rows, and press play: each mass is pulled by the others as the orbits are,
  a push drives the others off and a swirl sends them round, and the set reshapes as they go. A
  pinned mass stays put, like a sun. The presets are a binary pair, a planet circling a sun, a
  rosette, a turning triangle and a figure eight; all but the rosette come back to where they
  started, so their motion loops. Each mass's arrow shows its velocity: drag its tip to change it,
  or Shift-drag the mass to throw it, and its trail shows where it has been. Masses ▸ Distortion
  grid draws a grid on the view bent the way the masses pull the plane: it pinches in toward a pull,
  bulges away from a push and twists round a swirl, and moves with the masses. The Time row scrubs
  the motion, and the same time puts the masses in the same places on every machine. Shallow views
  play smoothly; deeper ones go on one finished picture at a time. Saved views, the session and
  exported images keep the motion and its time (view format 11), a tour can play it (`masses_time`,
  `masses_preset`, a mass's velocity and pin; tour format 9), and the command line takes
  `--mass-time`, `--mass-preset` and a mass's velocity and pin. A tour can also show where the
  masses are and how they bend the plane, live and in rendered frames: `mass_markers` puts a ring
  on each mass that rides along with it, with a plus for a pull, a minus for a push and an arc that
  turns the way a swirl does, and `mass_grid` draws the distortion grid at a strength that can
  glide from keyframe to keyframe. A new tour, `tours/masses-showcase.toml`, shows the masses'
  pulls, pushes and swirls, then the binary pair, the planet and the figure eight in orbit round
  the set, with the markers and the grid on.
- **The inside can show how far each point is from the edge.** Inside ▸ Distance colors each bulb
  and minibrot by how far each point lies from its edge, through the inside palette: gradients that
  follow each component's shape in toward its middle, so the inside reads as shapes with depth
  rather than one flat color. It works on the Mandelbrot and Multibrot sets wherever the Period
  inside finds a period; elsewhere, and in a Julia set's inside, the inside keeps one color. Also
  `--interior distance`, and the same key in view files and tours.
- **Orbit shape colors by Mean |z|, and coloring hooks read the orbit's shape.** Shape ▸ Mean |z|
  colors each orbit by how far from 0 it stays on average, the value Jux colors by. A coloring
  hook reads the chosen kind as `l.shape`, its own mean (0 to about 2.5 for Mean |z|), whatever
  the method, and the panel shows the Shape choice while one does; the new example hook Mean |z|
  runs it through tanh. The shape is kept where the stripe average would be, so a hook reads one
  or the other. Also `--orbit-shape modulus`, and the same key in view files and tours.
- **A custom formula whose orbits settle shows its basins.** Where a formula's own test stops an
  orbit that settles (Newton's method, Nova, Magnet's fixed point 1), the pixel is now inside:
  Inside ▸ Basin gives each basin its own stretch of the inside palette, from the point its orbits
  settle on, banded by how fast they settle, and Inside ▸ Distance draws the edges between the
  basins from a distance estimate. Orbits that escape stay outside, as before. A new collection
  entry, Newton's basins, shows the three roots of z³ = 1; it, Nova and both Magnets open with
  Inside ▸ Basin. Before, every orbit the formula's test stopped drew as escaped, colored by its
  plain count, and a settled pixel with another inside (Solid, say) now takes that inside's color.
- **The Period inside shows in the window past about 1e4x.** There the window draws faster through
  another loop, which does not find the cycle, so the inside of every bulb and minibrot drew one flat
  color, though a rendered image colored it by its period. The window now keeps the loop that finds
  it for an inside colored by its period or its distance.
- **A rendered image keeps the Period inside with the trap's tail left on.** The Tail option under
  Trap shape stays on after a switch away from Orbit trap, where it changes nothing, but a rendered
  image read it anyway and took a way of rendering that cannot find the cycle: the inside of every
  bulb and minibrot came out black (0.4.0-beta.1). The tail now counts only where the trap is drawn.
- **A saved view keeps the stripe's settings for a coloring hook that reads it.** Views, bookmarks
  and shared locations wrote the stripe's density and tail only where the method or Smooth's
  textures drew the stripe, so a hook that read `l.stripe` over another method came back with
  whatever stripe settings were in use (0.4.0-beta.1).
- **The self-test no longer reads the graphics card as slow right after a cold start.** It times
  the card before its checks, and from a fresh install or update it does so straight after about
  12 seconds of shader compiling with the card idle. The card's clock had sometimes not come up
  yet, so the RTX 3080 read about 3.5 times slower than it does warm, and the check that holds
  the reading to the card's calibration failed (1 start in 3 here). The timing now runs twice, as the start-up
  speed check does: the first round brings the clock up, and a mode that reads much faster the
  second time is measured again.
- **A click on a slider soon after a double-click elsewhere no longer resets it.** A double-click
  on a slider puts it back to its default. The clicks were counted by time alone, wherever they
  landed, so one click on a slider within about half a second of a double-click on another slider
  or on the light's dial counted as a double-click there too, and reset it. Now both clicks must
  land on the same slider.
- **Two grayed-out buttons say why on hover.** The gradient editor's Save, before the gradient has
  a name, and the tour player's Render, for the built-in benchmark, which has no script file. Each
  had its reason written, but it was given in a way that only shows on a button that can be
  pressed.
- **The statistics layer, bump and gloss are fitted to each picture.** Their gray had a fixed
  middle and stretch, measured in the seahorse valley. Deep, an orbit's whole-orbit average settles
  at a level the place sets, so the layer clamped every pixel to black (the spiral in
  `validation/e4000-misiurewicz.fdn`, from about 2^40) or to white (a star-shaped target at
  2^40), and the bump and gloss went flat there. The gray's middle is now the picture's median
  value of the statistic, and the default contrast of 4 spreads its 1st to 99th percentiles from
  black to white: those views show their structure, and the seahorse valley looks as before. The
  live view measures the screen (a histogram on the graphics card that narrows to wherever the
  values are), and a `--render` or a rendered tour measures its own picture first. The Contrast
  slider is relative to the picture now.
- **Rendering a tour is faster, most of all at small sizes.** Every frame of a tour built the
  renderer's shader and pipelines again. A tour now builds them once and keeps them: a 61-frame
  480x270 tour took 0.5 s instead of 4.4 s, a 21-frame deep dive 0.7 s instead of 2.4 s (RTX
  3080), with every frame the same as before.
- **A deep view that holds its picture no longer resumes an old calculation when a new reference
  arrives.** At extreme depth the view holds its last picture while a reference orbit builds. When
  the reference arrived, that frame could still run the step it had planned for the old one: it
  resumed the finished calculation from per-pixel state the graphics card no longer held, drew from
  a blank state, and the log said `⚠WALK STATE GONE`. It happened every time at the
  `validation/e4000-misiurewicz.fdn` view (2.37e4000×), 35 to 55 s in. That frame now keeps holding
  the picture, and the next one starts calculating with the new reference.
- **A turned view no longer holds a black frame, and the panel no longer rounds what it shows.** The
  sliders for the view's rotation, the orbit trap's center, pivot, rotation and phase, and the light
  angle wrote the value back rounded to the decimals they show, every frame, whether or not they were
  touched. A view turned -126.7° then counted as turning on every frame and never drew its picture:
  in the dual view the Mandelbrot pane stayed black (seen at a minibrot turned to line up with the
  screen). And a value set more finely than its slider shows, such as a trap that Place on the cycle
  put on a cycle point or a view file's rotation, was rounded while the panel was open. The sliders
  now leave a value as it is until you move them.
- **The help says what `--interior-fit` does in a `--render`.** It said a `--render` keeps the
  inside's palette at the fixed rate, as it once did. Since 0.4.0-beta.1 a `--render` fits it to the
  trap values of its own picture, measured with one more pass, as a rendered tour's frames are; the
  help and TOURS.md now say so.
- **A render from the command line starts sooner.** `--render`, and the other modes that render
  once and exit (`--render-lanes`, `--render-iter`, `--render-zoom-video`, `--assemble`), no longer
  build the window's renderer, which only the live view uses: they have always built pipelines of
  their own. In 0.4.0-beta.1 that build had grown with the new colorings, and the workers it starts
  built more pipelines while the render ran, so a 4K `--render` took 0.1 to 0.2 s longer than in
  0.3.0 on an RTX 3080. It now takes 0.2 to 0.3 s less than in beta.1, about 0.1 s less than in
  0.3.0, and the pictures are the same, pixel for pixel.
- **A render farm's first render no longer hangs after an update.** Since 0.4.0-beta.1 a farm
  client's render process waited forever whenever its shaders took longer than 0.4 s to build, as
  they do the first time after an update of Fractadyne or of the graphics driver, and sometimes
  when two clients started together: the farm gave up on its test render after two minutes, and on
  a run after five, and tried again. It had hidden its window and then waited for a frame, which
  Windows never gives a hidden window. It no longer opens a window at all, and each run starts a
  little sooner. A test render that does time out now says what it was doing.
- **`--language` says when a language is not there.** Asked for one whose file is missing, Fractadyne
  used English without a word. It now says so, and lists the languages it has; a test or an offline
  render stops instead.
- **Help explains the masses.** Help ▸ Fractals has a section on them: how to add, move and play
  them, the grid, and what does not work with them.
- **A drag of Angle phase off 0 no longer stops.** In 0.4.0-beta.1 the line that says Angle phase
  is on was under Method, above the slider: it appeared as a drag left 0, moved the slider down a
  row, and the drag stopped there, just past 0. The line is under the slider now, so it moves only
  the rows below it.
- **Tours can change the coloring, and a new tour shows every coloring method.** A keyframe can
  carry a `coloring` table with any of `[render.coloring]`'s keys (tour format 6), so one tour can
  move from Smooth iteration to the stripe average to an orbit trap and on: a change takes effect as
  the camera arrives, and `transition = "dissolve"` crossfades it. Tours can also cycle the colors:
  a keyframe's `palette_offset` (palette cycles, format 6) runs along the glide to the next, so 0
  and then 2 runs the palette twice through its bands. `tours/coloring-showcase.toml` uses both:
  about five minutes through every coloring method and the options over them (the palette's wrap,
  steps, equalize, scale, contrast, saturation and OKLab blending; the traps, among them the wave
  with its harmonics, the square wave and a star turning about a pivot; the escape angle, angle
  phase and its lines; edge shading; the orbit's shape; relief with its highlight, band texture,
  bump, gloss and layer; the inside by period and by basins), then the Burning Ship, the Tricorn,
  Multibrot 3 and Newton's method, color cycling, and a dive to 1e30x that ends on the trap's
  tail, the view turning as it zooms, each caption up long enough to read. An older build warns
  before it plays a format 6 tour, which it would play in one coloring.
- **An orbit trap in the shape of your own text.** The Outline trap's Drawing row has Text… beside
  Load SVG…: type a word or a symbol and pick a font, and the letters' outlines become the trap, so
  orbits that pass near them color the view in the shape of your lettering. The window previews the
  outline as you type. The fonts are the five the app carries or any TrueType or OpenType file, so a
  symbol font gives symbols; a character the font cannot draw is named rather than left out. The
  view saves the outline itself, so it opens the same on a computer without the font. Picking the
  Outline shape with no drawing loaded now starts from text ("Fd") with the Text window open,
  instead of a file dialog. On the command line: `--trap-text TEXT` and `--trap-font NAME | FILE`.
- **A new coloring method: Orbit shape.** It colors each point outside the set by the shape its
  orbit draws as it runs, with four choices under Shape: Spikes (how sharply the orbit turns), Swirl
  (which way and how fast it turns), Area (the area it encloses around 0) and Swept area (the area it
  sweeps around 0). Each gives the same view a different texture to color by, smooth where the
  escape count makes bands. The palette is always fitted to the values on screen, and Scale and
  Equalize apply to it. At great depth every orbit follows the same path for most of its length, so
  the whole orbits' means differ little across a view; Tail only takes the shape over each orbit's
  last iterations instead. It works at every depth and in exports, tours, the Preview methods window
  (a picture for each choice) and custom formulas; zoom videos cannot draw it. On the command line:
  `--method orbit-shape`, `--orbit-shape KIND` and `--shape-tail N`. The other methods run as fast as
  before: the shape's code is compiled only into the frames colored by it.
- **Zoom videos draw Angle phase, Binary decomposition, Rays and Decomposition.** A zoom video is
  built from strips, and the Render zoom video window and `--assemble` refused these colorings,
  since they read the angle at which each orbit escapes. The strips kept that angle all along: now a
  video carries it into its frames, so they come out as a picture of the same view does, and
  Decomposition joins the methods a video can use. Strips kept from an earlier video have the angle
  too, so `--assemble` can recolor them this way. Colored by the angle, a video needs more graphics
  memory, which the window counts: a 1080p video with Binary decomposition took 0.9 GB instead of
  0.6 GB on an RTX 3080, and 2 to 4% more time a frame. The window's estimate also counts what Edge
  shading and Equipotential lines need with the palette's anti-aliasing off, which it left out.
- **The Preview methods window calculates its pictures without a click.** A method the view on
  screen cannot be recolored into needs a calculation of its own, and the window priced each one
  from a much smaller test picture scaled up by its pixels. On a fast graphics card that priced every
  one at several seconds when each took about a tenth of a second, so all of them waited for their
  Render button. Now the price follows what the card does with a small picture, so they come up by
  themselves, and resting the pointer on the window starts the ones still priced over the limit as
  well, the quickest first. A cell's Cancel button stops it, and it then waits for Render.
- **Deep Julia views with an inside draw many times faster.** In a deep Julia view every point of
  the inside ran to the iteration limit, and at a high limit that was nearly all of a frame's time:
  the rabbit's Julia set at 1e30x, 70% inside, took about 5 seconds at 80,000 iterations on an RTX
  3080. Now a point that has come close enough to the set's attracting cycle that it can never leave
  stops there, and the same view takes 0.07 s; at 5,000 iterations it is 5 times faster, at 80,000
  some 50 to 150 times. The pictures are the same, pixel for pixel. It applies where the inside is
  one color or colored by its basins; `--set CYCLE_STOP=0` turns it off for comparison.
- **The Basins inside colors the Mandelbrot set too.** Basins colored a Julia set's inside by how
  quickly each orbit settles onto the set's attracting cycle; in the Mandelbrot set every point has
  a cycle of its own, so its inside stayed one color. Now each bulb and minibrot gets rings by how
  quickly its orbits settle, worked out from its own cycle: one center in each, the same pattern in
  a deep minibrot as in the main cardioid, crowding toward the edge. Multibrot sets too. Where an
  orbit settles too slowly to repeat within the iterations, at a bulb's edge, and past about 1e28x,
  the inside keeps one color, as with Period.
- **Zoom videos say which coloring options they cannot draw.** A zoom video is built from strips
  that keep no statistics of the orbits, so Band texture, Layer, Bump and Gloss under Smooth
  iteration, an inside colored by the orbit trap or the basins, and a custom coloring that reads a
  statistic came out wrong in a zoom video, and nothing said so: the band texture went missing, a
  layer turned the video nearly black, and the inside turned one flat color. Now the Render zoom
  video window names them and keeps Render grayed out until they are off, and `--assemble` and
  `--render-zoom-video` refuse them by name.
- **A normalized export with Angle phase, Binary decomposition or Rays uses every graphics card.**
  Rendered with `--normalize --gpus`, such an export stayed on the window's card alone, as the
  split did not carry the escape angle these colorings read. Now each card brings it back with its
  tiles, and the picture is the same as one card's.
- **A formula's slider redraws a deep view as you drag it.** In a deep zoom, moving a custom
  formula's slider, or a tour gliding its values, kept the old picture on screen until the values
  stopped and the whole view was drawn again, which on a slow graphics card could take many seconds.
  Now the view draws small, quick pictures of the values you are at, as often as the card allows,
  and the picture of the values you stop at comes up within about a second. Where the whole view is
  inside the set, it can take up to 3 s longer than before on a slow card.
- **Color the inside of the set by its period.** A new Inside choice, Period, colors each bulb and
  minibrot by the period of the cycle its orbits settle onto, one color of the inside palette for
  each period, light at each bulb's center and darker toward its edge (or shaded by the orbit trap),
  with a strength to make the colors flat. Where an orbit settles too slowly to be found within the
  iterations, at a bulb's edge, and past about 1e28x, the inside keeps one color.
- **The window opens at once, and says why the first start takes longer.** The first start after
  Fractadyne or the graphics driver is installed or updated compiles the graphics shaders, which
  takes a while (about 10 s on an RTX 3080, longer on OpenGL), and until now the window stayed
  hidden all that time, with nothing on the screen or the taskbar. Now it opens right away with a
  screen that says what is happening and counts the seconds while the shaders build behind it.
  Later starts are as quick as before and never show it. On OpenGL the window cannot redraw while
  they build, and the screen says it may stop responding until they finish.
- **The console window says what it is.** Started from the Start menu, a shortcut or Explorer,
  Fractadyne opens a console window beside its own, and that window stayed blank, named after the
  program's path. Now it is titled "Fractadyne console" and starts with the version and what it is
  for: Fractadyne writes its error messages there, and closing it closes Fractadyne too. A terminal
  Fractadyne is started from is left as it was.
- **Six new orbit trap shapes.** Besides the point, the cross and the circle, the orbit trap can
  be a line, a square, a hexagon, a 5-point star, a sine wave or an S curve. Each draws a picture
  of its own: at the overview the shape itself shows around the set, and deeper each threads its
  own pattern of lines and curves through the filaments. All but the point and the circle turn,
  and all but the point, the cross and the line take a size. Place on the cycle works for every
  shape: one that passes through its own center (the line, the sine wave, the S curve) is moved
  onto the cycle point; a closed one (the polygons, the star) keeps its center and grows or
  shrinks until its outline reaches it. On the command line they are `--trap line`, `square`,
  `hexagon`, `star`, `sine` and `s-curve`.
- **The sine wave trap's phase, and its animation.** The sine wave trap has a Phase: the wave
  shifted along itself, a full wave every 360°, each phase drawing its own pattern of bands.
  Animate the phase cycles it over time at the Speed slider's rate; every frame calculates the view
  again, so the overview animates smoothly and a deep view slowly. The Speed slider now also works
  when only the light's rotation, the glow's bands or the trap's phase are animating. A view file
  keeps the phase (`trap_phase`, and `interior_trap_phase` for the inside's own trap), and on the
  command line it is `--trap-phase DEG`.
- **A phase for every trap shape that turns.** The cross, the line, the square, the hexagon, the
  star, the S curve, the sinc and a drawn outline now have the Phase slider too. It turns the shape
  on top of its rotation, and over 360° it turns it to the next position where it looks the same: a
  fifth of a turn for the star, a quarter for the square and the cross, a sixth for the hexagon, half
  a turn for the line and the S curve, a whole turn for the sinc and a drawing. Animate the phase
  spins the shape at the Speed slider's rate, looping with no jump, as it slides the waves. A phase
  of 0 leaves every view as it was, and a view file keeps it as `trap_phase` and
  `interior_trap_phase`.
- **Turn a trap around a point of your choosing.** Pivot x and Pivot y set the point the trap turns
  around, as an offset from its center: 0, 0 is its own center, as before. Off its center, the
  rotation and the phase swing the shape around the pivot, every shape including the point and the
  circle, and the phase then makes a whole turn every 360°, so Animate the phase sends the trap
  round and round the pivot. A view file keeps it (`trap_pivot_x`, `trap_pivot_y`, and the same for
  the inside's own trap), a tour's coloring can change it, and on the command line it is
  `--trap-pivot X,Y` and `--interior-trap-pivot X,Y`.
- **Two more orbit trap shapes: the sinc and the square wave.** The sinc, sin(πx)/(πx), is one
  peak whose ripples fade along the real axis. The square wave is added up from its odd harmonics,
  and Harmonics, a new row under its shape, sets how many: 1 is a sine wave, and more make its
  corners sharper and its sides steeper, each a little more calculation in every step of every
  orbit. The square wave has a Phase and its animation too, as the sine wave does. Place on the
  cycle puts the sinc's peak on the cycle point. Frames that draw neither keep the speed they had:
  the two shapes are compiled only into pipelines of their own, built in the background as
  Fractadyne starts. A view file keeps the count (`trap_harmonics`, and `interior_trap_harmonics` for the inside's
  own trap), and on the command line they are `--trap sinc`, `--trap square-wave` and
  `--trap-harmonics N`.
- **The sine wave trap's harmonics, overlaid.** A Harmonics row under the sine wave draws its
  harmonics over it, each at its height: 1 is the wave alone, as before, 2 adds the wave of twice
  its frequency, 3 the wave of three times, up to 32, braiding the bands it draws. Phase and its
  animation move them all together. A view file keeps the count (`trap_sine_harmonics`, and
  `interior_trap_sine_harmonics` for the inside's own trap); on the command line it is
  `--trap-sine-harmonics N`.
- **A turning trap phase stays sharp.** With Animate the phase on, the view was drawn blocky: every
  frame changed the trap, so it was always a fresh, quick picture made smaller to keep up, never the
  finished one. Now the phase turns a step each time the picture of the last step is finished, at
  the Speed slider's rate where the view keeps up and slower where it cannot, and the view shows only
  finished pictures, one sample a pixel while it turns. Turn the animation off and it supersamples
  as before.
- **Render the wave trap's phase turning.** A tour's keyframes can state the trap's phase
  (`trap_phase`, and `interior_trap_phase` for the inside's own trap), in degrees and never wrapped:
  it turns along the glide to the next keyframe, so 0 at one and 360 at the next is one full wave.
  Two keyframes at the same place hold the view still while the sine wave or the square wave
  travels along itself, played live or rendered by `--render-tour` as frames or an mp4. A new
  example does just that: `fractadyne --render-tour tours/trap-phase-cycle.toml --mp4`.
- **A rendered tour fits the orbit trap's palettes as the screen does.** With the Orbit trap method,
  "Always fit range" spreads the palette over the trap's values in view, and the inside's fit does
  the same for the inside's palette. A tour rendered with `--render-tour` used neither and drew
  its frames at the fixed rate, paler and flatter than the view it was made from. Each frame is
  now fitted to its own values, as the live view fits the screen, so the video looks like the
  view. Fitting a frame costs about a quarter more time at 2x2 supersampling. A frame depends on
  nothing but its own view, so one full turn of the trap's phase rendered once loops seamlessly.
- **Turn the view.** Navigate ▸ Rotation turns the picture about its center: a dial whose needle
  points where the picture's top is (click or drag on it), the angle in degrees beside it, and a
  double-click to put the view back upright. Ctrl+drag on the view turns it too, the picture
  following the pointer round the center, and `[` and `]` turn it 15° counterclockwise or
  clockwise (with Shift, 1°). Home turns the view back upright as it glides out. The relief light
  stays where it is on the screen while the picture turns under it.
- **The auto-zoom holds a Misiurewicz spiral still.** Diving into a Misiurewicz point, the picture
  repeats itself every few octaves turned by a fixed angle, so the dive used to spin. The auto-zoom
  with Misiurewicz point as its target now turns the view to match as it goes down, and the spiral
  holds still on the screen while it shrinks into the point.
- **Turned views, first part: the command line, tours and view files.** A view can be turned
  about its center: `--rotate DEG` turns a `--render` by DEG degrees, positive counterclockwise,
  and a tour's keyframes take `rotate`, interpolated along a glide and never wrapped, so 0 and then
  360 turn the picture once around. The relief light and its highlight stay fixed to the screen,
  lit from the same side however the picture is turned. A turned view's file, bookmark and saved
  session keep the angle (view file format 7, written only by a turned view, so an unturned view's
  file is as before), as does the dual view's Julia pane its own, and a Kalles Fraktaler `.kfr`
  location brings its `RotateAngle` with it. Every arithmetic path renders a turned view, and a
  quarter turn exactly. In the window a turned view behaves as any other: a drag carries the
  picture with the pointer, the wheel and click-to-zoom zoom about the point under the cursor, the
  minimap draws the view's frame turned, and a held picture is shown at its own angle while a new
  one is calculated. A zoom video of a turned view is turned the same way (`--rotate`), and one
  that follows a tour turns with the tour's `rotate`.
- **The relief light's angle is in degrees.** It was the one angle Fractadyne showed in radians.
  The Light angle row now reads 0° to 360°, counterclockwise from the right (126°, the light from
  the upper left, by default), like the trap's rotation and phase, the L-system angle and the
  Misiurewicz twist. `--light-angle` takes degrees too, and so does the `light_angle` key of a view
  file (format 6) and of a tour's `[render.coloring]` (format 3). Older view files, tours and saved
  sessions keep their light where it was: their radians are read as such and converted.
- **Angle phase, Binary decomposition and Rays.** Three ways to color by the angle at which each
  orbit escapes, over any coloring method. Angle phase, a slider under the method, turns the
  palette along each band of the escape count: the colors fan out along the field lines and start
  over at each band. Its number is how many palette cycles a full turn of the angle takes, the
  other way round below 0; a whole number leaves no seam. Where the cells are finer than a pixel,
  the colors blend into the palette's average. It can swamp the method under it, so while it is
  not 0 a line under its slider says so, and a click on that line sets it back to 0. Binary
  decomposition, a checkbox with a Strength,
  darkens the half of each cell whose orbit escaped below the real axis, so light and dark cells
  alternate around the set; with Edge shading, and Steps for flat bands, it gives the classic
  picture of distance, dwell and decomposition. Rays, a checkbox under Equipotential lines in
  Effects, draws lines that run out from the set across the equipotential lines, with the same
  Spacing, Width, Strength and Color: together they make a mesh of near-square cells at any depth,
  and without Equipotential lines the rays are drawn alone. Rays need a distance estimate
  (Mandelbrot, Multibrot and Phoenix); the other two work for every family but Newton. Turning on
  the first of them calculates the view once more, and after that they only recolor it. Zoom
  videos draw them too. View files keep them (`angle_phase`, `binary_decomposition`,
  `binary_decomposition_strength`, `equipotential_rays`), a tour's keyframes can state them, and on
  the command line they are `--angle-phase X`, `--binary-decomposition`,
  `--binary-decomposition-strength S` and `--equipotential-rays`.
- **Normalized exports and zoom videos fit only Smooth iteration.** Normalizing fits the palette
  to the range of the escape counts, which only Smooth iteration colors by. Normalized exports and
  tours also did it for Distance estimate and Fringe, and zoom videos did it for every method they
  can use, even with the default settings, so those two lost their colors. They now keep the
  colors of a plain export. `--normalize` says when it has no effect, and the zoom video window's
  box for it is grayed out with the reason.
- **Normalize deep colors, Always fit range and Scale gray out where they do nothing.** Normalize
  deep colors works with Smooth iteration only, and Always fit range with Smooth iteration and
  Orbit trap. Scale works where they fit the palette: with Smooth iteration while either is on,
  and with Orbit trap while Always fit range is on. Elsewhere they could still be changed but did
  nothing. Now each is grayed out there, in the panel and the Color menu, and says why when the
  pointer rests on it. Their settings are kept for when you go back.
- **Decomposition exports take glitch correction.** An export colored by Decomposition used to
  skip it, and now takes it as the smooth count does. With the angle options above on, a method
  keeps the glitch correction and Normalize it has without them. A normalized export that uses
  the angle renders on one graphics card even when `--gpus` names more.
- **Basins: a Julia set's inside in smooth bands.** The Inside row has a new choice, Basins.
  Inside a Julia set every point's orbit settles onto the same attracting cycle, and Basins colors
  each point by how quickly it gets there, in smooth bands that swirl into each pool and spiral
  where the pools meet (pauldelbrot's method, from Fractal Forums). It gives the flat inside of a
  Julia set a structure of its own, at any depth. The bands take the inside's palette, or the
  outside's when the inside has none. It works for the Julia sets of the Mandelbrot set and of
  Multibrot 3 to 8, in a Julia view or the dual view's Julia pane. The Mandelbrot set's own inside
  stays one color, as do the other families' and a Julia set whose constant has no attracting
  cycle. Switching to or from Basins calculates the view again. On the command line it is
  `--interior basin`; in a view file, `interior=basin`.
- **The self-test times the graphics card correctly again.** Before it starts, the self-test
  measures how fast the card is, so that on a slow card it can skip a check rather than run a pass
  long enough to reset the graphics driver. Since 0.3.0-beta.27 that measurement timed pixels that
  stopped early, inside the set where their orbits repeat, and read every card 75 to 150 times
  faster than it is: on a card slower than the self-test is sized for, such as a GeForce GT 710,
  it would let those long passes run. Help ▸ Diagnostics' "GPU speed by mode" showed the same
  wrong numbers. The measurement now runs every step, and a new check holds it to the card's own
  speed entry where the card has one. Found in a diagnostics package a user sent.
- **The tour speed picker stays inside the window.** While a tour plays, the top bar shows a speed
  picker. In French, Spanish and Ukrainian, in a window 1280 pixels wide, it landed past the
  window's right edge and was cut off; it now moves to the bar's second line when it does not fit,
  as the fractal picker does.
- **The self-test runs to the end on Radeon cards.** On an RX 6800 XT, `--selftest` closed
  partway through with a crash inside the graphics driver, which ran out of stack while compiling
  one of Fractadyne's shaders. Fractadyne now reserves 16 MB of stack for its main thread instead
  of Windows' default 1 MB, which leaves the driver room.
- **Smooth colors stay smooth at millions of iterations.** Each pixel's escape count is kept as a
  32-bit number, which past about two million iterations can no longer hold the count's fraction
  finely, and past eight million holds whole iterations only. Where the colors change slowly, as
  beside a deep minibrot, a smooth gradient then broke into flat steps. Now each count is stored
  less a base just under the view's lowest count, so the fraction survives, and the palette is
  shifted to match: the colors are the same, only smooth. Saved pictures, tours' frames and render
  farms' frames measure the view first, with a quick pass at a quarter of the size, when the
  iteration limit is 2,097,152 or more; the live view takes its base from the counts it has just
  drawn, and keeps it while the view moves a little. A view whose counts stay under two million
  renders exactly as before. (On the screen the steps were softer than in a still, because
  supersampling already blurred them a little.) `--render-lanes` writes the base in view.json as
  `count_base`, which `scripts/lanes.py` adds back.
- **Gloss: a statistic shapes the highlight.** Under Smooth iteration, Gloss lets a statistic of
  each orbit set how strong the relief light's highlight is, so its sheen breaks into strands
  along the field lines, like brushed metal: finer with the stripe average, longer with the
  triangle inequality. Amount sets how much: 0 leaves the highlight as it was, 1 (the default)
  makes it follow the statistic fully. It needs the highlight (Relief lighting with Slope from
  the distance and a Highlight above 0); without one the row is grayed out and says so. The view
  then calculates the statistic too, which is slower at depth. A view file keeps it
  (`stat_gloss`, `stat_gloss_amount`), a tour's keyframes can state it, and on the command line
  it is `--stat-gloss stripe` or `triangle`, with `--stat-gloss-amount X`.
- **Bump: a statistic as a surface.** Under Smooth iteration, Bump reads a statistic of each
  orbit as a height and lights its slope with the relief light's angle: engraved strands along
  the field lines, finer with the stripe average, longer with the triangle inequality. With Relief
  light on it is added to the relief's surface, a combed satin emboss, its highlight included;
  with it off it is lit alone. Height sets how deep the strands are cut. The view then calculates
  the statistic too, which is slower at depth. A view file keeps it (`stat_bump`,
  `stat_bump_height`), a tour's keyframes can state it, and on the command line it is
  `--stat-bump stripe` or `triangle`, with `--stat-bump-height PX`.
- **Layer: a statistic's light and shade over Smooth's colors.** Under Smooth iteration, Layer
  lays a gray made from a statistic of each orbit over the colors, so its lights and darks light
  and shade the bands along the field lines: fine combed strands with the stripe average, longer
  ones with the triangle inequality. Blend picks how it merges, as image editors and Ultra
  Fractal's layers merge: Hard light (the default) lights and shades and leaves the gray's middle
  as it was, Soft light is gentler, Overlay lets the colors' own lights and darks lead, Multiply
  only darkens and Screen only lightens. Contrast sets how far the statistic's values spread
  between black and white, and Opacity how much of the merged layer shows. Changing the blend,
  contrast or opacity recolors without calculating again; turning the layer on calculates the
  statistic too, which is slower at depth. It works beside a band texture, and the relief light
  shades the layered colors. A view file keeps it (`stat_layer`, `stat_layer_blend`,
  `stat_layer_contrast`, `stat_layer_opacity`), a tour's keyframes can state it, and on the
  command line it is `--stat-layer stripe` or `triangle`, with `--stat-layer-blend MODE`,
  `--stat-layer-contrast X` and `--stat-layer-opacity X`.
- **Band texture: Smooth's bands feathered by a statistic.** Under Smooth iteration, Band
  texture lets a statistic of each orbit move the band edges along its texture: the bands keep
  their colors and order, and every edge feathers along the field lines, into fur or flame with
  the stripe average, into longer strands with the triangle inequality. Strength sets how far it
  moves them, and the stripe's density and tail apply as they do for the stripe method. The view
  then calculates the statistic too, which is slower at depth. Near the set keeps the texture
  close to the set, fading into plain bands over about that many pixels, so the fur grows out of
  the filaments. A view file keeps it (`band_texture`, `band_texture_amount`,
  `band_texture_near`), a tour's keyframes can state it, and on the command line it is
  `--band-texture stripe` or `triangle`, with `--band-texture-amount X` and
  `--band-texture-near PX`.
- **The orbit trap's tail: a trap that draws at any depth.** Under Trap shape, Tail only (deep
  zoom) counts each orbit's late approaches to the trap more than its early ones: a hit counts as
  twice as far for every Tail length of iterations before the orbit's end. At extreme depth every
  orbit follows the reference for all but its last iterations and comes nearest the trap in that
  shared stretch, so a deep view colored by the trap came out one color; with the tail the trap
  draws again, its bands threading the seahorse valley at 1e20x where the view was one flat red.
  It can also do so where every orbit once came closer to the trap than the graphics card can
  measure, as at one view at 1e124x.
  Shorter tails show more of each orbit's last iterations, finer and busier; longer ones come back
  toward the whole orbit's nearest approach, and short orbits change little. It applies to the
  method's trap and the inside's own, and keeps the deep-zoom acceleration. A view file keeps it
  (`trap_tail` and `trap_tail_len`), a tour's keyframes can state it, and on the command line it
  is `--trap-tail N`.
- **Fit to view chooses the trap's tail for you.** No one tail length suits every view: one that
  shows the trap clearly in one can show only the escape count in another, or noise. Fit to view,
  under Tail only, tries Tail only off and at ten lengths from 4 to 4,096 on a small picture of the
  view, and keeps the one that shows most of the trap's own shape, so it can turn Tail only on
  or off. If none does, it tries them on a larger picture, and if none does there either, it says so
  and changes nothing. It works in the background and can be canceled, and needs the orbit trap to
  color the outside of the set. Over 13 views, each with two trap shapes, it chose the best setting
  in 21 of the 24 cases where one shows the trap, and one nearly as good in the rest. Always using
  the default, 256, showed less than half as much in 10 of them. Saved views don't change.
- **An orbit trap in the shape of your own drawing.** The trap shape Outline takes its shape from
  an SVG file: Load SVG... under Trap shape reads the drawing's paths and shapes (rectangles,
  circles, ellipses, lines, polylines and polygons, with their transforms; text and images are left
  out) and makes their outline the trap, fitted to the trap's size as the star is. So a logo, a
  letter or a curve you drew threads through the filaments the way the built-in shapes do. It turns,
  sizes and moves like them, works at every depth, and Place on the cycle centers it on the cycle
  point. A drawing with a great many lines is simplified to at most 4096. A view file keeps the
  outline itself (`trap_outline`, with the file's name), so a shared view opens the same without
  the SVG; on the command line it is `--trap outline --trap-outline FILE.svg`. Frames that draw no
  outline keep the speed they had: its code is compiled only into pipelines of its own, built in
  the background once a view has a drawing.
- **The Outline trap draws much faster.** At every iteration each pixel measured its distance to
  every line of the drawing near it, a hundred or more for a detailed drawing. Now it stops as soon
  as no line left can be nearer, or the trap's value can no longer change, and the picture is
  exactly the same. A view at 100,000 iterations with a detailed drawing on both the outside and the
  inside trap rendered 4 to 6 times faster on an RTX 3080.
- **Orbit trap exports work in short passes.** An export colored by the orbit trap calculated each
  part of the picture in one go, every iteration at once. With a detailed drawing on both the
  outside and the inside trap at 100,000 iterations, one part could take longer than Windows allows
  a graphics card, and the driver reset the card. Such exports now calculate in short runs of
  iterations, as the other colorings already did: the picture is the same, every pass stays short,
  and a large export can be much faster (a 640x400 export of a deep trap view took 0.23 s on an RTX
  3080 instead of 1.4 s). The trap's tail, custom formulas and the stripe and triangle colorings
  still calculate as before.
- **The live view's Outline trap works in short passes too.** In the window, a view colored by the
  Outline trap calculated each part of the picture in one go, and with a detailed drawing at a few
  thousand iterations or more each pass grew long: up to two seconds on an RTX 3080, a stuttering
  window, and the risk of a driver reset. Such views now calculate in short runs of iterations as the
  other colorings do, and each pass is sized for what the trap really costs, an outline's estimated
  from where the view's orbits go. The other trap shapes cost far less and keep drawing as before,
  each part showing as it finishes, their passes sized for what each shape costs (measured on an RTX
  3080). At the view where an export once reset the card, 100,000
  iterations with a detailed drawing on both traps, the longest pass is now under a tenth of a
  second on an RTX 3080. A detailed outline at many iterations supersamples less than before, as any
  view that costs as much does. In a deep view an outline trap is no longer calculated alongside the
  stripe and triangle colorings, so switching between them and the trap calculates the view again.
- **Move, turn and size the orbit trap.** Under Trap shape the panel now has the trap's center, x
  and y, and a rotation for the cross and a size, its radius, for the circle. Where the trap sits
  decides which orbits come near it, so moving it rearranges the bands and rings it draws, inside the
  set and out: a different picture from the same place. The center is a point in the plane the
  orbits move through, not a point of the picture, so it stays put as you zoom. It works at every
  depth with the same shortcuts as before, and a double-click puts a slider back. A view file keeps
  the placement (`trap_x`, `trap_y`, `trap_rotation`, `trap_size`, written only once moved), and on
  the command line it is `--trap-center X,Y`, `--trap-rotation DEG` and `--trap-size R`. A trap left
  where it was renders exactly as before. Place on the cycle moves the trap onto the cycle that
  orbits inside the set settle on, at the view's center: inside a bulb, where the trap at the origin
  leaves the inside one color, it brings out a field of rays and dots. A point or a cross is
  centered on a point of the cycle, a circle passes through one, and each press moves on to the
  cycle's next point. It works for Mandelbrot and Multibrot, and in a Julia view takes the cycle of
  its c. With the Orbit trap method coloring the inside too, the inside can have a trap of its own
  (Inside trap, with its own shape, place and Place on the cycle), while the method's trap colors
  the outside; Same as the method keeps one trap for both, as before. In a view file it is
  `interior_trap` and its `interior_trap_x`, `_y`, `_rotation` and `_size`, and on the command line
  `--interior-trap SHAPE` with `--interior-trap-center`, `--interior-trap-rotation` and
  `--interior-trap-size`.
- **Decomposition coloring calculates as fast as the smooth count.** It used to calculate every
  step past 1e4× (no series approximation, no BLA), because the cells it draws were thought too
  sensitive for those shortcuts. Measured, the shortcuts change fewer of its pixels than shifting
  the view by a thousandth of a pixel does, so Decomposition now takes the same shortcuts as the
  smooth count, and the live view's step-by-step passes at depth too. Deep Mandelbrot views
  calculate many times faster (a 1280×720 export of a minibrot at 9.3e78×: a minute down to a third
  of a second), and everywhere it now takes the smooth count's time.
- **Export to JPG, AVIF and GIF.** The export dialog's Format row offers JPG, AVIF and GIF beside
  PNG and OpenEXR. A JPG and an AVIF each have a Quality slider, 1 to 100 (90 and 85 to start), and a
  GIF a Colors slider, 2 to 256, its palette chosen from the picture's own colors, with Dither on so
  smooth ramps don't break into flat bands (off, the picture is posterized). All three are lossy, and
  the dialog says so: PNG remains the exact copy. A JPG is about a tenth of the PNG's size at quality
  90, and keeps full color resolution, so the fine filaments keep their colors. An AVIF keeps the
  same detail in about half the JPG's size (and more, higher up), but takes longer to write (about
  half a second for a 1920x1080 picture), some older programs can't open it, and the gallery shows
  no preview of it. Like a PNG, each carries the view inside, so File ▸ Open reopens it and the
  gallery lists it. On the command line the format comes from `--out`'s extension (`.jpg` or
  `.jpeg`, `.avif`, `.gif`), with `--jpeg-quality N`, `--avif-quality N`, `--gif-colors N` and
  `--gif-no-dither`. Building Fractadyne from source now needs NASM, which assembles the AVIF
  encoder's fast paths (`scripts/setup.ps1` and `scripts/linux-build.sh --deps` install it).
- **A new coloring method, Fringe.** Listed under Distance in the method box, it draws dark lines
  along the set on a light field whose colors turn once around every feature, the look known as the
  rainbow fringe. The colors come from your palette, taken by the direction of the slope, at a
  lightness set by the distance to the set: a palette of many hues (Unity, Candy, Holi) gives the
  rainbow, and any other palette its own version. Cycle sets how many times the colors go round,
  one to four, and Offset turns them. Switching to it recolors the view at once, with no
  recalculation. Like Distance, it needs a formula with a distance estimate. `--method fringe`.
- **Linked Julia colors in the dual view.** "Link Julia colors to the set", a new box in the
  Coloring section of the dual view, colors the Julia pane with the set's palette mapping one
  iteration on, so the two panes read as one picture: the color under the pointer in the set
  reappears at the point c in the Julia pane, where the Julia orbit continues the set's. With
  "Normalize deep colors" or "Always fit range" the Julia pane takes the set's measured range too.
  Exports and tours of the dual view color it the same way. It works with Smooth iteration, the
  escape count, and is off by default. A view file and the command line carry it (`julia_linked`,
  `--julia-linked`).
- **Every lane of a view as NumPy arrays, for trying a coloring idea.** `--render-lanes DIR` writes
  the numbers a view's colors are made of, exactly as the GPU computed them at any depth, as `.npy`
  files Python's NumPy loads with `np.load`: the smooth count, the slope's direction, the distance
  estimate, and the orbit statistics the stripe, triangle, trap and decomposition methods read,
  with the baked palette, the view itself (`view.fdn`) and a `view.json` that says what each file
  holds. A coloring idea can be tried on a deep view in a few lines of Python, on the app's own
  arithmetic, before it is written for the GPU. `--lanes` adds statistics the method does not
  read. In the source repository, `scripts/lanes.py` loads a folder and colors it two ways as
  worked examples.
- **Scale, Wrap and Steps: where the palette's colors fall.** "Log color scale" is now Scale, a
  list under the normalization switches with more curves than the log: square root, cube root,
  fourth root, log, log-log and square, beside linear. Once the palette is fitted to the view's
  range (Normalize deep colors, Always fit range, or `--normalize` on an export), the range holds
  the same number of palette sweeps under every curve and only where the bands fall changes: the
  roots and the logs widen the bands far from the set and narrow them near it, where a deep view's
  counts crowd; Square does the opposite. Two rows under Offset change the palette itself: Wrap,
  how it continues past its end (Repeat; Mirror, back the other way, so a palette whose two ends
  differ shows no seam; Clamp, the last color held, so each color is used once), and Steps, which
  cuts each trip through the palette into flat bands for a posterized look. All three recolor the
  view at once, travel with views, bookmarks, Share text and render-farm jobs, and have
  command-line flags (`--transfer`, `--wrap`, `--steps`); a view or session saved with the log scale
  on opens with Scale on Log. Reset coloring settings puts the Scale back with the normalization
  switches and keeps Wrap and Steps, as it keeps the palette.
- **Equalize: each color its share of the picture.** A new slider under Scale, from 0% to 100%,
  mixes histogram coloring into the fitted palette: the colors spread by how much of the picture
  each range of escape counts fills, so a view where one color floods the background and the detail
  crowds into a thin band of the others comes out with every color in its share. At 100% the fine
  filaments next to the set, which few pixels cover, can turn to one color; around 75% keeps them.
  It works wherever the palette is fitted to the view (Normalize deep colors, Always fit range, or
  `--normalize` on an export), with Smooth iteration, and on the orbit trap's colors once Always fit
  range fits them to its values. The live view measures the picture once it
  settles and holds that, so the colors stay put while supersampling refines it, and while you zoom
  they ease from one picture's spread to the next. Moving the slider recolors the view at once,
  with no recalculation. Views, bookmarks, Share text and render-farm jobs carry it, and it has a
  command-line flag (`--equalize`); Reset coloring settings puts it back to 0%. Tours and zoom
  videos equalize their frames too, without flicker: each frame takes a spread blended between ones
  measured along the way (at a tour's keyframes, every quarter octave of a zoom video), so the colors
  move smoothly as the picture changes, and every machine of a render farm colors a tour alike. A
  normalize anchors file (`--dump-norm-anchors`) written by an earlier build still works, except for
  a tour that equalizes, which asks for the file to be written again.
- **Blend in OKLab: cleaner blends between a palette's colors.** A new checkbox under the palette's
  Saturation blends between each pair of the palette's colors in OKLab, a color space built on how
  the eye sees, instead of between their screen values. Each blend then brightens or darkens
  evenly, and one between two distant colors (blue to tan, pink to teal) keeps a clean middle
  instead of passing through a grayish or muddy one. It works on every palette, the built-in ones,
  saved gradients and your own, and its look shows in the view, exports, the inside's palette and
  the palette browser's thumbnails. Most palettes change a little and a few a lot: ramps out of
  black stay dark a little longer, and a gray ramp's middle comes out darker. A custom gradient's
  HSV segments and flat bands stay as they are, and so does the gradient itself, so it saves to a
  `.ggr` file unchanged. Ticking it recolors the view at once, with no recalculation. Views,
  bookmarks, Share text and render-farm jobs carry it, and it has a command-line flag
  (`--palette-oklab`); Reset coloring settings turns it off.
- **Relief lighting with a highlight, steeper near the set.** Relief lighting in Effects has new
  rows. "Slope from the distance" makes the lit surface steeper near the set and flat far from it, as
  the distance to the set says, instead of one slope everywhere: the shading gathers at the set's
  edges, the background stays evenly lit, and the picture looks the same at every depth; Steep
  within sets how near the set the surface is steeper than 45°, in screen pixels. On that surface,
  Highlight adds a glossy rim beside the set's edges on the side facing the light, for views that
  look like polished metal or glazed clay, with Shininess and a Highlight color. Relief lighting
  looks as it did until the new box is ticked. A view file and the command line carry them
  (`light_steep`, `light_steep_px`, `light_highlight`, `light_shininess`, `light_highlight_color`;
  `--light-steep` and so on).
- **The light's direction on a dial.** The Light angle row in Effects starts with a small dial: a
  sun on its rim where the light comes from, and an arrow across it the way the light shines, so
  the direction no longer has to be read from a number in radians. Click or drag on the dial to
  move the light; a double-click resets it, as on the slider.
- **Equipotential lines: contour lines that hold at every depth.** A new switch in Effects draws
  lines along the levels of the escape count, like the contour lines of a map, over any coloring
  method and palette. Finer lines appear wherever the levels spread apart, so the lines stay about
  the same distance apart on screen however deep you zoom: a fine mesh near the set, an even one
  far from it. Spacing and Width (in screen pixels, the same at every zoom and anti-aliasing
  level), Strength and Color set their look. They read the distance estimate, so they work for
  Mandelbrot, Multibrot 3–8 and Phoenix; they fade out right at the set, and far from it at very
  high iteration counts (past about a million), where the count is not stored finely enough to
  place a line within a pixel. They recolor the view at once, work under a custom coloring, in
  exports, zoom videos and render-farm jobs, travel with views, bookmarks and Share text, and have
  command-line flags (`--equipotentials`, `--equipotential-spacing`, `--equipotential-width`,
  `--equipotential-strength`, `--equipotential-color`).
- **Edge shading: lines drawn along the set's edge.** A new switch in Effects shades the colors
  near the set toward a color that fades out with the distance from it, so every filament gets a
  dark outline, like a pen drawing, over any coloring method and palette. Width (in screen pixels,
  the same at every zoom and anti-aliasing level), Strength, a Curve for how it fades (linear,
  square root for a thin line with a soft tail, square for a bold one, smooth, or hard for a solid
  line) and the Color set its look; "Inside color" shades toward the set's own color instead, which
  smooths the set's edge even with anti-aliasing off. It reads the distance estimate, so it works
  for Mandelbrot, Multibrot 3–8 and Phoenix. It recolors the view at once, works under a custom
  coloring, in exports, zoom videos and render-farm jobs, travels with views, bookmarks and Share
  text, and has command-line flags (`--edge`, `--edge-inside`, `--edge-width`, `--edge-strength`,
  `--edge-curve`, `--edge-color`).
- **Custom coloring: a coloring of your own, written as a short program.** Color ▸ Custom
  coloring… colors the view with a function of your own, `custom_color`, written in WGSL (the
  language Fractadyne's shaders are written in), in place of the coloring method: a way to try a
  coloring idea, or keep one, without building Fractadyne. It runs on the graphics card for every
  sample at any depth, gets the numbers `--render-lanes` writes (the smooth count, the slope's
  direction, the distance to the set, the orbit statistics) and the method's own color, and can use
  the view's palette. Its file is watched: each save recolors the view at once, and a save that does
  not build says why, with the line, while the last version that built stays on screen. Up to four
  parameters, named in the file, become sliders. Four examples start you off (Smooth and Fringe
  written out, transfer curves, darkening near the set), and `COLORING-HOOKS.md`, beside the
  program, explains how to write one. A custom coloring colors the live view, both panes of the dual
  view, exports and render-farm jobs; a view file, a bookmark or a Share text carries its text and
  its parameters (view format 5), never your file's path. From the command line, `--coloring-hook
  FILE` and `--hook-params`.
- **Ways back to the defaults for the coloring.** Every slider in the Coloring and Effects sections
  goes back to its default on a double-click, on its handle or track as well as on its number, as
  its tooltip says. Color ▸ Reset coloring settings
  puts the values you tune back at once (Cycle, Divide iterations, Offset, Brightness, Contrast,
  Saturation, the normalization switches, the palette's anti-aliasing and its animation) and keeps
  your choices: the method, the palettes, the inside and the trap's shape.
- **The Coloring controls in a clearer order.** The panel's Coloring section is in four groups now,
  with a thin line between them: the method (with the trap's shape when the method is the orbit
  trap); the palette and how it looks (Edit gradient, Brightness, Contrast, Saturation and the
  palette's anti-aliasing); where a pixel's value lands on the palette (Cycle, Divide iterations,
  Offset, the normalization switches and the palette's animation); and the inside (what colors it,
  the trap's shape when only the inside uses the trap, its palette and its fit). The main palette
  no longer moves down when the inside is switched to the orbit trap.
- **Brightness, contrast and saturation for the palette.** Three sliders under the palette change
  how it colors the view without editing its stops, so you can tune a palette to the view you are
  on, for built-in palettes, saved gradients and imported ones alike. Brightness lightens or
  darkens the midtones, contrast spreads lightness from the middle or draws it in, and saturation
  makes the colors stronger or grayer, down to gray at 0; black and white stay as they are, and a
  stronger color keeps its hue. They apply to the inside's own palette, exports and the palette
  browser's thumbnails too, and a change recolors the view without calculating it again. A
  double-click puts a slider back. A view file and the command line carry them
  (`palette_brightness`, `palette_contrast`, `palette_saturation`; `--palette-brightness` and so
  on).
- **Sliders for custom formulas.** A formula can have sliders of its own. Under the parameters in
  the Custom formula dialog, Add a slider gives one number of a parameter (its real or its
  imaginary part) a name, a range and a default, and that slider is in the Controls panel whenever
  the formula is showing; the panel scrolls to its sliders as it appears. Dragging one changes the picture as it moves. Beyond about 10,000x a
  formula that deep-zooms calculates a new reference orbit for each value, so a deep view follows
  the slider more slowly. A value typed beside a slider can be outside its range, and a
  double-click on the slider goes back to the default. Each slider is a comment line in the
  formula's text (`; @param p1 "Name" min max default`, or `p1.im` for the imaginary part), so it
  goes wherever the formula does: views, sessions, tours, the library and copied text. Older
  versions of Fractadyne read such a formula as before. A parameter that is given no value starts
  at its slider's default. The 19 formulas of the collection that have parameters have sliders.
- **A custom formula's parameters no longer cost a compile.** A parameter's value was part of the
  formula's graphics shader, so every new value compiled another (about 1.4 s on an RTX 3080).
  Now one shader serves every value. Apply shows a new value at once, and a tour
  that changes a parameter compiles each formula once instead of once for each value. A tour of
  1,003 keyframes with 841 values starts in under 5 s instead of about 21, and each frame with a new value takes
  about 0.1 s instead of 1.4 (RTX 3080, at 480x270). Calculating a picture takes as long as
  before: within 2% on an RTX 3080, in all three precision modes. Pictures are the same but for
  rounding, where a parameter is the exponent of a power, such as `z^p1`, which is calculated in
  single precision. In the one reference image of such a formula 61 of 2,073,600 pixels changed, 7
  of them by more than 8 levels of 255, and the new values are at least as near the exact ones.
- **The parameter fields of the Custom formula dialog are equally wide.** The field for the
  real part was too narrow to show more than a few digits.
- **A custom formula's parameters glide in a tour.** Between two keyframes with the same formula,
  `formula_params` now moves smoothly from the first one's values to the second one's, as the
  camera and the Julia parameter do, with the arriving keyframe's ease. A tour asks for it with
  `format_version = 4`; an older tour still steps its values at each keyframe. A rendered tour
  draws every frame's own values. Live playback draws them smoothly in a shallow view. In a deep
  one, where each value needs its own reference orbit, the picture waits until they stop, and
  then shows the last ones.
- **Slice: tilt a custom formula's picture.** A picture is a flat plane: c changes across it, and
  the formula's parameters stay the same. Slice, a new section of the Controls panel while a
  custom formula is showing, tilts that plane. Under Tilt, choose one of the parameters the
  formula uses, or Orbit start (where its orbits start), and drag the slope: what you chose now
  changes across the picture along with c. Nothing changes until the slope does, and dragging
  it compiles nothing. The plane turns about the point that was the view's center when you chose
  what to tilt. Use the view's center turns it about the new center from then on, and Through
  two points tilts it to go through two points you type. A tilted parameter zooms as deep as
  the formula does, unless it is an exponent: the point the plane goes through keeps every
  digit. A tilted exponent or start has no deep zoom. From when you choose it, the picture is
  sharp to about 1e4x to 1e5x (a Julia view of it too), and the section says so. View files keep
  the slice (`formula_slice`, format 8), as sessions and saved formulas do, and earlier versions
  say the file is newer. Tours take `formula_slice` (tour format 5), and its slope glides from
  keyframe to keyframe. On the command line it is `--formula-slice`.
- **Two formulas in the collection drew wrong deep pictures, in 0.3.0 too.** "Mandelbrot, tilted
  toward its Julia sets" and "Mandelbrot, tilted by a complex slope" had their tilted start written
  into the formula, and 0.3.0's notes said they zoom as deep as any other. They did not: with a
  slope of 1, in the seahorse valley, that formula was right at 1e13x and noise at 1e16x. Both are
  now z² + c with a slice. Their pictures are the same at their starting views, and sharp to about
  1e4x to 1e5x. Their tilt is now under Slice in the Controls panel. A view or a formula you saved
  keeps the old text, so its deep pictures are still wrong: load the formula from the collection
  again.
- **Quaternion fractals in the formula collection.** Eight formulas in a new Quaternions group show
  2D slices of four-dimensional sets: quaternion Julia sets cut at right angles to the usual plane
  or beside it, three variations on the Mandelbrot set, and a cubic.
  They are in the Custom formula dialog's Examples and the formula library's Collection. Each has a
  parameter that moves the slice or changes the set. Like every formula that carries a
  second variable, they draw without deep zoom, sharp to about 10,000x to 100,000x.
- **Copy a custom formula as text.** The Custom formula dialog has a Copy button, in Text and
  Textbook mode alike, that puts the formula on the clipboard as text, so you can share it in a
  post or a message: the formula as written, then each parameter it uses as a comment
  (`; p1 = 0.5, 0`). Pasted back into the dialog it reads as the same formula, since comments are
  skipped. "Copied to clipboard" shows beside Apply until the formula changes.
- **The palette browser chooses the inside's palette too.** While the orbit trap colors the inside
  of the set, a button beside the panel's Inside palette opens the browser for the inside's palette,
  so you can see how each palette looks inside the set before choosing one: every thumbnail shows
  the view with that palette inside and the outside as it is, resting the pointer on one previews
  it on the view, and "Same as outside" is a choice of its own. The inside's palette is one of the
  built-in palettes, so saved gradients are not offered there.
- **The grayed-out auto-zoom says why.** The auto-zoom steers a single view, so in "Both, linked"
  its toolbar button and its Tools menu item are grayed out, and resting the pointer on them showed
  nothing. They now say why, and how to get it back: show one picture under Fractal ▸ Show, or turn
  off the "Both, linked" button on the toolbar.
- **A view colored by the orbit trap keeps its trap with any inside.** With the Orbit trap method
  and the inside set to something other than the trap (a solid color, say), a saved view, a
  bookmark and a Share text left out the trap's shape and where it sat, and opened on whatever trap
  was set before. They keep it now. A view saved that way before still lacks it; set the trap and
  save it again.
- **Edges shaded toward the inside keep their color in saved views.** With Edge shading's Inside
  color on, the edges blend toward the inside's color whatever colors the inside. With the inside
  colored by the orbit trap, a saved view, a bookmark, a Share text and an exported image left that
  color out, so the view opened elsewhere shaded its edges toward whatever color was set there.
  They keep it now, and the Inside row shows the color's swatch whenever the edges use it, so it
  can be seen and changed.
- **Exports with relief lighting have no seams.** A large or deep export is rendered in tiles,
  and relief lighting smooths each pixel's slope over its neighbors; at a tile's edge it had only
  its own tile's, so fine detail crossing the edge showed a broken line. Each tile now renders a
  pixel past its edges for its neighbors, and a lit export is the same picture however it is cut.
  Exports without the light are unchanged.
- **A rendered tour draws its spotlight once.** A tour's spotlight dims the picture outside a
  circle; in a frame rendered in tiles, a 4K frame say, each tile drew a circle of its own. Now
  every tile draws its part of the one circle.
- **The overview map keeps up with the coloring.** The map in the corner was drawn again for a new
  palette or a new method, but not when the orbit trap's shape or place, the stripe density, the
  cycle or the offset changed, so it could still show an S curve after the trap had become a sine
  wave. It follows every coloring setting now. While an animation turns the palette or the light,
  the map holds still and catches up when the animation stops.
- **The distance to the set is right near deep minibrots.** Past about 10^77× near a minibrot,
  where an orbit passes closer to zero once a period than ordinary floating point can hold, the
  distance to the set came out far too large (a true 0.00005 pixels read as 4). Everything that reads
  the distance was off there: the Distance and Fringe methods, the glow, edge shading, the
  equipotential lines, the palette's anti-aliasing and relief lighting. Those passes are now
  computed in extended range, at no measurable cost. Such views can look different: detail finer
  than a pixel now takes the palette's average color where it showed as noise.
- **Zooming a Burning Ship, Tricorn, Celtic or Buffalo no longer flashes another picture.** While
  you zoom, the second graphics card draws some of the moving frames (by default, the main card
  stands in for it). It drew a deep one in passes that know only the Mandelbrot set, Multibrot 3 to
  8 and custom formulas, so the others came out as a mix of their own formula and Mandelbrot's, and
  flashed on screen: a wheel-like zoom of Burning Ship 3 from about 10^20× showed 202 of them in
  nine seconds. The card that draws the window draws those frames now. Pictures at rest and exports
  never came from those passes.
- **Going back to a coloring method no longer turns the picture black.** At a deep view with many
  iterations, going from Smooth to Orbit trap and back left the whole view in the inside's color.
  A picture calculated over several frames was taken as still there after another calculation had
  replaced it, so nothing calculated it again. It is now calculated again.
- **Home is no longer drawn 8 times too large.** A view that takes several frames to calculate
  keeps the last picture on screen until it is done. A shallow view placed that picture where the
  last deep view's had gone. After a jump between two deep views, a Home that takes several frames
  could fill the view at 8 times its size, each time it was calculated. Each picture is now placed
  by the view it was drawn at. A jump from Home to a deep view magnifies Home around the new place,
  as a jump between deep views does: the first one kept Home still, and later ones could fill the
  view with a single color. So could a jump of more than about 10^12 times between deep views,
  which is magnified too now. A shallow view reached from a much deeper one keeps that picture at
  full size, where its true size would be a dot.
- **Changing the inside's coloring updates a deep view and the overview map.** Past about 10^10×,
  a settled view shows the average of many jittered samples, which starts over when its coloring
  changes. A change to the inside (its palette, its fit, solid or orbit trap, or a solid inside's
  color) did not start it over, so the view kept the old inside until something else changed, and
  the overview map kept it too. At a minibrot at 9.3e78× whose inside was switched to the Ice
  palette, the inside stayed orange; it now turns blue, as it does when the view opens with Ice.
- **A still view no longer keeps the graphics card busy.** With the orbits shown and animating, the
  window redraws about 90 times a second, and every redraw colored the whole view again from all
  of its supersamples, so a finished view kept the card working as hard as a render: about 80% of an
  RTX 3080 for a dual view at 4x on a 5048-pixel-wide window, for as long as the window was open.
  A view whose picture has not changed is now colored once and only redrawn after that; the same
  view uses about 8%.
- **A stall elsewhere on the machine no longer redraws finished views.** The guard that keeps one
  overlong pass from losing the graphics card cut every view's work allowance after a single frame
  of nearly a second, even when the app had sent the card nothing for minutes. The cut lowered the
  supersampling of the finished views, so they were drawn again, coarse, then again at each step
  back up, allocating new buffers each time. It now judges only a view whose own work could have
  made the frame slow.
- **Waiting behind the palette browser no longer counts as a slow graphics card.** A guard limits
  how much work a view may send at once when its work takes over 0.6 s to come back. It counted
  the wait as well. Opening the palette browser in the dual view could hold the app up for 0.7 to
  1 s on an RTX 3070, and both views, whose small passes had waited behind its thumbnails, were
  then held to a fraction of their usual work until enough quick passes had come back. A view
  whose small pass waited behind the app's own thumbnails keeps its limit now. Work that is slow
  by itself is limited as before. Time the app spends on the rest of the frame before it sends
  the work no longer counts either: a first frame of 6.5 s at start-up counted as the card's.
- **Closing the dual view no longer upsets the remaining view's timing.** Each view times its
  work on the graphics card, and the app falls back to the clock when those times stop coming. If
  the second view was still calculating when it closed, its last time never came. The app then
  kept switching the remaining view between the two ways of timing, until the second view was
  opened again. A view that is not on screen no longer counts as waiting for a time.
- **A rendered tour shows a custom formula's new values on time.** In a tour exported as frames,
  a deep view showed a change to a custom formula's parameters one frame late. While it draws a
  frame, the app prepares the next one's reference orbit, and it prepared it with the values of
  the frame it was drawing. It now uses the next frame's, and checks them before using it. Views
  shallow enough to need no reference orbit were right, and so was the live view.
- **The palette browser no longer stops the app.** Over a view supersampled several times, its
  thumbnails could hold the graphics card for about a second, and Fractadyne with it. All 190 of a
  pane at 7× took an RTX 3070 0.8 to 1.0 s, and at 8× an RTX 3080 0.9 s. In the dual view one pane's
  followed the other's, 2 s in all on the 3070, and Windows resets a graphics driver that one job
  holds for 2 s, so a slower card could have crashed. While the views refined, they were drawn again
  as often as every 0.4 s. The same pictures, drawn in another order, now take the card under a
  tenth of that time. They are also drawn a few at a time, those on screen first, so the views keep
  moving between them. Until a thumbnail is drawn, it shows its palette as a strip. The method
  preview draws its pictures the same way. Giving a saved gradient a tag no longer redraws them.
- **The first start after an update no longer times the graphics card at its idle speed.** On a
  graphics card Fractadyne has no measurements for, the first start of a new version times the
  card, and the speed it finds limits how much work one pass may give it. That start compiles the
  shaders first, about 10 s with nothing for the card to do, and the card was timed before it was
  back up to speed: an RTX 3070 read 5 to 9 times slower than it is. The lower limit held for that
  session and, saved, for the next one too, so detailed views took longer to finish, and one could
  stop refining for half a minute or more. Each speed the first round finds is now timed again once
  that round has brought the card up to speed, which adds a fraction of a second to that start.
- **Supersampling held to what the graphics card's memory can take.** The live views' supersampled
  buffers now take at most a third of the card's memory, shared by the two panes of the dual view.
  A dual view at 4x on a 5048-pixel-wide window held 4.5 GB of them on a 10 GB card, as much again
  while it composed a new picture, and with other programs open the machine ran out of memory; it
  is now drawn at 3x (2.7 GB). An ordinary window keeps its 4x, and the log says when the limit
  applies.
- **A crash gives back its memory at once.** The crash dialog now comes from a second, small launch
  of the program, so the one that crashed ends at once instead of holding all of its memory and
  graphics memory until the dialog is answered.
- **The log follows Fractadyne's memory.** Once a minute the log records how much memory
  Fractadyne holds, how much the system has free, and how many graphics objects it keeps on the
  card and how large they are; a crash report shows that history. A session whose memory grows
  can then say from when, and whether it is the program's or the graphics card's.
- **`--size WIDTHxHEIGHT` renders that size.** A command-line render took its height from the
  Export dialog's saved aspect instead, without saying so: with 16:9 saved, `--render --size
  640x400` wrote a 640x360 image. A height given is now the image's; a bare width still takes its
  height from the saved aspect.

## 0.3.0 (2026-11-19)

0.3.0 rolls up two runs of pre-releases. The 0.2.41 series, `v0.2.41-beta.1` to
`v0.2.41-beta.150`, is listed under the 0.2.41 heading below, where a "beta.N" means
0.2.41-beta.N. `0.3.0-beta.1` has the same code as 0.2.41-beta.150, and `v0.3.0-beta.2` to
`v0.3.0-beta.27`, with the fixes made after beta.27, are listed under "Changes after
0.3.0-beta.1" below. The themes, newest first:

- **Coloring.** A palette browser shows the view you are looking at in every palette at once,
  and 186 new palettes arrive: seven collections of twenty (rocks and minerals, plants and fungi,
  animals, food, painters, biomes, cities and landmarks), twenty holidays in the order of the
  year, and 26 others. The palette is anti-aliased, so bands finer than a pixel read as their
  colors rather than speckle. The inside of the set can be any solid color or colored by the
  orbit trap; a sheet shows every coloring method side by side on the current view; the method
  list says what each method shows and what it costs; and Divide iterations slows the palette for
  views whose escape counts climb too fast for it. A saved view keeps its coloring method and
  effects, palettes are saved by name, and switching between methods recolors at once wherever
  the view already holds what the new method needs.
- **Starts on more computers.** Fractadyne now runs on computers that offer only OpenGL, on older
  Intel graphics and with an old Vulkan loader. When Vulkan cannot open the window, or the driver
  crashes at start-up, the next start uses OpenGL. On a card it has no measurements for, a check
  at start-up sizes the first frames and the export passes to what the card can do. When the app
  has to close because of an error, a message says what happened and where the report is.
- **Zoom videos.** Tools ▸ Render zoom video… renders a dive from the whole set into the current
  view. Each part of the plane is computed once, in strips an octave deep, instead of once for
  every frame it appears in (about 23 times less work at 60 frames a second and an octave a
  second), and the strips are assembled into the video with ffmpeg. They can also be written in
  zoomasm's format, rendered on several graphics cards or machines, and held in pieces for larger
  sizes such as 5K at 2× anti-aliasing.
- **More than one graphics card, and more than one machine.** A second graphics card can help the
  live view by rendering moving frames and some of a still view's anti-aliasing samples. Still
  images and tours can render on every card at once (`--gpus all`), and a render farm splits a
  tour or a zoom video across several machines over an encrypted, authenticated connection. Tours
  can render deepest first, and build the deepest frame's reference once for every frame it can
  serve.
- **New kinds of fractals.** Custom formulas, written as Fractint-style expressions, deep-zoom
  with the same arithmetic as the built-in fractals (all but those with a power that varies with z
  or c). Fifteen more families: Multibrot 6 to 8, and Burning Ship, Tricorn, Celtic and Buffalo
  at powers 3 to 5. L-systems, whose detail never runs out as you zoom; Conway's Game of Life and
  its relatives; and, in the formula collection, slices of parameter space at an angle.
- **Faster.** Deep views between 10,000× and 1e28× finish two to three times faster. AMD graphics
  cards render up to 2.7× faster. Julia sets and shallow views with black interior render many
  times faster: a Multibrot 8 Julia set at 267,346 iterations went from 6.9 s to 0.01 s on an RTX
  3080. Exports from the Export dialog are several times faster (99.8 s to 17.3 s in one case),
  and reference orbits at extreme depth build faster (17 to 33% off the deepest benchmark scenes).
- **Live view.** Zooms keep their detail without stuttering or flashing, also where the view
  changes its arithmetic on the way in; the mouse wheel zooms faster, zooming in snaps to a nearby
  minibrot, deep zooms no longer shake, and Home from extreme depth shows pictures on the way out.
  A deep Julia view no longer settles with a smeared patch, a fault since 0.2.6, and a dual view's
  Julia panel no longer goes blurry for seconds past about 1e28×. Press B for a live-render panel,
  styled after a 1970s lab rack, that shows the renderer at work. The interface is available in
  fifteen languages; all but English are machine-translated drafts until native speakers review
  them.
- **Steadier.** Saved settings, bookmarks and locations survive damage and come back as saved.
  Many fixes keep the graphics card from being overrun (gliding Home from extreme depth, zooming
  out of a deep exterior view, settling a deep view), and the safety checks no longer mistake an
  idle app, a planned pause, an open file dialog or a quick zoom at shallow depth for trouble.

From the 0.2.41 series:

- **Deep zoom is much faster.** At the benchmark's deepest scene, 4.6e1105× at 4K, a render
  took 27.8 s at 0.2.41-beta.112 and takes 1.7 s at beta.148 with the accelerated (MPFR) build.
  From beta.150, 1.2e148× takes 6.4 s instead of 11.5 s. The time went where it was measured to
  go: glitch correction, which on Mandelbrot and Multibrot exports fixed none of the pixels it
  changed, is off for them; the reference orbit's repeated calculations overlap and run in
  parallel, and a command-line render starts them before its window opens; the series
  approximation no longer runs at full precision; full steps switch to cheaper arithmetic once
  that is safe; and the graphics card is given pieces of work large enough to keep it busy.
- **Safer on AMD graphics cards.** A safety stop catches a frame the GPU timings misjudged before
  it can hang the machine: on an RX 6800 XT, the crash test that hung the whole machine under the
  old behavior ran to the end three times out of three. A fixed per-card limit bounds the work
  handed to the GPU at once, and deep exports limit the steps each pixel may take in one
  submission. Device loss on AMD cards is made less likely, not fixed (issue #1).
- **Easier to diagnose.** The app keeps a record of every frame it draws, and a crash report
  carries it, together with the location that crashed as a view file you can open. Every build
  names the commit it was built from, the log rolls over in a long session, an issue report no
  longer contains your user name, and the benchmark kit reports where each render's time went.
- **Smoother live zooming.** Zooms are paced for smoothness at every speed and keep their detail
  wherever the frame can afford it. The view no longer flashes black or to a single color while
  diving, at the start of a Space zoom, or after a large click-to-zoom. "Normalize deep colors"
  keeps working while you zoom and no longer makes the palette breathe.
- **A better auto-zoom.** It steers smoothly, stays out of flat, empty regions, can dive exactly
  into a Misiurewicz point, can show where it is heading, and says so when it stops because the
  iteration count ran out.
- **Navigation.** Click-to-zoom and "Nearest minibrot" work in the dual view, and click-to-zoom
  gains a 25× step, snap-to-center and a magnifier. Coordinates accept expressions: functions,
  constants, powers, polar form and exact points. A Misiurewicz explorer lists points to visit.
  Returning to an extreme location costs seconds instead of hours: at 9.98e60205×, a reference
  that took 6 h 26 min to build loads from the new orbit cache in 1.3 s.
- **Color.** The gradient editor is rebuilt, with blend curves between stops, a ring view you can
  rotate, a library of saved gradients, and a color picker with an eyedropper. Palettes are no
  longer limited to eight colors, and Fractint and Kalles Fraktaler `.map`, Ultra Fractal
  `.ugr`, GIMP `.ggr` and Adobe `.ase` files import.
- **Views as files.** A `.fdn` view carries its gradient and a thumbnail, the gallery lists them,
  and an export at a different aspect no longer crops the composition.
- **Packages.** The accelerated (MPFR) build is available for Linux as well as Windows: four
  downloads per release.
- **Throughout.** Every dialog has a named way out with its buttons where you expect them, the app
  goes idle when left alone, and console output is opt-in.

Changes after 0.3.0-beta.1:

- **A dual view's Julia panel no longer goes blurry for seconds when a zoom passes about 10^28×
  (after 0.3.0-beta.27).** There the panel switches to its deepest arithmetic, and its first frames
  were sized as if that arithmetic were 256 times slower than the one before it: 16 by 16 pixels on
  the reported panel, kept for the rest of the zoom and then sharpening over about 10 seconds after
  it stopped. The measurement a single view takes just before that switch now runs in a dual view
  too, for either panel, and a Julia panel's frame timings now size its next frames while it moves.
  In the same zoom the panel is sharp again about 3 seconds after the switch, while still moving.
  The main view of a dual view gets the same measurement where its coloring keeps it in the
  shallower arithmetic until then (stripe average, for one).
- **A deep Julia view no longer settles with a smooth, streaked patch behind a straight edge
  (after 0.3.0-beta.27).** Past about 100× a Julia view (the dual view's Julia panel, or Julia
  mode) is rendered against one reference orbit, and a pixel whose orbit passes close to 0 is moved
  back to the start of that orbit. A Julia orbit starts at its own pixel, not at 0, and a pixel moved
  there kept too little of its position for the graphics card's arithmetic, so on one side of a
  straight line its neighbors came out as one smeared blur: at the reported view, about a quarter
  of the panel. A Julia view now also carries the orbit of 0 and moves such a pixel onto whichever
  start keeps more of its position. The reported view now matches a high-precision render across
  the panel. The fix covers the built-in formulas except Phoenix; a custom formula's Julia view is
  unchanged for now. The fault was present since 0.2.6.
- **Zooming with a coloring that reads the orbit's statistics no longer flashes one flat color
  (after 0.3.0-beta.27).** With the second graphics device in use (Advanced ▸ *Second graphics
  card*, *Same card* by default), the other device renders frames of the moving view and the
  window shows them. Under stripe average, triangle inequality, orbit trap and decomposition
  coloring, and an orbit-trap interior, those frames came back without the statistics the coloring
  reads, so most frames of a deep zoom showed a single flat color with the real picture only in
  between. The second device now leaves such frames to the window, which renders them as it always
  has; it still helps a still view's anti-aliasing, and still renders moving frames for the other
  colorings.
- **Zooming in past about 10,000× no longer freezes the picture for a moment (after
  0.3.0-beta.27).** Where the view switches to perturbation arithmetic, its first frame waits for a
  reference orbit, and until one arrives it is planned to show the last picture again, at that
  picture's size. When the orbit arrived during that same frame, the frame rendered instead, at a
  size the previous arithmetic had allowed and the new one does not: on a large window about
  0.4 s of graphics work, which froze the picture, and its timing then held the view coarse for
  several seconds more. That frame now shows the last picture once more, and the next one is
  sized by the new arithmetic.
- **Zooming past the depth where the arithmetic changes no longer blurs the picture for seconds
  (after 0.3.0-beta.27).** At about 10,000×, where the view switches between direct and
  perturbation arithmetic, its learned work size starts over, because a step of one costs
  differently from a step of the other. The first frames after the switch rendered about 2% of the
  pixels shown just before it, and a moving view in perturbation arithmetic, which mostly reshows
  its last picture moved into place, set aside the measurements that arrived on those frames and
  so learned its speed only every 0.3 to 3 s: the picture flashed coarse and took up to 6.5 s to
  sharpen. On a graphics card whose worst case Fractadyne has measured (the RTX 3080 and the RX
  6800 XT), the first frame after the switch is now sized from what the frame before it measured
  in the other arithmetic, on the same pixels, at the card's measured cost ratio between the two
  (and at least to take 40 ms at its worst case); a moving view's measurements all count; and while
  the card has plenty of room the work size climbs up to four times per measurement instead of one
  and a half. In a 5120-pixel-wide window the first frame after the switch keeps about half the
  pixels shown before it, where it kept 2%, and is back to nine tenths of them in half a second. A measurement of the last frame
  before the switch no longer counts for the new arithmetic, on any card. Every frame stays under
  the card's measured ceiling. Other cards, and the extended-range arithmetic of the deepest zooms,
  keep the old rules.
- **A view left alone no longer resets its rendering speed when it wakes (after 0.3.0-beta.27).**
  While a view finishes settling, Fractadyne redraws it on a slow beat, up to once a second, to
  spare the graphics card. The safety stop for stalled graphics work read each of those planned
  one-second waits as a frame that came a second late, and reset both views' learned work size to
  the start, so the next picture rendered coarse and the view relearned from scratch. After a
  pause this happened on the first beat, and on a large view it could repeat every few seconds.
  The stop now judges how late a frame is, not how long the app chose to wait for it.
- **Zooming at a shallow depth no longer drops the picture to a few big blocks (after
  0.3.0-beta.27).** Around 10,000× to 100,000×, where the view changes the arithmetic it uses, and
  on the dual view's Julia panel while the cursor moves c, a new reference orbit could cut the
  view's learned work size to its minimum, 100 times below where it normally starts over. The view
  then rendered a few dozen pixels across, stretched over the whole panel, which flashes as a
  nearly blank frame and took up to 5 s to sharpen. Those cuts guard against an orbit that stops
  letting pixels skip iterations. They now apply only when the orbit being replaced did skip, and
  a work size not yet learned keeps its normal starting value.
- **A long tour no longer fails its render while it loads (after 0.3.0-beta.27).** A tour that
  steps a custom formula's parameters compiles the formula once per value as it is read, about
  10 ms each. A tour with a thousand such keyframes took over 10 s to read, the app's hang watchdog
  saw no progress in that time, and `--render-tour` then exited with 1 although every frame had
  rendered. Each finished compile now counts as progress.
- **Piping the command line's output into a program that stops reading is no longer a crash
  (after 0.3.0-beta.27).** `fractadyne --help | Select-Object -First 5`, or `| head`, closes the
  pipe early, and the next line Fractadyne printed made it crash: exit code 101 and a crash report
  in your profile. It now ends quietly, as a Unix program does, with exit code 141 and one line in
  the log. A window you opened yourself is unchanged.
- **A file dialog left open no longer slows the view down afterward (after 0.3.0-beta.27).**
  While a Save or Open dialog waited for you, the frame that held it read as a very slow frame
  to the safety stop for slow graphics work. Once the dialog closed, the stop reset both views'
  learned work size to the start, so the picture was coarser until it relearned. A dialog held
  over 10 s also logged a false "possible hang". Time in a file dialog no longer counts.
- **Tour captions with no fade show on every frame (after 0.3.0-beta.27).** A caption with
  `fade = 0` was left out of its first frame (and its last), so a label updated every few frames, as
  a value counting up, flickered. It is now a cut: shown from its first frame, and replaced by the
  next caption on the same frame.
- **Slices of parameter space in the formula collection (after 0.3.0-beta.27).** A family with two
  parameters has a four-dimensional parameter space, and a picture is a plane through it. Three
  new entries, under Slices: the Mandelbrot set tilted toward its Julia sets, by a real slope and by
  a complex one (a direction no real angle reaches), and a tilted plane through the cubic family's
  two parameters. They are ordinary step formulas, so they zoom as deep as any other formula. The
  Help's count of the collection is corrected to 56.
- **Saved settings, bookmarks and locations survive damage and come back as saved (after
  0.3.0-beta.27).** A review of how Fractadyne saves and reopens its state found these, now fixed:
  - One value the app could not read in the saved session (a hand edit, a damaged file, or a file
    from a newer version) reset every setting, and the next save made that permanent. Now only that
    setting goes back to its default, the file as it was is kept beside it
    (`session.unreadable.toml` or `session.newer.toml`), and a notice says which settings changed.
  - The same for bookmarks and saved gradients: one damaged entry emptied the list, and the next
    bookmark added replaced the whole file. The entries that read are kept, with a copy of the file.
  - Bookmarks and gradients are saved the way the session is, so a crash or a full disk during a save
    can no longer leave half a file; and two copies of Fractadyne open at once no longer erase each
    other's bookmarks, gradients or formulas.
  - "Reset everything" says it also deletes the saved gradients and the formula library, and they no
    longer come back after it.
  - An exported image of a deep view embeds the view it shows, even when you kept exploring while
    its reference was built.
  - The dual view's Julia pane keeps its own position across a restart and in a saved view, and a
    dual export reopens as the dual view (a separate export's `_julia` image as the Julia set it
    shows).
  - A Kalles Fraktaler location deeper than 1e300× opens at its depth instead of at 1e300×, and an
    Imagina one deeper than 1e308× imports instead of being refused.
  - A location whose zoom or Julia constant is not a number no longer opens to a black screen, and
    the session's settings are held to the ranges the app can set.
  - Fractadyne's own location files no longer report themselves damaged when their notes, or a Life
    pattern's name, hold a curly quote, a dash or a no-break space. A pasted location and a gallery
    entry are checked for damage as an opened file is. In Share, Save writes the location in the box,
    and "Use current" fills the box with a checksummed copy.
  - Notes can be written in any script; they were limited to Western European letters.
  - Also: a center entered as an expression stays exact after a restart; very large L-system and
    Life locations open; a formula's very deep starting view keeps its exponent; the gallery lists
    `.fdn` files saved in UTF-16; a bookmark's thumbnail always goes to that bookmark; a damaged
    bookmarks file cannot make a delete reach outside the thumbnails folder; and a failed gradient
    save no longer says it saved.
- **Open a location saved as .txt (after 0.3.0-beta.27).** Fractal Forums accepts .txt attachments
  but not .fdn, so locations shared there arrive as `name.fdn.txt`. File ▸ Open view or location,
  Load location and Import KF location now take .txt files too. Fractadyne reads the text and tells
  from its contents whether it is a Fractadyne location or a Kalles Fraktaler one; when it reads as
  both, it asks which program saved it. A location file (.fdn too) is read with care: only up to
  4 MB; in UTF-8, UTF-16 or UTF-32 whether or not it starts with a byte-order mark (UTF-16 without
  one is recognized by its zero bytes), or as Windows-1252 when it is not UTF-8, so an old note's
  "café" survives; with any line endings (Windows, Unix, old Mac, mixed, or converted twice); stray
  control characters removed; and a file holding binary data, such as a renamed image, refused.
  When a file is not a location it can read, Fractadyne says why and what it inferred: the encoding
  and line endings it read, which of the lines each program's format needs are missing or which
  value does not read, and for a binary file where the binary data starts and which format its
  first bytes match (PNG, PDF, ZIP…).
- **Multibrot 4 to 8 export deep minibrots right (after 0.3.0-beta.27).** An exported image of a
  view centered on a deep minibrot of Multibrot 4, 5, 6, 7 or 8 could come out entirely as
  interior, black, although the view on screen looked right (the live view does not use this
  step). The
  series approximation, which lets every pixel skip the iterations they all share, checked only
  the terms it keeps; where the reference passes through zero, as it does once a period at a
  minibrot's center, those terms all vanish for powers 4 and up, and the check let the skip run
  on to the iteration limit. At a Multibrot 4 minibrot at 1.1e21× it skipped 199,999 of 200,000
  iterations, so no pixel could escape. The check now also bounds the terms the series leaves out,
  and the skip stops at the minibrot's period: the same view exports as it does with the series
  approximation off. The Mandelbrot set and Multibrot 3 are unchanged.
- **Custom formulas draw deep minibrots right (after 0.3.0-beta.27, GitHub #5).** A custom
  formula at a view centered on a deep minibrot drew the whole view as interior: at the validation
  set's minibrot at 4.9e141×, a custom z² + c was solid where the built-in Mandelbrot shows the
  minibrot. Three things were wrong in a custom formula's deep steps. The reference orbit's closest
  approaches to zero, too small for ordinary floats, were read as zero; a step that restarted from
  the orbit's beginning dropped a term; and every step rounded the reference to single precision
  before multiplying by it, a small error that repeats with the minibrot's period and so adds up
  over tens of thousands of iterations. At that view the custom z² + c now has the built-in's
  interior, its escape counts differ from the built-in's by a median 0.2 iterations (they were 13
  off), it is as close to an exact calculation as the built-in drawn without its shortcuts, and it
  takes the same time.
- **Very deep references are faster on many-core CPUs (after 0.3.0-beta.27).** The accelerated
  build splits each step of a very deep reference orbit across nine threads that wait for each
  other every step, and Windows often put two of them on one core. They now keep to separate cores:
  the benchmark's 1e30000× path took 36–42 s instead of 43–46 s on a 16-core Ryzen, the same
  picture. CPUs with efficiency cores are left as they were.
- **`--render --normalize --gpus` uses every card (after 0.3.0-beta.27).** A normalized render
  from the command line opened the other graphics cards and then rendered on the first alone, and
  logged nothing about it. It now splits across them as other renders do, with the same picture
  (measured on an RTX 3080 and an RTX 3070: 59-iter's GPU work took 4.0 s across both against 7.8 s
  on one), and a render that cannot split says so. The Export dialog's "Use all graphics cards" was
  not affected. `--gpus` and `--worker-gpu` written inside an `@file` are now read too; they were
  ignored.
- **Supersampling at deep views finishes (after 0.3.0-beta.27).** Past 2^33×, a settled view
  averages 24 jittered samples. If the frame budget grew during that run, the frame moved to 2x
  supersampling and no later sample could join the average: with the live view's second device
  turned off the view kept two samples and redrew about 55 times a second without end, and with it
  on (the default) the run stopped at four samples after 20 s. A run now keeps its first sample's
  setting: at a 1e12× seahorse view it holds all 24 samples after about 5 s, and the view then goes
  idle.
- **Stripe's tail window is right at depth (after 0.3.0-beta.27).** Past about 1e28×, where the
  renderer skips runs of iterations (BLA), the stripe tail averaged each skipped run as if every
  iteration in it counted alike, while the tail weighs the latest ones most: at the seahorse at
  1e30× the stripes were up to 0.23 off. A skip now carries the tail's own weighting and lands
  exactly where iterating every step does.
- **Orbit traps are right near deep minibrots (after 0.3.0-beta.27).** Where the orbit passes
  closer to zero than ordinary floats reach (a minibrot's nearest approaches), the shortcut that
  skips iterations (BLA) misread those points, so a trap missed exactly the approaches it exists
  to find: at a minibrot at 9.3e78× the point and cross traps drew one wrong color, as if the
  orbit never came closer than about 1e-10, where it comes within about 1e-40. They now match an
  exact calculation.
- **Very long exports no longer crawl on some cards (after 0.3.0-beta.27).** An export whose
  pixels each run a very long chain of iterations (a minibrot's interior at 200,000, with a
  coloring such as Decomposition that turns the series and BLA off) split its tiles smaller and
  smaller when a tile took over half a second, although a smaller tile took just as long: on an
  RTX 3070 one such image took 30 s in 462 tiles. The tiles now stop shrinking once that is seen:
  4.2 s, the same picture.
- **The palette browser stays quick at high anti-aliasing (after 0.3.0-beta.27).** Each thumbnail
  pixel colored every supersampled sample under it, 16 at 4x and 64 at 8x, so with the browser open
  in the dual view at 8x a redraw kept the graphics card busy for about half a second, and with the
  browser open, turning the dual view back on over a Julia last drawn at 8x stalled the window for
  about two seconds. A thumbnail now reads
  at most four samples a pixel; at 2x and below it is unchanged.
- **The inside's palette is listed under the main palette (after 0.3.0-beta.27).** With the orbit
  trap coloring the inside, its palette rows appeared above the main Palette and pushed it down the
  panel; the main Palette now keeps its place.
- **The palette is anti-aliased (0.3.0-beta.27).** Where the palette's bands are finer than a
  pixel, a pixel shows their average color, so a dense palette near the set reads as its colors
  rather than speckle, without supersampling. With Smooth iteration the width averaged over comes
  from the distance to the set, so the bands close to it stay as sharp as the pixels allow: by the
  seahorse valley, a frame at one sample a pixel has about a third of the error it had, measured
  against a picture of 32x32 samples a pixel. At 3x supersampling and above, and once the view's
  own supersampling has taken a few samples, the average of the samples is already closer, and the
  palette is sampled as before. It is on by default, for saved views too; "Anti-alias the palette"
  under Coloring, or `--no-palette-aa`, turns it off, and a view saved with it off opens with it
  off.
- **Dragging a slow view in the dual view no longer blurs it (0.3.0-beta.27).** When a view had
  finished drawing in tiles (a high iteration count with a coloring such as Decomposition or the
  orbit trap), dragging it or resizing the window in the dual view sent the graphics card frames
  at full size with no limit on their work: about a second each at 250,000 iterations, close to
  where Windows resets the card. The app's safety stops then cut the view to a few dozen pixels
  across. Those frames now get the same limits as any moving frame. And a view whose work was cut
  back now sharpens all the way again while it sits still, where it could stop at less than half
  its resolution until you moved it.
- **The inside's palette can fit its own range (0.3.0-beta.27).** With the orbit trap coloring the
  inside, "Fit to the inside's range" spreads the inside's palette over the trap values measured
  inside the set on screen, one and a half sweeps from their 1st to 99th percentile, so the inside
  shows its structure where the fixed rate left it nearly one color. Exports of the view use the
  same fit; a render from the command line, which has no view on screen to measure, keeps the fixed
  rate. `--interior-fit` turns it on.
- **A solid inside in any color (0.3.0-beta.27).** A color button beside the Inside row sets the
  color of a solid inside under any palette, where it was always near-black; Duotone and Binary go on
  using their dark color there. The command line sets the inside too: `--interior solid|trap`,
  `--interior-palette ID` and `--interior-color R,G,B`. Duotone's and Binary's color swatches now
  show their colors as the view does (they showed them lighter), and open the gradient editor's
  color picker, with its hex field, Cancel and eyedropper.
- **The inside of the set can be colored by the orbit trap (0.3.0-beta.27).** The panel's Coloring
  section has an Inside row: one solid color, or the orbit trap, which shows how near each orbit came
  to the trap, in the outside palette or in a palette of its own (Inside palette). The trap's shape is
  the Trap shape setting, shown whenever the trap colors the inside. The orbit trap method goes on
  coloring its inside by its trap until you choose otherwise, so a view saved before looks as it did,
  and a solid inside is now possible under that method too. Choosing the trap for the inside under
  another method calculates the view again once; changing the inside's palette only recolors it.
  Views, bookmarks, sessions, tours and the render farm carry both choices.
- **Every coloring method side by side on the view you are looking at (0.3.0-beta.27).** Color ▸
  Preview methods…, or the button beside the panel's Method box, opens a sheet of the current view in
  each method, under the method list's headings, with the orbit trap in its three shapes and the
  stripe average at three densities. A method whose data the frame on screen already holds appears at
  once, recolored rather than calculated again: the count and the distance always, and on a deep
  stripe, triangle or trap view the other two of those as well. Resting the pointer on such a cell
  shows that method on the view itself until the pointer moves off, and clicking a cell chooses it.
  A cell that needs a calculation of its own gets one in the background, small and one at a time,
  after a quick probe has estimated how long it will take; one estimated at more than two seconds
  shows the estimate and a Render button instead. Moving the view or closing the sheet stops it.
- **In the dual view, the palette browser shows either pane or both (0.3.0-beta.27).** A Show row
  above the filters chooses what the thumbnails show: the set, the Julia set, or both side by side,
  as the screen shows them (the default). Outside the dual view the browser shows the one view, as
  before.
- **The coloring method list says what each method shows and what it costs (0.3.0-beta.27).** The
  panel's Method box and Color ▸ Method list the methods under headings: Escape count, Distance,
  Orbit statistics and Angle. Resting the pointer on a method says what it shows, whether switching
  to it recolors the view at once or calculates it again, and what it gives up on the view in front
  of you: the deep-zoom speed-ups (series approximation and BLA) at the depths where it goes without
  them, glitch correction in exports, and zoom videos. A method the fractal cannot color by is still
  grayed out with the reason.
- **140 new palettes in seven collections (0.3.0-beta.27).** Color ▸ Palette and the panel's
  Palette list gain seven groups of twenty after the holidays: Rocks and minerals (amethyst,
  malachite, lapis lazuli, labradorite's flash, a bismuth crystal's oxide rainbow), Plants and
  fungi (sunflower, wisteria, fly agaric's spotted cap, tulip fields in rows, foxfire's glow),
  Animals (peacock, tiger, zebra, monarch butterfly, kingfisher, honeybee), Food (coffee,
  watermelon, sushi, Neapolitan ice cream, dragon fruit), Painters (Botticelli, Vermeer, Hokusai,
  Van Gogh, Klimt, Munch, Kandinsky, Hilma af Klint, Amrita Sher-Gil, Torres-García), Biomes
  (rainforest, tundra, kelp forest, deep sea, hydrothermal vent, salt flat) and Cities and
  landmarks (Chefchaouen, Marrakech, Kyoto, Petra, Machu Picchu, Havana, Burano, Golden Gate).
  Each is at least as far from every other palette as the first fifty are from each other. The
  palette browser can filter by five new themes, Minerals, Plants, Animals, Biomes and Places,
  which a few of the first fifty carry too (Black Opal, Coral Reef, Desert, Cherry Blossom,
  Lavender Fields, Emerald Isle). The browser's thumbnails are laid out in a near-square atlas, so
  they fit the graphics card's texture limit with every palette and saved gradient.
- **A tour can set its coloring (0.3.0-beta.27).** A `[render.coloring]` table takes the keys a
  saved view carries: the method, the stripe density and tail, the trap's shape, relief lighting,
  the distance glow, Duotone or Binary with their two colors, and the normalization switches. Each
  key it names replaces the viewer's setting while the tour plays, live or rendered, and the
  viewer's own coloring comes back when it ends. A misspelled key or a value out of range stops the
  tour with an error naming it. `TOURS.md` lists the keys.
- **A tour's palette morph shows for anyone who has made a custom gradient (0.3.0-beta.27).** A
  morph between two keyframes' palettes drew the viewer's own custom gradient instead of the morph,
  in live playback and in a rendered tour, for anyone who had ever edited or imported one. The
  morph now shows, and the viewer's gradient comes back when the tour ends.
- **On a deep view, switching among stripe average, triangle inequality and the orbit traps no
  longer recalculates it (0.3.0-beta.27).** Past 1e28× a view colored by any of them now
  calculates all three as it goes, so a switch to another of them recolors the picture at once
  instead of starting a calculation that can take minutes; changing the trap's shape still
  recalculates. The price is in every such frame: 2–4% more GPU time on the RTX 3080 and 3070,
  2–7% on the RX 6800 XT. Shallower views, where a recalculation is quick, calculate only what their
  method needs, as before. `--set GBUFFER_DEEP=0` turns it off for comparison.
- **Switching between Smooth and Distance coloring no longer recalculates the view
  (0.3.0-beta.27).** Neither needs anything from the calculation beyond what every view computes,
  so the picture on screen is recolored at once; on a deep view the recalculation took as long as
  the view itself. Behind it, what a view calculates is now separate from the method it shows, the
  groundwork for switching among the other methods just as fast.
- **Newton no longer offers coloring methods it cannot draw (0.3.0-beta.27).** Stripe average,
  triangle inequality, the orbit traps and decomposition color by statistics of a pixel's escaping
  orbit, and a Newton pixel converges to a root instead, so each of them colored the whole Newton
  view one color. The method box and the Color menu now gray them out for Newton, saying why when
  you point at one. A session that already uses one keeps it, with a note under the Method box, and
  `--method` says so on the command line.
- **Distance coloring no longer draws black dots near the boundary (0.3.0-beta.27).** Where a
  pixel takes a long time to escape, the distance to the set is tiny, and the calculation squared a
  number too large for the graphics card's precision: the distance came out as minus infinity and
  the pixel black. It happened most on Phoenix (1,672 black pixels in one 320x200 view at 1e3x,
  where 54 belong there), on Multibrot 3 to 8, and on Mandelbrot and Julia boundaries. The distance
  glow skipped the same pixels, leaving them without its bands. Both now draw them; every other
  pixel is exactly as before.
- **A test that renders every coloring method (0.3.0-beta.27, for testing).** `--coloring-matrix`
  renders each coloring method and its variants (each orbit-trap shape, the stripe tail) at the 82
  views of `validation/coloring/views.toml`: every fractal family, two Julia sets and a custom formula,
  from the overview to 7.4e143x. It checks each picture: not one flat color and no NaN pixels, not
  Smooth's picture, the same twice, Distance unmoved by anti-aliasing, and BLA and the series
  approximation drawing what the plain render draws. Two correct renders of a deep view's speckle
  differ, so a pixel is judged where the picture is smooth and stable, and a render passes when it
  changes no more pixels there than a nudge of a thousandth of a pixel does. It writes a contact
  sheet per view and per method to look at, the evidence of each failed comparison, and a JSON and
  a summary; GPU times are compared with the card's own baseline, as a warning only. The 738
  pictures take about 5.5 minutes on an RTX 3080; `--quick` runs nine views, and the self-test runs
  those (about 26 s). A red picture the view set lists as known, with its reason, is reported and
  not counted. Its first runs found two bugs, now in TODO.md: Distance coloring draws NaN pixels where
  the derivative overflows (most on Phoenix and Multibrot), and Newton offers the statistics methods
  but draws each as one color.

- **Fractadyne starts on computers that offer only OpenGL (0.3.0-beta.27).** On a machine without a
  Vulkan driver it crashed a third of a second after launch, every time, before showing anything:
  it asked the OpenGL driver for the limits of a web browser's graphics, which allow none of the
  storage buffers the renderer needs. It now asks the driver for what it actually has. The first
  launch on OpenGL can take a minute or more while the driver compiles Fractadyne's shaders (82 s on
  an RTX 3080); later launches take under a second. A driver that really cannot run it gets a
  message naming the card and what to update, instead of a crash, and the log now names the
  graphics card before anything can fail on it.
- **Fractadyne starts on computers with an old Vulkan loader (0.3.0-beta.27).** On a 2012 MacBook
  Pro running Windows (GeForce GT 650M, a 2017 NVIDIA driver, and the Vulkan loader from 2016), it
  crashed while listing the graphics cards, before showing anything. Fractadyne now checks the
  Vulkan loader before using it: one from before Vulkan 1.1 (2018) is left out, and Fractadyne runs
  on OpenGL instead. The log and `--list-adapters` say when this happens. A newer graphics driver
  brings a newer loader, and setting `WGPU_BACKEND=vulkan` still tries Vulkan.
- **If Vulkan cannot open the window, Fractadyne starts again on OpenGL (0.3.0-beta.27).** On the
  same MacBook Pro with a newer Vulkan loader, Vulkan lists the graphics card and then fails while
  opening the window, and Fractadyne stopped there with an error. Now, when the window cannot open on
  Vulkan, Fractadyne starts itself again at once on OpenGL, in the same place on the screen, and says
  so in a short notice. It remembers this: later launches on that computer go straight to OpenGL until
  a new version of Fractadyne or a new Vulkan loader is installed. The record is
  `vulkan-failed.toml` in the settings folder; deleting it, or setting `WGPU_BACKEND=vulkan`, tries
  Vulkan again. A command-line task does not start again: it fails as before, and the next run uses
  OpenGL.
- **If the graphics driver crashes Fractadyne at start-up on Vulkan, the next start uses OpenGL
  (0.3.0-beta.27).** A driver that crashes outright takes the program with it, so nothing could
  switch in that launch, and every later launch crashed the same way. Now Fractadyne notes how far
  each start-up got, and on which card and graphics API. When a start-up on Vulkan ends in a crash,
  the crash dialog says the next start will use OpenGL, and the next start does, with the same
  notice and the same `vulkan-failed.toml` record. A start-up that ended with no crash report (the
  window was ended from Task Manager during a long shader compile, say) counts only when it happens
  twice in a row at the same step. If OpenGL then crashes at start-up too, the record is removed and
  the next start tries Vulkan again.
- **A slow graphics card's first frames stay short (0.3.0-beta.27).** Before it had measured
  anything, Fractadyne sized the first frame for a fast desktop card. On an Intel HD Graphics 4400,
  the first frame of a deep zoom kept the GPU busy for 1.4 seconds, close to the 2 seconds after
  which Windows resets the graphics driver. On a card it has no measurements for, Fractadyne now
  times one small pass in each precision mode at start-up, and sizes the first frames, and the most
  work it hands the GPU at once, from what the card measured. On that laptop the first frame now
  asks for about 50 times less work. The check can only lower these limits, so a fast card keeps
  them as they were; it takes about 0.2 s at start-up there, and about 7 s on the Intel laptop,
  where most of that time is its driver compiling shaders the first time they draw. The result is
  saved for each graphics card, driver and power state (plugged in or on battery, battery saver,
  the power plan and power mode, and the processor's clock limit), so the full check runs once per
  version and state. A later launch in the same state uses the saved result at once, and confirms
  it afterward: once the picture is up and the view is still, it measures one mode again in the
  background, and if the result has moved, it measures every mode again and saves the new result.
  On OpenGL, where the graphics driver serves one thread at a time, that check runs on the
  window's own thread, so on the Intel laptop the window pauses once for a few seconds while the
  driver compiles the check's shader; a small window says so before the pause, and then shows the
  result for a few seconds. `--set STARTUP_PROBE=0` turns the check off; deleting
  `speed-checks.toml` in the settings folder makes the next launch measure again.
- **Applying a custom formula no longer crashes on a slow OpenGL driver (0.3.0-beta.27).** On an
  Intel HD Graphics 4400, applying a formula from the formula window crashed Fractadyne about a
  second later. Its shaders were compiled on a background thread, and the OpenGL support
  Fractadyne uses stops the program when one thread waits more than a second for the graphics
  driver while another holds it. On OpenGL the formula's shaders are now compiled on the window's
  own thread, so the window pauses while they compile (about 2.6 s on that laptop). A check that
  timed the floatexp mode on a background thread just before a dive reached it is skipped on OpenGL
  for the same reason.
- **Fractadyne starts on older Intel graphics (0.3.0-beta.27).** On an Intel HD Graphics 4400 (a
  2014 laptop whose only graphics API is OpenGL), the graphics driver crashed every time while it
  compiled Fractadyne's main shader, on the newest driver the card has too. That driver's compiler
  fails on a shader that large, so on OpenGL the shader is now built in two halves, one for the
  direct and double-float precision modes and one for floatexp, each about half the size. Every
  mode computes exactly what it did before. Vulkan and Direct3D keep the single shader: the halves
  were measured there too and were not faster. For developers, `--gl-link-bisect` finds what in the
  shader an OpenGL driver's compiler crashes on, linking each variant in a process of its own.
- **A crash says what happened (0.3.0-beta.27).** When Fractadyne has to close because of an error,
  the window no longer just disappears: a message names the error, says where the crash report was
  saved and how to send it, and offers to open the folder. It appears only when you started the
  program yourself, never in a command-line render or a test run. The next launch no longer files a
  second, empty report about a session that had already written its own. On Windows this now
  covers crashes that are not program errors too, such as an access violation inside a graphics
  driver: the report names the exception, the library it happened in (the graphics driver, when
  it was), what the driver was compiling at the time and the crashed thread's call chain. The
  message itself says what happened in plain words (for example, that the graphics driver crashed
  while it was compiling Fractadyne's shaders), when (at start-up, opening the window, starting
  the graphics device or preparing the shaders, or while running), which graphics card, graphics
  API and driver version, and what to check or try for that failure: the newest driver from the
  card's maker (or from the computer's maker, whose customized driver on a laptop or brand-name
  computer the card maker's installer often refuses to replace), the computer's other graphics card (`--list-adapters`, `--adapter`), the computer
  itself rather than a Remote Desktop session, starting again, or a newer Fractadyne. A program
  started from a terminal prints the same there.
- **Stripe, triangle-inequality and orbit-trap coloring keep their whole orbit in deep exterior
  views (0.3.0-beta.27).** Past about 1e28×, where the reference orbit escapes well within the
  iteration budget, the renderer skips the first stretch of every orbit with a series
  approximation, and these three methods lost the statistics of that stretch: at 1e30× they colored
  from the last few iterations of a 3,090-iteration orbit, and the view came out a different color.
  The skipped stretch is now folded in from the reference, as the BLA skips already did, and these
  views match the same view iterated in full.
- **Stripe and triangle-inequality coloring no longer draw rings on Multibrot 3–8 (0.3.0-beta.27).**
  On every power but 2 (Multibrot 3–8, and Burning Ship, Tricorn, Celtic and Buffalo at powers
  3–5), these two methods drew a sharp ring along every iteration band: the blend between the
  last two averages took the pixel's position inside its band from a formula that is right only at
  power 2. They now run smoothly across the bands. Mandelbrot and the other power-2 families look
  exactly as before.
- **Distance, relief lighting and glow are grayed out where they cannot work (0.3.0-beta.27).**
  They read the distance estimate, which only Mandelbrot, Multibrot 3–8 and Phoenix have. On
  Burning Ship, Tricorn, Celtic, Buffalo, Newton or a custom formula, Distance colored the whole
  view one color and relief and glow changed nothing, with no word why. Now Distance is grayed out
  in the method list (panel and Color menu) and relief and glow in Effects, each with a tooltip
  saying why. A setting already on stays on, with a note saying it does nothing on this fractal,
  and comes back into play when you switch to one that has a distance estimate. On the command
  line, `--method distance`, `--light` and `--de` say so for such a fractal.
- **A saved view keeps its coloring method and effects (0.3.0-beta.27).** A `.fdn` file, a
  bookmark, a Share location and the view inside an exported image now carry the coloring
  method with its settings (stripe density and tail, trap shape), relief lighting, the distance
  glow, Duotone or Binary with their two colors, and the Normalize deep colors, Always fit range
  and Log color scale switches. Before, they carried only the palette, Cycle, Offset and Divide
  iterations, so a stripe or orbit-trap view reopened in whatever method was current, without its
  lighting. A setting is written only when it differs from the default and changes the picture,
  so an ordinary Smooth view's file is unchanged. A view saved before this records none of these
  settings and opens in Smooth with the effects off; a hand-written location that states no
  coloring leaves yours as it is. An older Fractadyne opening a new view that does carry them
  lists them as unknown fields and keeps its own coloring.
- **The palette browser has a Close button (0.3.0-beta.27)**, below its details, as every other
  dialog has. Before, the only way out was the small × in its title bar.
- **Turning on the stripe tail redraws the view (0.3.0-beta.27).** Ticking "Tail only (deep
  zoom)" under Stripe average, or changing its Tail length, over a view that had finished drawing
  left the picture exactly as it was: the renderer decided whether to redraw from a list of
  settings that did not include the tail, so the new setting showed only once something else
  changed the view. It now redraws at once.
- **The coloring sliders can be set from the command line (0.3.0-beta.27).** `--cycle`, `--offset`,
  `--light-height` (Relief), `--glow-strength` (Glow) and `--glow-width` (Band width) set the
  Coloring and Effects sliders for a `--render`, each within its slider's range; a value outside
  it is an error, and a relief or glow setting without `--light` or `--de` says it has no effect.
  Before, a command-line render could only use whatever the last session left in them. In a
  `--profile` regions file, `trap` and `stripe_freq` set the orbit trap's shape and the stripe
  density, and an unknown key, method, trap or fractal is now an error: an unknown method used
  to profile Smooth, and an unknown fractal the Mandelbrot set, under the region's name.
- **Distance coloring and the distance glow measure in screen pixels (0.3.0-beta.27).** The
  distance to the set was measured in the renderer's samples, and with anti-aliasing a pixel holds
  several samples, so at the default 2× every distance read one octave too far: the Distance colors
  sat further along the palette, the glow bands shifted whenever the anti-aliasing level changed,
  and they moved again between a moving view's reduced-resolution frames and the settled frame.
  Distances are now read per screen pixel in the live view, in exports and in the palette browser's
  thumbnails. Views with anti-aliasing off look the same as before; at 2× and 3× the Distance colors
  and glow bands move to where they are at 1×.
- **An export from the Export dialog comes out the same every time (0.3.0-beta.27).** About half the
  time, a few tiles of an export started from the dialog were rendered slightly differently:
  scattered pixels in the busiest parts of a row of tiles, early in the render. Exporting a deep
  Multibrot 8 view and its Julia set eight times gave anywhere from 0 to 40,738 pixels that differed
  from the same export rendered without the dialog. The export rendered on the same graphics device
  the window draws with, from another thread, and the two did not always keep out of each other's
  way. It now renders on a device of its own on the same graphics card, which takes about half a
  second to open, and eight exports in a row came out identical. If the card will not open a
  second device, the export uses the window's, as before, and the log says so.
- **Deep zoom asks less of a very slow graphics card at once (0.3.0-beta.27).** On a 2012 MacBook
  Pro's GeForce GT 650M with NVIDIA's 2017 driver, OpenGL computes a deep-zoom step about ten times
  slower than even an Intel HD Graphics 4400, and the live view's smallest piece of work, sized for
  faster cards, took up to 2 seconds of GPU time, the limit at which Windows resets the graphics
  driver. On a card the start-up check measures that slow, the smallest piece is now sized from its
  measured speed. Every other card measured keeps the sizes it had. ⚠**Known limitation:** on that
  card a deep-zoom frame at full resolution still takes 1 to 1.3 seconds of GPU time, because each
  pass over the frame costs it about 0.4 microseconds a pixel however little it computes; deep zoom
  there is slow, and close to that limit. Vulkan cannot help there: with that driver, Vulkan stops
  at start-up in the graphics library Fractadyne uses.
- **A large export works on a slow graphics card (0.3.0-beta.27).** On an Intel HD Graphics 4400,
  exporting a view in dual view at 3840 pixels wide with 2× supersampling saved an all-black image,
  and then the window stopped responding for good. The export sized each pass of GPU work for a fast
  desktop card, and on that laptop some passes took nearly 3 seconds. Exports now size their passes
  from the speed the start-up check measured on the card, about half a second or less each there:
  the same export now comes out right in about 77 seconds, and the window keeps working. A fast card
  exports as before. On OpenGL, an L-system export renders on the window's own thread, so the window
  stops until it is done, and a small window says so first; Use all graphics cards does not apply to
  OpenGL.
- **The Julia panel stays put while you export (0.3.0-beta.27).** In dual view, the Julia panel
  follows the cursor across the Mandelbrot panel until you pin it, and with click-to-zoom on a
  plain click zooms rather than pins (Ctrl+click pins). Moving the mouse to reach the Export dialog's
  buttons, or while a deep export prepared its reference, moved the Julia set on screen, and a deep
  export then rendered the Julia set from wherever the mouse had ended up rather than from where it
  was when you pressed Export. The Julia panel now ignores the cursor while the Export dialog is
  open or an export is running, and an export takes the Julia parameter, size and supersampling
  from the moment you press Export.
- **Exports from the Export dialog are several times faster (0.3.0-beta.27).** An export runs in
  the background while the window stays live, and the window redrew itself every frame to move
  the progress bar. Each of those redraws held up the export's next piece of work on the graphics
  card, even with nothing changing on screen: a side-by-side export of a deep Multibrot 8 view took
  99.8 s from the dialog and 17 s from the command line, the same image bit for bit. The window
  now redraws ten times a second while it waits, and at once when you move the mouse or press a
  key, and the same export takes 17.3 s (`--set EXPORT_POLL_MS=0` redraws every frame again, for
  comparison). The log now also records each panel's render time for a
  side-by-side or two-file export (`gui-export-map`, `gui-export-julia`).
- **Orbit trap, stripe and other orbit colorings render much faster in views with black interior
  (0.3.0-beta.27).** A pixel that never escapes used to run every one of its iterations when the
  coloring measures the orbit, and in deep views it always did. It now stops as soon as its orbit
  comes back to exactly where it was, as shallow views and Julia sets already did: at that point
  it can never escape, and the orbit trap has already seen the orbit's closest approach, so the
  picture is the same, bit for bit. A pixel inside the same minibrot as the view's reference orbit
  is caught too, once that orbit's stored values repeat. A Multibrot 7 orbit-trap view at
  6.4e6× and 250,000 iterations, where half a percent of the pixels were interior and took 85% of
  the time, renders in 12.4 s of graphics-card time instead of 56.9 s (RTX 3080, 1920 × 1200 at
  2× supersampling). Pixels on the very edge of a minibrot settle too slowly to be caught and
  still run in full. `--set CYCLE_CHECK=0` turns it off for comparison.
- **Twenty holiday palettes, from Lunar New Year to New Year's Eve (0.3.0-beta.27).** Color ▸
  Palette and the panel's Palette list gain a "Holidays" group, in the order of the year: Lunar
  New Year, Valentine's Day, Mardi Gras, Holi, Nowruz, Eid al-Fitr, Easter, Vesak, Midsummer,
  Matariki, Mid-Autumn, Meskel, Halloween, Day of the Dead, Diwali, Thanksgiving, Hanukkah,
  Christmas, Kwanzaa and New Year's Eve. Each takes its holiday's own colors: Diwali's diya flames,
  marigolds and rangoli magenta on an indigo night; Easter's pastel egg stripes between white lines;
  the Day of the Dead's marigolds, papel picado and sugar-skull white. They follow the thirty
  presets, so views and sessions saved with an earlier palette open as before. A palette list now
  opens scrolled to the palette in use, which with fifty presets can be far down the list.
- **A palette browser, and tags to find a palette by (0.3.0-beta.27).** Color ▸ Browse palettes…,
  or the new button beside the panel's Palette list, shows the current view in every palette at
  once, the built-in ones and your saved gradients, and opens on the palette in use. Resting the
  pointer on a thumbnail previews it on the view and clicking chooses it, as in the lists. The
  thumbnails are the view's own iterations recolored, not rendered again, so they appear at once
  at any depth and follow the view as it refines. Every palette has tags: its colors, warm or
  cool, calm, lively or frantic, dark, light, pastel or vivid, smooth, banded, single-hue or
  rainbow, all measured from the colors, so a gradient you saved or imported has them too; and a
  theme (holidays, seasons, nature, retro, art, materials, science, food) and a purpose
  (analytical, built to read the structure, or aesthetic), given by hand. Click tags to see only
  the palettes that have all of them. A saved gradient takes tags of your own, typed or chosen,
  kept in the gradient library. `--list-palettes` prints every built-in palette's id, name and
  tags.
- **Palettes are saved by name (0.3.0-beta.27).** A view file, an exported image and the session
  used to name the palette by its position in the list, so the list could only ever grow at its end.
  Each built-in palette now has a permanent id, such as `lunar-new-year`, and that is what is saved
  (`palette_id=`), with the old number beside it so an older Fractadyne still opens the same
  palette. Files saved before this open exactly as they did. `--palette` and a tour's `palette =`
  take the id, the name or the old number; an unknown palette on the command line now stops with a
  message instead of quietly using the last one in the list.
- **The panel's Palette box shows the palette, not just its name (0.3.0-beta.27).** The chosen
  palette's color strip sits before its name, as it does in the list, for presets, saved gradients,
  duotone and binary alike.
- **US spelling throughout (0.3.0-beta.27).** The English interface, help and messages now use US
  spelling: color, center, gray, canceled. Saved files are unaffected: L-system files are now
  written with `color`, which every version since L-systems arrived reads, and the British
  spellings that files and the command line already accept (`colour`, `centre`, `neighbourhood`)
  are still accepted.
- **Divide iterations, for views the palette cannot keep up with (0.3.0-beta.27).** A new slider
  under Cycle in the Controls panel divides the iteration count by up to 10,000 before it is
  colored, so the palette repeats that many times more slowly. Cycle alone stops at one palette
  per 250 iterations; on a view whose escape counts climb by hundreds between neighboring pixels,
  such as kaludix's Dinkydau's Flake from the benchmarks thread, every Cycle setting is moiré, and
  dividing by 8, as he suggested, brings the flake out. Its tooltip says how many iterations one
  trip through the palette takes. It applies to the Smooth method, and is grayed out under
  "Always fit range", which fits the palette to the view however the count is divided. Saved with
  the view (`iter_div=`, written only when it divides, so other views are saved exactly as before)
  and in the session; `--iter-div N` on the command line; render-farm jobs carry it.
- **Stripe, orbit-trap and similar colorings no longer stay pixelated after a slow spell
  (0.3.0-beta.27).** These colorings cannot spread a frame's work over several passes, so the
  live view sharpens them with tiles instead, and it started the tiles only once it had learned
  how much work a frame can hold. If the screen had been slow to update just before (a window
  covering Fractadyne, a busy GPU), a safety cut-off dropped that budget to its minimum, the view
  shrank to 16 × 16 blocks, and it never learned the budget again, because a finished view sends
  no more work to learn from: a Multibrot 7 orbit-trap view reloaded from a file stayed as large
  colored squares. Such a view now starts its tiles straight away, and each tile it draws teaches
  the budget again.
- **The program file carries its icon (0.3.0-beta.27).** Windows takes a program's icon for
  Explorer, shortcuts, the Start menu and taskbar pins from the .exe itself, and Fractadyne's
  had none: it set its icon only once its window opened, so a shortcut showed a blank icon and
  Change Icon reported that the file "contains no icons". The exe now contains the same spiral,
  16 to 256 pixels, in the standard and the accelerated download.
- **Orbit-trap coloring is no longer drawn as one flat color in the live view (0.3.0-beta.27).**
  The live view could render an orbit-trap frame by a route that skips the per-orbit trap
  measurement (the one it uses to spread deep work over several passes), and then every pixel got
  the same "no measurement" value: a Multibrot 7 view and its Julia set, side by side, came out
  as a single cream color, or nearly. The orbit trap now takes the same route as the other
  colorings that measure the orbit (stripe, triangle inequality, decomposition), and the panel
  shows its real values. Like those colorings, it is slow to settle at very high iteration
  counts; it needs far fewer, since an orbit's closest approach comes early.
- **"Always fit range" works with the orbit trap (0.3.0-beta.27).** The orbit trap colors each
  pixel by how close its orbit comes to the trap, and in the Mandelbrot set those distances often
  differ little across a view: at 0.77404 + 0.24417i ×21,000 (Multibrot 7) nine pixels in ten
  used under a tenth of the palette, so the view read as nearly one color. With Orbit trap chosen, "Always fit range" now spreads the palette
  over the trap values on screen, from the 0.5% that come closest to the 0.5% that stay farthest,
  so a few pixels on a minibrot's center cannot squeeze the rest back together; a Julia set gets
  the same. "Log color scale" applies to it too, and is no longer grayed out when "Always fit
  range" is the only normalization ticked. Saved views keep their colors unless the box is ticked.
  A view at rest keeps the window it was given, so its supersampling finishes: the values at
  the window's ends can differ a little from one sample to the next, and following them
  restarted the supersampling of a deep Multibrot 8 view for as long as it stayed on screen.
- **High-power Julia sets no longer show false black specks (0.3.0-beta.27).** In a Multibrot 3–8
  Julia set, an orbit that passes very close to the center lost the detail that sends it out
  again: the renderer's single precision rounded it onto the orbit of c itself, and where that
  orbit repeats, the pixel stayed in and was drawn black. Near a minibrot's center, where a
  Julia set beside a deep view is usually taken, that was hundreds of scattered pixels: 380 of
  408,240 for a Multibrot 8 Julia set at c ≈ 0.32295 + 0.98330i, every one of which escapes within
  491 iterations in double precision. A pixel now switches to double-single arithmetic once its
  orbit comes that close, and none stay in; the rest of the picture is closer to double precision
  too (98.5% of pixels within one iteration, from 96.9%). The pixels that switch cost about three
  times as much per step, so such a Julia set renders in roughly twice the time, still a
  fraction of what it took before the change below. The Mandelbrot side is unchanged.
  `--set HONEST_STEP=0` turns it off for comparison.
- **Julia sets, and shallow views with black interior, render many times faster
  (0.3.0-beta.27).** A pixel that never escapes used to run every one of its iterations, however
  many the view asked for. In the renderer for shallow views and Julia sets, a pixel whose orbit
  comes back to exactly the same value now stops there, since it can never escape: the same
  picture, bit for bit, sooner. On an RTX 3080 a Multibrot 8 Julia set at 267,346 iterations
  dropped from 6.9 s to 0.01 s, which was most of the time a side-by-side export of a deep
  Multibrot 8 view and its Julia set took; the Mandelbrot set's opening view at 100,000 iterations
  went from 120 to 49 ms, and Multibrot 8's from 515 to 160 ms. Deep views, which use the
  perturbation renderer, are unchanged here (see above for what changed for them since).
  `--set CYCLE_CHECK=0` turns it off for comparison.
- **On processors with few cores, the live view no longer stutters while it picks a new reference
  (0.3.0-beta.26).** At great depth, choosing a reference orbit is seconds of work spread over
  every core, and during a zoom the view can be choosing two at once. On an 8-thread processor
  that left the screen waiting for a free core: on a Core i7-9700K with an RX 6800 XT, a zoom to
  2.3e999× past a minibrot that leaves the frame missed 21 to 27 frames in its last second and a
  half, every run. The live view's reference work, and every thread it starts, now runs below
  normal priority, so drawing the screen comes first: the same zoom misses 0 to 5 frames, and
  references arrive as quickly as before. Exports keep normal priority, and on processors with
  cores to spare nothing changes.
- **A `--center` on the command line is read to the precision its zoom needs (0.3.0-beta.26).** A
  short decimal such as `0.25000000000001` was read to about 64 bits whatever the zoom, so past
  about 1e17× the view's center could land many pixels from the point written: 40 pixels at
  3.4e21× in the render that found it, a point beside the main cardioid's cusp whose escape count
  π predicts. The Go-to box and tours already read coordinates this way. Coordinates written out
  in full, as Fractadyne saves them, were not affected.
- **Renders with millions of iterations no longer redo thrown-away work that could reset the
  graphics driver (0.3.0-beta.26).** A long render runs on the graphics card in passes. The card
  shades pixels in groups of 2×2, so where a piece of the frame had an odd width or height it also
  ran the pixels just past its edge, and those read state that no pass had written: in every pass
  they started again from the first iteration. Their results were discarded, so the image was
  right, but the time was spent: a 17×17 render at 3.1 million iterations made passes longer than
  Windows' 2-second limit, and the driver reset, twice, on an RTX 3080. Those pixels now stop at
  once. Images are unchanged. Most renders are no faster, since they seldom need many passes;
  high-iteration renders whose pieces have an odd side are (a 17×17 test frame at 20 million
  iterations: 18 s of passes before, 4 ms after).
- **Very deep views whose reference passes close to zero no longer come out black or banded
  (0.3.0-beta.26).** Near a minibrot, the reference orbit returns close to zero once every
  period. Fractadyne stores those dips in a wider form for the graphics card, but it read each one
  through an ordinary double first, and a double cannot hold a number much below 1e-308: a
  deeper dip was stored as zero, or as infinity just above that range. Every pixel then lost
  the difference from the reference that the dip carries and followed the reference out. At
  2.3e999× beside a minibrot of period 14,416, an export using the old reference choice came out
  entirely black, and with BLA off every pixel escaped within 8,000 iterations of the reference.
  With that minibrot just outside the frame, every export drew a flat disc or a single flat
  color. The dips are now stored from the full-precision value. Those views now take two to three
  times as long, because the real picture costs more to compute than the broken one did. This applies to stills, tours, zoom
  videos and the live view, typically past about 1e600×; shallower renders are unchanged.
  Reference orbits saved by earlier builds are built again, not reused.
- **Deep exports render faster when a minibrot is in the view but not at its center, and at
  1e1000× they now come out right (0.3.0-beta.26).** An export takes its reference orbit at the
  view's center when it can. When the center lies just outside a minibrot, its orbit escapes
  before the render's last iteration, and Fractadyne tried a hundred other points and built one
  of them for the whole iteration count. It now finds the minibrot's own center, its nucleus,
  whose orbit repeats, and uses that: the reference costs one period instead of millions of
  iterations. The deeper Cerebral Spin benchmark scene (6.7e152×, 2 million iterations) takes
  3.4 s at 4K instead of 7.2 s. A new test set puts four minibrots at 136 places in and around the
  view; its off-center views of the 6.7e152× minibrot take 1.6 to 1.9 s instead of 3.3 to 4.8 s at
  1080p. (The wrong pixels and black images the old reference drew at 1e1000× came from a
  separate fault, fixed in the entry above.) Stills, tours, zoom videos and the live view; the
  live view's use can be switched off alone with `--set NUCLEUS_REF_LIVE=0`.
- **A render past the graphics card's reference-orbit limit no longer paints false color inside
  minibrots (0.3.0-beta.26).** A graphics card holds a reference orbit of limited length
  (7,452,444 iterations on an RTX 3080). An export that asked for more iterations than that, at a
  view whose reference neither escapes nor repeats, carried on past the reference's end, and the
  pixels that had followed the reference furthest lost their position there and escaped: the
  deeper Cerebral Spin at 7.5 million iterations drew an ellipse of 1,828 colored pixels inside
  its minibrot, which is all interior. Exports, tours and zoom-video strips now stop at the
  reference's last sample, as the live view already did (its status bar says "depth limit"), and
  the log says when they do. Renders that stay within the limit are unchanged.
- **The palette lists preview a gradient before you choose it, and "Edit gradient…" edits the one
  on screen (0.3.0-beta.25).** Rest the pointer on a gradient in Color ▸ Palette or in the panel's
  Palette list and, after a moment, the view shows it; choosing it keeps it, and closing the list
  any other way puts the chosen palette back. A preview is never saved: exports, snapshots and
  bookmarks use the palette you chose. "Edit gradient…" used to reopen the last custom gradient
  whenever there was one, so after choosing a preset it put that older gradient back on screen in
  place of the preset; it now starts from what the view is showing — a preset, a saved gradient,
  the duotone ramp or Binary's color — and Cancel puts back the palette as it was before, the
  preset or two-color mode included.
- **AMD graphics cards render up to 2.7× faster, and compute what NVIDIA's do (0.3.0-beta.25).**
  The shader's double-precision helpers computed an error term on every addition that NVIDIA's
  shader compiler has always thrown away, so every NVIDIA render, every reference image and the
  Fraktaler-3 comparison were made without it. AMD's compilers kept it, at a large cost and for no
  visible gain. The renderer now drops it on every card. Dropping it alone was not enough on AMD:
  its compiler then fused a multiply into the add that followed it, counting the product's error
  twice, in some shaders and not others, so seven self-test checks that need two code paths to
  agree failed. A probe now asks each graphics card's compiler, once at startup, whether it does
  that, and where it does, a barrier keeps the product apart. On an RX 6800 XT at 4K, a 1.3e6×
  view's GPU time fell from 3.2 s to 1.2 s, 1.2e148× from 9.8 s to 5.8 s, and the
  28.5-million-iteration minibrot from 14.2 s to 7.3 s; every self-test check that compares two
  code paths passes, including "a wider canvas contains the narrower one", which had failed on
  that card under Windows since it was written. Its renders now match an RTX 3080's more closely
  (the same counts of pixels reaching the iteration cap at two of the measured views). On an RTX
  3080 nothing changes, pixel for pixel. `--gputest` still tests the exact arithmetic, reports the
  probe's verdict, and compares each row with the error terms dropped; its new rows 19–23 show
  an opaque barrier keeping the arithmetic exact on DX12, Vulkan and OpenGL on both cards, which on
  NVIDIA would cost 1.4–3.4× the GPU time, so the renderer does not do that.
- **The machine profile's event list reads cleanly and keeps every driver reset (0.3.0-beta.25).**
  On PLUTO (Windows 11 23H2, the beta.24 release battery), each event's level read "Errora": wevtutil
  ends the field with a NUL and leaves part of an earlier string after it, so a field now ends at its
  first NUL. The same list was 40 lines, 39 of them the app's own crash records from test runs, which
  would have pushed out any older driver reset; the app's own crashes now take at most 10 lines, and
  driver resets, GPU reset reports and unclean restarts the rest.
- **Diagnostics that answer the next question in the same run (0.3.0-beta.24).** A report from
  someone else's machine used to take several rounds: the GT 710's needed a second one to learn how
  fast the card was, and a device-loss report one to learn whether Windows had reset the driver.
  - The self-test report gains a Machine section: the OS build; the CPU's clock and the
    instructions the bignum code uses, and how fast it builds a reference orbit; memory and the
    power plan; every graphics adapter with its IDs, driver package and date, memory, limits and
    features; Windows' GPU timeout and scheduling settings; and the display-driver resets, GPU reset
    reports and unclean restarts in the event log over the last 30 days. It also gives the GPU's
    speed in each arithmetic mode (direct, df32, floatexp) by the wall and by the GPU's own clock,
    with the calibration table's values beside them and the entry the measurement would make, and
    the ten slowest checks.
  - The guard for slow cards prices each mode by its own measurement instead of a ratio estimated on
    the RTX 3080.
  - The issue report's System section carries the same profile, and the log's first lines the OS,
    CPU, memory and GPU timeout settings.
  - Help ▸ Diagnostics ▸ Save diagnostics bundle… writes one zip: the profile, the last self-test and
    GPU test, the log and the one before it, the frame record, and the newest crash reports with
    their views. The home folder reads `~` and the computer's name `<computer>` in every text file,
    and it stays under GitHub's 25 MB attachment limit.
  On the RTX 3080 the per-mode speeds agree with the card's calibration (direct 5.10e-9 ms per step,
  calibrated 5.35e-9; df32 3.06e-8, calibrated 2.76e-8), floatexp costs 16.9 times direct where the
  guard had assumed 15, and the GPU's own clock is within 3% of the wall.
- **The self-test runs in full again on the RX 6800 XT (0.3.0-beta.24).** beta.23's guard for
  slow graphics cards switched on there: its probe read the card at 3.6e-8 ms per step, steady over
  four runs, 1.9 times the speed the suite is sized for and 3.75 times the card's own calibrated
  cost. Its prices are deliberately pessimistic, so it refused 177 passes (priced at 0.5 to 105 s)
  that beta.22 had run on that card without a reset, and since the card has its own calibration
  entry the skips counted as failures: 451 of 548 checks, where beta.22 passed 545 of 546 (the
  PLUTO battery on the published beta.23). A card with its own calibration entry is now never
  throttled, since it has run the whole suite in a release battery; the guard stays for cards
  nobody has measured, like the GT 710. Nothing but the self-test was affected.
- **An app left alone no longer logs hangs or resets its frame budget (0.3.0-beta.23).** With
  nothing to draw, the app waits for input and draws no frames, and the watchdog, which hears
  from every frame, logged "possible hang" every 30 s for as long as it waited: 50 episodes in
  the maintainer's logs from 10-25 to 11-01, up to 1,491 s. The first frame after the wait then
  counted the whole wait as one slow frame, tripped `⚠FRAME BUDGET IS BLIND`, and reset the frame
  budget to its starting value. Both now ask whether the frame before had asked for another: if it
  had not, the time since was the app waiting, not work. The watchdog still reports a frame that
  stops, and a due frame that does not come (now saying so: "between frames, the next one due");
  `--recordtest`, which stops the UI thread for 13 s on purpose, still sees both the watchdog and
  the budget alarm fire. A slow-frame log line after such a wait says "after an idle wait", and the
  frame record's `repaint_requested` now means both frames asked. Also: the second graphics card's
  "ready" was read only at the next frame, so in a launch left alone it waited for the next input
  (55 s in one test); it now wakes the window. On an RTX 3080, a 45-second idle launch logged 2 "possible hang" lines and 2 budget resets
  before, none after.
- **A failed Misiurewicz refinement is tested, and a raised dive limit is told apart from it
  (0.3.0-beta.23).** The staged solve's failure handling had never run. A new instrument,
  `FRACTADYNE_MISI_FAIL_STAGE=N`, fails stage N on purpose: with stage 2 failing, the user's dive
  from 2^1198.7 went on to the depth stage 1 had solved, 2^1214.7, and stopped there with "could not
  be refined past". Unit tests cover the stages' order and seeding, a first-stage failure, a
  canceled solve, and when the dive holds or stops. One case was wrong: raising the dive limit
  after every stage had landed stopped the dive at the old limit with the "could not be refined"
  message. It now says the point was solved before the limit was raised, and to start the dive
  again to go deeper.
- **The live render panel's help cards no longer flicker (0.3.0-beta.23).** Resting the pointer
  on the TILES instrument made its help card flash on and off. The card is about 450 points tall,
  and its place was chosen as if every card were 260: where it did not fit, it was moved back onto
  the screen over the pointer, which took the pointer from the panel, so the card closed, then
  opened again a quarter-second later. A card now goes where its measured height fits: below the
  instrument, above it, beside it, or clear of the pointer. In a window too small for any of those
  it can still cover the pointer, but it stays open while the pointer is on it. The TIMERS card
  (the T0 to T2 lamps by the scope's title) could never open, as the scope's card took the pointer
  there; the smallest region under the pointer now wins. Tested through egui's own input with the
  pointer resting on every card, at both panel sizes, in two corners at 1280 × 720 and, for TILES,
  in all four corners of six window sizes: before, TILES opened 7 times in 2 s at 1280 × 720 with
  the panel at the bottom left; now each card opens once and stays.
- **A Misiurewicz dive starts in seconds, and shows its progress (0.3.0-beta.23).** The autopilot
  solved its Misiurewicz point straight to the dive's limit before moving: at a 1e5000× limit that is
  Newton's method at ~16,700 bits over the point's whole orbit, 262,196 iterations in the user's case,
  and the dive sat still for minutes with only a seconds counter. It now solves in stages: first 256
  octaves past the view, so the dive can start, then doubling the depth while it dives, each stage
  starting from the last. The notice shows what it is doing: how much of the orbit the finder has
  walked, then the Newton step and how far through it, then the depth the point is exact to and the
  stage being refined. If the dive catches up with the refinement it waits, saying so; if a stage
  fails, the dive stops at the depth it has. Stopping the autopilot stops the solve, which before
  carried on in the background. Replaying the user's dive (RTX 3080, accelerated build, from
  2^1198.7 to a 1e5000× limit): found in 8 s, diving at 24 s, refined to 1e876× and 1e1752× by 48
  and 92 s (the two deeper stages were still running when the 4-minute test ended), while the dive
  reached 1e600× in 3 minutes; the session that asked was still solving after 257 s, not yet
  diving. `--set MISI_FIRST_STAGE_OCT` sets the first stage (default 256).
- **The autopilot's stepped dive no longer freezes (0.3.0-beta.23).** Past about 1e271× the
  autopilot zooms in steps of 4×, each taken once a picture within an octave of its depth is on
  screen. With the second-GPU worker on, a worker picture two octaves back counted as better than
  the quick refresh at the new depth, so the refresh was stopped every frame; the worker renders
  only while the view moves, and between steps it does not, so the picture the dive waited for
  never came: the screen froze with "refining 0.0%" (seen at 1.95e311×). Now a worker picture stops
  the refresh only when it is close enough for the dive to step on. Replaying that dive from 2^1010
  on an RTX 3080 (accelerated build, worker on): before, 2 of 3 runs froze at 2^1032 to 2^1034;
  after, 10 of 10 reached the test's 1e319× limit in about 16 s. A stepped dive that waits more
  than 10 s for its picture is now logged. In 2 of those 10 runs a hold at 2^1034 was followed by
  about 0.3 s of a mostly dark frame: a refresh at a depth the reference did not yet reach, its
  pixels cut off short of their escape. The autopilot now keeps its last valid frame instead: a
  refresh (or a second-GPU frame) rendered against a cut-off reference in which more than a tenth
  of the pixels did not escape is treated as blank, since such a pixel may be the cut-off rather
  than the set, and three blank refreshes make the dive hold for the reference. (Half, the first
  threshold tried, let a half-black frame through on a Misiurewicz dive at 2^1512.) Over 23 more
  replays, no such frame reached the screen; where the case came up, the last picture stayed on
  screen and the dive resumed after a 0.1 s hold. A mostly interior view whose reference reaches it
  (a minibrot) still shows.
- **The self-test no longer resets a slow graphics card (0.3.0-beta.23).** On a GeForce GT 710,
  Help ▸ Diagnostics ▸ self-test lost the GPU in its third check, and Windows reset the driver,
  taking the desktop and the open Fractadyne window with it. Some checks compare against a render
  done in one GPU pass on purpose, sized on cards like the RTX 3080; that one, 220×220 px at
  50,000 iterations, ran past Windows' 2-second limit there, and heavier ones follow. The
  self-test now times the card first, with an all-interior pass that starts at 2 iterations. On a
  card slower than the one the suite is sized for, every pass is priced before it is sent (its
  pixels × iterations × the card's cost per step), and a pass priced over 500 ms is not sent: its
  check is listed as SKIPPED. Groups where that happened are listed as incomplete, because some
  checks only report when their render succeeds, and the summary line counts both. A price is an
  upper bound, so a skipped check might have fitted, never the reverse; the dearest pass on the
  RTX 3080 is priced at 13 s for a check that takes 0.1 s, which is why fast cards price passes
  without refusing them. On the RTX 3080 nothing changes: 547/547 checks, 31/31 goldens. At the
  GT 710's speed (simulated with `FRACTADYNE_SELFTEST_SLOW_GPU`), 137 checks run and pass, 214
  checks and the 31 goldens are skipped, 24 groups are incomplete, and nothing fails; the first
  two checks still run, which matches what the GT 710 managed. On a card with its own calibration
  entry any refused pass fails the run, so a release run cannot shrink unnoticed. A crash during
  the self-test now reports the size and iteration count the check sent, not the session's export
  settings.
- **The autopilot no longer gives up beside a deep minibrot (0.3.0-beta.23).** Near a minibrot
  the reference orbit can end a few dozen steps before the view's pixels escape, and a moving
  view's reference is not extended until the view stops. The autopilot never stops, so every
  frame and its look ahead were cut off just short of the escapes: the view read as interior and
  the dive ended with "no detail ahead", twice on one dive at 2^585 and 2^594. Partly cut off,
  the look ahead also steered toward a straight edge that the cut-off drew across a smooth field.
  When the view reads empty, or its interior meets the iteration limit, while the reference is
  short of what the view asks for, the autopilot now holds still until the reference has grown,
  then dives on. Replaying that dive on an RTX 3080 (standard build), the old autopilot stopped
  after 10 s at 1e182×; the new one reached the test's 1e215× limit in 108 s, holding 14 or 15
  times for 1 to 4 s each. A hold that lasts a minute still ends the dive as a dead end. While it
  holds, the view still counts as moving and its reference is allowed to grow: the first version
  let the view settle, which showed black for 0.1 to 0.2 s after each hold (the settled render,
  cut off like the frames before it, was mostly interior, and the resume showed it half done).
  Recorded on the RTX 3080 at 2^735 to 2^743, every hold on that version was followed by black
  (4 of 4) and none on this one (0 of 8, standard and accelerated builds), whose holds are also
  shorter (0.1 s against 0.2 s on the accelerated build).
- **Click-to-zoom keeps a picture on screen while the new view computes (0.3.0-beta.22).** After a
  click, the old picture is shown magnified around the clicked point until the new view is ready.
  A click more than a few percent of the width away from the center used to place that magnified
  picture off the screen, so the view went to one flat color for as long as the new view took:
  1.9 s after a 100× click at 2^40 on an RTX 3080. When the new picture is ready it now appears
  at once in its own colors; it used to start as an almost uniform pale wash in the old view's
  colors and fade in over half a second.
- **"Snap to nearest center" works in the single view (0.3.0-beta.22).** The option only ever
  acted in the dual view's panels: a click in the single view jumped and never snapped. It now
  settles the center onto the nearest minibrot after a click in either, and the picture held while
  the snapped view computes keeps its colors instead of turning to speckle.
- **Deep views between 10,000× and 1e28× finish two to three times faster (0.3.0-beta.22).** In
  that range the live view iterated every step; it now skips runs of steps with the same
  approximation (BLA) the views past 1e28× use, and finishes a still view in passes bounded by
  the work each pixel does, not by a count of iterations, which the skipping makes unpredictable.
  On a dive with 165,000 iterations, the still view at 2^70 (about 1e21×) finishes in about 2 s
  instead of 6.4 to 7.6 s on an RTX 3070, and in about 3 s instead of 11 s on an RX 6800 XT; past
  1e28×, the 2^704 test view finishes in 2.1 s instead of 4.0 s on the RTX 3070. No pass came near
  the time at which Windows resets a graphics card. At pixels where the two pictures differ, a
  check against the exact answer found the new one right wherever the old one was. Julia views,
  custom formulas, colorings that collect orbit statistics, views with BLA turned off, and
  exported images keep the previous arithmetic. `--band-audit` compares the two at any view in
  that range.
- **Lighting no longer drops out at pixels right on the edge of the set (0.3.0-beta.22).** At
  shallow depth (below about 10,000×, and in a zoom video's first strips) each pixel's lighting
  direction is worked out in single precision from the final z and its derivative. Within a hair
  of the set the derivative grows so large that their product overflowed, and the pixel came out
  unlit, with no direction, although its derivative was fine: on every graphics card, at different
  pixels on each. The zoom video's self-test caught one such pixel on the Radeon RX 6800 XT. The
  lighting direction is now worked out from scaled values there, and `--gputest` has a row for it,
  which the old code failed on all three graphics APIs of an RTX 3080 (293 of 512 cases).
- **A deep view finishes sooner after a zoom (0.3.0-beta.22).** When a zoom stops, the view is
  finished in passes on the graphics card, each sized by what the earlier passes at that depth
  cost. Until the first pixels escaped, every pass was cut back to the smallest size by a
  bookkeeping error: the price of each pass was put against the pixel count left over from a
  pass made while zooming, at a fraction of the window's resolution. On a dive at 2^70 (about
  1e21×) with 165,000 iterations, the view took 8 to 10 s to finish in some 250 small passes; it
  now takes 4 s in about 27.
- **Render farm: a deep reference is no longer canceled as a stall (0.3.0-beta.22).** A farm
  cancels and hands out again a run that finishes no frame for 5 minutes (or 8 times the job's
  typical frame time, when longer), and before the first frame only the 5 minutes applies. At
  extreme depth the reference orbit takes longer than that to build: on a 1000-octave dive to
  9.98e60205× every machine's 7 to 8 minute build was canceled at 5 minutes and started again from
  nothing. A farm render now says while its reference build is advancing, and that counts as
  progress; a build that stops advancing is still canceled 5 minutes after its last step. On that
  dive, rendered deepest first on three graphics cards in two machines, no run is canceled now
  (before, all three were), and the job takes the same 11.5 minutes: the reference the controller
  builds and shares set its pace both times. Also
  fixed: when another machine's reference arrived while memory was short, a render kept building
  its own for the rest of the run instead of taking it once there was room. Every machine of a farm
  needs this version (farm protocol 8).
- **Tours can render deepest first (0.3.0-beta.22).** Render tour has a third order, "Deepest first"
  (`--order deepest`): the deepest frames render first and the tour works back up, so the slowest
  frames, and the ones most likely to go wrong, are done first. Each frame reuses the reference
  orbit of a deeper frame already rendered, so in a tour of several dives every dive builds one
  reference, not only the dive to the deepest keyframe. On several graphics cards (`--gpus`) or a
  render farm (Render on farm's "Deepest frames first", `--farm-render … --order deepest`) the
  deepest frames are handed out first, each machine still rendering its frames in order: on two
  sessions of one RTX 3080 a 165-frame dive took 26 s instead of 46 s. A dissolve needs sequential
  order and becomes a cut in this one, as in progressive order. Also fixed: a tour's frames repeated
  the series approximation's walk when they came after a deeper frame of the same precision, which
  is every frame of a dive rendered from the deep end (about 7 s a frame at 1e4000×) and the first
  frame of one rendered in order. A five-frame dive to 1e4000× now renders in 16.5 s in order (it
  took 24.6 s) and 17.7 s deepest first, the pictures unchanged.
- **Zoom videos at higher resolutions (0.3.0-beta.22).** To make a frame, a zoom video holds every
  strip the frame shows on the graphics card at once, and that limited its size: on a 10 GB RTX
  3080, 4K at 2× anti-aliasing needed about 20 GB, and 5K at 2× was refused because a strip was
  wider than the card's largest texture. A strip that wide is now held in pieces, and the card keeps
  only what the coloring reads of each strip: the iteration count alone for smooth coloring, a
  quarter of before, or the count and distance estimate for distance coloring or glow, half.
  Relief lighting reads everything and needs as much as before. 4K at 2× with smooth coloring now
  needs about 5.5 GB; the frames are the same as before, bit for bit. The memory estimate in the
  Render zoom video window now includes the frame itself, and its hover says what the strips keep
  for the coloring chosen. The window also says what a zoom video is and how it differs from
  Render tour: one line under the view, and a section that opens with how it works, what it can
  and cannot make, and when to use Render tour instead. The Render tour window says the same from
  its side, and so do both Tools menu entries' hovers.
- **Tour renders build the deepest frame's reference once and reuse it (0.3.0-beta.22).** Every
  frame of a rendered tour used to build its own reference orbit, the bignum work that dominates a
  deep frame. Now the tour's deepest frame's reference is built first and every frame it can serve
  reuses it (the same fractal and Julia setting, its point still in the frame's view at enough
  precision), extended where a frame wants more iterations. The frames keep their order, so
  dissolves, the progressive order and resume are unchanged. Measured on an RTX 3080: a five-frame
  dive at 1e4000× 1m44s → 22.9 s, every frame pixel-identical; the grand tour at 320×180 4m37s →
  1m37s. A reused reference draws a few pixels of fine detail differently from one built for the
  frame (on those two tours about 1% of all pixels, scattered single points); `--no-reference-reuse`
  builds every frame's own, as before.
- **Zoom videos on several machines (0.3.0-beta.22).** The Render zoom video window has "Render on
  farm…", which opens Tools ▸ Render on farm… with the video as its job: the strips, which are
  most of a deep dive's time, are handed out to the machines that join from File ▸ Render
  client…, as a tour's frames are, and this machine assembles the video once every strip is in.
  With two or more graphics cards it also offers "Use all graphics cards". On the command line:
  `--render-zoom-video F … --farm` (with the farm's own options, `--local`, `--share-root`, …)
  and `--render-zoom-video F … --gpus all`. The dive is planned once and every machine checks its
  own plan against it; every strip a machine returns is checked whole before it is kept (its
  SHA-256, every channel, its own strip number and iteration cap), and a machine that sends bad
  ones is removed. A stopped job resumes from its folder. The deepest strips, the slowest, are
  handed out first, so the cheap shallow ones fill the end. On one graphics card the strips a farm
  renders are identical in every channel to the strips one machine renders: every run now uses the
  dive's one reference, built for its deepest strip, whichever strips it renders
  (`--expmap-strips` used to build its own for the deepest strip of the range). Measured with a
  second machine and its two graphics cards: a dive to 2^60 at 720p, 71 strips in 104 s on three
  cards; the strips from the NVIDIA cards had this machine's iteration counts on every point, and
  in the video the AMD card's strips differed in scattered single pixels of fine detail. Also fixed for
  every farm job: a client sending a large file could not send its heartbeat until the file was
  done, and a controller that heard nothing for 10 seconds dropped it.
- **Zoom videos: deep dives several times faster, and the graphics card checked before Render
  (0.3.0-beta.22).** Strips between 1e4× and 1e28× render on the floatexp path, whose tiles keep
  the graphics card busy, and BLA now skips iterations there too: the dialog's new BLA acceleration
  box, on by default (`--bla` / `--no-bla` on the command line). In a 1080p dive at 2×
  anti-aliasing and about 160,000 iterations, a strip at 2^45 to 2^70 takes 17 to 27 s with BLA
  instead of 110 to 209 s. BLA changes the picture slightly: near a minibrot at 2^34, 5% of points
  came out up to 10 iterations off, and that strip was slower with it (66 s against 27 s). With the
  box off, strips take 26 to 45 s and 99.998% of their points match the old renders. The dialog refuses a size or anti-aliasing the card cannot hold (strips needing more
  memory than it has) and warns when it is close; a render
  that still runs out of graphics memory stops with that message instead of crashing. The time left
  counts the strips still to render, which set a deep dive's pace: it used to divide the frames left
  by the average rate, and said 1h14m for a render with hours to go. Each strip's GPU time, BLA
  skips and iterations a step are in the log.
- **Tools ▸ Render zoom video… (0.3.0-beta.22).** A dive from the whole set into the current view
  as a video, from the app: choose the file, size, frame rate, zoom speed, where the dive starts,
  rotation, anti-aliasing, whether the palette follows the depth, and whether to keep the strips to
  recolor later. Before it starts, the dialog shows the frames, the length, the strips and the
  graphics memory and disk they take; while it runs, a progress bar. The video is colored as the
  view is (the session is saved first), and it renders in a separate process, so a lost graphics
  device ends the render, not the session. A dive to 4.7e99× at 1080p and 60 frames a second, 331 s
  of video, took 12 minutes on an RTX 3080, about five times faster than rendering its frames one by
  one as a tour.
- **Zoom videos made in the app (0.3.0-beta.22).** `--assemble DIR --out dive.mp4` turns the
  strips `--render-expmap DIR` rendered into a video of the whole dive at a constant zoom speed
  (`--assemble-speed`, octaves a second; `--assemble-fps`), colored with the current coloring and
  encoded by ffmpeg as the frames are made, with no folder of images in between. `--assemble-at L`
  writes single frames instead. `--render-zoom-video dive.mp4` does it all in one run from the view
  (`--center`, `--zoom`, `--size`): each strip is rendered just before the first frame that shows
  it, so the dive needs no strips on disk (`--keep-strips DIR` keeps them, to recolor later with
  `--assemble`); a 640x360 dive to 2^20 took 7.5 s, strips included. `--assemble-crf` sets the
  video's quality (0 is lossless). `--assemble-tour T.toml` follows a tour's timeline (its zooms,
  holds and easing) instead of a constant speed, as long as the tour stays on the dive's center, and
  `--assemble-rotate R` turns the picture R turns an octave as it dives. Measured on a dive to
  4.7e99× at 320x180 and 30 frames a second: 62 s from nothing to the finished video, against 15
  minutes for rendering its frames one by one as a tour. Each frame is assembled on the GPU from the nearest strip texel of
  every sample and colored by the same color pass as an exported image; a 640x360 dive assembles
  at about 200 frames a second. Checked: every sample reads the texel the geometry says, and an
  assembled frame agrees with an ordinary render of the same view at least as well as that render
  moved by a third of a pixel does. Smooth, distance, relief and glow colorings (not stripe, TIA,
  trap or decomposition, whose per-orbit statistics a strip does not keep). With `--normalize`, or
  the session's Normalize deep colors, the palette follows the escape range as the live view's
  does (its top where 98% of the picture has escaped, log for a wide range), measured once an
  octave from the strips and blended between, so it moves smoothly through the dive.
- **Zoom videos: strips in zoomasm's format (0.3.0-beta.22).** `--render-expmap DIR
  --expmap-format zoomasm` writes the strips in Kalles Fraktaler's EXR layout (`N`, `NF`, `T`,
  `DEX`, `DEY`, one octave a strip), the input zoomasm assembles into a video with its own
  coloring presets: open DIR as zoomasm's input with Reverse and Flip unticked. Every convention
  was measured from KF 2.15.5's own files, not taken from its source, and strips rendered by both
  programs at the same places agree texel for texel: count, fraction, phase and distance estimate
  to about one part in a million on the median texel. The strips use KF's "imaginary axis up"
  layout, so the video shows the dive the way Fractadyne does; KF's default layout would show it
  upside down. Checked in zoomasm 3.4 itself: along a 20-octave dive its frames match Fractadyne's
  own renders at the same depths, and they match the frames it makes from KF's strips. No RGB
  channels yet, so zoomasm's rgb-passthrough preset has nothing to show.
- **Zoom videos, the first step: exponential-map strips (0.3.0-beta.22).** `--render-expmap DIR`
  renders a straight dive into the view as strips, each covering one octave of depth around the
  center, from which a zoom video's frames can be assembled. Each part of the plane is computed
  once instead of once for every frame it appears in: at 60 frames a second and an octave a second,
  about 23 times less work. The strips hold raw data (escape count, its fraction, the final angle,
  distance estimate and normals) in OpenEXR files, with a manifest; turning them into a video, with
  zoomasm and in the app itself, comes next. The iteration count rises with depth by default
  (`--expmap-cap fixed` gives every strip the deepest one's), the whole dive shares one reference,
  and a rerun into the same folder renders only the strips that are missing. Mandelbrot and
  Multibrot 3–8 for now. Ordinary renders are unaffected (measured on two cards). See
  `design/zoom-video.md`.
- **The window no longer freezes while the log file is busy (0.3.0-beta.22).** Every log line was
  written by the thread that logged it, most often the one that draws the window, and when the
  disk or another program (an antivirus scanner, an indexer) held the log file, the window waited
  for it. On a test machine one line took 12 s to write and the window froze for all of it. The
  frozen frame also looked to the graphics-card safety checks like a pass running far too long, so
  they cut the card's work for no reason. The log now has its own thread, and the app never waits for
  the disk to log a line. Reproduced by holding the log file for 6 s: the window froze for 6.0 s
  before, and not at all after.
- **Home from extreme depth shows pictures on the way out (0.3.0-beta.22).** From deeper than
  about 1e19×, the glide Home passed through depths far faster than any of them could render, and
  most of it showed solid panels of a single color: from 1.5e4850×, nine seconds of them on an
  RTX 3080. Home now makes stops on the way out, each at about half the previous depth's exponent
  (from 1e4000×: about 1e2000×, then 1e1000×, and so on), down to about 4,000×. At each stop it
  waits for that depth's picture, rendered at a quarter of the resolution and with only the
  iterations the depth needs, and shows it for half a second; a stop with no picture after 3
  seconds gives way. The last stretch is the usual glide. On an RTX 3070, Home from 1e4000× took
  14 s with a picture at each of its ten stops, and from 4e500× took 12 s over seven. Home from
  shallower than 1e19× is unchanged.
- **The view no longer goes black for a frame when the center coordinates lengthen
  (0.3.0-beta.22).** The center readout in the status bar grew wider with depth, and when it no
  longer fitted, the bar re-wrapped and the view changed size by a few pixels. A view that changes
  size starts its picture again, so it showed nothing for a frame; seen at about 1.7e7× on the way
  Home. The readout now keeps one width at every depth.
- **Gliding Home from extreme depth no longer risks losing the graphics card (0.3.0-beta.22).**
  The series approximation, which lets every pixel skip most of its iterations, holds only within
  the area it was worked out for. A fast zoom out kept using it on views far wider than that: the
  picture was wrong, the work looked almost free, and the app handed the graphics card ever larger
  pieces of it, until one ran for over a second and an RTX 3080 was lost on the way Home from
  1e500×. A view now stops using the series once it is more than twice as wide as the area it was
  worked out for, and the app measures the work afresh. On an RTX 3070 and an RX 6800 XT, the same
  glide's longest piece of work took 4 ms and 33 ms.
- **Home works from beyond 1e308× (0.3.0-beta.22).** Clicking Home that deep set the view's scale
  to an invalid number: the view jumped back where it was, again and again for nine seconds, and
  then snapped to Home. It now glides out from any depth.
- **The view no longer goes blank for a frame when auto-iterations raise the count
  (0.3.0-beta.22).** At shallow depths (below about 10,000×), on a still view that needed more
  iterations than one frame can afford, the raised count's new pass was shown from its start, when
  no pixel has finished, so the view showed nothing for a frame before the picture returned. The
  previous picture now stays on screen until the new pass finishes, as it already did at deeper
  views. Seen in a recording right after a 100× click from Home, and reproduced with the same click.
- **Auto-iterations no longer take their count from a view you have left (0.3.0-beta.22).** The
  count is raised to the length of the view's reference orbit, and after an instant jump from a
  deep view to a shallow one the orbit used could be the deep view's: Home reached that way from
  1e500× ran at 116,901 iterations instead of 2,000, and the next click carried the excess along.
  Only the current view's own reference counts now.
- **A long, deep export is no longer logged as a hang (0.3.0-beta.22).** An export's progress
  moves in thousandths of the image, and near the set's interior a deep export can spend a minute
  on one thousandth while its graphics card finishes several pieces of work a second. The watchdog
  counted only the progress, so it wrote "possible hang" to the log over renders that were fine:
  170 times in a 4.4e21× export at 5120×4035 that finished in 1 h 53 min on an RTX 3070. Each
  piece of finished GPU work now counts as activity; one that never finishes still stops the
  count, so a real hang is still reported.
- **Twenty-six new palettes (0.3.0-beta.22).** Four Seasons, Royalty, Rave, Emerald Isle,
  Seventies, Eighties, Mondrian, Dragon Scales, Machine Age, Bronze Age, Unity, Spice, Veggies,
  Mosaic, Coral Reef, Aurora, Desert, Candy, Blueprint, Sepia, Thermal, Stained Glass, Noir, Cherry
  Blossom, Black Opal and Lavender Fields join Ember, Ice, Nebula and Grayscale. Mondrian, Mosaic
  and Stained Glass are hard-edged bands (black lines between fields of color, tiles in grout,
  jewel tones in lead); the rest are smooth rings. The right panel's palette list now shows each
  palette's swatch beside its name, as Color ▸ Palette does, and both lists scroll. Saved views
  keep their palettes: the new ones come after the old four.
- **"Normalize deep colors" no longer strobes, goes dark or jumps while you zoom
  (0.3.0-beta.22).** The palette's range used to end at the slowest-escaping pixel, which beside a
  small copy of the set is the iteration limit itself, so a few pixels decided the colors of the
  whole picture: on a zoom to 2^127 the picture sank into the palette's first eighth (black to dark
  red) and swept through the palette several times a second whenever the limit rose. The range now
  ends where 98% of the picture has escaped (the pixels above it keep cycling through the palette),
  for frames from the second graphics card too. Colors drift at most 1.5 palette cycles a second;
  a bigger change dissolves instead of sweeping; and while you zoom, each color stays with its
  feature, as with a fixed palette, settling within a second of stopping to the view's own
  colors. On that zoom, from 10 palette cycles in the fastest second to 2, with no frame jumping.
- **The Tiles window shows more of what a pass does (0.3.0-beta.22).** On the live-render panel, a
  bar under the picture's plane shows the range of iterations the pass covers on a log scale: a
  walk's band lit, with what it has already finished below it. A whole frame is drawn as a checker
  whose squares grow as it renders below the screen's resolution, with the fraction (1/4, 1/2) in
  the corner. While supersampling, a magnified pixel shows where each sample landed, the newest
  brightest, and a ring where the next one will land. The window's help card says so in every
  language.
- **The GPU scope's legend lights as its passes run (0.3.0-beta.22).** On the live-render panel,
  each name over the scope (MOVING, PIN, WORKER, SETTLE, SSAA) now glows when a pass of its kind
  runs and fades as the lamps do, and rests dimmed otherwise, so what the card is doing reads at a
  glance before its column lands.
- **Fractadyne in fifteen languages (0.3.0-beta.21).** All of the interface's text (menus, panels,
  dialogs, Help, the status bar, the live-render panel, the formula and render-farm windows) is now
  in one file per language (design/multilingual.md), and the packages carry Spanish, French,
  German, Italian, Portuguese (Brazil), Polish, Turkish, Indonesian, Ukrainian, Russian, Japanese,
  Korean and Chinese (Simplified and Traditional) beside English (Khmer follows an upgrade of the
  interface library, which must learn to shape Khmer text). The fourteen are DRAFTS, machine-translated
  and marked "(draft)" in the language menu until a native speaker has reviewed each:
  corrections are welcome as pull requests, and `i18n/README.md` says how (`--check-language FILE`
  checks a file as the program loads it). Japanese, Chinese and Korean use the system's own font
  for the language (Yu Gothic or Meiryo; Microsoft YaHei; Microsoft JhengHei; Malgun Gothic; Noto
  Sans CJK on Linux), loaded only while that language is in use; their names in the language menu
  come from tiny bundled subsets of Noto Sans JP, SC, TC and KR, so they read correctly in every
  interface language. The menu at the end of the top bar lists every installed language in its own
  name with its English name beside it, and is shown in every mode, so nobody is left in a
  language they cannot read.
  Behind it, the Languages window shows how much of each language is translated and installs a
  language file. The first run follows the system's language when Fractadyne has it, with a choice
  at the top of the welcome window, and a later change of the system's language is asked about
  once. The same menu chooses the decimal mark: the language's own, a point or a comma, for the
  times, sizes and counts the interface shows (coordinates and magnifications always use a point,
  as files and other programs read them). `--language` (or `FRACTADYNE_LANG`) picks a language for
  one run; `en-XA` is a pseudo-language that shows any text still hard-coded in English, and
  `--uitest` run in it fails a screen where text that long is cut off, runs off the screen or is
  drawn over other text. Coordinates, files, the command line, logs and the issue report stay in
  English. The live-render panel redraws its titles, lamp labels and dial numbers whenever the
  interface's fonts change: after a change of language they could come out as other characters,
  and its captions now shrink to fit their windows in every language. For reviewers,
  `scripts/i18n_to_csv.py` puts every language in one spreadsheet table and
  `scripts/i18n_from_csv.py` brings a reviewed table back, checking each file before writing it.
  Also: an icon in the welcome window's key list, and the "eᶻ" in the formula keypad's
  Exponential tooltip (now "e^z"), drew as boxes.
- **The live-render panel has a close button (0.3.0-beta.21).** A small × in its top-right corner,
  where a screw was, closes it; `B` or View ▸ Live render panel opens it again. Until now it could
  be closed only by cycling `B` through its sizes or from the View menu.
- **A second graphics device no longer runs long passes in deep zooms (0.3.0-beta.21).** With a
  second device rendering motion frames (Advanced ▸ Second graphics card), each of its frames is a
  series of passes, each sized from the one before it to take about 8 ms. Deep zooms counted those
  passes in iterations, and the cost of an iteration is far from uniform: where the series of
  shortcuts (the BLA) stops working for some of the pixels still running, it rose 25 to 400 times
  within one pass. A pass sized on the cheap stretch before took 134 to 308 ms in a Home glide from
  2^236 on an RTX 3080 with the second device on the same card, and at the costliest rate measured
  there the per-pass limit allowed about 2 s, near the point where Windows resets the driver.
  Deep frames on the second device now run the export's step-limited passes: each pass stops every
  pixel after a number of calculation steps, a step costs about the same with or without the
  shortcut, and each pass follows the time of the last. In the same glide, the passes after each
  frame's first took 3 ms at the median and 17 ms at most, and its frames are the same pixels as
  before. The log names any second-device pass over 100 ms and what sized it, and a crash report
  says how many steps the second device's last pass allowed. The second device's resolution also
  changes less often: each change made its frame build its working textures again (about 35 ms on
  an RTX 3080), and the resolution changed on nearly every frame. It now moves in steps of about
  9%, only when a frame is more than about 19% off its target time, and a frame's own texture
  building no longer counts against it. In the same test the second device rendered about a quarter
  more pixels.

- **Zooming out of a deep exterior view no longer overruns the graphics card (0.3.0-beta.20).** A
  graphics device was lost a few seconds into a Home glide from 2^248. Deep outside the set, the
  reference orbit can escape before half the iteration count, and a series approximation then skips
  each pixel to within a few iterations of where it escapes. While that skip is in use, a frame
  costs a tiny fraction of its nominal size, so the frame budget measured on such frames climbs to
  its ceiling. The live view decided frame by frame whether to use the skip, from the iteration
  count of that frame, and that count falls as the view zooms out. When it fell below twice the
  orbit, the skip was dropped and every pixel went from about 70 iterations to about 300,000, in one
  pass sized on the old budget. The skip is now decided once for each reference, as the reference
  was built. And a frame whose skip leaves its pixels many times more of the orbit than the last
  frame's (a new reference without one, for example) holds the picture on screen for that frame and
  measures the budget afresh, as a change of arithmetic already did. A skip exactly equal to the
  iteration count is also used, no longer refused into a full recount. A crash report now also says
  what the second graphics device's last pass was doing.
- **Deep zooms no longer shake, and their colors no longer jump (0.3.0-beta.20).** While zooming
  deep, the view shows a mix of fresh frames and held ones, and frames rendered below full resolution
  were drawn a few pixels down and to the right of where they belong: up to 6 pixels for a
  quarter-resolution frame, which reads as the picture's center jittering as such frames come and
  go. They are now drawn in place. With a second graphics device (the worker GPU), each of its
  frames was shown with a color mapping taken from that frame alone, so the palette jumped several
  times a second; the color mapping now glides from one frame to the next. The supersampling
  samples the second device renders are also no longer half a pixel off the window's own. When
  "Normalize deep colors" switches on or off as you zoom, or between its two kinds of mapping, the
  colors now dissolve from one to the other over 0.4 s instead of changing in one frame. And while
  a deep refresh composes behind the picture on screen, or the picture is stretched to follow the
  zoom, it is no longer blurred by a filter meant for a lower-resolution frame.
- **Zooming in snaps to a nearby minibrot (0.3.0-beta.20).** With Navigate ▸ Snap zoom to
  features (on by default), zooming in with the mouse wheel or Space near a minibrot pulls the zoom
  toward it: the minibrot slides under the cursor and the zoom lands on it rather than beside it.
  A minibrot within 1/24 of the view's height of the cursor attracts the zoom, the more strongly the
  nearer it is; right beside the cursor, each doubling of the magnification halves its distance, so
  after a few doublings it sits under the cursor and stays there. Near the real axis the zoom is
  pulled onto the axis instead. The minibrot is found in the background, from the view's own
  reference orbit, a fraction of a second after the cursor or the view moves, at any depth.
  Mandelbrot only, in the single view. (The behavior follows Imagina's.)
- **The mouse wheel zooms faster, and faster still when turned quickly (0.3.0-beta.20).** A notch
  of the wheel zoomed ×1.06, so doubling the magnification took about 11 notches. A notch now
  zooms ×1.11 (about 7 notches to double), and a wheel turned faster than 4 notches a second zooms
  further per notch, up to three times as far at 12 notches a second: a quick spin covers 5
  doublings a second where it covered 1. A slow turn and a single click keep the small step, and
  turning back the other way drops the acceleration at once. The main view, the dual view and the
  minimap all respond the same way.
- **A deep view settles without overrunning the graphics card, and stops sooner (0.3.0-beta.20).**
  After a deep view settles, it renders each pixel again at sub-pixel offsets and averages them
  (supersampling), up to 24 times. At a 2^704 view in a 5120×2054 window each of those renders took
  4–6 s, so the work went on for about two minutes, and some of its passes ran close to the point
  where the graphics driver resets the card: 26 passes past 0.9 s in two minutes, the longest
  1.87 s. A pass was sent on as soon as the next frame came back quickly, which does not mean it
  had finished, so up to four queued behind one another. And the size a pass could take was learned
  over whole octaves of the iteration count, where the work is not uniform: nearly free until the
  pixels begin to escape, then about a hundred times dearer. Now each pass waits for the card to
  finish the one before; where the pixels begin to escape is a boundary the passes are sized on
  their own side of; and a size learned while few pixels were still running is scaled down when
  more are. In repeated runs at that view no pass reached 0.9 s, the longest frame was under 0.5 s,
  and the supersampling takes the same time per sample as before. It also stops after 20 s once it
  holds 4 samples (5 at that view), instead of running on for two minutes.
- **Minibrots inside minibrots iterate faster (0.3.0-beta.20).** Near a minibrot nested in another,
  a pixel takes whole periods of its parent per step. Most of those steps could not use the skip
  table, and each searched it first anyway; they now go straight to the step, reuse the reference
  value they already have, and use the cheaper arithmetic when it is exact. At the benchmark's
  period-15,248 and period-121,984 minibrots a 4K render's graphics time falls 12 to 14%, with
  identical images.
- **Deep exports with high iteration counts finish sooner (0.3.0-beta.20).** A deep export iterates
  in passes, each kept short enough for the graphics driver's watchdog, and every pass was sized from
  the slowest steps any earlier pass had shown. Once only a few pixels are left running, a pass costs
  about the same whatever its size, so the last pixels of each part of the picture took hundreds of
  short passes: a 4K export of a period-951,094 minibrot ran 900 to 1,800. Those last passes now
  size themselves from the one before, the passes while the card is busy are sized as before, and
  the image is the same. That export takes about 200 passes and 8% less graphics time on an
  RTX 3080, 45% less on an RX 6800 XT.
- **Reference orbits build a third faster again below about 1e1000× (0.3.0-beta.20).** Since
  beta.18, a reference orbit at moderate depths took longer to build than in beta.17: at the
  benchmark's 1.2e148× view, 1.57 s instead of 0.94 s (standard build). The extended-range
  arithmetic beside the high-precision walk, which watches for a minibrot's orbit closing and
  tracks the precision each step needs, renormalized almost every number it produced through a
  logarithm and a power of two. It now reads the exponent directly, with the same results bit for
  bit. That reference now takes 1.05 s, and the skip table built from it 130 ms instead of 180.
- **A front panel shows the live renderer at work (0.3.0-beta.20).** Press B, or View ▸ Live render
  panel, for an instrument panel over the view styled after a 1970s lab rack, in hammertone paint
  with legends that read on every part of it. Nixie tubes read the depth, the iteration count, the
  frame time and the clock. A radar dial sweeps through each deep refresh's iteration bands, and
  through a still view's settling and each supersampling sample, a meter shows how far the picture
  on screen lags the view, a plane shows the tiles and the iteration band each frame's pass covers
  (and, on a deep view, how much of the picture is still iterating),
  a scope plots the graphics card's time per frame, and a tuning dial shows the depth with the
  reference builds racing it. A bank of lamps lights for the renderer's events. At full size an
  engine room adds steps per second, the two graphics devices (a second device's supersampling
  samples included), memory, cores and pixels.
  Every light is driven by a real event or reading. Hover over any instrument for what it shows,
  what healthy looks like and what signals trouble. B cycles off, strip, panel and full, and the
  panel can be dragged to any corner.
- **The palette keeps its contrast while zooming with a second graphics device (0.3.0-beta.20).**
  With "Normalize deep colors" on, the palette is spread over the escape counts in the picture,
  and the view learned that range only from its own refreshes. With a second device rendering
  the frames shown while zooming (the worker GPU, also when it is the same card), those refreshes
  rarely finished, so the range stayed where the zoom began: on one dive it read 63 to 552 for
  over a minute while the picture's escapes rose past 1,778, and the image went flat and low in
  contrast until the zoom stopped. Each frame from the second device now carries its own range,
  and the palette follows the dive.
- **Every pass of a deep zoom's refresh is timed (0.3.0-beta.20).** While zooming deep, the live
  view builds each refreshed picture over several passes and sizes each pass from what the ones
  before it cost. Only every other pass was timed: the graphics card's timer was still busy with
  the one before. Each view now keeps three timers, so every pass is priced; the frame budget still
  reads the first, as before. On a fast dive through 1e28× on an RTX 3080 the picture on screen
  was at its oldest 1.0 to 1.4 octaves behind instead of 1.5 to 1.75, and sharper; on an
  RX 6800 XT it is unchanged.
- **A deep zoom passing 1e28× catches up sooner (0.3.0-beta.20).** At about 1e28× the live view
  switches to a slower arithmetic with a wider range. It had measured nothing in that arithmetic yet,
  so it began with very small refreshes and grew them over many frames while the picture on screen
  aged. It now times a few passes of the slower arithmetic shortly before the crossing, on a
  separate thread, and begins at the size that measurement supports. On a fast dive through the
  crossing, the first refresh after it arrives in a median of 17 frames instead of 28.
- **Zoom refreshes size themselves by the work they do (0.3.0-beta.20).** While zooming, each
  refresh grows its passes step by step, at most doubling each time, and it measured "double" in
  iterations. The low-resolution refreshes ran beside full-resolution frames, so a refresh started
  over from a fraction of the work the frame before it did. It now compares work, counted the way
  the graphics card spends it. On a fast dive to 1e100× the picture on screen is about 0.05 octaves
  fresher on average, with about 20 more refreshes completed per dive.
- **Reference updates in a deep zoom take a seventh of the time (0.3.0-beta.20).** A zoom past
  about 1e70× rebuilds its reference orbit every fraction of an octave, and where that orbit
  escapes early each rebuild recalculated the same series approximation, 180 of its 210 ms. The
  calculation is now kept and reused for the same point (with the same result, bit for bit), so a
  rebuild takes about 23 ms. On a dive to 1e100× at the fastest speed, the reference lags the view
  less (at most 1.8 to 2.7 octaves instead of 2.4 to 3.2) and the zoom slows itself on fewer frames.
- **A fast deep zoom no longer stalls on its own reference updates (0.3.0-beta.20).** Past about
  1e70×, a zoom keeps its reference orbit current in two ways: it prepares the depths ahead of it,
  and it rebuilds when the view gets ahead of the reference. A rebuild could finish after a newer
  reference from the first was already in place, and replace it. The view then held its last
  picture, enlarged, for about a quarter of a second, and the zoom slowed itself down. Such a
  rebuild is now discarded. Zooming from 1× to 1e100× on the (49,3) spiral at the fastest speed,
  the zoom slows itself on 7 to 15% of frames instead of about 25% and runs closer to the speed
  you set, with no loss of detail.
- **Deep renders are exact again where the cheaper arithmetic took over (0.3.0-beta.20).** Since
  0.2.41-beta.141 the deepest render mode switches each pixel to faster arithmetic once its
  values are large enough. The switch came too early: a few terms became too small for that
  arithmetic and were rounded to zero, so a scattered handful of pixels at extreme depth came
  out wrong, one of them 20 iterations late, and 10 of the 38 comparison images against
  Fraktaler-3 changed. The switch now waits until nothing can underflow, and decides when to
  restart a pixel's orbit exactly as the slower arithmetic does. Deep renders are pixel-identical
  to the full-precision path again (38 of 38), at the same speed: 4.2e275× at 4K still takes
  0.30 s of GPU time against 0.74 s without the faster arithmetic.
- **Fractadyne tells you when the graphics driver stops keeping its shaders (0.3.0-beta.20).** A
  driver's shader cache normally answers a shader Fractadyne has compiled before in milliseconds.
  Once the cache is full it does not, and every export and launch spends seconds compiling. When
  the same shader compiles slowly a second time on the same graphics card in one session, a
  notice says so, names the shader and the time it took, and says what to clear: on NVIDIA, the cache folder with its size
  and the Control Panel setting that keeps it from filling again; on AMD, Reset Shader Cache.
- **A slow shader compile is no longer logged as a hang (0.3.0-beta.20).** When the graphics
  driver's shader cache misses (after a driver update, or once the cache is full), Fractadyne's
  largest shaders take 5 to 10 seconds each to compile. Two in a row made the watchdog log a
  possible hang, and the self-test's log check failed a run that was compiling. A compile now
  counts as activity (one still running is given a minute), and the self-test says how long
  compiling took. Found on a machine whose NVIDIA shader cache had filled its 1 GB: the self-test
  took 386 s instead of 164 s, with 219 s of it compiling, and now passes either way.
- **A busy session's log is a quarter of the size (0.3.0-beta.20).** While zooming, the app
  builds four to eight small reference orbits a second, and each wrote two lines to the log: 70 to
  86% of a busy session's log, 300 KB to 1.4 MB per 14 minutes. A small build now logs at most
  once per 5 seconds per kind, saying how many it held back. A large one, the kind an
  out-of-memory crash dies inside, always logs. With a second graphics card, the per-sample
  supersampling lines are now behind `FRACTADYNE_TRACE=accum`. Replayed over the sessions that
  measured it, a busy 14 minutes logs 100 to 235 KB; a 2.5-minute zoom from 1x logs 21 KB
  instead of 62 KB.
- **A view that cannot be drawn is put back (0.3.0-beta.20).** Twice in October the view's
  magnification became "not a number" near 2^16,600 and stayed that way until the user moved
  elsewhere. Saving the session refused to keep it, 900 to 1,100 times each, but nothing said
  where it came from. Each frame's view is now checked after every step that can move it. A view
  that cannot be drawn is replaced by the last one that could, a running autopilot or zoom glide
  stops, and the log names the step and what the frame knew, so the next occurrence identifies
  the cause.
- **After a crash, a heavy iteration setting is set aside for one launch (0.3.0-beta.20).** A
  relaunch after a session that lost its graphics device or did not end cleanly already opened at
  Home, but it kept the iteration setting, and a large one (an explicit 10,000,000, or automatic
  iterations from a base that large) is half of what ended the session: at Home every pixel of the
  main cardioid iterates to it. Now, when that setting asks more of a pixel than the default would
  at the depth where the session ended, the new session starts on the default and says so in a
  notice, with the old setting one click away.
- **A second graphics card no longer muddles the live view's timing (0.3.0-beta.20).** With
  Advanced > Second graphics card on, every motion frame the second card rendered also reported
  itself as a pass of the window's own card. It overwrote the window's record of which passes its
  card had run, so the GPU timings the window sizes its frames by were credited to the wrong pass,
  and at times the window gave up on them and priced frames by the wall clock. Found in a field
  session's log (78 such warnings in 7 minutes). The motion test with a second device found 21 of
  309 timings credited to a frame where the card ran nothing; now none in three runs (0 of 258 to
  292), and no switch to wall-clock pricing.
- **Zooming out and back in keeps a deep location (0.3.0-beta.20).** Each zoom step recomputed
  the view's center at the precision the current depth needs, so zooming out rounded away the
  digits a deeper view had needed. Zooming back in about the center then went somewhere else: a
  Space glide from 1× toward the 1e500× spiral on the website's front page ended about 1e-20 away
  from it, in empty space, and the last stretch of the glide was one flat color. The center now
  keeps every digit it has, and a zoom out to 1× and back in returns to exactly the same point.
- **Faster reference orbits at extreme depth (0.3.0-beta.20).** Choosing the reference point no
  longer competes with building it: the first round of the choice used to walk about a hundred
  candidate points at full precision on every core while the reference was being computed, and
  now scores them by perturbation against the center instead. With identical images, that took
  17–33% off the deepest benchmark scenes (the 1e30000× spiral view 54.9 → 45.8 s, the 1.5e30000×
  minibrot 43.5 → 33.8 s, both at 1280x720). And the precision schedule — each step of the
  reference orbit computed at the precision it needs, introduced for the Mandelbrot set in beta.18 —
  now covers Multibrot 3 to 8, Tricorn, Burning Ship, Celtic and Buffalo at every power, and the
  Julia views of all of them: at 1e30000× the Multibrot and Julia reference orbits take less than
  half the time (a Multibrot 3 render 40.5 → 18.1 s, a power-3 Julia view 71.5 → 32.2 s), and at
  1e10000× the fold families' take 45–60% less (a Tricorn 3 render 14.1 → 8.7 s, a Burning Ship
  render 8.1 → 5.4 s), again with identical images. Orbits kept from an earlier version are rebuilt
  once.
- **Benchmark kit: Fraktaler-3 renders at the limits it is given (0.3.0-beta.20).** Fraktaler-3
  3.1 renders a batch PNG through its GUI program, which applies the GUI's Limit Iterations
  preference (on by default), so every Fraktaler-3 render the kit made ran with its perturbation
  and BLA limits clamped to 4096, whatever the scene file said. That is why the period-951,094
  scene came out black. The kit now runs Fraktaler-3 with a profile of its own, Limit Iterations
  off, and writes both limits into each scene: 8192 (`-F3Limit`), or a scene's own value in the
  new `f3_limit` column (32768 at period 951,094, which now renders). Rendered at 4096, 8192 and
  32768, 29 of the 31 scenes draw identical images in the same time, so for them the clamp made no
  difference; one more changes 4 pixels between 4096 and 8192. A relative path given to
  `run-all.ps1` (`-F3Wisdom f3-wisdom-gpu.toml`) is now resolved from where you start it:
  Fraktaler-3 looked for it in the run folder and rendered on its default tuning. On Linux,
  `bench-latest.sh` now gives Fraktaler-3 the same per-run copy of the scene as Windows does,
  1920x1080 at one sample per pixel, where it used to render the scene file's own size with four.
- **Credits for L-systems and the Game of Life (0.3.0-beta.19).** Help ▸ Acknowledgments now
  credits Aristid Lindenmayer, *The Algorithmic Beauty of Plants* (Prusinkiewicz and
  Lindenmayer), Paul Bourke's L-system collection, John Horton Conway, and LifeWiki, whose rule
  notations, pattern format and pattern records the Life view follows.
- **Benchmark kit: readable minibrots in the deeper scenes (0.3.0-beta.19).** `run-all.ps1
  -SceneSet ladder` (and `bench-latest.sh --scene-set ladder`) runs 21 scenes beyond the standard
  ten, to 1e30000× and iteration caps of 28.5 million. Its twelve minibrot scenes now render with
  `--normalize --log-palette`: without it the field around a deep minibrot came out as palette
  noise, because escape counts in the hundreds of thousands put neighboring pixels far apart on
  the palette. It costs Fractadyne 0.1 to 0.4 s a 4K render on an RTX 3080.
- **A still image on several graphics cards (0.3.0-beta.18).** On a machine with more than one
  graphics card, Export image has *Use all graphics cards* (off by default), and `--render … --gpus
  all` (or card numbers from `--list-adapters`) does the same from the command line: the image is
  split by tile across the card drawing the window and the others, each with its own copy of the deep
  reference, and a card that fails hands its tiles to the others. On the deep path the tiles are the
  ones a single card renders, so identical cards give exactly that card's image. Different card
  models draw a few pixels differently, tile by tile; on a test machine with an RX 6800 XT and an
  RTX 3070 no seam between their tiles could be measured, and the two cards rendered the GPU part
  of a 4K export 1.7 to 1.9 times faster than either alone.
- **Render a tour on every graphics card (0.3.0-beta.18).** On a machine with more than one
  graphics card, the Render tour window has *Use all graphics cards*, and `--render-tour TOUR --gpus
  all` does the same from the command line: every card renders its share of the frames at once,
  through a render farm on this computer, into the same folder and under the same names, with the
  same progress, Resume and mp4 as a render on one card. A held shot and a dissolve stay on one card,
  because different card models draw a few pixels slightly differently. The whole tour renders this
  way (no chapter, no progressive order), with the render settings saved in the app; on a machine
  with one card it renders as before.
- **A deep view sharpens sooner after it stops moving (0.3.0-beta.18).** Once a deep view
  settles, the app averages 24 slightly shifted renders of it to remove speckle. That stage was
  paced by the screen's frames rather than by the graphics card, and it started over every time the
  automatic iteration count rose or the color range was measured again. At one user's 2.3e11×
  view it started over 20 times and finished after 122 s; it now starts once, after the iteration
  count has settled, and finishes after 85 s. At two test views the averaging takes a third and a
  fifth of the time it took (9.3e78×: 68 s to 21 s; 6.8e3999×: 24 s to 5 s). The finished picture
  is the same.
- **A second graphics card can help (0.3.0-beta.18).** On a machine with more than one graphics
  card, Advanced ▸ *Second graphics card* has another card render some of those 24 renders, while
  the card drawing the window draws everything as before. Two different card models draw a few
  pixels slightly differently; the renders are averaged, so the picture lands between the two. If
  the second card fails, the view carries on with one. On a test machine with an RX 6800 XT and an
  RTX 3070, the averaging finished 2.9 to 4.7 times sooner with the other card helping. Off by
  default; `--worker-gpu` sets it from the command line.
- **The second graphics card also helps while zooming (0.3.0-beta.18).** With Advanced ▸ *Second
  graphics card* in use, the other card renders whole frames of the moving view, and the window
  shows each one that is sharper or newer than the frame on screen. It renders with the same code
  as the card drawing the window, so identical cards give identical frames. `--set
  WORKER_MOTION=0` keeps the second card to the settled view. On a machine with one card, the
  setting's *Same card* opens a second device on it: no extra speed, but it renders without waiting
  for the screen, and on a test machine it cut how far the picture lagged a deep zoom by about
  six times and settled two deep views 1.5 and 1.75 times sooner, the window as smooth as without
  it. *Same card* is the default; Off turns it off. The second device copies a deep view's
  reference only when it fits a share of the card's memory (a quarter on the same card); a bigger
  one stays on the window's card alone. A failure that resets the card ends the app, so
  if the app ends unexpectedly, or loses its graphics card, while a second device is in use, the
  next start asks whether to turn it off.
- **Fixed: rendering a tour from the app filed a crash report for the app (0.3.0-beta.18).** The
  render process the Render tour window starts shares the app's log folder, and it took the running
  session's "still running" marker for one left behind by a crash: it wrote a crash report for a
  session that was alive, and removed the marker, so a real crash of that session later would have
  gone unnoticed. The same happened with any other Fractadyne process started while the app ran.
  The marker now names its process, and a process started while that one is running leaves it
  alone; a session that really did end without shutting down is reported as before. Such a process
  also wrote into the running app's own log and frame record (the record a hard crash leaves
  behind), overwriting it and rolling the log over under it; it now logs to its own folder,
  `logs/guests/<what it is doing>`.
- **Fixed: the Render tour window closed when the tour player did (0.3.0-beta.18).** Closing the
  player while a tour was rendering closed the window too, and Tools ▸ Render tour… stayed
  unavailable until a tour was played again, so a long render's progress could not be seen. The
  window now keeps the tour it was opened for, and the menu item reopens it while a render runs.
- **Render farm: render one tour on several machines (0.3.0-beta.18).** `--farm-render TOUR --out
  DIR` runs a controller that listens for render clients; `--render-client HOST:PORT` turns any
  machine with this exact build into one ([design](design/remote-rendering.md)). Clients dial in
  over an encrypted, authenticated channel keyed by a farm key you paste into each (Noise, with
  each side's identity pinned after the first proven connection), pass a self-check render, and
  get runs of frames. Every frame that comes back is checked — its SHA-256, that it is a complete
  PNG, its size — before it is kept; a bad one is quarantined and rendered elsewhere, and a machine
  that sends two is removed, with its diagnostics saved and a notice printed. A machine that goes
  quiet or is canceled hands its frames back; a stalled run is reassigned. The job's state lives in
  `DIR/farm/` — done log, events, status, metrics, quarantined frames — so running the same command
  again resumes it. Builds must match exactly (version and commit), the palette ranges of a
  normalized tour are measured once for every machine, and the reference-orbit cap is the smallest
  among them, so the frames match a single-machine render: `--farmtest` runs a farm of four clients
  on one computer, with one sending corrupted frames, one killed mid-run and one taken over by a
  (simulated) user, and its 19 frames are pixel-identical to the same tour rendered alone. From the app, Tools ▸ Render on
  farm… renders the loaded tour this way — the farm key to copy, a table of the machines (what each
  is doing, its speed, its GPU class), the frames' progress, pause, stop and resume — and File ▸
  Render client… joins this machine to a farm, with pause, cancel-frame and disconnect; closing
  either window leaves its work running. Each machine renders a probe frame when it joins, which
  the controller compares with its own: GPUs that draw it differently are shown as different GPU
  classes, because their frames differ slightly too (an RTX 3080 and an RX 6800 XT differ on about
  2 % of a frame's pixels: hidden by the motion of a zoom, but able to show in a held shot). A
  different GPU or driver is always a class of its own, even when its probe frame matches. A
  machine whose GPU, graphics API or driver version differs from the controller's is named with a
  warning, in the controller's window and in the client's. A machine that runs out of work takes
  over the rest of another's, no run starts inside a dissolve (where it would render as a hard
  cut), and a held shot stays on one GPU class. With a shared drive, clients can write their
  frames there instead of sending them, each still checked before it is kept. Deep references are
  built once and shared: renders keep them in a cache, the farm passes them between machines, and
  for tours deeper than 1e300× the deepest keyframe's reference is built first (`--sharing off`
  builds every reference where it is used). A render already building a reference switches to a
  shared one the moment it arrives. A machine with several graphics cards can join once
  per card (*Graphics card* in the Render client window, `--adapters all`), and any render can be
  pointed at one card (`--adapter`, listed by `--list-adapters`). The Render client window finds
  the controllers on its network (*Find*, `--discover`), so their address need not be typed; the
  farm key still is. A client can also take work only
  when nobody is using the machine (*Only when idle*, `--when-idle`, Windows): when someone starts
  using it, the frame in progress stops at once and goes back to the farm.
- **Fixed: deep frames of a normalized tour came out nearly flat (0.3.0-beta.18).** A normalized
  tour measures a palette range at each keyframe's view, and every one of those measurements was
  taken of the home view instead, at the keyframe's iteration budget. A deep frame's escape values
  then sat in a narrow band of a range meant for the whole set, and the palette flattened: in a
  test dive the 1e30× frame had 100 distinct colors, and has 1,932 now. Keyframe holds of the
  shipped `ultra-dive-e200` tour use 1.6 to 2.5 times as many colors. A normalized tour rendered
  before this change will look different, with more contrast, when it is rendered again.
- **Fixed: a tour rendered in parts colored differently from the same tour rendered whole
  (0.3.0-beta.18).** A normalized tour maps its palette through ranges measured at its keyframes,
  and a `--segments` shard or `--segment` chapter that ended between two keyframes measured its
  last range at its own last frame instead of at the next keyframe. Every frame after the previous
  keyframe then took a different mapping: on a 19-frame test tour rendered as three shards, ten
  frames differed from the whole render, up to 57,592 of their 57,600 pixels. The ranges now come
  from the tour's keyframes whatever part of it is rendered, so the parts match the whole render
  pixel for pixel, and a part measures only the keyframes that can affect it.
- **Fixed: every frame of a rendered tour carried the home view in its metadata
  (0.3.0-beta.18).** The view embedded in each frame's PNG was captured once, after the render had
  reset to the home view, so opening any frame in the app went to the home view at 256
  iterations. Each frame now carries its own view.
- **Frames and images are never left half-written (0.3.0-beta.18).** A PNG is written as
  `<name>.part` and renamed into place only once it is complete and flushed to disk, so a render
  killed mid-write leaves only finished frames under frame names, and `--resume` removes the
  leftover. Before, the file was created under its final name, a failed overwrite deleted the
  previous complete frame, and a failure writing the last chunk reported success.
- **Render-farm groundwork (0.3.0-beta.18).** The first phase of rendering one tour on several
  machines ([design](design/remote-rendering.md)). `--frames A..B` renders one run of the tour's
  frames. `--dump-norm-anchors FILE` measures a normalized tour's palette ranges once and
  `--norm-anchors FILE` applies them, so every machine colors the tour identically; a file
  measured for a different script, frame rate, frame count or iteration base is refused.
  `--farm-child` runs with no window, pins the watermark's display scale, and prints a
  `frame-done` line with each written frame's size and SHA-256. `--set ORBIT_LEN_CAP=N` pins the
  reference-orbit length cap, which otherwise depends on the GPU and changes deep pictures: at
  corpus location 15 a 100,000-sample cap changed every pixel.
- **Fixed: exports of the folded families and of Julia views ignored anti-aliasing
  (0.3.0-beta.18).** An export of Burning Ship, Tricorn, Celtic or Buffalo, at any power, or of
  any Julia view, runs glitch correction, and that path rendered one sample a pixel whatever the
  Anti-alias setting or `--ss` asked for, without saying so: a `--ss 2` export of Tricorn 3 was
  byte-identical to `--ss 1`. The correction now runs on the supersampled frame, which is colored
  the way every other export is, and matches the uncorrected supersampled export wherever nothing
  was corrected. A frame too large for the corrected path at that sampling renders uncorrected, and
  the log says so.
- **Fixed: `--shot` captured the wrong view when its location did not load (0.3.0-beta.18).** The
  loader's problems were never printed, so a view that could not be applied (a Life pattern that
  did not read, say) was captured as whatever was on screen and the run reported success. It now
  prints each problem and exits without capturing.
- **Fixed: an imported Kalles Fraktaler location could render black (0.3.0-beta.17).** A `.kfr`
  file's iteration count was capped at 50,000, and an Imagina location's at 1,000,000, so a deep
  location asking for more rendered with too few: at 1.2e148× a location asking 800,000 came out
  almost entirely black. Both now keep the count they ask for, up to the app's limit of
  10,000,000.
- **L-systems (0.3.0-beta.16).** A new family under Fractal ▸ L-systems: curves, space-filling
  curves, islands and plants drawn by a turtle from a rewriting grammar (Lindenmayer systems). The
  order follows the zoom — zoom in by a curve's growth factor and it gains an order — so the detail
  never runs out, and a view costs what its pixels cost whatever the order: the word is never
  built, and the parts of the drawing off the view or under a pixel are stepped over or drawn as
  one segment. 40 systems are built in (Koch, Lévy, the dragons, Sierpinski's curves, Hilbert,
  Moore, Peano, Gosper, islands and tilings, and the plants of *The Algorithmic Beauty of Plants*),
  Fractint .l files open directly (a file with several entries lists them), and a system can be
  edited as text, with errors placed at their line and column. Fractint's turtle commands are
  supported: draw and move, turns, turn-around, swapped turns, brackets, step factors, turns by any
  angle, color indices. Filled shapes: the turtle's path between `{` and `}` is a polygon, filled
  (a `.` adds a vertex without moving), so the snowflake can be drawn as a shape and a plant can
  have leaves. Stochastic systems: a symbol can have alternatives with weights
  (`F (0.33) = F[+F]F`), one chosen at random for each branch, so no two branches are alike; a
  seed decides the plant, and the panel has a New seed button. Zooming in refines the same plant
  rather than drawing another, and stochastic plants zoom without limit like the rest.
  Parametric and context-sensitive systems, as *The Algorithmic Beauty of Plants* writes them:
  modules carry numbers (`A(s) : s > 1 = F(s)[+A(s/2)]`, with `define`d constants), and a
  production can depend on a module's neighbors (`b < a > c = b`, with `ignore` for the symbols
  context skips). These are drawn at a fixed order, by building the word (up to two million
  modules) in double precision; Hogeweg and Hesper's plants, the book's row of trees and its
  branching pattern are built in. The angle
  has a slider, and a play button that sweeps it there and back (the curve morphing as it turns);
  Draw on reveals the curve in the order the turtle draws it — a slider, or play to watch it draw
  itself. The line width, and coloring by position along
  the curve, branch depth, heading or color index, are in the panel; the toolbar raises and
  lowers the order. Zoom has no limit: past what double precision places, the top of the drawing
  is computed in arbitrary precision with exact headings, so the Koch snowflake's corner at 1e100×
  is as sharp, and as quick, as at 1×. A view carries its system and writes format_version 4; the
  session keeps it. File ▸ Export SVG (or SVG… in the panel) writes the view as a vector drawing —
  its lines as paths and its filled shapes as polygons, in its colors — for print or a plotter;
  `--shot … --svg FILE` writes one unattended. File ▸ Export image works for an L-system view: the
  picture on screen at the export's size — its order and line width the screen's, scaled — drawn
  in tiles at any size, supersampled, with the view embedded as for any export; `--shot … --image
  FILE` writes one unattended. Tours show L-systems: a keyframe names the system (`lsystem`, a
  library name or its text), its `order` (or "auto"), its `angle` and how much is `draw`n — the
  angle and the drawing interpolate along a glide, so a tour can draw a curve on, morph it and
  dive into it — and an L-system keyframe's zoom may go below 1× (its coordinates are its own).
  Tools ▸ Tour from current view writes one from an L-system view, starting at its framed home;
  `--render-tour` renders it, and it plays live.
- **Conway's Game of Life and its relatives (0.3.0-beta.16).** A new family under Fractal ▸
  Automata: Life-like cellular automata on an unbounded plane, stepped on the graphics card.
  Rules in B/S notation (Life, HighLife, Seeds and 19 more built in), Generations rules with
  dying states (Brian's Brain, Star Wars), von Neumann rules, Hensel's non-totalistic notation
  (B2-a/S12, tlife) and MAP rules. Play and pause, step one generation or a stride of up to
  65,536, set the speed, fill the view at random. Edit on screen with the Draw tool (the pencil
  on the toolbar, or D): a click flips a cell, a drag paints — over a dead cell it draws, over a
  live one it erases — and a running universe pauses for the stroke and runs on after it; Undo
  (Ctrl+Z while drawing) steps back through edits, fills, clears and rule changes. Zoomed in,
  faint grid lines mark the cells and the cell under the pencil is outlined; the status bar's
  cursor names the cell. While Life is showing, its run, step and reset buttons take the toolbar
  slot Julia and the dual view use for the formulas (Enter runs and pauses, N steps). Patterns open from RLE,
  plaintext (.cells) and Life 1.05/1.06 files or pasted text, 18 classics are built in, and the
  universe saves as RLE. Zoomed out, a pixel shows the fraction of live cells under it, in the
  current palette. A view of a universe (a .fdn, a bookmark) carries it and writes
  format_version 3; the session keeps it whichever family is on screen. Not yet: image export of
  a Life view (refused with a message), Hashlife for very large and very long runs, the
  Sierpinski-type digit automata and 1-D automata (design/automata.md).
- **Fifteen more fractal families (0.3.0-beta.13 and beta.14).** Multibrot 6, 7 and 8, and Burning Ship, Tricorn,
  Celtic and Buffalo at powers 3, 4 and 5, each built in and deep-zooming as its power-2 sibling
  does (perturbation in df32 and extended-range floatexp, distance estimation for the Multibrot
  powers, glitch correction for the folds' exports). Multibrot 6, 7 and 8 also have what Multibrot
  3–5 have: series approximation, frames split into resumable passes, the minibrot finder (M), and
  exports without glitch correction, which at their deep views changed under 0.03% of the pixels
  and corrected none of them. The Fractal menu and the toolbar dropdown list them one
  family to a row ("Burning Ship  3 4 5"). A view of one writes format_version 2, so an older
  Fractadyne says it comes from a newer build instead of showing another family at its
  coordinates. Multibrot 8 escapes at radius 128 rather than 256, and Multibrot 7 and 8 end the
  reference orbit at |Z|² > 1e9 rather than 1e12, where the next step would leave single-precision
  range; a custom formula of degree 7 or more now does the same (its reference's last sample could
  overflow). BLA (bilinear approximation) now covers Multibrot 3–8 as well as Mandelbrot: at the
  interior of a deep Multibrot 6 minibrot (1e30×, 200,000 iterations) a render takes 1.3 s instead
  of 4.5 s; a deep view whose reference escapes early pays for it as Mandelbrot's do (4.4 s instead
  of 2.9 s at the same depth), the trade-off Mandelbrot's policy already makes there. Burning Ship,
  Tricorn, Celtic and Buffalo, at power 2 and at powers 3–5, take BLA too, through a real 2×2 map
  per step that knows where each fold lies. They have no series approximation, so a deep view's
  interior used to iterate every step: inside Burning Ship's main body at 1e30× with 30,000
  iterations, the GPU now takes 4 ms instead of 5.1 s (the render 1.0 s instead of 6.2 s).
  - **Tested:** each family's CPU step is its formula-language program bit for bit (what one types
    as `abs(z)^3 + c` computes Burning Ship 3 exactly); on the GPU, the direct render matches the
    generated module bit for bit up to power 6 and the CPU within 0.4% for powers 7 and 8; the
    perturbation matches the CPU at 1e5× (mean difference under 0.0002 iterations) and at 1e6×,
    floatexp matches df32 at 1e10×, and every family stays finite at 1e35×. For Multibrot 6–8, a
    frame split into passes is the single-pass frame bit for bit in all three modes, down to 1e30×;
    the series coefficients are the formula's own Taylor coefficients; and a render with series
    approximation is as close to the CPU as one without, at views where pixels escape (the
    Multibrot 3–5 check had none). BLA matches the render without it at every smooth pixel of a
    deep chaotic view of each of Multibrot 3–8 (1e30×, thousands of escape counts), and a split
    frame with BLA is the single pass bit for bit. For the folds, each skip lands where the exact
    steps go (to 1e-4 of the offset, all 16 families at deep views), and a deep view with BLA
    differs from one without no more than the same view shifted a thousandth of a pixel does.
    Self-test 463 checks, goldens 31 (five new, one per shape). The
    dispatch ceiling's cost factors for them are measured, with the method beside them in
    `validation/calibration/ceilings.toml`.
- **Fixed: a deep Multibrot 4 or 5 view could render black (0.3.0-beta.13).** Where the series
  approximation skipped to within a step or two of the end of an escaping reference orbit (a view
  with no structure, every pixel escaping together), the first test of each pixel overflowed
  single precision, and every pixel read as inside the set: Multibrot 5 at 1e40× was all black.
  The skip now stops where the next step stays in range.
- **Custom formulas** (0.3.0-beta.10 to beta.12).
  - **What:** Fractal ▸ Custom formula… takes a formula's step in Fractint-style expressions
    (`z = z^3 - p1*z + c`, several statements, parameters p1–p5, the usual functions), with an
    on-screen keypad and a syntax check as you type. Views, sessions and exported images keep the
    formula's text; `--formula` renders one from the command line.
  - **Deep zoom:** every formula deep-zooms, with the same extended-range arithmetic past 1e28× as
    the built-in fractals, except one with a power whose exponent varies with z or c (such as
    `z^c`), which renders directly and is sharp to about 1e4×–1e5×. Custom `z² + c` matches the
    built-in Mandelbrot on the deepest corpus spiral through 1e100×.
  - **Limits:** every step is iterated in full, with no series approximation or BLA, so a deep view
    is slower than a built-in's (at 1e100× with 60,000 iterations, 60 ms of GPU time against
    13 ms). Near its boundary a formula with functions orbits chaotically, and single precision
    follows a long orbit there only loosely. log, sqrt and non-integer powers jump across the
    negative real axis; a pixel whose orbit crosses there when the reference's does not carries
    on at about single precision, so deep views straddling that line show noise along it.
    Numbers in a formula are doubles (about 16 digits), so `0.1*z` and `z/10` are different
    fractals past about 1e15×; Help says which is which.
  - **Editor (0.3.0-beta.13):** in the formula field, parentheses are colored by nesting level,
    the pair at the cursor is highlighted and an unmatched one is red; after two letters a list
    completes the language's names and the formula's own variables (Tab or Enter; Esc closes it).
    `log` is the natural logarithm, as in Fractint; a call written `ln(…)` (or `cot`, `coth`,
    `Re`, `Im`) still does not read, but the syntax check names the function to write instead,
    a button rewrites every such call, and typing `ln` offers `log`.
  - **Textbook mode (0.3.0-beta.13):** a Text | Textbook switch in the formula dialog shows the
    formula typeset as LaTeX sets it, in Latin Modern Math: fractions stacked, exponents raised,
    parentheses that grow with what they hold, statements aligned at their `=`. It edits in
    place: `/` makes a fraction of the term before it, `^` an exponent, `(` parentheses or a
    call; the arrows move through the formula and Tab goes to the next empty box. Names
    complete, and the keypad types into the typeset formula. Every edit is written back to the
    text, and a line nobody edited keeps its spacing and comment. The notation never changes the
    computation: `|z|`, the squared modulus, shows as |z|², and `exp(z)` stays exp(z). A line
    that does not read shows in red, to be edited as text. A LaTeX button copies the formula as
    LaTeX source, and the formula library shows its formulas typeset while Textbook is on.
  - **Collection (0.3.0-beta.13):** 53 formulas come with the app, written for it (no formula
    corpus is bundled): higher powers and folded variants of the Burning Ship and Celtic
    families, blends and hybrids, the Mandelbrot set through another map, transcendental and
    rational formulas, Julia sets, and Fractint classics. They are the dialog's Examples and the
    formula library's new Collection tab. Each opens at a starting view where its picture is,
    and a formula saved while it shows keeps the view it was saved at. A test renders every one
    at its view and checks that a picture is there; the GPU renders were compared with it by eye.
  - **Library (0.3.0-beta.13):** the formula dialog's Save to library keeps a formula and its
    parameters under a name, and Fractal ▸ Formula library… applies, edits, exports and deletes
    them. Import adds a formula file's formulas without replacing any: one already saved is
    skipped, and a new one whose name is taken becomes "name (2)". The library is written
    atomically, and a library file that cannot be read is set aside rather than overwritten.
  - **Fractint's formulas (0.3.0-beta.13):** a formula may use Fractint's sections: an init section
    before a `:`, run once per pixel; a final comparison as its own bailout test (Magnet's
    `|z| <= 100 && |z - 1| > 0.000001` stops at escape or at the fixed point 1);
    `if`/`elseif`/`else`/`endif`; and variables kept from step to step. Comparisons, `&&` and `||`,
    the inverse functions (`asin` to `atanh`), `cosxx`, `floor`, `ceil`, `trunc` and `round`,
    `maxit` and `ismand` read too, and an assignment is a value (`a = b = pixel`). Such a formula
    renders on the direct path, without deep zoom. Formula library ▸ Import reads Fractint `.frm`
    files: each entry that reads becomes a formula, and its row says what the reading changed
    (`fn1`–`fn4` take Fractint's defaults sin, sqr, sinh and cosh; Fractint's variable `c` is
    renamed `c_`, as `c` is the pixel here; a name nothing sets is 0, as in Fractint). The import's
    message counts the entries that do not read and names the commonest reason. Of the 20,758
    distinct formula bodies in the Orgform collection (read locally, not bundled), 88.6% read; most
    of the rest use Fractint's screen and view variables (`whitesq`, `rotskew`, `center`,
    `scrnpix`) or `lastsqr`. The collection gains eight Fractint classics written with sections:
    Magnet I and II, the Lambda parameter plane, Nova, Barnsley M1, Spider, Manowar, and Phoenix
    with its parameter free. The library's list has a filter and draws at most 100 rows at a time.
    On the command line, a value beginning with a minus sign that is not a single number was
    refused as an unknown option: `--center -3/4 0` (the expression form Help gives as an
    example), `--formula-params -0.5,0`, a formula beginning with `-`.
  - **Files (0.3.0-beta.13):** a tour keyframe can carry a formula (`formula`, `formula_params`), and
    Tools ▸ Tour from current view writes them; before, a tour of a custom view was refused. A
    formula with a character past Latin-1 in a comment (such as √) made a PNG export fail and an
    EXR export crash the app; the view text now writes such characters as `\u{221a}`, and the
    image writers can no longer fail or crash on the view text. A custom view's file is marked
    format 2, so a build without custom formulas warns that it comes from a newer Fractadyne
    instead of silently showing another fractal at those coordinates.
  - **Tested:** 85 self-test checks against the CPU and exact arithmetic, and seven new golden
    images. In beta.11 the single-precision `sin z + c` stress check judges only the pixels whose
    orbit is not chaotic (it had failed on the Radeon RX 6800 XT with 7.1% of all pixels differing,
    against a bound fitted to the RTX 3080's 3.0%). Judged that way, it found a real difference on
    the Radeon, fixed in beta.12: a pixel escaping by overflowing single precision (as `sin z`
    does) came out 0.014 of a color band off on 4.4% of the non-chaotic pixels.

- **Live refresh stays out of the way where it cannot help** (0.3.0-beta.8 and beta.9).
  - **The problem:** on the RX 6800 XT at 1280×800 no frame can be drawn in cheaper pieces: every
    piece would be under the size at which that card is fully busy. The live refresh still took
    test frames to measure each view, and zooms there had 6–14 frames over 25 ms instead of
    beta.3's 1–5, with no live frame to show for it.
  - **The change:** a frame too small to split into pieces of at least that size is never
    measured, re-measured or split. A cost it already knows without measuring (from the settled
    frame a zoom starts on) still lets a cheap frame be drawn live. Elsewhere, a view measured far
    too costly for the card is no longer re-measured as the zoom goes deeper.
    `FRACTADYNE_TRACE=live` names the new reasons, `NoSplitRoom` and `BackedOff`.
  - **Also fixed:** during a split refresh the frame budget mistook its own timings for silence
    and fell back to wall-clock timing several times a minute; one RTX 3080 test run failed its
    log check for it. It now happens once per run, at the start, as in every build.
  - **How much:** the RX 6800 XT matches beta.3 again (1e6× to 4e9×, four runs each, interleaved:
    90th-percentile frame 19.5–19.7 ms for both, 2–5 frames over 25 ms for both). RTX 3080 glides
    are unchanged.

- **Pieces sized to what the graphics card can actually use** (0.3.0-beta.5 to beta.7).
  - **The problem:** a graphics card is only fully busy above a certain number of pixels (about
    262,000 on the RTX 3080, 524,000 on the RX 6800 XT). A piece of a split frame smaller than that
    costs about as much as one that size. On the RX 6800 XT at 1280×800 an eighth of a frame took
    6–27 ms against 15–27 ms for the whole. That card also sometimes timed the second of two pieces
    at a quarter of a millisecond; that one reading marked the view as cheap, and the next frames
    were each drawn whole, at 19–33 ms apiece.
  - **The change:** a piece's cost now counts that minimum size, and a split runs only if each piece
    stays within 6.75 ms. A frame shrunk for smoothness is never made smaller than that size either.
    One reading can no longer make a view look more than four times cheaper at once. A view measured
    too costly to ever draw live on the card at its size is no longer re-measured over and over.
    `FRACTADYNE_TRACE=live` names the new reason, `UnderKnee`.
  - **How much:** on the RTX 3080 (1280×800, 120 Hz), glides are the same as beta.3's; its splits
    rarely hit the limit. On the RX 6800 XT (1280×800, 60 Hz, from 1e6× to 4e9×, three runs
    against beta.3's nine), the picture lags the zoom a little less (0.56–0.61 octaves instead of
    0.67–0.68), but 6–14 frames take over 25 ms instead of 1–5. At these views a frame costs 26–51 ms there,
    too much to draw live, and the remaining test frames cost a few long frames.

- **Live refresh can start on the Radeon RX 6800 XT** (0.3.0-beta.4).
  - **The problem:** on the RX 6800 XT the live refresh of beta.2 and beta.3 never started. Before
    it draws live frames it measures one small test frame. On that card, just after the switch to
    perturbation, no test frame of any size fitted the time allowed, so the zoom stayed on the
    frame-by-frame refresh all the way down.
  - **The change:** the test frame may now be as large as the pieces the frame-by-frame refresh
    already draws. `FRACTADYNE_TRACE=live` also says why a moving frame is not drawn live, once
    each time the reason changes; before, such a zoom traced nothing.
  - **How much:** little yet. In a 30-octave glide on the RX 6800 XT (1280×800, 60 Hz, three runs
    each) the live refresh starts about 4 seconds after the switch, but frame rate, frames over 20 ms
    and the on-screen stretch are the same as beta.3's. Such a frame costs 15–27 ms there in one
    piece, and drawing it in pieces saves little on that card: an eighth of the frame took 6–27 ms.
    RTX 3080 glides are unchanged.
  - **Self-test:** two new `live-split` checks confirm that the GPU's own timing of a pass matches
    the wall clock, and that the split's tile drawing costs about what one full-screen pass does
    (RTX 3080 0.99 and 1.04×, RX 6800 XT 1.00–1.01 and 1.18×).

- **Detailed zooms without the stutter: a dear frame is drawn in pieces** (0.3.0-beta.3).
  - **The problem:** 0.3.0-beta.2 drew a moving frame of 4.5–12 ms as one piece every second or
    third frame. A piece of work that runs past one refresh of the display holds up every frame
    behind it, so zooms kept their detail but stuttered: two to three times as many frames took
    longer than 20 ms.
  - **The change:** such a frame is now drawn in 2 to 8 pieces, one per displayed frame, each
    taking no more than 4.5 ms. Each piece is one set of 16-pixel squares spread in a checkerboard
    over the whole picture, so every piece costs an even share whatever the picture holds. Until
    the last piece lands, the screen shows the previous complete frame following the zoom, as
    before. Frames up to 36 ms are now drawn this way, where 12 ms was the limit. Without "Prefer
    detail while zooming", a frame that fits 4.5 ms at a slightly lower resolution is still drawn
    that way instead, a new picture every frame.
  - **How much**, the same 80-octave glide as for beta.2 (1280×800, 120 Hz, RTX 3080, two runs,
    "Prefer detail while zooming" on), against 0.3.0-beta.1:
    - from 1e4× to 1e6×, including the switch: stretched 1.12× on average instead of 1.60×;
    - from 1e6× to 1e12×: 1.06–1.09× instead of 1.54–1.60×, at 120 frames a second instead of
      107–113, and no frames over 20 ms (beta.1: 33, beta.2: about 80);
    - from 1e12× to 1e18×: 1.19× instead of 1.65×, at 120 frames a second instead of 103, 2 or 3
      frames over 20 ms instead of 43;
    - past 1e18×: 1.56× instead of 1.73×, 114 frames a second instead of 109, about 20 frames over
      20 ms instead of 57;
    - with "Prefer detail while zooming" off: 1.02–1.09× instead of 1.46–1.83×.
    - The cost that remains is at the switch from the direct mode, 6 to 11 frames over 20 ms where
      beta.1 had none, while the first measurements of the new mode are taken.
  - The graphics program draws the pieces as geometry: telling the pixels outside a piece to skip
    themselves kept every one of them running, and each piece cost as much as the whole frame.
    New self-tests: the pieces make the same picture as one pass, bit for bit, in 2, 3, 4 and 8
    pieces; one piece draws only its own squares; and one piece of four costs well under the whole
    frame (0.45 of it on an RTX 3080, 0.39 on an RX 6800 XT).

- **Shallow perturbation zooms keep their detail while moving** (0.3.0-beta.2).
  - **The problem:** past about 1e4×, where the direct mode ends, a moving view held its last
    complete frame and stretched it to follow the zoom, rebuilding it a piece at a time over a
    dozen frames or more. On screen that was the old frame magnified about 1.5× on average, and up
    to 3× just after the switch, although the graphics card could draw the whole frame in a few
    milliseconds.
  - **The change:** a moving frame whose whole refresh has been measured cheap is now drawn in one
    pass and shown at once, as in the direct mode. The measurement is the GPU time of a recent
    frame of the same view, timed by a timer of its own. A refresh up to 4.5 ms is drawn every
    frame. A dearer one, up to 12 ms, is drawn at full size every second or third frame with
    "Prefer detail while zooming" on, the frames between following the zoom as before, or every
    frame at a slightly lower resolution with it off. A view with no measurement yet, just after
    the switch or a jump, is measured with one smaller frame and then one full-size frame. No frame
    exceeds the per-card dispatch limit. Dearer views, deeper zooms and the floatexp mode behave as
    before. `--set LIVE_REFRESH=0` restores the old behavior for a comparison.
  - **How much**, glides from 1× at 2.7 octaves a second at a 1280×800 window on a 120 Hz
    display, RTX 3080, "Prefer detail while zooming" on, against 0.3.0-beta.1:
    - from 1e4× to 1e6×, including the switch, the frame on screen is stretched 1.17× on average
      instead of 1.61×;
    - from 1e6× to 1e12×, 1.00–1.01× instead of 1.54–1.60×, at 108–119 frames a second
      instead of 107–113;
    - from 1e12× to 1e18×, 1.14× instead of 1.65×, at 111 frames a second instead of 103;
    - past about 1e18× the frames get dearer than a live pass may be, and the view behaves as
      before (about 1.7× in both);
    - the cost: more frames take longer than 20 ms, because a pass that runs past one refresh of
      the display holds up the frames behind it. Per stretch of the glide: 25 instead of 0 from
      1e4× to 1e6×, 24 instead of 10 from 1e6× to 1e9×, about 60 instead of 23 from 1e8× to
      1e12×, about 70 instead of 43 from 1e12× to 1e18×.
  - **The iteration count no longer climbs on views that do not need it.** The automatic
    iteration count raises itself while pixels stop at the limit, and backs off when a raise
    changes nothing. On a view drawn in several passes, the passes before the last reported no
    pixels at the limit, and that report was taken as the starting point, so no raise ever looked
    useless. At the whole-set view, 3.04% of pixels stopped at the limit at every count from 2,000
    to 21,000, and the count still climbed ×10.5 in under a second and kept that multiplier for the
    rest of the session: 57,000 iterations at 1e4× instead of 5,400, paid for by every frame. It
    now backs off there after three raises. Starting to move in the middle of such a run of raises
    also kept the raised count; it now goes back to where the run began.

## 0.2.41 (pre-releases v0.2.41-beta.1 to beta.150, rolled into 0.3.0)

- **Faster deep exports: the graphics card is kept busy** (beta.150).
  - **The problem:** an export splits the picture into tiles and renders them one after another.
    Each tile was sized as if every pixel ran every iteration, so at a high iteration count the
    tiles were tiny: 158 px across at 800,000 iterations, about 25,000 pixels, where the card needs
    about 250,000 in flight to be busy. Each tile took about 25 ms however few pixels it had, and
    the card sat mostly idle.
  - **The change:** deep exports (the floatexp mode) now use tiles up to 1024 px across. What keeps
    each piece of GPU work short enough for the operating system's watchdog is no longer the tile
    size but a limit on the steps each pixel may take in one submission. A pixel that needs more
    carries on in the next one. Each submission is sized from the measured cost of a step to take
    about 200 ms, and never more than a fixed ceiling. The worst case got shorter, not longer: at
    1.2e148 with BLA switched off, every step is expensive, and the longest single submission went
    from 930 ms to 132 ms.
  - **How much**, 4K on an RTX 3080 (one run each, same build, new tiling against the old with
    `--set TILE_OCCUPANCY=0`):
    - 1.2e148: 6.4 s instead of 11.5 s (graphics card time 2.9 s instead of 7.9 s).
    - 4.2e275: 2.5 s instead of 4.1 s.
    - 1.47e77: 1.9 s instead of 2.3 s.
    - 4.6e1105: 2.2 s instead of 2.5 s.
    - The six shallower scenes: unchanged.
  - **Pictures:** the new and old tiling give identical pictures at all ten benchmark scenes. The
    graphics program itself changed, and at 4.2e275 that moves 3 pixels of 8.3 million compared
    with beta.149. The standard build now matches the accelerated (MPFR) build exactly at all ten
    scenes; before, those same 3 pixels differed between them.
  - **On an AMD RX 6800 XT** (the same four scenes at the same sample count, two runs each):
    graphics card time 4.4 s instead of 6.9 s at 1.2e148, 2.2 s instead of 3.1 s at 4.2e275,
    0.73 s instead of 0.82 s at 1.47e77, 0.58 s instead of 0.69 s at 4.6e1105. Its longest single
    submission was 176 ms, and 63 ms in the BLA-off worst case. The event counts (rebases, BLA
    skips and the rest) were identical with the new and old tiling.

- **Render timing is now reported for every export, and the benchmark kit shows where each
  render's time goes** (beta.149).
  - **GPU time on normalized and glitch-corrected exports.** The log's `[fd-perf]` line gave
    `gpu_iterate=0.0ms` for any export that normalizes its colors or corrects glitches. Those
    paths never measured their GPU passes, and three of the benchmark's deep scenes (1.47e77,
    1.2e148, 4.2e275) are normalized. They now measure them the way the plain export already
    did. At 4K on an RTX 3080: 1.47e77 spends 0.74 s iterating on the GPU, 4.2e275 2.5 s,
    1.2e148 7.8 s. The line's peak-dispatch figure on the normalized path was the color pass's
    0 ms; it is now the iterate pass's.
  - **File write time.** A `--render` now logs how long encoding and writing the image took, and
    its size: `file-write: png 3840x2160 13092929 bytes in 196.3ms`. A 4K PNG takes 0.13–0.20 s.
  - **Benchmark kit.** The Fractadyne lane keeps every render's log and turns it into a table:
    - startup;
    - the wait for the reference orbit, and that orbit's pick, orbit, series and BLA times;
    - GPU iterate and color time;
    - other host work (readback, normalization);
    - PNG write, exit, and the time outside the log (process launch and teardown);
    - step counts: steps executed, iterations per step, df32 share, rebases.

    With more than one rep, the summary and report give each scene's fastest, median and slowest
    time and their spread, not only the fastest.
  - **Pictures:** unchanged. Only timing queries and log lines were added.

- **Fixed: the Linux packages and the accelerated Windows package could not be built**
  (beta.148). Beta.147 was not released because of this. The app does exactly what beta.147
  does.
  - **Linux:** one line of code, added in beta.128, named a graphics library in a way that only
    compiles on Windows. It now compiles on both.
  - **Accelerated Windows package:** the build tool that supplies its MPFR libraries (MSYS2)
    moved the license file of one bundled library. The packaging step refused to ship the
    library without its license, as it should. It now finds the license in either place.
- **Faster command-line renders: the reference calculation starts before the window opens**
  (beta.147).
  - **The change:** a `--render` spent its first ~0.7 s creating the window and graphics device,
    and only then started calculating the reference orbit. That calculation needs only the CPU,
    so it now starts first and runs while the window and device come up. The render uses it only
    if it was calculated from exactly the settings the render asks for. Otherwise it calculates
    one as before and says so in the log.
  - **How much**, on 4K renders (median of three interleaved runs, same build, with the new
    `EARLY_REF` setting on and off):
    - 4.6e1105: 2.5 s instead of 3.3 s. In the accelerated (MPFR) build, 1.8 s instead of 2.2 s.
    - 1.2e148: 11.7 s instead of 12.7 s.
    - 1.47e77: 2.5 s instead of 3.0 s.
    - 4.2e275: 4.2 s instead of 4.5 s.
    - Shallow views are unchanged. Their reference takes less time than the window does.
  - **Pictures:** identical to the pixel at all ten benchmark scenes.
  - **Under the hood:** the app's settings are now loaded before the window is created, and the
    graphics device is attached afterwards. This applies to every launch, not only `--render`.
- **The accelerated (MPFR) build's series approximation is also split across two threads**
  (beta.146), as the standard build's is since beta.145. At 4.6e1105 a 4K render in the
  accelerated build takes 2.2 s instead of 2.5 s, and the preparation before rendering 0.51 s
  instead of 0.82 s. The picture is identical to the pixel, and identical to the standard
  build's.
- **Faster deep renders: more of the preparation runs in parallel, and `--render` exits
  sooner** (beta.145).
  - **Series approximation:** it has two parts. One steps the reference point's orbit at full
    precision; the other updates three 128-bit coefficients from each step. They now run on two
    threads, the first feeding the second, instead of taking turns.
  - **Reference pick:** the pick first scores all 101 candidate points briefly, then walks the
    best one to the end, and the view center is always walked first. The center's full walk now
    starts while the brief scoring is still running.
  - **Command-line render:** `--render` exits as soon as the image is written. Before, it drew
    two frames of the live view first, and at a deep location those started another reference
    calculation.
  - **How much**, on 4K renders: at 4.6e1105 the whole render takes 3.1 s instead of 3.9 s. The
    preparation before rendering takes 1.44 s instead of 2.04 s. At 4.2e275 it takes 0.39 s
    instead of 0.45 s, and at 1.47e77 0.62 s instead of 0.65 s.
  - **Pictures:** identical to the pixel at all five deep benchmark scenes.
- **Slightly faster series approximation** (beta.144): its coefficient arithmetic now also uses
  a 128-bit copy of the reference point's orbit value instead of the full-precision one. At
  4.6e1105 the preparation before rendering takes 2.04 s instead of 2.20 s. Pictures are
  identical to the pixel at the four benchmark scenes that use the series approximation.
- **Faster deep renders: the reference orbit's repeated calculations now overlap** (beta.143).
  - **The change:** before rendering a deep view, Fractadyne picks a reference point, builds its
    orbit, and computes the series approximation. At a view whose reference escapes early, the
    pick re-checks the view center at the build's precision. When the center is the pick, the
    same orbit was being calculated up to four times, one after another. Now the center's
    orbit build and its series step run on their own threads while the pick scores candidates.
    The pick's re-check reads its answer from that build instead of repeating it.
  - **How much**, on 4K renders (median of three interleaved pairs, same build, with the new
    `REF_OVERLAP` setting on and off):
    - 4.6e1105, where the center is the pick: the preparation before rendering takes 2.2 s
      instead of 6.2 s. The whole render takes 3.9 s instead of 8.1 s.
    - 1.2e148: 2.7 s instead of 3.2 s. 4.2e275 and 1.47e77: about 0.05 s less. Here
      another point is picked, so only the re-check is saved.
  - **Pictures:** identical to the pixel at all five benchmark scenes. A new self-test builds
    three views both ways and compares the results field by field. It fails if the overlap
    changes anything, and also if the overlap never actually ran.
  - **Where:** exports and the live view's fresh reference builds. `--set REF_OVERLAP=0` restores
    the old order for comparison.
- **Faster deep renders: the series approximation no longer runs at full precision**
  (beta.142).
  - **The change:** before a deep view renders, Fractadyne computes a reference orbit and three
    series coefficients that let every pixel skip the orbit's first stretch. The coefficients
    were computed at the zoom's full working precision (3,738 bits at 4.6e1105), although only
    their top 53 bits are ever used. They now use 128 bits. The reference orbit keeps full
    precision.
  - **How much**, on 4K renders:
    - 4.6e1105: the coefficients took 9.5 s and now take 2.1 s. The whole render finishes in
      8.1 s instead of 15.6 s.
    - The coefficients at 4.2e275: 0.21 s instead of 0.35 s. At 1.47e77: 0.35 s instead of
      0.41 s.
    - Views that do not use the series (1.2e148 among the benchmarks) are unchanged.
  - **Pictures:** identical to the pixel at all four benchmark scenes that use it, with the same
    number of skipped iterations. A new test holds the result byte for byte equal to the
    full-precision calculation. It fails when the coefficients are cut to 64 bits, so it can
    tell.
  - **Where:** exports and the live view's reference builds, in the standard and the MPFR
    builds alike.
- **Faster deep Mandelbrot rendering: cheaper arithmetic once it is safe** (beta.141, for
  testing).
  - **The change:** past 1e28× each pixel's step is computed in an extended-range number format
    that is about 2.5× costlier than the ordinary one, because the pixel's offset from the
    reference is too small for ordinary precision. That stays true only early in a pixel's orbit.
    A step now switches to the ordinary format once the offset has grown past 2^-60, and back if
    it shrinks.
  - **How much:** the rendering step of a 4K image (after the reference orbit is built) is
    faster. Figures are the median of three interleaved pairs, same build:
    - 4.2e275: 2.77 s instead of 4.05 s (1.46×).
    - 4.6e1105: 0.74 s instead of 1.02 s (1.39×).
    - 1.2e148: 1.09×. Its time goes mostly to the steps that skip many iterations at once, which
      this does not change.
    - An earlier version of this entry said 1.93× at 4.2e275 and 1.04× at 4.6e1105. Both
      measured the wrong span of the log. At 4.6e1105 that span was mostly the preparation
      before rendering, 13 s of a 15 s render. Most of that was one step of it, which beta.142
      speeds up.
  - **Pictures:** identical to the pixel at 4.2e275, 4.6e1105 and 6.6e43. At 1.2e148, 0.14% of
    pixels differ by fractions of an iteration, and checking them against an exact calculation
    (`--tail-audit`) found no wrong escape.
  - **Scope:** Mandelbrot only. `--set TAIL_DF32=0` turns it off for comparison.
- **Faster, and no black specks: exports of Mandelbrot and Multibrot views skip glitch
  correction** (beta.140).
  - **Why:** glitch correction re-renders pixels it suspects are wrong, using extra reference
    orbits. `--glitch-audit` (beta.139) checked the pixels it changed against an exact
    calculation, on four Mandelbrot benchmark scenes and a Multibrot 3 view (120 pixels). It
    fixed none of them. It made 15 worse: pixels it gave up on after its limit of references,
    which it painted black.
  - **Result:** a 4K render at 4.6e1105 now takes 18 s instead of 76 s, with an image identical
    to `--no-glitch`.
  - **Other families:** Burning Ship-type families and Julia views keep the setting, because the
    check there was inconclusive.
  - **Black-pixel fix:** where correction still runs, the pixels it gives up on keep their plain
    value instead of being painted black. At the check's spar scene that removed all 10 pixels it
    had made worse.
  - **The setting's text:** the export setting's description says where correction applies.
- **Diagnostics: `--glitch-audit` checks what glitch correction actually changes** (beta.139,
  for testing).
  - **What it does:** at the view a `--render` would draw, it renders the image with and
    without glitch correction. It checks a sample of the pixels that differ against a slow but
    independent arbitrary-precision calculation. It also checks the same number of pixels where
    the two agree, which must match that calculation or it gives no verdict.
  - **Results on four benchmark scenes (96 changed pixels):**
    - Correction repaired none.
    - It made 14 worse.
    - The rest were either unchanged in effect or pixels whose true value shifts within a
      thousandth of a pixel, where neither image can be called right.
    - The visible damage is pixels correction gives up on, which it paints black.
  - **What it costs:** up to 5× the render time (4.6e1105: 76 s against 15.6 s without it).
- **Faster: a render with normalized colors no longer computes its reference twice**
  (beta.138). A command-line render with normalized colors (`--normalize`) computed the
  reference orbit for its view, then computed the identical orbit again before rendering. At the
  4.2e275 benchmark scene that doubled 0.64 s of work. The image is unchanged: 0 differing pixels
  at two corpus scenes.
- **Diagnostics: how much work each iteration costs** (beta.137, for testing). A command-line
  render's `perf` log line now also reports, from one pixel in 64:
  - the loop steps the GPU actually executed, against the iterations they delivered;
  - how many were ordinary single steps rather than skips;
  - in the deepest arithmetic mode, how many of those single steps worked on values ordinary
    precision could have held.

  Until now the only counter was the number of skips taken, which says nothing about how much
  work was saved. At the 4.2e275 benchmark scene each executed step delivers 53 iterations, and
  every single step there could have used the cheaper arithmetic. This is the measurement the
  next performance work is planned from.
- **Fixed: a command-line render longer than about a second reported failure although it
  succeeded** (beta.136). Since beta.132, the safety stop for dangerous GPU frames counted the time
  a `--render` or `--render-tour` spent rendering as one dangerous frame. It then logged a warning
  and the run's own log check failed, so the process exited with code 1 after writing a correct
  image. The same false alarm followed a long glitch-corrected export from the GUI, where it only
  cost a warning and a moment of coarser frames. Time spent in these renders is no longer counted.
  On the same 4K benchmark render: beta.131 exit 0, beta.134 exit 1, beta.136 exit 0. The record
  test still shows the safety stop reacting to its injected slow frames and its 13-second freeze.
- **A fixed limit on how much work the GPU is given at once** (beta.135, for testing). The frame
  budget is learned from GPU timings, and a learned budget can be wrong: carried from a cheap view
  to a costly one, it hung the RX 6800 XT on 2026-09-27. Each card now also has a fixed limit,
  measured on that card, that nothing learned can raise. It is sized so that the costliest view
  measured takes about 0.4 s per GPU submission. That view turned out to be one with no escaping
  pixels at all, which costs more per step than the case the limit was first planned around. The
  limit is lower for costlier formulas (Multibrot 5 costs 1.8× Mandelbrot per step) and for small
  pictures, which do not keep the GPU busy. The RTX 3080 and RX 6800 XT have measured values;
  other cards get a cautious default. On the RTX 3080, with a budget seeded high enough to cause
  0.57–0.59 s submissions, the limit held every submission to 0.35 s or less, in 2 runs of 2.
  `--set DISPATCH_CEILING=0` turns it off for comparisons.
  The measurements also showed that on the RX 6800 XT a GPU timing matches the size of the
  previous submission better than its own. The frame budget learns from those timings, which may
  be why that card's budget has behaved oddly. This limit does not depend on them: its value for
  that card comes from wall-clock timing.
- **Fixed: zooming could show a frozen, blown-up picture that looked like a solid color**
  (beta.134). After zooming out from a deep view into the shallow range, where a simpler kind of
  arithmetic is used, every zoom with Space could keep showing the last finished picture for its
  whole length. That picture was magnified until it was a few blocks of color, instead of the view
  being drawn as it zoomed. The cause: a moving frame interrupted during the zoom-out left behind a
  "not ready" marker that nothing in the shallow range could clear. Crossing into that range now
  clears it. The zoom test can now follow a user's path, going deep, jumping out while moving and
  zooming again (`--zoomtest-then-log2`). It reproduced the bug in 3 runs out of 3 (the old picture
  held for the whole 1.25 s zoom); with the fix, the view is drawn live on every frame. It also
  reports how often the old picture was shown, which its earlier measures could not see.
- **The safety stop passed the crash test on the RX 6800 XT** (beta.133, for testing). With the old
  behavior, the crash test hung the whole machine. With beta.132's safety stop, all three runs
  survived. The stop fired on the first frame of about one second, the frame budget dropped from
  the crash level to its starting value, and after one more slow frame already queued on the GPU,
  every run stayed smooth to the end: no frame over 0.2 s through the zoom and the minute-long
  rest. The log check no longer marks such a run as failed when the crash-recreating setting is on,
  since the warning it counted is what that test is for.
- **The safety stop now acts on the first dangerous frame, and the diagnostics survive a machine
  hang** (beta.132, for testing). On the RX 6800 XT, the crash test from beta.130, run with the
  old behavior, hung the whole machine. The frame budget stayed at the crash level, no GPU timing
  came back, and there were frames of 1.0 s and 1.4 s. After zooming, frames of 0.6 s and then
  2.0 s followed, and the machine hung. It never produced the eight slow frames in a row that the
  beta.131 stop waited for. A single frame of 0.9 s or longer with no slow GPU timing now triggers
  it at once. In that test it would have acted at the 1.0 s frame, before any of the later frames
  were sized. The same hang also wiped the log and the per-frame record: only the part already
  written to disk survived, and the rest came back as zeros. Both are now forced to disk on every
  slow frame, the frames that come before a hang.
- **A safety stop for a frame budget the GPU timings cannot correct** (beta.131, for testing).
  Since beta.112 the app has warned when frames are slow by the clock (eight in a row over 400 ms)
  while none of the GPU timings it prices the budget from looks slow. That was the pattern before
  the 2026-09-21 crash, and the warning only reported it. Now it acts: the budget drops to the
  small starting value the app uses before anything is measured, which limits every kind of GPU
  pass at once, and it may not grow until a frame takes under 200 ms. It doesn't depend on knowing
  why the timings missed the slowness. It hasn't fired once in about 45 normal test runs across
  both cards; the self-test's check that deliberately causes the pattern now also checks that
  this stop engages and releases. `--set DEAD_MAN=0` turns it back into a warning only.
- **A test setup that recreates the 2026-09-21 crash conditions** (beta.130, for testing). In that
  crash the frame budget had been learned very high elsewhere and carried to a view where every
  frame's GPU work was well under it. So the rule that learns the budget ignored every timing, and
  the budget never came down. No test could start from a learned budget. The existing setting
  `TDR_BOOTSTRAP_STEPS` only sets the first guess, which the first timing replaces.
  `FRACTADYNE_SEED_BUDGET` (in millions of steps) now installs a budget as if learned. On the RTX
  3080 at the crash view it reproduces the trap: all 105 timings ignored, the budget unchanged for
  the whole run. With the beta.129 reading pool on, the budget came down.
- **Sharper zooming on slower cards, with the frame budget guarded against bad GPU timings**
  (beta.129, for testing). The reading pool from beta.125 is now on by default: while you zoom,
  the frame budget keeps learning from the GPU timings it used to ignore. On the RX 6800 XT moving
  frames went from the lowest resolution step to 2.5 times the resolution in each direction. The
  cost is a little over 1% of moving frames taking more than 33 ms (up from under 0.5%). It was
  held back until two checks passed. First, the crash test that cuts the reference short, as in
  the 2026-09-21 crash, ran 9 times on the RX 6800 XT with the budget staying at least 10 times
  below the crash level and no crash. Second, the beta.128 check: none of about 2,500 timings on
  either card was too short, the direction that could let the budget grow past what the card
  can do. The only impossible timings, 2 of 1,505 on the RX 6800 XT, came from the empty final
  pass of a finished render. That pass is no longer timed, a timing proven impossible is now
  ignored, and one that looks too short may lower the budget but never raise it.
  Also fixed: a self-test check of the About panel failed about half the time, depending on the
  order the tests ran in.
- **Every GPU timing the frame budget uses is now checked against the CPU's clock** (beta.128,
  for testing; it changes nothing the app decides yet). On the RX 6800 XT the GPU's own clock was
  found to drift by up to half a second against the CPU's, many times a run, so a single timing
  can be too long or too short, and the frame budget is priced from those timings. Each timing is
  now compared with the time the CPU saw pass between arming the GPU timer and the GPU reporting
  that frame's work finished. A timing longer than that is impossible, and one far shorter while
  the GPU had nothing else queued is suspect. The log reports the count every 30 seconds, and
  every timing's check is kept in the per-frame record (schema 3; `scripts/framelog.py` still
  reads schema 2). On the RTX 3080 none of 477 timings was impossible.
- **The pass timer checks its own clock** (beta.127, for testing). On the RX 6800 XT, beta.126's
  per-pass timings did not add up: a pass with nothing to do read 3–24 ms, where the RTX 3080 reads
  under 1 ms, and two consecutive frames' passes read 200–340 ms apart though the app never had
  more than three frames in flight. `FRACTADYNE_PASS_CLOCK=1` now also times an empty pass just
  before each timed pass and another just after it. On an accurate clock both read zero and sit
  flush against the pass, as they do on the RTX 3080; time that shows up in them is time the clock
  assigns to a pass that did no work.
- **A diagnostic that times every GPU pass** (beta.126, for testing; off unless set). With the
  pool from beta.125 on, the RX 6800 XT's first settle after a deep zoom produced frames of up to
  119 ms, and the frame budget never saw them. Their time was reported by the last, empty pass of
  the settle, which does no work of its own, so the budget ignored it as too small to count. The
  budget's own timer measures about one pass in three, so it cannot say which pass the time belonged
  to. `FRACTADYNE_PASS_CLOCK=1` times every pass and logs each with its iteration range, its GPU
  time and the gap since the previous pass ended (`[fd-passclock]`). It changes nothing the app
  decides.
- **An experiment to let the frame budget keep learning while you zoom** (beta.125, for testing;
  off unless set). The new record fields showed why moving frames stayed coarse on the RX 6800 XT:
  while the view moves, the GPU work goes out as small passes, and the rule that learns the frame
  budget ignores any timing from a pass under 70% of the budget. So every timing taken while zooming
  was ignored (339 of 339 in one run), the budget stayed where it was when zooming began, and it
  capped every moving frame. With `--set READING_POOL=1` those timings are added together until they
  add up to 70% of the budget, and the budget is updated from the total. The same rule may also
  explain the 2026-09-21 crash, where the budget stayed high through 20 slow frames while zooming;
  this setting cannot correct that direction, which needs a separate wall-clock check.
- **The per-frame record now shows how each moving frame was sized** (beta.124, for testing). While
  zooming, a frame's resolution comes from the GPU pass it gets, how far its iterations must reach,
  the resolution step that allows, and a separate cap. None of these were recorded, so on the RX
  6800 XT, where moving frames sat on the lowest step whatever was changed, nothing showed which one
  held them there. Four fields now record them for every frame (record schema 2; its file slots grow
  from 512 to 640 bytes). `scripts/framelog.py` still reads schema-1 files from older builds.
- **Sharper pictures while zooming, on by default; and an experiment for slow cards** (beta.123,
  for testing). The per-pass fixed cost from beta.122 (`PASS_FIXED_MS`) is now on by default at
  0.2 ms, the RTX 3080's measured value: moving frames there get twice the pixels, with frame time
  and the screen test unchanged (full validation battery passed). On the RX 6800 XT, whose fixed
  cost is about 1 ms, it raises the learned speed but does not yet lift the picture a step, so a
  second experiment, off unless set: `--set MOTION_NEED_QUANTILE=0.9` sizes a moving frame to show
  90% of the picture instead of waiting for its slowest pixel. Near the RX 6800 XT's crash view the
  first pixels escape after ~200 iterations and the last after 4,000–12,000, so the last few percent
  set the size; at the 2^800 test location on the RTX 3080 all pixels escape within 4,415–4,717
  iterations and it changes nothing. To know where 90% lies, the GPU now counts escaped pixels in
  24 iteration bands per frame (on the same 1-in-16 sample as its other counters; renders are
  unchanged: self-test 190/190, goldens 19/19, benchmark matrix no drift). It uses the last
  completed picture, so it takes effect after a pause, not during a continuous dive.
- **An experimental setting for sharper pictures while zooming on cards with a high per-pass
  cost** (beta.122, for testing; off unless set). While you zoom, each moving frame is sized to
  finish within one short GPU pass, so it never shows up blank. The size is worked out from how
  fast earlier passes ran, as if every step cost the same. But part of each pass's time is a fixed
  cost that does not depend on its size, and on the RX 6800 XT that is about 1 ms of a 1.14 ms small
  pass. Counting that as work made steps look about seven times more expensive than they are, so
  moving frames were sized far too small (278×197 pixels at a 2788×1974 window, reported as "zooming
  goes to low detail"). `--set PASS_FIXED_MS=<ms>` separates the fixed part: a pass's speed is taken
  over the rest of its time, and the next pass is sized to the time left after the fixed part. It is
  bounded so a value set too high can at most quadruple a pass. On the RTX 3080 (0.2 ms) it doubled
  the pixels of moving frames with no change in frame time and no blank frames (three runs each).
  Off by default until it is measured on the RX 6800 XT. `capdive.ps1` gains `-Set` to pass it.
- **A test that judges what the screen shows during a deep dive** (beta.121, for testing). The
  2026-09-20 fix for blank frames while zooming was proved by capturing the live window: every
  measurement in the log said the change was working while the screen got worse. That capture is
  now a test. The validation battery (`scripts\gpu-validate.ps1`) gains a step that runs three
  automatic dives at the reported depth and captures the window; `scripts/dive-capture/screengate.py`
  scores each run for blank frames, near-flat frames, flashes (the picture switching to a flat panel
  and back) and a frozen picture while the view is moving, and fails when the median of the three
  runs passes a limit or the runs disagree too much. It fails on the build from before the blank-frame
  fix, which goes blank mid-dive at least once in each run, and passes the fixed build in twelve runs
  on the RTX 3080 and the RX 6800 XT. It never passes on a run it cannot judge — too
  few runs or captures, a view that did not move, or an unexpected arithmetic library. A `--selftest`
  proves every limit can trip. The battery can run on the RX 6800 XT box; the scoring runs on the
  developer's machine. The release checklist gains the step, marked outstanding until the checklist
  can require a recorded result. Nothing about rendering changes.
- **Every test harness now checks its own log before it exits** (beta.120, for testing). The live
  view writes warnings to its log when something goes wrong: the frame budget has gone blind, a GPU
  pass has run into the time band where the graphics driver resets the device, GPU timing has
  stopped arriving. Until now nothing read them, so a test could pass with its log saying the budget
  had gone blind. A new file, `validation/logcheck-rules.toml`, says how many of each warning a run
  may log, and every harness run checks its own log against it as it exits: a broken rule turns a
  passing exit code into a failure. The same check runs on its own as `--logcheck [LOG]` over a log
  a killed or frozen run left behind. There a run that never reached its end is reported as NO
  VERDICT (exit code 3) instead of looking like any other log, because every harness now logs a line
  when it starts and its exit code when it ends. Conditions that are known and not yet fixed are
  allowed within a stated bound and printed as KNOWN on every run, not quietly passed: the
  `--livetest` hang and lethal-band lines, which come from the way it plays its tour, and the
  `--uitest` GPU-timing gaps. The rules were set from 239 recorded sessions; against the log of the
  RX 6800 XT's 2026-09-21 GPU loss the check fails on four counts. A limit per minute is judged on
  the worst minute, not the session average, which would have hidden that loss's 58 timing gaps in
  35 seconds. `--soak`, `--zoomtest` and `--recordtest` also write their verdicts to the log, and
  the check requires them. Nothing about rendering changes.
- **A zooming version of the Radeon crash-conditions test** (beta.119, for testing). The still
  test at the RX 6800 XT's crash view reached the conditions it was built for (2026-09-25:
  "ENTERED", 248 million rebases a frame), but its control run, without the instrument, was
  indistinguishable from it over two pairs of runs — the same slow frames, the same step counts,
  the same GPU timings — and in all four the frame budget came down at the first timing reading.
  The field loss's signature is the opposite: the budget never moved through 20 slow frames over
  33 seconds while the user zoomed in taps. So `--zoomtest` can now start from the session's view
  (`--zoomtest-location session`, the staged crash view; with a start depth it zooms back in until
  it arrives at that view's own depth), zoom in taps (`--zoomtest-taps N,OCTAVES,PAUSE`, which the
  field agent can request, unlike the older environment variable) and rest where it ended before
  reporting (`--zoomtest-hold S` — the field card was lost about 20 seconds after the last tap), a
  new `--window WxH` sets the starting window size so a run can match the reported one, and both
  `--zoomtest` and `--soak` now print the longest run of slow frames across which the frame budget
  never came down, with the field loss's figures beside it for comparison. `--zoomtest` also prints
  the same escaped-reference verdict as the still test and exits 2 when the instrument is armed
  and the conditions were never reached. The field agent (version 5) accepts the new options.
  `framelog.py summarize` no longer crashes on a redirected Windows console when a run had a
  tunable override. Nothing about rendering changes.
- **The Radeon crash-conditions test now judges the whole run, not its last 4,096 frames**
  (beta.118, for testing). With `FRACTADYNE_REF_ESCAPE_AT` armed, `--soak … --soak-depth session`
  decides whether the run reached the conditions of the RX 6800 XT's GPU loss, and it used to
  decide from the frame record's in-memory ring at the end of the run, which holds only the last
  4,096 frames. Those conditions arrive in the first seconds: on the RX 6800 XT (2026-09-23)
  frames 12–19 ran on the cut-short reference at 248 million rebases a frame, and 8,200 frames
  later the verdict said "SHAPE ONLY … VACUOUS" — reported as never having got there. The verdict
  now folds in every frame as it happens, names the frame of the first storm reading, prints how
  many records it read, and names any the ring overwrote before they could be read (a 90-second
  soak on the RTX 3080: 5,066 read, none lost). Nothing about rendering changes.
- **A diagnostic for the RX 6800 XT's Linux self-test failures** (beta.117, for testing:
  `--selftest --selftest-filter fe-df32-probe`, never part of a plain `--selftest`). Under Linux
  (Mesa RADV) the RX 6800 XT fails two self-test checks that render one view with each of the two
  deep-zoom arithmetic paths, df32 and floatexp, and compare them: 6.4% of pixels differ by more
  than 2 iterations at 1e10×, and 4.4% at 9.3e27×, against none on the RTX 3080 and 0.5% on the
  same card under Windows. Those checks can say the two paths disagree, not which one is wrong.
  The probe renders the same two views both ways, and at up to 160 of the pixels where they
  differ it asks the independent arbitrary-precision CPU calculation which path it agrees with. A
  40-pixel control where the paths agree proves the comparison itself lines up. On the RTX 3080
  nothing differs and the control matches 40 of 40 for both paths; against a floatexp render
  deliberately corrupted on half the frame, it blamed floatexp alone. Nothing about rendering
  changes.
- **The validation scripts no longer assume a particular file server** (beta.116). `gpu-validate`
  (Windows and Linux), `publish-share.ps1`, the field-agent scripts and `--uitest` used to have one
  developer machine's share path built in. They now use the file share named by a new
  environment variable, `FRACTADYNE_SHARE` (see DIAGNOSTICS.md). With it unset, a validation
  bundle stays beside the script. The field agent's setup finds its share from where it is run.
  Security reports can now be emailed to `feedback@fractadyne.org` (GitHub's private reporting is
  still preferred). Five reference-corpus locations (34–38), previously named after a
  developer's machine, are now `NN-field-dive-*`; their contents and pictures are unchanged.
- **A test switch that puts the live view into the conditions of the Radeon GPU loss, on purpose**
  (beta.115, for testing only; off unless set). Every GPU loss on the RX 6800 XT happened with a
  short reference orbit that had already escaped, against a much larger iteration count: on
  2026-09-21 the reference ended at 655 iterations while the view asked for 4,627. So every pixel
  kept restarting from the reference start, 25 to 33 million times a frame. A view that picks its
  own reference doesn't land there on demand. At that same view, the app picked a 37,936-iteration
  reference instead. Setting `FRACTADYNE_REF_ESCAPE_AT=655` now cuts every reference to that shape.
  Normally the app treats a sudden short reference as a reason to shrink its frame budget, which
  would chunk the frame into the safe regime and test nothing, so it skips that step for these
  cuts. `--soak N --soak-depth session` holds whatever view the session opened at, and its report
  says whether the conditions were actually entered. A run with the switch set but the conditions
  never reached exits with code 2 (VACUOUS) rather than passing. A run with the switch set also
  counts as non-standard everywhere a changed setting does: the self-test fails it, and the
  frame-record check calls it VACUOUS. Nothing changes when it's not set.
- **The frame record no longer costs a frame anything when the logs are on a slow disk**
  (beta.114). The once-a-second summary file, `logs/frames.jsonl`, was written on the thread that
  draws the picture. On a Radeon RX 6800 XT whose logs were on a network share, each of those
  writes waited on the network for about two thirds of a millisecond, and the new record check
  failed on cost (p99 0.71 ms against a limit of 0.08 ms). The record showed where the cost was:
  every slow write came right after one of those saves, and no other frame went above 0.17 ms.
  That file is now written by a thread of its own. `logs/frames.bin`, the copy that survives the
  app being killed, is still written with each frame. Nothing about rendering changes. Rows now
  reach the disk sooner than before, and quitting the app, or a crash, waits briefly for the
  last few. `--recordtest` now also prints where the logs are. If they are on a network share and
  the cost is over the limit, it reports VACUOUS instead of FAIL, because it has measured the
  share rather than the record.
- **The hardware test battery runs on the machine's own disk, and no longer errors on a machine
  without a D: drive** (beta.114). `scripts/gpu-validate.ps1` and `gpu-validate.sh` used to build
  their results folder, including the app's logs, directly in the output location, which for the
  Radeon machine was a network share. They now run under the system temp folder and copy the
  finished folder and its zip to the output location at the end. If that copy fails, they say
  where the local copy is. On a machine without a `D:` drive the Windows script used to print two
  red `Join-Path` errors while looking for `BUILD-ID.txt`; it now doesn't, and it also looks in
  the output location. The path it reports is now a plain `\\host\share\…` path instead of
  `Microsoft.PowerShell.Core\FileSystem::\\host\…`.
- **The app now keeps a record of every frame it draws, and a crash report carries it** (beta.113).
  Each frame, for each view, the app writes down what it was asked to draw, which reference it
  used, what it expected the frame to cost and what it actually dispatched, what reached the
  screen, how long the frame took, what the graphics card reported back and what the frame-size
  controller did with that, the color-range window, and what the mouse and keyboard were doing.
  The last 4,096 frames are kept — about a minute at full speed, and a quarter of an hour or more
  at the one-to-five frames a second of a session that is about to fail. The record the previous
  release added held 24 decisions, which at the moment of the 2026-09-21 device loss was about a
  second and a half of a half-minute slowdown. A crash report now prints the last 40 frames and
  saves all of them beside it as `crash-…-frames.jsonl`. The record is also kept in a small file,
  `logs/frames.bin`, written in a way that survives the app being terminated outright; when the
  app is killed in a way that leaves no crash report at all, the next launch now recovers that
  file into the report it writes about the previous session. Nothing about rendering changes. A
  new check, `--recordtest`, proves it works: it drives the live view, then confirms every frame
  was recorded exactly once with nothing left blank, that the file matches what the app held, and
  that a second copy of the app which records sixty frames and then aborts leaves all sixty behind.
  A longer-running log, `logs/frames.jsonl`, keeps one summary line per second for the whole
  session and the full record of every frame that mattered — a slow frame, a dangerous
  measurement, a stall — so a long session's history survives even when nothing crashed. And when
  the app stops responding altogether, the background watchdog now writes that into the record
  itself, with how long nothing happened.
- **An issue report no longer contains your user name, and now carries the frame record**
  (beta.113). Help ▸ Report an issue attaches the tail of the log, and the lines the app writes as
  it starts name its settings folder, which sits under your home directory — whose path contains
  your account name on every desktop system. When those lines fell inside the attached tail — a
  short session, or a report sent just after a crash and relaunch, which is when most reports are
  sent — a report pasted into a public GitHub issue published it. Every section of the report now
  has the home folder replaced by `~`, in any spelling it appears in. A new, on-by-default option adds the frame
  record: the last minute of the once-a-second summaries and the last 40 frames, which says far
  more about a slow or failing session than the log's last few seconds did.
- **The warning that the frame-size controller is steering blind now fires when it matters most,
  and names the right panel** (beta.113). The previous release added a log warning for frames the
  clock calls slow while the controller hears nothing slow about them. It stood down whenever the
  controller changed its frame-size budget — including when it RAISED it, which is exactly what a
  controller being told "fast" while the frames get slower does. It now stands down only when the
  budget is cut. In the two-panel view it also used to count every panel together and print the
  first panel's numbers; each panel now has its own count and its own warning, and the slow-frame
  line reports both panels.
- **The log stays readable in a long session** (beta.113). It now rolls over into
  `fractadyne.log.1` to `.3` whenever it passes about 5 MB, rather than only at startup — one
  long session had written 20 MB into a single file. The line announcing that progressive
  supersampling has started prints at most once every five seconds per view: it once made up
  about two thirds of a crashing session's log, repeating 31 times a second, and buried the lines
  that mattered (every restart is still counted, in the frame record). The report written about a
  session that ended without shutting down now quotes that session's last lines even when the log
  had been rolled over — it used to quote the new, empty file. Reference-building threads now have
  names in the log.
- **A freeze in the first thirty seconds after launch is now reported** (beta.113). The watchdog
  that writes "possible hang" to the log treated the moment the app started as if it had just
  warned, and waits thirty seconds between warnings — so a hang early in a session was never
  logged at all.
- **Every build now names the commit it was built from** (beta.113). The title bar, Help ▸ About,
  `--version`, crash reports and exported image metadata read `0.2.41-beta.113 (build 3501,
  g1a2b3c4)`, and a build made from modified sources says `g1a2b3c4-dirty`. Until now two builds
  of the same version could only be told apart by their build counter, which differs between
  machines, so a report from another computer could not be traced to the code that produced it —
  and a validation run once measured the previous build without anyone being able to tell.
  Building from the published source bundle (the Linux route) reads `g1a2b3c4-archive`. The
  script that publishes test builds now refuses a binary that was not built from the current
  commit, or was built from modified sources, and writes a `BUILD-ID.txt` beside the packages; the
  hardware validation battery checks the binary under test against it first and says plainly when
  it cannot. Nothing about rendering changes.
- **A crash report now says what the frame-budget controller was being told, and the app warns
  when that stops matching reality** (beta.112). A Radeon RX 6800 XT lost the GPU while zooming at
  1.76e6×, in a view whose reference orbit escaped after 655 iterations while the iteration count
  asked for 4,627: every pixel ran seven times past the end of the reference and had to restart
  against it, tens of millions of times per frame. The frames climbed from 200 ms to over a second
  across half a minute, and the size limit the app uses to keep a frame inside the graphics
  driver's watchdog never moved, because every measurement it received described a short piece of
  work sitting in a long queue. Nothing recorded that, so the log could not distinguish "the
  controller ignored a warning" from "the controller was never warned". Two changes: every budget
  decision, taken or discarded, is now kept in a small ring and written into the crash report; and
  when the wall clock calls eight frames in a row slow while the controller has been handed no
  slow measurement at all, the app says so in the log, once per episode, with the numbers that
  show the divergence. Neither changes how anything renders. The cause of that device loss is not
  fixed yet; this is what makes the next one diagnosable.
- **The escaped-pixel counter added in beta.110 is now sampled rather than counted at every
  pixel** (beta.112). It incremented a single counter once per escaped pixel, which on a
  full-screen view where nearly everything escapes is millions of updates to one place, competing
  with each other. It now samples one pixel in sixteen, like the neighboring measurement, and
  scales the result back up. Measured on the development machine the old form cost nothing at all,
  so this is not a speed fix and did not cause the device loss above; it is removing a pattern the
  renderer avoids everywhere else. Output is identical to the pixel.

- **New: the auto-zoom can dive into a Misiurewicz point** (beta.111, "Auto-zoom target" in the
  Navigation panel and the Tools menu, `--autopilot-target`). With the target set to Misiurewicz
  point, starting the auto-zoom first finds the nearest Misiurewicz point to the view and solves
  it to the dive limit's depth — the view holds still and the toast counts the seconds; a moment
  at ordinary depths, up to a minute or so past 1e1000× — then dives exactly into it with the
  chosen priority. The point's screen position is recomputed from its arbitrary-precision
  coordinate every frame rather than carried along as a screen fraction, so forty octaves in the
  target is still under the aim to a fraction of a pixel. Around a Misiurewicz point the structure
  repeats every log₂|λ| octaves forever (the toast says how many, and the twist per repeat), so
  this dive never runs out of detail. If no such point is found near the view, or the nearest one
  is off screen, the auto-zoom stops and says so; on a formula other than the Mandelbrot set, or
  in Julia mode, it dives toward detail instead and says so. The Detail target is the existing
  behavior and stays the default.
- **The view no longer flashes to black or to a single color while diving, and the auto-zoom
  has a Speed / Quality priority** (beta.110). A user's recording of an auto-zoom dive from
  8e175× at 4× speed had one frame in three as a flat color — black, or the color of the
  previous frame's center — flashing against the occasional crisp frame. Lined up against the log:
  a refresh at that depth walks the iteration axis in passes while the screen holds the last
  complete frame, and two things broke that hold. The snapshot the screen holds was copied *after*
  the render target had been cleared for a new size, so a refresh that started at a different
  resolution (the motion-resolution ladder changed it about once a second) held a black frame for
  its whole walk; and nothing anywhere checked that a frame had any content before showing or
  holding it. Meanwhile most refreshes never finished — each had to walk the full 155,000-iteration
  ask where the picture is complete by 4,400, began every band with 12-iteration passes, and was
  canceled whenever a reference for a deeper view arrived — so the held frame was magnified 30–80×
  into one color before the next one landed. Now the GPU reports how many pixels of each frame
  have escaped, and a frame reaches the screen, or becomes the held snapshot, only when a reading
  of its own render shows a picture; the snapshot is taken before any resize; a refresh that
  finishes with nothing escaped is kept off the screen (three in a row stop the dive with the
  iteration-count message); a reference arriving while a young refresh is in flight waits for it;
  a refresh keeps half of what it learned about pass sizes when the reference changes; and a frame
  that ends up frozen no longer has the work it never ran counted as proof of a fast GPU (that
  phantom reading lifted the motion budget fifty-fold in one frame and made the motion resolution
  ladder flip between its ends about once a second, restarting every refresh it touched). The new
  **Auto-zoom priority** (Navigation panel, Tools menu, `--autopilot-priority`) chooses what the
  dive puts first: **Speed** zooms at the set rate and refreshes as soon as a frame's picture has
  stopped changing between passes, at the adaptive motion resolution; **Quality** shows only fully
  resolved full-resolution frames and paces the zoom to them, so the frame on screen never
  magnifies past about 1.4× before the next one lands. `FRACTADYNE_TRACE=gpu` now prints each
  frame's content reading and `tile` prints what each frame showed (live, the held snapshot, or a
  reprojection) — see DIAGNOSTICS.md.
- **Auto-zoom no longer dives into flat, empty regions, and it steers smoothly** (beta.109). From
  a user's 2.6e19 spiral view the autopilot dived for 89 seconds and stopped at 1e37 on a
  featureless screen. It re-picked the single most detailed spot about three times a second; the
  picks jumped a median of a third of the screen, often between opposite corners, and the camera
  eased toward their average, which is the empty gap between them. It now picks a point on the
  fractal's edge, the only kind of point that never runs out of detail, where the detail is
  densest near the middle of the view. It holds that point as the view moves, eases it to the
  center of the screen, and changes target only for something twice as rich; the zoom eases in
  when it starts and slows through a turn. From the same view it reaches the 1e40 dive limit
  with structure through the middle of the screen at every depth, and from the home view,
  Seahorse Valley, a minibrot and an empty-centered view the target moves at most 7% of the
  screen per step, where it used to jump across the whole of it. It also holds its point at the
  fastest zoom speed: re-centering the target on a grid cell every look let it slide off the edge
  and wander at 4×, so each look now moves it back onto the edge only across the edge, never along
  it. On a user's 4× dive at 1e118 the looks that moved the target more than 2% of the screen fell
  from 20 in 81 to 2 in 78. And the picture no longer slides sideways while it dives: a target
  near the middle of the screen is now left exactly where it is, so the dive is a pure zoom that
  flows outward from that point. Only a target drifting past a tenth of the screen is eased back
  in, and that easing keeps pace with the zoom speed instead of taking a fixed two seconds however
  fast the dive is. A new target is also required to lie within about a third of the screen from
  the middle, so the dive can never set off on a long journey across the view; if there is nothing
  in that region it heads for the closest structure outside it rather than the richest. Finally, it
  now aims at the part of the view with the most zooming left in it, rather than at the middle of
  the structure. The old score treated everything within about eleven screen pixels of the fractal's
  edge as equally good — on a deep view that is nearly half the picture — and then picked whichever
  of those had the most detail around it. The point with the most detail around it is the *center*
  of the detail, and the center of a spiral is its empty eye, so the dive kept aiming just beside
  the structure and magnifying it away. Measured on a reported 1e146 dive, the target now has
  enough structure ahead of it for 12.4 more magnifications where it used to have 8.4, and the
  worst case over the whole dive improved from 4.9 to 6.9. The dive descends just as fast.

  Choosing the target that way needs care in two places, and getting either wrong is worse than
  not doing it. The distance estimate the choice rests on is exact for most of its range but turns
  to nonsense at the very bottom — readings that claim to be 20-odd magnifications deeper than they
  are, produced by pixels whose arithmetic has broken down — so readings past the point of
  trustworthiness are all treated alike rather than believed. And the depth of a target is a *count
  of magnifications*, so asking "is somewhere twice as deep?" is not a sensible question: it made
  the dive change its mind on nearly half of its looks and swing the camera around every few
  seconds. Whether to switch targets is now decided on how appealing somewhere else is, plus a
  straight check on whether the current target has run out of room. On a 1e190 dive that took the
  changes of mind from 13 to 4 and the camera's movement per look from 2.9% of the screen to 0.4%
  — steadier than before any of this work (0.5%), while keeping the better targets.

- **The auto-zoom no longer slides sideways just as it starts** (beta.109). The dive eases a target
  that has drifted off center back toward the middle, and that easing was paced by the zoom *speed
  setting* rather than by the zoom actually happening. But the zoom speed ramps up over the first
  half second, so for that half second the picture was being pushed sideways with almost no zoom
  underneath it — which is the most visible thing a camera can do, and it is the first thing you
  see. Pacing it by the speed that is really happening means the centering arrives together with the
  zoom: over the opening half second of a 4× dive the picture now travels 1.0% of the screen
  sideways instead of 2.8%, and on the very first frame the sideways push is about a twenty-fifth of
  what it was. It also eases off while the dive is turning toward a new target, which is the other
  moment the zoom deliberately slows down.

- **When the auto-zoom stops because the iteration count ran out, it now says so** (beta.109).
  With auto-iterations off, a dive deep enough for every pixel to reach the fixed count leaves the
  autopilot nothing to aim at, and it stopped with "no detail ahead" — the wrong conclusion, since
  the fractal had plenty and the count did not (a 1e590 dive at a fixed 10,000, whose escape range
  had collapsed to `[9998, 9998]`). It now reports that iterations are fixed at that count, what the
  depth typically needs, and that enabling auto-iterations or raising the count is the fix.

- **New: see where the auto-zoom is heading** (beta.109, View ▸ Show auto-zoom target, or
  `--show-zoom-target`). While the dive runs, the region of the view it is zooming into — the part
  that will fill the screen after four more magnifications — is outlined, with lines from its
  corners to the corners of the screen, and the point the steering is easing toward is ringed.
  While the ring sits outside the box the dive is still turning; the box is where it would land if
  it stopped turning now. Off by default; the choice is remembered.

- **The auto-zoom button is now a ship's wheel** (beta.109) rather than a robot: a helm is what a
  dive that steers itself is.

- **New: a large timestamp you can switch on over the view** (beta.109, View ▸ Show timestamp, or
  `--show-timestamp`). It shows the same `+12.345s` that every line of the log file is stamped with,
  and the frame number underneath. Anything that only happens while the picture is moving — a
  sideways slide, a flash, a frame that goes flat — is hard to pin down after the fact, because you
  cannot tell which line of the log the eye actually caught. Record the screen with this on and the
  recording lines up against the log frame by frame. Off by default; the choice is remembered.

- **A very deep auto-zoom no longer goes blank while it moves** (beta.109). At extreme depth —
  around 1e240 in the reported dive — a moving frame was given far too few iterations to reach
  the point where any pixel of that view escapes, so it committed nothing and painted a single
  flat color; a screen recording showed **36% of the dive as a blank canvas**, in stretches of up
  to two seconds. Because the picture only reappeared after the view had moved on, this read as
  the camera panning somewhere off screen. Nothing corrected it, because every control that sizes
  a moving frame judges by how long the frame took — and a frame that draws nothing is the fastest
  kind. The "Prefer detail" and motion-resolution settings made it worse, by forbidding the one
  trade that produces a picture: fewer pixels, walked far enough to show something. A moving frame
  is now sized so it can reach the top of the view's escape range, coarsening to a short fixed
  ladder of resolutions (down to a quarter of native at that depth) with enough margin to survive
  the budget swings a refresh pass causes — and that sizing sits beneath both settings, since a
  blank frame has no sharpness to protect. The rate estimate behind the motion budget also no
  longer drops more than twofold on one reading, because a single reading from a refresh pass —
  a different kind of work — was cutting it up to ninefold and blanking the frame after. Measured
  on the reported dive, three runs each: blank frames on screen fell from **8–14% to 1–7%**, and
  the resolution changed 7–10 times per dive instead of being re-chosen every few frames.

- **"Normalize deep colors" no longer makes the palette breathe during a deep zoom, and a view
  that stops keeps the right colors** (beta.109). Deep frames are computed in iteration steps,
  and each step reported the range of the pixels finished so far as though it were the whole
  frame's. During a zoom those steps restart with every refresh, so the top of the palette range
  climbed and fell about two and a half times a second (1,758 → 3,150 → 6,582 → 10,238, then back
  to 1,758), and every color on screen swelled and shrank with it. Each reading now says whether
  it describes the picture on screen; one that does not can widen the palette range but never
  narrow it. Through the reported 2e13 view the swing in the palette's scale fell from 1.35 to
  0.011 per second, and in the autopilot dive through the same region from 2.57 to 0.084. The
  same readings were also freezing the colors of a view that had just stopped: its palette
  locked onto the first step's range, about 6× too narrow, so spirals rendered as busy concentric
  rings. A stopped view now waits for the complete frame before it settles its colors.

- **Starting a Space zoom no longer flashes the screen black** (beta.109). With the Controls
  panel's Performance section open, a zoom from a view that had been sitting still switched the
  timing row to "wall clock (timestamps starved)" in its first moment. The longer text widened the
  panel, the fractal area shrank by 150 pixels mid-zoom, and resizing it while moving clears the
  picture until the next frame is computed — one black frame, on every such start. The panel's
  readouts now shorten to fit (hovering shows the full text) instead of pushing the panel wider.
  This predates beta.109; captured in 3 of 3 runs before the fix and 0 of 4 after.

- **Big numbers in the Controls panel are grouped** (beta.109). A seven-digit iteration count is
  easy to misread by a factor of ten, and it is the setting that can stall the app. The Iterations
  and stripe Tail length sliders now read `10,000,000`, every figure in the Performance section is
  comma-grouped (`92,151.25 ms`), and the Julia parameter rows are grouped in fives exactly like the
  status bar's center. The value boxes still take what they show: commas, spaces and the "it"
  suffix are ignored when you type a number back in, and `1e6` still means a million.

- **Help's credits no longer link to two sites that have gone offline** (beta.109). The Fractal
  Wiki and Fractint entries keep their credit; only the dead links are gone.

- **The gallery labels renders deeper than 1e308 correctly** (beta.109). Every image past the range
  of an ordinary floating-point number — 1e500, 1e1008, a 7.46e37000 spiral — was listed as
  "zoom inf×". The depth was never lost: exports store it as text precisely so it survives any
  depth, and the status bar and minimap already read it that way; only the gallery pushed it
  through a number that overflows. Those entries now read like the status bar (`1.58e1008×`), and
  every label that was already correct is unchanged to the digit.

- **Click to zoom works in the dual view, and gains a 25× step, snap-to-center and a magnifier**
  (beta.108). In the dual view a click used to do nothing at all; it now zooms the panel you
  clicked (right-click backs out), and Ctrl+click pins the Julia parameter while the tool is on.
  The factor row gains **25×** between 10× and 50×. **Snap to nearest center** (Controls ▸
  Navigate, off by default) solves for the minibrot nucleus nearest the point you clicked and
  centers on it, off the UI thread — the view jumps at once and settles onto the nucleus when the
  solve lands, and a stale answer is dropped if you have moved on. Holding **Shift** raises a
  circular **magnifier** beside the cursor, rendered at the magnification the click is about to
  land at; while it is up the aim moves at a quarter of your hand's speed for fine placement, a
  ring marks the exact point, and Shift+click takes it. Its crosshair takes black or white from
  the fractal beneath each of its pixels, so it stays readable on any color. Every click logs
  how far the clicked point landed from the center: recentering is exact, so at 50× an 8-pixel
  aim miss moves the target 400 pixels — that is arithmetic, and 25× or the snap are the answer.

- **Nearest minibrot (M) works in the dual view and no longer freezes the window** (beta.108). In
  the dual view the key was ignored outright — no jump, no message. Elsewhere the solve ran on the
  UI thread, which at depth is seconds to minutes of an unresponsive window. It now runs in the
  background like Go-to ▸ Find does, always says whether it found a minibrot, and logs the
  result.

- **A large click-to-zoom no longer flashes black** (beta.108). A 100× click moves the view 6.6
  octaves in a single frame, and until the new reference orbit was ready (~160 ms at 1e52×) the
  display magnified the previous frame by the full 100× — an 11-pixel patch stretched across the
  panel, which showed as a flat color, and as black whenever that patch was dark. After a jump
  the held frame is now magnified at most 8× while the new view builds, so you see a blocky
  version of where you clicked instead. A continuous zoom is unaffected: capping the scale of a
  moving frame makes it slide, so the cap applies to jumps only.

- **"Normalize deep colors" engages on views that actually alias, and gains "Always fit
  range"** (beta.108). The option only remaps the palette when neighboring pixels step more than
  half a palette period apart — past that, a dense escape field reads as speckle. Two defects kept
  it from doing that. It multiplied the step by the Cycle *slider* rather than by the palette
  speed the slider sets, so at the default Cycle of 0 it could never engage on any view. And it
  decided from the *average* step across the frame, so a panel that was half smooth background
  and half dense speckle averaged out to "fine": a 1.08e66 Julia panel measured 0.494 against a
  limit of 0.5 and was declined while visibly speckling, and because it sat on the line it
  switched on and off from one render to the next. It now measures what **fraction** of
  neighboring pixels alias, from a histogram the renderer already has in hand, and engages when
  4% of the frame does (that panel: 7.6%; a smooth shallow view at 500,000 iterations: 1.7%).
  Changing the Cycle re-decides immediately. **Always fit range**, a new option under it, remaps
  the palette to the view's measured escape range whether or not the view aliases — for when you
  want the palette to span what is on screen rather than to cure noise.

- **Ctrl+click tells you when the Julia parameter can no longer follow it** (beta.108). The Julia
  parameter is held in double precision, so past about 1e16× the whole panel rounds to one value
  and a pin necessarily lands on the view center. The pin now says so instead of silently
  choosing the center.

- **Live zooms are paced for smoothness at every zoom speed** (beta.108). A moving refresh used
  to be sized by the GPU-watchdog safety budget (a 400 ms target): after a jump to a deep view or
  across an arithmetic hand-over, every refresh went out as one 200–450 ms dispatch, and a
  continuous dive was smooth only by accident of a different controller regime. Refreshes are now
  pinned walks of GPU passes priced by their own timestamp readings — at most two in flight, each
  sized from the mode's measured rate and licensed per iteration band, clipped at the band's edge
  — and the refresh resolution is sized so a refresh completes within half an octave at the zoom
  speed actually observed (a fast zoom trades sharpness for cadence, a slow one gets its detail
  back), with the last pin's measured duration as feedback. Reference installs that only
  re-deliver the orbit already in use are dropped, and an install that extends the same reference
  point no longer abandons the refresh in flight. Measured with `--zoomtest` on the dev RTX 3080:
  the whole 1× → 1e100 descent now runs 17.8 ms mean with a 61 ms worst frame at 4.0× (was 246 ms
  worst, 32 frames over 100 ms; the held frame at the 1e28 hand-over peaks at 23× instead of 53×)
  and a 45 ms worst frame at 1.0× (was 256 ms, 133 frames over 100 ms); the direct → df32
  hand-over at 1.0–4.0× 25–26 ms worst (was 57 ms with a 10× stale frame); the "paste a deep
  location, then zoom" case at 4.0× 38 ms worst with the held frame at 6× (was 215 ms and 21×)
  and at 1.0× 20 ms mean / 126 ms worst (was 39 ms mean at 26 fps, 445 ms worst). A refresh whose passes
  price far under their target now grows its per-band license in proportion and, past the
  reference's first-wrap storm, carries half of it into the next band — so a high explicit
  iteration count keeps streaming detail during a fast zoom instead of re-climbing from 256
  iterations in every band (`--motiontest`, 1M iterations at 1e31×, was a coin flip at 400 ms per
  pass; now adopts inside the drift window at 20 ms per pass). The headless `--livetest` and
  `--divetest` loops now retire the passes their synchronous readback completed, so they exercise
  the same pinned refreshes the window does. `--zoomtest` logs the dispatched resolution, the
  observed zoom speed and the pin adoptions, and can end a run with a settle tail
  (`FRACTADYNE_ZOOMTEST_SETTLE`), a wheel-tap pattern (`FRACTADYNE_ZOOMTEST_TAPS`) and a
  field-report settings profile (`FRACTADYNE_ZOOMTEST_PROFILE`), the dual view included. Design:
  `design/live-zoom-smoothing.md`.

- **A shallow view no longer runs a hundred times the iterations it needs** (beta.108). The
  automatic iteration budget gave itself a head start by reading the length of the reference orbit
  the view had already built, on the reasoning that no pixel can iterate longer than the orbit
  does. That holds only when the orbit ends by escaping. A reference whose center never escapes —
  which is every deep-zoom landmark, since those sit on the boundary — stops at whatever length it
  was asked for, so its length measured the budget rather than the view, and a large budget built
  a long reference which justified a large budget. At 1e6 on the canonical Seahorse point the
  result was 1,004,384 iterations where 5,000 draws the same picture: the view spent minutes of
  GPU time and showed one flat color while it worked through it. The budget now takes its head
  start only from a reference that escaped, and otherwise climbs under the measurement that
  already owns it. The same view now settles at 18,181 iterations and draws in 1.6 ms instead of
  14.6 ms of flat brown. Deep views are unaffected: their references escape, and the tour
  regression suite, which compares the live picture against an offline render at 24 checkpoints,
  shows no change.

- **"Normalize deep colors" keeps working while you zoom, and changes smoothly** (beta.108). In
  the dual view the palette mapping froze the moment a zoom started and stayed frozen until the
  view settled: every escape-range reading taken during the zoom was thrown away. The cause was
  two different notions of "the view is moving" — the zoom was applied from the raw pointer
  position while the moving flag came from a per-panel hover test that a tooltip, a menu or a
  keyboard-driven zoom can turn off — so the app rendered a moving view believing it had settled.
  A frozen mapping is why the colors could stop normalizing part-way into a zoom, and why a deep
  view could go to one flat color: under the log color scale, a mapping measured at an earlier
  view collapses the new view's escape values into a single palette entry. The zoom now marks the
  view moving wherever it is applied, as the overview map already did. Separately, the mapping is
  fed in steps as readings arrive, and a step repaints the whole picture: one frame could move the
  palette window by more than its own width, which reads as the colors bouncing around. The
  shown window now glides toward each new reading, at most a few percent of its width per frame
  (measured: 109% worst before, 7% after), while a settled view deciding its mapping and the
  recovery from a mapping measured elsewhere still arrive at once.

- **Zooming keeps its detail wherever the frame can afford it** (beta.108). The rate-aware
  refresh sizing above shipped as a model that BOUNDED the measured controller instead of seeding
  it, which made it a latch: a refresh rendered at the capped size, so the measurement came back
  capped, and the cap re-applied every frame. On the dev RTX 3080 a 1× → 1e100 dive ran the whole
  way at 30% linear resolution — 9% of the pixels — while the controller that measures frame cost
  was reading "native fits" and the GPU sat idle at 17.8 ms a frame. The measured size now
  replaces the model rather than being bounded by it, and the adaptive loop runs for shallow and
  direct-mode zooms too, where previously nothing measured at all and the model's word was final.
  A shallow zoom at an ordinary iteration count is back to full resolution and slightly faster
  than before (18.0 ms a frame); at a deliberately heavy iteration count it now finds the
  resolution that fits the frame instead of collapsing to the floor (about half the pixels, up
  from 9%). At the default zoom speed a whole 1× → 1e100 descent now runs at full resolution
  throughout, 18.0 ms a frame, with no frame over 100 ms (it was 30% linear resolution the whole
  way, and before the pacing work, 133 frames over 100 ms). At the fastest zoom speed a refresh
  has half an octave to complete, so it still trades resolution for keeping up. "Prefer detail
  while zooming" and the motion-resolution floor are unchanged.

- **A settled deep view's progressive render is keyed to the view's exact position** (beta.108).
  The resumable iteration walk that renders a settled deep view over several frames identified
  its view by the f64 center, which stops telling nearby views apart at depth (one value covers
  the whole neighborhood past ~1e240×). A small pan there, or a re-picked reference at the same
  f64 point, let the walk resume its per-pixel state against the moved view, so the previous
  view's escaped pixels stayed on screen under the new one — a translucent copy of another
  location. The walk now restarts whenever the view's offset from its reference or its span
  changes. Reported after a zoom in the dual view on 2026-09-16; that report is not reproduced
  by the harness, and the log now names the sample and both views (`FOLD AT ANOTHER VIEW`) if
  the on-settle average ever folds a frame from a different view.

- **A zoom can no longer leave a faint copy of where you came from** (beta.108). When the render
  resolution changed as a zoom settled, the new image was seeded from the previous one so it could
  sharpen in place rather than rebuild from black. Across a change of location that seeded the old
  view underneath the new one, and whatever the new render did not cover stayed on screen and was
  averaged into the finished picture. Seeding now happens only within a single location, and the
  progressive averaging that de-speckles a settled deep view refuses to start until every pixel on
  screen belongs to the view you are looking at.

- **"Nearest minibrot" now reports the minibrot it actually found** (beta.108). The period it
  named and the center it jumped to could describe two different minibrots: the solver located the
  right one, then a verification step relabeled it with the period of a neighbor that happened to
  lie nearby. The jump then landed far outside the minibrot it promised, in empty space. Which
  neighbor got picked depended on how far out you were zoomed, so the same location answered
  differently from different views. In deep Seahorse Valley the answer is now period 998 from every
  view between 60× and a trillion×, and the center is accurate far below the minibrot's own width.

- **The profiler's GPU timing now reports the whole render** (beta.108). The `gpu-it` column of
  `--profile`, and every GPU rate derived from it, timed only the pass that assembles a chunked
  tile's result, not the pass that does the iterating — so a render whose GPU work took about 90
  milliseconds was reported as 0.14. Chunked work is now included, which makes the reported figures
  several hundred times larger and, for the first time, correct. This affects diagnostics only; no
  rendered output changes.

- **Smoother live zooms at depth: the reference lookahead now runs for interactive zooms too**
  (beta.107). A hold-Space glide or an autopilot dive is as predictable as a scripted tour — the
  zoom-speed slider says exactly where the view will be in a second — so the references it is
  about to need are now built ahead on idle cores and swapped in seamlessly as the dive arrives,
  the way tours have worked since beta.130. The queue scales with the zoom-speed slider. Measured
  with the new `--divetest` glide mode at 1e100–1e150×: held (reprojected) frames 7–22% → 0,
  the longest visible stall 140–240 ms → one frame, and the zoom runs at the full selected speed
  instead of being throttled by the reference pipeline.

- **Deep-zoom despeckle fixes** (beta.107). The progressive on-settle supersampling shipped
  earlier on this branch could fold a held, reprojected frame of the *previous* view into its
  running average after a pan (a faint shifted ghost behind the picture), kept presenting a stale
  average after a palette or effects change (so glow and lighting seemed to affect only the Julia
  pane in dual view), and never ran in the ordinary single view at all. It now folds only real,
  complete frames of the current view, restarts on any coloring change, and runs in both views.

- **Stripe average: "Tail only (deep zoom)"** (beta.107). At extreme depth nearly every iteration
  of every pixel's orbit is shared with the reference, so the classic full-orbit stripe average is
  one flat color across the view. The new option (Coloring ▸ Stripe density ▸ Tail only, with a
  Tail length slider, or `--stripe-tail N` for `--render`) averages the last N iterations of each
  orbit instead — an exponential window, 16 by default — restoring the banding. Off by default;
  orbits shorter than the window read exactly as before.

- **`--zoomtest`: an on-screen update-latency harness for live zooms** (beta.107). Runs the real
  window, holds a virtual Space key through the production glide, and records every presented
  frame's wall interval and what it showed, with a stutter summary (mean / p95 / p99 / max
  interval, hitch counts, the longest stall and where it happened, real-refresh cadence, held-frame
  magnification) — the measurement behind "the zoom feels jerky". `--zoomtest-location F.fdn`
  picks the target and `--zoomtest-start-log2 L` starts the glide at 2^L on that center (`L=0`:
  the whole descent from 1×), so a 1× → 1e100 dive to a chosen point is one command.
  `scripts/zoomtest_report.py` reads the JSON: summary, interval histogram, per-depth-band table
  (which part of the dive stutters) and the worst frames with context. See DIAGNOSTICS.md.

- **The gradient editor opens with the current preset's stops** (beta.107). Opening it on a
  preset used to show a preview with nothing to select — no markers, an empty ring view, and
  color controls that waited for "Add stop" (which seeded a single cyan stop). It now starts from
  the preset you were using; Cancel still restores exactly what you had.

- **Security hardening: malformed image files, oversized response files, and untrusted tool/URL
  resolution are now bounded** (beta.106). Opening a crafted or corrupt PNG/EXR — including during
  a gallery scan or an image comparison — can no longer drive a runaway allocation: the decoders
  reject an image whose header declares impossible dimensions before allocating for it. Response
  files (`@file` / `--args-file`) are bounded in per-file and total size, token count, token length
  and nesting depth, and reject include cycles, so a malicious argument file cannot exhaust memory
  at startup. External tools (`nvidia-smi`, `ffmpeg`, `python`) are resolved to a trusted absolute
  path rather than by bare name — closing a path in which a program of the same name in the current
  directory could run instead — and the in-app "download update" link opens only when it is an
  `https` link on `github.com`. The bundled TLS and browser-launch libraries were also updated to
  pick up upstream security fixes. Images and behavior are unchanged; the release goldens,
  chunk-identity, determinism and live-vs-offline gates all still pass byte-for-byte.

- **The accelerated Windows build no longer fails to start when its MPFR libraries are missing —
  it warns and falls back to the built-in arithmetic** (beta.105). The accelerated download links
  GMP and MPFR as DLLs shipped beside the executable; if one went missing (the .zip was split up,
  antivirus quarantined a file) the program failed to start at all, with a bare Windows error
  0xC0000135 and no explanation. Those two libraries are now **delay-loaded**, so the program
  starts regardless; at startup it probes for them, and if they cannot be found it shows a notice
  explaining what happened, falls back to the built-in pure-Rust arithmetic (astro-float), and
  runs normally — only the pause while a deep view's reference orbit builds is slower, and the
  images are byte-identical either way. The notice names the exact folder the program is running
  from (where the DLLs must be copied), lists each download link on its own line, and has a "don't
  show this again" box; if the libraries later appear during the session it says so and notes they
  will be used from the next launch. When the libraries are present the accelerated path is used
  exactly as before. Help ▸ "Faster deep zoom" no longer claims MPFR is in use after a fallback —
  it shows the accelerated build fell back to the built-in arithmetic, names the folder to put the
  DLLs in, and offers to un-hide the startup warning if it was silenced. And a genuine change of
  state across launches — the libraries appearing after a fallback, or disappearing after they were
  in use — is always announced (the accelerated build remembers the previous state), even when the
  recurring warning has been silenced, because a change is news rather than nagging. The package build asserts both halves — that the libraries are
  delay-imported, and that the binary with its DLLs removed starts and falls back — so a
  regression fails the release rather than shipping. (Windows accelerated build only; the standard
  build and the Linux packages are unaffected.)

- **The accelerated Windows download now ships the validation data, so its self-test and UI test
  work** (beta.105). The accelerated (MPFR) Windows package was built by `scripts/build-accelerated.ps1`,
  which staged only the executable, its DLLs and the license texts — not the `validation/` tree, the
  tours, the example scripts or the benchmark baseline that the standard Windows package and the
  accelerated *Linux* package both include. So `--selftest`, `--uitest` and `--bench-matrix` all
  failed from the accelerated Windows download for lack of data (a tester hit it as missing golden
  images running `--uitest`). The script now stages the same user payload as the standard package,
  and a packaging gate fails the build if the goldens or the other required data are absent — a green
  backend build was never a green *package*, which is exactly how this slipped through. The
  package's README also gains a plain "if it will not start" section: which DLLs must sit beside the
  executable, where to get them (MSYS2, gmplib.org, mpfr.org), and that the standard download needs
  no DLLs and uses the built-in library for identical images. No change to the program itself.

- **A deep export's chunk pricer can shrink its dispatch below the old 16,384-iteration floor —
  removing one device-loss mechanism** (beta.104). The export renders each tile in bounded chunks
  over the iteration axis, sizing each chunk to stay near a 400 ms wall so no single GPU dispatch
  trips the ~2 s driver watchdog. But the window had a hard floor of 16,384 iterations, and at a
  deep rebase-heavy interior view a single 16,384-iteration chunk costs far more than 400 ms: at the
  location behind the 2026-09-12 export device loss (5120×4035, ss 4, 5.2M iterations, 4.37e21×,
  mode 0) it measured **~1,750 ms per chunk** and climbing, past the watchdog, and the pricer —
  which had correctly computed a ~3,700-iteration window from the observed rate — was pinning it
  back at 16,384 every pass. The floor is now **soft**: it yields below 16,384 exactly when the
  worst observed serial rate says that many iterations would exceed the 400 ms budget, down to a
  hard floor of 256 that keeps the pass count bounded. Verified by reproducing the loss headlessly
  (device lost at ~520 s, twice) and confirming the fixed build clears the whole base pass that used
  to die there. **No rendered pixel changes** — the chunker is bit-identical for any window size (a
  property the IterChunk goldens pin), so this only changes how the iteration range is subdivided.
  This does **not** fully fix deep full-quality export: the per-dispatch cost has a large fixed term
  (~1 s at this location, rising with depth) that window-splitting bottoms out against, and a 2.5-hour
  full run still lost the device late in glitch correction on a small, safe dispatch — a
  sustained-load / driver signature (`nvlddmkm` Event 153, no watchdog recovery, on the current
  driver). Both are tracked in TODO.md and issue #1; the next lever is tiling the pixel axis, not
  only the iteration axis.

- **Snapshot asks what it should be, and a large export can no longer freeze the window**
  (beta.103). Field case 2026-09-12: the toolbar camera button on a 4.4e21× view started a
  5120×4035, 4× supersampled EXR at 5,223,168 iterations — the Export dialog's remembered
  settings from a tour render — synchronously on the main thread: seven minutes of "Not
  Responding" with no way to cancel, then a GPU device loss. Three changes.
  *(1) The first press of Snapshot (camera button, File ▸ Snapshot, Ctrl+S) now asks:* **Screen
  capture** — save the view exactly as it appears, at screen resolution, instantly — or **Full
  render** at the Export settings, with its size, supersampling and format spelled out and the
  warning that a deep view can take minutes to hours. "Remember my choice and don't ask again" is
  ticked by default, and File ▸ Settings ▸ Snapshot changes it later (Ask each time / Screen
  capture / Full render). The screen capture is a window screenshot cropped to the fractal panel
  (the bookmark-thumbnail mechanism), written as a PNG carrying the view metadata so it reopens as
  a location; it costs no render work. *(2) The synchronous export path is gated on WORK, not
  depth.* Exports used to run inline on the main thread (so glitch correction could apply)
  whenever the view was shallower than the floatexp threshold, on the assumption that shallow
  means fast; the cost is pixels × samples × iterations, and this one was 1.7e15 steps. Above
  5e11 nominal steps — a few seconds of GPU time — an export now takes the background worker
  regardless of depth, with progress and cancel in File ▸ Export image…, and like the deep path it
  skips glitch correction and says so in its status. A quick export that goes to the background
  says so in a toast. *(3) The device-loss crash-report hint no longer says "update your driver
  first".* This loss happened on the current driver (616.92, NVIDIA Event 153, no TDR recovery),
  the one the beta.100 hint had called the fix; the hint now asks for a current driver AND for
  the report and the crash-view file either way, since a loss on a current driver is exactly the
  capture issue #1 needs.

- **"Find minibrot center" (M) no longer refuses a minibrot it has already found at depth**
  (beta.102). Field report 2026-09-12: at 1.8e122× with a period-1411 minibrot ~19 px from the
  center, M said "No minibrot center found". Newton had in fact converged to the nucleus in two
  steps; the finder's final verification — iterate the critical orbit at the nucleus and require
  `|Z_n|` below 10⁻³ of the view span — then failed, because `Z_n` is not a c-plane length: at
  that nucleus it is `2^204` times more sensitive than `c`, so at the finder's 471-bit working
  precision the computed `|Z_1411|` floors at `2^-268` against a tolerance of `2^-414`, and no
  reachable precision fixes that in general (this view alone needs ~620 bits). The check now
  measures the c-plane distance to the period-`n` nucleus, `|Z_n / dZ_n/dc|` — one Newton step,
  from the derivative the solve already computes — which sits at the precision floor at the
  true period (`2^-472` here) whatever the sensitivity, and stays far above the tolerance at
  every smaller `n` (`2^-206` at best), so the recovered period is unchanged. Shallow behavior
  is identical (period-2 disk, period-3 bulb and the curated deep landmarks all re-derive the
  same nuclei). The location is kept as `validation/minibrot-m-key-1.8e122.fdn` and pinned by
  a core test; `--find-minibrot` at that center and zoom now prints period 1411.

- **Coordinate expressions: a Help reference, and refusals that say what and where** (beta.101).
  Two gaps in the expression feature (beta.17 / 94 / 95). First, the grammar was documented only
  by example — a sentence in the Navigation help naming `pi`, `sqrt` and `sin/cos/tan` — so the
  rest of it (`tau`, `phi`, `root`, `cbrt`, `asin`…, `ln`/`log`/`exp`/`abs`, powers, the `i`
  suffix) was invisible unless you read the source. Help now has a **"Coordinate expressions"**
  section: where expressions are accepted, worked examples (the period-2 and period-3 bulb roots,
  a whole complex value, powers, real roots), the number and operator rules, the constants and
  functions tables — rendered from the evaluator's own `EXPR_FUNCTIONS` / `EXPR_CONSTANTS`
  tables, which a core test holds equal to what it actually evaluates, so the page cannot list a
  function the parser rejects — and what is refused and why. The Go-to dialog gains a `?` that
  opens Help at that section. Second, every parse failure read "Invalid input — check the
  coordinates and zoom." The evaluator now returns an `ExprError` with the reason and the
  character position, and the usual slips carry the fix: a typographic minus pasted from a
  document ("use the ASCII minus '-'"), `×`/`÷`, a decimal comma, `2pi` ("write '*' between a
  number and a name"), `pi(4)` ("a constant is not a function"), `sin 1` ("write sin(x), with
  parentheses"), an unclosed `(`, `sin()` / `sin(1,2)` / `root(8)` arity, `root(-4,2)`,
  `(-2)^(1/2)` ("use root(x, n)"), `ln(-1)`, `asin(2)`, `45°`, `[1]`, division by zero. The
  Go-to dialog shows one line per failed input, naming the field ("Re:", "Im:", "Zoom:"); polar
  mode checks each of x0/y0/r/θ by name BEFORE composing them, so a position points into what you
  typed, never into the composed string. The same messages reach `--center` on the command line,
  a tour script's `re`/`im` ("keyframe 3: invalid coordinate re = "…": unexpected …"), and the
  `.fdn` load report. The `Option`-returning parse functions are unchanged wrappers, so no
  accepted coordinate changed meaning (the 20k-case fuzz, the refusal list and the F3 corpus are
  the same). A WYSIWYG expression editor is filed in TODO.md as the follow-on.

- **A GPU device-loss crash report now suggests updating the graphics driver** (beta.100). A device
  loss is often a driver bug rather than anything the renderer can bound: the parabolic-point loss
  that motivated the beta.99 work turned out to be an NVIDIA Vulkan driver bug — deterministic on
  driver 596.21, gone on 616.92, with no code change. So a device-loss crash report (and the in-app
  diagnostics view that shows it) now leads with a one-line hint to update the graphics driver first
  and, if it persists, attach the report. Only device-loss / device-removed crashes get the line; a
  panic or an out-of-memory report does not, where a driver hint would be misdirection.

- **A settled deep view no longer crawls at the exact points — two stacked defects** (beta.99).
  Re-zooming a parabolic exact point (the period-3 bulb root at ~5.1e10×) settled correctly on
  beta.97 but then sat "computing" for many minutes. Two independent bugs compounded, and a headless
  reproduction (`--deviceloss-repro` with a new width/height parity axis) pinned both:
  *(1) The chunk walk marched through the series-approximation skip.* A settled view iterates in
  watchdog-safe windows, resuming a cursor that started at iteration 0 — but series approximation
  seeds every pixel at `iter = sa_skip` in the first pass, so every window below the skip did zero
  iterations yet still dispatched a full-resolution pass and a present cycle. At a parabolic point the
  reference never escapes, fills the ~7.45M-sample cap, and the skip is nearly the whole orbit, so the
  walk launched roughly 29,000 empty full-frame passes before the one real iteration. The walk now
  covers only the live range `[sa_skip, capped_end)`: the first pass still seeds (it keeps its start at
  0) but its end jumps past the skip, and the end is the reference's real cap rather than the raw ask,
  so a partial reference no longer marches the dead tail up to 10,000,000 either.
  *(2) Odd render-target WIDTH cost ~200× per chunk pass* — the twin of the beta.137 odd-height
  penalty. The scratch state textures were padded to even height but not width; that view rendered at
  width 1441, and the parity axis measures 948 ms per pass at 1441 versus ~5 ms at 1440 and 1442. Both
  scratch dimensions are now padded to even. The image is unchanged: the pad column is written but
  never read. Gates: selftest 189/189, corpus 38/38, grand-tour livetest 24/24 with zero drift,
  motiontest PASS.

- **The settled-walk repaint beat tightens while a pass is in flight** (beta.98). During a chunked
  settle the perf overlay now refreshes at one vsync rather than its 250–1000 ms idle beat, so its
  readouts track a walk in progress. This shipped as a claimed fix for the parabolic-point crawl;
  that diagnosis was wrong — the real causes are the two defects fixed in beta.99 — but the change is
  retained because a tighter overlay refresh during a walk is correct on its own.

- **A device loss when zooming into an exact point is fixed — the SA-skip inversion** (beta.97).
  Zooming into one of the new exact points with auto-iterations on could lose the graphics device
  (the 2026-09-11 crash at the period-3 bulb root). Those points are *parabolic*, so the reference
  orbit never escapes and pins at the ~7.45M-sample device cap, and series approximation computes a
  skip over nearly the whole orbit — then the frame-cost throttle handed a dispatch a budget *below*
  that skip, so the skip was (correctly) refused and the shader ground from iteration zero across
  the whole budget: a 1.86e10-step, 33-second frame, far past the driver watchdog. The fix
  (`sa_skip_rescue`) keeps the skip applied whenever that is the cheaper path, so the dispatch becomes
  the tiny window past the skip instead. Verified deterministically: `--deviceloss-repro` now
  reproduces the inversion against the real reference (new `--throttled-iter N`), pricing the
  refused from-zero window at ~32.4 s — the field's frame measured 33.0 s — and measuring the
  rescued dispatch at 1 iteration, ~1 ms. It fires only on that inversion (the F3 corpus is
  byte-identical) and self-corrects as the throttle grows its budget past the skip. Known residual:
  a brief interior-black transient while that budget ramps. The 2026-09-10 hot-per-step device loss
  is a different regime, not addressed here.

- **Exact points menu — the main-cardioid bulb roots** (beta.96). A new "Exact points (expressions)"
  submenu under Navigate jumps to the roots of the main-cardioid bulbs — where each period-`q` bud
  attaches to the cardioid — given as EXACT coordinate expressions rather than decimals. The boundary
  is `c(θ) = e^{iθ}/2 − e^{2iθ}/4`, so the period-`q` bulb at internal angle `p/q` has its root at
  `θ = 2π·p/q`, i.e. `cos(θ)/2 − cos(2θ)/4` + `i·(sin(θ)/2 − sin(2θ)/4)`. For `q ≥ 3` those are
  transcendental, so a decimal would drift off the point at depth — which makes them the natural
  showcase for beta.95's expression preservation: jump to one and zoom in and the center stays
  exactly on the root at any depth. The set spans periods 2–7 (period 2 is the −¾ Seahorse Valley
  neck), with the cardioid cusp (¼) rounding it out. Mandelbrot only; each is jumped to by a path
  that keeps the expression, and a self-test confirms every point lands on the cardioid boundary
  (its fixed-point multiplier has magnitude 1) so a typo can't ship a menu item that goes nowhere.

- **Coordinate expressions are preserved and re-derived at depth** (beta.95). Entering a center as an
  expression — `1/3`, `-0.5 + 0.25*cos(pi/4)` — used to resolve to a decimal the instant you applied
  it, capped at the digits that depth needed; zooming deeper then slowly drifted off the exact point,
  because a decimal cannot grow more digits than it was written with. The expression is now kept as
  the center's anchor and re-evaluated at the precision each depth demands, so zooming straight into
  an exact landmark stays exact all the way down. It travels with the file too: a `.fdn` now records
  `center_re_expr`/`center_im_expr` (plus a small `center_re_offset`/`center_im_offset` when you have
  panned near — but off — the point), so a saved location can be reopened and zoomed far past where it
  was saved without the center freezing. These are written *in addition* to the resolved
  `center_re`/`center_im`, so an older reader still lands in the right place; the offset is computed
  against the anchor only at save time, which keeps live pan and zoom on the fast plain-decimal path.
  The anchor is dropped the moment you jump elsewhere (a landmark, a feature snap, Home). Reopening
  "Go to location" while still on the point now shows the expression you typed rather than its decimal.

- **Polar coordinate entry in "Go to location"** (beta.94). The coordinate evaluator has understood
  `x0 + 0.25*cos(pi/4)` since beta.17, but you had to know to type it. Go to location now has a
  discoverable polar mode: a "x, y  ↔  offset + r ∠ θ" toggle, then offset (x0, y0), radius and angle
  fields with a degrees/radians/turns selector. It composes the expression and runs it through the
  exact same parse-and-jump, so Copy, the depth-matched precision, and the flat-frame warning are all
  unchanged. This finishes the *entry* half of the coordinate-expression feature — the discoverable
  way to type one in (beta.95 then made the expression itself survive save/reload and deeper zoom).

- **The issue reporter now attaches the location that crashed** (beta.93). Following on from the
  `crash-view.fdn` recording, Help ▸ Report an issue now offers "Location that crashed (.fdn)" as a
  selectable artifact — included by default whenever one exists — and the after-a-crash prompt says
  the crashing location is attached alongside the report. This is the piece that lets a maintainer
  actually reproduce a graphics-device loss: the crash report omits the coordinates, and after a
  device-loss relaunch the "Current location" is the home view, so without this the reproducing view
  never reaches the report.

- **A device loss (or any crash) now records the exact view as a loadable `.fdn`** (beta.92). The
  crash report already captured the render manifest, but not the coordinates — which is why the
  2026-09-10 field device loss could not be reproduced. The app now writes a `crash-view-<stamp>.fdn`
  beside the crash report, holding the full-precision center, zoom and iteration count of the view
  that was on screen when it crashed. Open it (File ▸ Open) to return to the spot, or hand it to the
  `--deviceloss-repro` diagnostic to characterize what happened. The view is captured cheaply every
  frame (a couple of coordinate clones, no formatting); the file is written only when a crash occurs,
  so a device loss never does expensive work to record its own cause.

- **`--deviceloss-repro` now walks the full iteration range and can reproduce the M-key jump**
  (beta.91). Two additions to the device-loss harness. It now finds the hottest floor window across
  the *whole* orbit, not just the cheap shallow start — a real correction, since on a structured
  view the per-step cost is highest deep, where deltas have grown and rebase often. And `--m-jump`
  reproduces the exact crash action ("hit M during a zoom"): it runs the minibrot finder from the
  view and measures at the minibrot it lands on. Result across the Seahorse-998 nucleus, the last
  session view, and its M-jump target: every constructible deep view is cheap (~10–70 ms at full
  res), so the field's device loss lived at a specific hot location ~70× hotter per step, which is
  not in the current config — reproducing it needs those exact coordinates. Dev-only.

- **New diagnostic `--deviceloss-repro` for the open deep-zoom device-loss investigation** (beta.90,
  issue #1). A safe, headless harness: it builds a deep interior reference and times the honest
  per-dispatch GPU cost (one submission against `poll(Wait)`) at small pixel areas, scaling up only
  under a safety bound and extrapolating to full resolution — so it predicts a watchdog-crossing
  dispatch without ever running one, and can be pointed at any view with `--center`. First findings,
  which redirect the fix: on interior views the cost is low, and both actuators — the iteration
  window and the pixel area — are sub-linear (≈window^0.8, ≈area^0.6), so the lethal cost is not the
  reference buffer (a small reference measures the same as the 7.4M one) but the per-step cost at
  specific hot *structured* locations. Dev-only; changes nothing about normal rendering.

- **A lost graphics device no longer restarts into the same crash** (beta.89). When the GPU device
  is lost the app writes a crash report and relaunches itself; a field capture showed that becoming
  a loop — a deep interior minibrot with the iteration base at its 10-million maximum lost the
  device, and each relaunch restored that exact view, spent ~30 seconds (sometimes minutes)
  rebuilding its enormous reference orbit, then died again. Two changes stop it. First, a relaunch
  after a device loss now opens at the **home view** rather than the location that lost the device:
  everything else about your session is restored (fractal, colors, window), but the view that was
  too demanding to render is not reproduced, so the restart recovers instead of re-crashing — a
  toast says so, and the location is still in the session file if you want to return to it
  carefully. Second, the loop guard now treats a second crash within **ten minutes** as consecutive
  (it was fifteen seconds, which the slow rebuild-and-recrash cleared every time), so two crashes in
  a row will not auto-restart a third.

- **The minibrot period is now shown ambiently in the status bar, not just in a toast** (beta.88).
  Jumping to a minibrot (the `M` key, or Go to location ▸ Go to feature) announced its period only
  in a two-second toast. The period now also sits in the status bar and stays there while the view
  is on that feature, clearing the moment you pan or zoom away. It is tied to the exact center and
  zoom it was solved at, so a view settling in place does not make it flicker; the slot is
  reserved-width and drawn invisibly when no period applies, so its coming and going never reflows
  the bar.

- **Light theme: the amber accent now meets WCAG AA contrast** (beta.88). The light theme's accent
  also draws the text of hovered and active widget labels, and at `#B98212` it read only 2.59:1 at
  worst against the seven UI surfaces it appears on — below the 4.5:1 floor for readable text on
  every one of them. It is deepened to `#855C0C`, the shallowest amber that clears 4.5:1 on all
  seven (worst 4.60:1). The theme contrast test now holds the light accent to the full 4.5:1, so it
  cannot drift back. The dark theme is unchanged.

- **First-run Controls panel: the advanced sections start collapsed** (verified beta.88). Confirmed
  the agreed first-run design is in place — Effects, Overlays, Advanced (accelerators) and the
  per-fractal About section open collapsed, while Navigate, Coloring, Quality and Performance stay
  open — so a newcomer sees a short, legible panel without anything being hidden behind a mode.

- **The famous-locations menu now reaches a real deep minibrot, and every curated landmark is
  gated** (beta.87). The Navigate ▸ famous-locations list stopped at 1.3e7× — a depth any renderer
  reaches — so nothing in it showed what the app is actually for. It now also offers "Seahorse
  minibrot ·998", the period-998 minibrot at the bottom of Seahorse Valley, framed at its own atom
  size (~1.6e15×), the one jump that exercises the deep perturbation engine. Two safeguards ride
  with it. A new self-test group (`curated-poi`) re-derives every curated coordinate from scratch on
  each run — the deep nucleus via the Newton solver (it must come back period 998, on the same
  atom), and all five Misiurewicz points via the detector (each must reproduce the (preperiod,
  period) written into its name) — so a mistyped digit fails the gate instead of shipping as a jump
  to blank space. And a new golden image locks the render itself: the first golden past 1e6×, closing
  a real gap where no image test covered the deep pipeline at all. Menu data and test coverage only;
  no change to any render.

- **A deep minibrot under auto now re-picks a better reference instead of settling for a black
  interior** (beta.86). The finish of the black-minibrot arc. beta.84 stopped the false revert, but
  a view could still come up only partly resolved, with a large black body, because the reference
  orbit it was using had been chosen cheaply while the view was still moving — the center of the
  view, which stops iterating early and represents the surrounding structure poorly — and the
  settled view kept re-using it. When the picture is settled and still all-black at the highest
  count the view allows, the app now discards that reference once and picks a fresh one at the full
  count, which runs the thorough picker and finds a better-placed orbit (off to one side, the same
  one an offline render chooses), and the detail resolves. If even the fresh reference is solid
  black, the view really is interior and it reverts to the cheap budget as before. Live view only;
  it costs one extra reference build on a view that would otherwise have stayed black.

- **A tour-harness flag with no tour file now fails loudly** (beta.85). `--livetest` and
  `--divetest` take the tour as the following argument. Given none, the flag parsed as "no tour",
  and because that also cleared the "launched for a task" state the app quietly opened an ordinary
  window instead of running the harness — the first-run welcome appeared, nothing ran, and on a
  covered window the frame loop stalled for tens of seconds waiting to present. It now exits with a
  clear message naming the right invocation, so the mistake can never again look like a harness
  hang. (Development-only flags; no effect on normal use.)

- **Auto-iterations no longer reverts a resolvable deep view to black** (beta.84). The real fix for
  the black-minibrot report, found from a GPU trace after beta.83 cleared the appetite cap and
  exposed this. The adaptive iteration boost decides whether to keep raising the count from the
  fraction of pixels that hit the limit without escaping, and that count was being read wrong during
  a deep render: a deep view is computed in pieces along the iteration axis, and a pixel still
  working through those pieces was counted as "hit the limit" even though it had not yet reached the
  limit. So mid-render the fraction read as 100%, the boost concluded the whole view was solid
  interior, and it reverted to a low count and left the frame black — while the same view with
  auto-scale off, which does no such revert, rendered every piece to completion and resolved. The
  counter now counts only pixels that genuinely reached the full count without escaping, so the
  fraction reads true and a resolvable view is no longer abandoned. The change is to a diagnostic
  counter only; rendered pixels are unaffected (the golden and cross-renderer image comparisons are
  byte-identical).

- **Auto-iterations honors the iteration count you set — deep minibrots no longer go black under
  auto** (beta.83). This is the real fix for the black-minibrot report the beta.81 change did not
  solve. With "Auto-scale iterations with zoom" on, the appetite the renderer would climb to was
  capped at 2,000,000 regardless of the base count you set, so a view of a deep minibrot with the
  Iterations field at 10,000,000 climbed to 2,000,000, found the filaments still unresolved, decided
  the view was solid interior, and reverted to black — while the identical view with auto off at
  10,000,000 resolved in full. The 2,000,000 cap was meant to stop a small default count from asking
  for tens of millions at extreme depth; it was applied to the whole count instead of to the
  depth-proportional part, so it silently overrode the number you typed. It now bounds only the
  depth bonus, so your base always passes through (up to the ten-million ceiling), and a small
  default is still protected from a runaway ask. Found from a GPU trace at 9.34e80×, not guessed.

- **A "LIVE TEST" banner marks a window a test harness is driving** (beta.82). The developer
  harnesses that open a real window and drive the live view — the live-vs-offline check, the motion
  test, the UI walk, the autopilot dive and the rest — now paint a red "LIVE TEST" banner across the
  top of that window and add the same note to its title bar, so a harness window can't be mistaken
  for an ordinary session left open. It is a foreground overlay drawn on top of the picture, outside
  the image the self-test, goldens and live-vs-offline check compare, so it changes none of their
  results, and it captures no input, so it cannot interfere with the UI walk's own clicks. On by
  default for those runs; `--no-test-banner` hides it (for a pristine screenshot bundle) and
  `--test-banner` forces it on.

- **Auto-iterations no longer leaves a minibrot black when it can resolve it** (beta.81). With
  "Auto-scale iterations with zoom" on, the iteration budget was derived from depth alone
  (a fixed slope of iterations per octave) and then raised by feedback if the picture came back
  under-resolved. At a minibrot that slope is far short — the view could sit capped at ~69,000
  iterations and render solid black, while the same view with a forced high count resolves in
  full — and the feedback climb toward the right number is slow at extreme depth and can give up
  before it arrives, mistaking "needs far more iterations" for "solid interior".

  The budget is now seeded from the reference orbit the renderer has already built for the view.
  No pixel can iterate past that orbit, so its length is a direct, per-location estimate of what
  the view needs — where the old slope was only a guess from how deep you happen to be. The budget
  jumps to that estimate in a single settled frame instead of climbing to it in slow steps. It only
  ever raises the count and never past your own Iterations setting, it runs only on a settled view
  (motion is untouched), and it applies only in auto mode — a forced count is still honored exactly
  as typed. A genuinely solid interior still costs nothing extra: it reverts to the cheap budget as
  before, just without the long black wait first. `validation/minibrot-auto-iter-9.3e78.fdn` is the
  reported location, kept as a reproduction. Visible live under `FRACTADYNE_TRACE=gpu`
  ("adaptive iter: seeded boost …").

- **The GPU arithmetic check is one click in Help ▸ Diagnostics** (beta.80). The double-float
  self-test that used to need `--gputest` from a command line is now a third button beside the
  self-test and the UI test, so the people most able to help — testers on GPUs we do not own,
  many of them on laptops that never see a terminal — can run it and attach the result to a
  report without leaving the app. It grades every graphics backend the machine offers in a few
  seconds and opens no window. Deliberately **informational**, not pass/fail: on every NVIDIA
  stack tried it reports that the shader compiler folds the error-free transforms, and that is
  the finding we are trying to map across vendors, not a fault in anyone's machine — so it says
  "result captured" rather than showing a red failure, and asks for the report either way. The
  full per-backend table is written to a file that "Open results" shows and "Attach to an issue
  report…" includes. `--gputest` gains an optional `--out FILE`; its console output is unchanged.

- **A beta build now starts on the beta update track** (beta.79). The first public announcement
  will point at a pre-release, and someone who downloads it should hear about the next one
  without first finding View ▸ Settings ▸ Updates. On a fresh install — or when the saved session
  cannot be read — a build whose version carries a pre-release suffix (`0.2.41-beta.79`) sets the
  track to Beta; a stable build keeps Stable. A saved choice is never touched, so a beta user who
  picked Stable stays there, and the launch check itself stays opt-in: nothing is asked of the
  network until you turn it on. `--check-updates` with no track named follows the same rule, and
  the start-up log records the decision.


- **Returning to an extreme location now costs seconds, not hours: the reference-orbit cache**
  (beta.78). Measured at 9.98e60205× with a 2,000,000-iteration ask: the live view's reference
  took **6 h 26 min cold and 1.3 s cached**; an export-grade build **8 h 52 min cold and 3 s
  cached**. The cached entry is found, loaded and verified in under 60 ms, and the renders after
  it are bit-identical to the cold run's. Every deep reference orbit that took more than a second to build is kept on disk
  (`<config>/orbits/`, ~4 MB each at the live cap), and the next build that could use it — the
  same location, or any nearby view the orbit's point lies inside of, at any precision up to the
  one it was built at — loads it instead of rebuilding. A restored session gets its deep view back
  the same way, which retires the old one-slot `last_reference.bin`.

  **Before the pick, not after it.** The design first keyed the lookup on the *picked* reference
  point. Numbers already in the tree said otherwise: at 2.37e4000× the candidate scoring cost
  113.7 s against 32.8 s for the orbit itself. So the worker consults the cache first, admitting any
  entry whose point is inside the view — by exactly the test the live deep-dive reuse applies, one
  function, so an entry can never be selected by one rule and refused by another.

  **Evicted by build cost, not recency.** A dive writes a stream of cheap orbits; under LRU they
  would evict the hour-long one from last week before any of themselves. The cheapest orbit
  (`iterations × precision²`) goes first, and an entry that would not survive its own eviction is
  refused before it is written. A live rebuild that grows an orbit by a single sample no longer
  rewrites the whole entry either: a replacement has to be more than 1/64 longer than what is stored.

  **Gated.** `--selftest` gains `orbit-cache`: a reference written, found, loaded and extended
  through the cache must render bit-identically to a fresh pick, and a worker given no hint must
  find the entry on its own — a lookup that silently misses builds fresh and renders the same
  picture, which the identity check alone cannot see. The codec grew a self-verifying header (so the
  index reads ~50 KB per entry, not 4 MB) and is again pinned by flipping every byte in turn.

  **Visible, like a browser's cache.** File ▸ Settings ▸ **Reference cache…** shows where it is
  (openable), usage against the limit, what it holds, a limit you can set (persisted), and a Clear
  with a confirmation — clearing costs time, never data. Off for every task invocation
  (`--render`, `--selftest`, `--bench-matrix`, tours…), so a gate builds what it measures;
  `--orbit-cache` / `--no-orbit-cache` override either way.


- **Groundwork for returning to an extreme location in seconds instead of an hour** (beta.77).
  The hour is spent building the reference orbit — but what the GPU consumes from it is 16 bytes
  per iteration, so the artifact that took an hour is **4.1 MB** at the live cap and 32 MB at full
  quality. Small enough to keep, which is the whole opportunity. And because perturbation renders
  every pixel as a delta from the reference, one saved orbit covers the whole NEIGHBORHOOD — come
  back, then zoom somewhere else nearby, with no rebuild.

  This release adds the two codecs and their tests, not the cache itself.

  **Exact `BigFloat` bytes.** A location stores its center as decimal because a human pastes it,
  and "correct to the view's precision" is all a location needs. An orbit is a different contract:
  the stored orbit is the orbit *of a specific point*, so a point that returns differing in its
  last bits gives a wrong picture, arrived at quickly. Sign, exponent and mantissa words go out and
  come back verbatim. A ~200,000-bit coordinate is ~25 KB this way against ~60,000 decimal digits.

  **The orbit blob**, carrying everything that determines what the orbit IS — formula, Julia c,
  backend, precision, iteration count, the exact reference point and the extendable tail — under a
  digest covering the whole file. Anything not exactly what the writer produced is refused rather
  than repaired: unlike a pasted location, where a mangled hyphen has an obvious intent, a damaged
  orbit has no salvageable reading. Tested by flipping one bit at every byte offset in turn; all of
  them are rejected.


- **The deepest location we track: 9.98e60205×** (beta.76). `validation/spiral-9.98e60205.fdn` —
  a 60,231-digit center, 121 KB. The previous deepest was ~e21000. It is checked by the
  shipped-file sweep like every other location, so it stays loadable for free.

  A new **opt-in** `deep-location` group renders it and asserts two things a portable check can:
  that two renders are bit-identical, and that the result is not blank. Deliberately not a blessed
  hash — deep floatexp output is hardware-dependent (an RTX 3080 renders all-black where a 3070
  renders detail, an open bug), so pinning pixels would fail honestly-different GPUs and teach
  everyone to ignore it. Blankness is the failure that has actually happened, and a flatness test
  catches it.

  ⛔**It runs only when named**, and that needed a new mechanism: the existing group predicate
  runs everything when no filter is given, so adding this as an ordinary group would have made a
  bare `--selftest` take 30-60+ minutes instead of 37 seconds. A gate that slow is one people learn
  to skip, and a skipped gate is no gate. `--selftest-list` now shows opt-in groups separately,
  with their cost stated.


- **Save .fdn froze the app at deep zoom — fixed, and the location now lands first** (beta.75).
  A regression I introduced with the thumbnail in beta.72: generating it called the export path
  that builds a FRESH reference orbit, synchronously, on the UI thread. At shallow depth that is
  milliseconds and invisible; at 9.98e60205× with 2,000,000 iterations it is minutes of
  arbitrary-precision arithmetic, and the app went "(Not Responding)" the moment you pressed Save.
  The deeper the view, the more certain the hang — exactly where a location is most worth keeping.

  Two independent changes, either of which would have prevented it:

  **The location is written before anything is rendered.** The coordinates are what you asked to
  keep; the picture is an enhancement. The file lands immediately, and the thumbnail is added by a
  second write to a file that is already safe. A failure there costs the thumbnail and says so,
  rather than looking like a failed save.

  **The thumbnail never builds a reference orbit.** It borrows the live view's already-resident
  one — no arbitrary-precision work at all — and returns nothing if it cannot, instead of falling
  back to building one. That fallback is silent and lives inside the request builder, so the guard
  has to happen before the call.

  Measured by the new check: refused in 0.3 ms with nothing resident, borrowed and rendered
  128×96 in 116 ms with a reference in place. The check installs a reference the way the render
  loop does, because `--selftest` has no render loop — without that it could only ever exercise the
  refusing branch, which is how the freeze shipped.


- **Share location is on the toolbar** (beta.74), as the fourth of the file verbs — open, gallery,
  export, snapshot, share. Its menu entry stays under Navigate, where a location is a places
  concern; on a toolbar its neighbors are the things that read and write files, which is what it
  does.


- **Locations saved before v0.2.20 had been loading without their coordinates** (beta.73), and
  the sample location that ships in the release archive was one of them.

  `v0.2.20` renamed the center from `center_x`/`center_y` to `center_re`/`center_im` — the right
  call, since Re/Im is what the deep-zoom community and our own `.kfr` output use — but it
  changed the writer and the reader in one step and left nothing that could read the old
  spelling. Every `.fdn`, and every exported PNG and EXR, written before that release therefore
  loaded with its **coordinates silently dropped**: the zoom, palette and iteration count
  applied, and the view stayed wherever it already was. Both spellings are now read; the writer
  still emits only the current one.

  `scripts/deep-sample.fdn` — the ~1e1108× location the README points new users at — has been
  in that state for fifty-two releases. It is deliberately left in its old format, because it is
  the only genuine pre-rename file we have and it is what proves the compatibility path works
  against something real rather than a string built in a test.

- **Every location file in the repository is now checked on every test run.** The sweep covers
  all 81 `.fdn` files, the 39 `.kfr` locations, and the view metadata in the golden PNGs, and it
  asserts they load with no complaint at all — including that their lack of markers and
  checksums stays silent, since absence is the norm for anything written before those existed.
  It is what found the rename above. The shipped sample additionally has to survive DOS and
  classic-Mac line endings, a word processor's minus signs, and a stray byte-order mark.

- **A PNG carrying Fractadyne metadata is not necessarily a view.** The golden images store the
  command line that reproduces them under the same `tEXt` keyword an exported view uses, which
  is the right payload for a golden and indistinguishable to the reader. The gallery already
  filtered on this; Open view did not, and would have told someone opening a golden that their
  file was "missing center_re, center_im" rather than that it holds no view. Found by writing a
  test against the wrong assumption and then reading what the files actually say.

- The view reader's parse-and-diagnose step is now separate from applying it, so a file can be
  checked without moving the camera — which is what made the sweep above possible at all.


- **A saved view is now a document, not just a blob of fields** (beta.72). Locations travel by
  clipboard — a forum post, a chat message, a file mailed to someone — and that journey is lossy
  in ways the sender never sees. Several changes, all aimed at that.

  **Comments and markers.** Lines starting with `#` are ignored, and a saved view is wrapped in
  `BEGIN` / `END` marker lines with a note saying to copy them too. A reader that finds a BEGIN
  and no END says the paste looks truncated instead of loading half a view and leaving you
  somewhere unexplained, and it names any essential field that never arrived. Neither marker
  contains an `=`, so older builds skip them as unrecognized lines rather than reporting a bogus
  field.

  **Parse problems now have a position.** A line that is neither a comment nor `key=value`, a
  duplicated key, or a value that is not the number its key requires is reported with the line
  and column — counted in characters, as an editor shows them. Values were previously parsed
  with `.parse().ok()`, which made an unreadable one indistinguishable from an absent one; they
  still keep your current setting rather than aborting the load, but the difference is now
  visible.

  **Copy-and-paste damage is repaired, and reported.** Text that has been through a word
  processor, a chat client or a web page comes back subtly changed: `−` U+2212 MINUS SIGN where
  a hyphen was (which stops a negative coordinate parsing, and looks identical), smart quotes,
  en and em dashes, no-break spaces, zero-width spaces, a leading byte-order mark, full-width
  digits. These are now fixed on the way in and each one is reported, because a clipboard that
  mangles data will do it again. Text in other languages is left alone — only clipboard damage
  is touched, never the user's own words.

  **Every text format handles CR, CRLF and LF.** `str::lines()` does not split on a lone `\r`,
  so a classic-Mac or badly-transferred file arrived as a single enormous line. Measured: a
  `.map` palette with CR endings parsed as **one color** and was reported as malformed. Now
  fixed for `.fdn`, `.map`, `.ugr`, `.ggr`, palette text, `.kfr` and Imagina locations, in one
  shared place with its own tests.

  **A checksum, over the fields rather than the bytes.** A saved view carries a digest so a
  damaged copy can be detected. It is taken over the parsed fields — sorted, trimmed — so line
  endings, whitespace, key order, added comments and the markers themselves can all change
  without tripping it, while a changed digit or a dropped line cannot. That distinction is the
  whole design: a checksum that cries wolf teaches people to click through it. On a mismatch you
  are told what does not match and offered the choice to load anyway, before anything is applied.
  It detects accidents, not tampering, and does not pretend to be a signature.

- **`.fdn` files can embed a thumbnail, and the gallery now lists them** (beta.72). A folder of
  deep locations was a folder of coordinate files that look identical; the gallery could not see
  them at all, because it only scanned exported images. A saved view can now carry a 128×96
  picture of itself, and `.fdn` files appear in the gallery alongside exports. Optional, and off
  is a real choice: a deep fractal is close to incompressible, and the thumbnail is about 55 KB —
  most of the file. It goes only into the saved file, never into the text you copy out of the
  dialog, and it is deliberately outside the checksum so that stripping it to shorten a paste
  does not make the view read as corrupt (a PNG carries its own CRC per chunk anyway).

- **A `--uitest` step had been photographing an empty control since it was written.** The walk
  opened the Share dialog by setting its `open` flag directly, bypassing the code that fills the
  text box — so every screenshot showed the window, the buttons and the chrome around a control
  with no data in it. That is the failure a screenshot gate is least able to notice, because the
  window really is there. Found while checking something else, and worth saying plainly: it was
  not a regression, and the first diagnosis of it was wrong.


- **An export at a different aspect no longer crops your composition** (beta.71). Choosing a
  fixed aspect ratio in the export dialog held the horizontal extent and let the vertical follow
  it, so exporting 16:9 from a taller window silently cut the top and bottom off the frame you
  had composed — measured, a 25% vertical crop at 16:9 from a 4:3 window.

  The export is now the smallest rectangle of the chosen aspect that still contains the whole
  window view. Everything you framed survives; the aspect difference is paid for by revealing
  more plane on one axis instead of cropping the other. For a fractal that costs nothing, because
  the revealed area is more fractal rather than an empty letterbox bar. The dialog says so when
  it applies ("Shows 33% more width than the window"), and "Match window" — the default — is
  exactly unchanged.

- **The check that was written for this bug passed against it, twice over.** Worth recording,
  because both failures were in the check rather than the code. It first compared spans without
  pinning the window aspect, and whether the old rule crops depends entirely on that: a session
  that boots wide makes every tested aspect narrower, every assertion vacuous, and the check
  green against a known defect. Then the aspect chosen to fix that — "21:9" — is spelled "64:27"
  in the table, and an unknown key silently falls back to the window aspect, so that row tested
  nothing either.

  It now pins the window, refuses an aspect key the table does not contain, and counts how many
  aspects fell on each side of the window — with those counts part of the verdict, because
  without a wider aspect in the set the check cannot fail whatever the rule beneath it does.
  Verified red against the rule it replaced (181 checks now).


- **"The exported image does not match my screen" — measured, and gated** (beta.70). A report
  that a spiral's center appeared to have moved in an exported EXR, and might be mirrored.
  Neither turned out to be happening, and the measurements are worth writing down.

  The EXR container is not flipped or transposed: the writer walks the buffer row-major exactly
  as the PNG writer does, and an existing test on a non-square image with a per-pixel-unique
  ramp would fail if either axis moved. Rendering the same view at two canvas widths and the
  same height is **pixel-identical** on the direct path, so the center and the vertical extent
  are preserved exactly.

  What does change is the horizontal extent, and that is by design: magnification is
  height-anchored, so a frame with a different aspect than the live canvas shows more or less of
  the plane to the left and right. Anything not exactly at the center therefore sits at a
  different fraction across the frame — which is what "the center moved" looks like.

  Two self-test checks now pin it (180 now): a wider canvas must contain the narrower one pixel
  for pixel, at both a direct-path and a perturbation depth. Verified to go red — a **single
  column** of misalignment differs in 13,332 of 20,480 texels, three orders of magnitude past
  the tolerance the perturbation arm carries for its per-pixel glitch noise.

  One real, small defect came out of it: in the perturbation regime a handful of isolated pixels
  (27 of 307,200 at 1e30x, at export resolution) do change with canvas width, because glitch
  detection is per-pixel and its neighborhood shifts. Too small to see, and now measured rather
  than suspected.


- **A `.fdn` now carries the gradient, and an export can open itself** (beta.69). Saving a view
  wrote `palette=<index>` — a pointer into the built-in presets. That is fine while you are on a
  preset, and quietly wrong the moment you are not: a file saved on a hand-built gradient
  reopened in whichever preset happened to sit at that index. The coordinates came back and the
  picture did not, which for something people share is most of what a saved view is for.

  Views saved on a custom gradient now embed it. Every segment travels — positions, both
  endpoint colors with alpha, the off-center midpoint, the blend curve and its color space,
  and the Bézier control points — in one line of the same `key=value` metadata the view fields
  already ride in, so it works in `.fdn` files, in shared location text, and in the metadata
  embedded in an exported PNG. A view saved on a preset writes nothing new at all.

  The reader refuses a gradient it cannot trust rather than rendering a color nobody chose: the
  segments must cover 0 to 1 in order, with no gaps, no zero-width spans, no midpoint outside
  its own segment, and no non-finite value. A file that fails any of those keeps the palette you
  already had and says so in the load report.

- **"Open when done"** (beta.69), in the export dialog and off by default. A finished export can
  hand itself to the system viewer instead of leaving you to go and find it. Off by default
  because an export is often one of a batch, and off or on, the answer is remembered.

- **Four new self-test checks (178 now), and one of them caught a defect while being written.**
  `palette_custom` was added to the writer and to its own load branch, and both worked — but the
  key was missing from the reader's known-key list, so every load reported "ignored unknown
  field(s): palette_custom" about a field it had just correctly honored. Nothing else could have
  seen it: the gradient arrived intact and the warning looked like noise. There is now a check
  that every key the writer emits is one the reader knows, so the next field added cannot repeat
  it.


- **A gate under reference reuse, and a measurement that settled a question** (beta.68). A deep
  export rebuilds its reference orbit from scratch even though the view on screen already has one.
  The machinery to extend the existing orbit instead has always been there — the live view uses it —
  so the question was whether an export should.

  Measured: **175 ms fresh against 159 ms extending** at 1e30×, and 218 against 195 at 1e100×. About
  a tenth of the reference build, which is itself a fraction of an export. Reuse only skips choosing
  the reference point, and next to iterating 180,000 arbitrary-precision steps that is small. So the
  export still builds its own, which also keeps a simpler promise: an export depends on nothing but
  itself, and cannot render differently depending on what you had been looking at.

  The self-test gained the check that settled it (174 now): a reference extended from a short one
  renders **bit-identically** to a freshly chosen one. That claim was written down in the code but
  never verified, and nothing else could — headless renders have no live view to reuse from, so the
  corpus and goldens cannot see that path at all.

- **Misiurewicz explorer thumbnails no longer come out as flat rectangles** (beta.67). Once the
  view you were looking at got deep enough for "Normalize deep colors" to engage, every thumbnail in
  the gallery inherited *that* view's color mapping — a range measured on a deep field, applied to
  shallow previews of somewhere else entirely. The whole exterior of each thumbnail fell into one end
  of the range, leaving a flat rectangle with only the boundary filaments lit.

  Normalization describes one view; a gallery is a catalog of different places at different depths,
  so the thumbnails now use the plain palette instead of borrowing it. Nothing else about them
  changed — with the feature inactive the gallery renders pixel-for-pixel as before.

- **The window also shrank, and that is now corrected too** (beta.66). The size distortion works in
  both directions — crossing to a lower-scale display shrinks the window by the same factor that
  crossing back inflates it — and only growth was being undone. A real session walked a window from
  1280 points down to 425 that way. Both directions are restored now.

  The wait before correcting also went from a third of a second to a full second: the flip-flop at a
  monitor boundary contains gaps of up to half a second, so the shorter wait was still landing
  mid-crossing.

  ⚠**The bouncing itself is Windows**, not Fractadyne — while a window straddles the boundary
  Windows keeps re-deciding which screen owns it, changing the display scale every few tens of
  milliseconds. Nothing here can stop that; what these releases fix is Fractadyne adding to it, and
  the window's size drifting further with every crossing.

- **The size correction waits for the window to settle** (beta.65). The correction added last
  release works — a real drag shows it undoing the growth every time — but it was firing *during* the
  drag, and that made the window harder to move. At a monitor boundary Windows flips the display
  scale back and forth every 40–110 ms for seconds at a time, and resizing a window that straddles
  the edge can change which screen owns it, feeding the very oscillation that makes it feel stuck.
  It fired 42 times in one crossing.

  It now waits for the scale to hold still before correcting, so nothing touches the window while it
  is between screens; the single correction lands once it has come to rest. A crossing that bounced
  several times is undone in one step rather than chased.

- **The window-growth bug, measured — and corrected** (beta.64). The size logging added last
  release caught it in the act. Dragging between monitors multiplies the window's size by **the
  ratio of the two screens' scale factors**, every round trip: between a 150% and a 125% display it
  grew 1850 → 2224 → 2672 → 3209 → 3854 points, each step exactly 1.20×; between 150% and 100% it went
  3854 → 5789 → 8691, each exactly 1.50×. The scale change is being applied twice, and the second
  application arrives a fraction of a second *after* the change, once the window is back at a steady
  scale.

  A display change is supposed to leave a window the same apparent size. Fractadyne now holds it to
  that: it remembers the size from before the change and restores it if a later frame has inflated
  it. Growth only, and only for a second afterwards — a window you resize yourself is never fought.

  ⚠The underlying fault is still upstream and unfixed; this corrects the result rather than the
  cause. On the run that produced these numbers the window reached 13037 pixels **without crashing**,
  which is last release's headroom fix doing its job.

- **The monitor-drag crash: the ceiling it hit was ours** (beta.61–63). Three crash reports, all the
  same shape — dragging between screens of different scaling runs a window-growth bug, the window
  reaches a size the graphics device won't make a drawing surface for (**9374**, then **11441**
  pixels wide), and Fractadyne dies.

  The limit they hit was **8192**, and that was a constant in Fractadyne's own startup code. The
  graphics card in question reports **32768** — four times as much. It now asks for what the
  hardware actually offers, so every window in those reports would have fitted comfortably.

  ⚠**This is headroom, not a cure.** The growth is unbounded and still the open upstream issue; a
  long enough session can still outrun any ceiling. Two attempts to catch it further downstream were
  tried and reverted, because both made things worse rather than better: letting the app carry on
  past the refusal left it drawing at the wrong size and crashing harder a frame later, and asking
  the window manager to cap the window is simply not honored on the code path that changes a
  window's monitor.

  Alongside it, **window size and display scale are now recorded whenever they change**, so the next
  such report shows how the window got that big rather than only where it ended up — the three so
  far could not say. And `FRACTADYNE_NO_MIN_SIZE=1` switches off the minimum-window-size constraint,
  which is the last untested suspect that belongs to Fractadyne rather than upstream.

- **Two narrow-window layout faults** (beta.60). At some widths a toolbar button was **clipped at
  the window edge instead of wrapping** to the second row — the Julia, dual-view, click-to-zoom and
  auto-zoom buttons, which are the four that gray themselves out. Each was wrapped in a nested
  layout that the row placed as a single unit, so it could not participate in the wrapping going on
  around it. They are plain widgets in that row now and wrap with everything else.

  And **the minimap could cover the status bar**. It was pinned a fixed distance above the bottom of
  the window, but the status bar wraps to two lines when the window is narrow and is then taller
  than that distance. It now clears whatever the bottom of the window actually holds, so it cannot
  drift out of step again.

  The two only meet when the window is narrow *and* the minimap is on, which no test did — the
  resize steps ran with it off and the minimap step runs wide. The resize steps turn it on now.

- **Every dialog now has a named way out, and its buttons are where you expect** (beta.59). A sweep
  of all 21 windows. Action rows are right-aligned at the bottom, through one shared helper rather
  than by hand, so **Running benchmark…** puts its Cancel where every other dialog puts its actions,
  and **Benchmark results** lines up Copy · Save… · Run again… · Close — with Save… carrying an icon
  like every other save in the app.

  **Help, Gallery, Diagnostics, Report an issue, Bookmarks, Benchmark results, Share location and
  Faster deep zoom had no way to close them but the title-bar ✕.** They all have a Close now. The ✕
  is a window-manager affordance, not a statement of intent — the word is what tells you whether
  closing abandons anything. **Export image**'s row was left-aligned and is now right-aligned like
  the rest.

- **The Benchmark window stops stretching to fill the app** (beta.58). It opened at its natural size
  and then grew until it spanned the whole window, leaving Run and Cancel stranded in the middle of
  a field of empty space. The bottom action row was claiming all the height left in the window and
  centering the buttons inside it; the window then grew to contain the claim, which made the next
  frame's claim larger still.

  All four of the app's action rows were written that way — Benchmark was simply the one with little
  enough content for the feedback to run away, so the other three were latent. They now share one
  helper that pins the row to a single row's height.

  Fixing it exposed a second fault the growth had been hiding: the sentence describing what Run will
  do sat *below* the buttons. It now sits with the settings it summarizes, and the actions are last,
  as every other dialog has them.

- **The Performance panel is off until you ask for it** (beta.57). It was expanded at the bottom of
  the control panel on every launch, and its readouts — `mode perturb df32`, `precision 84 bit`,
  `orbit len 12833`, `SA skip 8` — are diagnostics. To someone who has just opened a fractal viewer
  they don't read as "healthy", they read as an error report nobody explained. It was also the
  largest open block on the panel, sitting where the eye lands last.

  It now starts off, and **your answer is remembered**: turn it on from the toolbar button or
  View ▸ Performance panel and it stays on. That matters more than it sounds — the toggle never used
  to persist at all, so anyone who turned it off got it back at the next launch. `--perf` and
  `--no-perf` still override for a single run without changing what you prefer.

  A side benefit: the panel gated a repeating repaint to refresh those numbers, which is why an idle
  deep view never quite idled. With it off, it does.

  The other sections are unchanged — Navigate, Coloring and Quality stay open; Effects, Overlays,
  Advanced and About stay collapsed.

- **Closing the terminal window is no longer reported as a crash** (beta.56). Fractadyne arms a
  marker while the GUI runs and disarms it on a clean exit; anything that skips the disarm is
  reported on the next launch with *"Fractadyne didn't shut down cleanly"* and a saved report. That
  backstop is right for the deaths nothing else can see, but the console window hosting the app is
  something you close **on purpose**, and it was landing in the same bucket. Being told it crashed
  every time you close a window is how you learn to ignore the message that matters.

  Windows announces a console close before terminating the process, so that announcement is now
  handled: Ctrl+C, Ctrl+Break, closing the window, logoff and shutdown all disarm the marker and
  record what actually happened instead. **A hard kill still reports** — Task Manager's End Task and
  `Stop-Process -Force` deliver no announcement at all, so the marker survives and the next launch
  says so, which is the honest answer in that case.

- **The console output is opt-in** (beta.55). The `[fd-…]` diagnostic lines are useful, and they
  were printed at everyone whether they wanted them or not. They are now **on whenever Fractadyne is
  given any argument** — so every headless render, harness and validation script keeps exactly the
  output it had — and **off for a bare launch of the GUI**, which nobody asked to have narrated.

  Three ways to turn them on: the **`--console`** flag (`--no-console` forces the other way), the
  **`FRACTADYNE_CONSOLE`** environment variable (`0` off, anything else on), and a checkbox in
  **Tools ▸ Diagnostics** that takes effect immediately. Setting `FRACTADYNE_TRACE` switches the
  console on by itself — a trace nobody can see is not a trace.

  **Nothing is recorded any differently.** The log file still gets every line, so Help ▸ Show recent
  log, the crash report's tail and anything you attach to an issue are unchanged; the gate decides
  who is *told*, never what is *kept*. A panic always reaches the console.

- **Menu sections look like sections** (beta.54). File ▸ Settings set its four headings —
  Frame-rate cap, UI scale, Theme, Updates — in the same font, weight and color as their own
  options, flush at the same margin. A heading that matches the rows below it is not a heading, it
  is the first row, and the only thing grouping *60 FPS* with *Frame-rate cap* rather than with
  *80%* was a separator line. Headings are now dimmed and a size smaller, and their options are
  indented under them. Written down as `UI-DESIGN.md` §8.3 so the next section inherits it.

- **Rotating over and over no longer inflates the gradient** (beta.53). Each rotation cuts a new
  boundary in at the seam, and nothing removed the previous one: ten separate rotations took a
  3-segment gradient to **12**, growing without bound until the editor started refusing stops you
  never added. A rotation now dissolves the cut the last one left — but only after building the
  merged segment and proving, by sampling it against the two it replaces, that nothing moves. A
  boundary carrying a color edge or joining two different curves is content and always survives,
  and a stop you placed yourself is never a candidate.

- **The ring says it turns, and the seam stops posing as a stuck stop** (beta.52). Two follow-ups to
  rotation, both reported.

  The ring drew a stop marker at 12 o'clock that never moved, which read as "the first stop doesn't
  rotate". Every stop you place *does* rotate; that marker was two overlapping triangles — the first
  and last stops sit at 0.0 and 1.0, which on a ring are the same angle — and the seam boundary is
  structural, so rotating cuts a fresh one in underneath them. The ring now draws the seam **once**:
  hollow and dimmed when it carries no color edge (it is a place, not a color), and as a **split
  marker** when it does, one half showing the color arriving and the other the color leaving. A
  hard edge at the seam is the defect the ring view exists to reveal, so the marker states it.

  Rotation also had no affordance. A curved arrow now sits in the ring's hole, and both views show a
  grab cursor over the part that turns.

- **Drag to rotate the gradient** (beta.51). Grab the ring anywhere but a marker and it spins;
  grab the bar's strip and it slides, with what leaves one end returning at the other. A palette is
  cycled, so *where the seam falls* is a real choice — and until now the only way to make it was to
  drag every stop individually, which is not the same edit and cannot be done evenly.

  This rotates the **gradient**, not the view: it saves with the gradient, exports to `.ggr`, and
  survives a restart. (The Offset slider remains the separate, non-destructive render-time knob, and
  stacks on top.) It is exact for ordinary gradients; only a curved segment the new seam happens to
  cut through is approximated, and the segment count grows by at most one per rotation — none at all
  when the seam lands on an existing stop.

  Fixed alongside it: a rotation left a sub-pixel sliver uncovered at each end, showing as a hairline
  of the wrong color exactly at the seam. That defect was also reaching **`.ugr` imports**, which
  have been applying Ultra Fractal's `rotation=` through the same code all along.

- **Saved gradients are palettes** (beta.50). A gradient you saved now appears under **Color ▸
  Palette** and in the Controls panel's Palette dropdown, beside Ember, Ice, Nebula and Grayscale —
  one click to apply. Until now the library was reachable only from inside the gradient editor, so
  using a gradient you had already saved meant opening a modal editor to pick a color scheme, while
  the four built-in presets sat one click away in the menu. Saving a gradient is the act of saying
  "I want this again"; the menu is where "again" happens.

  Every row draws the gradient it names, presets included — a name like "test3" says nothing about
  what it looks like. The Palette dropdown now shows the gradient's **name** rather than the word
  "Custom", and the check mark follows the segments rather than the name, so it disappears the
  moment you edit a saved gradient instead of claiming the saved one is still on screen.

- **The editor speaks the picker's language** (beta.49). Both ends of the selected segment now show
  all three notations — hex, 0–255 and 0–1 — as the color picker does, instead of hex alone. The
  editor was quietly teaching that a color *is* a hex string while the picker it opens teaches
  three; two dialogs onto the same color should not disagree about what a color looks like.

  Curve, Space and the ease preset (or the midpoint, when the segment is not a Bézier) now share a
  single row above the canvas. They were three stacked rows for what is one decision about one
  segment, and stacking them pushed the curve down toward the clipping the previous release fixed.

- **OK and Cancel stay reachable on a short screen** (beta.48). The gradient editor's contents now
  scroll and its buttons do not: on a display too short for the whole window, the bottom was simply
  clipped away, taking OK and Cancel with it. A dialog whose commit you cannot reach is worse than
  one that is cramped.

  The segment's Curve, Space and Ease controls have moved **above** the curve editor, which now
  spans the full width of the window — they were side by side, which left the curve a narrow
  square and squeezed the two end colors beneath it. The ends now sit at the two ends of
  something the width of the gradient.

- **The picker's values are a table, and it has its own eyedropper** (beta.47). R, G and B are
  column headers once at the top, with a row per notation underneath, so the same channel lines up
  across 0–255, 0–1 and hex. Hex reads as three aligned bytes and collapses to a single
  `#rrggbb` field the moment you click it to type — a value that is read per-channel but typed as
  one token.

  A **Pick** button in the picker samples a color from anywhere on screen straight into it,
  without going back out to the stop row. The picker stays open, so what it takes can still be
  judged and canceled.

- **The color picker shows all three notations at once** (beta.46). 0–255, 0–1 and hex are on
  screen together and every one of them is editable, so there is no mode to be in the wrong one
  of. A large patch of the chosen color sits at the top, and the popup is now only as wide as its
  contents — it had been stretching to the width of the panel behind it.

- **A color picker that speaks plainly** (beta.45). The picker now offers **Range 0–255**,
  **Range 0–1** and **Hex**, and closes with **OK** or **Cancel** - Cancel putting back the color
  it opened with, so a color you were only trying costs nothing.

  The stock picker labeled its two numeric modes `U8` and `F`, which are the internal names for
  "gamma byte" and "linear float": precise, and meaningless unless you have read the toolkit's
  source. It also had no hex field, while the gradient editor around it speaks hex throughout, and
  no way to back out of a color.

- **Fixed: narrow segments were missing from the segment list** (beta.44). The row of segment
  curves gave each segment a share of the width proportional to how much of the gradient it
  covered - so a segment spanning 0.000 to 0.001 got half a pixel. It could not be seen, numbered
  or clicked: the list appeared to start at segment 3, and the first two were selectable only if
  they already were. Every segment now gets an equal cell.

  The row is a LIST of segments, not a map of the gradient - position is already shown by the bar,
  by the markers on it, and by the bracket marking the selected span.

- **The start and end colors sit at the start and the end** (beta.43), under the curve view whose
  width IS the selected segment - flanking the strip of that segment's own colors. They were a
  row to the RIGHT of it, so "start" and "end" were both to the right of the thing they were the
  ends of.

  **Segments and the selected stop now carry their numbers** on the picture: each ribbon cell shows
  its segment number, and the selected marker shows its stop number, so "Segment 2 of 5" and
  "Stop 2 of 6" can be found without counting.

  **Fixed: a single click in the editor appeared to do nothing.** Every edit here is applied after
  the gradient has already been drawn that frame, and a lone click - the Seamless checkbox, an ease
  preset, Center, the curve and space pickers - had no reason to schedule another one. The change
  landed and the picture did not move until something else happened to cause a repaint. Dragging
  never showed it, because a drag repaints continuously.

- **A segment shows both of its colors** (beta.42). The segment panel now has an **Ends** row
  with the color at each end of the selected segment - swatch and hex, both editable. Previously
  there was one color on screen and it was often neither end of the segment you were looking at:
  selecting a segment never moved the stop selection, so the panel could read "Segment 3 of 10 ·
  0.001→0.150" above a color belonging to stop 1. Selecting a segment now selects its own start,
  so the two halves of the panel always describe the same place.

  Editing either end still keeps the join with the neighboring segment closed - the two segments
  meeting at a stop share that color. Gradients CAN carry a hard edge there (an imported one
  may), but opening one stays a deliberate act rather than a side effect of recoloring.

- **The gradient shows which segment you are editing** (beta.41). Selecting a segment now marks
  its span on the gradient itself: a bracket under it in the bar view, an arc across its sector in
  the ring view, with ticks closing both ends. The segment controls said "Segment 2 of 5 ·
  0.150→0.400" and left you to work out where that was.

- **Every segment is editable the moment you select it** (beta.40). Opening the gradient editor
  now converts plain linear segments to unbent Bezier curves, so each one already has two
  draggable control points instead of needing to be converted first. It looks and renders exactly
  the same until you actually move a handle.

  ⚠Segments whose midpoint has been moved off center are left as they were: that shape has a kink
  in it, which no Bezier curve can follow, and quietly reshaping someone's segment would be worse
  than leaving the extra step in. Those still convert on request, and say how close the fit is.

- **Save a gradient to a file, force it seamless, and see the seam** (beta.39).
  **Save .ggr…** writes the current gradient to a GIMP gradient file - openable in GIMP, Krita and
  Inkscape as well as back in here, with its midpoints, blend curves and color spaces intact. If
  any segment uses a Bezier curve, which the format cannot express, it says so rather than
  flattening in silence.

  **Seamless (end matches start)** holds the last stop's color equal to the first, so a cycled
  palette has no hard edge where it wraps - and when it is off, the editor says when the ends
  differ. In the ring view the seam mark at twelve o'clock no longer draws THROUGH the color: it
  is two small ticks either side, so the join it points at is actually visible.

  Copy, Paste and Import buttons gained their standard icons, and the curve list now leads with
  **Bezier** - the one you can shape - ahead of the five named presets.

- **Green checks, red crosses, right-aligned** (beta.38). Confirm buttons carry a green check and
  cancel buttons a red X, across every dialog, and the action rows sit at the bottom right.

  ⚠The colors are not the ones this project's own design tokens specified. Those (`#5BBF7A`
  green, `#E0584B` red) look right on a panel and fail on a BUTTON: against the pressed-button
  fill the red measures 2.43:1, below even the floor for "must be told apart". A check mark that
  vanishes when you press the button is worse than no check mark, so both colors were re-picked
  by measuring every surface either theme draws a widget on, and a test now holds them there.

  ⭐The green and the red are almost the same LIGHTNESS - 1.04:1 in the light theme - so to a
  red-green color-blind reader they are the same mark. The color is redundant reinforcement
  only; the check and the cross are different SHAPES, and that is what carries the meaning.

- **Every dialog now has a consistent way to accept or back out** (beta.37). The gradient editor
  gains an **OK** button - previously the only labeled way out was Cancel, which reverts, so
  keeping your work meant clicking the window's X and hoping. Its OK and Cancel have also moved to
  the bottom of the window, where they were previously buried above the paste box and the hints.

  Export image, Render tour and Go to location gained a **Cancel**; each could change something and
  offered no named way not to. Every dialog's actions are now last in the window, affirmative
  first, Cancel second. Windows that only show you something - Help, Gallery, Bookmarks,
  Diagnostics, benchmark results - are still closed with the title-bar X, since there is nothing
  there to abandon.

  Two deliberate exceptions, both recorded in `UI-DESIGN.md` §8.2: **Reset application state keeps
  Cancel on the left**, because making it match would move the button that deletes all your saved
  data into the position the eye reaches first; and **Go to location** keeps its Go beside the
  coordinate fields it acts on rather than below the feature-finder underneath it.

- **A button-icon standard, applied across the app** (beta.36). The affirmative half of every
  confirm/cancel pair now carries a check mark - Run, Apply, Go, Export, Render, Solve & jump -
  so a dialog's yes and no are recognizable before either is read. Copy, Save and Refresh buttons
  carry their own icons, and the two clipboard emoji left in the Help window are gone: they came
  from a different font and never matched the rest of the set.

  Most buttons deliberately stay plain. An icon on every button marks nothing, so the rule is by
  role and is written down in `UI-DESIGN.md` §8.1. One exception is worth stating: **destructive
  confirmations do not get a check.** A tick reads as endorsement, and *Reset everything*
  permanently deletes your bookmarks and session - it keeps its red fill, which is the marking
  that actually belongs on it.

- **Icons for the dropper, the two gradient views, and every Cancel** (beta.35). The eyedropper
  button now carries a pipette, the Bar and Ring view toggles carry a bar and a ring, and every
  Cancel or Close button in the application carries the same X, so the way out of a dialog looks
  the same everywhere.

  While picking, the pointer becomes a pipette **inside the Fractadyne window**. Outside it the
  cursor belongs to whichever application you are hovering over and cannot be changed without
  replacing the desktop-wide cursor, which would stay broken if Fractadyne stopped unexpectedly;
  there it stays a crosshair.

- **An eyedropper that reaches the whole screen** (beta.34). Next to the selected stop's color
  there is now a **Pick** button: press it, move the pointer to any color **anywhere on your
  desktop** — a photograph, another fractal program, a palette on a web page — and click to take it.
  A banner shows the color under the cursor as you move, and Esc cancels. Restricting a dropper to
  the application's own window would make it a novelty; the colors worth stealing are somewhere
  else.

  ⚠**Windows only.** Reading a pixel from another application needs a platform screen-capture API;
  the Windows build has one, X11 would need an extra dependency, and Wayland deliberately forbids it
  without a permission portal. On other platforms the button is disabled and says why rather than
  quietly doing nothing.

- **Curve control points you can drag in both directions, and color values beside every swatch**
  (beta.33). A segment's blend can now be a **Bézier** curve with **two control points that move in
  x and y**, so you shape the curve directly instead of nudging a midpoint along one axis. Presets
  (Linear / In / Out / In-out) write the control points, and the curve may swing outside the 0–1
  band — the color is clamped, not the curve. Picking Bézier **fits the curve that is already
  there** rather than resetting it, and the picker says how close the fit is: exact for Linear and
  Curved, within 0.003 for Sine, and about 0.14 for the two spherical blends, whose vertical
  tangent no curve of this kind can reproduce.

  A midpoint is a one-dimensional thing by definition — it says *when* the blend reaches halfway —
  which is why it only ever moved horizontally, and why it stopped dead at the ends of its range.
  Bézier segments have no midpoint control at all, since their handles already say the same thing.

  **Color swatches now show their values.** The selected stop has an editable `#rrggbb` field and
  its 0–255 triple beside it, so you can read a color out of a gradient and type an exact one back
  in; the duotone/binary swatches show theirs underneath. Existing gradients are untouched — every
  preset, import and saved session renders exactly as before.

- **The ring view gets its own add and remove controls** (beta.32). Adding and removing stops in the
  ring was possible but invisible — a double-click and a right-click, with nothing on screen to
  suggest either, so the ring was a view you could rearrange but not build in. It now has the same
  affordances as the bar: an **outer track** you click at whatever point you want the new stop, and
  a **⊕ / ⊖ pair in the middle of the ring** for "add one in the widest gap" and "remove the
  selected stop". The middle of a ring is the one place on it that isn't a position, which is why
  the buttons live there.

- **A ring view, an add line, and a saved gradient library** (beta.31). The gradient editor gains a
  **Ring** view: a palette is *cycled*, so it is really a circle, and the ring is the only place the
  **seam** — the join the renderer crosses on every sweep — can be seen at all. A gradient that
  looks fine end-to-end on a bar can have a hard edge there. Stops drag round the ring exactly as
  they slide along the bar.

  Above the bar there is now a **line you can click anywhere to add a stop at that point**, with a
  **+** at its end for "somewhere sensible", and a **−** under the selected stop to remove it.
  Gradients can be **named and saved** to a library that persists between sessions, keeping their
  curves, midpoints and color spaces intact; **Cancel** discards everything done since the editor
  was opened. (Closing the window with ✕ keeps your changes — only Cancel reverts.)

  **Fixed: dragging a stop sometimes did nothing.** The editor decided which marker you had grabbed
  *after* the pointer had already started moving, so a quick drag could pick up the neighboring
  stop — or, on a gradient with few stops, nothing at all, leaving the marker sitting still.

- **The gradient editor is rebuilt around a selection** (beta.30). The gradient bar now carries
  **draggable stop markers**, and under it a **ribbon** shows one cell per segment with that
  segment's actual blend curve drawn in it. Click either to select; the selected segment gets a
  large curve view with a draggable midpoint and a strip of its own colors beneath it, and the
  selected stop gets a color swatch, a typed position and a nudge. Drag a marker to move a stop,
  double-click the strip to add one, right-click a marker to remove it.

  The old editor listed every stop and every segment at once, so nothing on screen could be bigger
  than a 30x16 pixel thumbnail and the two lists could only be matched up by counting. The bar, the
  markers and the ribbon now share one horizontal axis, so a stop sits where the picture says it
  does. Hand-editable gradients go up to 32 stops (was 24), and the four palette import buttons move
  into a single **Import** menu. Nothing about how a gradient renders has changed.

- **The gradient editor can shape the blend between stops** (beta.29). Each segment of a custom
  gradient now has its own **curve** (linear, curved, sine, or either spherical), its own **color
  space** (RGB, or a sweep round the hue wheel in either direction), and its own **midpoint** - the
  point where the blend reaches halfway, which you can move without adding a stop. A small preview
  beside each row draws the actual curve.

  All three have been rendering correctly since beta.23 - but until now the only way to get one was
  to import a GIMP .ggr that somebody else had authored. Existing gradients are untouched: a plain
  linear RGB blend is still the default, and every preset, pasted palette and saved session renders
  exactly as before.

  One thing the editor now warns about: if a segment blends through hue and one end is black, white
  or gray, that end has no hue to start from, so the sweep begins at red and travels the whole
  color wheel. A black-to-red segment passes through green on the way. It is a legitimate effect
  and sometimes what you want, which is why it is a warning rather than a restriction.

- **The palette importers are now covered by the release self-test** (beta.28). `--selftest` grew
  three checks that render through an imported palette and measure the result, so the three ways
  an importer can be wrong while still looking plausible are caught automatically instead of by
  hand: a Fractint .map keeps its hard bands exactly, an Ultra Fractal .ugr gets red and blue the
  right way round, and a GIMP .ggr segment's color space really does sweep the hue wheel. Each
  one renders the same file twice with a single field changed, so a passing result cannot come
  from the picture happening to look right.

- **Adobe `.ase` swatch lists now import** (beta.27). Gradient editor -> **Import .ase...**, or
  `--palette-ase FILE`. A swatch list is just an ordered set of colors with no positions and no
  blending rules of its own, so they arrive evenly spaced and linearly blended - that spacing is a
  choice Fractadyne makes, not something the file says. RGB, grayscale and CMYK swatches are read.

  Two things it deliberately will not do. **LAB swatches are refused rather than converted**:
  turning LAB into screen colors needs a color profile the file does not carry, and a guessed
  one produces colors that look fine and are wrong. And a file mixing LAB with other swatches is
  refused too, rather than importing "the rest" and quietly leaving colors out.

  Worth flagging honestly: unlike the other importers, this one was written from the published
  format description rather than against a real file, because none was available. It is
  deliberately strict as a result - a file that disagrees with that understanding is rejected with
  a reason instead of loading plausible-looking wrong colors. If you have an .ase that Fractadyne
  refuses, that is worth reporting.

- **GIMP `.ggr` gradients now import, without losing anything** (beta.26). Gradient editor ->
  **Import .ggr...**, or `--palette-ggr FILE`. This is the richest of the palette formats and the
  one Fractadyne's own gradient model was designed around, so nothing is approximated on the way
  in: each segment keeps its own midpoint (where the blend reaches halfway, which is not
  necessarily the middle), its own blend curve (linear, curved, sine, or either spherical), and
  its own color space - RGB, or a sweep round the hue wheel in either direction.

  That last one is worth seeing: a segment that starts and ends on the same red, blended the long
  way round the hue wheel, becomes a full spectrum. Rendered side by side with the same file and
  only the color-space column changed, it is 810 distinct colors against 4.

  Because a .ggr holds more than a list of color stops can, an imported one is stored in full
  and the gradient editor says so rather than pretending to edit it: there is a "Convert to
  editable stops" button that tells you what it will discard first.

- **Ultra Fractal `.ugr` gradients now import** (beta.25). Gradient editor -> **Import .ugr...**,
  or `--palette-ugr FILE` on a command-line render. A .ugr file usually holds many named
  gradients rather than one, so importing shows you the list with a preview swatch beside each
  name and you pick; on the command line the first is used unless you name one with
  `--palette-ugr-name`, and the run tells you which it took. Unlike a .map these interpolate
  between their control points, and the file's own rotation setting is applied.

  The reason this needed care rather than a quick parser: Ultra Fractal stores each color as a
  single decimal number with the **red channel in the low byte** - the reverse of what you would
  guess. Reading it the obvious way swaps red and blue in every imported gradient and still looks
  like a perfectly plausible palette, so it is the kind of mistake that survives a review. There
  is a test that renders a pure-red and a pure-blue gradient through the whole pipeline and checks
  the pixels come out the right way round.

- **Fractint and Kalles Fraktaler `.map` palettes now import** (beta.24). Gradient editor ->
  **Import .map...**, or `--palette-map FILE` on a command-line render. A `.map` is a lookup
  table indexed by iteration count with no blending between its entries, and the hard color
  steps that produces are the classic Fractint look - so that is how it imports, with a **Hard
  bands** checkbox to blend the same colors into a smooth gradient instead if you prefer it.
  Checked end to end rather than by eye: a 16-entry file renders to exactly its 16 colors and
  nothing in between, while the same file with `--palette-map-smooth` gives 253 shades.

  One thing worth knowing about Fractint's own files: their color values are 6-bit, written out
  multiplied by four, so their white is **252 and not 255**. Fractadyne detects this, says so when
  it imports, and deliberately leaves the values alone - Fractint's own saved images carry the
  same 252, so 'correcting' them to 255 would make every side-by-side comparison wrong by about a
  percent.

- **The paste box no longer throws away everything past the eighth color** (beta.24). It used to
  sample your list down to eight stops because that is all the renderer could carry; it now keeps
  up to 256. The gradient editor shows per-stop rows for hand-editable palettes and a summary for
  a long imported one.

- **Palettes are now baked into a 1024-entry lookup table, and the eight-stop ceiling is gone**
  (beta.23). Every palette in the app - the built-in presets, the gradient editor, duotone and
  binary, the morphing random gradient - now goes through one representation: a list of gradient
  SEGMENTS, each with its own colors, midpoint, blend curve and color space, evaluated into a
  1024-entry table that the shader reads with a single lookup. Before this, a palette was at most
  eight color stops walked in the shader, which is not enough to hold a real palette file: the
  standard Fractint palette alone has 37 hard color jumps, so an eight-stop rendition of it was
  not a lower-fidelity version, it was a different palette. Segments can also be FLAT, which is
  how a Fractint `.map` keeps the hard bands that define its look instead of being smeared into a
  gradient. Nothing about the existing palettes changed visibly - measured across the 18 golden
  images, the largest difference is one 8-bit level on a fraction of a percent of pixels, and
  quadrupling the table size cuts even those by 11x, which is what says the difference is
  rounding and not a mistake. This is the groundwork for importing palettes from other
  applications (`.map`, `.ugr`, `.ggr`); see `design/palette-import.md`.

- **The gradient editor's preview bar now shows the color that will actually render** (beta.23).
  It was gamma-encoding the preview - a leftover from the same wrong assumption that made pasted
  palettes too dark - so every swatch looked markedly lighter than the pixels it stood for.

- **Pasted palettes now render as the colors you pasted** (beta.21). Paste `#808080` into the
  gradient editor and you got `#373737` back - every imported palette arrived one sRGB decode
  too dark. The import path converted colors to linear light, but the renderer writes palette
  values straight to the screen unconverted (deliberately - it is what makes the live view
  WYSIWYG), so the conversion was pure loss. The built-in presets were never affected, because
  they were tuned by eye against the live view in the first place; only imports, where you have
  an expectation about the color, showed it.

- **Palette lines like `168 168 168` import as one color again** (beta.21). Those three values
  are also three valid hex digits each, so a line of them was read as three separate `#114488`
  swatches - meaning any Fractint or Kalles Fraktaler `.map` line whose values all fall between
  100 and 255 was silently mangled, in the one external palette format the paste box already
  claimed to accept. Plain `R G B` triples now win over bare 3-digit hex shorthand; `f80` and a
  lone `128` still read as hex.

- **The accelerated (MPFR) build is now available for Linux too** (beta.19, shipped in
  beta.20). Deep-zoom
  reference orbits computed with MPFR/GMP are 2.5-6.4x faster than the pure-Rust library at
  that step, and until now that build was packaged for Windows only - even though CI has
  been compiling, testing and byte-identity-checking the MPFR backend on Linux all along.
  Releases now carry `fractadyne-vX.Y.Z-linux-x64-accelerated.tar.gz` beside the Windows
  zip, and Help -> Faster deep zoom offers the package for the platform you are actually
  running rather than always the Windows one. The Linux package links your system's GMP and
  MPFR (`libgmp10` / `libmpfr6`) instead of bundling them, which is the platform convention;
  everything else - byte-identical output, shared settings and sessions, the LGPL notices -
  matches the Windows package. One caveat worth knowing before you download it: this package
  needs a newer distribution than the standard Linux build (glibc 2.39+, so Ubuntu 24.04+ or
  Debian 13+, against the standard build's 2.35+), because the MPFR bindings require GMP 6.3.0
  and Ubuntu 22.04 ships 6.2.1. On an older system the standard download is the same program,
  only slower at building reference orbits.

- **Fractadyne now actually goes idle when you leave it alone** (beta.18). A settled view kept
  the GPU working forever: the frame-budget controller has a probe that forces a render when it
  cannot otherwise measure how long a frame takes, and on any view that comfortably fits its
  budget - the default opening view among them - the measurement it produced was one the
  controller's own rules discard as too small to be representative. So it stayed unmeasured, and
  probed again, every third frame, indefinitely: a real 37 ms GPU render of a picture that was
  already finished and on screen. The probe now runs only when its result could actually be
  used, and the performance panel's refresh - which was redrawing the word "idle" once a second
  forever - stands down on the same condition it uses to print that word. A fresh session used to
  still be rendering 25 seconds after launch; it now falls silent 1.4 seconds after boot and
  stays that way until you touch it. Anything genuinely happening - a settling view, an
  animation, a tour, a reference build - keeps drawing exactly as before.
  `FRACTADYNE_TRACE=idle` reports what is holding the app awake, if it ever happens again.

- **Coordinates now accept expressions with functions, constants, and powers** (beta.17;
  user-requested). Everywhere a coordinate is typed - the Go-to dialog, tour scripts,
  location files, `--center` - the evaluator now understands `sqrt`, `cbrt`, `root(x,n)`,
  the trig functions and their inverses (radians), `ln`/`log`/`exp`, `abs`, powers (`^`),
  and the constants `pi`, `e`, `tau`, `phi`, alongside the existing exact rationals. This
  covers polar-form entry directly: `-0.5 + 0.25*cos(pi/4)`. Everything evaluates in
  arbitrary precision matched to the target zoom, so an expression typed at 1e50x carries
  the digits that depth needs. Ambiguous or hostile input stays refused rather than
  guessed at: fractional powers of negatives, complex arguments to real functions, and
  absurd-magnitude trig arguments are parse errors.

- **The dual-view Julia no longer goes blurry (or flat) after the app sits in the
  background** (beta.16; user-reported). Windows throttles an occluded window's frame
  presentation to about once a second, and the renderer's wall-clock cost tracking read
  those waits as GPU cost: overnight it squeezed the frame budget and the chunked-render
  allowances down to their floors, so the next interaction rendered the Julia pane through
  a crawl of tiny passes at reduced resolution - the blur - while the log filled with
  lethal-band warnings for an idle GPU. The controller now detects presentation throttling
  (frames that submitted no new work yet still took long measured the compositor, not the
  queue) and freezes its wall-clock judgments while it lasts, instead of acting on them.
  Budgets stay healthy in the background and the pane renders sharp immediately on return.

- **A wrongly held palette mapping now heals itself** (beta.15; user-reported at an e10000
  Misiurewicz jump). "Normalize deep colors" decides its mapping once per view and holds it
  while the view refines - but a reading drained at the moment of a jump can belong to the
  previous view, and a wrong adopted range was held forever. Under the log color scale that
  rendered the whole frame one flat color (a shallow range's logarithm is constant across a
  deep view's narrow escape band); without log it merely aliased, which is why unchecking
  the box seemed to fix it. A held mapping is now defeasible: a whole-frame reading disjoint
  from the held window re-adopts immediately, so the palette recovers within one frame
  instead of freezing until the next view change.

- **New: the Misiurewicz explorer** (beta.14, Navigate menu). A gallery of Misiurewicz
  points - the curated points-of-interest plus dozens found by a seeded Newton sweep of the
  small preperiod/period types - each with a live-rendered thumbnail and its multiplier
  readout: how many octaves of zoom before the view repeats itself, and how many degrees it
  twists per repeat (the two numbers that say what diving there will look like, before you
  go). Pick a point, name a depth, and Solve & jump Newton-solves that exact point to the
  precision the depth needs and takes you straight there - any depth the solver reaches,
  the same machinery as the Go-to feature finder. Points are stored as exact coordinates,
  not (k,p) labels: the pair names an equation with exponentially many roots, and the
  coordinate is what picks yours. Roots whose cycle is attracting (hyperbolic centers -
  they satisfy the same equation) are filtered out; a Misiurewicz point repels.

- **The UI validation harness no longer captures mid-refinement frames under machine load**
  (beta.13, developer-facing). A capture could land in the one-frame gap between
  supersampling stages - both grid-pending flags read false there - and score a sharp frame
  against a mid-ramp one, failing a check that nothing in the render pipeline had broken.
  Captures now wait for the AA ramp to reach target quality and for the pipeline to hold
  quiet for 350 ms; the check's threshold is unchanged.

- **The accelerated (MPFR) build now leads Fraktaler-3 at the e4000 benchmark location**
  (beta.12). The series-approximation coefficient walk - the last reference-build stage
  hardwired to astro-float on both builds - now dispatches through the bignum backend like
  the orbit and the reference pick before it: measured at 2.37e4000x, SA 47.5 s -> 13.6 s
  and the whole render 82.2 s -> 47.5 s against Fraktaler-3's 60.3 s (a per-configuration
  result at one location, not a general claim). The standard build is untouched - the astro
  walk is kept verbatim and the MPFR twin mirrors it operation for operation, held to it by
  a 1,152-case bit-identity matrix; renders are byte-identical across backends, as before.

- **Glitch-corrected output is now deterministic: the correction loop is bounded in work,
  not wall time** (beta.11). The corrector's 120 s wall-clock deadline cut the pass loop at a
  load-dependent point - two runs of the same binary at e4000 differed by 3-101 bytes - and
  never covered the reference build in front of the loop at all (387 s at e4000, spent before
  the clock started). Both are replaced by a work budget priced at admission: reference builds
  (the front one included) in steps-times-bits-squared, correction passes in nominal GPU steps,
  so a build or pass that cannot fit never starts and the cut point depends only on the
  request. A new selftest check runs the same corrected render twice under a deliberately
  binding budget and requires bit-identical buffers with the cut at the same pass; an
  end-to-end double render with correction fully engaged (64 references) compares identical
  to the pixel. Shallow and normal corrections are orders of magnitude under the budgets and
  behave exactly as before.

- **The Go-to solve timer no longer makes the line bounce** (beta.10, user-reported) - the
  elapsed seconds in "Solving..." rendered in the proportional face, so the text shifted
  as digits ticked. The number is now monospace, right-aligned in a reserved width; the
  spinner, number, and explanation all hold still while a deep solve counts.

- **The live normalized palette no longer re-maps while a view settles** (beta.9 - the live
  half of beta.8's fix; user-reported). As a deep view refined, every supersampling stage,
  settle tile and chunked-walk refresh fed a new escape-range reading into the mapping EMA,
  so the colors shifted under you - re-mapped, not sharpened. The mapping is now DECIDED
  ONCE per view and held: motion still glides on the EMA, the first settled reading of a new
  view adopts the whole-frame range outright (what the offline keyframe anchors measure),
  and every further reading at the same view is discarded until the view itself changes
  (pan, zoom, or an iteration-budget raise - which extends real escapes and honestly
  re-decides). Verified live: a traced windowed dive shows motion chasing, settled views
  adopting once, and refinement readings held (13/2/10); the grand-tour livetest is
  drift-free against the existing blessed baseline.

- **A normalized tour's palette no longer depends on render order** (beta.8) — the
  `normalize` mapping was smoothed frame-to-frame in RENDER order, so the same script
  produced a different video under `--order progressive` (measured: 5 of 6 frames differed,
  up to 247/255 over 97% of pixels), `--resume` restarted the smoothing cold mid-video, and
  a sharded render seamed at every boundary. The range is now TIME-KEYED: measured once at
  each keyframe's view (fixed small resolution, the keyframe's own iteration budget) and
  interpolated along the tour's own time axis, so a frame's mapping is a function of the
  tour alone - sequential, progressive, and a resumed render now produce byte-identical
  frames (verified: maxΔ 0.000000 across all three on every frame). Also: the mapping is
  output-size-independent (a 720p preview shares the 4K final's palette), an all-interior
  frame mid-tour keeps the sequence's mapping instead of silently rendering un-normalized
  for one frame, and the progressive+normalize warning is lifted. Single-image
  `--render --normalize` output is byte-identical to before. (The LIVE view's
  settle-time mapping stability is a separate open item.)

- **Deep feature jumps warn before rendering a flat frame** (beta.7) — the Go-to solver
  reaches depths (to ~1e60000) where a fixed iteration count cannot resolve anything: at
  ~1e2000 a 200,000-iteration view is solid black (every pixel still unescaped) while the
  coordinate underneath is perfectly correct, which reads as a bug after a long wait. The
  dialog now warns LIVE under the zoom field as a deep target is typed, and the jump toast
  repeats it, naming the fixed count and the depth-typical one (the auto-iteration
  appetite). Auto-iteration never warns - its budget follows the jump like a hand zoom.
  The threshold is anchored to measurements (e500 resolves at 200k; e2000 is black at 200k,
  fine at 1M) and engages only past ~1e150, so ordinary shallow settings are never nagged.
  An explicit count is still honored verbatim - the app warns, it does not override.

- **"Find minibrot" works past 1e305x** (beta.6) — the nucleus finder took a linear `f64`
  magnification, so the Go-to dialog's minibrot half stopped where the Misiurewicz half now
  reaches e60000: the view span underflowed, the runaway rejection silently disabled
  (0.0 > 0.0), and the period verification's tolerance hit exactly 0.0 - every genuine
  nucleus then failed to verify and the finder answered "none" past ~1e305x. It now takes
  the magnification as a log2 with every internal comparison in log space (the same
  conversion the Misiurewicz solver got), so depth is bounded by the iteration budget, not
  the number format. `--find-minibrot` drops its "past the f64 magnification range"
  refusal. Pinned by a new outcome test: a solve at ~1e2000 must be accurate at that scale
  (Newton-step residual < 2^-6000, vs the shallow answer's ~2^-40s) with the fundamental
  period intact.

- **The Misiurewicz finder reports the canonical pre-period** (beta.5) — auto-detect filled
  the dialog with an inflated k: once an orbit is pre-periodic at k it is pre-periodic at
  every k' > k, and the scale-aware ranking rightly prefers the index whose derivative
  matches the view - so a 283,353x spiral showed (95,1) for the point canonically known as
  (16,1), the number drifting with the pre-filter threshold. The period was already reduced
  to its fundamental; the symmetric pre-period reduction now walks k back to the first index
  whose RELATIVE near-return (separation over local derivative - constant along a true
  pre-periodic tail) matches the winner's own, so it can only find an earlier entry of the
  same cycle, never a different point. Navigation was never affected (every inflated pair
  Newton-solves to the same coordinates); the displayed number is now canonical. An
  absolute-slack reduction was tried first and over-reduced deep views to pairs that do not
  even converge - the gate test caught it; the relative criterion is pinned by a new
  antenna-tip regression ((31,1) -> (2,1)). Discovery en route: the e4001 organizing point's
  canonical pre-period is ~3,990; the "~438,732" recorded in beta.4 is its scale-matched
  near-return index (both solve to the same point within 2^-95 view-widths).

- **Internal: documentation brought current** — a staleness audit against the code fixed:
  the corpus is 38 locations to ~6.1e1105x (docs said 20 and 4.6e1105x; README even
  disagreed with itself), the self-test is ~170 checks + 18 goldens (docs said ~140/116/113
  checks and 17 goldens in various places), the bench matrix is 28 segments (was "22"),
  `ARCHITECTURE.md` gains the frame-cost controller (tiled settle / chunked walk / present
  gate) it never described plus the six missing harness modules and a fresh version stamp,
  `design/render-pipeline.md` records the staged `build_params` and marks its hold-e72
  "unusable gate" warning RESOLVED (beta.98; re-verified 2026-09-02), the `main.rs` crate
  doc describes the reorganized layout, and `rustfmt.toml` no longer points at the archived
  REFACTOR-PLAN.md. Deliberately untouched: `DESIGN.md`/`UI-DESIGN.md` (self-described
  historical intent), `TOURS.md` (generated, test-enforced), `THIRD-PARTY-NOTICES.md`
  (generated at release), and dated measurements inside design notes.

- **Internal: files reorganized for first-read comprehension** — `main.rs` now opens with
  `fn main` (it sat at line 1,531 behind ~1,400 lines of helpers), its top-level items are
  grouped under banner sections (entry, render regimes, coloring, readouts, locations,
  export/gallery, issue reporting, UI geometry, app-state types), and the 87-method
  `impl FractadyneApp` is split into ten topical impl blocks with `update()` last.
  `RenderMode` and other types are reunited with their impls. `render.rs`'s giant impl
  becomes seven bannered impls (reference pipeline / export requests / corrected renders /
  settle / `build_params` + stages, the stage structs seated beside their methods);
  `scripting.rs`'s Caption/encode clusters untangled. Every move is a pure item relocation
  proven by parse-tiling; the ordering convention is documented in `CONTRIBUTING.md`.
  The reorganization commit is listed in `.git-blame-ignore-revs` (GitHub honors it), so
  blame still reaches each line's real author. Gates: suite 331; selftest 168/168 +
  goldens 18/18; bench-matrix/profile signatures identical.

- **Internal: the app struct and the frame builder untangled** — `FractadyneApp`'s 52
  CLI/harness-mode fields (selftest/profile/frametest/benchmark/render-and-exit/dev-harness
  drivers) now live in six structs in `cli.rs`, so the app struct is 83 fields of interactive
  state; `update()`'s harness hooks and CLI-mode ladder moved to `cli.rs` beside them
  (930 → ~620 lines). `build_params` — grown to 2,636 lines — sheds four stages moved
  verbatim behind typed interfaces (`bp_frame_budget`, `bp_chunk_tiling`, `bp_present_gate`,
  `bp_finish_params`) and is 1,663 lines; the reference-acquisition and path-assembly cores
  remain for a future pass. Verified behavior- and performance-neutral: workspace suite 331;
  selftest 168/168 + goldens 18/18; `--livetest` grand tour 24 checkpoints 0 drift;
  `--bench-matrix`/`--profile` deterministic signatures identical with timings inside the
  measured run-to-run noise floor. (`--motiontest` A2 flickered ~50% during verification —
  measured at the same rate on the unmodified build under the same desktop load, 5/9 vs 4/9
  passes, so it is a machine-state marginality of the gate, not an effect of this change;
  noted for the mode-2 motion investigation.)

- **Internal: the empty `fractadyne-render` stub crate is removed** — it held no code (a
  doc-comment lib.rs), nothing depended on it, and an empty placeholder is not needed to
  add the crate back when the render-orchestration refactor actually lands. The workspace
  is 6 crates; `ARCHITECTURE.md`/`README.md` updated (`DESIGN.md` keeps the original
  intent, unchanged). `THIRD-PARTY-NOTICES.md` is a generated release-time snapshot and
  loses its line at the next `cargo-about` regeneration.

- **Internal: unit tests moved out of the files they test** — 50 inline `#[cfg(test)]`
  modules (6,884 lines, 299 tests) now live in sibling files declared as
  `#[cfg(test)] mod name;` at their old positions (`render/*.rs` beside `render.rs`,
  `tests.rs` beside `main.rs`, …), so module files are mainline code end to end
  (`main.rs` 9,446 → 8,377 lines, `render.rs` 7,376 → 6,198, core `lib.rs` 1,375 → 85).
  No shipped code changed and the workspace suite is count-identical before and after
  (331 passing); the layout convention is documented in `CONTRIBUTING.md` and the
  `main.rs` crate doc.

- **The Misiurewicz finder reaches deep points instead of giving up at 20,000 iterations**
  (beta.4) — "Find near view" auto-detects the Misiurewicz `(k,p)` pair by walking the critical
  orbit for a near-return, but that walk was hard-capped at 20,000 iterations. At a 2.37e4001×
  spiral the organizing point sits at preperiod ~438,732 — ~22× past the cap — so the detector
  returned nothing and the dialog wrongly blamed your centering ("try centering closer to a
  spiral"). The walk is now bounded by a steps×bits² cost budget (like the series-approximation
  budget) rather than a flat cap, and the orbit's own escape usually stops it sooner. Reaching
  those depths also meant not storing the whole orbit (~1.5 GB at 450k steps × 13k bits) or
  collecting every near-return pair (17.5 million at that view): the ranking now streams during
  the walk, keeping only a small ring of recent orbit values, and is byte-identical to the old
  result at shallow depth (all existing detector tests unchanged). The failure message is now
  honest — a point may simply be deeper than the finder reaches at this view. Detection depth is
  budget-bounded (~e5000 in seconds-to-minutes); far deeper views remain out of practical reach.

- **Bookmarks added in dual view capture a real thumbnail again** (beta.3) - the thumbnail
  crops the central panel out of a window screenshot, but dual view returned from the panel
  draw before the crop rectangle was ever written, so a session that had been dual since
  launch kept the zeroed init and every bookmark saved an invisible 1x1 crop of the window's
  top-left chrome pixel (field report: the e38/e4000/e4001 bookmarks, added in dual view,
  against shallower ones added in single view). The rectangle is now set before the dual
  split - in dual view the thumbnail is the whole central area, both panes - and the crop
  falls back to the full window shot if the rectangle is ever degenerate again, pinned by
  unit tests and a dual-view probe in --uitest. Existing casualties self-heal: jumping to a
  bookmark whose thumbnail is missing or degenerate recaptures it once the render settles,
  guarded so any pan or zoom off the exact bookmarked view cancels the recapture, and the
  replaced thumbnail file is deleted rather than leaked.

- **The accelerated build's speed now reaches the reference pick** (beta.2) — the pick's
  bignum walks (candidate ranking, the deep walks, the recorded scoring orbit, trust
  fallbacks, the cliff-rescue passes) were hardcoded astro-float, so `--bignum rug` never
  reached the pick and the accelerated build's end-to-end win measured as little as 1.07×
  where the pick dominated. Every scoring walk now runs in the session's selected backend,
  exactly like the reference-orbit build: the standard build is the historical loop verbatim
  (bit-identical, corpus-pinned), the accelerated build gets an in-place MPFR kernel for
  Mandelbrot and the generic MPFR arm for the rest. A 720-case cross-backend matrix pins the
  walk lengths AND the recorded extended-range samples bitwise, which makes the elected
  reference backend-independent by composition. Also corrects the beta.1 outcome notes: the
  scoring walk was never "~2× the build's walk" (measured 68.6 vs 73.3 µs/step); the missing
  time was the center-rescue's own ~443k-step verification walk at e4000, which is
  load-bearing cliff protection and stays — and winner-orbit reuse across the `p + 128`
  boundary is documented as foreclosed in design/pick-redesign.md.

- **Reference-candidate scoring no longer walks sixteen full-precision orbits** — at extreme
  depth every candidate sits within half a view-span of the center (|Δc| ~ 1e-4000), so the
  deep-ranking phase's sixteen bignum walks to escape lengths differing by ±0.01% were near-pure
  duplication, and after the series-approximation budget they had become the LARGEST slice of a
  deep reference build (113.7 s of 333 s at 2.37e4000×). Phase 2 now walks ONE orbit — the first
  survivor's, recorded in extended range — and scores every other survivor by floatexp CPU
  perturbation against it (~ns per step instead of ~µs–ms at 13k bits), with the GPU shader's
  rebase policy. A perturbed score is only TRUSTED while it stays out of the drift-prone
  regime (a rebase makes the walk effectively 53-bit iteration, and the scorer's own oracle
  probes caught a survivor mis-scored at 0.6× its length that way): a candidate running more
  than a step-budgeted window past its first rebase falls back to a full bignum walk, so the
  drift-prone class gets the old engine's arithmetic by construction. The selection itself is
  unchanged: same candidate order, same tie-break, same early-break, and the original walk
  engine remains compiled — it still scores Julia views, non-polynomial formulas, and shallow
  views, and a new `--pickcheck` acceptance harness dual-runs both engines across a committed
  depth ladder (e17 → e4000) asserting they elect the SAME reference point. The `pick [live/export]:` trace line grows a
  `deep=perturb(scored=N rb=M)` tail when the new engine ran; corpus, goldens, and bench-matrix
  byte-comparisons transitively pin the pick as before.

## 0.2.40 (2026-08-29)

The first stable release since 0.2.36, rolling up the whole **0.2.37 – 0.2.40-beta.158**
run that was published as `v0.2.40-beta.N` pre-releases on the Beta update track. Grouped by
theme, newest first; per-version detail is in the git history.

Headline: deep zoom is substantially faster and substantially more correct than 0.2.36 - a
long sequence of deep-zoom correctness fixes, the chunked renderer, and an optional
accelerated build that computes reference orbits 2.5-6.4x faster again (Help -> Faster deep
zoom).

- **The benchmark now measures the deep-zoom path it was supposed to be measuring, and
  reports what it measured** — neither depth had ever reached it. Standard dived to 1e12×
  and rendered 20 direct and 40 df32 frames; Ultra ended at exactly 1e28×, the boundary
  where the deep floatexp path begins, and its last frame landed a hair below it — so it
  rendered 9 direct, 51 df32 and *zero* deep frames. BLA, which only runs on the deep path,
  had therefore never executed in a benchmark whose settings block reads "BLA on". Both
  depths now cross well past that boundary: Standard dives to 1e32× (8 / 44 / 8 frames
  across the three regimes) and Ultra to 1e48× (5 / 30 / 25), both on a 116-digit center
  taken from a real dive — the previous 33-digit location was not precise enough to render
  a meaningful deep frame at all. **Scores are not comparable with earlier releases**, which
  is why the report now names the dive site.

  Every report also breaks the dive down per regime — frames, average ms and share of time
  — so one averaged FPS no longer hides which regime is slow, and a regime the dive never
  entered is named with zero frames rather than quietly omitted.

- **`--res`, `--depth` and `--burnin` now fail on a value they cannot read** rather than
  falling back to a default. A mistyped preset used to run a different workload and print a
  full, plausible report.

- **Benchmark reports say which arbitrary-precision engine produced them** — an
  `arithmetic` line beside the version. The accelerated build is several times faster at
  building reference orbits, which is exactly what the report's CPU figure measures, so
  two results were not comparable without knowing which build made them.

- **Drag the minimap to move around** — the overview's "you are here" box can now be
  dragged, panning the view at its current zoom, and the wheel over the overview zooms in
  and out without moving. The mouse pointer is hidden while you drag, so it cannot cover
  the very box you are moving — the box following your hand is the feedback the pointer
  would have given, and it matters most with the large pointers an accessibility setting
  produces. Clicking still jumps to a region at home zoom. The three
  gestures keep different things on purpose — where you are, how close you are, or
  neither — so the overview can be used to pick a new place to start, to shift where
  you are looking from, or to change depth from where you already are.

- **The working spinner now appears whenever the view is still resolving** — it was
  suppressed whenever "Auto-scale iterations with zoom" was on, on the assumption that
  those settles finish too quickly to be worth marking. That holds at shallow zoom and not
  at depth, where a refinement can run for many seconds with no indication that anything
  is happening. Quick settles still go unmarked, but now because they are measured as
  quick rather than assumed to be.

- **Scrolling the control panel no longer disturbs the view** — the mouse wheel is a
  window-wide input, and while the view only zoomed when the pointer was actually over it,
  the check for "is the user interacting" did not look at the pointer at all. Scrolling the
  panel therefore reset the settle timer, threw away the refinement in progress and
  restarted the render from its coarse preview, on a view nobody had touched.

- **Every performance metric now explains itself, and the columns line up** — the readout's
  labels and values were hand-padded strings, so the value column moved between groups and
  values alternated between left- and right-aligned. They now share one measured column.
  Each row also has a hover explanation, since several are easy to read the wrong way:
  `frame` is the interval between frames and includes waiting to present, `gpu/idle` is
  simply what is left after main-thread time, and `recompute/s` counts reference orbits
  that were used while `ref builds/s` counts every one started — a large gap between those
  two means work is being thrown away.

- **Control panel labels read left to right** — sliders and dropdowns had their label
  after the control, which is egui's default and reads as a caption rather than a label.
  The label now comes first, in a fixed column, so the controls line up with each other
  as well. Checkboxes are unchanged: a trailing label is the convention for a checkbox.

- **Orbit overlay normalization is reachable from the menu** — Tools ▸ Orbit overlay
  now carries the "Normalize (fit to view)" option beside the toggle, rather than only in
  the Controls panel. Without it the orbit flies off-screen at depth, so it is the setting
  you reach for while looking at the picture.

- **The Fractal menu tells you what each formula is** — it listed the same ten names as
  the toolbar's dropdown and nothing more, so the two were the same control twice. Each
  entry now has a hover description: the iteration it computes, what the family looks like,
  and, for Newton, that it renders directly and has no deep zoom. The dropdown stays the
  quick way to switch once you know what you want.

- **Dual view behaves the same from the menu as from the toolbar** — the two toggles were
  separate implementations, and the menu's copy did not discard the cached reference orbits
  when it turned dual view on. It could leave the second pane rendering from a reference
  built for the view you left. Both now run the same code, and Julia mode grays out while
  dual view is on in the menu as it already did on the toolbar.

- **The fractal dropdown no longer shows a scrollbar it does not need** — ten formulas came
  to within a few pixels of the popup's default height cap, so every entry was visible and a
  scrollbar appeared anyway. The popup is now sized from the list.

- **The toolbar and menu icons are a real icon set** — the icons were Unicode emoji, which
  meant they came from whichever font happened to have each one and did not look like a
  family; worse, the bundled fonts covered an arbitrary subset of them, so four drew as blank
  squares. They are now Lucide glyphs, bundled as an 11 KB subset of just the icons in use,
  and a build-time check now refuses to compile if any glyph in the interface has no font that
  can draw it. Secondary text in menus and dialogs is a step larger too, which matters on a
  large high-resolution display.
  The dual-view button was a hand-painted pair of rectangles - it is now one square with a
  divider, drawn from the same set as everything beside it.

- **The faster arithmetic is now a download you can actually get** (beta.157) - the optional
  accelerated build described below is packaged as its own zip, and Help now has a "Faster deep
  zoom" entry that explains it and links to the version matching the one you are running. Extract
  it, run it, and your settings, saved session and locations carry over untouched - they live in
  your user profile rather than beside the program, so you can move between the two builds freely.
  If you are already running the accelerated one, the same dialog tells you so. The images the two
  produce are identical; only the speed differs.

- **An optional second arbitrary-precision engine, off by default** (beta.153) — deep zoom is
  carried by arbitrary-precision arithmetic on the CPU, and on the deepest views that work takes
  longer than everything the graphics card does for the same frame. Fractadyne can now be built
  against MPFR (the GNU multiple-precision float library) instead of its usual pure-Rust one, which
  on this machine computes the same orbits roughly 2.5x to 7x faster, depending on depth. It is a
  build-time option that is **off unless asked for**, for two reasons that are not going away: the
  library does not build with the Microsoft compiler Fractadyne normally uses on Windows, and it
  carries a copyleft license that would place conditions on a released binary which Fractadyne's own
  license does not. Nothing about a normal build changes. Where it is enabled it is used by default
  — a build option that then needs a second flag to do anything is a build option that does nothing
  — and `--bignum` overrides that either way; asking for an engine that is not in the build is a
  clear error rather than a silent fall back to the other. The two engines produce **byte-identical**
  results, verified across every fractal formula at six precisions and again at the very large
  arithmetic widths extreme zoom uses, so the existing reference images check both.

- **Crash reports, the self-test and bug reports now name the arbitrary-precision backend that
  produced them** (beta.152) — deep zoom is carried by arbitrary-precision arithmetic, and every
  golden image, corpus render and blessed benchmark is the output of one particular arithmetic
  library. Until now nothing recorded which one, which was harmless while there was only ever a
  single choice and becomes a real problem the moment there is more than one: a result you cannot
  attribute is a result you cannot compare. Reports now carry it, the self-test asserts exactly one
  backend produced the run, and the startup log records which backends the build contains. The
  value is taken from the arithmetic that actually ran rather than from a setting, so it cannot
  claim a backend the program did not use. There is also a new `--bench-bignum` for measuring what
  that arithmetic costs at each precision; it needs no GPU, and it marks any measurement whose
  test orbit escaped as invalid instead of reporting the meaninglessly fast number that produces.

- **The smallest piece of work the renderer will issue now adapts to how slow the region is**
  (beta.142) — the renderer never split work below a fixed size of 256 steps, on the reasoning that
  256 steps is quick no matter what. Measurements from a recorded device loss show that reasoning
  was about five times optimistic: in that region 256 steps would have taken roughly a third of a
  second, and a region three times harsher would make even the smallest allowed piece dangerous on
  its own. The minimum is now the smaller of 256 and however many steps actually fit the time
  budget at the worst speed measured, so it only ever shrinks, only in regions whose own
  measurements call for it, and never slows an ordinary render.

- **Auto-normalized color no longer buries the picture at shallow zoom with a big iteration
  budget** (beta.150) — "Normalize deep colors" spreads the palette across the range of escape
  values in view. That works when those values sit in a narrow high band, which is what deep views
  give you. At a shallow view with a large iteration budget the range is lopsided instead: nearly
  everything escapes within a few dozen steps while a thin fringe along the boundary runs to tens
  of thousands. Spreading the palette evenly across that put the whole visible exterior into a
  fraction of a percent of the colors — a near-black field with only the filaments lit. A lopsided
  range now uses the logarithmic mapping (the same one the "Log color scale" checkbox selects)
  automatically, so the exterior gets its colors back. Deep views are unaffected.

- **A deep view no longer restarts itself forever because the status bar changed width**
  (beta.149) — the iteration count and the zoom shown along the bottom were drawn at whatever width
  their digits happened to need. On a window where the bar only just fits, one extra digit wrapped
  it onto a second line, which made the picture area shorter, which the renderer treated as though
  you had resized the window — so it threw away the work in progress and started again, which
  changed the numbers, which changed the width. A deep view could sit black indefinitely, never
  finishing. Both fields now reserve a fixed amount of room, so the bar's height stops depending on
  what the numbers happen to say. It is the same failure the status-bar labels were fixed for
  earlier; these two numeric fields had been left out.

- **A deep view no longer turns black when the iteration count drops** (beta.147) — at extreme
  zoom the renderer skips ahead past the first few hundred thousand iterations using a shortcut
  computed from the reference orbit. If something then lowered the iteration budget below where
  that shortcut lands — toggling "Auto-scale iterations with zoom" is the easy way to do it — every
  pixel started out already past its own limit, counted as inside the set, and the frame rendered
  solid black. The shortcut is now declined whenever it would land at or past the budget, and the
  view simply computes the ordinary way instead: correct picture, slightly slower.

- **3D relief lighting no longer speckles deep views black** (beta.145) — with relief lighting on,
  deep zooms came out stippled with near-black pixels. The shading was computed from the surface
  slope at each pixel on its own, and at that depth the slope varies faster than the pixel grid, so
  neighboring pixels disagreed about which way the surface faced and the light flickered between
  lit and shadowed. Extra anti-aliasing only helped in proportion to the number of samples, because
  each sample was still asked to decide on its own. The shading now reads the slope over a small
  neighborhood and, where that neighborhood cannot agree on a direction, fades the lighting out
  instead of picking one at random. Deep views keep their relief without the speckle, ordinary
  views look as they did, and there is no measurable cost.

- **"Normalize deep colors" now actually engages where the picture needs it** (beta.144) — deep
  views could come out as colored static: a correct image, mapped through a palette that repeated
  many times between one pixel and the next. The setting meant to prevent exactly that decided
  whether to act by looking at the total spread of escape values across the frame, which turns out
  not to answer the question — a shallow view can span a hundred palette repeats and look perfect,
  because neighboring pixels barely differ. What matters is how far the palette moves from one
  pixel to its neighbor. The renderer now measures that directly and normalizes when the palette
  would advance more than half a cycle per pixel, which is the point past which the banding cannot
  be seen as banding at all. Deep dense fields resolve; ordinary views keep their classic coloring.

- **A stalling render now reacts without waiting to be asked** (beta.141) — the renderer judged how
  expensive a piece of work had been only once that work reported back, and it treated a frame
  arriving promptly as the signal that the GPU had caught up. On a machine sliding toward a driver
  reset, frames stop arriving promptly — so the one measurement that would have told it to back off
  was the one it could never collect, and its fallback took roughly twenty-four seconds. It now
  treats elapsed time alone as sufficient evidence: if a piece of work has already been running long
  enough to be dangerous, that is known without waiting for it to finish, and the size limit for
  subsequent work is reduced immediately. Rendered images are unaffected.

- **The renderer's cost memory no longer gets blurrier the deeper you go** (beta.140) — to keep
  each piece of GPU work short, the renderer remembers how expensive each stretch of a computation
  has been and sizes the next piece from that. It divided the whole computation into sixteen equal
  stretches — so the deeper the zoom, the longer each stretch, and the vaguer the memory. At the
  depth of a device loss recorded in August, each stretch covered about fourteen thousand steps,
  which meant a piece of work could be sized from measurements taken in a completely different and
  much cheaper part of the computation. The stretches are now fixed, doubling in size as they go,
  so the memory stays sharp exactly where the expensive surprises happen. Rendered images are
  unaffected.

- **After a near-miss, the renderer now forgets what the region "afforded"** (beta.139) — when a
  frame comes within about 2x of losing the graphics device, the app cuts its work budget. But the
  size of each piece of work is also limited by a separate allowance the renderer earns from how
  cheap that part of the image has been so far, and the emergency cut could not lower that
  allowance. Worse, the routine that normally lowers it only runs on work that finished promptly —
  and a machine about to lose its device is precisely one where nothing is finishing promptly. So
  the allowance could survive the emergency that should have removed it. It is now discarded
  outright on a near-miss, and re-earned from scratch. The rendered image is unaffected: the
  allowance controls only where a computation pauses and resumes, never what it computes.

- **Crash reports from a near-miss now record the render size** (beta.138) — when a frame comes
  within about 2x of losing the graphics device, the app always writes a line about it, so that a
  report from the field carries the evidence even if nobody had diagnostics turned on. That line
  did not include the resolution being rendered, which turned out to matter: a recent fix showed
  that certain render sizes cost roughly 20x more than their neighbors, and the existing field
  report could not be checked against it. It can be now.

- **Deep renders were up to 20x slower at half of all window sizes, for no visible reason**
  (beta.137) — at depth the renderer splits a long computation into bounded pieces so the GPU stays
  responsive, and it keeps the work-in-progress in off-screen scratch buffers between pieces. When
  those buffers happened to have an odd number of rows, the graphics driver fell off a fast path
  and every piece paid a large fixed penalty, whatever it was actually computing. The same view one
  pixel taller took 4.6 seconds instead of 0.2. It was invisible because nothing about the picture
  changes: the app picks its resolution to hit a frame-time budget, so the penalty switched on and
  off as you zoomed, looking like the fractal had simply got harder. The scratch buffers are now
  allocated with an even number of rows. The rendered image is unchanged — byte for byte, checked
  against the reference corpus — and the penalty is gone.

- **An exported image no longer depends on how the render was scheduled** (beta.136) — since
  beta.122 an offline render splits each expensive tile along the iteration axis, so that no single
  piece of GPU work runs long enough for the driver to kill it. Whether to do that was decided tile
  by tile, from measured timings. That turned out to matter to the picture: the split and unsplit
  paths are separate programs on the graphics card, this hardware's driver optimizes the two
  slightly differently, and a frame could therefore run some of its tiles through one and the rest
  through the other. The result was an image that depended on the tile budget, on how fast the
  machine happened to be, and on where the expensive part of the view sat — the same view could
  come out a few dozen pixels different for no reason the picture itself could explain. Three views
  in the comparison corpus had been drifting from their references this way since beta.122.

  The choice is now made once, before the first tile, from the requested render alone, so a frame
  is always drawn by a single program. The same view rendered at half, standard and double the tile
  budget is now byte-for-byte identical, where those three settings used to disagree. There is no
  measured speed cost: a tile that does not need splitting still runs as the one piece of work it
  always did. The three affected reference images have been regenerated against the new,
  schedule-independent output, and a self-test now fails if any future render mixes the two paths
  again.

- **A mistyped option is now an error instead of a different picture** (beta.135) — fixing `--zoom`
  (below) turned out to be one instance of a pattern repeated across the command line: an option
  whose value could not be read was quietly replaced by a default, and the program then did the
  full expensive job and reported success. The sharpest case was `--center`, where a single stray
  character in a pasted coordinate — or simply forgetting the second number — threw the whole
  location away and rendered the default view at the depth you asked for, which at deep zoom is a
  plausible-looking solid frame. `--size`, `--iter`, `--ss`, `--zoom-log2`, `--fractal`,
  `--method`, `--trap`, `--palette` and the tour renderer's `--fps`, `--height` and sharding
  options behaved the same way, as did the coordinates in the headless comparison and profiling
  modes — including the cross-renderer check, where a bad value produced a wrong VERDICT about
  whether two renderers agree rather than a wrong picture. All of them now say what they could
  not read and stop. Leaving an option out still means what it always did: use the default.

- **The benchmark, re-measured fairly — and it changes the answer** (beta.135) — with both
  renderers finally sampling each pixel once, Fraktaler-3 is FASTER than Fractadyne on the two
  heaviest scenes: the 1e148 view by 1.18x and the extreme 1e1105 view by 2.20x. Fractadyne still
  leads the other eight, but by 1.12x to 2.29x rather than the 1.9x to 6.8x the handicapped run
  suggested. The earlier summary of "Fractadyne owns deep and extreme" was an artifact of the
  sampling defect and should not be repeated.

  Where the architecture does show a large advantage is a zoom SEQUENCE, which is what it was
  built for: rendering forty 4K frames of a dive as one continuous descent takes 0.24 s a frame,
  against 2.55 s a frame to render the same forty one at a time — and against 4.11 s a frame for
  Fraktaler-3, whose batch command has no sequence mode. So: comparable on a single frame,
  behind at the deepest, and roughly seventeen times ahead across a dive.

- **Benchmark kit: Fraktaler-3 had been given four times the sampling work** (beta.135) — the kit
  compares renderers on scene files borrowed from the correctness corpus, and those files carry
  the corpus's own antialiasing setting: four samples per pixel for Fraktaler-3, to pair with the
  matching setting on Fractadyne's side. The benchmark renders one sample per pixel, and said so
  in its README, but only rewrote the image SIZE when it copied the scene — so every published
  number had one renderer sampling four times as hard as the other. It now restates the sample
  count too, everywhere a scene file is written. **Previously published comparisons should be
  treated as void until re-measured.** Re-measured at two reps on 2026-08-23: the corrected
  picture holds. This is the second defect of exactly this shape (the first
  was resolution), and the rule it teaches is that a correctness fixture is not a benchmark input.

- **A zoom sequence is now part of the benchmark** (beta.135) — every other scene in the kit is a
  single frame, which cannot see the thing that matters most for zoom video: diving toward a fixed
  point lets a renderer reuse its expensive setup across many frames instead of rebuilding it for
  each one. The new lane renders a ladder where every frame is the same picture at a different
  scale, so any cost ramp is the renderer and not the scenery, and reports how much each app
  saved measured against itself. On this machine Fractadyne renders that 4K ladder 8.2x cheaper
  per frame in sequence than one frame at a time. Fraktaler-3's batch command renders one image
  per invocation, so its figure is 1.0 by construction — a property of its command line, not of
  its engine, and the report says so.

- **Fixed: `--zoom` could silently render the wrong place** (beta.135) — a magnification the
  option could not read was quietly treated as 1x, so the command rendered the whole Mandelbrot
  set and reported success. Perfectly ordinary values triggered it: `1.0e23.9`, the form a zoom
  ladder naturally produces, is not something a plain number parser accepts, and anything past
  `1e308` became infinity. Both now go through the same parser the app's own go-to box uses, and
  a value that cannot be read is a clean error instead of a picture of somewhere else.

- **A crash report now says whether the frame that died was doing any work at all** (beta.135) —
  when the graphics device is lost, the report records a "manifest": exactly what the frame was
  asked to draw. Two numbers were missing from it, and both can change what a frame costs by
  thousands of times. The first is the series-approximation skip, which lets the renderer start
  a pixel thousands of iterations in; a slice of work that ends below the skip finishes instantly,
  so a run of such slices looks fast and earns the renderer permission to ask for far more next
  time. The second says whether the acceleration table was in use. Both are now stamped on the
  crash manifest and on the warning line the log always prints when a frame comes close to the
  driver timeout, so a report sent in from the field carries them without anyone having had to
  turn diagnostics on beforehand. The live manifest is also traceable per frame
  (`FRACTADYNE_TRACE=req`) for watching a zoom as it happens. Rendering is untouched.

- **Tour renders now actually use the reference they prepared ahead of time** (beta.132) — the
  companion to beta.130. While rendering one frame the tour prepares the next frame's expensive
  setup on a background thread, but it prepared it using the CURRENT frame's iteration count, and
  a tour changes that count on nearly every frame of a dive — so the prepared copy no longer matched
  the frame it was for and got rebuilt from scratch anyway. Measured on a 45-frame dive: 30
  references prepared and 25 still rebuilt on the drawing thread; now **all 30 are used and none
  are rebuilt**. Frames are byte-for-byte identical.

- **The finish tone can be turned off** (beta.131) — `--no-sound` silences the tone that marks a
  finished render (`--sound` turns it back on). For batch work there is also a `FRACTADYNE_NO_SOUND`
  environment variable, which is the one you want when running the test suites: they launch the app
  as separate processes per case, so a flag on the command you typed never reaches them, while the
  environment is inherited. A twenty-location validation run is silent with it set.

- **Fixed: the renderer's reference-reuse check could never say yes** (beta.130) — several parts of
  the program prepare an expensive piece of setup (a "reference orbit") ahead of time on a
  background thread so the next frame does not have to wait for it. The test that decided whether
  that prepared work was still valid compared two numbers that are never equal by construction, so
  the answer was always no: the prepared copy was thrown away and rebuilt from scratch, on the
  thread that draws the window. Nothing failed and nothing warned — the work was simply done twice.
  The check now compares what was actually asked for. Renders are unchanged (a reused reference is
  the same one the rebuild would have produced), and a test now pins the check so it cannot quietly
  become impossible again.

- **Auto-zoom dives deeper in the same time** (beta.129) — to decide where to zoom next, the
  autopilot renders a tiny 56x56 preview of the current view. It was computing a brand-new
  full-precision reference orbit for that preview — the most expensive thing the program does —
  on the UI thread, several times a second, and then throwing it away. It now borrows the
  reference the view on screen is already using, which is both free and a better answer, since the
  preview is meant to reflect what you are looking at. Measured over a 240-second dive: **553
  reference builds down to 0**, and the dive reaches **1e47 instead of 1e38** in the same time.
  The graphics card had been sitting idle waiting for those builds; it is now doing the work.

- **Glitch correction is no longer the slowest part of an offline render** (beta.128) — a
  correction pass exists to repair a few hundred wrong pixels, but it used to ask the GPU for the
  whole frame to do it. It now asks for exactly the pixels it is repairing: their coordinates go
  into a list, and the renderer draws a tiny image — a few dozen pixels on a side — in which each
  texel stands for one entry in that list. On the 1.3e6× benchmark scene correction drops from
  **9.0 s to 0.4 s** and the whole render from 11.9 s to 2.4 s; the 6.6e43× scene goes from 15.2 s
  to 2.5 s. The repaired image is **byte-for-byte the one it produced before** — same references,
  same corrected pixels — because both paths run the identical arithmetic on the identical
  coordinate. Frames whose iteration count is high enough that a single pass has to be split into
  bounded pieces (above 400,000) keep the previous method, which can split them.

- **Glitch correction only re-renders where it needs to** (beta.127) — each extra reference pass
  used to re-compute the entire frame in order to repair a handful of pixels; it now skips the
  areas with nothing left to fix. Where the correction was running out of passes, that makes the
  render faster (the 1.3e6× benchmark scene, whose correction was 10.2 s of an 11.1 s render,
  drops to 9.0 s with identical output); where it was running out of time, the saved effort goes
  into more correction instead — the 4.6e1105× scene now fits 57 reference passes into the same
  104 s where 37 fit before, leaving 91 unresolved pixels instead of 122.

- **Glitch-corrected exports are faster again** (beta.126) — the beta.124 chunking set up its
  machinery on every correction pass, even for frames whose whole iteration count fits a single
  bounded dispatch and so are never actually split. On a 60,000-iteration frame that was pure
  overhead: the 1e12× benchmark scene went from 14.3 s to 21.7 s. The setup is now built only
  once a render genuinely needs to split a tile, and an unsplit tile still reports its cost, so
  a frame that turns out slower than expected starts splitting from the next tile on. Same
  scene now renders in 12.6 s — faster than before chunking existed.

- **Fixed: views deeper than 1e308× rendered a BLANK image** (beta.125) — a regression that had
  been live since 2026-08-17. A guard added for corrupted sessions (where a NaN zoom used to
  select the most expensive arithmetic) rejected every *non-finite* magnification, not just
  NaN — but the magnification figure is a plain 64-bit float, so it saturates to infinity past
  about 1e308×. Every genuinely extreme view therefore looked like garbage input to the mode
  selector and was quietly demoted to the shallow, non-perturbation renderer, which at that
  depth produces an empty frame. Views past 1e308× now correctly use the extended-range
  arithmetic they were always meant to. If you visited a very deep location since mid-August
  and found it blank, this was why.

- **Fixed: glitch-corrected exports could still lose the device on a single tile** (beta.124) —
  the last piece of the export watchdog family. The beta.122 fix bounded every dispatch in the
  plain export path, but the multi-reference glitch corrector's own passes were out of scope
  (its shaders had no way to say "this pixel is glitched" mid-progression), so its base pass —
  which runs with acceleration disabled, over exactly the deep-interior pixels that cost the
  most — still issued one unbounded dispatch per tile. Its 120-second budget only checks
  *between* tiles, so a single tile could overrun the OS watchdog inside it. Glitch detection
  now works across chunk boundaries: a glitched pixel settles into a fourth state that carries
  through the rest of the progression and resolves to the same marker as before. Output is
  bit-identical to the old single-dispatch path (new self-test gate), correction still resolves
  every glitch, and the chunking costs 0.5% overhead.

- **The finish tone is now synthesized band-limited, through a PC-speaker model** (beta.123) —
  the tune is unchanged (FRACTINT's `buzzer0`: 1047/1109/1175 Hz, 100 ms each), but it no longer
  goes through the `kernel32 Beep` shim's naive square. The square is generated by a phase
  accumulator with polyBLEP band-limited edge corrections (sub-sample timing, O(1) per sample,
  aliasing around −40 dB), one continuous phase across all three notes so the joins are
  click-free, then high-passed at 450 Hz to account for the frequency response of the little
  PC-speaker cone the original played through. Millisecond edge fades declick the start/stop,
  the peak is normalized so nothing can clip, and playback is an in-memory WAV via `PlaySound`.
  The synthesis chain is unit-tested (pitch, DC rejection, peak, container).

- **Fixed: a deep high-iteration export could lose the GPU device hours in** (beta.122) — the
  crash behind the 5K/2xSS/4,000,000-iteration report: near a minibrot interior a tile is
  latency-bound (its cost is the deepest pixel's iteration chain, no matter how small the
  tile), so the wall-priced tile cap — which can only shrink AREA — could not keep a single
  dispatch under the OS watchdog, and at 2.6 h in one tile crossed it. Export tiles now split
  along the ITERATION axis instead: each tile runs as a sequence of resumable, wall-priced
  iteration windows (the same chunk shaders the live view uses, bit-identical output — gated
  by a new selftest), every window is bounded by the worst serial cost observed so far, and
  the exact crash workload now completes with its longest single dispatch under 300 ms. As a
  bonus, dwell-heavy regions render ~4x faster (the cap no longer shrinks tiles in a regime
  where that only multiplied the work), interrupted exports cancel promptly, and the per-export
  perf line now records `max_dispatch=` for field diagnosis. Scope: smooth/distance/relief/glow
  coloring on the holomorphic formulas; aux colorings and the glitch-corrected path keep the
  previous tiling for now.

- **Fixed: an export no longer dies if its output folder disappears mid-render** (beta.122) —
  a tour rendering to a network share or USB drive that dropped out lost the whole render at
  the final write. File writes now retry with escalating backoff while the destination is
  unreachable, and give up with a clear error only after the retry budget is exhausted.

- **The finish sound is now FRACTINT's actual completion tune** (beta.121) — sourced from the
  DOS original's `general.asm` rather than guessed: three rising 100 ms notes at 1047, 1109 and
  1175 Hz (C6, C#6, D6), played through Windows' PC-speaker shim exactly as `buzzer0` encoded
  them. The beta.120 system chime is replaced; the same "Sound when a render finishes" checkbox
  controls it.

- **New: a sound plays when a render finishes** (beta.120) — the FRACTINT tradition, by request.
  Fires when a GUI export, a tour render, or a command-line `--render` completes (success or
  failure — either way the wait is over), via the system notification sound so it respects your
  Windows sound scheme. Off-switchable next to the other render settings ("Sound when a render
  finishes").

- **Fixed: the reported VRAM figure could belong to a GPU no longer in the machine** (beta.120).
  Windows keeps a registry entry for every display adapter ever installed, and the probe took
  the largest figure among the first few entries — on a bench that has seen several cards, that
  could be a stale one (the RX 6800 XT field report said 8192 MB for a 16 GB card). The probe
  now scans the full class list and prefers the entry matching the active adapter's name,
  falling back to the widest scan only when no name is available.

- **Fixed: the beta.117 motion backpressure could be re-armed by stale measurements, letting
  oversized work stack anyway** (beta.119). Found by the fourth validation crash on the same
  hardware: the backlog of unmeasured full-size dispatches was cleared whenever any measurement
  returned — but a measurement only vouches for work submitted before it, and the measurements
  arriving during a zoom-home's budget climb belong to the small frames from seconds earlier.
  Each stale arrival re-credited the gate to admit more full-budget dispatches, three of which
  queued back-to-back at the ceiling right before the loss. Retirement is now driven by the
  GPU's own completion signal (one ordered callback per counted dispatch), so measurements play
  no part in admission control at all: work is admitted when prior work is confirmed done, and
  measurements only price it. The crash manifest also now prices a piece-by-piece frame by its
  actual piece, not the whole frame's nominal cost, which had made the killer frame read as 3x
  over a budget it was honoring.

- **New: `--log-dir DIR` (and `FRACTADYNE_LOG_DIR`) redirect the log file and crash reports**
  (beta.118) — for example onto a network share while validating on another machine. Only the
  logs move; the session and settings stay in the config directory (unlike
  `FRACTADYNE_CONFIG_DIR`, which relocates everything and so also resets the session). The flag
  wins over the variable; an unwritable directory falls back to the default location loudly, and
  a missing value is a fatal error rather than a silent default.

- **Fixed: a fast zoom-out from depth could stack oversized GPU work faster than measurements
  could brake it** (beta.117). The companion to the beta.116 fix, from the same validation
  campaign's second crash: with the bookkeeping honest, the cost controller is still fed nominal
  step counts, and what a nominal step costs for real changes several-fold across a zoom home.
  Measurements arrive a few frames after the work they describe, so the sweep queued five
  full-budget dispatches before the first "this regime is slower" reading could land — and by
  then each queued dispatch ran over a second. Motion frames now stop submitting full-size work
  while two of them are still unmeasured, dropping to the small opening-guess size until a
  measurement returns; the queue stays shallow, the retreat gets to act, and no single dispatch
  approaches the driver's watchdog. Settled views are untouched (their refinement already
  self-serializes), and the new `MOTION_UNPRICED_MAX` is `--set`-overridable for field bisection.

- **Fixed: the frame-cost budget could inflate on misrecorded step counts, oversizing dispatches
  on the way home from a deep dive** (beta.116). Found in an RX 6800 XT validation run: a
  refinement pass's bounded cost was overwritten with the full frame's nominal count whenever a
  reference install re-keyed the same frame, so ~210 ms passes were priced as if the GPU ran
  ~875 billion steps per second. The budget — already correctly converged — walked to its ceiling
  in three seconds on those fantasy rates, and the shallow side of the zoom home then dispatched
  real 1–2 s frames until the device was lost. A frame under refinement now always keeps its
  bounded pairing (the misrecording is gone), and the crash report's manifest now names the
  autopilot's small target probe honestly instead of inheriting full-panel export dimensions —
  the misdirection that pointed this triage at the export path first.

- **Fixed: correct colors could flash and then flatten on deep views** (beta.115). The remaining
  half of the beta.112 normalization fix. The palette window was fed correctly the moment a
  refinement completed — the brief flash of proper coloring — but each measurement arrives a few
  frames after the work it describes, so the final piece's late reading landed after completion
  and was mistaken for a whole-frame range, dragging the window onto a sliver and flattening the
  picture. Measurements are now classified by whether the view is under piece-by-piece
  refinement, not by refinement progress: while it is, they only ever widen the pending window,
  which is applied exactly once, complete, at the moment of completion — verified live at the
  reporting view, late reading and all.

- **The performance panel now watches the danger zones for you** (beta.114). New rows for
  process memory (current and peak — deep reference builds have quietly peaked over 2 GB) and an
  estimated GPU-resident figure assembled from the allocations the app makes. And the statistics
  with documented danger bands now carry annunciators: measured frame cost turns amber past the
  controller's target and red inside the band where cards have been lost; the budget shows amber
  while it is still calibrating; the timing row turns red if cost measurement falls back to wall
  clock (the blind state behind several crashes); and the reference-orbit length warns as it
  approaches this GPU's ceiling — the practical depth wall — before you hit it. Every threshold
  is read live from the same constants the engine itself uses.

- **Deep refinements no longer show a black screen with no cue** (beta.113). Two halves,
  both from one field report. The busy spinner had stopped appearing during long refinements:
  its idle-gap detector was tuned for rapid repaints, and the new piece-by-piece refinement
  paces frames a few hundred milliseconds apart — every frame read as a gap, so the spinner
  never armed. And the refinement itself drew progressively, which at a deep view means
  nothing at all is drawable until the work crosses the view's minimum escape count — a solid
  interior-color screen that is indistinguishable from a hang. Deep refinements now keep the
  previous image on screen (tracking position correctly) and reveal the finished frame whole,
  the same behavior "prefer detail" always had; a brand-new view with nothing to hold shows
  the honest progressive fill with the (now working) spinner and the "refining N%" readout.

- **Fixed: deep views near minibrots sometimes rendered flat instead of detailed** (beta.112).
  With "Normalize deep colors" on, the palette window is measured from what escapes on each piece
  of GPU work — and since deep refinement became piece-by-piece, the window was following the
  LAST few pieces of a refinement rather than the whole picture: when those pieces contained
  escapes, the window collapsed onto a sliver of the range and the entire exterior mapped to one
  color (the reported "sometimes flat, sometimes noise" — which of the two you got depended on
  timing). The window is now accumulated across the whole refinement and applied once, complete —
  the same behavior deep views had before the piece-splitting existed.

- **Exports now pace themselves by measured cost, and bookmark thumbnails are instant**
  (beta.111). Completes the beta.110 fix pair: every export (and the glitch-correction pass)
  now watches how long each piece of work actually took and halves the next piece when one runs
  hot — so a 4K export of a worst-case deep view stays watchdog-safe end to end instead of
  trusting estimates. And adding a bookmark no longer renders anything at all: the thumbnail is
  snapped from what is already on screen (exactly what you bookmarked — palette, zoom state and
  all) and saved in milliseconds, where it previously rebuilt a full-precision reference and
  re-rendered on the spot.

- **Fixed: adding a bookmark at a deep view could reset the graphics card** (beta.110). The
  bookmark thumbnail renders through the export path, and two inherited settings made a 160-pixel
  preview into heavyweight work: it picked up the export dialog's supersampling (so 2x the pixels
  in each direction), and the export path's tile-size floor — an efficiency optimization — was
  allowed to override its own safety budget, making each piece of work up to 3x larger than
  intended. At extreme views where estimated cost equals real cost, those pieces ran for seconds
  each while the live view was still rendering on the same card. Thumbnails now render without
  supersampling under a small strict budget, and the floor can no longer override the budget for
  any export. The remaining refinement (pacing export pieces by their measured cost, like the
  live path now does) is queued.

- **Fixed: the deep-minibrot crash is closed — the worst view we know of now settles to
  completion** (beta.109). The beta.108 note admitted the danger was reduced but not eliminated;
  this closes it. Two final causes: refinement work was entering unexplored cost territory at
  sizes it had only earned in cheap territory (now: every region of the refinement starts at a
  provably safe size and earns growth from its own measured prices, with at most one unpriced
  piece ever in flight); and a second, older refinement path — the spatial tiling — was quietly
  taking over whenever the scheduler felt confident, and each of its tiles pays the FULL
  iteration depth, which at these views is exactly the unbounded cost the piece-splitting exists
  to avoid. Deep refinements now always split along the iteration axis when available. The crash
  recipe (minibrot, maximum iterations, wait) now runs to a fully-settled image and stays up
  indefinitely — the first time that view has ever finished rendering on this hardware.

- **Deep settled views now pace their own work by what it actually costs** (beta.108). Follow-up
  to the beta.107 crash: the same recipe (a minibrot at maximum iterations, left to settle) could
  still reset the card, because the view refined itself with back-to-back pieces of work and the
  cost of a piece varies enormously across one refinement — the cheap stretches kept talking the
  scheduler into sizes the expensive stretches then blew, and a saturated card also silences the
  very measurements that would have corrected it. Each piece is now priced by the wall-clock cost
  of the previous one (a signal saturation cannot silence), grows only on evidence, sheds its
  size the moment a stretch turns expensive, and leaves the card idle gaps under pressure.
  ⚠Honestly: this measurably reduces the danger but does not yet eliminate it at the worst case —
  a minibrot interior at a multi-million iteration count can still reset the card while settling
  (the fix that closes it fully is designed and queued). Until then, such views are safe at
  moderate iteration counts or with automatic iterations on.

- **Fixed: sitting on a deep minibrot at maximum iterations could still reset the graphics card**
  (beta.107). Reported the same day beta.106 landed: zoom into a minibrot, set iterations to
  maximum, wait — the card reset within minutes. The work-splitting introduced for deep views had
  one mis-sized case: on a resting (settled) view, each piece was accidentally sized from the
  budget meant for a whole GROUP of pieces — sixteen frames' worth of work in a single submission,
  at the exact moment a minibrot interior makes every unit of work cost its full price. Each piece
  is now sized from a single frame's budget. A new self-test pins this permanently, and the fix
  was verified by replaying the crashed session unharmed.

- **Very deep views now stay safe for the graphics card while zooming, without the picture turning
  to noise** (beta.106). Deep views with very high iteration counts used to be drawn in a single
  huge piece of GPU work per frame — occasionally so large that Windows reset the graphics card
  mid-zoom (reported when pressing Home from a deep view). The work is now split into many small,
  safely-sized pieces. The first version of that split had a visible cost: while the view was
  moving, the screen showed whichever piece had finished, so deep interiors looked like noise.
  Now, when a moving view is due a detail refresh, the refresh is computed invisibly over several
  frames at a fixed point of the dive and shown only once it is COMPLETE — the picture you see is
  always a whole frame, smoothly following the zoom, with fresh detail streaming in a beat behind.
  A new automated gate (`--motiontest`) drives a zoom and a Home glide and fails the build if a
  partial frame is ever shown or adopted, so this cannot quietly regress.

- **Fixed: two crashes where the app pushed the graphics card too hard and lost it** (beta.105).
  Both were reported from the same machine and both ended the same way — the window vanishing and
  reappearing with your view restored. The app decides how much work one frame may ask of the card
  by measuring how long recent frames took and steering toward a target. That target was set close
  to the point where the driver gives up on a frame, so a steady state that *aimed* at roughly nine
  tenths of a second was working as designed while leaving almost no margin. It now aims at less
  than half that. Three related changes: the app also backs off in a single step rather than
  gradually once a frame does run long, and it no longer raises its estimate of what the card can
  afford using frames measured while it is rebuilding the deep-zoom reference — those frames are
  unusually cheap, and treating them as typical is what inflated the estimate just before the work
  became expensive. Expect slightly lower resolution on very deep views that were previously being
  drawn at the edge of what the card could manage.
- **New: a diagnostics tool for testing the renderer's limits** (beta.105). `--torture` runs an
  escalating ladder of scenarios — increasingly deep zooms, resolutions and rendering regimes —
  with each one launched as a separate process under a time limit, so a scenario that hangs or
  loses the graphics device is recorded rather than taking the whole run down. Failures do not stop
  the run, so a single pass can surface several unrelated problems. Aimed at contributors and at
  anyone reporting a hardware-specific issue; see `design/torture-suite.md`.
- **Fixed: the Linux download's self-test reported normal graphics-card differences as failures.**
  The Linux archive was missing the small file that records which card the reference images were
  made on. Without it the self-test has no way to know it is running somewhere else, so it applies
  the strict same-card comparison and flags the ordinary differences between one vendor's
  arithmetic and another's — which is precisely what that file exists to prevent. The Windows
  archive has always included it. Also, release publishing was reorganized so the Windows and
  Linux builds can no longer race each other: previously the Linux archive was attached to a
  release the Windows build had to create first, and a slow Windows build could have caused a
  release to be published without the Linux download at all.
- **The tour clock now waits for a hold's own reference** (beta.88). The intermittent
  hold-e72 livetest failure (27.6% black whenever the ~52 s deep extension lost its race
  against the tour clock): Adaptive pacing's lag dilation tracks BLA validity but not "the
  reference is still an ask short of this hold's budget", so the clock could walk through a
  hold showing the previous ask's clamped render. The pacer now holds the clock inside a hold
  window while that hold's prefetched reference is in flight — the in-flight build is a live
  progress signal (a dead worker culls it), and the sticky give-up backstop still applies with
  a 6× allowance for this demonstrably-progressing case.
- **Every critical number now lives in one file, and twelve of them can be moved for a single run**
  (beta.104, user-requested: *"I don't like having critical numbers buried in random blocks of
  code."*). The values that govern how much work one frame may ask of the graphics card — the ones
  behind most of this release's rendering incidents — were scattered through two large source files,
  each with a long comment explaining the incident that set it. They are now collected in
  `tunables.rs`, moved verbatim with those comments, with no change to behavior whatsoever. For
  diagnosis there is also a new developer flag, `--set NAME=VALUE`, that moves one of the twelve
  frame-cost numbers for that run only: it is announced at startup, recorded in any crash report,
  and deliberately made impossible to mistake for a supported setting — the self-test fails outright
  if a run uses one, because the shipped defaults are the only tested configuration. See
  DIAGNOSTICS.md, "Moving a tunable for one run".
- **Fixed: a sharpened deep view was finished but never shown** (beta.103, user-reported —
  *"it does the computation but doesn't update the image, because it shows up almost immediately
  when you resize slightly smaller"*). With "prefer detail" on, a settled view too costly to draw in
  one pass keeps the last complete picture on screen while the sharper one is assembled underneath,
  and swaps to it when the assembly finishes. The test for "still assembling" was never satisfied
  the other way: a finished assembly goes on nominating its last piece every frame (harmless and
  deliberate — the graphics card skips repeated work), and that was being read as "still busy". So
  from the first assembly onward the view kept displaying the coarse placeholder it had started
  from, while the finished, sharp image sat unseen. Nudging the window revealed it instantly because
  interacting suspends the hold — the picture had been ready all along.
- **Fixed: a deep view could stay pixelated until you nudged the window** (beta.102,
  user-reported). Parked at 7.9e100× with an explicit 4,000,000 iterations, the settled picture was
  a grid of coarse blocks; resizing the window slightly re-rendered the same view in full detail,
  eleven times faster per frame. A settled view too costly to draw in one pass is drawn as a grid of
  small tiles instead, one per frame, and the number of tiles it was allowed to spend was switched
  on how large its measured frame budget happened to be. Because that budget converges to "whatever
  fits the safe time slice", the switch was really asking how FAST the view runs — and a view a
  few percent below the line was allowed sixteen tiles, which at four million iterations is 4% of
  the window, forever, while a view a few percent above got 512 and reached full resolution in a
  single frame. Nudging the window moved the view a fraction of a percent onto the fast side of that
  line. The allowance is now simply how many tiles the picture needs, so what a view looks like no
  longer depends on which side of an invisible threshold it lands on. Two related improvements come
  with it: a view still measuring itself keeps the small allowance (so it settles progressively
  rather than grinding through hundreds of tiny tiles), and finishing a better reference orbit no
  longer flashes a coarse frame over an already-sharp one.
- **Fixed: rendering a deep view with a high iteration count could crash the graphics device**
  (beta.101). Exporting at 7.9e100× with an explicit 4,000,000 iterations lost the device every
  time — a hard crash on default settings, since glitch correction is on by default for exports.
  The multi-reference correction passes ran with the iteration-skipping tree switched OFF: the base
  reference's tree cannot be reused for a different reference, and "cannot reuse" had been taken to
  mean "cannot have one". A correction pass was therefore a completely different renderer from the
  one that drew the picture — measured at **0.04 billion steps/second against the base pass's 174,
  a 4000× gap inside the same frame** — so the work-bounding arithmetic that keeps every dispatch
  inside the OS watchdog was pricing those passes with the wrong cost model, and a "bounded" tile of
  49 pixels ran for four and a half seconds. Each correction pass now builds its own tree. The
  render completes, and correction still resolves every glitch it finds (the previously-crashing
  render now changes 131 pixels out of 129,600 and leaves the rest identical).
- **Tours can script the dual-view split, and the orbit overlay stops following your mouse**
  (beta.100, both user-reported).
  - **`dual_split` keyframe field**: the fraction of the width the Mandelbrot panel takes — the same
    thing dragging the divider sets — interpolated between keyframes, so a tour can hand the Julia
    panel more room as it moves into it. The offline tour renderer honors it too; it previously
    hardcoded a 50/50 split, which meant a rendered tour could not match the playback it was
    rendering. Your own divider position is restored when the tour ends.
  - **The script now outranks the cursor during playback.** The orbit overlay picked the point under
    the mouse and fell back to the scripted point only when the pointer was off the canvas — so
    through any tour watched with the mouse resting over the fractal, the overlay followed the
    mouse instead of the presentation.
  - **The grand tour demonstrates both.** Its dual chapter opens even and slides to a two-thirds
    Julia panel as c travels along the boundary; its orbit chapter is now a three-stop story —
    inside the set the orbit closes into a 3-cycle, on the boundary it never cycles and never
    escapes, outside it spirals out and leaves the frame — with the point gliding between them so
    the path visibly reorganizes as c crosses the boundary.
- **The Fraktaler-3 comparison corpus is reproducible again** (beta.99). Its regression check had
  been red since July on every location including the simplest one, and the reason was the harness,
  not the renderer: corpus renders patched a handful of settings into the developer's *live*
  session and inherited everything else, so the palette phase, distance-estimate shading, binary
  and duotone modes and half a dozen other image-affecting settings rode along from whatever the
  app happened to be doing last. No build could reproduce those baselines — including the July
  build that made them. Renders now run against a committed session file copied into a throwaway
  config directory: they depend on the program, the command line, and that file, and on nothing
  about the machine. Verified by rendering with a deliberately hostile live session and getting a
  pixel-identical result; baselines re-blessed deliberately (the escape values were never in
  question — the difference was a one-to-one recolor), and the check is 20/20 across depths to
  1.2e1008x.
  - The app now records which session it loaded, and says so when a session file exists but could
    not be read — previously indistinguishable from having no session at all, which is precisely
    how a harness ends up silently rendering with defaults. The corpus generator now insists on
    seeing that its staged session was loaded.
  - ⚠Note for anyone comparing renders: image files carry embedded metadata, so two identical
    images have different checksums. Compare decoded pixels.
- **A deep view no longer throws away the reference it is rendering with** (beta.98). Zooming or
  panning at extreme depth could leave the picture blank: a reference rebuild that happened while
  the view was moving was capped to a short "keep motion cheap" length, and once that cap sat below
  the reference already on screen, any rebuild that could not simply extend the cached orbit came
  back **shorter** — measured at 2e82×, a 1,208,193-sample reference replaced by a 256,001-sample
  one, and the view that arrived a moment later rendered **100% black**. A moving view may now
  decline to lengthen its reference, but never shortens it; growth still waits for the view to
  settle, so a dive costs no more than before. This also lets the expensive precision re-anchor
  (every ~128 octaves of zoom, the cached orbit's accuracy margin runs out and the reference must be
  rebuilt from scratch) happen during the descent, where there is time for it, instead of at the
  moment the camera stops. Same 6-minute deep-zoom validation script, reference pipeline only: five
  deep stops that previously landed on a stale or truncated reference now each render their own,
  and the run finishes 50 seconds sooner.
  - Supersedes beta.97's fix below, which is reverted with it: skipping those "futile" rebuilds was
    treating a symptom of the truncation, and it cost the descent its up-to-date approximation
    tables (frozen, reprojected frames all the way down).
  - **A finished reference no longer overwrites a better one that landed while it was building.**
    Four separate builders feed one cache, and a deep build runs for minutes: measured at 6.5e94×,
    a reference that took 190 seconds installed and was thrown away 97 milliseconds later by an
    older, half-as-long build that had been in flight the whole time. Results now carry the
    reference generation they were spawned against, and a result that is both older and shorter
    than what is already installed is dropped.
  - New `FRACTADYNE_NO_PREFETCH=1` diagnostic: play a tour with its reference lookahead disabled, so
    the live path is exercised the way an interactive viewer exercises it. The failure above was
    invisible for three attempts because the lookahead kept papering over it.
- **A deep hold no longer burns ~70 seconds rebuilding a table that cannot change** (beta.97). At a
  deep view whose reference came back *partial*, the renderer would notice its bilinear-approximation
  table had drifted out of range, rebuild it — and rebuild the identical table, because the fix it
  actually needs is a longer reference orbit, which is capped while the view is treated as moving.
  The trigger then fired again on the next frame. Measured at 2.6e72×: **91 rebuild cycles in one
  run, each spending ~800 ms on a four-million-node table**, with the orbit extension itself taking
  1 ms and changing nothing. That burn was self-defeating — it delayed the view settling, and
  settling is what lifts the cap that blocks the growth. The futile case is now skipped, and only
  that case: a reference that has fully escaped is long enough already, so its rebuild genuinely can
  help and still runs, which preserves the zoom-out tiling fix that trigger was added for.
- **Log-scaled palette mapping** (beta.96) — *Color → Log color scale*, or `--log-palette`.
  Escape values crowd towards the high end at depth: most of a deep frame's pixels sit in the last
  few percent of the range, so mapping the palette linearly spends nearly all of it on a thin
  shell hugging the boundary and flattens everything outside into near-darkness. Compressing with
  `log(v − lo + 1)` first spreads the palette across the range as the eye actually reads it. On a
  1e6× view the difference is stark — the linear render keeps its bright end in a few tight rings
  while the log render opens the whole field up — and it is what keeps color stable through a
  zoom video instead of washing out as the measured range grows. Applies wherever normalization is
  active (the live "Normalize deep colors" path and `--normalize`); the classic linear mapping
  remains the default and is bit-identical to before.
- **Dithered 8-bit export — banding is gone from smooth gradients** (beta.95). Fractal exteriors
  are enormous, very shallow ramps, which is the worst case for 8-bit output: rounding maps a wide
  span of color onto one byte value and leaves a visible contour where it steps. That is the
  complaint newcomers raise first. Every PNG now goes through an ordered (Bayer 8×8) dither that
  nudges the rounding threshold by up to half a level based on pixel position. Measured on the
  home view, the mean run of identical horizontal pixels — the thing you actually see as a band —
  falls from **4.89 px to 1.25 px**, and the image uses all 256 levels instead of 252.
  The dither is **ordered, not random, and that is load-bearing**: a random or error-diffused
  dither would make every render differ from the last, breaking the golden images and the corpus,
  and would crawl as static noise over a zoom video — considerably worse than the banding it
  replaces. Bayer is a pure function of `(x, y)`, so renders stay bit-identical run to run and the
  pattern stays fixed to the image rather than swimming through it. Alpha is never dithered (stray
  254s would make an apparently fine image no longer opaque). Verified as a pure ±1-level change:
  before re-blessing, every golden differed by `maxΔ 1, meanΔ ~0.17` and still passed the existing
  tolerance unaided.
- **The path-signature tripwire stops crying wolf on other people's GPUs** (beta.94). The first
  real cross-vendor validation run — an RX 6800 XT, hours after beta.93 shipped — reported seven
  bench-matrix segments as "ALGORITHMIC DRIFT" and twelve self-test checks as DRIFT on a
  perfectly healthy card. The signatures (mode, sa-skip, orbit length, effective iterations, GPU
  event counters) are deterministic for a given build **on a given GPU**, but they were assumed
  machine-*independent*, and they aren't: that card's compiler preserves the df32 error-free
  transforms NVIDIA folds, so escape decisions move by a pixel here and there and the
  rebase/skip counts follow. Differences against a baseline recorded on another GPU are now
  reported rather than failed, and `--bench-matrix` no longer exits 2 for them. On the card that
  blessed the baseline it remains exactly the tripwire it was built to be.
- **Paste a palette into the gradient editor** (beta.94). A *Paste…* box that accepts what people
  actually have: hex with or without `#`, 3- or 6-digit, and 0–255 RGB triples — the Fractint/KF
  `.map` line shape — separated by commas, spaces or new lines, with `;` and `//` comments
  ignored. Longer lists are sampled evenly down to the eight stops the gradient carries (keeping
  both ends, so a 256-entry `.map` keeps its shape rather than importing only its dark end), and
  sRGB is converted to linear on the way in. Deliberately format-tolerant rather than
  format-specific: "I found a palette on the web" is defeated by a format war.
- **Help → Diagnostics…: run the tests from the UI, and attach the result to an issue report**
  (beta.93). Two buttons — *Run self-test* (does the math hold on this GPU?) and *Run UI test*
  (does it draw and lay out correctly?) — with live progress, the test's own verdict line, and
  **Open results**. A finished run can be attached to *Report an issue…*, upgrading a report from
  "here is my crash log" to "here is my crash log **and** a machine-validated test result from my
  hardware". The dialog is always available: the people it helps most are exactly the ones who
  will never pass a command-line flag, and that is what makes validation on GPUs we don't own
  something a stranger can contribute. Tests run as child processes, so a device loss during one
  kills the test rather than the session you were about to file a report from. The developer
  harnesses (`--livetest`, `--bench-matrix`, `--divetest`, `--juliadive`) stay deliberately
  CLI-only — buttons for those generate confused bug reports, not information. A pass/fail is
  taken from the test's own summary rather than its exit code, because the self-test exits
  non-zero on golden mismatches that are *expected* off the reference GPU, and a red banner there
  would teach testers to ignore it.
- **`scripts/gpu-validate.ps1` / `.sh`: one command to validate a machine, one bundle back**
  (beta.93). The power-user counterpart to the dialog: the same six steps in the same order on
  Windows and Linux, writing the same file names so two machines' bundles diff directly. Runs
  hermetically against a private config directory, so the tester's own settings are untouched and
  every machine renders identically. `summary.txt` leads with the results table and then explains
  which failures are *expected* on hardware other than the reference card.
- **`--gputest` can now say *which line* a compiler folded** (beta.92). Testing primitives in
  isolation had run out of explanatory power: on AMD every one of them — `two_sum`, `two_prod`,
  the armored variant, and `quick_two_sum` — comes back exact, yet `df_mul` still only reaches
  f32 accuracy, so the precision is lost somewhere in the composition. The new row re-implements
  `df_mul` inline and emits its three intermediates (`two_prod`'s residual, the cross-term sum,
  and the final renormalize's residual); whichever one comes back zero names the folded step,
  and the reported error is exactly what any one of them being zero would produce. It paid for
  itself immediately on the reference machine: NVIDIA preserves the first two and zeroes the
  final `quick_two_sum` residual in all 256 cases, which is a complete account of why `df_mul`
  degrades there. On AMD the isolated `quick_two_sum` passes, so if the inlined one is folded,
  inlining itself is the trigger.
- **`--gputest` gains a `quick_two_sum` probe, and stops feeding itself invalid inputs**
  (beta.91). The AMD RX 6800 XT result (Vulkan/OpenGL preserve the error-free transforms exactly,
  proving the shader arithmetic is correct and NVIDIA's compiler is the outlier) left one thing
  unexplained: on that same stack `df_mul`, `df_div`, `c_sqr` and `fe_mul` were still only
  f32-accurate. `quick_two_sum` — the *other* error-free transform, which all of those end in —
  was never tested in isolation, and its shape `e = b - ((a+b) - a)` is even easier to fold than
  `two_sum`'s. It now has its own row, with inputs ordered by magnitude since the algorithm
  requires `|a| >= |b|`. Separately, the harness built its double-float inputs with a
  fixed-band low limb, producing pairs up to **52.8× outside** the `|lo| <= ulp(hi)/2` invariant
  that `df_mul`'s error analysis assumes — enough to fail a *correct* implementation (measured on
  a CPU mirror: 8.64e-13 against a 2.3e-13 tolerance). Inputs are now normalized by construction,
  using integer/bit math rather than an error-free transform, so a machine that folds EFTs can't
  end up measured on different inputs than the CPU oracle uses.
- **The "hardware-dependent deep view" was largely the test harness racing itself** (beta.90).
  `--uitest` screenshots a live band once the reference-orbit length holds steady for 700 ms. But
  the reference build is progressive: it installs an iteration-capped coarse preview first and
  then computes the full orbit in a worker, and at 1e30× that full build runs for many seconds
  while the length sits at exactly 16,385. The gate fired on the preview, and an
  iteration-capped preview of a deep interior field is solid black — so whether a machine
  captured detail or blackness came down to a race against a fixed timer, which is exactly what
  "same view, different result on different GPUs" looked like. The gate now also requires that no
  reference build is in flight, the same lesson as beta.88's pacer fix: an in-flight worker is
  progress that a quiet-period timer cannot see.
- **A shared tour script could kill the app before it drew a frame — fixed** (beta.89). Tour
  `zoom` is a string so a tour can go deeper than `f64`, but that value sizes the bignum
  precision every center in the script is parsed at, and is re-derived per frame while playing.
  The exponent itself was read as an `f64`, so `zoom = "1e1e999"` produced an infinite log₁₀, the
  octave count saturated on its cast, and the loader asked for a `usize::MAX`-bit number: the
  process died allocating, on nothing worse than opening someone's file. A merely absurd finite
  value like `1e999999999999` did the same thing more slowly (~415 GB per center). Zoom is now
  bounded at the parse boundary, which covers both the load-time and per-frame paths, with a
  clean error instead of an abort. The ceiling (1e1000000×) is far past anything reachable — the
  deepest verified corpus location is ~4.6e1105× and the extreme-zoom battery runs 1e21000× — and
  all nine shipped tours load unchanged. The `.fdn` loader already clamped depth for exactly this
  reason; the tour path never got the same guard. Pinned by regression tests for each hostile
  shape and by a new tour-TOML fuzz (random grammar tokens, plus byte mutation of a *valid*
  script so it reaches cross-reference resolution).
- **`--gputest` sweeps every graphics backend, and the answer is the same on all of them**
  (beta.89). The harness now runs headless (no window, works over SSH) and grades DX12, Vulkan
  and OpenGL in one pass, because the arithmetic is compiled by the *backend's* shader compiler,
  so "is extended precision real here" can have a different answer per backend. Getting the DX12
  answer at all required compiling that backend in: eframe asks wgpu for only `metal` and
  `webgpu`, so this binary could reach Vulkan and OpenGL but never DX12, which had looked like a
  missing adapter on a card that plainly has one. The report now names the backends compiled into
  the binary and distinguishes "not compiled in" from "no adapter", and every log and crash
  report now names the running adapter and backend. Result on the reference machine: all three
  backends fold the error-free transforms bit-identically — same counts, same worst cases — while
  naga's translated HLSL and GLSL both preserve the arithmetic verbatim, which points at the one
  component the three share. Because the DX12 backend is now in the build, `NativeOptions` **pins
  the app's backend set** to the one this build is validated on: the TDR budgets, dispatch caps,
  goldens and livetest baselines were all measured on it, and a routine rebuild must not silently
  move users to a different shader compiler. `WGPU_BACKEND` still overrides.
- **`--gputest`: per-machine verification of the shader's arithmetic primitives** (beta.88).
  Runs the renderer's own df32/floatexp helpers (error-free transforms, df add/mul/div, complex
  square, floatexp mul/add, 64-step Mandelbrot- and Julia-form accumulation) on hash-derived
  bit-exact inputs and grades every op family against CPU oracles — exact-EFT checks are the
  fused-fma canary. Deep rendering was verified only by goldens blessed on one RTX 3080; on a
  GPU/driver with fast-math contraction or flushed denormals this prints *which primitive* is
  wrong instead of leaving an unexplained black frame. Exit 1 on any failing family; the table
  is designed to be pasted into bug reports. Its very first run found something real: on the
  reference machine itself (NVIDIA, Vulkan backend) the compiler folds the error-free
  transforms — `two_sum`'s residual comes back exactly 0, even bitcast-armored — so df32 has
  effectively been running at f32 precision all along, which retroactively explains the Julia
  tessellation depth and the direct-mode switch point sitting at the f32 cliff. Not a
  regression (status quo of every build shipped); the full account and follow-ups are in
  TODO.md "Open bugs". The report header now names the backend (`… · Vulkan`) since the
  shader-compiler stack is what makes a verdict interpretable.
- **The Julia "tessellation" is fixed: Julia views cross into perturbation at 100× instead of
  10,000×** (beta.88, user-confirmed at J 4,362×). A Julia pixel's identity lives only in its
  starting point z₀ — unlike Mandelbrot, which re-injects its per-pixel df32 c every iteration —
  so direct-mode f32 rounding noise swamps the per-pixel difference from a few hundred × on:
  speckle by ~530×, pretty-but-wrong iteration-plateau tessellation patches by ~1000–4000×,
  healthy again at 10,000× where perturbation used to take over. Perturbation is exact at any
  depth and the Julia reference machinery is the same one deep views already use, so the
  crossover simply moves to 100× for Julia views (`PERT_JULIA_THRESHOLD`). Verified with
  `--juliadive` from 8× to 32,818×: crisp in motion and settled, no seam at either threshold.
- **The dual-view Julia no longer freezes onto a stale texture** (beta.87). Reported as
  "blockiness and an odd artifact at the center while zooming the Julia": the missing-reference
  test in the live path forced reprojection unconditionally — but a Direct-mode view never
  builds a reference, so the Julia panel (which renders Direct at these depths) was
  `will_reproject` from its very first frame, never re-iterated after its first settle, and
  every zoom just magnified that one frozen texture into giant blocks with a bilinear-smeared
  bullseye at the anchor. The test now applies only to modes that need a reference. Reproduced
  and verified with a new dev harness (`--juliadive`: boots dual view and zooms the Julia
  in-app with per-octave screenshots — synthetic OS input proved unreliable). Remaining,
  now-unmasked and filed separately: Julia direct-mode precision degrades from ~300×
  (speckle → patches) — the freeze had been hiding it behind stale-but-clean frames.
- **Share location joins Navigate; menus no longer drive the dual-view Julia** (beta.86).
  "Share location…" moved from File to Navigate — it shares *where you are*, kin to Import .kfr
  and Go to location. And a real bug from the reorg review pass: in dual view, moving the cursor
  through an open menu re-rendered the Julia panel underneath — the live cursor-follows-c update
  was driven by raw pointer geometry; it now requires the Mandelbrot panel to be genuinely
  hovered (layer-occlusion-aware), so menus, popups, and dialogs over the view no longer steer c.
- **Menu reorganization** (beta.85, from an external UI review). **Navigate** replaces the
  Bookmarks/Locations split ("where can I go?" is one question — famous points, random, .kfr
  import, and a Bookmarks submenu together); **Color** is new (method, palette, gradient editor,
  normalize — coloring is what users do most and the menu bar said nothing about it); **Tools**
  now leads with the mathematical differentiators (find-minibrot, the Newton/Misiurewicz solver
  — previously buried in a dialog tooltip) and groups the tour actions, including a new "Render
  tour…" entry; **Fractal** gains Dual view (it selects *what* renders, like Julia mode); the
  **View** menu is decluttered to view/panel concerns, with the orbit overlay's options moved to
  a new control-panel "Overlays" section. Language: "script" → "tour" throughout the UI
  (Play tour, Tour from current view, Render tour), matching the docs. Also: **Ctrl+Z /
  Ctrl+Shift+Z now undo/redo the view** alongside the KF-style Backspace bindings, "Home view" /
  "Reset view" are renamed to say what they do ("Zoom out to full view" / "Reset to default
  view"), and shortcut hints are shown consistently.
- **Progressive (preview-first) render order** (beta.84). `--order progressive` (and "Render
  order: Progressive" in the Render Script dialog) renders the keyframes first, then repeatedly
  bisects the largest temporal gap — a coarse flip-book of the whole tour exists within minutes
  and refines toward full frame rate, so a mis-framed deep keyframe or palette drift is caught
  before hours of GPU are committed. Every frame still lands at its correct `frame_%05d` index,
  so Resume and mp4 assembly are order-blind; stop early, eyeball the arc, resume in either
  order. One caveat, warned at render time: a normalized render's palette smoothing follows
  render order, so prefer sequential for final normalized delivery.
- **Settings moved from View to File** (beta.83) — File → ⚙ Settings, above "Reset application
  state". View keeps only display toggles (panels, minimap, orbits, dual view), which is what a
  View menu is for; app-wide preferences (frame-rate cap, UI scale, theme, update track) belong
  where users look for them first.
- **The Render Script dialog has a real progress bar** (beta.82), parsed from the child's
  `frame K/N` lines, with the elapsed/remaining/fps detail line kept underneath; non-progress
  lines (resume notes, the ffmpeg step) leave the bar in place instead of blanking a long
  render's only visual anchor. Also fixed: a new run no longer inherits the previous run's
  failure reason in its status. This closes the 4K-silent-death item: the hardening it asked for
  (pipe-safe progress prints, the on-disk `render-status.txt` marker with `running` + pid →
  `complete`/`canceled`/`failed: why`) already shipped, so a future silent death is diagnosable
  from the frames folder alone.
- **Deep holds get their reference built BEFORE the camera arrives — the grand-tour livetest is
  clean for the first time ever (22 ok / 0 warn / 0 FAIL)** (beta.81). A hold keyframe with a
  large explicit `max_iter` needs a reference extension costing 25–90 s of bignum — and it could
  not even START until arrival: the lookahead deliberately builds with the short motion cap, and
  the reactive path's settled extension only fires once `interacting` drops at the hold, so the
  hold spent its whole window clamped at the previous keyframe's ask (hold-e82: a 20.6 s-stale
  reprojection; hold-e94: 100% capped-black at the stale 2M orbit while its reference was still
  building). A dedicated hold-prefetch slot now finds the next hold with an explicit ask past the
  motion cap, builds it at destination precision/ask during the glide (seeded from the cached
  orbit), and installs it inside the hold window. hold-e94 now renders BETTER than the old
  baseline (its higher-precision reference survives to the full 4M ask instead of a
  precision-cliff escape at 3.63M); baseline re-blessed. Also: every reference install is now
  traceable (`FRACTADYNE_TRACE=ref` "install v0:" lines).
- **The explicit budget respects latency floors — beta.79's deep-hold regression fixed**
  (beta.80). `--livetest` (its first run since beta.69) caught beta.79's 200 ms explicit target
  collapsing the grand tour's six deep holds from 480×270 to 16×16: a 16×16 mode-2 dispatch at a
  250k+ iteration ask measures ~250–330 ms **no matter how few pixels** (256 threads on
  quarter-million-step dependent chains are latency-bound — the codebase's oldest lesson, met
  from the shrink side), so every reading at the floor read "slow" and the controller cornered
  itself at the 4e6-step minimum with the pinned budget masquerading as converged. Two changes:
  the explicit target is now 400 ms (above every floor measured, still >2× under the ~0.9 s
  lethal band), and a latency-floor guard holds position — converged — when a small slow
  dispatch sits inside a 600 ms accept window, instead of shrinking into the corner. Floors past
  the accept window still shrink (a near-watchdog floor held in place is the beta.48 death loop;
  the honest fix for that regime is iteration chunking for floatexp, still open), and the
  auto-iter regime is untouched by construction. Also attempted and REVERTED same-day: pricing
  tour-glide frames at the depth cap — it rendered hard spar holds 100% black on `--livetest`
  (per-keyframe budgets exist precisely because the depth formula under-budgets hard fields).
  The livetest harness's budget walk is now traceable (`FRACTADYNE_TRACE=gpu` "lt" lines) — the
  regression was undiagnosable without it.
- **Explicit-count dispatches are now priced by MEASURED cost, not worst-case nominal**
  (beta.79). A scripted deep dive (5111×2158 window, ~1.29M explicit iterations at e216) rendered
  ~26-pixel blocks for most of the descent: the flat per-dispatch nominal cap (a device-loss
  guard) priced every dispatch at its zero-skip worst case, so cap-sized dispatches measuring
  54 ms real wasted 4× of safe headroom — while the frame budget sat frozen above the cap
  discarding every reading as undersized ("(settling)" forever). The budget controller now runs a
  separate explicit regime: it converges on 200 ms real (4.5× under the reproduced ~0.9 s lethal
  band), every growth step paced by a real measurement, ceilinged at 3× the old cap so even a
  total skip collapse between readings prices under ~600 ms. Same view: 3× the per-dispatch work,
  ~1.7× finer resolution, and the budget readout actually converges. Also: an unmeasured chunked
  opening dispatch no longer overshoots the bootstrap bound on large panels (the 256-iteration
  anti-thrash floor now applies only once a measurement exists).
- **"Prefer detail" no longer pixelates on a long dive** (beta.78). The stage-A cut froze every
  moving frame, which disabled the existing refresh-every-half-octave cadence — so a continuous
  zoom just magnified the frozen frame into ever-larger blocks (worse than the toggle off).
  Corrected semantics: the reuse-hold keeps reprojecting between refreshes exactly as before, and
  prefer-detail pins those periodic REFRESH frames to native resolution (instead of the adaptive
  motion resolution) — full-detail frames streamed at their real cost, with the hold never more
  than half an octave (~1.4×) past a sharp frame.
- **"Prefer detail while zooming" is complete — the settle is present-gated too (stage B)**
  (beta.77). With the toggle on, the view now never shows a partial composite: when rendering
  resumes after motion (or any refinement runs — settle tiles, chunked iteration, budget probes),
  the display keeps serving a snapshot of the last complete frame, geometrically tracked, while
  the new frame builds invisibly underneath — and reveals it whole when it finishes. Across the
  anti-alias ramp each revealed image is complete at its quality level. Interaction hands off to
  stage A's motion reprojection; everything stays within the bounded-dispatch machinery, so the
  wait is exactly as long as the render — never a risk.
- **"Prefer detail while zooming" (stage A)** (beta.76). A new Navigation toggle: while zooming or
  panning, the view keeps showing the last fully detailed frame — scaled and panned to follow the
  motion via the existing zoom-reprojection path — instead of re-rendering at reduced motion
  quality every frame (KF-style stepping). Rendering resumes in full when the motion pauses.
  Perturbation modes only (shallow direct views are cheap and sharp live either way); default off.
  The follow-up stage will present-gate the settle composite too (render the complete frame
  offscreen, swap it in whole).
- **Segment rendering for multiple machines: `--segments N --segment-index K`** (beta.75). Shard a
  tour's whole timeline into N contiguous, gap-free frame ranges and render only range K — run one
  shard per machine and the frames union to exactly the full video. Shard k covers
  `[⌊k·F/N⌋, ⌊(k+1)·F/N⌋)`, the formula that guarantees no missing or duplicated frames at the
  boundaries (pinned by a unit test across divisible, non-divisible, and more-shards-than-frames
  cases). Global frame numbering is kept, so the collected shards drop into one folder and the
  usual MP4 assembly works unchanged; combines with the chapter-level `--segment NAME` by
  intersection. `--dry-run` prints an invocation's exact frame range and exits without touching
  disk, so a farm script can verify its shards tile before committing hours of GPU.
- **Space no longer zooms while typing, and the player can switch scripts** (beta.74). The
  hold-Space continuous zoom read the key even while a dialog's text field owned the keyboard —
  typing a space into the "Script to current view" note nudged the zoom underneath; both Space
  readers now yield whenever any widget wants keyboard input, like the discrete hotkeys already
  did. And the playback transport gained a 📂 button: play a different script via the same picker
  as Tools → Play script, without closing the player first.
- **The Performance panel's FPS is now state-aware** (beta.73). The number was the raw repaint
  cadence — truthful about the UI loop, misleading about rendering: an idle settled view showed
  "1.0 FPS" (the heartbeat) while computing nothing, and a long capped refinement showed tile
  cadence as if it were completed frames. The line now says what the renderer is doing: `refining
  k/N (~m:ss)` during a settle grid (with progress and an ETA), `refining NN%` during a chunked
  progression, `building reference` while the orbit builds, `idle` when settled and quiet, and a
  real frames-per-second number only when frames genuinely render (interaction, palette/orbit
  animation, motion) — where the old number was already correct.
- **Spinner during long refinements, and the warning label moves as one unit** (beta.72). The
  "working" spinner previously showed only while a reference orbit was building — during the
  minutes-long capped settle/chunk refinement of an explicit-count view (reference done, tiles
  still landing) the view looked stalled; the spinner now also shows for those progressions
  (auto-iteration settles are sub-second and keep the old behavior). And the status bar's
  diagnostic label no longer breaks internally at the panel edge (the ⚠ stranded on one line,
  "iter capped" on the next) — it extends/moves as a single unit in both of its states.
- **The status-bar/settle feedback loop is fully closed** (beta.71). beta.70's reserved slot was
  not enough: an empty reserved allocation's height in a wrapped layout still differs from a
  rendered label's (measured: the bar oscillating 34↔41 px), and every bar-height change resizes
  the central panel — which the resize-detector rightly treats as an interaction, bumping the view
  generation and tearing down the settle grid. The result was a perpetual loop: label toggles → bar
  reflows → "interaction" → grid dies → re-render → counters flap → label toggles. The slot now
  renders the IDENTICAL monospace widget in both states — the label padded to the widest variant's
  length when a diagnostic binds, the widest variant drawn fully transparent when none does — so
  the bar's layout is invariant by construction. Soak at the affected view: zero panel resizes
  after startup, the settle grid completes to native and goes quiet. Two new gated diagnostics
  (`FRACTADYNE_TRACE=tile`: "active:" and "panel resize:" lines) make any future phantom
  interaction immediately visible.
- **The status bar's limit diagnostic no longer reflows the view** (beta.70). The "⚠ iter capped"
  (and siblings) label appears and disappears with live counters; at a window width where the bar
  just fit one line, its arrival wrapped the bar to two, shrank the view, and forced a re-render —
  whose counters then moved the label again (the same reflow family as the beta.58 cursor-readout
  fix). The diagnostic slot is now always present at a constant width, sized to the longest label
  via font metrics, blank when nothing binds.
- **Explicit-count dispatch cap — the third device-loss shape is closed, and deep explicit views
  render native via many safe tiles** (beta.69). A zooming crash on beta.68 revealed the mode-2
  (floatexp) sibling of the class: at a deep view with an explicit 4M count, the settle was
  composing the frame from budget-sized tiles that had converged to ~900 ms of unpreemptible GPU
  work each — the same intermittently-lethal regime proven twice on beta.67's climb soaks. The fix
  generalizes what those fixes learned: with auto-iteration OFF, **every single dispatch — tiles,
  chunks, and frames alike — is capped at ~2e10 nominal steps** (~60–200 ms real even with zero
  skip), replacing the narrower rebase-grind cap. Because the 900 ms convergence band is now
  unreachable by design, the tiled settle arms on a capped budget ("as converged as allowed") and
  its tile allowance grows to the full ceiling, so the native frame is composed from ~240 cap-sized
  tiles instead of resting at a coarse single-dispatch resolution. Verified at the exact crash
  view: native 1445×1134, six-minute soak, zero device loss. Auto-iteration views are untouched;
  the grand-tour livetest (tours run explicit counts) stays 22/22.
- **Iteration-range tiling extended to df32 perturbation — the pixelated spar view now renders
  at native resolution** (beta.68). beta.67 left a view with a huge explicit count over a short
  escaped reference resting at a safe but coarse resolution (79×62); the resumable chunked path now
  covers mode 0 as well as Direct, carrying δz, the floatexp derivative, and the reference position
  (rebasing across chunk boundaries) between bounded passes. The 197k× spar session at an explicit
  4,000,000 iterations now climbs to full 1445×1134 progressively — ~400 self-sized chunks
  (~12k iterations each, ~60 ms dispatches under the rebase-grind cap) — then rests quietly, with
  zero device loss over a 3-minute soak. Verified bit-identical to the single-pass render offline,
  including a deliberate 97-sample-reference rebase-storm case (5 `iter-chunk` checks, 0 texels
  differ). Also fixed two latent gates in the beta.65 direct chunking: non-holomorphic formulas
  (Tricorn/Ship/Celtic/Buffalo/Phoenix/Newton) and aux coloring methods (stripe/TIA/trap/
  decomposition) now correctly fall back to the single-pass path instead of chunking with wrong
  math. Floatexp (mode 2) chunking remains future work — its rebase-grind case stays safely capped.
- **The startup pixelation deadlock is fixed, and the rebase-grind regime is capped safely**
  (beta.67). Restarting into a view with a huge explicit iteration count left the screen at giant
  pixels forever: the frame budget can only climb when a measurement arrives, a measurement needs a
  dispatch, and a dispatch needs the frame to re-key — but at the 16×16 resolution floor one ×1.5
  budget step is too small to change the resolution, so the climb froze one step off the bootstrap
  (interaction used to mask this by re-keying every frame; before beta.65/66 this state usually
  crashed first). A paced budget-climb probe now forces re-measures on settled unconverged views,
  and the ratchet runs 16×16 → full budget-afforded resolution. Two climb soaks also proved that in
  the **rebase-grind regime** — an explicit count far beyond a short escaped reference, where BLA
  covers nothing and nominal cost is real cost — the controller's 900 ms dispatch target is
  reproducibly lethal on this hardware class, so that regime's single-dispatch allowance is capped
  at ~2e10 nominal (~60–90 ms): the view rests at a safe sub-resolution (79×62 at a 4M ask)
  instead of climbing into the device-loss band. Deep views (long references, BLA effective) and
  auto-iteration views are untouched. Native rendering of such an ask needs iteration-range
  chunking extended to perturbation modes — tracked.
- **Budget derate on reference-length collapse** (beta.66). A sibling of the beta.65 crash, hit
  while wheel-zooming on beta.65 itself: a multi-octave interactive jump re-picks the reference
  from millions of samples down to a short escaped one (90), per-step cost explodes (rebase every
  ≤90 steps, no BLA coverage), and the frame budget — measured at deep skip-effectiveness, sitting
  at its ceiling — mispriced the next dispatch into a device loss. The install derate now also
  fires on a length **collapse** (it previously only saw growth), dropping the budget to at most
  the bootstrap so the next frames re-measure from safe ground. Pinned by a pure-predicate unit
  test (the interactive jump has no scripted repro); a 60s scripted zoom-out at 4M iterations runs
  clean with no false trigger.
- **Iteration-range tiling: the zoom-out-from-deep device loss is fixed, and any explicit
  iteration count now renders safely** (beta.65). Zooming out from a deep multi-million-iteration
  view to a shallow one killed the GPU: the shallow view switches to Direct mode (no reference, no
  BLA skip), the huge count came with it, and one dispatch of `16×16 × 4M` real steps tripped the
  OS watchdog — the live cost-bound could shrink resolution and supersampling but never the
  iteration count, and capping the count would break the "explicit count honored verbatim"
  guarantee. The fix honors the count **across frames** instead: a Direct frame whose cost exceeds
  the budget renders through a new resumable path — one bounded pass over an iteration range per
  frame at FULL resolution (no more 16×16 collapse), carrying per-pixel state (z, dz, iteration,
  status) in ping-pong textures, the cursor advancing while the view holds still and restarting on
  interaction. Escaped pixels appear progressively; a settled view runs to completion and is then
  exact. The offline `render_iter_chunked` variant is verified **bit-identical** to the single-pass
  render (new `iter-chunk` selftest group, 3 cases, 0 texels differ). Verified live at the exact
  crash configuration (shallow view, 4,000,000 explicit iterations): no device loss, responsive
  throughout, the progression completes in ~22 bounded chunks. Suite 111/111, goldens 17/17,
  livetest 22/22, A1 verbatim intact. Devices that can't grant the 48-byte color-attachment limit
  the state textures need fall back to a bounded-and-capped dispatch (safe, capped image).
- **Offline tour render: per-frame cost and lookahead memory are now bounded** (beta.64). Two
  latent ways a long render could die are closed. (1) A tour frame's GPU dispatch is now split into
  tiles capped at a TDR-safe work budget — a shallow, all-interior keyframe asking millions of
  iterations previously issued one multi-second dispatch and lost the device; it now renders as many
  short tiles instead. (`ExportRequest` gained an optional `work_budget`.) (2) The reference
  lookahead (which builds frame N+1 while N renders) now checks available system memory first — a
  new `sysinfo::available_memory()` — and builds synchronously when a second big bignum reference
  wouldn't fit, instead of OOM-killing the render (which previously happened at frame 221/233 of a
  deep 4K tour). Deep BLA-skipping holds render a little slower as a result (the fixed budget
  over-tiles them); a measurement-based tile budget is TODO'd.
- **`--uitest` deep-band capture is now reference-complete** (beta.63). The live bands wait to
  screenshot until the progressive reference orbit stops growing (build finished) rather than on a
  capped-fraction heuristic, so the capture point is machine-independent. This surfaced a real
  finding — the deep floatexp view's reference length and iteration budget vary sharply by hardware
  (3080/Windows builds a 30k reference / 22k-iter budget → dark; 3070/Linux a 2M reference / 44k
  budget → detailed, same point + precision) — now tracked in TODO's Open bugs.
- **`--uitest`: scripted UI + live-render validation bundle** (beta.62). A new dev mode walks
  every UI screen (menus, all dialogs, panels, minimap, palette editor) and the live-render path at
  each mode band (Direct / df32 / floatexp), screenshots each via egui's viewport-screenshot
  round-trip, and writes a review bundle — `NN-screen.png` + `report.md`/`report.json` + `log.txt`
  — with a verdict per step (screenshot captured, frame not blank, live RenderMode matches the
  depth, a real iterate ran). It also resizes the window wide/medium/narrow and checks the status
  bar's height is **stable** at a fixed width (catching the one-line/two-line waver) and reports
  where it wraps. Runs under the real eframe loop (wrap with `xvfb-run` when headless); defaults its
  output to the mounted share, else `logs/`. Wired into `scripts/linux-report.sh --uitest`.
- **File dialogs remember the last directory** (beta.61). Every open/save dialog now seeds from
  a shared, persisted last-used directory and updates it on each pick, so opening a script, saving
  a `.fdn`, importing a `.kfr`, saving a report/benchmark, or choosing a render folder all reopen
  where you last were instead of resetting to a fixed default. Category memories (image-export
  directory, the last script's own folder) still take precedence when set.
- **"Script to current view" produced an unloadable file past ~1e19×** (beta.60). The zoom was
  written with a bare `{magnification}`, and Rust's `f64` Display never uses exponent form — so
  1e87 became an 88-digit integer literal that TOML rejects as an i64 overflow ("zoom too large
  to fit in the target type"). It is now emitted as a quoted scientific string (`zoom = "5.4e87"`)
  at every depth. The generator round-trip self-check gained a mid-depth (~1e85×) case that
  exercises the finite-magnitude branch the old past-f64 case skipped. Also: a script that fails
  to load now opens a dialog titled **"Could not load script"** instead of borrowing the
  benchmark window's "Benchmark results" title.
- **The 2:58 device loss and the black deep holds — one root cause** (beta.48–50). The tour
  camera ROUNDED a pinned-center glide's coordinates to the current depth's precision
  (`lerp(x, x)` is not the identity), and a rounded center is a genuinely different point whose
  orbit spuriously escapes at a precision-set length — every mysterious reference length of the
  release cycle (626, 602,516) was `escape(round(centre, bits)) + 1`, and the deep holds only
  ever looked healthy when such a numerically-escaped orbit slipped past the freeze guard. Three
  coupled fixes: exact pinned-center glides; a cliff rescue in reference selection (rescan at the
  build precision when no candidate survives — with a selftest pinning the exact bad pick); and
  the freeze guard now INSTALLS long partial references at a floor frame budget instead of
  refusing them, which retired the refused-extension rebuild loop and turned every known-black
  deep hold (1e61 / 1e63 / 1e82) green against the offline oracle. The frame-budget controller
  can also finally shrink below its own opening guess (its clamp used the bootstrap constant as a
  FLOOR — a safety valve that could not move toward safety), and the install derate no longer
  fires on ordinary partial-orbit growth, which had pinned the budget at its floor and rendered
  the whole deep chapter pixelated. Verified end to end: 0 device losses across the repro
  battery, the grand-tour live baseline all-green for the first time, and a 60-second
  `ultra-dive-e200` exercise tour (e30 → e200, five staged holds, all matching the offline
  oracle exactly) blessed as a standing gate.
- **An explicit iteration count is honored verbatim** (beta.53). Auto-iter OFF now means the
  count reaches the GPU untouched — 10,000,000 in the Iterations box used to render as ~82,000
  (the zoom cap × the adaptive boost silently applied). One shared formula now feeds both the
  dispatch and the adaptive probe's staleness gate, so the two can never drift; tour keyframes
  get their scripted budgets immediately instead of boost-climbing toward them.
- **`--version`, and a tour render that survives its parent** (beta.51). `--version`/`-V` prints
  one parseable line. The tour renderer's progress printing is pipe-safe (a parent GUI exiting
  used to PANIC the child mid-render), and the output directory now carries `render-status.txt`
  (`running` with pid → `complete`/`canceled`/`failed: why`), so an interrupted render is
  diagnosable from the frames folder alone.
- **Tours: `minimap` keyframe field** (beta.52) — scripts can show the minimap overlay while
  panning between locations (the grand tour now does); the viewer's own minimap/orbit toggles
  are restored when the tour ends.

- **A refused reference extension is no longer forgotten** (beta.47). The freeze guard drops a
  reference that is still partial past `LIVE_REF_CAP`, and recorded why — but any later install
  cleared that record, and two of the three rebuild triggers never consulted it, so the same
  doomed build could be requested again. Both are closed: the record now survives a shorter
  install (only a longer one, or a re-anchor to a different point, supersedes it), and a rebuild
  that can only be refused again is suppressed at the spawn. Scoped to settled builds past the
  cap — suppressing ordinary rebuilds too froze a deep hold on a 31-second stale reprojection.
- **Live-path regression gates** (beta.47). Goldens are offline export renders, so none of them
  can see a live-path bug. Two additions close that: `--livetest` is now graded against a blessed
  baseline (`--bless`, mirroring `--bench-matrix`) and fails on CHANGE rather than on failure, so
  a tour whose deep holds fail for a known reason can still be a green gate; and a new
  `live-res` selftest group asserts both halves of the frame-budget invariant — an unmeasured
  budget bounds the first dispatch, and does not bind the settled resolution. Suite 102 → 104.
- **Frame-cost measurement: no GPU left rendering at a third of its resolution** (beta.47).
  A device without `TIMESTAMP_QUERY` never published an iterate timing, so the frame budget sat
  forever on the bootstrap constant — a value chosen as a safe FIRST dispatch on unknown hardware,
  never as a statement about what a view can afford — and since beta.40 that floor drove the
  resolution shrink in every mode. Measured: a 1445×1134 panel at 2,000 iterations rendered at
  **504×396**, permanently, with the tiled settle also gated off. Now:
  - **An unmeasured budget may bound the first dispatch but never binds resolution downward.**
    Tiling no longer requires a measured budget, and a never-measured one may arm a grid — every
    tile is independently budget-sized, so this means more small dispatches, not a bigger one.
  - **A wall-clock fallback** takes over when timings stop arriving, tripped by OBSERVATION rather
    than by the capability bit, so a sink that silently never delivers is covered too.
  - **Timings are paired with their own dispatch's cost at the producer.** The readback lands 2–3
    frames late and a tiled settle dispatches every frame, so the app's single "last steps" slot
    was always describing a later tile; every reading was discarded as undersized and the budget
    froze. A settled view now ratchets to native resolution instead of stalling part-way.
  - `FRACTADYNE_NO_TIMESTAMPS=1` makes the whole path reproducible on hardware that has the
    feature, and `render::controller_props` pins the controller's properties in `cargo test`.
- **Playback & render reliability** (beta.37–46):
  - Tour centers parse at the tour's deepest precision (beta.37), and the lookahead no longer
    spins re-spawning builds (a live device-loss class, beta.38).
  - **A playback player**: scrub bar, width-stable transport, outlives the tour (beta.39).
  - **Frame cost is bounded in every arithmetic mode**, not just floatexp (beta.40); the budget
    can bootstrap on a static view instead of leaving it coarse forever (beta.41); a tour hold
    can no longer stall the clock indefinitely when a reference is refused (beta.42).
  - **Silent deaths are visible** (beta.43): aborts and out-of-memory kills now leave a crash
    report (allocator hook + unclean-exit marker + `--oomtest`).
  - Export/render dialogs gained standard size presets incl. ultrawide/DCI (beta.44–45), renders
    report failure reasons and disk-cost estimates up front (beta.45), and tour renders are
    RESUMABLE — re-run with `--resume` and only missing frames render (beta.46).
- **Live deep-dive pipeline** — a scripted dive now stays smooth to extreme depth:
  - `best_reference` candidate scoring **parallelized across all cores** (result-identical;
    ~12–14× — 796→55 ms at 1e400×, 7.6 s→0.6 s at 1e1216×), removing the stall that blurred
    live dives past ~1e400× into a monocolor reprojection (beta.7).
  - **Reference lookahead** — during script playback a queue of workers pre-builds the
    references the dive is about to need (targets bisected onto the script's future path,
    0.5-octave spacing tuned so the active reference's lag never clips the pacer/freeze
    thresholds), installing each as the dive arrives (beta.8–12).
  - **Pipeline pacing** — the tour clock dilates (and interactive zoom-in damps) when the
    reference pipeline lags: the dive slows instead of blurring (beta.7).
  - **Time-floored detail refresh** — the reuse-hold now also expires on time (~150 ms), so
    slow deep dives stream real frames instead of one per 0.5 octaves of zoom (beta.13).
  - **Motion-resolution controller redesign** — adapts only on intervals following a real
    re-iterate frame (reprojection frames carry no iterate-cost signal), proportionally from
    the raw interval; divetest-verified: 54–201 hitches/12 s → 0–4 at 1e100–1e400× (beta.15).
- **Updates & release tracks** — in-app update check against GitHub Releases (Help → Check
  for updates, optional on-launch check, `--check-updates`), persisted **Stable/Beta** track
  where Beta always offers the newest of either channel, an "Update available" dialog with a
  direct download link, and `release.yml` publishing `-beta` tags as pre-releases (0.2.39,
  beta.2, beta.4). The repository went **public** to enable the Releases API.
- **Tours** — **Tools → "Script to current view…"**: one-click dive-tour generator (notation
  caption, depth-scaled duration; deep targets use the pan-shallow-then-dive structure that
  keeps every frame centered on the target) (beta.5–6).
- **Transport controls for script playback** (beta.36) — restart / back 10 s / pause / stop /
  forward 10 s / speed (0.5–4×) / loop, as media icons in the status bar, appearing only while a
  script runs. This required making the tour clock an ACCUMULATOR (`cur_t += dt · speed`) rather
  than deriving it from a wall-clock origin: pause, seek and speed cannot be expressed by moving an
  origin the pacer is already moving for its own reasons. A seek moves the clock only — the camera
  follows through the normal sampling path, so scrubbing needs no special case anywhere else. The
  status bar also WRAPS now: it was a fixed row that silently clipped, which put the whole
  transport off the right edge on any window narrower than ~1600 px.
- **Render a script from the GUI** (beta.36) — a 🎬 button on the playback transport opens a
  "Render script" dialog: output folder, frame prefix, size, fps, supersampling, chapter picker,
  mp4, overwrite — seeded from the script's own `[render]` block — with a live frame count and a
  progress readout. It renders as a CHILD PROCESS (`--render-tour`) rather than in-process, which
  is the point: a deep tour render is the heaviest thing this app does and the failure mode on
  record is a lost GPU device, so in a child that kills the render and leaves the session alive.
  It also reuses the code path everything else is measured through. "Copy command" yields the
  equivalent command line.
- **Playback transport** (beta.36) — restart / back 10 s / pause / stop / forward 10 s / speed
  (0.5–4×) / loop, in a floating bar over the top-center of the view. It is not in the status bar
  because that bar is sized by its content: the center coordinates gain and lose digits as the view
  moves, so controls placed there slide horizontally under the cursor. Seeking moves the tour clock
  only — the camera follows through the normal sampling path — which required converting playback
  from a wall-clock origin (`now - t0`) to an accumulating clock, since a derived time cannot
  express pause, seek or speed.
- **The tour no longer flies through black** (beta.36) — a keyframe that changes both center and
  zoom interpolates them together, so leaving Seahorse Valley for Elephant Valley crossed the
  cardioid's interior while still at ~1e5×: every frame between them was solid black, and the
  status-bar screenshot that caught it showed an entirely black view. Landmarks are now approached
  and left the same way the deep dive already did it — zoom out in place, pan at the home zoom
  where the whole set is visible, then zoom in. Measured over the three affected chapters: frames
  more than 90% black went from 3 to 0. The general fix is a Van Wijk–Nuij path, which derives
  this in closed form rather than asking every author to remember it (TODO).
- **Script playback is visible in the status bar** (beta.36) — a spinner, `mm:ss / mm:ss (N%)`,
  and an explicit "waiting for detail" when the pacer has stopped the tour clock. A deep hold can
  legitimately sit on one frame for many seconds and the pacer deliberately freezes the clock while
  the renderer catches up, so a frozen percentage was expected behavior that looked exactly like a
  hang — it was reported as "the script stopped".
- **The grand tour's deep chapter descends at half the old rate** (beta.36) — it ran at ~1 decade
  per second, which no deep view can resolve at (the reference rebuild alone costs seconds past
  1e60×), so the camera outran the renderer. The regression holds doubled to 6 s (10 s at the
  final one) and the tour is 316 s rather than 232 s.
- **Live tour playback lost the GPU device — FIXED beta.36.** A regression from beta.35's settling
  change, plus a latent bug it exposed. Once holds settled, the progressive-AA ramp ran during
  playback and climbed to **ss=8 — 64 samples per pixel** — and the crash report's new live
  manifest states the frame exactly: `1431x1134 ss=8 iter=12000 steps=1.246e12 budget=4.000e8`,
  a trillion-step dispatch against a 4e8 budget. Three fixes:
  - **No settle AA ramp during scripted playback.** A tour's camera moves again in seconds, so the
    ramp (which exists to sharpen a view an idle *user* stopped on) bought nothing and cost
    quadratically. Settling during a hold is for the iteration budget and the reference build.
  - **The watchdog supersampling cap now exists in every arithmetic mode.** It was gated on the
    floatexp path (`max_ss_tdr = if is_fe {…} else { u32::MAX }`) — no cap at all elsewhere. The
    crash was at a *shallow* mode-0 view, and the same frame is reachable interactively with a
    high manual iteration count and AA 8, so this was a latent crash independent of tours.
  - **Live playback is no longer classified as an offscreen one-shot.** It paints the window every
    frame, so it must obey the measured frame budget and may use the tiled settle — being lumped
    in with `--render` pinned it to the pre-measurement ceiling and disabled tiling.
  - **New: the live path records a manifest.** A live device loss used to write `manifest:` empty,
    because only the *export* request builder set one — so an on-screen crash said nothing about
    the frame that caused it. This is what turned the diagnosis from inference into one line.
  - **New `--play FILE`**: start the GUI with a tour already playing, the only way to exercise the
    on-screen playback path from a command line (no headless harness reaches present/watchdog).
  - `[playback] settle_timeout` on the shipped tours is **15 s, not 90 s** — measured: at 90 s a
    live tour stalled (a 320-second stretch with no reference build at all), at 15 s it played
    steadily start to finish, 286 s of wall clock against an authored 232 s.
- **The live view no longer goes black during a scripted tour** (beta.35), plus the harness that
  found it:
  - **`--livetest`** — a headless harness that plays a tour through the *live* pipeline
    (`advance_playback_core` + `build_params`, exactly as `--divetest` does) but keeps the pixels,
    and at every keyframe hold renders the same view through the offline path as an oracle. The
    contract it enforces: *the live view should show what an offline render of the same view at
    the same iteration budget shows.* Reports excess blackness and sRGB difference per checkpoint,
    dumps live/truth image pairs for failures, and exits non-zero so it can gate a release.
  - **Fix: a scripted tour marked every frame as "interaction."** Playback stamped the interaction
    timestamp on every tick, so the view was permanently on the cheap moving path — correct during
    a glide, wrong during a hold. Because the adaptive iteration budget only measures and adapts on
    *settled* frames, it could never climb during a tour: measured at the three-spar holds, the live
    view ran at the unboosted depth cap (49k–83k iterations) against script budgets of 250k–4M and
    rendered **100% black at 1e61×, 1e72× and 1e82× where the offline render of the same view is 0%
    black**. Holds now settle, so the budget climbs and the AA/tiled-settle ramps engage.
  - **`[playback] pace` script option** — `realtime` (never dilate; what a benchmark wants),
    `adaptive` (default: slow down while the reference pipeline lags), or `settled`: stop the clock
    at each hold until the view has actually resolved, bounded by `settle_timeout`. Settling makes
    the budget able to climb; `settled` gives it the time to, since at depth convergence needs more
    settled frames than a few seconds of hold provides. The four deep shipped tours set it.
- **Tour script format v2 — BREAKING** (beta.34). v1 scripts are rejected with a migration
  message rather than mis-played; the six shipped tours are migrated. What changed and why:
  - **Absolute keyframe times** (`t` = the second the camera arrives, plus `hold`) replace
    cumulative `secs`. Inserting or lengthening a keyframe used to silently desync every
    caption after it.
  - **Per-keyframe `max_iter`**, interpolated geometrically along each glide. One script-wide
    budget cannot serve both a 1.33× home view and a 1e94× dive: an exact count made shallow
    frames cost minutes each, and a depth-scaled base left the deepest holds capped. The grand
    tour now spends 2 000 iterations on the whole set and 8 000 000 at 6.5e94×.
  - **`[render]` block** (size, fps, ss, prefix, out, mp4, iteration budget, HUD) so
    `--render-tour x.toml` with no flags reproduces the intended output; CLI flags override.
  - **`[[location]]`** named coordinates — a 120-digit dive center is written once and
    referenced by keyframes and annotations.
  - **One `[[annotation]]` array** tagged by `kind` (caption / callout / spotlight), replacing
    three parallel arrays, plus stable `id`s on keyframes and annotations.
  - **`[[segment]]` chapters** and `--segment NAME`: render one chapter in isolation, keeping
    the global frame numbering, instead of re-rendering a thousand frames to fix ten seconds.
  - **`[[palette]]` definitions** with a per-keyframe reference, interpolated between
    keyframes — static palettes, morphs, and cycling through one mechanism.
  - `zoom = "6.5e94"` strings replace `mag` / `mag_log10` and their precedence rule.
  - New `script` selftest group (5 checks): every shipped tour resolves, absolute timing and
    the geometric budget ramp, deep zoom strings past f64 range, ten malformed scripts
    rejected, and `--segment` lookup.
- **The deep-view rendering arc** (beta.19–33) — one Misiurewicz location family exposed eight
  distinct depth bugs; fixing them produced the adaptive machinery:
  - **Adaptive live iteration budget** (beta.19): the view measures its own capped-pixel fraction
    on the GPU and raises the iteration budget until the image resolves — no other renderer
    self-corrects a starved view live. Applied on motion frames too (beta.22), taught to climb
    through plateaus (beta.26) and not to give up on views needing a large boost (beta.32).
  - **Live palette auto-normalization** (beta.20) and **WYSIWYG exports** (beta.21): deep views
    stopped aliasing into noise live, and a GUI export now matches what the screen shows.
  - **The iteration ceiling lifted 500k → 10,000,000** (beta.28) with references that follow the
    budget (beta.27), a **1 GiB orbit binding (7.4M samples)** (beta.30), and **status-bar
    diagnostics that say which limit binds** — depth wall, reference clamp, iteration cap —
    instead of leaving a black screen unexplained (beta.31).
  - **GPU device-loss recovery** (beta.29–30): a lost device writes a crash report and restarts
    the app with the session intact; in-app issue reporting points at GitHub Issues.
  - **The grand tour** (beta.33): a 5½-minute scripted demo whose final chapter holds at every
    depth that ever broke the renderer — the demo reel is the regression gauntlet.
- **Navigation & mathematics** (beta.23–25): exact rational/complex coordinate entry
  (`-3/4`, `(1+i)*(1-i)/2`); **Newton–Raphson zoom** — jump straight to a minibrot's own scale
  with the atom-size estimate; **multiplier λ at Misiurewicz points**.
- **Window resize correctness** (beta.16–18): the "squashed view" resize regression fixed, with
  `--resizetest` and a real-window smoke test to keep it fixed.
- **Dev tooling** — `--bench-matrix`: a 22-segment path-coverage perf + regression suite
  (deterministic GPU-counter signatures vs a blessed baseline; its 20 fast segments joined
  `--selftest`, growing it 63 → **83 checks**) (beta.3); `--divetest`: a headless live-dive
  perf harness playing real-time tour windows per depth band through the actual playback
  machinery (beta.14); `--frametest --center`; per-frame live perf capture
  (`FRACTADYNE_PERF=1`).
- **UI** — bookmark thumbnails inline in the Bookmarks menu (0.2.37); the Controls panel
  scrolls when it doesn't fit the window (0.2.38); `Min motion resolution` tooltip documents
  the sharpness-vs-smoothness trade.

## 0.2.36

Released 2026-08-04 — the first stable release since v0.1.11, rolling up **0.2.1 – 0.2.36**.
Per-version detail is in the git history.

- **Validation corpus fully resolved — all 20 locations genuinely match Fraktaler-3, to
  4.6e1105×.** The chain of deep fixes: extended-range orbit samples (dips below f32's
  flush-to-zero no longer break rebasing, 0.2.6); palette-cycle aliasing at dense deep fields
  diagnosed as coloring, not rendering — fixed generally by `--normalize` auto-normalized
  export coloring (0.2.17); a missed rebase check at BLA-skip landings on near-zero orbit
  dips (0.2.18); KF/F3 zoom-definition alignment (`REFERENCE_HEIGHT` 3→4 — our magnification
  now equals F3's zoom, 0.2.21); location 07 replaced with a true F3 save (me30). Corpus
  regression gate (`generate_corpus.py --check`) + per-location `.fdn` repro files.
- **Diagnostics shipped end-to-end** (design/diagnostics.md D1–D4): log file, crash reports
  with breadcrumbs/manifest/backtrace, a liveness watchdog, `FRACTADYNE_TRACE` categories,
  perf JSONL, GPU event counters (per-tile u64 sums), hermetic streaming selftest
  (61 → 63 checks + 17 goldens; config reset at entry), `--selftest-filter/-list`, CLI exit
  codes on failure, and the DIAGNOSTICS.md operator manual (0.2.7–0.2.11).
- **Extreme-zoom stability** — the ~1e2100× freeze-on-load fixed by capping the LIVE
  reference-orbit length (`LIVE_REF_CAP`, 0.2.15 → 0.2.23/0.2.25/0.2.26 — pixels iterate past
  the short reference by rebasing, so borders still resolve); tiled settle sharpens settled
  deep views to native (0.2.4); export `OrbitTooLarge` guard (0.2.22); canonical e21000
  diagnostic location. Export throughput measured **on par with Fraktaler-3** (the old "50×
  slower" figure refuted; the cold cost is `best_reference` scoring — later parallelized in
  0.2.40-beta).
- **Features** — exact **feature finder** (Newton-snap to parameterized Misiurewicz points and
  minibrot nuclei + curated POI list, 0.2.32); click-to-zoom tool (0.2.24); File → Open
  handles `.fdn`/`.kfr` (0.2.27); **Report an issue** (pre-filled email + Gmail compose, type
  picker, optional system info, 0.2.28–0.2.31); Re/Im axis naming (0.2.20); UI placement
  reorg by intent (0.2.33); `min_motion_res` floor slider (0.2.34); `zoom=inf` fixed in deep
  `.fdn`/bookmarks (0.2.35); help contents + corpus share files (0.2.19); the
  M(4,1) three-spar guided tour.
- **Zoom-reuse groundwork** — `--reusetest` measured reprojection staleness (perceptual sRGB
  metric; nearest beats bilinear — the filter isn't the lever), staging the future
  during-motion refine (design/xaos-reuse.md, 0.2.12–0.2.14).

## 0.2.0

Minor-version milestone rolling up **0.1.29 – 0.1.68**: the deep-zoom stability +
performance line, responsiveness/watchdog hardening, and the validation corpus. Validation
grew from **55/55 checks · 4/4 goldens** to **61/61 · 17/17**, and the 6-phase refactor
completed. Per-version detail is in the git history.

- **Deep-zoom performance.**
  - **Reference-orbit reuse** — a deeper rebuild now *extends* the cached bignum orbit
    (byte-identical) instead of recomputing it, cutting ~20× off dive-rebuilds (the orbit build
    was ~90% of a deep frame); truncated *and* escaped/complete references are reused so the view
    keeps one reference across rebuilds instead of re-picking and "jumping," and the last deep
    view's reference persists across sessions. (0.1.47, 0.1.57, 0.1.64, 0.1.65.)
  - **Adaptive deep-motion resolution (AIMD)** — moving-frame resolution follows the measured
    frame time: raise it while frames stay near vsync (the BLA is skipping), back off when they
    run long. (0.1.66.)
  - **aux⇄BLA coexistence** — orbit-trap (point/cross/circle), triangle-inequality, and stripe
    coloring ride the BLA via per-node aggregates folded O(1) on a skip: ~146–150× faster at
    depth, still exact. Series approximation is skipped where the BLA is active (it subsumes SA's
    early skip) — ~8× faster deep builds. (0.1.35, 0.1.37, 0.1.38, 0.1.49, 0.1.55, 0.1.56.)
  - **Reuse-first zoom for mode 0** — periodic-refresh scaled-frame reuse extended to the
    df32-perturbation path so a continuous zoom stays sharp. (0.1.53, 0.1.54.)
- **Deep-zoom correctness & smoothness.**
  - **Frozen-frame reprojection & hold** — the last good frame is scaled+panned to follow the
    zoom between real frames, with periodic refresh, fixing "goes blocky past ~1e28×," the
    >1e100× slide/jitter/jumping, and the reduced-resolution reproject "floating circle." (0.1.36,
    0.1.44, 0.1.58–0.1.63.)
  - **Deep-exterior tiling fix (SA-vs-BLA)** — at a deep exterior spot every candidate reference
    escapes early with an early-iteration perturbation glitch that series approximation masks; a
    BLA view had turned SA *off* ("BLA subsumes SA"), exposing it as distorted tiling. Fixed by
    keeping the BLA but forcing SA back on for short escaped references; plus a zoom-out BLA
    rebuild window and zoom-out reprojection scaling. `best_reference` also deep-ranks survivors
    to prefer a full-render-surviving reference. (0.1.65, 0.1.67, 0.1.68.)
- **Responsiveness & stability.**
  - **Async / progressive deep navigation** — the cold-start bignum reference builds off the
    render thread with a "working" spinner and a coarse-then-full progressive reference, so deep
    jumps stay responsive; fixed an async cold-start GPU device-loss crash. (0.1.39–0.1.43, 0.1.48.)
  - **GPU-watchdog (TDR) hardening** — a hard per-frame cost cap for deep floatexp frames plus
    adaptive wall-clock AA that lets measured-cheap frames extend the cap, preventing the deep
    floatexp freeze (with ss=1-floor hardening for large panels). (0.1.45, 0.1.46, 0.1.51, 0.1.52.)
  - **Resize / zoom-out fixes** — render coarse while resizing, aspect-fit (not stretch) the
    frozen frame on resize, fix the deep df32 zoom-out UI freeze, throttle the perf-overlay
    repaint, and close a menu when navigation starts. (0.1.31–0.1.33, 0.1.36, 0.1.50.)
- **UI / branding.** Dark + light themes, Spline Sans typography, and the wordmark. (0.1.30.)
- **Tooling / validation.** GPU timestamp queries split iterate-vs-color GPU time in the
  profiling harness (0.1.34); a **Kalles Fraktaler ↔ Fraktaler-3 cross-check corpus** under
  `validation/corpus/` (documenting that F3's extended-exponent kernels render blank past ~1e13×
  on this GPU); box-zoom (`zoom_to_rect`) test coverage.
- **Refactor complete.** The 6-phase refactor landed (core / GPU-export / app-module splits, an
  intra-crate `src/ui/` split, enum dispatch, structured `AppError`); the workspace slimmed
  **9 → 7 crates** as the empty `fractadyne-ui` / `fractadyne-fractals` stubs were retired
  (`fractadyne-render` remains the one reserved stub). Behavior-preserving throughout — goldens
  bit-identical at each step.

## 0.1.28

- **Refactor Phase 0 — guardrails & robustness** (behavior-preserving; see `REFACTOR-PLAN.md`). No
  change to rendered output — verified by the golden self-test (55/55 checks, 4/4 images identical).
  - **Lint gate:** added `[workspace.lints]` + per-crate `[lints] workspace = true` and a `rustfmt.toml`
    so clippy/format policy is shared and enforceable. `cargo clippy` is now warning-clean (0/0);
    applied all machine-applicable fixes.
  - **Panic hardening:** a missing wgpu backend now exits with a clear message instead of a Rust panic;
    the tour encoder thread pool recovers from mutex poisoning instead of cascade-crashing.
  - **Readability:** added a numeric-abbreviation glossary to the `fractadyne-core` module header and
    `SAFETY:` comments to the three Win32 FFI blocks.
  - Regenerated `TOURS.md` (its schema-drift guard test had been failing); rounded out workspace
    package metadata.

## 0.1.27

- **Export timing.** The Export dialog now shows a live **Elapsed:** readout while an export is in
  flight (including the off-thread reference build for a deep export), and the completion status
  line reports the **total time** — e.g. `Saved 3840×2160 → … (in 12.4s)`. The headless `--render`
  CLI prints the same total.

## 0.1.26

- **Fixed exported PNGs looking desaturated / washed out versus the live view.** The renderer is
  display-referred: `fs_color` writes palette colors straight into a **non-sRGB** framebuffer
  (egui-wgpu picks `Bgra8Unorm`/`Rgba8Unorm`), so the live view is already WYSIWYG. The PNG
  exporter was applying a second linear→sRGB transfer on top of those already-sRGB values, which
  lifted the shadows and drained saturation. PNG export now **quantizes the colors directly**, so
  the file matches the live framebuffer byte-for-byte. The OpenEXR master gets the inverse
  (sRGB→linear) so it remains a correct **linear** container that reproduces the same look. Golden
  images were re-blessed against the corrected output (all 55 numeric self-test checks unchanged).

## 0.1.25

- **Export target-directory picker.** The Export dialog now shows the target **Folder** with a
  **Choose…** button (a directory picker), and **Export** saves straight into it with an auto
  timestamped name — no save dialog to navigate each time. The folder persists across sessions. A
  **Save as…** button keeps the old flow (pick the file name + location).

## 0.1.24

- **Fixed the export stretching the fractal when the aspect ratio differs from the view window.**
  Choosing a fixed export aspect (0.1.20) overrode the image height but kept the window's complex
  span, so the GPU (which derives the per-texel step as span ÷ resolution per axis) mapped the
  window's vertical span across the new height — squashing/stretching the image. The vertical span is
  now set to keep the per-texel step isotropic (`span_y = span_x × height/width`), so a fixed aspect
  shows more/less vertical extent at the correct proportions, centered. No-op for "Match window".

## 0.1.23

- **Location HUD works in dual view** (was incorrectly grayed out). The HUD reflects the map /
  Mandelbrot view's zoom + center and lands on the image's top-left (the map panel of a side-by-side
  stitch).
- **Extended the deep-export freeze fix to dual view.** 0.1.22 moved the reference build off the UI
  thread only for single-view exports, so a deep *dual* export still froze. Now the (slow) map
  reference builds off-thread for dual too; the shallow Julia panel builds instantly when it lands.

## 0.1.22

- **Fixed the app freezing ("Not Responding") when exporting at extreme zoom.** A deep export built
  the bignum reference orbit (and ran glitch correction) *on the UI thread*, so at depths like
  1e1000×+ with hundreds of thousands of iterations the whole app locked up for minutes. Deep
  single-view exports now build the reference **off the main thread** (the dialog shows
  "Preparing — building reference…" and the UI stays live), then render on the background worker with
  progress + cancel — reusing the pre-built reference (no rebuild). Glitch correction is skipped at
  that depth (its multi-pass re-render would re-block the UI); a note and a **Glitch correction**
  checkbox were added to the Export dialog. Shallow / dual exports are unchanged.

## 0.1.21

- **Location HUD option in the Export dialog.** A new **"Location HUD"** checkbox burns the
  zoom-level + coordinate panel into the top-left of the exported image (single view; scales with the
  output). Previously the HUD was only reachable via the `--show-location` CLI flag. The setting
  persists. Implemented by pre-rasterizing the HUD into a premultiplied overlay on the main thread
  (the background export worker has no egui font context) — the live view / tour frames share the
  same rasterizer, so the look is identical.

## 0.1.20

- **Fixed the Export dialog showing "W × 1 px" at deep zoom**, and added an **aspect-ratio
  selector.** The dialog derived the preview height from `complex_span`, which saturates to 0 past
  ~1e308× → a bogus 1-px height (the *render* was always correct — it uses the pixel aspect). The
  height display now uses the same pixel-aspect math as the render. New **Aspect** dropdown: *Match
  window* (default) or a fixed ratio (16:9, 16:10, 3:2, 4:3, 1:1, 2:3, 9:16, 2:1); a fixed ratio
  renders that many rows centered on the same center. Persisted.

## 0.1.19

- **"Live render budget" slider (detail vs. speed at deep zoom).** The work budget that decides when
  the live view drops to a box-filtered reduced-resolution upscale (the "soft" look at extreme depth
  on large windows) is now a tunable multiplier (side panel → Navigation, 0.25×–8×, persisted).
  Higher renders the live deep-zoom view at fuller resolution (crisper) at the cost of frame-rate and
  GPU-watchdog margin; exports are always full resolution regardless.

## 0.1.18

- **Esc reliably stops auto-zoom.** Escape is now one of the auto-zoom loop's own interrupt inputs
  (alongside click / scroll / Space), so it stops the dive directly — including deep in a stepped
  dive — rather than relying only on the top-level key handler.
- **`--selftest` golden images are now deterministic and robustly located.** The golden-regression
  renders pin *every* render-affecting field explicitly — in particular the palette animation (a
  saved "Random gradients" mode would otherwise make `active_stops()` return a random palette and
  fail the goldens on a loaded session). The goldens are also always read from the canonical
  `validation/golden/` regardless of `--out` (previously `--selftest --out <elsewhere>` looked for a
  `golden/` next to the report and silently reported a fake `maxΔ 255` failure), and a missing /
  wrong-size / errored golden now reports a distinct reason instead of masquerading as a pixel diff.
  Goldens remain bit-identical (4/4, maxΔ 0).

## 0.1.17

- **Auto-zoom toolbar button.** A 🛸 button in the toolbar's navigation group toggles auto-zoom and
  stays **highlighted while it's running** (click it to stop) — so you can see at a glance that the
  hands-free dive is active without watching the View menu. Disabled in dual view (single-view only).
- **Deep-zoom sample location + updated sample render.** Added `scripts/deep-sample.fdn`, a
  Mandelbrot location at **~1e1108×** with a ~1138-digit center (loadable via File ▸ Open view /
  Share location). `scripts/render-deepest.ps1` now renders *this* location instead of the tour
  endpoint — reading the center + scale from the `.fdn` and converting `upp_log2` to the renderer's
  `--zoom-log2` (`L = log2(3/height) − upp_log2`). Verified it reproduces (real structure, not a
  blank) at the location's 500k-iteration budget.

## 0.1.16

- **Fixed the deep auto-zoom showing a blank colored square.** In the stepped deep dive, every
  frame was flagged as "moving," which triggered the smooth-motion freeze that never renders a real
  floatexp frame — so the held frame kept scaling down until only the uniform fill was left. The
  stepped dive now renders a **real full frame between jumps and holds it on screen while the next
  one computes** (it waits for a depth-matched reference before each jump, so no blanks and no
  spin). You watch a slideshow of real deep frames instead of a colored square.

## 0.1.15

- **Auto-zoom: adjustable dive limit + a stepped deep-dive mode.** The hard ~1e271× cap is gone.
  A new **"Auto-zoom dive limit"** slider (side panel → Navigation, persisted) sets where the
  hands-free dive (A key) stops, from 1e30× to 1e5000×. Up to ~1e271× it glides smoothly as
  before; past that — where each frame is too slow to animate — it switches to a **stepped dive**:
  pick the detail-richest target, jump the zoom ×4, render, repeat. Choppy, but it reaches extreme
  depth quickly. Target re-evaluation is now **adaptive**, spacing out as frames slow with depth
  (≈ once per rendered frame when deep) instead of a fixed 0.35 s, so it doesn't pile up work it
  can't keep up with.

## 0.1.14

- **`scripts/render-deepest.ps1`** — reproduces the deepest zoom the project documents: the
  Misiurewicz spiral at the endpoint of `tours/deep-spiral-dive.toml`, ~**1e420×** with a
  ~464-digit center. It reads the coordinate + depth straight from the tour (so it stays in sync),
  renders one still with an iteration budget matched to the depth (~220/octave), and reports timing
  — a genuine stress test of the deep-zoom pipeline. Verified end-to-end.
- **Softened "unlimited" zoom claims to concrete, verifiable ones.** The depth is bounded by
  coordinate precision and the iteration budget, not a fixed wall — so the docs, in-app **Help**,
  and code now say **"extreme deep zoom"** with real numbers (cross-checked against Fraktaler-3 past
  1e300×; the bundled tour reaches ~1e420×) instead of "unlimited." Technical accuracy over
  marketing.

## 0.1.13

- **Restartable tour renders** — a long `--render-tour` that gets interrupted can now be resumed.
  The new **`--resume`** flag keeps the frames already on disk and renders only the missing ones
  (no per-frame prompt), so you pick up where it stopped instead of starting over.
- **`scripts/render-spiral-dive.ps1`** uses this: if the target folder already has frames it checks
  the last frame's resolution and a saved `render.manifest.txt` against the current settings, warns
  about any mismatch (resolution / fps / supersampling / HUD), and offers to **Resume** or start
  **Over**. On resume it re-renders the final frame in case it was cut off mid-write. The script
  also now burns the location **HUD** into frames by default (disable with `-Hud:$false`).

## 0.1.12

- **Reset application state** — a way to wipe all saved data (session, bookmarks, thumbnails)
  and start fresh, from both the UI and the command line:
  - **File ▸ Reset application state…** opens a confirmation dialog that spells out exactly what
    will be deleted and where, and doesn't touch anything until you confirm. After a reset the
    current session isn't re-saved on exit, so defaults load next launch.
  - **`fractadyne --reset-state`** does the same headlessly, printing a warning and requiring you
    to type `reset` to confirm (`--yes`/`-y` skips the prompt for scripting).
- **Versioned session file + newer-version warning** — the saved session now carries a
  `state_version`. If a session was written by a newer Fractadyne than the running build can fully
  account for, it's loaded best-effort and the app warns (a toast) rather than silently
  misinterpreting it. Legacy files (no version) still load as before.
- **`FRACTADYNE_CONFIG_DIR`** environment variable overrides where state is stored — useful for
  sandboxing/portable installs, and so the destructive reset can be exercised against a throwaway
  directory. The **Help ▸ About** section now shows where your state lives and how to reset it.

## 0.1.11

- **Third-party license notices** — the bundled dependencies' licenses are now reproduced in
  `THIRD-PARTY-NOTICES.md` (generated with `cargo-about`; shipped with the download) and are
  viewable in-app under **Help → Licenses** (with a "Copy all notices" button). This satisfies the
  MIT/BSD/Apache/Zlib/Unicode/font notice requirements for the statically-linked binary, and calls
  out the one MPL-2.0 dependency (`option-ext`) and its source. The existing **Help → Acknowledgments**
  already credits the deep-zoom algorithms and libraries.

## 0.1.10

- **Fixed a deep-zoom "Not Responding" hang** — a fast dive (a tour, or holding zoom) crossing into
  the floatexp range (past ~1e28×) could freeze the app for seconds per frame. Root cause: the
  floatexp iterate shader spins when its reference/BLA fall behind a fast dive, and since GPU pixels
  run in parallel the slowest pixel stalls the whole frame — blocking the UI thread. Deep floatexp
  *motion* now reprojects the last good frame (smooth + responsive) and snaps to full detail when a
  fresh reference lands or the view settles; the offline `--render-tour` export is unaffected (full
  detail per frame). *(Live preview of a very deep dive is still soft while moving — an inherent cost
  of high-precision rendering; see `design/multiref-live.md`.)*
- **Faster floatexp normalization** — the extended-range `fe_norm`/`sf_norm` now use `frexp`/`ldexp`
  (ALU bit-ops) instead of `log2`/`exp2` (GPU special-function unit). Bit-identical output; a small,
  never-worse win in the deep-zoom loop.
- **Dev:** `--refdiag` samples reference-orbit lengths across a view (diagnoses deep-zoom cost).

## 0.1.9

- **Ultra-deep-zoom benchmark** — the standardized benchmark gains a **Depth** control: *Standard*
  (1 → 1e12×) or **Ultra deep** (1 → 1e28×, past f64's range, exercising the floatexp/BLA deep-zoom
  path far harder). CLI: `--depth standard|ultra` (or `--ultra`). The report records the depth.
- **Benchmark quality-of-life** — reports now include the **run date** (UTC); the standardized run
  shows a **spinner + per-pass progress bar** and advances one dive-frame per event-loop tick, so the
  window stays responsive and cancellable throughout (it no longer blocked on a whole pass); and the
  results window has a **"Run again…"** button that reopens the configuration dialog.
- **Guided-tour callouts no longer overlap** — landmark callout labels (and the title/caption text)
  now use collision-avoidance placement, so a tour's intro annotations stay legible instead of
  stacking on top of each other. Applies to live playback and exported tour frames.

## 0.1.7

- **Standardized benchmark + burn-in** — the benchmark now has two modes. **Current settings** plays
  the fixed deep-zoom tour into the live view exactly as before (measures your window/resolution and
  active settings). **Standardized** pins *every* render setting — Mandelbrot / smooth / Ember, 2× SS,
  depth-adaptive iterations, series-approx + BLA on, glitch off — and renders a fixed 60-frame dive to
  1e12× **offscreen** at a chosen resolution (**720p / 1080p / 4K / 5K×2K**), so 4K/5K work regardless
  of monitor size and the score means the same on every machine. The report now records the full
  settings block (resolution, SS, iteration policy, deep-zoom flags, dive) alongside the CPU/GPU/RAM
  facts. **Burn-in** repeats the standardized run N times and reports per-pass FPS, a stability
  std-dev, and a first-vs-last **throttle** delta — revealing thermal/clock decline under sustained
  load. In the GUI: *Tools → Benchmark…* (mode / resolution / burn-in dialog; runs a pass at a time so
  the window stays responsive and cancellable, then restores your live view untouched). Headless:
  `--benchmark-std [--res 720p|1080p|4k|5k] [--burnin N]` (`--out` saves the report).

## 0.1.6

- **Progressive settle anti-aliasing** — when the view settles it no longer jumps straight to full AA
  in one (potentially long) frame. Instead the AA ramps **1×→2×→4×→… up to your chosen level over
  consecutive frames**, each scheduling the next. So a heavy view (deep / high-iteration / dual /
  high AA) shows an instant coarse frame the moment you stop and refines to full quality, keeping
  interaction fluid instead of freezing on every stop. Per view (`settle_frame[2]`), reset while
  moving. *(The final full-AA frame on a very heavy view is still one expensive frame — its inherent
  cost — but you see near-final quality several fast frames earlier, and can move on before it.)*

## 0.1.5

- **Dual view: per-view settle** — driving the Julia `c` by moving the cursor over the Mandelbrot
  panel no longer forces the (unchanged) Mandelbrot panel to re-render at the coarse "moving"
  resolution. The interaction/settle timer is now tracked per view (`settle_t[2]`), so only the panel
  that actually changed drops quality while moving; the other stays sharp and its cached iteration
  texture is reused (just re-colored). This also lifts interaction FPS in dual view, since only one
  panel re-iterates during cursor movement. *(The settled frame rate on a heavy view — dual +
  Multibrot³ + 8× AA + animated relief lighting — is dominated by the anti-aliased color pass; lower
  the AA or turn off light rotation for a higher idle FPS.)*

## 0.1.4

- **Phoenix 3D relief lighting + distance glow** — these need the orbit derivative `dz/dc`, which the
  shader only tracked for the analytic families (formula ≤ 3), so Phoenix rendered flat. Phoenix is
  analytic, so it *can* have them: added its two-term derivative recurrence `D' = 2·z·D + [1] −
  0.5·D_{n-1}` (with a previous-derivative register) in all three render paths — direct, df32 (mode 0),
  and floatexp (mode 2) — and enabled the normal/DE output for it. Relief lighting and distance glow
  now work on Phoenix at any depth. (The abs families stay unlit — they're non-differentiable at the
  abs folds; only the analytic families + Phoenix qualify.) Verified visually + selftest 55/55.

## 0.1.3

- **Dual-view glitch correction** — glitch correction now applies to **dual exports** too (both the
  side-by-side and separate-files layouts, and the CLI `--render` + in-app export paths), correcting
  each panel through the same validated multi-reference loop. Refactored the export paths onto a
  shared `render_export_view` / `export_corrected_sync` helper. Verified: a dual Mandelbrot panel is
  byte-identical to the single-view corrected render; side-by-side stitches correctly; selftest
  55/55, goldens 4/4. Completes the "full glitch correction" export coverage (live-view correction
  remains, deferred as it would touch the fragile live pipeline).

## 0.1.2

- **Phoenix deep zoom** — the Phoenix family (`z' = z² + c − 0.5·z_{n-1}`) now perturbation-deep-zooms
  like the other families (previously direct-only, ~1e6×). Its two-term recurrence needed care: the
  GPU carries an extra `δz_{n-1}` register and, on rebasing, the previous term is rebased to the full
  value (rebase-to-0 works because the reference's `z_{-1} = 0`). Implemented in both the df32 (mode 0)
  and floatexp (mode 2) paths + the bignum reference. **Rigorously validated:** two new self-test
  checks show mode-0 perturbation matches the direct path to **mean Δ 0.007 iter** (0 pixels off by
  >2) and floatexp matches df32 exactly, on the smooth region at 1e5×. (Newton stays direct-only —
  it's convergence-based, with a nonlinear, coloring-incompatible perturbation.)

## 0.1.1

- **Glitch correction on by default** — multi-reference (Pauldelbrot) glitch correction, previously
  an opt-in export toggle, is now **on by default**, so shared images are glitch-free out of the
  box. The GPU flags glitched pixels (|z|² < 1e-4·|Z|²) and the CPU drops fresh references into the
  worst regions and re-renders until clean (up to 64 refs). Bounded to ~32 MP / the GPU texture
  limit and non-aux coloring; larger images and the live view fall back to the plain path (a VRAM
  cap was added so the default can't OOM big exports). New `--glitch` / `--no-glitch` CLI overrides.
  Verified: fixes real glitches at a deep seahorse spot (63 px changed vs uncorrected at 1e13×);
  selftest glitch checks pass (7 refs, 0 residual); goldens 4/4. *(Still to come: dual-view export
  correction and live-view correction.)*

## 0.1.0

Baseline for tracked versioning. Notable capabilities already present:

- **Deep zoom** — arbitrary-precision center, df64 reference orbit, df32 GPU
  perturbation with Zhuoran rebasing, hybrid direct/perturbation crossover; clean to
  ~10²²×. Generalized to Multibrot 3/4/5 and Tricorn in both Mandelbrot and Julia modes.
- **Fractal variety** — 10 escape-time families with per-fractal info panels.
- **Dual linked view** (Mandelbrot ↔ Julia) with per-view reference caches, Julia pin.
- **High-res export** — tiled PNG / OpenEXR with reloadable metadata, gallery browser,
  background rendering, progress + cancel.
- **UI** — combined menu/toolbar with icons, docked performance panel, animated
  zoom-home, fullscreen (Esc to exit), interactive orbit overlay (tapered gradient,
  racing-dot animation, normalized full-view mode), palette cycling animation.

### Added (post-baseline, this session)

- **Guided-tour captions + version tracking** — camera-tour scripts (`Tools → Play script…`,
  `--render-tour`) can now narrate: `[[caption]]` entries with `text` (multi-line), `at`/`secs`
  timing (independent of keyframes), `pos` (top/center/bottom), `fade`, and `size`. Captions ease
  in/out, wrap, and sit centered on a soft dark backing; they render live over the fractal **and**
  burn into exported tour frames. Scripts also declare a `format_version`; loading a newer script
  warns (schema is additive, so old scripts keep playing).

- **Guided-tour callouts** — `[[callout]]` entries point a labeled amber marker (ring + leader
  line) at a fractal coordinate (`center_x`/`center_y`), **anchored in fractal space** so it tracks
  the spot as the view pans/zooms (new exact-at-any-depth `Viewport::complex_to_pixel`). Timed like
  captions (`at`/`secs`/`fade`), rendered live and burned into exported tour frames; off-screen
  anchors are skipped.

- **Guided-tour spotlights** — `[[spotlight]]` entries dim everything outside a soft circle centered
  on a fractal coordinate to draw the eye, with `radius`/`softness`/`dim` and `at`/`secs`/`fade`.
  Applied in the color shader (aspect-corrected, so the circle is round; live and export identical)
  and anchored via `complex_to_pixel` so it tracks its point; the dimming eases with the window.

- **Guided-tour easing + holds** — keyframes take a per-segment `ease` (`smooth` default, `linear`,
  `smoother`, `in`, `out`) for the glide arriving at them, plus `hold` seconds to pause at a
  keyframe before the next glide. `Playback::sample` splits each segment into a hold + an eased move
  phase. This completes the guided-tour feature (captions, callouts, spotlights, easing/holds, and
  version tracking — all rendered live and into `--render-tour` movie frames).

- **Deep-zoom tours** — tour keyframes can now express zooms past f64's ~1e308 ceiling via
  `mag_log10` (e.g. `mag_log10 = 420` for 1e420×), and a script `palette` field sets a preset so a
  tour colors consistently regardless of the session palette (a binary palette rendered deep
  exterior-only views as one flat color). `--render-tour` also forces zoom-appropriate iteration
  counts so deep frames resolve. Ships example tours in `tours/`: a dive to a real minibrot
  (~1e30×) and a dive to an endless spiral (~1e420×).

- **Tour dual view / Julia sets / orbits** — keyframes gained `dual` (linked Mandelbrot + Julia
  side-by-side), `julia_re`/`julia_im` (pin the Julia parameter c), and `orbits` + `orbit_re`/
  `orbit_im` (overlay the escape-time orbit at a point). Applied live (with the c-marker on the
  Mandelbrot) and rendered into `--render-tour` frames (dual stitched side-by-side; orbit path
  rasterized). New example tour `tours/julia-and-mandelbrot.toml` teaches the Julia↔Mandelbrot
  relationship (connected vs. dust) and what the orbit means. The Julia parameter `c` (and the
  orbit point) interpolate smoothly between keyframes, so the Julia set *morphs* continuously as
  `c` glides along its path rather than jumping.

- **`--size` accepts `WIDTHxHEIGHT`** — previously `--size 5120x2160` silently fell back to the
  1280×720 default (only a bare width parsed); now both `--size 1920` and `--size 5120x2160` work,
  for `--render` and `--render-tour`. Explicit `--height` still overrides. Each dimension is clamped
  to 16–16384 px.

- **`fractadyne --help` / `-h`** — prints the full command-line reference to the terminal and exits.
  Both it and the in-app **Help → Command line** window now render from one shared `CLI_REFERENCE`
  table, so they can't drift out of sync. Also accepts Windows-style `/?`, `/h`, `/help` (and `-?`).
  An **unrecognized option** (e.g. a typo'd `--rendr`) now prints the reference to stderr and exits
  non-zero instead of silently launching the GUI — the known-flag set is derived from the same
  table, and only `--long` tokens are checked so negative-number values (`--center -0.5 …`) are
  never misread as flags. Docs (README, STATE) refreshed to match.

- **Location HUD on renders** — `--show-location` (alias `--hud`) burns a small overlay into the
  top-left of each rendered frame: zoom level (amber) + full-precision center coordinates (`re`/`im`).
  Works with `--render` and `--render-tour`; a tour can also set `show_location = true`. Uses the
  same deep-precision coordinate formatting as the live status bar.

- **Tour-script reference ([TOURS.md](TOURS.md))** — a complete field reference for the tour `.toml`
  schema (every table + field, types, defaults, a worked example), **auto-generated** from a schema
  table colocated with the serde structs. `fractadyne --dump-tour-schema` prints it (regenerate with
  `--dump-tour-schema > TOURS.md`); a test fails if the checked-in file drifts, so it can't rot.
  Refreshed `scripts/tour.example.toml`'s header and linked the reference from the README.

- **Response files (`@FILE` / `--args-file FILE`)** — read command-line arguments from a text file,
  spliced in place. Whitespace-separated tokens, `#` comments, and `"quotes"` for values with spaces;
  nestable (bounded). Keep a whole render/tour invocation in a file and run `fractadyne @render.args`.

- **Tour frame naming + overwrite guard** — `--render-tour` frames are now named
  `<prefix>_00000.png`, where `--prefix NAME` overrides the default (the tour script's file name;
  `frame` if none). The mp4 default follows suit (`<prefix>.mp4`). Before clobbering an existing
  frame it prompts on the terminal — **[y]es / [a]ll / [n]o / [q]uit** — with `--overwrite` (`-y`)
  to skip the prompt. When stdin isn't a terminal (automation) it errors with that hint instead of
  hanging.

- **Pipelined tour references** — `--render-tour` now computes frame N+1's arbitrary-precision
  reference (orbit + series approximation + BLA) on a worker thread while frame N renders on the
  GPU, so the deep-zoom bignum stall overlaps the render. The export reference path was unified onto
  the same `recompute_worker` the live view uses (one implementation, no divergence). Byte-identical
  output (verified); ~1.2× on a shallow mode-0 dive, more on deep large frames where the reference
  is a larger share of per-frame cost. Gated to single-view frames; falls back to synchronous
  (always correct) for dual/Julia-changing frames.

- **Pipelined tour encoding** — `--render-tour` now compresses PNGs on a small background thread
  pool while the next frame renders, instead of blocking on each `write_png`. Frame output is
  byte-identical (verified); the win grows with resolution (PNG deflate of a 4K/5K frame is tens to
  hundreds of ms that now overlap the render). A ~1 GB in-flight budget bounds memory (backpressure).

- **Tour → mp4 in one step** — `--render-tour … --mp4 [PATH]` assembles the rendered PNG sequence
  into an H.264 mp4 via ffmpeg (kept alongside the frames; PATH defaults to `<out-dir>/tour.mp4`).
  Rendering now prints live progress — frames done, elapsed time, ETA, and frames/sec — and reports
  total render + encode time when finished. Without ffmpeg on PATH the frames are still written and
  the exact assemble command is printed.

- **End-of-script message** — when a tour finishes playing, a toast reports "Script finished — …".

- **No freeze at the df32→floatexp crossover** — a fast live dive crossing ~1e28× could hang the
  app: the first floatexp frames run the full iteration count (BLA is still building off-thread),
  and at native resolution that single frame could trip the GPU watchdog. The interacting work
  budget is now shrunk for the costlier floatexp path, so resolution drops during motion instead
  of the frame stalling; settle frames (reference + BLA landed) keep full quality.

- **Zoom-reprojection (smooth deep dives)** — during the brief reference rebuild at extreme depth
  the held frame now scales + pans to follow the ongoing zoom instead of freezing, so the view keeps
  moving smoothly until the fresh reference snaps in. Generalizes the pan reprojection with a scale
  factor (a shader `uv_scale`); pure pan is unchanged.

- **Discreet "Fd" watermark** — a small brand mark in the lower-right of the live view and exported
  images, using the header wordmark's font: **F** in the light brand text color, **d** in the amber
  accent (matching "Fractadyne"). Sized ~2.6% of the frame (≈20–30 px on screen) with a soft dark
  halo so it stays legible on any background. Drawn with the egui painter live, and rasterized from
  the same font atlas + alpha-blended into exports (built once on the main thread; the export worker
  has no egui context). On by default; toggle in the control panel ("Fd watermark") or via
  `--no-watermark` / `--watermark`. Persisted; excluded from the self-test goldens (math only) and
  from the raw `--render-iter` data EXR.

- **Off-thread reference recompute (no more deep-zoom stalls)** — the slow arbitrary-precision
  recompute (reference orbit + series approximation + BLA tree) now runs on a worker thread; the
  live view keeps drawing with the cached reference and swaps in the fresh one when it's ready
  (only the first, cold-start reference is synchronous). Deep-zoom settle/motion no longer hitches:
  measured via the new `--frametest` harness on a 1e30× dive, per-frame recompute stalls dropped
  **27 → 1** and build-time p95 **91.8 → 0.1 ms**. New `scripts/frametest.ps1` automates the
  before/after comparison.

- **Faster deep-zoom recompute** — two exact (bit-identical) bignum optimizations on the deep-zoom
  settle/motion recompute: the reference orbit formed `2xy` with a full multiply-by-two → exact
  base-2 exponent shift (**−13–17%** reference compute at 1e6–1e20×); and the series-approximation
  coefficient loop multiplied by small-integer factors via shift-and-add and skips identity `Z^0`
  multiplies (**−7%** series setup at 1e30×).

- **Draggable dual-view splitter** — the Mandelbrot↔Julia divider is now draggable (grab the
  separator between panels; clamped 15–85%) and the position persists (`dual_split`), instead of a
  fixed 50/50 split.

- **BLA acceleration on by default** — deep floatexp Mandelbrot renders (≥1e28×) now use BLA out
  of the box: **~5× faster GPU render** (70→13 ms at 1e30×) with identical output. The tree is
  cached per reference (one-time build like the reference orbit), the cache is hardened against
  zoom-out, and it's validated at interior + boundary. Toggle it off in the View menu (or `--no-bla`
  headless) to compare or if an artifact ever appears.

- **BLA per-reference caching** — the acceleration tree is now cached per reference (rebuilt only
  when the reference orbit changes) instead of every frame, using a conservative view-diagonal
  `dc_max` that stays valid across pans. A settled deep view drops from ~35 ms/frame (build + render)
  to ~13.6 ms (render only) — the full ~5.4× — and the one-time tree build is now amortized like the
  reference orbit, removing the weak-CPU concern. Still opt-in (View menu) pending on-target
  verification before it's enabled by default.

- **BLA profiling tooling + measured verdict** — a `--bla` CLI flag forces BLA on for headless
  runs, the profiler now times the BLA tree build (`bla_build`) and labels runs with `use_bla`, and
  `scripts/profile-bla.ps1` runs BLA off-vs-on and breaks down the tradeoff (export / live /
  cached). Measured on an RTX 3080 / Ryzen 3950X: at 1e30× BLA cuts the GPU render **5.8×** (73→13
  ms) for a **~20 ms** tree build — **2.2× net even rebuilt every frame, 5.8× with caching**, and
  no cost where it doesn't apply. Verdict: enabling BLA by default is justified (per-reference
  caching is the remaining step).

- **BLA acceleration: user toggle + escape-path validation** — bilinear approximation (skip
  iterations throughout the orbit at extreme depth) is now a persisted **View-menu toggle**
  ("BLA acceleration (deep zoom)") instead of a hidden dev flag. Its GPU escape-overshoot revert
  is now validated: a new self-test renders a deep *boundary* view (48400 escaping pixels, 0
  mismatch vs BLA off) to complement the existing all-interior test — both code paths covered.
  Still off by default while the per-frame cost/benefit is measured (the acceleration tree is
  rebuilt each frame; per-reference caching is the next step before enabling by default).

- **Multi-reference glitch correction — now shipping for exports (phase 2c)** — a new
  **"Glitch correction (export)"** preference (View menu, persisted) makes single-view exports
  glitch-free: perturbation glitches are detected and those pixels re-rendered against extra
  references until clean. `color_iter_buffer` colors the merged buffer; `render_export_corrected`
  wires it into both the headless (`--render`) and interactive export paths. Applies to single-view
  exports up to the GPU texture limit with non-aux coloring; the live view is unaffected.
  (Follow-ups: tiling for larger exports, aux coloring methods, dual layouts.)

- **Multi-reference glitch correction — phase 2b (correction orchestration)** — `render_corrected_iter`
  renders the iteration buffer with detection on, then repeatedly places a fresh reference (bignum)
  at the largest glitched region and re-renders, adopting the newly-resolved pixels until nothing is
  glitched. Seeding at the exact pixel center guarantees convergence. A selftest resolves a
  seahorse-1e8× view's flagged glitches to **0 residual** with a handful of references. Next: color
  the corrected buffer and wire it into exports behind a preference.

- **Multi-reference glitch correction — phase 2a (GPU detection)** — the shader now detects
  Pauldelbrot glitches (`|z|² < tol·|Z|²`) in both perturbation paths (df32 + floatexp), flagging
  glitched pixels with a `-2` sentinel in the iteration texture (harmless when uncorrected — the
  color pass treats it as interior). Gated by a `glitch_on` uniform (off for live/normal render),
  plumbed via `ExportRequest`. Validated by a selftest that confirms detection fires and responds
  to reference quality. Next: the app-side multi-pass correction that consumes it.

- **Multi-reference glitch correction — phase 1 (core algorithm)** — the last real deep-zoom
  correctness gap. `fractadyne-core` gains the validated CPU algorithm: single-reference
  perturbation with Zhuoran rebasing **and Pauldelbrot glitch detection** (`perturb_pixel_mandel`,
  δz in f32 to mirror the GPU's high-precision-reference / low-precision-δz gap), plus
  `render_multiref_mandel`, which detects glitched pixels, places a new reference inside each
  glitched region, re-renders and merges, and repeats to convergence. Validated against a bignum
  per-pixel oracle at a real period-3 minibrot (induces glitches, converges with multiple
  references, matches ground truth). Follows the BLA playbook (correct core first); the GPU/export
  port is the next phase.

- **Pan reprojection (retain detail while dragging)** — dragging to pan no longer drops to the
  coarse moving preview (which shows no detail at deep zoom, so you couldn't see where you were
  going). Instead the last detailed frame is frozen and translated with the cursor in the color
  pass — no bignum recompute, no re-iterate — so the real image slides under the pointer. Only
  the newly-exposed edge is blank until you stop, at which point the view settles and re-renders
  at full detail. Applies to single and dual (left panel) views at deep zoom; the shallow direct
  path is already detailed so it renders normally.

- **Progressive iteration refinement (sharpen on settle)** — deep views no longer look
  permanently smooth. The Iterations slider now goes to 500,000 (was 50,000) and auto-scale's
  appetite climbs past 50k with depth. While you're moving, the preview caps iterations at
  50,000 with a tight work budget so motion stays responsive; the moment the view settles it
  re-renders at the full zoom-appropriate count (up to ~200k+ deep) with a ~6× larger budget —
  still well under the GPU watchdog — so the finest boundary filaments resolve on screen,
  matching an export. The live reference orbit is built only to the count actually rendered, so
  navigation speed is unchanged. A note appears only in the rare case a settled view is still
  resolution-limited (huge window at extreme depth), pointing to export for full resolution.

- **Recommended-hardware Help section** — GPU/CPU/memory guidance (what matters and why: the GPU
  drives per-pixel iteration + frame rate; the CPU's single-core speed drives the deep-zoom
  reference orbit) with minimum/recommended tiers.

- **Acknowledgments & citations (Help)** — a new Help section crediting the prior art Fractadyne
  builds on, each verified against its source: perturbation & series approximation (K. I.
  Martin), BLA + rebasing (Zhuoran), glitch detection (Pauldelbrot), non-analytic/Burning-Ship
  perturbation (laser blaster), reference implementations & cross-checks (Fraktaler-3 / Kalles
  Fraktaler 2+ by Claude Heiland-Allen, orig. Karl Runmo), smooth + stripe coloring (Jussi
  Härkönen), triangle-inequality average (Kerry Mitchell), the Mandelbrot set (B. Mandelbrot),
  and the libraries used. Includes a **dedication to the Stone Soup Group of Fractint**.

- **Bookmark thumbnails** — each saved bookmark now shows a small preview image in the
  Bookmarks (Manage) dialog. The thumbnail is rendered from the exact view at save time
  (small offscreen render) and stored as a PNG under `bookmark_thumbs/`; it's lazily loaded
  for display and cleaned up when the bookmark is deleted. The dialog now lists each bookmark
  as thumbnail + name + zoom + Go/Delete.

- **Minimap shown in dual view** — the "you are here" overview was hidden in dual view; it's
  now shown (it maps the left/Mandelbrot panel). Only a single Julia view still hides it,
  where a Mandelbrot overview wouldn't correspond to the shown set.

- **Zoom box (Shift+drag)** — hold Shift and drag a rectangle to zoom so it fills the view.
  The box is constrained to the panel's aspect ratio (fills exactly, no distortion), drawn as
  a live amber rubber-band overlay, and applied deep-zoom-correctly (recenter + scale via the
  arbitrary-precision viewport, so it's exact at any depth). Works in single and dual views; a
  tiny drag is ignored (treated as a click). (Replaces a "Right-drag box zoom" that Help
  documented but was never implemented.)

- **Duotone & binary palette modes** — Coloring → Palette gains two two-color modes sharing
  a pair of color pickers: **Duotone** maps the coloring value to a smooth Shadow→Highlight
  ramp; **Binary (set)** is a flat two-color view (one solid color inside the set, another
  outside, no gradient) — the clearest way to see the set's shape. The in-set (interior)
  color is now selectable (a new shader uniform; defaults to the previous near-black, so
  existing renders are unchanged). Persisted.

- **Validation & self-test suite** — a layered correctness harness with no external data
  (exact mathematics + internal cross-checks), designed to be independently verifiable.
  `cargo test -p fractadyne-core` adds exact-ground-truth tests: hyperbolic-component
  nuclei & periods (recovered to 1e-9), Misiurewicz pre-periodicity, closed-form interior
  membership, and dwell symmetry. `fractadyne --selftest` runs a GPU validation suite
  (exit code 0/1) checking the perturbation path against an independent **CPU f64 dwell**
  and a **naive arbitrary-precision (bignum) dwell oracle** (no perturbation, no reference)
  comparing the **integer escape count** across a **depth battery (1e6× … 1e30×)** that
  exercises whichever render mode the depth selector actually uses (df32 perturbation and
  floatexp), excluding only ill-conditioned boundary samples — independent deep-zoom
  correctness, not just internal consistency. Plus a **reference-independence** check
  (renders one view with three distinct in-view references and a reference-override path;
  the auto reference must agree with the per-pixel majority across the smooth region — an
  oracle-free glitch detector that also seeds multi-reference correction), floatexp-vs-df32
  agreement, real-axis symmetry, interior/exterior presence, and finiteness (via a new
  `render_iter` that reads back the raw iteration texture). **Family symmetries** are
  verified exactly in `fractadyne-core` (Multibrot (d−1)-fold rotation, Tricorn 3-fold,
  Julia z→−z, Celtic real-axis; confirmed Burning Ship / Buffalo have *no* axis symmetry)
  and the **render pipeline** is checked for the non-Mandelbrot family shaders in
  `--selftest` (Multibrot-3 180°, Tricorn / Celtic real-axis). The exact-landmark catalog
  is extended (cardioid cusp c=¼, period-1↔2 neck c=−¾, period-2 disk, cardioid boundary
  parametrization). **Invariance/consistency** checks target the tier crossovers:
  resolution independence (N vs 3N — validates δc construction), max-iter monotonic
  stability, zoom-sequence consistency across the direct→df32 seam, pan consistency, and
  render determinism. **Derivative checks** validate the `dz/dc`-derived distance estimate
  independently of dwell: DE self-consistency (a boundary-adjacent pixel can't claim a far
  boundary) and the Koebe-¼ lower bound (a disk of radius DE/4 is boundary-free, verified
  against an independent CPU dwell). **External checkability:** a committed, human-readable
  **location catalog** (`validation/catalog.toml`) of full-precision coordinates with
  independently-known answers (period + nucleus, set membership) that `--selftest` verifies
  — doubling as published *challenge coordinates*; and a **Coverage & scope** section in the
  report stating exactly what each oracle checks and, importantly, where the deep regime is
  *not* independently oracle-checked. **Fuzz tests** (dependency-free, deterministic) hammer
  the untrusted-input parsers — the arbitrary-precision coordinate parser and the
  view-metadata parser chain — asserting they never panic on random/adversarial/oversized
  input. This hardened `parse_bf` to also reject non-finite (±∞/NaN) coordinates.
  **Comparison tooling:** `--render-iter` exports the raw iteration texture as an EXR
  (R=smooth iteration, G/B=slope normal, A=log₂ DE-in-pixels) with a documented layout, so
  a reviewer can diff iteration data directly (no coloring confound); and `--compare A B`
  reports max/mean per-pixel difference (channel-0 iteration data + finite all-channels) and
  writes a difference heatmap — for A/B against another build or imported renderer data.
  **Cross-renderer import:** Locations → "Import .kfr…" (and `--import-kfr FILE`) loads a
  Kalles Fraktaler location via a **hardened, fuzzed** parser (size/length-bounded, strict
  key allow-list, every field validated/clamped, no paths/code) — so the identical
  coordinate can be opened in a trusted third-party renderer for the strongest external
  cross-check. Verified bit-identical to a direct render of the same coordinates. **Golden-image regression**: `--selftest --bless` records
  reference PNGs under `validation/golden/`; subsequent runs diff against them with a pixel
  tolerance. Every run writes a **readable, verifiable Markdown report**
  (`validation/report.md`) with full provenance (version, GPU, CPU, OS), each check's
  parameters/result/threshold/verdict, golden checksums, and the exact `--render` command
  to reproduce each golden — so a third party can independently re-run and confirm.

- **Cross-renderer cross-check (Fraktaler-3)** — `--crosscheck-f3 raw.exr --center X Y
  --zoom-f3 Z [--iter K] [--er R]` validates against **Fraktaler-3** (Claude
  Heiland-Allen's independent GPU-perturbation renderer) at the *iteration* level. F3's raw
  EXR carries the integer escape count in a `UINT` channel `N` (exterior `n + 1024`,
  interior `0xFFFFFFFF`); we recover each pixel's exact `c` from F3's documented pixel
  mapping — including replicating its deterministic triangular sub-pixel **jitter**
  (`burtle_hash`/`triangle`, applied even at `subframes = 1`) and the vertical EXR flip —
  and compare F3's count to our independent arbitrary-precision **CPU bignum dwell oracle**
  (the same oracle `--selftest` checks our GPU pipeline against, so the results compose
  transitively into `our GPU ≈ Fraktaler-3`). Boundary/max-iteration-cliff pixels are
  excluded as genuinely ULP-ambiguous. Measured: **100%** interior/exterior membership and
  **100%** of exterior counts agree to within one iteration (≈79% exact; the residual ±1 is
  the `≥`-vs-`>` escape-test convention at band edges), holding undiminished at **10⁶×**
  zoom. New `fractadyne-export::read_exr_channel_f32` reads an arbitrary named EXR channel
  (UINT/F16/F32 → f32). Reproduction recipe + results table:
  [validation/crosscheck-fraktaler3.md](validation/crosscheck-fraktaler3.md). (Uses an
  external F3 EXR by design; kept entirely separate from `--selftest`, which uses no
  external data.)

- **Extreme-depth precision validation** — `--validate-deep [--out report.md]` validates the
  arbitrary-precision arithmetic core at magnifications far beyond `f64` range — **1e1000×,
  1e10000×, 1e100000×, and 1e1000000×** (≈3.3-million-bit precision). With no external
  corpus at this depth it uses the standard precision-doubling technique: iterate `z²+c`
  from a full-mantissa interior point (seeded by `√½` so the multiply exercises real carries
  across every limb) at precision `p` and again at `p+256`, and require the results agree to
  ≈`p` bits, plus a decimal `to_string → parse` coordinate round-trip. Feasible because
  `astro-float` switches to **FFT multiplication** above ~5400 limbs (measured ~32 ms per
  iteration at 3.3 M bits — near-linear, not quadratic) and the check is **single-point**
  (a per-pixel dwell oracle would take years that deep). New core API:
  `precision_for_octaves` (bypasses the `f64` magnification overflow), `deep_consistency_bits`,
  `deep_roundtrip_bits`; new `fractadyne-core` tests (`deep_precision_self_consistent_1e1000`,
  plus an `#[ignore]`d 1e100000× case). This surfaced that the renderer's **live** zoom is
  capped near **1e308×** by the viewport's `f64` `units_per_pixel`/`magnification` (the
  bignum *center* precision scales with depth; the *scale* underflows) — tracked in TODO as a floatexp /
  log-magnitude scale rework. Recipe + measured cost-scaling table:
  [validation/extreme-depth.md](validation/extreme-depth.md).

- **Lifted the ~1e308× live-zoom ceiling (extended-range scale)** — the viewport scale was
  an `f64` (`units_per_pixel`), so it underflowed (and `magnification()` overflowed) near
  **1e308×** — the real live-zoom wall, even though the arbitrary-precision *center* never
  ran out of digits. Introduced `FloatExp` (`m · 2^e`, `i32` exponent) and made
  `Viewport::units_per_pixel` use it, with `log2_magnification` + `precision_for_octaves`
  driving precision past f64 range, `complex_span_fe` / `gpu_scale` (an O(1) span mantissa +
  shared `delta_exp`) and `ref_offset_mantissa` feeding the GPU, `set_center_log2mag` +
  `--render --zoom-log2 L` for deep jumps, an extra session field so deep locations persist,
  and `fmt_zoom_log2` for the readout. **The WGSL shader was already exponent-aware (it
  consumes mantissas + `delta_exp`), so it needed no change** — the fix was entirely
  CPU-side. Verified: **bit-identical** to the previous build through 1e30× (selftest
  goldens, maxΔ 0), the GPU renders correctly at **1e331×** (interior/exterior classified
  exactly), 28 `fractadyne-core` tests pass (incl. a new past-1e308 scale test), and
  `--selftest` stays 29/29 + 4/4. (Follow-ups: the goto dialog and exported-image metadata
  still take `f64` zoom — fine to ~1e308×.)

- **Deep zoom save/restore/goto past 1e308×** — completes the ceiling lift so the deepest
  views are fully round-trippable. The "Go to location" dialog now parses and displays zoom
  via `log2(magnification)` (`parse_zoom_to_log2` / `fmt_zoom_field`: accepts plain or
  scientific input like `1.5e400`, grouping-tolerant, clamped to a sane octave bound — no
  more `inf` readout or f64 truncation). The reloadable image metadata carries an
  extended-range `upp_log2` (reconstructed on load; the f64 `upp` stays for back-compat and
  readability), so **exported PNG/EXR images and bookmarks restore views deeper than 1e308×
  exactly**. Round-trip unit-tested (shallow through 1e30000×).

- **Auto-zoom autopilot** — hands-free continuous deep zoom that re-steers toward detail
  (XaoS-style), via **View → "Auto-zoom (autopilot)"** or the **A** key; **Esc** or any
  navigation input stops it. Every ~0.35 s it renders a small (56×56) iteration field of the
  current view through the live perturbation pipeline (so it works at any depth) and scores
  each cell by **boundary adjacency + escape-time gradient**, center-biased for a stable
  dive. The zoom pivot **eases toward the evaluated goal every frame** (time-constant
  smoothing) rather than snapping at each re-evaluation, so the pan direction changes
  smoothly instead of jerking; it zooms toward that gliding pivot each frame (reusing
  `zoom_at` + the continuous-zoom rate), treating the dive as interaction (AA off, throttled
  reference refresh). Stops on a dead end (no boundary detail in view) or at a depth cap
  (~1e271×).

- **Shareable `.fdn` locations** — **File → "Share location…"** opens a dialog showing the
  current view as a self-contained text blob (fractal, full-precision center, the
  extended-range `upp_log2` so depths past 1e308× round-trip, zoom, coloring): **Copy** it to
  the clipboard, **Apply** a pasted/edited one, or **Save .fdn… / Load .fdn…**. So an exact
  location/look is shareable as a short text snippet or a tiny file. Untrusted input is
  handled safely — size-bounded (a 256 KB cap plus a file-size check) and parsed through the
  existing **hardened, fuzzed** `load_view_metadata`/`meta_get` chain (key=value allow-list,
  every field validated/clamped, unknown keys ignored, no paths or code execution).

- **Series approximation (iteration-skipping)** — deep Mandelbrot renders (mode 2, ≥1e28×)
  now skip the early perturbation iterations by seeding `δz` from an order-3 polynomial
  `δz ≈ A·δc + B·δc² + C·δc³`. The coefficients are iterated in arbitrary precision alongside
  the reference orbit (`A'=2ZA+1, B'=2ZB+A², C'=2ZC+2AB`); the skip is the largest count where
  the cubic term stays `≤2⁻¹⁶` of the linear term for the worst-case corner `|δc|` (which also
  guarantees no pixel escapes before the skip), cached per reference. The GPU evaluates the
  polynomial in floatexp to seed `δz` and the derivative `D`, then iterates from `skip`.
  Disabled for Julia, non-Mandelbrot formulas, and aux-accumulating coloring methods
  (stripe/TIA/orbit-trap/decomposition need every iterate). **Validated:** the seeded render
  matches full iteration (`maxΔ 0`) and the independent bignum oracle (0 mismatches) at 1e30×
  — a new `--selftest` check confirms both engagement and equivalence. Default on (toggle in
  View → "Series approximation"); the perf panel shows the skip count. Mode-0 (1e4–1e28×) and
  other formulas are follow-ups (see TODO).

- **Development profiling harness** — `--profile [--reps N] [--regions FILE] [--out PATH]`
  renders a set of benchmark **regions** (built-in defaults spanning the regimes: direct,
  df32 perturbation, floatexp + series approximation, plus a stripe variant that disables SA)
  and times the costly stages separately — bignum **reference orbit**, **series-approximation**
  setup, and the **GPU iterate / full render** passes — then writes a structured **JSON log**
  to `logs/` with full run context (version, GPU, CPU, OS, settings) plus per-region
  min/median/mean/max. Surfaces bottlenecks at a glance (e.g. at 1e30× the smooth render is
  ~3× faster than the SA-disabled stripe one, while the series-skip setup is itself a
  measurable cost). `scripts/profile.ps1` runs it; `scripts/profile-compare.ps1` diffs a
  before/after pair (per-stage % change, flags regressions) to validate optimizations;
  `scripts/regions.example.toml` is an editable region set. Logic lives in a new
  `profile` module (keeping `main.rs` glue lean); opt-in, so zero overhead in normal use.

- **In-app Help & reference** — Help → "Help & reference…" (or F1 / ?) opens a multi-section
  window with a table of contents: Overview, Navigation, Coloring & options, Fractals
  (mathematically accurate per-family formulas + descriptions, Julia mode, deep-zoom
  support), How it works (escape-time, arbitrary precision, perturbation, floatexp,
  distance estimation), Command line, Shortcuts, and About. Written for newcomers.

- **Famous-locations tour, random location & help overlay** — a **Locations** menu with
  curated named Mandelbrot spots (Seahorse / Elephant Valley, spirals, a mini-Mandelbrot,
  a deep seahorse) that jump at full precision, plus **"🎲 Random location"** which finds
  a detail-rich boundary point (bisecting between an interior anchor and a random exterior
  direction) and zooms in a random amount. A **Keyboard & controls** overlay (Help menu /
  **F1** / **?**) documents every shortcut and the new coloring/minimap/minibrot features.

- **Custom gradient / palette editor** — Coloring → "Edit gradient…" (or the "Custom"
  palette entry) opens an editor with a live gradient preview, a color picker and
  position slider per stop, add/remove (up to 8 stops), and "Copy preset…" to seed from a
  built-in. The custom gradient is persisted and used everywhere the palette is (live
  view, export, minimap thumbnail).

- **Minimap overview ("you are here")** — View → "Minimap overview" shows a small static
  home-view thumbnail (rendered via the export pipeline, cached per fractal/palette/
  method) in the bottom-left, with a marker for the current location (the view rectangle
  when shallow, a crosshair when the view is sub-pixel deep) and the live zoom-depth
  label. Click it to jump to a region at home zoom. Persisted; shown in single
  Mandelbrot-mode (hidden in dual / Julia).

- **Period / minibrot finder ("zoom to center")** — View → "Find minibrot center" (or
  press **M**) snaps the view center to the nearby minibrot's exact nucleus and reports
  its period in a transient toast. Detects the atom-domain period (global argmin of |Zₙ|
  on the critical orbit), then Newton-refines `c` in arbitrary precision until the orbit
  closes (`Z_period(c) = 0`), recovering the true smallest period and rejecting runaway
  Newton / non-nuclei. Holomorphic families (Mandelbrot / Multibrot). Verified deep
  (period-998 at 2e7×). Headless `--find-minibrot --center X Y [--zoom M] [--fractal N]`.

- **More coloring methods** — a Coloring → "Method" picker beyond smooth iteration:
  **stripe average** (flowing sinusoidal orbit bands, with a density slider),
  **triangle-inequality average**, **orbit trap** (point / cross / circle shapes, colors
  the interior too), **distance estimate** (shades by proximity to the boundary), and
  **decomposition** (binary external-angle cells). Orbit statistics are accumulated on
  the GPU into a second render target (added only when a method needs it, so smooth/
  distance keep full speed) and work at any zoom depth (direct + both perturbation
  paths). Persisted; CLI `--method NAME [--stripe-freq N] [--trap point|cross|circle]`.

- **Go-to location dialog + navigation undo/redo** — View → "Go to location…" to
  view/edit/paste/copy the exact center (full precision) + zoom; navigation history
  records each settled location and discrete jumps, with Backspace = undo view,
  Shift+Backspace / Ctrl+Y = redo (and View-menu items). Keys are ignored while typing.
- **Fractadyne branding & theme** — a charcoal dark UI theme with amber (#E0A030)
  accents (selection, links, hovered/active widgets), the two-color "Fracta·dyne"
  logotype in the top bar, and a procedural amber-ring window/taskbar icon — matching
  the `design/Fractadyne.dc.html` mockup.
- **Animated 3D relief lighting** — "Rotate light" spins the relief light direction over
  time (shares the Speed slider), alongside the animated distance glow and palette cycling.

- **Auto-incrementing build versioning** + this changelog; version shown in the title
  bar, Help menu, and export metadata.
- **Randomized palette mode** — palette animation can synthesize and continuously morph
  random gradients instead of cycling a fixed preset. Gradients are **harmonious** (one
  base hue + gentle analogous excursion + smooth dark→bright→dark arc), not clashing.
- **Scripting** — keyframe camera tours (center + zoom over time, eased), loadable from
  TOML, with a built-in demo/benchmark tour.
- **Benchmark** — runs a fixed scripted tour while sampling FPS, CPU ms, GPU ms, and
  peak RAM, then reports aggregates for comparing builds and machines. Report includes
  host **system info** (CPU brand/cores/cache, GPU, VRAM). Runnable headless via
  `fractadyne --benchmark [--out PATH]` for automated evaluation.
- **Headless render** — `fractadyne --render --out IMG [view options]` renders a single
  fractal image (fractal/center/zoom/size/ss/iter/julia/palette) and exits, for
  debugging and automated golden-image checks.
- **Release build** — `[profile.release]` tuned to build under this machine's memory
  limit (no debuginfo, no LTO). Optimized numerics: bignum reference recompute ~8×
  faster (374 ms → 45 ms), avg CPU ~7.6× faster. Build counter is now shared across
  debug/release profiles (`.build_seq` at the workspace root) so it stays monotonic.

- **Extreme deep zoom (floatexp δ)** — the GPU perturbation delta now uses a floatexp
  representation (df32 mantissa + i32 exponent) past ~1e28×, removing the f32 exponent
  wall that broke rendering around 1e31–1e32×. Hybrid by depth (direct → df32
  perturbation → floatexp perturbation) so the common range keeps full speed; floatexp
  (~1.7× per-iteration cost) engages only when needed. Depth is now limited by the
  center-coordinate precision (which grows as you zoom) and the iteration budget.

- **Bookmarks / presets** — save the current view (full precision) and jump back to it
  instantly. Bookmarks menu + ★ toolbar button + a Manage… window (add/name/list/delete);
  persisted to `bookmarks.toml` in the config dir.

- **Distance-estimate relief lighting** — optional 3D/embossed shading from the
  fractal's derivative (`dz/dc`), tracked in floatexp so it works at any zoom depth
  (direct + perturbation paths; holomorphic families). Coloring-panel toggle + light
  angle/relief sliders; `--light` CLI flag; persisted. Iteration texture is now
  RGBA32F (the slope normal rides alongside the iteration value).
- **Distance-estimate glow (+ animation)** — bright distance-contour bands that densify
  into glowing filaments near the boundary, from the derivative magnitude (distance
  estimate). "Distance glow" toggle + Glow/Band-width sliders + "Animate glow" (flows
  the bands). `--de` CLI flag; persisted. Works at any depth (verified at 1e8×).

- **Deep zoom for the abs families (Burning Ship / Celtic / Buffalo)** — the non-analytic
  families now perturbation-deep-zoom like the analytic ones (previously direct only,
  ~10⁶×). Because they take absolute values, the abs fold on a z² component is handled with
  the Kalles-Fraktaler **`diffabs`** identity `|c+d|−|c|`, evaluated branch-wise against the
  reference z² so it never suffers catastrophic cancellation: exactly `±d` when the
  reference component and its perturbation share a sign, `±(2c+d)` across a sign flip. Both
  render paths fold: `df_diffabs` in the df32 loop (mode 0, ~10⁴×…~10²⁸×) and a new
  **scalar-floatexp** `Sf` type with `sf_diffabs`/`fe_from_sf` in the floatexp loop (mode 2,
  past 10²⁸×) — needed because the complex `Fe` shares one exponent across re/im while the
  fold is per-component. Core `step_bf` gained the bignum reference iterations. `--selftest`
  verifies perturbation == direct at 1e5×, floatexp == df32 at 1e10×, and finiteness at
  1e35×. Lighting/DE stay off (these maps are non-holomorphic). Residual fold speckle awaits
  multi-reference glitch correction.

- **View-file format versioning + hardened loader** — the reloadable view metadata (exports
  / `.fdn` / bookmarks) gained a single source-of-truth `VIEW_FORMAT_VERSION`; loading now
  returns a report and **surfaces anything noteworthy** instead of loading silently. Opening
  a file from a *newer* Fractadyne warns "some settings may not apply — consider updating"
  (best-effort load; the format is additive key=value so core fields still parse); the
  loader also reports **clamped** out-of-range fields and **ignored unknown** keys. The
  untrusted parser is hardened: `max_iter` ≤ 10⁷, anti-aliasing 1..16, zoom depth ≤ 3.4e7
  octaves (a hostile `upp_log2` can't balloon bignum precision into a memory DoS), and
  `cycle`/`offset` rejected when non-finite. A file with no `format_version` is treated as
  v1 (legacy files still load). `--selftest` covers round-trip, newer-version detection, and
  clamp/report.

- **Depth-aware status-bar readouts** — the center coordinate now shows full arbitrary
  precision with the changing **frontier** digits visible: at deep zoom the middle is elided
  (`-0.74364 38870 … 06114 7740`) so the deepest digits no longer freeze at `f64`'s ~15
  (they used to look static while panning deep). The magnification's scientific-notation
  mantissa is space-grouped in 5s (`3.38050 02722 7e15`) to match the coordinate readout.

- **Series approximation on the df32 path (mode 0)** — the iteration-skipping seed, previously
  floatexp-only (mode 2, ≥1e28×), now also accelerates the common df32 perturbation range
  (1e4–1e28×). The order-3 polynomial seed is evaluated in floatexp (the coefficients overflow
  f32) then collapsed to the absolute df32 δ that path carries (`fe_to_cdf`); coefficients are
  mode-independent (computed once in bignum). Validated to reproduce full iteration exactly
  (max Δ 0) at 1e20× — skipping 19007 of 19008 iterations at a deep minibrot.

- **Series approximation for the Multibrot families** — SA now also accelerates Multibrot
  3/4/5, not just Mandelbrot. The order-3 coefficient recurrence is generalized to `z^d+c`
  (`A'=d·Z^{d-1}·A+1`, etc., with binomial weights); the GPU seed is already formula-agnostic.
  Validated by a core test (series vs exact perturbation for z³, rel err <1e-3) and a GPU
  check that SA engages and matches an SA-off render for all three families. (Tricorn and the
  abs families have no such δc expansion.)

- **Zoom-movie / frame-sequence export** — `--render-tour FILE [--fps N] [--size W]
  [--height H] [--ss N] [--out DIR]` renders a keyframe-tour TOML to a numbered PNG frame
  sequence (`frame_00000.png …`) for assembly into a deep-zoom dive video (prints an ffmpeg
  one-liner; example in `scripts/tour.example.toml`, also loadable via Tools → Play script).
  Reuses the scripting keyframe interpolation (factored into `Playback::sample`, shared with
  live playback) and the offscreen export path; samples the timeline at a fixed fps and
  recomputes a fresh deep reference per frame. Deep-correct (`set_center_log2mag`,
  octave-based precision) so dives past 1e308× sample exactly — which also fixed live
  playback (it used `set_center_mag`, saturating at 1e308×).

- **Prebuilt binaries via GitHub Releases** — `.github/workflows/release.yml` builds the
  Windows x64 binary and, on a `v*` tag push, packages `fractadyne.exe` + README + licenses
  into a versioned zip with a SHA-256 sidecar and publishes a GitHub Release (auto-generated
  notes) via the `gh` CLI. A manual `workflow_dispatch` run uploads the zip as a test
  artifact instead of publishing. Users can now download and run without the Rust toolchain
  (README gained a **Download** section).

- **Continuous integration** — `.github/workflows/ci.yml` gates every push/PR with the
  exact-math core test suite (`cargo test -p fractadyne-core`, Linux) and a full
  `cargo build --workspace` (Windows) confirming the GPU/egui crates still compile. The GPU
  `--selftest` stays a local/manual gate (runners have no GPU).

### Fixed (post-baseline, this session)

- **Black moving frame past ~1e420×** — while zooming (e.g. holding space) very deep, the view
  went solid black until it settled. The interacting path hard-capped iterations at 50k for
  responsiveness, but past ~1e420× the fractal needs far more (~369k at 1e431×) to escape, so every
  pixel read as interior → black. Now motion keeps the same zoom-appropriate iteration count as the
  settled view and lets the smaller work budget reduce the iteration-texture *resolution* instead —
  blurry-but-correct while moving, sharpening on settle (full-iteration deep frames are cheap at
  reduced resolution: ~1 ms). Also part of this fix: the deep-zoom reference recompute is off-thread
  with a last-good-frame freeze when the reference drifts fully out of view, so a slow/continuous
  deep dive holds the previous frame instead of flashing.

- **Smoother deep dives (less "zoom, pause, zoom")** — the bignum reference was rebuilt every single
  octave (both precision and the iteration cap grow each octave), and at extreme depth the rebuild
  can't keep up with a continuous zoom → periodic stalls. Now one reference serves ~32 octaves while
  moving: its precision is allowed to lag within the 64 guard bits, and the orbit is built with
  ~32 octaves of iteration headroom — so rebuilds happen ~32× less often during a dive. The view
  still rebuilds at full precision the moment it settles, so the still frame is maximally sharp.

- **More Help polish** — the content now scrolls when it overflows (the window was growing to
  fit and pushing content off-screen; its height is now capped so the scroll area engages);
  the key column in shortcut/flag tables is left-aligned (was centered); and math glyphs that
  the default font lacked (→, ≪, super/subscripts) now render via a bundled fallback font
  instead of showing as tofu boxes.

- **Help window layout was broken** — the table-of-contents + content were hand-split in a
  horizontal layout with manual width math that egui didn't honor, so the content ran off
  sideways and paragraphs wrapped to one character per line. Rebuilt with the standard
  `SidePanel` + `CentralPanel` idiom so the content is width-bounded and wraps normally, with
  a proper vertical scroll.

- **Minimap "you are here" marker was invisible / missing** — the amber marker had almost no
  contrast against a warm-palette thumbnail (e.g. Ember), and it was only drawn when the view
  center fell inside the minimap's fixed region. Now it always shows (clamped to the thumbnail
  edge if the view is outside the region) and is drawn with a dark halo behind the bright
  marker so it reads on any palette — a view rectangle when shallow, a crosshair + center dot
  when deep.

- **Frame-rate cap "Uncapped" wasn't persisted** — the cap was stored as an `Option<f64>`,
  and TOML omits `None`, so the *uncapped* choice was dropped and reloaded as the default 60
  every restart. Now stored as a plain `f64` (`0` = uncapped) that round-trips. While auditing
  persistence, also added the missing view/preference state to the saved session so restart
  fully restores where you were: **fractal family, Julia mode + parameter `c`, dual view, and
  the series-approximation toggle** (center/zoom/coloring/lighting/export settings already
  persisted). Round-trip + legacy-file tests added in `fractadyne-state`.

- **Speckle/noise across the exterior at deep zoom on a large window** — a very high
  iteration count (e.g. a base of 50,000) over-resolved the boundary's sub-pixel "dust"
  into per-pixel noise *and* consumed the entire GPU-watchdog budget (forcing low
  resolution and no anti-aliasing). Rendering now caps the iteration count at a
  **zoom-scaled** value (`~2000 + 256·octaves`) — generous enough that normal
  auto-iteration is never limited, but an inflated manual base is — applied to both the
  live view and exports so they match. Result: coherent structure instead of dust. When
  the budget still can't afford true supersampling, a color-pass box filter anti-aliases
  the settled view; at extreme depth it falls back to reducing resolution (box-filtered).
  The perf panel's "eff iter" now reports the count actually rendered.
- **Quick export froze the app / could crash on a deep view** — the export's reference
  orbit was built on the main thread (briefly freezing the UI), and `render_export` tiled
  by texture/buffer size only, so a single tile at a huge iteration count was an enormous
  GPU submission that monopolized the shared device (freezing the live UI) and could trip
  the OS GPU watchdog (TDR → device-lost). Exports now use the same zoom-appropriate
  iteration cap, and export tiles are additionally bounded by **iteration work** so each
  GPU submission stays short — the UI stays responsive and the watchdog never fires. (A
  3840×2160, 2× export of a deep view now finishes in a few seconds.)

- **Deep zoom lost on quit/restart (uniform screen after relaunch)** — the auto-saved
  session stored the center as `f64`, so restoring a deep view truncated the coordinate
  to ~16 digits → a wrong location → uniform. The session now persists the center as a
  full-precision decimal string (like bookmarks/exports) and restores via `parse_bf`,
  falling back to `f64` for old session files. Also fixed the autosave debounce, which
  reset its timer every frame so an animating palette offset blocked the idle save
  (it now saves ~every second). Plus **multi-scale reference search**: the perturbation
  reference picker sampled a single coarse grid over the full view, which on a wide
  window at deep zoom landed between the thin filaments → a useless reference → uniform;
  it now samples several scales concentrated toward the center.
- **Uniform render at extreme depth on a large window** — the GPU-watchdog budget
  (texels × iterations) was kept by *clamping the iteration count*; on a big window
  (>~1.2 Mpx, i.e. maximized or with Windows display scaling) at very deep zoom that
  capped iterations well below what the detail needs, so the whole view escaped
  "late"/never and rendered as flat interior. Now the budget is met by reducing the
  iteration-texture *resolution* (the color pass upscales it) while keeping the full
  iteration count — graceful softness instead of a blank. (`--render` was unaffected,
  which is why a bookmark looked detailed when exported but blank live.)
- **Uniform/blank render after a cold jump to deep zoom (bookmark reload, Open view,
  `--render`)** — `best_reference` ranked candidate reference points using `f64`
  coordinates, which all collapse to the same value at deep zoom, so the search
  defaulted to the view center; if that sat in a fast-escape gap it was a poor
  reference → glitchy/uniform. Gradual zoom hid this by carrying a good reference
  chosen at shallower depth. Reference candidates are now scored in **arbitrary
  precision** (`orbit_length_bf`, scan-capped), so cold jumps find a good reference at
  any depth. (Confirmed the bookmark *coordinate* itself round-trips to ~1e-79 — far
  sub-pixel — so it was never an imprecision; added round-trip tests as guards.)
- **Soft "impressionist" frames while zooming deep** — the high-precision reference
  orbit was only refreshed once the view *settled*, so during motion a stale /
  out-of-view / under-precise reference made the perturbation blotchy until you paused.
  It now also refreshes *during* motion when out of view or under-precise, throttled
  adaptively (~2.5× the last recompute's duration) so it stays sharp without stalling
  the frame-rate (smooth on the release build; throttle widens automatically on debug).
- **Julia deep-zoom rebasing** — rebasing reset `δz = z_full`, valid only when
  `reference[0] = 0` (Mandelbrot). Julia orbits start at `Z₀ = ref_point ≠ 0`, so every
  rebase offset the perturbation and corrupted deep Julia renders. Now rebases to
  `δz = z_full − reference[0]` (a no-op for Mandelbrot).
