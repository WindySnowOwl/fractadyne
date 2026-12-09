#!/usr/bin/env python3
"""Generate the MANUAL pre-release review checklist as an .xlsx workbook.

    python scripts/release_checklist.py            # -> validation/release-checklist.xlsx
    python scripts/release_checklist.py --out X    # write somewhere else

This is the eyes-and-hands gate. The automated gates (`--selftest`, the F3 corpus,
`--livetest`, `--motiontest`) prove the renderer computes the right numbers; they cannot
tell you the window opened, the menus are reachable, the palette looks like a palette, or
the app survives being resized. Everything in here needs a human.

⚠KEEP IT HONEST. Every row names a control that EXISTS: the fractal list, color methods,
palettes, menu items and panel sections below were read out of the source, not invented. If
a row cannot be performed because the feature moved, that is a FAIL of this document — fix
the row, do not skip it.

The workbook has two sheets:
  * `Run`      — the checklist itself: Step, Area, Action, Expected, Actual, Pass/Fail, Notes.
  * `Cover`    — build under test, tester, platform, GPU, and the sign-off summary.

Pass/Fail is a dropdown (PASS / FAIL / BLOCKED / N-A) so a completed run can be filtered.
"""

import argparse
import datetime
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Read out of the source so the script and the app cannot silently drift apart.
FRACTALS = [
    "Mandelbrot", "Multibrot3", "Multibrot4", "Multibrot5", "Tricorn",
    "Burning Ship", "Celtic", "Buffalo", "Phoenix", "Newton",
]
COLOR_METHODS = ["Smooth", "Stripe", "Triangle inequality", "Orbit trap", "Distance", "Fringe", "Decomposition"]
PALETTES = ["Ember", "Ice", "Nebula", "Grayscale"]

# (Area, Action, Expected)
STEPS = [
    # ---------------------------------------------------------------- launch
    ("Launch",
     "Launch the release build with a CLEAN profile: move the profile aside first, so this is a "
     "true first run. Windows: rename %APPDATA%\\Fractadyne\\Fractadyne\\config to config.bak. "
     "Linux: move ~/.config/Fractadyne aside.",
     "Window opens within a few seconds. No console errors. No crash dialog."),
    ("Launch",
     "Read the title bar.",
     "Shows 'Fractadyne v<version> (build <n>, g<commit>)', the version matches the release being "
     "tested, and the commit is the tagged one with no '-dirty'."),
    ("Launch",
     "On first run, the welcome / quick-start dialog appears. Read it, then dismiss it.",
     "Dialog is readable, no clipped text, buttons work, and it closes without reappearing."),
    ("Launch",
     "Observe the initial view.",
     "The full Mandelbrot set is drawn, centered, correctly proportioned, and finishes rendering "
     "(no permanent blank, black, or half-drawn frame)."),

    # ---------------------------------------------------------------- layout
    ("Layout & theme",
     "Inspect the overall window: menu bar, toolbar, fractal area, right-hand Controls panel, status bar.",
     "All five regions present. Nothing overlaps, is cut off, or spills outside the window."),
    ("Layout & theme",
     "Inspect text and icon rendering across the menu bar, toolbar and panel.",
     "Text is crisp and fully legible at the current DPI. Icons are not blurry, clipped or missing "
     "(no placeholder boxes)."),
    ("Layout & theme",
     "Check color scheme consistency: panel background, headings, buttons, highlighted/active items.",
     "Consistent theme throughout. Sufficient contrast to read every label. Active/selected states "
     "are visually distinct."),
    ("Layout & theme",
     "Read the status bar at the bottom.",
     "Shows center coordinates, cursor position, zoom, and iteration count. Values are populated, "
     "not blank or placeholder."),
    ("Layout & theme",
     "Expand every Controls panel section: Navigate, Coloring, Quality, Effects, Overlays, Advanced, "
     "About <fractal>, Performance.",
     "All sections expand and collapse. No empty sections. Controls are aligned and fully visible. "
     "(Not automated: the harness does not drive individual CollapsingHeaders. The panel's presence "
     "and non-overlap ARE checked by uitest:layout-regions.)"),
    ("Layout & theme",
     "Collapse the Controls panel (View > Control panel, or 'Hide control panel'), then re-enable it.",
     "Panel hides, the fractal area reflows to use the space, and re-enabling restores it with "
     "settings intact."),

    # ---------------------------------------------------------------- sizing
    ("Window sizing",
     "Drag the window edge to make the window much NARROWER, then much WIDER.",
     "The fractal re-renders to the new aspect ratio without stretching or distortion. The panel "
     "and status bar stay usable. No crash."),
    ("Window sizing",
     "Drag to make the window very SHORT (a wide letterbox), then very TALL.",
     "Layout still holds; no controls become unreachable; the image stays correctly proportioned."),
    ("Window sizing",
     "Maximize the window, then restore it.",
     "Renders at the new size both ways. No lingering black bands or stale image."),
    ("Window sizing",
     "Resize the window rapidly back and forth for ~5 seconds.",
     "App stays responsive and recovers to a correct, complete frame. No crash, no permanently "
     "blank view."),
    ("Window sizing",
     "If you have a second monitor at a different DPI, drag the window to it.",
     "UI rescales and stays legible; the image re-renders correctly."),

    # ---------------------------------------------------------------- navigation
    ("Navigation",
     "Click once in the fractal area with 'Click to zoom' enabled.",
     "View zooms in centered on the clicked point by the selected Factor. Motion is smooth and "
     "lands where you clicked."),
    ("Navigation",
     "Try each zoom Factor: 2x, 4x, 10x, 50x, 100x.",
     "Each factor visibly changes the zoom step. The status-bar zoom value increases accordingly."),
    ("Navigation",
     "Use the toolbar magnifier buttons to zoom in and out several times.",
     "Zoom in and out both work and are centered on the view."),
    ("Navigation",
     "Drag with the mouse to pan around the set.",
     "The image follows the cursor 1:1 while dragging and resolves to a sharp frame when released."),
    ("Navigation",
     "Scroll the mouse wheel forward and back over the image.",
     "Wheel zooms in/out smoothly about the cursor."),
    ("Navigation",
     "Press Ctrl+Z (or Backspace) several times, then Ctrl+Y (or Shift+Backspace).",
     "Undo steps back through the previous views; redo returns forward. Coordinates match what "
     "you visited."),
    ("Navigation",
     "Click the Home toolbar button ('Zoom out to full view').",
     "Returns to the whole set, animated, ending at the standard home view."),
    ("Navigation",
     "Use View > Reset to default view.",
     "Instantly returns to the default view for the current fractal."),
    ("Navigation",
     "Enable View > Minimap overview and navigate around.",
     "Minimap appears, shows the current viewport indicator, and tracks your navigation."),

    # ---------------------------------------------------------------- deep zoom
    ("Deep zoom",
     "Pick a filament edge and zoom continuously to about 1e6x. Watch the image the whole way in.",
     "Detail keeps resolving. No banding artifacts, no blocky tiles left behind, no all-black frames."),
    ("Deep zoom",
     "Continue to roughly 1e15x, then 1e30x. Watch the Performance panel 'mode' field.",
     "Mode changes as depth increases (direct -> perturb df32 -> floatexp). Each transition is "
     "seamless; the image does not flash to garbage or flat color."),
    ("Deep zoom",
     "Continue to about 1e100x, pausing to let each view fully settle.",
     "Image still resolves to clean structure. Status bar precision and orbit length grow. No "
     "speckle field, no solid-color frame."),
    ("Deep zoom",
     "Push on to 1e300x or deeper if patience allows.",
     "Still renders real structure. Deep zoom is the headline feature; a blank or noise frame here "
     "is a release blocker."),
    ("Deep zoom",
     "At depth, confirm 'Normalize deep colors' (Coloring) is ON and look at the exterior banding.",
     "The exterior shows smooth color bands, NOT per-pixel salt-and-pepper speckle."),
    ("Deep zoom",
     "Toggle 'Normalize deep colors' OFF at that same deep view.",
     "The exterior becomes visibly noisier/aliased - which confirms the setting is actually doing "
     "something. Turn it back ON."),
    ("Deep zoom",
     "While deep, drag to pan and then let the view settle.",
     "Panning stays responsive, and the frame resolves fully afterwards rather than staying coarse."),
    ("Deep zoom",
     "Zoom back out to home from maximum depth in one continuous motion.",
     "No freeze, no crash, no device-loss dialog. The app remains responsive throughout."),

    # ---------------------------------------------------------------- fractals
] + [
    ("Fractal types",
     "Fractal menu > %s. Let it render." % name,
     "Correct, recognizable %s renders at a sensible default view. No blank frame, no error." % name)
    for name in FRACTALS
] + [
    ("Fractal types",
     "With a formula that supports it selected, zoom in ~1e6x on an interesting edge.",
     "Detail resolves correctly for that formula, not just for Mandelbrot."),
    ("Fractal types",
     "Return to Mandelbrot and enable Fractal > Julia mode.",
     "A Julia set renders for the current c. Image is plausible and complete."),
    ("Fractal types",
     "Enable Fractal > Dual view (Mandelbrot <-> Julia), then move the cursor over the left pane.",
     "Window splits. Left shows the parameter set; right shows the Julia set for the cursor's c "
     "and updates as you move."),
    ("Fractal types",
     "Zoom into the Julia pane while in dual view.",
     "The Julia side zooms independently and resolves correctly."),
    ("Fractal types",
     "Turn off dual view and Julia mode.",
     "Returns cleanly to the single Mandelbrot view."),

    # ---------------------------------------------------------------- color
] + [
    ("Coloring",
     "Coloring > Method: %s. Observe the image." % m,
     "Coloring visibly changes and produces a coherent image (no all-black, all-white, or "
     "uniform flat frame)." )
    for m in COLOR_METHODS
] + [
    ("Coloring",
     "Coloring > Palette: cycle through %s." % ", ".join(PALETTES),
     "Each palette applies immediately and looks distinct from the others."),
    ("Coloring",
     "Drag the Cycle slider across its range.",
     "Band frequency changes smoothly and live. No flicker, no stuck frame."),
    ("Coloring",
     "Drag the Offset slider across its range.",
     "Colors shift phase smoothly through the palette."),
    ("Coloring",
     "Drag 'Divide iterations' (under Cycle) up from 1, then rest the pointer on it. Then set "
     "Method to Stripe, and back to Smooth with 'Always fit range' ticked.",
     "The bands widen live as the value rises (the palette repeats more slowly), with no flicker "
     "or stuck frame, and the tooltip's iterations per palette grows with it. Under Stripe, and "
     "with 'Always fit range' ticked, the slider is grayed out and its tooltip says why."),
    ("Coloring",
     "With 'Normalize deep colors' ON, toggle 'Log color scale'.",
     "Color distribution changes noticeably; image stays coherent. (Log scale acts on the "
     "NORMALIZED mapping - with normalization off it has no visible effect.)"),
    ("Coloring",
     "Open 'Edit gradient…', change a color stop, and apply.",
     "Editor opens, the edit is reflected in the live image, and the dialog closes cleanly."),
    ("Coloring",
     "In the gradient editor, compare the preview bar against the rendered image: pick a stop, "
     "note its color in the bar, and find that color in the fractal.",
     "The preview bar shows the SAME colors the image is painted with - not lighter, not darker. "
     "(Before beta.23 the bar gamma-encoded its swatches, so every one read markedly lighter than "
     "the pixels it stood for. No machine check compares the two.)"),
    ("Coloring",
     "In the gradient editor, click 'Import .map…' and load a Fractint or Kalles Fraktaler .map "
     "palette file (e.g. Fractint's default.map).",
     "The palette applies immediately as HARD BANDS - flat steps of color, not a smooth ramp - "
     "and the message reports how many entries were read. For a Fractint file it also says the "
     "table is 6-bit VGA (white is 252, not 255)."),
    ("Coloring",
     "With that .map still loaded, untick 'Hard bands (no blending between entries)'.",
     "The same colors blend into a smooth gradient. Ticking it again restores the hard steps."),
    ("Coloring",
     "⭐Render a view through the imported .map, then render the SAME location and palette in "
     "Fractint (or Kalles Fraktaler) and compare the two side by side. Mark BLOCKED if that "
     "application is not available.",
     "The band structure and the ORDER of colors match. This is the one claim no automated check "
     "can make: our checks prove the file's values reach the framebuffer unaltered, not that our "
     "iteration→palette-index mapping is the same as theirs. See design/palette-import.md §7."),
    ("Coloring",
     "Click 'Import .ugr…' and load an Ultra Fractal gradient file (these normally hold many "
     "gradients). Pick one from the list that appears.",
     "A scrollable list appears, each row showing the gradient's name AND a preview swatch of it. "
     "Clicking a row applies that gradient immediately. Reds look red and blues look blue - the "
     "format stores color with red in the LOW byte, so a mistake here swaps them while still "
     "looking like a plausible palette."),
    ("Coloring",
     "Click 'Import .ggr…' and load a GIMP gradient, then read the note in the editor and press "
     "'Convert to editable stops'.",
     "The editor says how many segments were imported, and that they carry midpoints, blend curves "
     "and color spaces. 'Convert to editable stops' warns that it DISCARDS those, and after it "
     "the per-stop rows appear."),
    ("Coloring",
     "⭐Click 'Import .ase…' and load a real Adobe swatch file.",
     "It loads as an evenly spaced gradient, OR is rejected with a specific reason. Either outcome "
     "is information: this is the ONE importer written from the published format rather than "
     "against a real file, so the first real .ase is its actual test. A rejection is worth "
     "reporting, not working around."),
    ("Coloring",
     "Set Animate to on and watch for a few seconds, then set it back to Off.",
     "Palette animates smoothly at the set speed and stops cleanly when disabled."),
    ("Coloring",
     "In Effects, toggle 'Binary (set)' and 'Duotone'.",
     "Each visibly changes the rendering and can be turned back off."),
    ("Coloring",
     "In Effects, enable '3D relief lighting' and drag the Light angle control.",
     "Relief shading appears and the highlight direction follows the angle."),
    ("Coloring",
     "In Effects, enable 'Distance glow' and adjust its strength/width.",
     "Glow appears around structure edges and responds to the controls."),

    # ---------------------------------------------------------------- quality
    ("Quality",
     "In Quality, toggle 'Auto-scale iterations with zoom' off and set Iterations manually to a low "
     "value (e.g. 200) at a moderately deep view.",
     "Image visibly loses detail / gains flat interior - i.e. the control takes effect."),
    ("Quality",
     "Raise Iterations to a high value (e.g. 100000) at that same view.",
     "Detail returns. Render takes longer but completes; app stays responsive."),
    ("Quality",
     "Re-enable 'Auto-scale iterations with zoom'.",
     "Iteration count in the status bar starts tracking zoom depth again."),
    ("Quality",
     "Change Anti-alias between 1x and 2x (and higher if offered) and compare edges.",
     "Higher AA visibly smooths edges. Frame time increases accordingly in the Performance panel."),
    ("Quality",
     "Open the Performance panel and watch it while navigating.",
     "FPS, frame time, GPU time, mode, effective iterations, precision and orbit length all update "
     "and look plausible."),

    # ---------------------------------------------------------------- locations
    ("Locations",
     "Navigate > Go to location… and enter a known deep coordinate.",
     "Dialog accepts full-precision input and the view jumps exactly there (status bar matches)."),
    ("Locations",
     "In the same dialog, enter an EXPRESSION rather than a decimal: put "
     "'-0.5 + 0.25*cos(pi/4)' in the real field and 'sqrt(2)/4' in the imaginary one, and go. "
     "Then try three that must be REFUSED: '2^i', 'sin(i)', and 'bogus(1)'.",
     "The valid expressions evaluate and the view lands there; the coordinate readout shows the "
     "evaluated decimal, not the text you typed. Each invalid one is rejected with a visible "
     "message and the view does NOT move - a coordinate must never be silently half-read."),
    ("Locations",
     "Navigate > Misiurewicz explorer… - let the gallery populate.",
     "A grid of Misiurewicz points appears, each with a live-rendered thumbnail that resolves "
     "(no permanently blank tiles) and its multiplier readouts: octaves of zoom per repeat and "
     "degrees of twist."),
    ("Locations",
     "In the explorer, pick a point and use it to jump (select, then solve and go).",
     "The solve reports progress rather than freezing the window, and the view lands on that "
     "point at depth - the landed view shows the expected shape, not a blank or interior-filled "
     "frame."),
    ("Locations",
     "Navigate > Random location, several times.",
     "Each jump lands somewhere valid and renders real structure - not a blank or all-interior frame."),
    ("Locations",
     "Navigate > Bookmarks > Add current view, then navigate away, then restore it from the menu.",
     "Bookmark is saved with a usable name and restores the exact view."),
    ("Locations",
     "Navigate > Bookmarks… - delete a bookmark, including one you have just added.",
     "Dialog opens, deletion works, the remaining list and its thumbnails stay consistent. "
     "(There is no rename: a bookmark is named when it is added.)"),
    ("Locations",
     "Navigate > Share location… and copy the result.",
     "Produces a shareable string/link for the current view without error."),
    ("Locations",
     "Navigate > Import .kfr… with a Kalles Fraktaler / Fraktaler-3 parameter file.",
     "Import succeeds and the view lands at the imported coordinates."),
    ("Locations",
     "File > Open view or location… with a previously exported PNG (or .fdn).",
     "The stored view is recovered and rendered."),
    ("Locations",
     "File > Gallery… - browse and open an entry.",
     "Gallery opens, thumbnails display, and selecting one loads that view."),

    # ---------------------------------------------------------------- output
    ("Export & capture",
     "Press Ctrl+S (Snapshot) at an interesting view.",
     "An image is written without freezing the UI, and the app reports where it went."),
    ("Export & capture",
     "Open the saved snapshot in an image viewer.",
     "It matches what was on screen (same framing and colors) and is not corrupt or truncated."),
    ("Export & capture",
     "File > Export image… at a LARGER size than the window (e.g. 4K) with supersampling on.",
     "Progress is shown, the export completes, and the app stays responsive or clearly indicates "
     "it is working."),
    ("Export & capture",
     "Open the 4K export.",
     "Full resolution, complete image, no missing tiles, no seams between tiles, no color banding "
     "differences across tile boundaries."),
    ("Export & capture",
     "Export once at a DEEP view (1e30x or deeper).",
     "Completes and matches the on-screen framing and coloring."),

    # ---------------------------------------------------------------- tools
    ("Tools",
     "Press M (Tools > Find minibrot + zoom to it).",
     "The app locates a minibrot and animates to it, landing on a real structure."),
    ("Tools",
     "Tools > Newton / Misiurewicz solver… - run it on the current view.",
     "Solver dialog opens, runs, and reports a result without hanging."),
    ("Tools",
     "Tools > Play tour… and play a bundled tour for at least a minute.",
     "Camera moves smoothly through the script, frames resolve, captions (if any) display correctly."),
    ("Tools",
     "Close the tour player.",
     "Playback stops and normal interactive control returns."),
    ("Tools",
     "Tools > Tour from current view… ",
     "Creates a tour seeded at the current view without error."),
    ("Tools",
     "Tools > Benchmark… and let it finish.",
     "Benchmark runs to completion and reports results; app remains usable afterwards."),
    ("Tools",
     "Tools > Render on farm… on a bundled tour with Also render on this machine; on a second "
     "machine, File > Render client… with the address and farm key it shows.",
     "Both windows show live status, frames come from both machines and the job completes; closing "
     "either window leaves its work running. (scripts/farm-pluto.ps1 compares the frames.)"),

    # ---------------------------------------------------------------- help/settings
    ("Help & settings",
     "Press F1 (Help & reference).",
     "Help window opens, content is readable and scrolls, no broken layout or missing sections."),
    ("Help & settings",
     "Help > Diagnostics… ",
     "Diagnostics window opens and shows real values (GPU/adapter, paths, log location), "
     "including a 'Deep-zoom arithmetic' line naming the backend in use. Three test buttons: "
     "Run self-test, Run UI test, Run GPU arithmetic check. The arithmetic check reports "
     "'result captured' (neutral, never green/red) and writes a report that Open results shows "
     "and Attach to an issue report… includes."),
    ("Help & settings",
     "Help > About (the last Help section). Read the 'Deep-zoom arithmetic' line.",
     "Names the arithmetic that has actually run and what the build contains. On the standard "
     "build: astro-float. On the accelerated build: rug, with the MPFR/GMP versions. Before any "
     "deep render it may say none has run yet - that is correct, not a missing value."),
    ("Help & settings",
     "Help > Faster deep zoom… ",
     "On the STANDARD build: explains the optional accelerated download and offers two buttons. "
     "'Download for this version' opens a URL containing THIS version's tag; 'All releases' opens "
     "the releases page. On the ACCELERATED build: says you are already running it instead, and "
     "offers no download."),
    ("Help & settings",
     "Help > Report an issue… ",
     "Opens the issue reporting path correctly (browser or dialog) with the app's details."),
    ("Help & settings",
     "Help > Check for updates.",
     "Performs a check and reports a clear result (up to date, or an update is available). No hang."),
    ("Help & settings",
     "File > Settings - change a setting, close and reopen the menu.",
     "Setting persists and takes effect."),

    # ---------------------------------------------------------------- linux
    # Mark this whole block N-A on a Windows review. Linux is a shipped platform as of 0.2.40 and
    # a second SHIPPED PACKAGE as of beta.20, but the rest of this checklist is written for
    # Windows, and several things here have never been exercised on real Linux hardware at all —
    # the four diagnostics below were implemented against /proc and sysfs and verified only to
    # COMPILE. Run this block on the Linux rig, on each GPU you can put in it.
    ("Linux",
     "Move ~/.config/Fractadyne aside (that is where `directories::ProjectDirs` puts the profile; "
     "$XDG_CONFIG_HOME overrides it) and launch the extracted tarball's ./fractadyne.",
     "True first run: welcome dialog, home view, no console errors. On exit a new "
     "~/.config/Fractadyne/session.toml exists — state belongs in the user profile, never beside "
     "the binary, so an extracted folder stays disposable."),
    ("Linux",
     "From the extracted tarball run ./fractadyne --selftest and read the goldens section.",
     "It runs to a verdict. Goldens are compared with the CROSS-GPU tolerance, not the strict one, "
     "because validation/golden/BLESSED-GPU.txt ships in the tarball — if the run reports strict "
     "failures on a non-3080 card, that file is missing from the package and every Linux tester "
     "will see expected vendor variance as a failure."),
    ("Linux",
     "Run ./fractadyne --selftest --selftest-filter live-res, then read the adapter line in the "
     "log: 'capability: TIMESTAMP_QUERY=true|false'.",
     "The settled-resolution invariant passes WHATEVER that capability says. This is the point of "
     "running it here: TIMESTAMP_QUERY is genuinely absent on the GL backend and on several "
     "Mesa/RADV/ANV combinations, and until now that path had only ever been faked on an NVIDIA "
     "card with FRACTADYNE_NO_TIMESTAMPS=1. A view stuck at ~1/3 resolution forever is the failure."),
    ("Linux",
     "Repeat the launch on each GPU the rig can take (NVIDIA / AMD / Intel), recording for each: "
     "the adapter line, the chosen backend, and whether deep views render correctly.",
     "Every card opens a window and renders. Record the adapter + backend per card — cross-vendor "
     "differences in the deep floatexp path are a known open bug (3080 all-black vs 3070 rich), "
     "so this is evidence-gathering as much as pass/fail."),
    ("Linux",
     "Run once under Wayland and once under X11 (log into an X11 session, or unset WAYLAND_DISPLAY "
     "so winit falls back).",
     "Window opens, resizes, and scales sensibly under both. Note any difference in DPI handling, "
     "cursor behavior or window decorations."),
    ("Linux",
     "Help > Diagnostics — check the four readings that have platform-specific implementations: "
     "process memory (/proc/self/status), free disk (statvfs), CPU topology (/proc/cpuinfo), and "
     "GPU VRAM (amdgpu sysfs, else nvidia-smi).",
     "All four report PLAUSIBLE, non-zero values that match what the system tools say. These were "
     "written for Linux and verified only to compile, so a zero or an absurd figure here is a real "
     "defect, not a cosmetic one."),
    ("Linux",
     "Exercise the native file dialogs: File > Open view or location…, and an export that asks for "
     "a path.",
     "The GTK dialogs open, are navigable, and the chosen path is honored. A missing GTK runtime "
     "shows up here first."),
    ("Linux",
     "Run on a box with no audio server (or with FRACTADYNE_NO_SOUND=1) and let a long render "
     "finish.",
     "No crash, no hang, and no error spew when the finish tone cannot play — audio is a nicety "
     "and must never be able to take the app down."),
    ("Linux",
     "Run ./fractadyne --version over SSH with no DISPLAY set.",
     "Prints 'fractadyne <version> (build N, g<commit>)' and exits cleanly without trying to open a "
     "window. The version must match the tag being reviewed; a build from the source tarball reads "
     "'g<commit>-archive'."),
    ("Linux",
     "After the session above, check ~/.config/Fractadyne/logs/ for crash-*.txt.",
     "No new crash reports. (If any exist this run FAILS and the file must be attached — the log "
     "directory is the Linux equivalent of the Windows config\\logs folder checked earlier.)"),

    # ------------------------------------------------------- accelerated build (optional artifact)
    # Mark this whole block N-A if you are only reviewing the standard download. Since
    # v0.2.41-beta.20 there are TWO accelerated packages, and they are packaged differently on
    # purpose (Windows ships the GMP/MPFR DLLs; Linux links the system libraries), so the
    # platform-specific rows below are not interchangeable - run the pair for the platform in hand.
    ("Accelerated build",
     "WINDOWS: extract fractadyne-<tag>-windows-x64-accelerated.zip to a NEW folder and run "
     "fractadyne.exe from it. Do this on a machine (or account) with no MSYS2 and no MinGW on PATH.",
     "Window opens normally. NO 'the code execution cannot proceed' or missing-DLL dialog - the "
     "package must be self-contained apart from the .dll files beside the executable."),
    ("Accelerated build",
     "LINUX: extract fractadyne-<tag>-linux-x64-accelerated.tar.gz to a new folder on a distro "
     "with glibc 2.39+ (Ubuntu 24.04+, Debian 13+) and run ./fractadyne from it. Use a machine "
     "with only the RUNTIME libraries (libgmp10, libmpfr6) - no -dev packages, no build tools.",
     "Window opens normally. This package deliberately does NOT bundle GMP/MPFR, so it must find "
     "the system ones; a missing-library error here means the packaging assumed something the "
     "target does not have."),
    ("Accelerated build",
     "LINUX: run the same tarball on an OLDER distro (Ubuntu 22.04 / Debian 12).",
     "It refuses to start with a clear glibc / missing-symbol message - and the STANDARD "
     "linux-x64.tar.gz still runs there. The accelerated package has a higher floor by "
     "construction (its GMP requirement forces a newer build host); what must not happen is a "
     "confusing failure with no standard build to fall back to."),
    ("Accelerated build",
     "On the accelerated build, open Help > Faster deep zoom and read the download link it offers "
     "(hover it if the text is elided).",
     "It names the package for the platform you are running - .zip on Windows, .tar.gz on Linux - "
     "and the version matches the running build. Offering the other platform's file is a dead "
     "download even though the link resolves."),
    ("Accelerated build",
     "Help > About on that build.",
     "'Deep-zoom arithmetic' names rug and reports the MPFR and GMP versions."),
    ("Accelerated build",
     "Check that your existing locations, bookmarks and last session are present.",
     "All there. Settings live in the user profile, not beside the executable, so the two builds "
     "share them and nothing needs importing."),
    ("Accelerated build",
     "Open the same deep location (1e50 or deeper) in BOTH builds and compare the images "
     "side by side; export a PNG from each if unsure.",
     "Visually identical. The two backends are byte-identical by construction and by test, so ANY "
     "visible difference is a bug worth stopping the release for."),
    ("Accelerated build",
     "Dive into a deep view on both builds and watch the pause before the picture starts "
     "resolving (the reference-orbit build).",
     "Noticeably shorter on the accelerated build. This is the only user-visible difference there "
     "should be. Note both timings."),
    ("Accelerated build",
     "WINDOWS: delete libmpfr-6.dll from the accelerated folder and try to launch it. Restore it "
     "after. (LINUX equivalent: temporarily move the tarball to a machine without libmpfr6.)",
     "Fails to start with a missing-library error rather than silently falling back to the slow "
     "arithmetic. Restoring the file makes it work again."),
    ("Accelerated build",
     "On the PUBLISHED release page, compare the 'Which download?' table against the Assets list "
     "at the foot of the page.",
     "Every attached asset has a row, and every row names an attached asset. The table is written "
     "by hand and the asset list is produced by the build jobs, so they drift silently: "
     "v0.2.41-beta.20 shipped the Linux accelerated tarball attached but unlisted, which reads to "
     "a visitor exactly like a build that failed."),

    # ---------------------------------------------------------------- persistence
    ("Persistence",
     "Navigate to a distinctive deep view, then quit via File > Quit.",
     "App exits cleanly - no hang, no crash dialog, no lingering process."),
    ("Persistence",
     "Relaunch the app.",
     "It reopens on the SAME view you left, with the same fractal, palette and settings."),
    ("Persistence",
     "Check the profile's logs folder for crash-*.txt files created during this run "
     "(Windows: %APPDATA%\\Fractadyne\\Fractadyne\\config\\logs; Linux: ~/.config/Fractadyne/logs).",
     "No new crash reports. (If any exist, this run FAILS and the file must be attached.)"),

    # ---------------------------------------------------------------- stability
    ("Stability",
     "Leave the app running idle at a deep view for 5 minutes.",
     "No creeping memory growth to the point of instability, no watchdog restart, view still correct."),
    ("Stability",
     "With the view fully settled and the mouse OFF the window, watch the performance panel's "
     "activity line and your GPU/fan (Task Manager's GPU column, or nvidia-smi / radeontop) for a "
     "minute.",
     "The activity line reads 'idle' AND the app stops drawing: GPU usage falls to ~0 and STAYS "
     "there. A steady 1-4 fps trickle on a static picture is the defect fixed in beta.18 - the "
     "app was re-rendering a finished frame forever. Touch the window and it must wake instantly. "
     "FRACTADYNE_TRACE=idle names whatever is holding it awake if this fails."),
    ("Stability",
     "Do a fast, sustained zoom-in / zoom-out / pan session for ~2 minutes.",
     "No freeze, no device-loss restart, no crash. The app keeps up or degrades gracefully."),
    ("Stability",
     "Switch fractal type, color method and palette rapidly several times in a row.",
     "No crash and no stuck frame; the final selection is what renders."),

    # ------------------------------------------------- palette interchange (other applications)
    # ⭐⭐These exist because our automated palette checks all close a loop with OURSELVES: the
    # importers are gated against fixtures this repo wrote, and the .ggr round trip parses our own
    # output with our own parser. That proves CONSISTENCY, never CORRECTNESS — a byte order or an
    # index convention we have wrong in both directions passes every one of them. Only another
    # application can say whether the file means to it what it means to us.
    ("Palette interchange",
     "In the gradient editor, build or load a gradient, give it a name and press 'Save .ggr…'. "
     "Then press 'Import .ggr…' and load the file you just wrote.",
     "It comes back looking identical - same colors, same midpoints, same curves. The editor does "
     "NOT report it as approximated unless a segment uses a Bézier curve you actually bent."),
    ("Palette interchange",
     "⭐Open that exported .ggr in GIMP (drop it in the gradients folder, or File ▸ Open in the "
     "Gradients dock) and compare it with the editor's preview bar side by side. Mark BLOCKED if "
     "GIMP is not available.",
     "GIMP lists it, the name is the one you typed, and the ramp matches ours - including where "
     "each midpoint sits and where a curved segment bends. This is the one direction no test here "
     "can check: our round trip parses our own output with our own parser, which would agree with "
     "itself even if the format were wrong."),
    ("Palette interchange",
     "⭐Open the SAME file in a second application that reads .ggr - Krita (Gradients docker) or "
     "Inkscape. Mark BLOCKED if neither is available.",
     "It loads and matches. A second reader matters because GIMP authored this format and is "
     "forgiving of files shaped the way it writes them; a second implementation is where a "
     "tolerated quirk shows up as a difference."),
    ("Palette interchange",
     "In the editor set one segment's Curve to Bézier and drag a control point well off the "
     "diagonal, then 'Save .ggr…' again and re-import it.",
     "The save message NAMES how many segments it had to approximate. On re-import those segments "
     "are straight blends, and the shape you drew is gone. That is the format's limit, not a bug - "
     "what is being checked is that it SAID so rather than flattening in silence."),
    ("Palette interchange",
     "⭐In GIMP, author a gradient that uses a curved (not linear) segment, an HSV-anticlockwise "
     "segment and a midpoint dragged well off center. Save it and import it here. Mark BLOCKED if "
     "GIMP is not available.",
     "All three survive: the curve bends the same way, the hue sweep goes the long way round, and "
     "the midpoint sits where GIMP put it. ⚠Every .ggr fixture in the test suite was written by "
     "this repo, so a file authored elsewhere is the only real test of the parser."),
    ("Palette interchange",
     "⭐Load a .ugr gradient that carries a 'rotation=' value, and compare the result against the "
     "same gradient shown in Ultra Fractal. Mark BLOCKED if Ultra Fractal is not available.",
     "The colors are rotated the same way round. ⚠The rotation is applied but its DIRECTION has "
     "never been checked against the source application - a sign error here still produces a "
     "plausible palette, which is why only a comparison can catch it."),
    ("Palette interchange",
     "⭐Import a real Adobe .ase swatch file - one exported from Photoshop or Illustrator, not one "
     "written for this test. Mark BLOCKED if you have none.",
     "It loads as an evenly spaced gradient, OR is rejected with a specific reason. ⚠Either outcome "
     "is information: this is the ONE importer written from the published layout rather than "
     "against a real file, and its own fixtures share the parser's understanding of the format. A "
     "rejection is worth reporting, not working around."),
    ("Palette interchange",
     "Save a gradient into the library (type a name, press Save), quit the application, relaunch "
     "it, open the gradient editor and load that entry from the 'Saved' menu.",
     "It is still there after the restart and comes back with its curves, midpoints and color "
     "spaces intact - not flattened to plain stops."),

    # ------------------------------------------------- the on-disk reference-orbit cache (beta.78)
    # The thing it saves is minutes to an hour of arbitrary-precision work; the thing it can get
    # wrong is a plausible picture of the wrong place. The selftest pins the second (bit-identity
    # against a fresh build, and that the worker finds the entry unaided); these rows are the
    # user-visible half - that a return visit is actually fast, and that the controls tell the truth.
    ("Reference cache",
     "Open a deep location (validation/spiral-9.98e60205.fdn, or any view past ~1e1000) and let it "
     "finish its reference build. Quit, relaunch, and open the SAME location again; then zoom or "
     "pan a little way from it.",
     "The second visit renders in seconds, not minutes - the log carries an 'orbit cache HIT' line "
     "and no long 'building reference' phase - and the nearby view reuses the same orbit (another "
     "HIT, no rebuild). The picture is the one the first visit showed."),
    ("Reference cache",
     "File > Settings > Reference cache... . Press 'Open folder'.",
     "The window shows the cache's folder path, a usage bar against the limit with the orbit "
     "count, and the orbits it holds (iterations, precision, size, last used). 'Open folder' "
     "opens that folder in the file manager and the .orbit files are there."),
    ("Reference cache",
     "Set the limit BELOW the current usage (drag the MB value down).",
     "Usage drops under the new limit at once. What went was the CHEAPEST orbits (short, shallow); "
     "the deep one from the first row is still listed - a stream of quick entries must never "
     "displace the hour-long one."),
    ("Reference cache",
     "Press 'Clear cache...'. Cancel once; then do it again and confirm.",
     "It asks first (Cancel first, the red Delete second). After Delete the usage reads 0 orbits, "
     "the folder is empty, and the next visit to the deep location rebuilds its reference (slow "
     "again) - clearing cost time, not data."),
    # ------------------------------------------------------ coloring & view features (0.4.0)
    # The 0.4.0 coloring and view features, one row each (2026-12-08, before 0.4.0-beta.1: the
    # checklist had no row for them, while the self-test and the UI walk already checked most).
    ("Coloring & view features",
     "Coloring > Method: Orbit shape. Try each Shape: Spikes, Swirl, Area, Swept area.",
     "Each shape gives the view its own coherent texture, and the palette is fitted to the values "
     "on screen."),
    ("Coloring & view features",
     "Coloring: raise Angle phase; then turn on Binary decomposition; then the rays.",
     "Angle phase shifts the colors around each band, Binary decomposition splits the bands into "
     "two tones, and the rays run straight out from the set. Each picture is coherent."),
    ("Coloring & view features",
     "Effects > Equipotential lines on; change Spacing and Width, then zoom deeper.",
     "Contour lines follow the set's level curves, evenly spaced, and keep their spacing at every "
     "depth."),
    ("Coloring & view features",
     "Effects > Edge shading on; then toward the inside's color.",
     "A shaded line runs along the set's edge, as wide in screen pixels at any export size."),
    ("Coloring & view features",
     "Effects > Relief lighting: turn on the steeper slope near the set and the highlight; drag "
     "the light's dial.",
     "The relief steepens toward the set with a highlight, and the dial turns the light (in "
     "degrees)."),
    ("Coloring & view features",
     "Coloring > Scale: try each curve.",
     "Each curve moves where the palette's colors fall; the picture stays coherent."),
    ("Coloring & view features",
     "Coloring > Wrap: repeat, mirror and clamp; then Steps.",
     "Mirror runs the palette back and forth, clamp holds its ends, and steps band it."),
    ("Coloring & view features",
     "Coloring > Equalize colors on, with its share at 1.",
     "Each color of the palette covers about the same share of the picture."),
    ("Coloring & view features",
     "Coloring > Blend in OKLab on, then off.",
     "Blends between the palette's colors look cleaner in OKLab; off gives the picture as before."),
    ("Coloring & view features",
     "Palette: move Brightness, Contrast and Saturation; then reset them.",
     "The palette lightens, gains contrast, and loses or gains color without a recalculation; the "
     "reset restores it."),
    ("Coloring & view features",
     "Coloring: turn on Gloss, Bump, Layer and Band texture over Smooth, one at a time.",
     "Each shapes the picture by its statistic; at zero strength it is plain Smooth."),
    ("Coloring & view features",
     "Coloring > Inside: Period. Look at the bulbs, then a minibrot.",
     "Each bulb's inside takes its period's color, and a minibrot's copies of the bulbs repeat "
     "them."),
    ("Coloring & view features",
     "A Julia view with an attracting cycle (c = -0.123 + 0.745i): Inside: Basins. Then the "
     "Mandelbrot set with Basins.",
     "The inside shows smooth bands around the cycle's points; the Mandelbrot set's inside is "
     "banded by each point's own cycle."),
    ("Coloring & view features",
     "Coloring > Method: Orbit trap. Try each Shape; then move, turn and size the trap.",
     "Each of the twelve shapes colors the view in its own pattern, and moving, turning and "
     "sizing the trap changes it."),
    ("Coloring & view features",
     "Orbit trap > Shape: Outline. Load SVG..., then Text...: type a word and pick a font.",
     "The drawing's or the letters' outline colors the view in their shape; the Text window "
     "previews the outline as you type."),
    ("Coloring & view features",
     "Orbit trap: a wave shape; move Phase and animate it. Then set a pivot off the shape's "
     "center and turn the trap.",
     "The wave slides along itself and loops with no jump; with a pivot the shape turns around "
     "that point."),
    ("Coloring & view features",
     "Orbit trap at 1e20x: turn on Tail, then Fit to view.",
     "The trap draws at depth instead of a flat picture, and Fit to view picks the tail."),
    ("Coloring & view features",
     "Turn the view with its dial, Ctrl+drag and the keys; then reset the turn.",
     "The picture turns about the center and keeps rendering; the overview map and clicks follow "
     "the turn; the reset returns it upright."),
    ("Coloring & view features",
     "A custom formula with a parameter: Slice, tilt the parameter into the picture.",
     "The picture changes to the slice; flat returns the plain formula."),
    ("Coloring & view features",
     "A custom formula with parameters: drag a slider, on a shallow and on a deep view.",
     "The picture redraws as you drag, at depth too, and settles on the value."),
    ("Coloring & view features",
     "Formula > Collection > Quaternions: open each.",
     "Each shows its picture at its starting view."),
    ("Coloring & view features",
     "Export the view as JPG, AVIF and GIF.",
     "Each file opens and shows the picture, and the view reopens from it."),
    ("Coloring & view features",
     "Zoom video with Angle phase, Binary decomposition or the rays on.",
     "The video draws them; the options it cannot draw are named before it starts."),
    ("Coloring & view features",
     "Play tours/coloring-showcase.toml, then render its first seconds.",
     "The coloring changes at its keyframes (crossfading where asked) and the colors cycle; the "
     "rendered frames show the same."),
    ("Coloring & view features",
     "Coloring > Custom coloring: write a short program; then one with an error.",
     "The view takes the program's colors; an error is named where it is and the view keeps its "
     "picture."),
    ("Coloring & view features",
     "Dual view: Linked Julia colors on.",
     "The Julia pane colors each z as the set colors the same c."),
    ("Coloring & view features",
     "Help > Language: switch to each language and open the panels and windows.",
     "Every label fits: nothing cut off, off screen or overlapping; a draft language says it is "
     "one."),
    ("Screen",
     "Run the SCREEN gate on this machine AND on the RX 6800 XT: scripts\\gpu-validate.ps1 (its "
     "step 08 captures three autopilot dives at 2^800 into screen\\run1-3), then "
     "python scripts\\dive-capture\\screengate.py screen\\run1 screen\\run2 screen\\run3.",
     "screengate: PASS - median blank and flat at most 7%, no mid-dive blank episode, at most 3 "
     "flash episodes, no frozen picture while the view moved, and the three runs within 10 points "
     "of each other. RED or "
     "VACUOUS is not a pass: every per-pass metric once said the blank-frame fix worked while the "
     "screen got worse."),
    # ------------------------------------------------------------ release gates (run:)
    # Each is a command whose RECORDED exit code is the evidence: run it through
    # scripts/run_ledger.py, and checklist_coverage.py --release VERSION finds the row.
    ("Release gates",
     "Run the live-output gate with the release binary: python scripts/run_ledger.py run -- "
     "--livetest tours/grand-tour.toml --size 480x270",
     "VERDICT PASS (exit 0): 24/24 checkpoints, 0 drifted, 0 STARVED. Recorded in "
     "validation/runs/<version>.tsv."),
    ("Release gates",
     "Run the self-test's opt-in deep-location group: python scripts/run_ledger.py run -- "
     "--selftest --selftest-filter deep-location --out logs/optin/report.md",
     "Every check passes (exit 0). A full --selftest never runs this group (it costs minutes), so "
     "this is the only run it gets. --out keeps the full run's validation/report.md."),
    ("Release gates",
     "Run the self-test's opt-in fe-df32-probe group: python scripts/run_ledger.py run -- "
     "--selftest --selftest-filter fe-df32-probe --out logs/optin/report.md",
     "Every check passes (exit 0). Where the floatexp and df32 paths agree exactly (the RTX 3080) "
     "only the control carries a verdict; the RX 6800 XT under Linux is where it arbitrates."),
    ("Release gates",
     "Run the motion test with a second device, the window's own card as the worker: python "
     "scripts/run_ledger.py run -- --motiontest --worker-gpu same",
     "VERDICT PASS (exit 0), A7 provenance 0. Every other gate keeps one GPU, which is how a "
     "worker's frames writing into the window's timings went unseen until a field log (2026-10-16). "
     "Pins the worker's frames supersede are reported under A4 and not gated (by design)."),
    ("Release gates",
     "Hold the zoom-smoothness matrix: fractadyne --zoomtest --zoomtest-gate smooth on each "
     "continuous, jump-start and hand-over row of design/live-zoom-smoothing.md's P-G matrix, "
     "and --zoomtest-gate appetite on its appetite row.",
     "Every row exits 0. Not yet a gate: the held-picture bound fails on every Smooth row, on "
     "beta.19 too - open sizing work (design/live-render-robustness.md, W8 rung 1)."),
    ("Release gates",
     "Run the torture ladder's increment 2 on the RX 6800 XT: the no-BLA regime that actually "
     "loses the device.",
     "The rung (`--torture live/regime`, W9) passed three runs running on the RX 6800 XT (dev.23, "
     "2026-10-16) and runs in every full field battery (step 09, declared to exit 0); not yet a "
     "checklist gate, because the checklist cannot read a field battery's result."),
    ("Sign-off",
     "Review every FAIL and BLOCKED row above with the release decision in mind.",
     "Either all rows PASS, or each non-PASS has an agreed decision (fix before release / accept "
     "and document). Record the decision on the Cover sheet."),
]



# The card the goldens are blessed on. The self-test compares exactly only there (anywhere else on
# a loose mean), so this is the release gate's reference: checklist_coverage.py fails when
# validation/golden/BLESSED-GPU.txt names another card, and `--selftest --bless` on another card
# writes that card's own set (validation/golden/<card>/) unless --bless-new-adapter says to move the
# reference. Moving it is a decision; it takes both keys.
REFERENCE_ADAPTER = "NVIDIA GeForce RTX 3080"


# ---------------------------------------------------------------------------------------------
# Which machine check enforces each step, in STEP ORDER. See design/checklist-automation.md.
#
# Paired POSITIONALLY rather than carried inside the tuples because STEPS is partly generated
# (one row per fractal, one per color method), so not every step is a literal to edit. The area
# is repeated here so a reordered or inserted step misaligns loudly instead of silently crediting
# one step with another's coverage - `scripts/checklist_coverage.py` checks both.
#
#   planned:<rest>   declared but NOT yet implemented; counts as outstanding, never as covered
#   test:<name>      a cargo test name substring, must resolve against `cargo test -- --list`
#   selftest:<name>  a --selftest check name, must appear in selftest.rs
#   uitest:<name>    a --uitest check name, must appear in uitest.rs
#   harness:<flag>   a CLI flag that must exist in the argument parser
#   script:<path>    a repo file that must exist
#   run:<command>    a gate whose RECORDED run is the evidence: the command must exist, and
#                    `checklist_coverage.py --release VERSION` requires an exit 0 (or the exits an
#                    `[exit …]` suffix lists) from VERSION's binary in validation/runs/VERSION.tsv,
#                    recorded by scripts/run_ledger.py
#   partial:<e>      the effect is enforced; a gesture or an aesthetic judgment is not
#   manual/process   no machine enforcer is possible - the reason is in the plan document
ENFORCERS = [
    ("Launch", "partial:uitest:no-crash-files"),
    ("Launch", "test:title_string_matches_version"),
    ("Launch", "test:welcome_shows_once"),
    ("Launch", "selftest:home"),
    ("Layout & theme", "uitest:layout-regions"),
    ("Layout & theme", "partial:test:every_ui_glyph_has_a_font_that_can_draw_it"),
    ("Layout & theme", "partial:test:theme_contrast_meets_minimum"),
    ("Layout & theme", "uitest:status-bar-populated"),
    ("Layout & theme", "manual"),
    ("Layout & theme", "uitest:panel-toggle-reflows"),
    ("Window sizing", "partial:uitest:layout-regions"),
    ("Window sizing", "partial:uitest:layout-regions"),
    ("Window sizing", "uitest:window-maximize-restore"),
    ("Window sizing", "uitest:window-rapid-resize"),
    ("Window sizing", "manual"),
    ("Navigation", "partial:test:click_zoom_applies_factor"),
    ("Navigation", "partial:test:click_zoom_applies_factor"),
    ("Navigation", "partial:test:toolbar_zoom_actions"),
    ("Navigation", "partial:test:pan_pixels_moves_exactly_one_pixel_per_pixel"),
    ("Navigation", "partial:test:zoom_at_keeps_the_point_under_the_cursor_fixed"),
    ("Navigation", "test:undo_redo_round_trip"),
    ("Navigation", "test:home_view_is_the_default"),
    ("Navigation", "test:reset_view_is_the_default"),
    ("Navigation", "partial:test:minimap_drag_signs"),
    ("Deep zoom", "partial:selftest:depth-ladder-coherent"),
    ("Deep zoom", "selftest:zoom-sequence across direct→df32 seam"),
    ("Deep zoom", "selftest:depth-ladder-coherent"),
    ("Deep zoom", "selftest:extreme-depth-coherent"),
    ("Deep zoom", "partial:selftest:normalize-reduces-speckle"),
    ("Deep zoom", "partial:selftest:normalize-reduces-speckle"),
    ("Deep zoom", "partial:selftest:pan consistency"),
    ("Deep zoom", "run:--autodive-home [exit 0,3]"),
    ("Fractal types", "selftest:home"),
    ("Fractal types", "selftest:multibrot3"),
    ("Fractal types", "selftest:multibrot4"),
    ("Fractal types", "selftest:multibrot5"),
    ("Fractal types", "selftest:tricorn"),
    ("Fractal types", "selftest:burning-ship"),
    ("Fractal types", "selftest:celtic"),
    ("Fractal types", "selftest:buffalo"),
    ("Fractal types", "selftest:phoenix"),
    ("Fractal types", "selftest:newton"),
    ("Fractal types", "selftest:multibrot3-1e6"),
    ("Fractal types", "selftest:julia-coherent"),
    ("Fractal types", "partial:test:dual_view_splits_the_viewports"),
    ("Fractal types", "partial:test:julia_viewport_zooms_independently"),
    ("Fractal types", "test:leaving_dual_restores_the_single_view"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:colour methods are all different"),
    ("Coloring", "selftest:palettes are all different and coherent"),
    ("Coloring", "selftest:control changes the image"),
    ("Coloring", "selftest:control changes the image"),
    ("Coloring", "partial:selftest:control changes the image"),
    ("Coloring", "selftest:log-scale-changes-the-image"),
    ("Coloring", "partial:selftest:gradient-edit-changes-the-image"),
    ("Coloring", "manual"),
    ("Coloring", "partial:selftest:map-bands-are-exact"),
    ("Coloring", "partial:selftest:map-bands-are-exact"),
    ("Coloring", "manual"),
    ("Coloring", "partial:selftest:ugr-color-is-bgr"),
    ("Coloring", "partial:selftest:ggr-colour-space-is-per-segment"),
    ("Coloring", "manual"),
    ("Coloring", "partial:test:palette_animation_advances_and_stops"),
    ("Coloring", "selftest:control changes the image"),
    ("Coloring", "partial:selftest:control changes the image"),
    ("Coloring", "partial:selftest:control changes the image"),
    ("Quality", "partial:selftest:explicit iteration count honoured verbatim"),
    ("Quality", "partial:selftest:explicit iteration count honoured verbatim"),
    ("Quality", "test:recommended_max_iter_never_decreases_with_depth"),
    ("Quality", "selftest:supersampling softens edges"),
    ("Quality", "partial:uitest:perf-fields-populated"),
    ("Locations", "test:go_to_round_trips_a_deep_coordinate"),
    ("Locations", "selftest:expression functions & constants"),
    ("Locations", "uitest:misiurewicz-explorer"),
    ("Locations", "uitest:misiurewicz-jump-lands"),
    ("Locations", "selftest:random-locations-coherent"),
    ("Locations", "test:bookmark_round_trip"),
    ("Locations", "test:bookmark_delete_keeps_the_list_consistent"),
    ("Locations", "test:share_string_round_trip"),
    ("Locations", "test:kfr_import_keeps_every_digit_of_a_deep_centre"),
    ("Locations", "selftest:metadata round-trips a deep view"),
    ("Locations", "partial:test:gallery_scan_and_load"),
    ("Export & capture", "partial:test:snapshot_writes_a_file"),
    ("Export & capture", "selftest:snapshot-matches-the-view"),
    ("Export & capture", "selftest:export-4k-complete"),
    ("Export & capture", "selftest:tiled chunked export is bit-identical"),
    ("Export & capture", "partial:selftest:deep-export-matches-the-view"),
    ("Tools", "partial:selftest:deep minibrot: size, framing, center accuracy"),
    ("Tools", "selftest:Misiurewicz multiplier vs closed forms"),
    ("Tools", "harness:--livetest"),
    ("Tools", "test:stopping_playback_restores_interaction"),
    ("Tools", "selftest:generated dive script round-trips"),
    ("Tools", "harness:--benchmark-std"),
    ("Tools", "partial:harness:--farmtest"),
    ("Help & settings", "partial:test:help_sections_all_render"),
    ("Help & settings", "uitest:diagnostics-populated"),
    ("Help & settings", "test:about_names_the_running_backend"),
    ("Help & settings", "test:accelerated_asset_url"),
    ("Help & settings", "test:issue_url_is_well_formed"),
    ("Help & settings", "test:update_check_reaches_a_verdict"),
    ("Help & settings", "test:a_setting_survives_save_and_reload"),
    ("Linux", "test:config_lives_in_the_user_profile"),
    ("Linux", "harness:--selftest"),
    ("Linux", "selftest:live-res"),
    # Swappable cards, two session types, and native GTK dialogs: a person with the hardware in
    # front of them. Nothing in this repo can stand in for any of the three.
    ("Linux", "manual"),
    ("Linux", "manual"),
    ("Linux", "uitest:diagnostics-populated"),
    ("Linux", "manual"),
    ("Linux", "harness:--no-sound"),
    # The version STRING is pinned by a test; that it prints without a display is the untested half.
    ("Linux", "partial:test:title_string_matches_version"),
    ("Linux", "uitest:no-crash-files"),
    ("Accelerated build", "script:scripts/build-accelerated.ps1"),
    ("Accelerated build", "script:scripts/build-accelerated.sh"),
    # No CI runs the tarball on an OLD distro, and no test can: it needs a second machine with a
    # different glibc. This is one of the rows that genuinely cannot be automated here.
    ("Accelerated build", "manual"),
    ("Accelerated build", "test:the_url_names_this_platforms_package"),
    ("Accelerated build", "test:about_names_the_running_backend"),
    ("Accelerated build", "test:config_lives_in_the_user_profile"),
    ("Accelerated build", "partial:test:identity_holds_where_the_multiply_algorithms_diverge"),
    ("Accelerated build", "harness:--bench-bignum"),
    ("Accelerated build", "manual"),
    # The release page's guide is hand-written and its asset list is generated; nothing in this
    # repo can compare the two, because the comparison only exists after the workflow publishes.
    ("Accelerated build", "process"),
    ("Persistence", "partial:uitest:clean-exit-marker"),
    ("Persistence", "test:a_deep_view_and_its_colouring_survive_a_restart"),
    ("Persistence", "uitest:no-crash-files"),
    ("Stability", "harness:--soak"),
    ("Stability", "partial:test:both_views_quiet_and_nothing_animating_is_quiescent"),
    ("Stability", "harness:--torture"),
    ("Stability", "partial:selftest:rapid-switching-settles-on-the-final-choice"),
    ("Palette interchange", "partial:test:a_ggr_written_here_reads_back_identically"),
    ("Palette interchange", "manual"),
    ("Palette interchange", "manual"),
    ("Palette interchange", "partial:test:an_unbent_bezier_exports_as_linear_and_a_bent_one_is_reported"),
    ("Palette interchange", "manual"),
    ("Palette interchange", "manual"),
    ("Palette interchange", "manual"),
    ("Palette interchange", "partial:test:a_saved_gradient_round_trips_through_toml_without_flattening"),
    # The identity and the unaided hit are machine-proven at 1e30; the relaunch and the "seconds,
    # not minutes" at real depth are the human half.
    ("Reference cache", "partial:selftest:an orbit from the disk cache renders the same as a fresh pick"),
    ("Reference cache", "uitest:reference-cache"),
    ("Reference cache", "partial:test:eviction_drops_the_cheapest_orbit_not_the_oldest"),
    ("Reference cache", "partial:test:clear_removes_every_entry_and_stray_temp_files"),
    # Coloring & view features (0.4.0). The checks named are each feature's own; where the walk
    # alone sees it, the gesture and the judgment stay human (partial).
    ("Coloring & view features", "selftest:the orbit's shape is its definition along each orbit"),
    ("Coloring & view features", "selftest:Angle phase is anti-aliased by its own footprint"),
    ("Coloring & view features", "selftest:equipotential lines keep their spacing at every depth"),
    ("Coloring & view features", "selftest:edge shading is its definition"),
    ("Coloring & view features", "selftest:relief lighting is its definition"),
    ("Coloring & view features", "selftest:every palette map curve is its definition"),
    ("Coloring & view features", "selftest:the palette's wraps and steps are their definitions"),
    ("Coloring & view features", "selftest:Equalize colors gives each color about the same area"),
    ("Coloring & view features", "selftest:Blend in OKLab colors every pixel from the OKLab table"),
    ("Coloring & view features", "selftest:brightness, contrast and saturation are each color put through the adjustment"),
    ("Coloring & view features", "selftest:the stripe gloss at amount 0, or on no highlight, is the frame without it to the bit"),
    ("Coloring & view features", "selftest:the inside's period and multiplier are the CPU's"),
    ("Coloring & view features", "selftest:a Julia set's basins count as the CPU's"),
    ("Coloring & view features", "selftest:{label} at 1e30x: BLA moves no more pixels than a nudge"),
    ("Coloring & view features", "selftest:outline from the text"),
    ("Coloring & view features", "selftest:a trap turned about a pivot is the shape turned in place"),
    ("Coloring & view features", "selftest:the trap's tail draws the"),
    ("Coloring & view features", "selftest:a view turned by quarter turns is the unturned view's lanes turned"),
    ("Coloring & view features", "selftest:a slice draws its formula worked out by hand"),
    ("Coloring & view features", "selftest:a formula's parameters are the values it is given"),
    ("Coloring & view features", "selftest:Quaternion Julia set, lobed cut"),
    ("Coloring & view features", "selftest:JPG, AVIF and GIF exports are the picture within what their settings keep"),
    ("Coloring & view features", "partial:uitest:zoom-video-angle"),
    ("Coloring & view features", "selftest:a rendered tour's frame is drawn in the coloring its keyframes name"),
    ("Coloring & view features", "selftest:a Smooth hook is the Smooth method"),
    ("Coloring & view features", "selftest:a linked Julia pane colors z = c as the set colors c"),
    ("Coloring & view features", "partial:uitest:languages"),
    ("Screen", "run:scripts/dive-capture/screengate.py"),
    ("Release gates", "run:--livetest tours/grand-tour.toml"),
    ("Release gates", "run:--selftest --selftest-filter deep-location"),
    ("Release gates", "run:--selftest --selftest-filter fe-df32-probe"),
    ("Release gates", "run:--motiontest --worker-gpu same"),
    ("Release gates", "planned:run:--zoomtest-gate (the P-G matrix; Smooth rows RED on beta.19 too)"),
    ("Release gates", "planned:torture increment 2 (the no-BLA lethal regime, RX 6800 XT)"),
    ("Sign-off", "process"),
]

assert len(ENFORCERS) == len(STEPS), (
    "ENFORCERS has %d rows but STEPS has %d - every step needs one, even if it is 'manual'"
    % (len(ENFORCERS), len(STEPS))
)
for _i, ((_area, _enf), _step) in enumerate(zip(ENFORCERS, STEPS), start=1):
    assert _area == _step[0], (
        "enforcer row %d says area %r but step %d is in %r - the tables have drifted apart"
        % (_i, _area, _i, _step[0])
    )

def enforcer_label(enf):
    """Turn an enforcer string into something a TESTER can act on, plus a flag for coloring.

    The raw form (`partial:test:click_zoom_applies_factor`) is developer notation. What the person
    holding the workbook needs to know is only: is this already machine-checked, partly, or not at
    all — and if partly, that the part left to them is the part a machine cannot judge.
    """
    if enf == "process":
        return "—", "none"
    if enf == "manual":
        return "MANUAL — needs a person (see design/checklist-automation.md)", "manual"
    # (A `planned:` row used to fall through to "AUTO — planned: …" and count as automated.)
    if enf.startswith("planned:"):
        return ("NOT YET AUTOMATED — planned: %s" % enf[len("planned:"):]), "manual"
    partial = enf.startswith("partial:")
    rest = enf[len("partial:"):] if partial else enf
    kind, _, name = rest.partition(":")
    where = {
        "test": "cargo test",
        "selftest": "--selftest",
        "uitest": "--uitest",
        "harness": "CLI",
        "script": "script",
        "run": "a recorded run of this release (scripts/run_ledger.py)",
    }.get(kind, kind)
    if partial:
        # Deliberately generic about WHAT is left over: it differs per row — the gesture, the
        # appearance, or something the harness simply cannot see — and a per-row sentence here
        # would drift from the plan document that actually explains each one.
        return ("PARTLY AUTO — %s: %s\n"
                "Still yours: whatever the machine cannot judge — see "
                "design/checklist-automation.md." % (where, name)), "partial"
    return "AUTO — %s: %s" % (where, name), "auto"


def build(out_path):
    from openpyxl import Workbook
    from openpyxl.styles import Alignment, Border, Font, PatternFill, Side
    from openpyxl.utils import get_column_letter
    from openpyxl.worksheet.datavalidation import DataValidation

    wb = Workbook()

    # ---------------------------------------------------------------- Cover
    cov = wb.active
    cov.title = "Cover"
    title = Font(bold=True, size=16)
    lab = Font(bold=True)
    cov["A1"] = "Fractadyne — manual pre-release review"
    cov["A1"].font = title
    cov["A2"] = ("Walk the Run sheet top to bottom on the exact build you intend to publish. "
                 "Fill Actual result for anything that is not a clean pass.")
    cov["A2"].alignment = Alignment(wrap_text=True, vertical="top")
    cov.merge_cells("A2:D2")
    cov.row_dimensions[2].height = 30

    rows = [
        ("Version under test", ""),
        ("Artifact under test (standard / accelerated)", ""),
        ("Build number", ""),
        ("Commit / tag", ""),
        ("Tester", ""),
        ("Date", ""),
        ("OS / version", ""),
        ("GPU / driver", ""),
        ("Display scaling (DPI)", ""),
        ("", ""),
        ("Steps passed", ""),
        ("Steps failed", ""),
        ("Steps blocked / N-A", ""),
        ("", ""),
        ("Release decision (SHIP / HOLD)", ""),
        ("Decision rationale", ""),
    ]
    # ⚠Record where each label lands. The count formulas below used to be written to hard-coded
    # B13/B14/B15 while the labels sat at 14/15/16 — every blank separator in `rows` advances the
    # row, and two of them come before the counts. The workbook opened perfectly and reported the
    # PASS count on an unlabeled row, the FAIL count beside "Steps passed", and nothing at all
    # beside "Steps blocked / N-A". Derive the rows instead.
    label_row = {}
    r = 4
    for k, v in rows:
        if k:
            cov.cell(row=r, column=1, value=k).font = lab
            cov.cell(row=r, column=2, value=v)
            label_row[k] = r
        r += 1
    cov.column_dimensions["A"].width = 32
    cov.column_dimensions["B"].width = 52

    cov.cell(row=r + 1, column=1,
             value="Automated gates that must ALSO be green for this release "
                   "(these are not manual steps):").font = lab
    for i, g in enumerate([
        "fractadyne --selftest            -> exit 0. At 0.2.40: 168/168 checks, 18/18 goldens.",
        "   (The run prints its own totals. A DIFFERENT total is not automatically a failure,",
        "    but it must be explained - a silently skipped check looks exactly like a pass.)",
        "fractadyne --uitest DIR          -> 29/29 steps, no-crash-files PASS, exit 0",
        "fractadyne --soak 300            -> soak-liveness PASS (frames advance, memory holds)",
        "python validation/corpus/generate_corpus.py --check  -> 38/38 MATCH",
        "fractadyne --livetest tours/grand-tour.toml --size 480x270  -> 24/24, 0 drifted, VERDICT PASS",
        "fractadyne --motiontest          -> VERDICT PASS",
        "fractadyne --motiontest --worker-gpu same -> VERDICT PASS",
        "cargo test --workspace --release -> all green",
        "cargo build --release            -> warning-free",
        "python scripts/checklist_coverage.py -> exit 0 (no row claims coverage it lacks)",
        "python scripts/checklist_coverage.py --release <version> -> exit 0 (every run: row was",
        "   run through scripts/run_ledger.py from this version's committed build; commit",
        "   validation/runs/<version>.tsv with the report)",
    ]):
        cov.cell(row=r + 2 + i, column=1, value=g)

    # How much of this sheet a machine now checks, so the reviewer knows where to spend attention.
    counts = {"auto": 0, "partial": 0, "manual": 0, "none": 0}
    for _area, enf in ENFORCERS:
        counts[enforcer_label(enf)[1]] += 1
    note_r = r + 3 + i
    cov.cell(row=note_r, column=1, value="How much of the Run sheet is machine-checked:").font = lab
    for j, line in enumerate([
        "%d of %d steps are FULLY automated - a machine check fails if the behavior breaks."
        % (counts["auto"], len(STEPS)),
        "   Perform these as a SPOT CHECK: confirm the feature is there and looks right, and move on.",
        "%d are PARTLY automated - the effect is checked; the gesture and the appearance are yours."
        % counts["partial"],
        "%d need a person outright, and %d is a process step." % (counts["manual"], counts["none"]),
        "The 'Automated by' column on each row says which, and names the check.",
        "A row still FAILS on your judgment even when it says AUTO - the machine checks that the",
        "   image is not blank, never that it is beautiful.",
    ]):
        cov.cell(row=note_r + 1 + j, column=1, value=line)

    # ---------------------------------------------------------------- Run
    ws = wb.create_sheet("Run")
    headers = ["Step", "Area", "Action to take", "Expected result", "Automated by",
               "Actual result", "Pass/Fail", "Notes"]
    hdr_fill = PatternFill("solid", fgColor="1F3864")
    hdr_font = Font(bold=True, color="FFFFFF")
    thin = Side(style="thin", color="BFBFBF")
    border = Border(left=thin, right=thin, top=thin, bottom=thin)

    for c, h in enumerate(headers, start=1):
        cell = ws.cell(row=1, column=c, value=h)
        cell.fill = hdr_fill
        cell.font = hdr_font
        cell.alignment = Alignment(horizontal="center", vertical="center")
        cell.border = border

    area_fill = PatternFill("solid", fgColor="D9E2F3")
    auto_fill = PatternFill("solid", fgColor="D6EAD6")     # green: fully machine-checked
    partial_fill = PatternFill("solid", fgColor="FFF2CC")  # amber: effect checked, judgment yours
    manual_fill = PatternFill("solid", fgColor="F2DCDB")   # pink: no machine check is possible
    top_wrap = Alignment(wrap_text=True, vertical="top")

    row = 2
    step = 1
    last_area = None
    for (area, action, expected), (_, enforcer) in zip(STEPS, ENFORCERS):
        if area != last_area:
            ws.cell(row=row, column=1, value=area).font = Font(bold=True)
            ws.cell(row=row, column=1).fill = area_fill
            for c in range(1, len(headers) + 1):
                ws.cell(row=row, column=c).fill = area_fill
                ws.cell(row=row, column=c).border = border
            ws.merge_cells(start_row=row, start_column=1, end_row=row, end_column=len(headers))
            row += 1
            last_area = area
        ws.cell(row=row, column=1, value=step).alignment = Alignment(horizontal="center", vertical="top")
        ws.cell(row=row, column=2, value=area).alignment = top_wrap
        ws.cell(row=row, column=3, value=action).alignment = top_wrap
        ws.cell(row=row, column=4, value=expected).alignment = top_wrap
        label, flag = enforcer_label(enforcer)
        cell = ws.cell(row=row, column=5, value=label)
        cell.alignment = top_wrap
        # Color is the FLAG the reviewer scans for: green = a machine check fails if this breaks,
        # amber = partly, plain = it is entirely on you.
        fill = {"auto": auto_fill, "partial": partial_fill, "manual": manual_fill}.get(flag)
        if fill is not None:
            cell.fill = fill
        ws.cell(row=row, column=6, value="").alignment = top_wrap
        ws.cell(row=row, column=7, value="").alignment = Alignment(horizontal="center", vertical="top")
        ws.cell(row=row, column=8, value="").alignment = top_wrap
        for c in range(1, len(headers) + 1):
            ws.cell(row=row, column=c).border = border
        row += 1
        step += 1

    last_row = row - 1
    widths = {"A": 6, "B": 16, "C": 58, "D": 58, "E": 42, "F": 30, "G": 11, "H": 24}
    for col, w in widths.items():
        ws.column_dimensions[col].width = w
    ws.freeze_panes = "A2"
    ws.auto_filter.ref = "A1:%s%d" % (get_column_letter(len(headers)), last_row)

    # DERIVE the verdict column from the header order. It was hard-coded as F, and adding the
    # "Automated by" column moved Pass/Fail to G - which would have left the dropdown on the
    # wrong column and the Cover sheet counting an empty one, with the workbook still opening
    # perfectly and the sign-off totals silently reading zero.
    verdict_col = get_column_letter(headers.index("Pass/Fail") + 1)

    dv = DataValidation(type="list", formula1='"PASS,FAIL,BLOCKED,N-A"', allow_blank=True, showDropDown=False)
    dv.error = "Choose PASS, FAIL, BLOCKED or N-A."
    ws.add_data_validation(dv)
    dv.add("{c}2:{c}{r}".format(c=verdict_col, r=last_row))

    # Cover formulas that count the run once it is filled in — written BESIDE their own labels
    # (see the note where `label_row` is built).
    cov.cell(row=label_row["Steps passed"], column=2,
             value='=COUNTIF(Run!{c}:{c},"PASS")'.format(c=verdict_col))
    cov.cell(row=label_row["Steps failed"], column=2,
             value='=COUNTIF(Run!{c}:{c},"FAIL")'.format(c=verdict_col))
    cov.cell(row=label_row["Steps blocked / N-A"], column=2,
             value='=COUNTIF(Run!{c}:{c},"BLOCKED")+COUNTIF(Run!{c}:{c},"N-A")'.format(c=verdict_col))

    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    wb.save(out_path)
    return step - 1, last_row


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(ROOT, "validation", "release-checklist.xlsx"))
    a = ap.parse_args()
    try:
        n, rows = build(a.out)
    except ImportError:
        sys.exit("openpyxl is required: python -m pip install openpyxl")
    print("wrote %s — %d steps, %d rows" % (a.out, n, rows))
    counts = {"auto": 0, "partial": 0, "manual": 0, "none": 0}
    for _area, enf in ENFORCERS:
        counts[enforcer_label(enf)[1]] += 1
    print("  %d fully automated, %d partly, %d manual, %d process"
          % (counts["auto"], counts["partial"], counts["manual"], counts["none"]))


if __name__ == "__main__":
    main()
