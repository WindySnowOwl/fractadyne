# Coloring methods: implementation plan

Status: **plan (2026-11-08); phase A done (A1–A10), B1, B1b, B9 and B10 done (the coloring matrix, its live method tour, every lane as NumPy arrays, a custom coloring hook), B2 done (what a frame accumulates is a `StatSet`, apart from the method shown), B3 done (in floatexp a stripe, triangle or trap frame carries the whole G-buffer), B4 to B7 done (one settings model, the method list, the method sheet, the inside and a second LUT), C1 to C11 done (a solid inside in any color; the palette map's curves, wraps and steps; edge shading by the distance; the relief light's slope from the distance and a highlight; the inside's palette fitted to its range; Equalize, histogram coloring mixed into the fitted map, in tours and zoom videos too and on the orbit trap's fit; palettes blended in OKLab; the palette anti-aliased over a footprint from the distance estimate; the fringe method; equipotential lines at an even spacing at every depth; the dual view's Julia pane on the set's palette map); B8 not started; see §10 (2026-11-23). 2026-12-03: F3 is now the orbit-shape method (§6, "F3 in detail"), and 0.4.0-beta.1 targets finishing the scope in §11.** Line references are to `main` at `9ab75357`; check
them before editing, they drift. The research behind it (methods, prototypes, measured results,
prior art) is the coloring-methods doc; its local copy is
`local/research_notes/Fractal coloring methods/` (PDF, HTML, Markdown, prototype scripts).

The order follows one rule: **simple and independent first, then the plumbing everything else
needs, then the methods from the best defined to the least proven.** Each step is one branch and
one reviewable change. A step lists what it depends on, so steps without a dependency on each
other can be done in any order.

---

## 0. How to use this plan

### 0.1 Step template

Every step below has:

- **Goal**: what the user can do afterwards, in one or two sentences.
- **Depends on**: step ids that must be merged first.
- **Size**: S (one session), M (two to four), L (more).
- **Touches**: files and functions, with line numbers at `9ab75357`.
- **Work**: the change, in order.
- **Tests**: what to add and what to run.
- **Done when**: the acceptance checks.
- **Traps**: the known ways this goes wrong.

### 0.2 Branch, commit and merge

- Branch per step: `feat/color-<id>-<slug>`, `fix/color-<id>-<slug>`, `chore/...`.
- Commit messages through the Write tool and `git commit -F`; end with the Co-Authored-By line.
- Before every commit, chained: `python scripts/check_text_hygiene.py --staged &&
  python scripts/check_test_layout.py && <redaction grep> && git commit -F msg.txt`.
- Merge and push only when the user says so. After each merge and push: run
  `scripts/build-accelerated.ps1` on `main` and check `installed.txt`.
- User-visible changes get a CHANGELOG entry under the unreleased version, written with the
  change, not at release time.

### 0.3 Standard commands

Run every exe test with a scratch config and no sound:
`FRACTADYNE_CONFIG_DIR=<scratch> FRACTADYNE_NO_SOUND=1`. Never run against the real config dir,
never kill the user's running app, and put windowed runs on the right monitor.

| What                | Command                                                                                                                                                                      |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Build               | `CARGO_BUILD_JOBS=1 cargo build --release -p fractadyne-app`                                                                                                                 |
| Unit tests          | `CARGO_BUILD_JOBS=1 cargo test --release -p fractadyne-app -p fractadyne-gpu -p fractadyne-core -p fractadyne-color -p fractadyne-state -p fractadyne-farm`                  |
| One selftest group  | `target/release/fractadyne.exe --selftest --selftest-filter <tag> --out <scratch>/report.md`                                                                                 |
| Full selftest       | `target/release/fractadyne.exe --selftest --out <scratch>/report.md` (about 3.5 min on the RTX 3080); if it ran with the default `--out`, `git restore validation/report.md` |
| Bless one golden    | `--selftest --bless --selftest-filter <golden-name>` (only on the RTX 3080, the reference card)                                                                              |
| One render          | `--render --out F.png --fractal "NAME" --center X Y --zoom M --size WxH --iter N --ss 1 --method KEY --palette N --no-watermark`                                             |
| Compare two renders | `--compare A.png B.png --out heat.png` (report only)                                                                                                                         |
| GPU timings         | `--profile --regions F.toml --reps 3` (iterate and color-pass ms from timestamp queries)                                                                                     |
| Bench matrix        | `--bench-matrix --reps 5`; timing comparisons between builds: interleave ABABAB, median of 3                                                                                 |
| UI screens          | `python scripts/on_monitor.py right -- target/release/fractadyne.exe --uitest <dir>`; then LOOK at the screenshots (physical pixels)                                         |
| Text layout         | the uitest text-layout check, also with `--language en-XA`                                                                                                                   |
| Second machine      | `scripts/field-request.ps1 -Action harness -Run "..." -Build v...dev.N` (PLUTO: RTX 3070 + RX 6800 XT)                                                                       |

### 0.4 Standing rules for every coloring change

These come from past bugs; each one has bitten before.

1. **A method or trap is a row of one table** (since A10): `fractadyne_core::coloring`
   (`ColorMethod`, `TrapType`, `MethodSpec`, `TrapSpec`). A row gives the persisted key, the
   shader constant's name and what the method needs (`needs_aux`, `blocks_iter_skip`,
   `bounded_value`, `needs_distance_estimate`, `bla_aggregate`). The GPU number is the row's
   position, `gpu_id()`, for one build only: never store it, never write it as a literal. The
   shader compares `color_method` and `trap_type` only with the generated `METHOD_*` / `TRAP_*`
   constants, which `fractadyne_gpu::renderer_wgsl()` appends to `mandelbrot.wgsl` (the file alone
   does not compile; every module starts from that function). Files, the farm, the CLI and the
   harness outputs (bench matrix, profile JSON, goldens) use keys or the typed value. A new method
   is a new row, a new variant, a label in `ColoringLabel` (`main.rs`) and the shader branch;
   `coloring_ids_tests` (GPU crate) fails on a numeric comparison in the shader. Palette presets are
   still append-only (their indices are saved).
2. **The method sets live in the table.** Since B2 a method row says which orbit statistic it
   reads (`reads`, a `Stat`), and the iteration's rules ask a `StatSet`, the statistics a frame
   accumulates (`ColoringConfig::orbit_stats`; the GPU crate's `iter_stats` adds what the method
   reads, so a frame never shows a statistic it did not accumulate). A rule about the ITERATION
   (series, BLA, the walk, the band's BLA, the corrector, the normalized export, the iteration
   keys, the reference's aggregates, the twin's readback) asks the set; a rule about the PICTURE
   (the color pass, strips, zoom video, the fit range, the menus) asks the method (`reads_aux`).
   A missing trap entry gave flat trap frames on 2026-11-06 (fixed in `028d7204`), and core's unit
   test pins every set as established. Outside the table:
   `WindowTexels::for_colour` (what a window keeps per method, by name) and `COLOR_METHODS` in
   `scripts/release_checklist.py:36` (the English labels, for the manual checklist).
3. **Anything an iteration depends on goes in both keys**: the GPU `IterKey`
   (`gpu/src/lib.rs:422-457`, built at 3872-3893) and the app's `settings_hash`
   (`render.rs:8585-8621`; its coloring part is `iter_coloring_hash`). Since B2 both key the
   statistics set and a statistic's parameters only while it is accumulated, never the method on
   screen. Anything that colors a frame goes in `accum_color_sig` (`main.rs:16163-16219`), or the
   progressive average and the palette browser go stale.
4. **ColorU and ColorUniforms change together.** `ColorU` (`mandelbrot.wgsl:3601-3646`) and
   `ColorUniforms` (`gpu/src/lib.rs:340-387`, two pad words free at 385) are pinned by
   `gpu/tests/unit/uniform_layout_tests.rs` (size 69-90, offsets 112-125, naga 144-151); give
   every new field an offset entry.
5. **i18n**: every label, tooltip and message is a key in `i18n/en/fractadyne.ftl` used through
   `tr!` (a missing key fails the build). `scripts/check_ui_text.py` rejects literal widget text;
   `scripts/check_i18n.py` checks the other 14 languages. New English keys need placeholder
   entries or the language check's allowance. US English.
6. **UI**: explicit ids on every `Window`, `CollapsingHeader` and `ComboBox`; icons only from
   `icons.rs`, generated by `scripts/subset_lucide.py` (edit its `ICONS` table, never `icons.rs`);
   every dialog has a named way out (`dlg-close`); action rows via `theme::action_row`.
7. **Persistence travels to four places**: the session (`fractadyne-state`, additive
   `#[serde(default)]`), the `.fdn` view (writer `export.rs:847-933`, reader 1052-1225, gates
   below), the farm (`fractadyne-farm/src/settings.rs` `RenderSettings`, `deny_unknown_fields`:
   a field missing here makes farm renders silently use the default) and the CLI (`help.rs`
   `CLI_REFERENCE`; a flag missing there is rejected). Tours and scripts are a fifth when the
   setting should be keyframed.
8. **`.fdn` gates**: the writer must stay a subset of the reader. Selftest "every emitted key is
   a known key" (`selftest.rs:9965-9988`), `the_sample_location_covers_every_view_key`
   (`app/tests/unit/tests.rs:315-383`, with `SAMPLE_OPTIONAL_KEYS`), `tests/unit/export/view_text.rs`
   and `shipped_files.rs`. Emit only non-default values so ordinary files stay byte-identical.
9. **Selftest checks are hermetic**: reset and restore every field they touch, like `aux-bla`
   (`selftest.rs:6936-7019`), and add new fields to the reset at `selftest.rs:714-748`. Add every
   new `want` tag to `GROUPS` (`selftest.rs:757-763`).
10. **Never compare renders by file hash.** Compare decoded channels with a tolerance
    (`img_diff`, `--compare`, the corpus script). And LOOK at the image before calling a step
    done: a number that looks good on a broken picture is a bug report.
11. **A change that turns on a new GPU regime runs untested code.** The first run of a new
    per-iteration statistic, a deeper loop or a new BLA lane is a device-loss risk: say so first,
    run it capped, and run it on PLUTO before the user's machine.
12. **Test layout**: unit tests under `crates/<crate>/tests/unit/...` via `#[cfg(test)] #[path]`;
    harness code in `src/harness/`; `scripts/check_test_layout.py` before every commit. A new call
    from `main.rs`, `cli.rs` or `render.rs` into a harness raises `HARNESS_HOOKS`
    (`check_test_layout.py:47-58`) on purpose. New harness flags go in `help.rs` and `TASK_FLAGS`
    (`main.rs:802-811`).
13. **DE units**: the stored DE is per iteration sample, not per pixel: `de_log2` subtracts the
    texel step (`mandelbrot.wgsl:646-657`, step per texel at `gpu/src/lib.rs:3929-3937`) and the
    texture is screen × supersampling. Anything with a width in pixels must correct by log2 of the
    supersampling factor, and also for reduced-resolution motion frames.
14. **Depth bands**: direct below 1e4× (1e2× for Julia), df32 from 1e4× to 1e28×
    (`PERT_FE_THRESHOLD`, `tunables.rs:2308`), floatexp above. The live view renders the df32 band
    as floatexp with BLA (`BAND_FLOATEXP_DEFAULT`, `tunables.rs:1584-1591`), except for aux
    methods (`render.rs:6752-6762`); exports keep df32. Aux methods get BLA only past 1e28×. Test
    every method in every band it can reach.

### 0.5 Definition of done (every step)

- Unit tests green; the step's selftest group green; the full selftest green before merge for any
  GPU change.
- Once B1 exists: `--coloring-matrix --quick` shows no new red cell, and the step's contact sheet
  has been looked at.
- UI steps: uitest screens added and looked at, also in `en-XA`.
- CHANGELOG entry for user-visible changes; the TODO.md item checked or updated; this plan's step
  marked done with its commit.

---

## 1. Where coloring lives today

### 1.1 Data per pixel

Two `Rgba32Float` targets per iteration sample (`mandelbrot.wgsl:1328-1335`):

| Target | Lanes                                            | Written when                                                                                                                                                                                                            |
| ------ | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `main` | smooth count `smit`, normal x, normal y, log2 DE | always; interior `(-1, 0, 0, 1e30)`, Newton `(iter, 0, 0, 1e30)`, glitch −2; normal and DE only for formulas 0–3, Phoenix and Multibrot 6–8 (`wgsl:1653-1658`), 1e30 otherwise                                          |
| `aux`  | stripe, TIA, trap minimum, final angle           | only under an aux method (`aux_on` bit 0); `aux_step` fills only the selected statistic (`wgsl:1374-1414`), `aux_pack` writes the angle for every aux method (`wgsl:1417-1435`); otherwise `AUX_NONE` = (0, 0, 1e30, 0) |

The color pass (`fs_color`, `wgsl:3835-4001`) reads both targets at every tap. `coord_under`
(`wgsl:3731-3761`) picks the value by `cu.color_method`: 1 `a.r`, 2 `a.g`, 3 `−log2(a.b)`
(colors the interior too), 4 `m.a`, 5 `a.a`, else `m.r`; then the optional log map, then
`× cycle + offset`. Then palette lookup (`palette()`, 3693-3708, with the prefix-sum box filter
3767-3793 behind `FRACTADYNE_PALETTE_AA`), relief lighting (3937-3980), glow (3984-3991) and
vignette (3994-3999).

### 1.2 The method enum and what it switches

`ColorMethod` (`main.rs:3036-3131`): Smooth 0, Stripe 1, TriangleIneq 2, OrbitTrap 3, Distance 4,
Decomposition 5. One value drives both sides:

- **Iteration side**: `IterUniforms.color_method` (`gpu/src/lib.rs:69`), read by the shader only at
  `wgsl:1012` (trap histogram), 1358 (stripe tail) and 1381 (`aux_step`); `aux_on_word`
  (`gpu/src/lib.rs:3440-3446`: bit 0 aux, bit 1 tail, bits 2.. tail length).
- **What an aux method turns off**: series approximation (`blocks_iter_skip`, `main.rs:3122-3130`),
  the chunked walk (`frame_plan.rs:396-399`), band BLA (`render.rs:6752-6762`), the glitch
  corrector and the normalized export (`render.rs:4858, 4967`), zoom video
  (`ui/zoom_video.rs:263-264`, `assemble.rs:735-739`), multi-GPU export splitting
  (`gpu/src/export.rs:1524`), and the renormalized step (`wgsl:1077-1080`). BLA is kept only for
  stripe, TIA and trap (`aux_bla_ok`, `render.rs:3693-3695`), whose aggregates sit in the BLA
  node's fourth vec4 `[span, trap, ΣTIA, Σstripe]` (`wgsl:1851-1870`; `reference.rs:2177-2273`).
- **Color side**: `ColorUniforms.color_method` (`gpu/src/lib.rs:355`), `coord_under`, and the
  palette rate `color_cycle` (`main.rs:11438-11444`).

### 1.3 Where coloring settings travel

| Place                                                     | Carries today                                                                                                                            | Gap                                                                                      |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Session (`fractadyne-state/src/lib.rs:291-361`)           | everything                                                                                                                               | none                                                                                     |
| `.fdn` view, bookmarks, Share location, PNG/EXR text      | palette, cycle, iter_div, offset, aa, custom gradient; since A1 also method, stripe, trap, effects, duotone/binary, normalize, log scale | none since A1 (interior color when C1 adds it)                                           |
| Farm `RenderSettings`                                     | method, stripe, trap, light, glow, log, cycle, offset, iter_div, palette, custom                                                         | `palette_id`, normalize live/fit                                                         |
| CLI (`main.rs:8452-8520`)                                 | method, stripe, trap, binary, light, light angle, de, iter_div                                                                           | cycle, offset, light height, glow strength and width, normalize live/fit, interior color |
| Tours (`scripting.rs:576-688`)                            | palette only                                                                                                                             | method, cycle, offset, effects                                                           |
| GPU export (`gpu/src/export.rs:278-290, 1710, 1789-1796`) | all                                                                                                                                      | aux methods export on one device, without glitch correction                              |
| Zoom video                                                | Smooth and Distance only                                                                                                                 | every aux method refused                                                                 |
| Multi-GPU live twin (`motion_worker.rs:312`)              | with aux when needed                                                                                                                     | none                                                                                     |

### 1.4 Tests that exist

- Selftest `appearance` (`selftest.rs:10069-10235`): all six methods at the seahorse, 2e3×, direct;
  coherent and mutually different; toggles for cycle, offset, divide, binary, duotone, relief, glow.
- Selftest `aux-bla` (`selftest.rs:6928-7020`): BLA on vs off at 1e30× for traps, TIA, stripe.
- Selftest `bla` (6636-6925): per-family BLA A/B, Smooth only. `cycle-check`, `colour-box`,
  `palette-fade`.
- Goldens (31): one stripe (`seahorse-stripe-1e6`) and one relief golden; the rest Smooth.
- Bench matrix: color segments smooth, stripe, trap, decomposition at 1e20× (df32, no BLA).
- Unit: the needs_aux sync, uniform layout, trap and norm histograms, the core aux-BLA oracle
  (`core/tests/unit/reference/aux_bla_oracle.rs`).

**Gaps that matter for this plan**: no live-path coloring harness (`--livetest` pins Smooth,
`livetest.rs:362`; windowed harnesses ignore `--method`, `main.rs:8155-8157`); no aux A/B for the
fold or Multibrot BLA trees; no TIA or Distance bench segment; no stored non-Mandelbrot or Julia
view files (deep points for other families exist only as `FOLD_DEEP` and `MULTIBROT_DEEP`
constants, `selftest.rs:517-577`); `GROUPS` is not checked against the `want` tags.

---

## 2. Overview

| Phase                           | Steps  | Needs          | Gives                                                                                                                                                       |
| ------------------------------- | ------ | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Independent fixes            | A1–A10 | nothing        | correct baseline, persistence, reproducible CLI                                                                                                             |
| B. Plumbing                     | B1–B10 | A1, A6         | test matrix, accumulate mask, full G-buffer, settings model, method picker and preview sheet, second LUT and interior modes, stored angle, prototyping aids |
| C. Color-pass methods           | C1–C11 | B4 (B5 for C4) | interior color, transfers, DE shading, lighting, histogram, OKLab, palette AA, fringe, grid, linked Julia palettes                                          |
| D. Escape-data methods          | D1–D3  | B8             | angle colorings, exact count past 8.4M, interior period                                                                                                     |
| E. Statistic combinations       | E1–E5  | B3, B5         | warped bands, statistic near filaments, two-layer blend, bump, specular by statistic                                                                        |
| F. New per-iteration statistics | F1–F6  | B2, F2         | exponential smoothing, second aux target, orbit shape, parametric traps, atom domains, pixel-width traps                                                    |
| G. Research methods             | G1–G8  | as listed      | interior DE, interior coordinates, second derivative, fold DE, two-plane, multi-degree, texture effects, user scripts (G8, done as B10)                     |

Critical path: **A6 → B1 → B2 → B3 → B7**, with **A1 → B4 → B6 → B7** beside it. Everything in
C needs B4 (C4 also B5); E needs B3 and B5; F needs B2. Phase A steps are independent of each
other.

---

## 3. Phase A: independent fixes

### A1. Coloring travels with the view

- **Goal**: a `.fdn` file, a bookmark, a Share link and a PNG's embedded view reopen in the method
  and effects they were saved with.
- **Depends on**: none. **Size**: M.
- **Touches**: `export.rs` `view_metadata` (847-933), `load_view_metadata` (1052-1225),
  `KNOWN_VIEW_KEYS` (300-324), `TYPED_VIEW_KEYS` (357-382); `tests/unit/tests.rs` `SAMPLE_LOCATION`
  and `SAMPLE_OPTIONAL_KEYS` (315-383); `tests/unit/export/view_text.rs`.
- **Work**:
  1. Keys, all optional and written only when they differ from the default: `method`,
     `stripe_freq`, `stripe_tail`, `stripe_tail_len`, `trap`, `light`, `light_angle`,
     `light_height`, `glow`, `glow_strength`, `glow_width`, `duotone`/`binary` with their two
     colors, `normalize_live`, `normalize_fit`, `log_scale`.
  2. Reader: follow the `iter_div` precedent (1186-1204): a file that states `cycle=` but omits a
     coloring key was written with the default, so reset that setting; a file stating neither
     leaves the session alone. Parse method and trap with a round-trip check and report an
     unknown value as a warning, never a silent Smooth (`from_key` falls back silently,
     `main.rs:3082-3087`).
  3. No format bump: unknown keys are already reported, not fatal (rule at `export.rs:195-209`).
- **Tests**: round-trip unit test for every key and its default; a view with every key set reloads
  to the same `ColoringConfig`; the existing gates stay green; selftest render of a saved trap view
  equals the live settings.
- **Done when**: a stripe view saved, closed and reopened renders identically (channels), and an
  older file without the keys opens unchanged.
- **Traps**: the checksum covers every field (506-527); keep notes Latin-1; `MAX_EMBEDDED_SEGMENTS`
  for custom gradients is unchanged.
- **Done 2026-11-08** (branch `feat/color-a1-view-coloring`): a new module `view_coloring.rs` holds
  the keys, the writer (`ViewColoring::lines`) and the reader (`ViewColoring::apply`) apart from the
  app, so they are unit-tested on their own; `export.rs` maps the app's fields to and from it
  (`view_coloring`, `set_view_coloring`). Keys as listed, except that Duotone and Binary are one
  key, `palette_mode=duotone|binary`, with `palette_lo` and `palette_hi`, since the two are one
  choice beside the file's other `palette` keys. One rule beyond the list: **a key is written only
  when the picture depends on it**, and only then reset when absent (the stripe density only under
  Stripe, the light's angle only with the light on, the two colors only under Duotone or Binary,
  "Normalize deep colors" only under Smooth, "Always fit range" and the log scale under Smooth and
  the orbit trap), so opening a view does not undo what was tuned for another method. Also: a view
  that states its coloring with no gradient and no two-color palette turns the custom gradient off
  (it was saved on its preset; before, a custom gradient stayed on over it), and Life and L-system
  views neither write nor read these keys. An unknown method, trap or palette mode is a positional
  problem naming the choices, and keeps the session's setting. Tests: 9 unit tests
  (`tests/unit/view_coloring/round_trip.rs`); selftest group `view-coloring` (5 colorings through the
  app's writer and reader onto a different session, a default view carries no key, an older view
  opens in the defaults, a bare location keeps the session's; a trap + relief + glow + Duotone view
  renders meanΔ 0.000 after a reload, 73.8 from the default coloring). Both checks go red with the
  writer's lines removed. ⚠An older view (no keys, with `cycle=`) now opens in Smooth with the
  effects off rather than in the session's method, as `iter_div` already resets.

### A2. Small corrections

- **Goal**: help text and comments say what the code does.
- **Depends on**: none. **Size**: S.
- **Work**:
  - `--binary` help says "Binary-decomposition coloring" (`help.rs:343`) but selects the Binary
    palette (`main.rs:8452-8456`): reword.
  - The stale doc comment of `aux_agg_from_orbit` (`render.rs:490-494`) says stripe "isn't folded
    yet" and "BLA is Mandelbrot-only": correct both.
  - The stale comment at `wgsl:949-950` about the BLA node layout.
  - `GROUPS` (`selftest.rs:757-763`): add the eight missing tags (`colour-box`, `cycle-check`,
    `export-contain`, `honest-step`, `palette-fade`, `retreat`, `view-thumb`,
    `width-independence`) and a unit test that every `want("...")` tag in `selftest.rs` appears in
    `GROUPS` (parse the source, like the layout check).
  - `design/multilingual.md` §9 still says eight languages; there are 15.
- **Done when**: the new GROUPS test fails if a tag is removed from the list.
- **Done 2026-11-08** (branch `fix/color-a2-small-corrections`, stacked on A6): all five. `GROUPS`
  moved to module level beside `OPT_IN_GROUPS`; `every_want_group_is_listed` (in
  `opt_in_tests.rs`) reads the source's `want("…")` calls both ways, like the opt-in check.

### A3. Hide what a formula cannot do

- **Goal**: Distance, relief lighting and glow are not offered where they cannot work.
- **Depends on**: none. **Size**: S.
- **Touches**: `ui/panels.rs` method combo (167-177) and Effects (410, 477-513); `ui/menus.rs`
  586-596; `FormulaCaps` (`core/src/lib.rs:192-240`).
- **Work**: a helper `formula_has_derivative(fractal)` from `FormulaCaps` (true for formulas 0–3,
  Phoenix, Multibrot 6–8; false for the folds, Newton and custom). Gray out Distance in the combo
  and menu with a tooltip saying why; gray the relief and glow rows the same way. If the session
  already holds Distance for such a formula, keep it but show the reason under the combo.
- **Tests**: uitest screen with Burning Ship selected (looked at); unit test of the helper against
  the shader's list (`wgsl:1655`).
- **Traps**: Newton stores 1e30 in the DE lane (`wgsl:1641-1647`); custom modules hard-code
  `de = 1.0e30` (`gpu/src/custom.rs:999`).
- **Done 2026-11-08** (branch `feat/color-a3-derivative-gate`): the helper is a capability,
  `FormulaCaps::distance_estimate` (Mandelbrot, Multibrot 3–8, Phoenix), so every caller asks it
  as for the other capabilities; `ColorMethod::needs_distance_estimate` names the methods that read
  it (Distance). Measured first, at Burning Ship ×30: Distance renders 3 colors (all black), relief
  and glow change no pixel (meanΔ 0.0); Phoenix with Distance renders 10,536 colors. Panel and Color
  menu gray out Distance, Effects grays out relief and glow, each with the reason as its disabled
  tooltip; a setting already on stays on, with a note under the Method box or at the top of Effects.
  `--method distance`, `--light`, `--de` warn on such a family. The relief and glow tooltips now
  name Phoenix too. Tests: `fractadyne-gpu` `de_gate_tests` reads the shader's three distance
  writes and `fam_holo`, and checks the capability for every id (red with Phoenix dropped); the
  core caps test; uitest screen `no-derivative` (Burning Ship, Distance, relief and glow on,
  Effects held open by `Dialogs::uitest_effects_open`), whose check holds the canvas to one color
  as the note says, looked at in English and en-XA.

### A4. The stripe-tail iterate key

- **Goal**: toggling "Tail only (deep zoom)" or changing its length always re-iterates.
- **Depends on**: none. **Size**: S.
- **Work**: first reproduce: a settled, untiled stripe view, toggle the tail, check whether the
  frame changes (`IterKey` has no `stripe_tail`/`stripe_tail_len`, `gpu/src/lib.rs:430-457`; the
  app's `settings_hash` has them, `render.rs:8610-8611`). If it does not, add both to `IterKey`.
- **Tests**: unit test that two `IterKey`s differing only in the tail are unequal; a selftest that
  toggles the tail on a fixed view and requires a channel difference.
- **Done 2026-11-08** (branch `fix/color-a4-stripe-tail-key`, stacked on A2). **Reproduced
  first**: a uitest, not a selftest, because the bug lives in the live paint callback the
  selftest cannot reach. Four screens (`stripe-tail-off`, `-toggle`, `-away`, `-on`): settle a
  stripe view with the tail off, flip it as the checkbox does, pan away and back for an honest
  re-render. Before the fix the toggled frame matched the tail-off frame pixel for pixel (fingerprint
  distance to the honest render 72.7, two runs); after, 0.0. ⚠It was stale WITH a settle grid in
  force too: the app's `settings_hash` re-arming the grid did not cover it, so the tail could not
  be left to the app's key. Fix: `stripe_tail` and `stripe_tail_len` in `IterKey`, whose
  construction moved to `MandelbrotParams::iter_key` so `gpu/tests/unit/iter_key_tests.rs` can
  check the tail changes it. ⚠A `view_gen` bump does not force a GPU re-iterate (the minimap check
  uses one): only a key change, a resize, an adopted frame or a new orbit does.

### A5. The two open coloring bugs

Both are in TODO.md (top of "Open bugs", branch `chore/todo-coloring-bugs`). Neither is
reproduced. Reproduce before fixing; never close on the mechanism argument alone.

**A5a. Short-escaper series drops statistics.**

- **Depends on**: none. **Size**: M.
- **Work**: `sa_short_escaper` (`render.rs:1562-1567`) and `live_series` (3721-3727) apply the
  series for a BLA view whose reference escapes early, without checking the method; the shader
  seeds δz at `sa_skip` with no aggregate (`wgsl:1720-1735`). Repro: a stripe and a point-trap
  view past 1e28× in the deep exterior, export with the series as is and with it forced off,
  compare aux channels. Fix by seeding the aggregate from the reference's first `sa_skip` iterates
  (the same approximation the BLA fold makes), computed once per reference on the CPU and passed as
  a uniform; gating the rule off for aux methods would bring back the slow minibrot pixels it was
  added for (its doc comment).
- **Tests**: extend `aux-bla` with a short-escaper view: SA forced on vs off within the `aux-bla`
  tolerance.
- **Traps**: the aggregate depends on the trap type and stripe frequency like the BLA lanes do.
- **Done 2026-11-08** (branch `fix/color-a5a-series-aux`). **Reproduced first** by the new selftest
  `aux-series` (the method set before the request is built, as an export does): the seahorse at
  1e30× needs a 20,000 budget to be a short escaper (its reference escapes at 3,090; at 5,000 it is
  not, and `sa_skip` is 0); then `sa_skip` 3,088, and stripe / TIA / point and cross traps differed
  from the view iterated in full (no series, no BLA) by maxΔ 0.22 / 0.72 / 0.25 / 0.27 on 75% of the
  channels. **Fix, simpler than planned**: no CPU uniform. The shader folds [0, sa_skip) out of the
  BLA tree at the mode-2 seed (binary decomposition into aligned nodes, highest level first) with
  `aux_fold_run`, now shared with the BLA skip; the aggregates follow the trap type and stripe
  frequency because the BLA lanes already do. Result against every iteration: 0.0010 / 0.0004 /
  0.0000 / 0.0000. **The stripe tail stays approximate** (0.029; 0.70 with the prefix dropped): its
  window weighs the last iterations before the seed, where each pixel has drifted from the
  reference (folding the prefix term by term made it 0.17, so the mean fold stays). BLA alone is
  0.23 off in tail mode, a separate TODO item. Mode 1 and the chunk pass have no aux + series case
  (a statistics method gets the series only through the BLA rule, which is mode 2 only).

**A5b. Stripe and TIA band-edge seams on Multibrot 3–7.**

- **Depends on**: none. **Size**: S.
- **Work**: `aux_pack` blends with `fract(smit)` (`wgsl:1660, 2132, 2361`), which is the position
  inside the band only for powers 2 and 8. Repro: Stripe and TIA on Multibrot 3 with "Always fit
  range", LOOK for seams along band edges. Fix: pass the in-band position
  `clamp(1 − log_p(log2|z_N| / log2 R), 0, 1)` (R = the family's bailout: 256, or 128 for
  Multibrot 8), checking its direction against `mix(prev, avg, ·)`.
- **Tests**: a CPU unit test of the weight at both band edges for p = 2…8; a selftest measuring the
  largest jump across a band edge on a Multibrot 3 stripe render before and after.
- **Traps**: the degree-2 picture changes slightly at some edges, so `seahorse-stripe-1e6` needs a
  re-bless on the RTX 3080; say so in the commit.
- **Done 2026-11-08** (branch `fix/color-a5b-stripe-seams`). **Reproduced first**: at the overview
  (700 px, iter 500) stripe and TIA on Multibrot 3 drew a ring along every band, Multibrot 4,
  Multibrot 8 and Burning Ship 3 likewise, Mandelbrot none. Multibrot 8 is affected as well (R = 128,
  so log_8 7 is not whole; the plan's "only 2 and 8" was wrong). Fix: `band_pos(mag2, power_f, bail2)`
  = clamp(1 − log(log mag2 / log bail2) / log p, 0, 1) at the three escape sites and in the custom
  module (`custom.rs`). Direction as `mix(prev, avg, ·)`: 1 at |z_N| = R (all N terms), 0 at R^p.
  **The degree-2 trap did not happen**: Mandelbrot stripe and TIA are unchanged (mean 0.000, max 1
  level of 255), and the goldens stayed within tolerance (no re-bless). Tests: `fractadyne-gpu`
  `band_pos_tests` (the shader's expression word for word, weight 1 and 0 at both edges for p = 2–7
  at R = 256 and p = 8 at 128, monotone, clamped past R^p, `fract(smit)` agrees only at p = 2, and no
  `fract(smit)` blend left); selftest `band-seams`, which reads the statistic back exactly (a gray
  ramp palette at cycle 1) beside the smooth count and scores pixel pairs across the lines where the
  old weight jumped against Mandelbrot as the control: Multibrot 3 and 8 at 0.84–1.19× the control
  with the fix, 3.5–15× (0.57–0.74) with `fract(smit)`.

### A6. CLI flags for existing settings

- **Goal**: every coloring setting can be set from the command line, so tests are reproducible.
- **Depends on**: none. **Size**: S.
- **Work**: add `--cycle`, `--offset`, `--light-height`, `--glow-strength`, `--glow-width`,
  `--normalize-live on|off`, `--normalize-fit on|off`, and later `--interior-color` (C1), to
  `help.rs` and `apply_cli_render` (`main.rs:8452-8520`). Note that `apply_cli_render` runs only
  with `--render` (`main.rs:8155-8157`); also give `--profile` regions these keys
  (`profile.rs:102-166`, which today turns an unknown method into Smooth silently: make that an
  error).
- **Tests**: unit tests of the parsing; the flag list test.
- **Done 2026-11-08** (branch `feat/color-a6-cli-flags`): `--cycle`, `--offset`, `--light-height`,
  `--glow-strength`, `--glow-width`, each limited to its slider's range from one table
  (`slider_range` in `main.rs`, which the panel's sliders now read too; out of range is fatal,
  and a relief or glow setting without `--light`/`--de` warns, as does `--light-angle`). A unit
  test pins each flag's help entry to its range. `--profile` regions: `deny_unknown_fields`,
  unknown method, trap or fractal is an error, new keys `trap` and `stripe_freq` (set for every
  region, so none carries into the next). **Left out, on purpose**: `--normalize-live` and
  `--normalize-fit`. Both act only on the live view (`live_norm_window` reads the live range
  readings; a headless render has none, `render.rs` at the export request's `cycle`), so on
  `--render` they would change no pixel; `--assemble` already normalizes with `--normalize`.
  They belong with B1's live path (`--livetest` method tours), where a live run reads them. The
  cycle, offset and effect sliders are not region keys: they do not change what a region costs.

### A7. Field agent can run coloring tests

- **Goal**: PLUTO can render any method, fractal and depth.
- **Depends on**: none. **Size**: S.
- **Work**: extend `$Allowed` in `field-agent.ps1:275-327` with `--method`, `--fractal`,
  `--profile`, `--stripe-freq`, `--trap` and the A6 flags; bump the agent version; deploy per
  `scripts/field-request.ps1`.
- **Done 2026-11-11** (agent v40, branch `feat/color-a7-field-agent`): for the modes that render,
  `--method`, `--trap`, `--stripe-freq`, `--stripe-tail`, `--palette`, `--binary`, `--cycle`,
  `--offset`, `--iter-div`, `--normalize`, `--log-palette`, `--light`, `--light-angle`,
  `--light-height`, `--de`, `--glow-strength`, `--glow-width`, `--fractal`, `--julia`,
  `--julia-c`; and `--profile` as a mode with `--reps` and `--regions` (a package TOML or
  `field\locations\NAME.toml` in the share; its `profile-*.json` comes back with the logs). A
  request's flags arrive split on whitespace, so a family name with a space is written with `_`
  (`Burning_Ship`, `Multibrot_3`); the agent turns it back and quotes it. The agent checks only a
  value's shape; the app refuses an unknown method, trap, palette or family. Windowed harnesses
  still read the session's coloring, not these flags. Checked on PLUTO's RX 6800 XT with
  `v0.3.0-beta.26.dev.19`: a Burning Ship stripe `--render` (the same picture as the RTX 3080's)
  and `--profile` over a regions file in the share (Burning Ship stripe, Multibrot 3 cross trap).

### A8. Palette browser: a named way out

- **Goal**: the browser follows the dialog rule and becomes the template for the method sheet.
- **Depends on**: none. **Size**: S.
- **Work**: a Close button (`dlg-close`) in an action row (`ui/palette_browser.rs:273-334`);
  optionally a keyboard shortcut for both browsers.
- **Done 2026-11-08** (branch `feat/color-a8-browser-close`, stacked on A4): the Close row under
  the details (`theme::action_row` + `cancel_button`, the dialogs' pattern), with the grid's
  reserve below it raised from 120 to 156 px. uitest palette-browser screens 3/3 in English; in
  en-XA the same two shortened filter headings (Temperature, Brightness) as on `main`, so not
  this change. No keyboard shortcut: no dialog closes on a key (Esc stops the auto-zoom, a tour
  or full screen, `main.rs`), so one here would be the only one; decide for all dialogs at once.

### A9. DE in pixels

- **Goal**: Distance colors and glow bands look the same at every supersampling factor.
- **Depends on**: none. **Size**: S. **User decision**: this changes the default look at the
  default 2× supersampling (Distance colors shift by one octave, glow bands rescale), so ask first.
- **Work**: pass `log2(ss)` (and the motion-frame resolution factor) in `ColorU` and subtract it
  where the color pass reads `m.a` (`coord_under`, glow at `wgsl:3983-3990`).
- **Tests**: render the same view at ss 1, 2 and 3; the Distance coloring agrees within the
  tolerance.
- **Done 2026-11-08** (branch `fix/de-in-pixels`): `ColorU.display_w` (the panel width, from the
  new `MandelbrotParams.display_res`; 0 = the texture's base) and a `de_px_shift` the color pass
  computes from the texture's real width, so it also covers reduced motion frames, held frames and
  a reprojection's zoom. Selftest group `de-pixels`: ss 1 vs ss 3 median pixel difference 0.0001
  (Distance) and 0.0000 (glow) fixed, 0.20 and 0.12 with the shift disabled.

### A10. One method table: string identity, generated GPU numbers

- **Goal**: a method is identified by its key string everywhere outside the GPU; the GPU number is
  generated from one Rust table, so method ids no longer need to be append-only.
- **Depends on**: none (easier before B2, which adds the accumulate bits). **Size**: M.
- **Work**:
  1. One table in Rust: key, label key, GPU id, predicates (needs aux, bounded, blocks skips),
     capability row (B4 later extends it). `ColorMethod`'s helpers read the table.
  2. Inject the ids into the shader as constants (`const METHOD_STRIPE: u32 = …;`), the way the
     shader already takes generated text at `@@` markers, and replace the numeric literals in
     `coord_under`, `aux_step`, the trap histogram and the stripe-tail gate.
  3. Replace the Rust literals: `method_needs_aux` (`gpu/src/lib.rs:3453`),
     `WindowTexels::for_colour` (`gpu/src/assemble.rs:77`), `render.rs:3645-3648, 3693-3695,
     9947-9950`. The GPU crate cannot see `ColorMethod` (it lives in the app), so the table belongs
     in a crate both use (`fractadyne-core` or `fractadyne-color`).
  4. Harness outputs and baselines store the key, not the number: `bench_matrix.rs:208` and its
     baseline JSON (migrate on read), `profile.rs:38, 314`, the golden spec
     (`selftest.rs:11316`), `BenchSnapshot` (`scripting.rs:4890`, `from_u32` at 5051).
  5. The same for `TrapType` (numbers also in `core/src/reference.rs:1946-1950`).
- **Tests**: a unit test that every table row's shader constant matches the injected text; that no
  numeric method literal remains in the shader (grep the source); the needs_aux sync test reads the
  table; old bench baselines still load.
- **Done 2026-11-11** (branch `feat/color-a10-method-table`, stacked on A7):
  `fractadyne_core::coloring` holds both tables and `wgsl_ids()`; the app re-exports `ColorMethod`
  and `TrapType` and keeps only the words (`ColoringLabel`); `fractadyne_gpu::renderer_wgsl()`
  (the file plus the ids, appended so compiler line numbers stay the file's) replaces every
  `include_str!` of the shader (the live and export modules, the split iterate modules, strip
  modules, custom formulas, the GL link probe, the compile bench). The shader's 16 numeric
  comparisons now name `METHOD_*` / `TRAP_*`; `method_needs_aux` and `for_colour` ask the table;
  `render.rs`'s BLA checks name the method (`bla_aggregate`) and keep the trap shape typed (the
  cache's `bla_trap_type` is `Option<TrapType>`, `None` = no tree yet); core's `AuxAggParams` takes a
  `TrapType`. The bench matrix, profile regions, the benchmark snapshot and the golden specs hold
  `ColorMethod`; the profile JSON writes `"method": "stripe"` (it wrote the number; nothing read
  it). Bench baselines never stored a method (segments are named), so nothing to migrate. Tests:
  core `coloring` (keys pinned, every set pinned, the generated text), GPU `coloring_ids_tests`
  (no numeric comparison in the shader, sabotage red; the ids appended once; `method_needs_aux` =
  the table), and every naga test now validates the built source.

---

## 4. Phase B: plumbing

### B1. The coloring test matrix

- **Goal**: one command renders every method across fractal families and depth bands, writes
  contact sheets to look at and metrics to compare, and flags regressions.
- **Depends on**: A6 (flags for reproducible settings). **Size**: L.
- **Touches**: new `crates/fractadyne-app/src/harness/coloring_matrix.rs`; `harness.rs` module
  list; `help.rs` (`--coloring-matrix`, `--quick`, `--only`, `--bless`); `TASK_FLAGS`; new
  `validation/coloring/views.toml`; baseline `benchmarks/coloring-matrix-baseline-<card>.json`.
- **View set** (`validation/coloring/views.toml`), each with family, center, zoom, iterations and
  the bands it covers:

  | Family                                                         | Views                                                                                                                                                                                                                  |
  | -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
  | Mandelbrot                                                     | overview; seahorse 2e3× (direct); seahorse 1e6× and 1e20× (df32); seahorse 1e30× (floatexp); minibrot interior `minibrot-auto-iter-9.3e78`; Misiurewicz `misiurewicz-4-1` 7.4e143×; extreme opt-in `spiral-9.98e60205` |
  | Multibrot 3–8                                                  | overview and the `MULTIBROT_DEEP` points (`selftest.rs:540-577`) at 1e6× and 1e30×                                                                                                                                     |
  | Folds (Burning Ship, Tricorn, Celtic, Buffalo, and powers 3–5) | overview and `FOLD_DEEP` (`selftest.rs:517-538`) at 1e6× and 1e28× (accurate to about 1e30×)                                                                                                                           |
  | Phoenix                                                        | overview and 1e3×                                                                                                                                                                                                      |
  | Newton                                                         | overview                                                                                                                                                                                                               |
  | Julia                                                          | Mandelbrot Julia at c = −0.75 + 0.1i and the triple point; overview and 1e10×                                                                                                                                          |
  | Custom                                                         | `z^2.5 + c` overview and 1e20×                                                                                                                                                                                         |

  Copy the constants into the TOML so they are no longer selftest-only.
- **Cells**: every view × every method (and each method's parameter variants, e.g. the three trap
  shapes) that the method claims to support; unsupported cells are recorded as "n/a", not skipped
  silently.
- **Per cell, measured**:
  - picture: standard deviation and bucket count (`frame::coherent`), count of NaN, sentinel and
    pure-black pixels, mean difference from the Smooth cell (a method that equals Smooth is a bug);
  - correctness A/Bs: BLA on vs off and SA on vs off where the method claims to be skip-safe
    (tolerance as `aux-bla`: max channel Δ < 0.1 and < 1% of channels above 0.02); render twice
    and require identical channels (determinism); ss 1 vs 2 for pixel-width features;
  - timing: GPU iterate ms and color-pass ms from timestamp queries (as `--profile`,
    `profile.rs:270-330`), and the ratio to the Smooth cell of the same view.
- **Outputs**: one contact sheet per view (methods as cells, labeled) and one per method (views as
  cells), PNG, for looking at; `coloring-matrix-<stamp>.json` with every metric; a Markdown summary
  of red cells.
- **Gates**: picture checks and A/Bs are pass or fail on every card; timing is compared to the
  baseline of the same card only, warning above +35% and 1 ms (the bench-matrix rule), never
  failing a run on timing alone. `--quick`: the overview, one df32 and one floatexp view of
  Mandelbrot, Multibrot 3 and Burning Ship; a selftest group `coloring-matrix-quick` runs it.
- **Live path**: add a `method` key to the livetest/tour `[render]` table (`scripting.rs:158-163`)
  so `--livetest` can run a method tour; a short `tours/coloring-methods.toml` dives through the
  depth bands once per method.
- **Done when**: the full matrix runs on the RTX 3080 and on PLUTO, the current six methods give
  no red cell except known ones (recorded with a reason), and the contact sheets have been looked
  at.
- **Traps**: render with a scratch config; the `make()` span caveat (`selftest.rs:895-900`); keep
  timing runs one at a time.
- **Done 2026-11-11** (branch `feat/color-b1-coloring-matrix`): `harness/coloring_matrix.rs`,
  `validation/coloring/views.toml` (83 views, the spiral opt-in: the table above, the self-test's `FOLD_DEEP` and
  `MULTIBROT_DEEP` copied in; Phoenix, the two Julia sets and `z^2.5 + c` at points found by
  bisection and inverse iteration), the self-test group `coloring-matrix-quick` (9 views, 81 cells,
  about 30 s), field agent v41 (`--coloring-matrix`, `--quick`, `--only`, `--views`; the agent names
  the folder and delivers it), and every package ships the view set and its `.fdn` views. Cells are
  `ColorMethod::ALL` with each trap shape and the stripe tail (9 a view), offered by
  `ColorMethod::offered_for` (the rule the method box and the Color menu now share). How it judges,
  where it differs from the text above:
  - **Accelerators against the plain render** (no BLA, no series), not one toggled at a time: with
    the series on in both, stripe with BLA on and off differed on 96% of the pixels at corpus 07 at
    1e30x, and toggling cannot say which one is wrong. The check is named for what the request used
    (`bla`, `series`, `bla+series`); a failing `bla+series` also measures BLA alone. (Not the series
    alone: the app never runs it without BLA, and without the tree the series' prefix folds no
    statistics.)
  - **A chaotic picture differs between two correct renders**, so a difference is judged where the
    picture is smooth and stable (not steep by count for a method colored by the count, the
    self-test oracle's rule; smooth in the plain render; unchanged by a nudge of 1/1000 px), and by
    rate: a render passes when it changes no more pixels there than the nudge itself changes.
    aux-bla's channel tolerance alone failed Smooth at the seahorse at 1e6x (4.77% of channels, all
    speckle). Sabotage: halving the BLA trap aggregate and taking 10% off the stripe sum turned all
    12 BLA trap and stripe cells of the quick set red (49-100% of the judged pixels, against nudge
    floors of 0-5%); triangle, untouched, stayed green.
  - Distance at ss 1 and 2 is compared on the smooth pixels (`de-pixels`' median; speckle changes
    with supersampling).
  - A failed comparison writes its evidence (A, B, and where they differ) to `ab/`.
  - `[[known]]` takes `*` patterns over `view/variant`.
  - **Results**, RTX 3080, full set: 738 cells, 51 n/a (Distance without a distance estimate), 0
    new red, 48 known, about 5.5 min. The known: Distance draws NaN where the derivative overflows
    f32 (BUG; fixed on `fix/color-de-overflow`, the square in `de_log2`); Newton drew every
    statistics method as one color (fixed on `fix/color-newton-statistics`:
    `FormulaCaps::orbit_statistics`, the menus no longer offer them, the matrix records n/a); the
    stripe tail
    through BLA and the series (the existing TODO); statistics flat at depth (the shared orbit
    prefix); and, open, near the minibrot at 9.3e78x the point and cross traps through BLA and the
    plain render disagree on every pixel (TODO.md; which is right needs the oracle). PLUTO (dev.20,
    field agent v41): the RX 6800 XT in 288 s and the RTX 3070 in 859 s, each 0 new red and the same
    48 known. Contact sheets looked at: every quick view, each failure's evidence, and the Smooth,
    Distance, stripe and cross-trap sheets of the full set (the stripe one from the RX 6800 XT).
  - **B1b, done 2026-11-20** (branch `feat/color-b1b-method-tour`): `--livetest TOUR --method KEY`
    (over the tour's `[render.coloring]`, which the harness now puts on; it forced Smooth), a
    baseline per method (Smooth's keeps its old name), `tours/coloring-methods.toml` (one point with
    detail to 1e30x: holds at 2x and 1e3x direct, 1e10x and 1e22x df32, 1e32x floatexp),
    `scripts/coloring_method_tour.py`, `--dump-images`, and each checkpoint's live and oracle render
    modes and count difference (`count_p99`) in its JSON. ⚠`render_iter` returns the main lane only,
    so the colored comparison of a method that reads the aux lane colored it wrong: those frames are
    now rendered colored from their own requests under the oracle's palette map AND color box (the
    live frame's `aa_filter` 2 averaged decomposition's speckle where the oracle point-sampled it:
    13 levels apart at 1e3x with identical counts). Results, all seven methods: PLUTO's RX 6800 XT
    (dev build `v0.3.1-beta.0.dev.1`) and the RTX 3080 both 5/5 holds ok per method, live as black
    as the oracle everywhere. ⭐The aux methods' counts differ from Smooth's on ~15% of pixels in df32
    (p99 ~215 iterations, the same offline as live), which looked like a defect and is not: against
    `--truth --truth-stencil` at the 1e10x hold, every method matches the CPU truth on EVERY stable
    pixel (24,895 of 32,400, none off by more than an iteration); every difference is on an unstable
    pixel (its true count changes within 0.001 px), where the BLA and no-BLA arithmetic land
    differently and neither is wrong. Decomposition's final angle amplifies those pixels into its
    remaining ~10 levels.

### B2. Decouple what is accumulated from how it is shown

- **Goal**: the iteration accumulates a set of statistics (an accumulate mask) independent of the
  displayed method, so switching between methods whose data is present only recolors.
- **Depends on**: B1 (to prove no change). **Size**: L.
- **Work** (the full table is in §8):
  1. `AccumMask` bits: stripe, TIA, trap, angle. Today's behavior is `mask = default_mask(method)`.
  2. Repurpose `IterUniforms.color_method` (`gpu/src/lib.rs:69`; read only at `wgsl:1012, 1358,
     1381`) as the mask; `aux_step` dispatches per bit; the stripe-tail gate (`wgsl:1357-1359`)
     reads the stripe bit; mask the tail-length shift (`wgsl:1361`) with `& 0x1FFFFF` if bits are
     packed above it.
  3. Split `method_needs_aux` into "iteration accumulates" (mask ≠ 0: chunked walk, band BLA, SA,
     corrector, normalized export, renormalized step) and "display reads aux" (strips, assembler,
     `WindowTexels`).
  4. `IterKey` and `settings_hash` key on the mask plus only the enabled bits' parameters;
     `accum_color_sig` keeps the displayed method and adds the mask.
  5. `aux_bla_ok` becomes a per-bit table; the aux staleness patch (`render.rs:9939-9988`) watches
     the stripe frequency when the stripe bit is on and the trap type when the trap bit is on.
  6. `RefCache.bla_stripe_freq`/`bla_trap_type` and `same_reference` (`render.rs:10279-10287`)
     compare only enabled bits.
- **Tests**: with the default mask, the B1 matrix and all goldens are channel-identical to `main`;
  a unit test per predicate; the needs_aux sync test becomes a mask test.
- **Traps**: the trap histogram commit (`wgsl:1011-1017`) needs the trap bit and display = trap;
  the custom-formula code path (`gpu/src/custom.rs:1097-1110`) has its own `aux_step` copy.
- **Done 2026-11-11** (branch `feat/color-b2-accum-mask`). Named for what it holds, since `accum`
  already means the progressive average here (`AccumState`, `accum_color_sig`, `ACCUM_*`):
  - `fractadyne_core::coloring`: a statistics table (`Stat`: stripe, triangle, trap, angle; each
    with `blocks_iter_skip` and `bla_aggregate`) and `StatSet`, a set of them. A method row says
    which one it `reads`; `ColorMethod::orbit_stats` is that one as a set. `needs_aux`,
    `blocks_iter_skip` and `bla_aggregate` left the method rows, so the compiler found every caller
    and each was decided: iteration rules ask the set, picture rules ask `reads_aux`.
  - The shader: `IterU.color_method` became `orbit_stats` (`STAT_*` bits, generated like
    `METHOD_*`); `aux_step` and `aux_fold_run` work per statistic (disjoint fields, so a lane's
    value does not depend on what else is accumulated); the stripe tail tests the stripe bit. The
    tail length kept its own field, so no shift needed masking. Custom formulas call the same
    `aux_step` (the plan's "own copy" was out of date).
  - ⭐**A floor, not in the plan**: the GPU crate's `iter_stats` (the uniform, `aux_on`, `IterKey`,
    the export's walk, the twin's readback) takes the set asked for AND what `color_method` reads.
    Two selftest checks set only `req.color_method` on a built request; with the floor no caller
    can show a statistic it did not accumulate.
  - The trap histogram counts whenever the trap is accumulated, not "and shown": the app drains it
    only while the trap is shown, and a switch to the trap that only recolors (B3) finds it counted.
  - `IterKey` and `settings_hash` (`iter_coloring_hash`) key the set, and the stripe frequency and
    tail and the trap shape only while accumulated; the reference's lanes (`same_reference`, the
    overtaken check, `aux_lanes_stale` for both staleness checks) compare only accumulated
    statistics; `accum_color_sig` adds the set.
  - **What it changes now**: Smooth and Distance accumulate nothing, so a switch between them only
    recolors (uitest `distance-recolors`: settle Smooth, switch, pan away and back; the switched
    frame must match the honest Distance render).
  - **Proof of no change**: the full matrix on the RTX 3080 against main's exe (build 6537),
    twice: 738 cells, every picture number equal (A/B shares, determinism, NaN counts, spreads)
    and all 738 cell images equal pixel for pixel. Full self-test 563/563, goldens 31/31; uitest
    `stripe-tail-redraws`, `distance-recolors` (meanD 0.0 against the honest render, Smooth 128.9
    away), `no-derivative` and `no-statistics` pass, screenshots looked at.
  - **Timing**, interleaved main/branch x3 on the eight views that looked slower against one main
    run (the custom formula, Julia 1e10, Multibrot 3, the folds at 1e6): runs 12.9 s against
    13.1 s, median cell ratio 1.014, per variant 1.00-1.05; the outliers (Tricorn 3 at 1.22) swing
    between ~21 and ~26 ms in both builds. ⛔Compare like with like: a plain `cargo build` has no
    MPFR, and the custom view's reference took 5 s more there than in the installed accelerated
    exe; build the branch with `build-accelerated.ps1 -NoInstall -SkipVerify -OutDir <scratch>`.

### B3. The full G-buffer

- **Goal**: an option (and, where cheap, the default) to accumulate stripe, TIA, trap and the angle
  in one pass, so every recolor-capable method is available without re-iterating.
- **Depends on**: B2. **Size**: M.
- **Work**:
  1. Mask = all bits. Per iteration this adds about 5–6 transcendental and 15 plain operations.
  2. Measure with B1 timing and `--profile` in all three bands, on the RTX 3080 and both PLUTO
     cards, interleaving builds. The only measurement so far is floatexp at 1e30×: perf-neutral
     when the per-method gate was added (commit `1de2b888`, 298.2 → 297.0 ms). The direct and df32
     paths were never measured.
  3. Choose: full G-buffer always in floatexp (where measured free); on demand in direct and df32
     (when the method sheet or a combination asks for it), unless the measurement says it is free
     there too.
  4. The trap shape and stripe frequency remain iteration parameters; the trap lane holds the
     selected shape.
- **Tests**: B1 with the full mask: every method's cell equals its own-mask cell (channels); BLA
  A/B for all lanes on Mandelbrot, a fold and Multibrot 5.
- **Traps**: an all-lanes view still pays every aux restriction (no SA, no walk, no band BLA): the
  cost is not just the operations; report both.
- **Done 2026-11-11** (branch `feat/color-b3-gbuffer`):
  - `StatSet::GBUFFER`: every statistic BLA folds (stripe, triangle, trap), derived from the table.
    Each also blocks the series, so adding it to a frame that accumulates anything changes none of
    that frame's rules (unit test over every non-empty set): it costs only its operations. The angle
    stays out: it has no BLA aggregate and would turn BLA off for the others (B8).
  - **The check**: `--coloring-matrix` renders every cell again with the G-buffer added (a cell that
    already carries it, with its method's own statistic alone), built through
    `current_export_request_for` with `ColoringConfig::orbit_stats_override`, so the series, BLA and
    the walk follow the app's rules. Both accumulate something: the channels must be identical
    (check `gbuffer`). The cell accumulates nothing (Smooth, Distance): judged against the plain
    render. `summary.md` gains a cost table per variant and band.
  - ⛔**Timing order**: cell, cell, G-buffer, G-buffer, each pair ADJACENT (a request rendered
    again, as a live frame is). Timed after the cell's plain and nudged renders (dev.21), the
    G-buffer read 12-15% FASTER than the cell on the RX 6800 XT: the card had clocked up.
    Alternated with the cell's (dev.22), the cell's second render lost what its first left warm:
    the df32 cells of the statistics methods read 14-39% over the RTX 3080's baseline (146 cells).
    The table below is dev.22's alternated order; dev.23 has the adjacent one.
  - **Results**, 738 cells on each card, 0 red, no `gbuffer` or determinism failure: RTX 3080 (here),
    RTX 3070 and RX 6800 XT (PLUTO, dev.21 and dev.22). Iterate time with the G-buffer over without,
    median over the band's views, for stripe, triangle and the traps:

    | card       | direct       | df32         | floatexp |
    | ---------- | ------------ | ------------ | -------- |
    | RTX 3080   | +15-34%      | +10-21%      | +2-4%    |
    | RTX 3070   | +15-33%      | +9-21%       | +2-4%    |
    | RX 6800 XT | (not priced) | (not priced) | +2-7%    |

    ⛔On the RX 6800 XT the paired renders could not price it: whichever request rendered second
    read 10-36% slower (dev.22, the G-buffer second: +18-34% in floatexp; dev.23, the method's own
    second: the reverse by as much). Its floatexp figure is from `--set GBUFFER_DEEP=0` (dev.24),
    four whole runs alternated on, off, on, off, each cell's median per setting: stripe +1.6%,
    stripe tail +1.9%, triangle +4.3%, point, cross and circle traps +7.0%, +7.4%, +6.4%; every cell
    the switch does not touch (direct, df32, and Smooth, Distance and decomposition in floatexp)
    within -0.7% and +1.8%. The NVIDIA figures read the same in both pair orders.
    For Smooth and Distance (losing the series and the walk) the ratios scatter from 0.2 to 3.6 and
    are no case for carrying it always. Decomposition with it, floatexp without BLA: +5-10% median,
    +48% on the RTX 3070's heaviest view.
  - **The choice (user, 2026-11-11: "Always in deep views")**: `ColorMethod::orbit_stats_at`: in
    floatexp a frame colored by stripe, triangle or a trap carries the whole G-buffer, so a switch
    among them recolors; elsewhere, and for every other method, what the method reads. Asked
    because the price depends on the card; the user was given dev.22's +18-34% for the RX 6800 XT,
    and the whole-run measurement found 2-7%. `--set GBUFFER_DEEP=0` turns it off. `ColoringConfig::orbit_stats` now takes the
    frame's band, and every key and every check of the reference's BLA lanes asks with it: the BLA
    lane checks (`same_reference`, `aux_lanes_stale`, the overtaken check) ask for floatexp, the
    only band that builds a tree; the rules that ask only whether anything is accumulated use
    `accumulates_any`, the same in every band (and so no loop with the live band's floatexp-for-df32
    choice, which asks it). `accum_color_sig` hashes the method's own set: a band change is a new
    view anyway.
  - uitest `trap-recolors` (corpus 07 at 1e30, floatexp): settle Stripe with the point trap, set the
    cross trap under Stripe, switch to the trap, pan away and back, set the point trap. The switched
    frame equals the honest cross render (meanD 0.0); Stripe is 79.0 away and the point trap, the
    control a stale lane would look like, 39.6. Looked at.
  - Found on the way (TODO.md): the RTX 3070 takes 27.7 s for the minibrot's decomposition cell
    (RTX 3080 1.4 s, RX 6800 XT 0.45 s); a direct export of Smooth or Distance at 320x200 is up to
    5x slower than the same request with statistics (the walk against one dispatch).

### B4. One coloring settings model

- **Goal**: adding a coloring parameter means editing one struct, and it then persists everywhere.
- **Depends on**: A1. **Size**: M.
- **Work**: a `ColoringSpec` struct (method, method parameters, transfer, wrap, interior mode and
  color, layer settings, lighting and glow, palette references) with serde, used by the session,
  the `.fdn` reader and writer, farm `RenderSettings`, the CLI and the script schema. A capability
  table per method: live, export, normalized export, corrector, zoom video, farm, multi-GPU split,
  chunked walk, SA, BLA, which families, which depth bands. The UI and the export dialogs read
  this table to gray out or explain.
- **Tests**: one round-trip test per destination; the farm settings tests
  (`farm/tests/unit/settings/tests.rs:26-102`); `RenderSettings` stays `deny_unknown_fields`, so a
  missing field fails its test, not a farm render.
- **Traps**: `ColorU` has a size budget; group new fields into vec4s and update the layout tests.
- **Done 2026-11-12** (branch `feat/color-b4-coloring-spec`):
  - **Step 1, the spec** (`2956066a`): `fractadyne_state::ColoringSpec` holds the session's 27
    coloring fields (method by key, stripe, trap, light, glow, two-color, palette by id and number,
    cycle, offset, divisor, normalization, custom gradient). The session flattens it, so the file's
    keys did not move: a session written by main (542a5264) and by the branch parse to the same
    table, each build reads the other's, and the older file is a fixture with a test. The farm's
    `RenderSettings` nests it (protocol 9), so a job also carries the palette's id and the
    normalization; serde cannot combine flatten with `deny_unknown_fields`, so the nested table is
    read by `strict_coloring`, which refuses unknown keys. `App::coloring_spec()` is the app's one
    way out.
  - **Step 2, the view keys** (`073e8107`): A1's 17 keys are rows of `coloring_fields::FIELDS`
    (key, kind and range, parents, when the picture depends on it); `view_lines` and `apply_view`
    walk it on the spec with A1's rules unchanged (A1's nine round-trip tests pass through it).
    `App::apply_coloring_spec()` is the one way in at run time (start-up still reads the session in
    `new`, where `--log-palette` joins). A test fails when a spec field has neither a row nor a place
    on the list of older keys `export.rs` carries (palette, cycle, offset, divisor, gradient).
    `ViewColoring` remains a typed front for the harnesses.
  - **Step 3, tours** (`740d2844`): a `[render.coloring]` table by the field table's keys, each in
    its TOML shape, checked when the script is read (an unknown key, a wrong shape, an unreadable or
    out-of-range value is an error naming the key); `begin_playback` keeps the viewer's settings
    and puts it on, and `--render-tour` puts it on too. `PlaybackRestore` holds the viewer's whole
    `ColoringSpec`. `TOURS.md`'s `[render.coloring]` section is generated from the table. Found on
    the way: a tour's palette morph set the stop list and left the viewer's segments, which win
    (`custom_gradient`), so it drew the viewer's own gradient instead of the morph, live and
    rendered; it now clears them (and the band flag), and they come back with the coloring.
  - **Step 4, the capability table** (`8bbbbc0b`): `Capability` (glitch correction, normalized export, strips,
    the live walk, series, BLA) and `ColorMethod::can`, read off the method's statistics and
    `reads_aux`, so it cannot disagree with the renderer; the zoom-video dialog and the assembler
    ask it. The rules themselves still ask the frame's `StatSet` (B2). B6's picker will read it.
  - **Not done, by choice**: the command line stays hand-written (its ranges are already
    `slider_range`'s, and several flags mean more than one row: `--stripe-tail N` turns the tail
    on, `--binary` turns the gradient off).
  - **Windowed checks, 2026-11-12**: "a tour's palette morph shows over a custom gradient" fails on
    a build without the fix and passes with it; the self-test 565/565 (with "the whole coloring
    goes in and comes back out", which now also round-trips a Binary spec, `a5d7d74b`: its own
    audit found `use_binary` untested); `--farmtest` passes on protocol 9; a tour rendered with and
    without `[render.coloring]` draws each coloring; the coloring matrix has no failures and 101
    timing warnings, not attributed (two runs of the same code gave 14 and 101).

### B5. Second LUT and interior modes

- **Goal**: the color pass can use a second gradient (for the interior or a second layer) and an
  interior mode other than one flat color.
- **Depends on**: B4. **Size**: M.
- **Work**: grow the LUT buffer to two gradients (`make_lut_buffer`, `write_lut`,
  `gpu/src/lib.rs:1910-1949`; each with its prefix sum) with an offset in `ColorU`; an
  `InteriorMode` (solid, trap, period, later others) and an interior palette reference; generalize
  the interior branch of `coord_under`.
- **Tests**: layout tests; a selftest rendering an interior with the second gradient.
- **Done 2026-11-13** (branch `feat/color-b5-interior`, on B7):
  - **Two notions.** `InteriorMode` (core, persisted by key: `solid`, `trap`) is the view's choice,
    `None` in the app for the method's own (`InteriorMode::of_method`: the orbit trap colors its
    inside by its trap, every other method one color), so a view that never chose keeps its look
    whatever method it takes. `InteriorShading` is the GPU's side (`INTERIOR_METHOD`, `_SOLID`,
    `_TRAP`, generated with the other ids): the default, Method, is exactly the old path, so every
    request built without a choice (the speed probe, Life, L-systems, harness renders) renders as
    before. `for_view` maps a choice: the trap method's own inside in its own palette stays Method
    (its range mapping included); the trap in any other case is Trap.
  - **The GPU.** `ColorU` gains `interior_mode` (the second `_pad_fade` word) and a row
    (`lut2_len`, `lut2_smooth`, `interior_cycle`, `interior_offset`); the layout test pins the
    offsets. The LUT buffer has two slots of `LUT_SLOT` entries (the palette and its prefix sum
    each), `LUT2_BASE` appended to the module before the ids; `palette_in` reads a slot;
    `interior_shade` colors an interior texel (the trap's value × the interior's rate + offset
    through the second slot, or the first when it is empty). `InteriorShade` rides on
    `MandelbrotParams` and `ExportRequest` and `upload`s itself; an atlas copies the view's second
    slot on the GPU and takes a shading per cell (a method sheet cell's inside follows its method).
  - **The app.** `ColoringConfig::interior`/`interior_palette`; `orbit_stats_with` adds the trap
    when the inside reads it, so every rule about the iteration (and B6's costs, B7's cell plan)
    sees it; `interior_shade_for(method)`, live for the shown method, in an export for the chosen
    one, its palette baked whenever one is chosen (an atlas cell of another method copies it). The
    interior's rate is the trap method's, its offset the palette's.
  - **Persistence.** `ColoringSpec.interior`/`interior_palette` (empty: none), field rows
    `interior` and `interior_palette` (the `trap` row now shows for an inside colored by the trap
    too), the reader's key lists, `ViewColoring`, `TOURS.md` (a choice of every palette id reads
    "a palette id"); the pre-B4 session fixture lists the fields added since.
  - **The UI.** The panel's Inside row (Solid color, Orbit trap), each with what it shows and what
    choosing it costs (`inside_switch_cost`, B6's rule), and the Inside palette (Same as outside,
    then every preset with its swatch) while the trap colors the inside; the Trap shape row shows
    for it as well.
  - **Tests**: core (the generated constants), gpu (layout offsets; the ids still last), state (the
    old session), app (field rows, round trips, sample keys, sheet plan); uitest `inside-solid`,
    `-trap` (the inside changes, the outside by 0.00; the list said "calculates again" and two passes
    ran), `-palette` (a recolor: no pass; an export over the inside's core matches the screen),
    `-solid-under-trap` (the trap method's inside one color, its own spreads); the self-test's
    coloring round trips carry the inside.
  - **Found on the way**: the Inside palette box grew with "Same as outside", the panel widened by
    15 px and the view was calculated again (caught by the steps' size check); a combo box truncates
    at the width available to it, not a laid-out text's own wrap, so the box sits in a child of its
    width now. And `smooth` is a reserved word in WGSL: the built-in module took it, the custom
    formula module (naga's stricter front end) refused it.
  - Not in this step: an interior color picker for every palette (C1), the period (D3), an inside
    palette preview on hover, and the Color menu's mirror of the Inside row.

### B6. Method picker

- **Goal**: choosing a method shows what it does and what it costs, grouped sensibly.
- **Depends on**: B4. **Size**: M. Details in §9.
- **Work**: replace the flat combo (`ui/panels.rs:167-177`) with a grouped list (Escape count,
  Distance, Orbit statistics, Angle, Layers), an Inside section (interior mode), per-method
  settings below, cost badges from the B4 capability table, and a "Preview methods…" button for
  B7; mirror in the Color menu (`ui/menus.rs:586-596`).
- **Tests**: uitest screens for each group and a disabled method; text layout in `en-XA`.
- **Done 2026-11-12** (branch `feat/color-b6-method-picker`, `c1e4bd61`):
  - `MethodGroup` is a column of the method table (`fractadyne_core::coloring`), so a new method
    names its heading where it names everything else; a core test pins the grouping and that no
    heading is empty. Layers waits for its first method (E).
  - `ui::method_list` draws the one list the panel's Method box and Color ▸ Method share: the
    headings, each method's tooltip (what it shows; what switching to it does now; what it gives
    up here), and the family's reason for a grayed-out method as before.
  - The switch's cost is `ColoringConfig::orbit_stats_of` under each view's current mode: the GPU
    iterates again exactly when the statistics set changes (B2's key), and asking under the
    current mode is exact (the mode depends on the method only through `band_bla`, which needs an
    empty set). The uitest's `method-switch-cost` check holds the claim against the GPU's own
    record of the passes it ran (`gpu_ran_frames`): deep Stripe to the trap recolors, the trap to
    Smooth calculates again, Smooth to Distance recolors, and in df32 Stripe to the trap
    calculates again. The complete walk (125 steps) warns on the same five steps as main's (115).
  - The notes come from `ColorMethod::can` (each `MethodNote` reads its capabilities, and a test
    fails on a capability no note reads unless it is left to another control: the normalized
    export, which "Normalize deep colors" explains) and appear only where the family, the view and
    the settings would give the method that speed-up or output (`Offered`): no skip notes on a
    Julia view, no glitch-correction note on Mandelbrot, no zoom-video note on Burning Ship.
  - Not in this step: the Inside section (B5's interior modes) and "Preview methods…" (B7).
  - Found on the way: core's `every_variant_has_its_own_row_and_number` and
    `every_statistic_has_its_own_row_and_bit` compared row addresses of a `const` table, which
    holds only when the optimizer merges the copies: they failed in a debug test build (on main
    too). They compare the rows' contents now.

### B7. Method preview sheet

- **Goal**: a window that shows the current view in every method, like the palette browser;
  hover previews on the main view, click applies.
- **Depends on**: B3, B6 (and A8 for the window pattern). **Size**: L. Details in §9.
- **Work**:
  1. A sibling of `atlas::render_palette_atlas` (`gpu/src/atlas.rs:67-210`) that takes per-cell
     `ColorU` overrides (method, cycle from `color_cycle()` per method, no normalization, trap and
     stripe fields), exposed through a public struct since `ColorUniforms` is `pub(crate)`.
  2. Cells whose data is in the G-buffer are recolors (instant). Cells that need other iteration
     parameters (another trap shape, another stripe frequency, a method not accumulated) are small
     re-renders in the background, one per frame, like `render_misi_thumb`
     (`ui/misiurewicz_explorer.rs:395-447`), with a time estimate; at depth, a cell over the budget
     shows the estimate and a "Render" button instead of rendering.
  3. Hover previews the method on the live view through the preview rules of
     `palette_preview.rs` ("a preview is never a choice", 0.3 s delay); click applies; Close button.
- **Tests**: uitest screens (shallow, 1e30× with recolor cells, a re-render cell in progress);
  unit tests of the cell plan (which cells recolor, which re-render) against the capability table;
  a selftest that the sheet's recolor cell equals a full render of that method (channels).
- **Traps**: the atlas uses view 0 only; `last_cu`'s cycle belongs to the current method, so each
  cell needs its own; invalidate on `accum_color_sig`, view writes and the mask.
- **Done 2026-11-13** (branch `feat/color-b7-method-sheet`; step 1 reached main with the palette browser's dual view, `ef2acde7`):
  - **Step 1, the atlas** (`17b6d60d`): `atlas::render_atlas` draws `AtlasCell`s, each a palette and
    either the view's own coloring or another method (`CellColoring`: its rate, no range mapping).
    `render_palette_atlas` is it with every cell's own coloring. `read_cell` reads a cell back.
  - **Step 2, the sheet** (`ui::method_sheet`): `sheet_plan` (pure, tested) lists the cells under the
    method list's headings (a method the family lacks has none; the trap in three shapes; the stripe
    at the density in use and 3 and 6) and whether the frame on screen can serve each
    (`cell_source`: the main lane always; a statistic when the frame accumulated it with the same
    parameter). Recolor cells are one atlas over view 0; the cell in use is the view exactly; the
    rest say they need their own calculation. Short groups share a row (`sheet_rows`). Opened from
    Color ▸ Preview methods… and the button beside the panel's Method box; click chooses the cell.
  - **Step 3, the hover preview**: the palette pickers' preview made generic (`HoverPreview<R>`);
    the sheet reports only its recolor cells, and `shown_method` is what the live color pass,
    its rate, the range windows and the average's signatures read, falling back to the chosen
    method unless every view on screen can recolor the cell (the dual view's Julia pane may hold
    other statistics). The GPU iterates its set plus what the shown method reads, so a recolor
    cell's preview cannot start a calculation. Exports and files read the chosen method.
  - **Tests**: unit (the plan, the rows); uitest `method-sheet`, `-deep`, `-deep-triangle` with
    `sheet-cell-is-the-view` (one probe atlas: the view in Triangle and the Triangle cell meanD 0.0,
    the Stripe cell 38.4), and three preview steps (shows Triangle, chooses nothing, no pass a
    change caused; a calculation cell not previewed; closing puts the chosen method back).
  - **Found on the way**: the sheet's button made the Method row's width follow the chosen name, and
    "Distance estimate" widened the panel by 2 px, so the canvas shrank and a switch the list calls
    a recolor calculated the view again: B6's `method-switch-cost` caught it (Smooth to Distance read
    a forced pass and a new walk at 976 px instead of 978). The box is now as wide as the widest
    method. That check now counts only passes a change caused (`ran_why` KEY or FORCED, from
    `Perf::gpu_ran_why`), not the background speed check's probes, and its steps wait for reference
    builds.
  - **Step 4, the calculated cells** (`ui::sheet_render`): each is an export of the view in the
    cell's coloring at the cell's size (the builder reads the cell's method, shape and density as
    the coloring's, so what it accumulates and whether the live tree's skipping still serves it
    follow the cell), borrowing the live reference (`RefSource::Live`), on a device of its own on a
    thread of its own (the Export dialog's route), one at a time. Asked for only when
    `live_reference_serves` (the builder's own two questions: otherwise `Live` builds a reference
    synchronously on the UI thread), the live view is at rest, and the key has held 0.5 s. The key
    (`sheet_render_key`) is the view, its iterations, the borrowed orbit, the coloring but the
    method, shape and density, and the size, so a hover preview restarts nothing. Each cell is
    priced first by a probe at 1/8 per side (GPU time × pixels + the least fixed cost a probe
    paid; stopped at 2 s, a floor): within 2 s it is calculated by itself, past it it shows the
    estimate and a Render button; Cancel stops an asked one. Moving the view or closing the sheet
    stops the one under way.
  - **Tests (step 4)**: unit (`estimate`, `next_job` order: asked, then every probe, then within
    the budget; `fmt_eta`; `probe_size`); uitest `method-sheet` (`sheet-calculates-cells`: 7 of 7
    at home, Stripe 3 vs 6 differ 59, Stripe vs Triangle 76), `method-sheet-calculated` (the
    calculated Triangle cell vs the live view switched to Triangle, 8x8 block means 0.61; CONTROL
    the calculated Stripe cell 75.6), `-deep-priced` (budget 0: 4 of 4 priced, none calculated;
    `sheet-cells-apart`), `-deep-asked` (held: the asked cell under way, the screenshot shows it
    calculating), `-deep-asked-done` (that cell only; vs the view 44, luma spread 66).
    `atlas::read_cell` returns RGBA whatever the target's byte order, to compare with an export.
  - **Found on the way**: the Render button placed with `ui.put` moved the row's cursor back to the
    button's edge and the next cell drew over this one (Stripe 3 under 6, Cross under Circle); now
    in a child Ui that takes no room. `sheet-cells-apart` failed on a control build with `ui.put`,
    and its own first version flagged every diagonal pair (`Rect::intersect` of two rects apart on
    both axes has negative width and height, so a positive area).
  - Not exercised by the UI test: a probe stopped at its limit (a floor, "Over m:ss"), which needs
    a view heavier than the test's 1e30x at 25,000 iterations; the floor's arithmetic is unit-tested.

### B8. The final angle without aux

- **Goal**: the final angle is stored for every method, and we know when it survives SA and BLA.
- **Depends on**: B2. **Size**: M.
- **Work**: an angle-only mask bit that writes `aux.a` at escape without running `aux_step`;
  the chunked resolve (`fs_resolve`, `wgsl:3596`) must output it too, or the walk stays off for
  it. Then measure: the angle with SA on vs off and BLA on vs off (Decomposition was gated off for
  "~15% of pixels change with SA", `main.rs:3114-3121`; BLA was never measured). Inside a valid
  skip a bit can flip only where the reference passes within the BLA tolerance of the real axis
  (derived), so BLA may be safe.
- **Tests**: B1 A/Bs for Decomposition with BLA on, at 1e30× and 1e60×, three families.
- **Done when**: a measured verdict on BLA and SA for angle colorings, recorded here.
- **Verdict (2026-11-23, RTX 3080, `feat/color-b8-angle`)**: both keep the angle. First with the
  table's flags flipped and nothing else (the angle then rode the series and BLA through the aux
  path), then with the change below, the coloring matrix's Decomposition cell in every view
  (`--coloring-matrix --only decomposition`, 82 views): wherever the series or BLA engaged (the
  df32 views of Mandelbrot and Multibrot 3-8 for the series; Mandelbrot at 1e30x, 9.3e78x and
  7.4e143x, Multibrot 3-8 at 1e30x and the sixteen folds at 2e28x for BLA, with the short
  escaper's series where it ran), the accelerated render changed FEWER pixels than a nudge of a
  thousandth of a pixel does (corpus 07 at 1e30x: 10% against 23%; the seahorse at 1e6x with the
  series: 14% against 40%; the minibrot at 9.3e78x: 57% against 89%), with none unexplained among
  the stable, smooth pixels the matrix judges. The "~15% of pixels change with SA" that gated it
  was those pixels: decomposition's cell edges are dense enough that a thousandth of a pixel moves
  more of them. ⚠The 1e60x rung is Mandelbrot's only (9.3e78x, 7.4e143x): no saved Multibrot or
  fold point is good past about 1e34 (the matrix's deep points, 2^-112).
- **What changed**: the angle is now a statistic read off the final z AT ESCAPE
  (`StatSpec::at_escape`): it blocks no skip (`blocks_iter_skip: false`), has no BLA aggregate and
  needs none (`StatSet::rides_bla`), and is not accumulated as the orbit runs
  (`StatSet::accumulates`, `aux_on` bit 0 off). The shader writes it at escape from `orbit_stats`'
  bit (`aux_escape`, `aux_angle`; `final_angle` one expression for every path), and the chunked
  resolve writes it from the state's z, so the walk in passes, band BLA and export chunking serve a
  Decomposition frame (`accumulates_as_it_runs` for the walks; the corrector and the normalized
  export still refuse any statistic, `accumulates_any`). Interior texels carry no angle in an
  angle-only frame (the color pass never reads it there, and the resolve writes none). Measured:
  Decomposition iterates at Smooth's speed in every view of the matrix (0.87-1.13x, one run), where
  before it ran without BLA in floatexp. Not done: the angle in EVERY frame (a Smooth frame
  carrying it would be refused by the corrector and the normalized export; any frame can carry it
  now for an `atan2` at escape, which D1's combinations will do), and the angle in the deep
  G-buffer (it would put the three running statistics' work on every deep Decomposition frame and
  take the walk away; `StatSet::GBUFFER`'s note). The motion worker still offers no Decomposition
  frame (TODO.md "Offer Decomposition's motion frames to the worker").
- **Tests**: self-test group `angle` (the live chunked walk against the one pass, bit for bit, on
  resumed texels; BLA and the series against a nudge at 1e30x and 1e6x); core's set and capability
  tables; the twin's `walkable`; the shader's `STAT_ANGLE` read; the method notes.

### B9. Every lane as NumPy arrays (a prototyping aid)

User, 2026-11-20: is NumPy the most efficient way to prototype, or could Fractadyne help? A NumPy
prototype reimplements the iteration in double precision: it cannot go deep, its numbers are not
the app's (perturbation, BLA, the precision bands), and the idea is written a second time in WGSL
afterwards. Most of phase C colors data the app already computes, so a prototype should start from
the app's own data.

- **Goal**: one command writes a view's whole G-buffer as `.npy` files a Python prototype loads with
  `np.load`, at any depth, exactly as the GPU computed it.
- **Depends on**: B3 (the full G-buffer). **Size**: S.
- **Work**: `--render-iter` writes the main lane only (count, slope normal, log2 distance) and only
  as EXR, which Python here cannot read without a library (C11's check needed a scratch Rust
  reader). Add `--render-lanes DIR` (or a `.npy` form of `--render-iter`): `count`, `normal_x`,
  `normal_y`, `de_log2` and the aux lane's `stripe`, `triangle`, `trap`, `angle` (accumulated as
  the method and `--orbit-stats` ask), each a float32 `.npy`, plus `view.json` (center, scale,
  iterations, the family, the band, the coloring as a view writes it) and the baked palette LUT.
  A short `scripts/lanes.py` loader and one worked example (C9's fringe recolored in NumPy from a
  1e30x view's lanes).
- **Tests**: the lanes against `--render-iter`'s EXR channels (exact), and an aux lane against the
  coloring matrix's G-buffer render of the same view.
- **Done when**: a phase C idea can be tried in NumPy on a deep view without writing an iteration.
- **Done 2026-11-20** (branch `feat/color-b9-lanes`): `--render-lanes DIR [--lanes LIST]` writes
  `count`, `normal_x`, `normal_y`, `de_log2`, one `.npy` per statistic the frame accumulated
  (`stripe`, `triangle`, `trap`, `angle`: the method's own, plus `--lanes`' keys, `gbuffer` or
  `all`), `palette.npy` (N×4 display RGBA; `inside_palette.npy` when the inside has its own),
  `view.fdn` (opens the view) and `view.json` (band, BLA, series skip, statistics, what each lane
  holds, the palette map). NumPy reads the files with no other library (`fractadyne_export::npy`,
  format 1.0). On the GPU, `render_lanes` is `render_iter_tiled` with the request's statistics
  accumulated under the colored export's uniforms (never chunked: the chunk state carries no
  statistics, as `render_export`) and the aux plane read back; `color_lanes` colors given main and
  aux planes. ⚠`--render-iter` itself accumulates NO statistic whatever the method, so an aux
  method's counts there are not its export's on unstable pixels (B1b); the lanes are. Self-test
  group `lanes` (the coloring-method tour's point, 160x90): with no statistic the main plane is
  `--render-iter`'s bit for bit (df32 1e10x, floatexp 1e32x); with statistics the color pass over
  the lanes is the export bit for bit (stripe 1e10x with the G-buffer, stripe 1e32x, decomposition
  1e32x with all four), against a CONTROL (an empty aux plane differs on every color channel); and
  the files read back as the planes. `scripts/lanes.py`: the loader (`load`, `palette_at`,
  `palette_coord`, OKLab and `with_lightness`) and two worked examples, Smooth and C9's fringe,
  written from the WGSL: at the tour point at 1e30x (floatexp, BLA on, 480x270) each matches the
  app's own render (`--render --ss 1 --no-palette-aa`) to the PNG's dither, max 1.00 level, mean
  0.46. A render of 480x270 at 1e30x takes 0.1 s. `--render-iter` and `--render-lanes` are task
  invocations now (no orbit cache, no relaunch); `--render-iter` was missing from the list.

### B10. A custom coloring hook (a prototyping aid and a power-user feature)

- **Goal**: a short WGSL function, loaded from a file and reloaded when it is saved, colors the
  view in place of the method's: an idea runs live on the GPU at any depth and recolors instantly,
  with no rebuild; promoting it to a built-in method is mostly copying it in.
- **Depends on**: B3, B9 (the same lanes, named the same). **Size**: M.
- **Work**: the color pass calls `custom_color(count, normal, de_px, aux, coord, params) -> vec3`
  when a hook is loaded (as Kalles Fraktaler's and zoomasm's GLSL colorings do; their code is
  AGPL, so from their documented interface only). Splice it into the color pass module as the
  custom formula module is spliced (`custom.rs`), compiled off the UI thread, naga errors shown
  with their line; parameters `p1`..`p4` as sliders; the palette and the inside palette readable
  (`palette(t)`, `palette_in`). File watched (`Color ▸ Custom coloring…`, `--coloring-hook FILE`);
  a view file names it and carries its text. No loops without a fixed bound (the color pass runs
  per output pixel and must stay inside the watchdog: refuse an unbounded loop at compile time).
- **Tests**: a hook that reproduces Smooth matches the built-in bit for bit; one that reproduces
  C9's fringe matches the method within 1 level; a syntax error is reported, not fatal; the
  coloring matrix runs with a hook; uitest screens for the dialog.
- **Done when**: C2's transfer functions can be tried as a hook before they are built in.
- **Order**: B9 soon (small); B10 before the remaining phase C items (C2, C3, C5, C10), which it
  speeds. Ideas that change the iteration itself (D4's basins: a cycle found while iterating)
  still start in NumPy or the CPU reference.
- **Done 2026-11-21** (branch `feat/color-b10-hook`): `fractadyne_gpu::color_hook` cuts the color
  pass out of `mandelbrot.wgsl` with `shade_aa`/`shade` renamed `builtin_*`, appends the interface
  (`color_hook.wgsl`: `Lanes`, `p1()`..`p4()`, `palette_map`, `palette_offset`, `palette_inside`)
  and the user's text, and validates the module with naga; refused with their line: loops, a
  module-scope `var`, an `override`, an entry point, a taken name. `Lanes` are B9's lanes by the
  same names plus `inside`, `coord` and `color` (the method's own color, anti-aliased), so a hook
  can work on top of any method. A hook's key is FNV-1a of its module; its text is CRLF-normalized
  (the examples are CRLF on a Windows checkout, and a view's escaping keeps only `\n`: found by
  the self-test's view round trip). The statistics a hook reads (`l.stripe` …) join what the frame
  accumulates whatever the method (`orbit_stats_with`); a zoom video refuses a hook that reads one
  (its strips keep none). The live view, the atlas (thumbnails, the method sheet), exports, the
  assembler and the farm (the session's `ColoringSpec`) color through it; the kept colored picture
  (2026-11-21's idle fix) adds the hook's key to its signature. The app: `HookState` (load, a
  watcher thread on the file's time and length, the last hook that built kept on an error),
  `--coloring-hook FILE` / `--hook-params`, view format 5 (`coloring_hook=`, one escaped line, and
  `coloring_hook_params=`), the session keeps the file's path (a farm job never does), Color ▸
  Custom coloring… (`ui::color_hook_dialog`: the status, the error, sliders for the parameters a
  hook names or calls, Open, Examples, Save as, Turn off, the guide), a line under the method in
  the panel, 31 strings in 15 languages, `COLORING-HOOKS.md` (shipped beside the program).
  ⭐`palette_map` maps by the METHOD's rate: under Smooth, palettes per iteration, so a value from
  0 to 1 hardly moves; `palette_offset()` lets a hook map such a value at a rate of its own (found
  by the self-test's fringe and stripe checks, which compared a hook under Smooth with the method
  at its own rate). Tests: self-test group `hook` (160x90 at the tour's point: the Smooth example
  is the Smooth method bit for bit at 1e10x df32 and 1e32x floatexp, against a CONTROL that differs
  on over a third of the channels; the fringe example is the Fringe method bit for bit; a hook
  reading `l.stripe` under Smooth is the Stripe method bit for bit; a view carries the hook, a
  broken one is refused and said, a view naming none turns it off); `--coloring-matrix --quick`
  with an identity hook (`return l.color;`) draws every cell of all 9 views as without one, pixel
  for pixel (two runs without a hook differ only in the "slower" flags); `--uitest` steps
  `color-hook-*` (the Smooth example is the view's Smooth to the level with no pass; the fringe
  example another picture, no pass, two sliders; a broken save keeps the fringe and says so; Turn
  off gives back the first picture); unit tests for the module, parameters, statistics, the calls
  a hook makes and line ends. **Done when** is met: C2's transfer functions run as the
  `transfer-curves.wgsl` example.

---

## 5. Phase C: color-pass methods

All need B4 for persistence; their data already exists. Each: shader branch or `ColorU` fields,
UI rows, `.fdn`/farm/CLI through B4, B1 cells, a selftest appearance check, uitest screen.

| Id  | Method                                                         | Notes                                                                                                                                                                                                              | Size |
| --- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| C1  | Interior color for every palette                               | `interior_col` exists in `ColorU`; Binary/Duotone already have a picker (`ui/panels.rs:313-330`)                                                                                                                   | S    |
| C2  | Transfer functions, wrap modes, banding step                   | sqrt, cbrt, fourth root, square, log, log-log, atan; repeat, clamp, mirror; step count. Match KF/Mandel Machine names. Live normalization and fit range must apply before the transfer                             | M    |
| C3  | DE darkening, DE transfer curves, edge anti-aliasing           | Chéritat's blend `t = d/(thickness·px)`; needs A9 for pixel units                                                                                                                                                  | M    |
| C4  | Smooth outside, trap inside                                    | under the trap method color escaped pixels by μ; interior palette from B5; prototype worked                                                                                                                        | S    |
| C5  | Lighting: specular, light color, strength, DE-scaled steepness | Relief is already the elevation; add Blinn-Phong on the stored normal with a steepness from the DE                                                                                                                 | M    |
| C6  | Histogram and rank-order coloring with a held CDF              | the live fine histogram exists (`wgsl:994-999`); the offline `--normalize` path and tours still use min/max                                                                                                        | M    |
| C7  | OKLab blending                                                 | the OKLab inverse exists since 2026-11-20 (`fractadyne_color::adjust`, the palette's brightness, contrast and saturation); a new blend-space id outside GIMP's `.ggr` set, so `.ggr` export must convert or refuse | M    |
| C8  | Palette anti-aliasing in the UI, DE-sized                      | exists behind `FRACTADYNE_PALETTE_AA`; prototype 2.9× less aliasing at the default density                                                                                                                         | S    |
| C9  | Rainbow fringe and DE-lightness OKLCh mapping                  | hue from the normal's azimuth, lightness from the DE; prior art zoomasm                                                                                                                                            | S    |
| C10 | Level-of-detail equipotential grid                             | equipotentials only (rays wait for D1); width from \|∇μ\| = 1/(d·ln p); needs A9; prototype held 1.1–1.5 px at eight depths                                                                                        | M    |
| C11 | Linked dual-view palettes                                      | the Julia count at z = c is the Mandelbrot count minus 1: a +1 offset and a shared normalization window                                                                                                            | S    |

Order: C1, C4, C8, C9, C11 (smallest), then C2, C3, C10, then C5, C6, C7. (2026-11-20: B9 and B10,
the prototyping aids, come before C2.)

**C6c, done 2026-11-23** (branch `feat/color-c6c-trap-equalize`): Equalize colors for the orbit
trap's fitted values. The shader already equalized whatever value a method colors by
(`coord_under`'s early branch), so no GPU shader change: the trap needed its own distribution. The
GPU's trap-value histogram (`CTR_TRAP_HIST`, buckets of 1/16 from −8 on the 4x4 grid, the inside
counted) gives it (`fractadyne_gpu::trap_quantiles`, linear inside a bucket, its ends the outer
edges of the lowest and highest buckets in use), published with the trap's window and just before
it (`TrapDistSink`, `MandelbrotParams::trap_dist_out`). Prototype first (scratchpad `c6c/`, four
views: the seahorse at 20x with the point and cross traps, the home view, the Multibrot 7 view at
21,000x the histogram was built for): the remap from the histogram within 0.032 of a palette sweep
of every pixel's exact one, 0.0035 on average; the fullest of 16 colors 6.3 to 7.6% equalized
against 9.3 to 20.6% fitted. The live view holds it as the escape count's is held (`trap_eq_fed`,
`trap_eq_shown`), fed under the trap window's own decision (`trap_dist_feed`: taken with a window
taken, kept with one kept, so a held window's colors are decided too) and glided with the window,
jumping when the window takes another picture outright (`norm_glide_is_reacquire`);
`norm_map_view` equalizes the trap's map by it (`equalized_map` now takes Smooth and the trap). The
average's signature and `palette_moving` read the distribution that colors the frame
(`eq_dists`): the trap's under the trap, as `accum_windows` picks the windows. The slider applies
to the trap once "Always fit range" fits its values (its only fit), grayed otherwise with that
reason (`panel-equalize-trap-off-hover`; the method tooltip names the trap; 15 languages, 14
drafts); the `equalize` field shows for the trap. Inside's own fitted window (C4) is not equalized.
**The research's "detail at the high end" needs nothing more:** rank order (each pixel its exact
share) is said to keep more of it than histogram coloring, but Equalize's held distribution is
continuous, not binned, and over the top fifth of the window, where the counts are sparse, its
remap is within 0.005 of a sweep of exact rank order on the six C6 views from 1x to 9.3e78x, both
an export's (exact quantiles) and the live view's (the fine histogram), its neighbor-to-neighbor
detail there 95 to 103% of rank order's. (The control, whole-iteration bins with the smooth count
inside, came out equal too: the flat high end the research describes comes from bins coarser than
these or from integer counts, neither of which Equalize uses.) A core test holds it: the remap is
rank order at the high end within a thousandth of the picture. Tests: gpu `trap_quantiles` (its
ends, its shares, under 16 samples nothing); `trap_dist_feed`; core rank order at the high end.
Self-test `trap-equalize` (the seahorse at 20x, point and cross, one render's trap lane and the
GPU's histogram of it: the remap from the histogram within 0.015 of a sweep of the exact, 0.006 on
average; the equalized colors against the CPU's over the trap lane, linear and sqrt, shares 0.5 and
1: 0.00% apart, controls 98 to 100%; the fullest of 16 colors 6.6 and 6.8% equalized, 19.5 and
12.2% fitted); uitest `trap-fit` (the equalize step's view under the trap, fitted, no table) and
`equalize-trap` (75%: 63.6 levels from it, no pass, a table on the drawn map, the trap's
distribution held).

**C6b, done 2026-11-23** (branch `feat/color-c6b-tours`): Equalize colors in tours and zoom
videos, each frame equalized by distributions measured along the way and blended to its time or
depth, never by its own (a distribution measured frame by frame would flicker). **Tours:** each
normalize anchor (`NormRange::Anchor`, the keyframe's view at 480x270) keeps its frame's
distribution (`buffer_quantiles`) with its range, and a frame takes the blend of the two around
its time at the range's own weights, knot by knot (`norm_anchor_eq`; `quantiles_zip`), through
`NormRange::Fixed(range, distribution)`; the legacy EMA fallback eases the distribution as it eases
the range (it equalized its first frame only). The anchor file is version 2: each anchor's
distribution exactly, an `f32`'s bits in hex a knot (~2.4 KB an anchor; the file's cap and a farm
bundle's anchors 8 MiB, within the bundle's 16); a version-1 file still reads and a tour that
equalizes refuses it, naming why. The frame loop's setup is `enter_tour_frame`, shared with the
self-test's rebuild. **Zoom videos:** a strip's 8x8 blocks keep 8 values each (`BLOCK_RANKS`) at
mid-ranks BY AREA (each texel weighted by its row's radius squared, relative to the block's center
row), only when the video equalizes; a frame's distribution (`frame_quantiles`) is those values,
each block weighted by its escaped texels' area in the frame, from the blocks `frame_range` reads
(`frame_blocks`; `quantiles_of_weighted`, the midpoint rule). Prototype first (the seahorse dive to
2^20 at 640x360, 41 depths, scratchpad `c6b/`): the remap against the frame's own exact
distribution was 0.30 of a sweep off from the blocks' means alone, 0.085 from the median, 0.040 from
4 values, 0.017 from 8, 0.004 from every texel (the frame's geometry as the blocks take it, so the
loss is the summary's); by area, a frame's blocks' texels 0.52 to 0.72% of the area off against 0.82
to 0.96% counted alike (unit test, a 96x54 map). A strip the frame holds whole (its first block
row within the frame's half height) is read once from its own distribution (`WholeStrip`, sorted
when the strip is summarized; its blocks all scale alike with the depth), so only the strips
across the frame's edge are read block by block: a reading 44 ms to 4.8 ms at 640x360, the same
numbers. Distributions are anchored every quarter octave (`EQ_ANCHOR_STEP`; `NormAnchors<T>`,
generic over what it blends, the ranges still every octave): an octave apart, the fullest of 16
colors halfway between was 11.6% of the frame against 6.3% at the anchors and by the frame's own
distribution; a quarter apart, 6.5 to 7.3% against 6.3 to 6.9%. `apply_video_eq` equalizes the map
and, through the linear-to-log dissolve, the palette fade's form (its own table); `--assemble-at`
frames take their own distribution. Re-assembling an equalized video from its kept strips matches
the one-step render within 3 levels on under 0.1% of a frame's pixels: the strip file keeps a count
as its whole iterations plus the fraction, whose sum can differ from the render's count in the last
bit, which the equalized map's steep stretches show and the fitted map's do not (the same
reassembly twice: identical). Tests: core `quantiles_of_weighted`, `quantiles_zip`; the anchor
file's distributions round trip bit for bit, version 1 reads, damage refused; `norm_anchor_eq` at
the range's weights, its ends the range's, a shard's frames as the whole tour's; a block's ranks,
by area; a frame's distribution against its blocks' texels (0.8%) and its own (4%, a third of the
96x54 frame's area in blocks across its edge); a strip read whole is its blocks; the anchors blend a
quarter octave apart. Self-test `tour-equalize` (a 7-frame tour, Equalize 100%: the anchor file
version 2 with both distributions; from it every frame identical, frames 2..5 alone identical; the
middle frame rebuilt through `enter_tour_frame` with the blend 0 bytes apart, with either
keyframe's distribution or none 17% of its pixels apart; Equalize off 33.7 levels away) and
`video-equalize` (the reading within 0.016 of a sweep of each of 41 frames' own, 0.0053 on average,
the blocks' means 0.284; frames between distribution anchors under the video's map, linear and log:
0.00% apart from the CPU's colors, the control 96 to 98%, the fullest of 16 colors 6.3 to 7.3%
equalized, 13 to 30% fitted). Looked at: a 640x360 tour from 1x to 3e11 and a zoom video to 2^20,
Equalize 75% against off (the largest frame-to-frame step 1.35 and 1.12 times its neighbors', off
1.43 and 1.03: no flicker; the equalized video's assembly 1.6 s against 1.4 s for 301 frames). Left
for C6c: equalizing the orbit trap's fitted values (`CTR_TRAP_HIST`) and the research's rank-order
"detail at the high end".

**C7, done 2026-11-23** (branch `feat/color-c7-oklab`): Blend in OKLab, a checkbox under the
palette's Saturation: every palette that colors a picture is baked with its RGB segments blended in
OKLab (`Gradient::bake_oklab`, through `bake_palette`), lightness, chroma and hue moving along the
straight line between a segment's ends there; a color on that line outside the sRGB gamut keeps its
lightness and hue and gives up chroma (`adjust::in_gamut`, the palette adjustment's fit). A
palette-wide switch rather than the row's new per-segment `Space`: it reaches all 190 presets and
the saved gradients, not only a custom one, and leaves the gradient model GIMP's, so `.ggr` export
converts and refuses nothing (a per-segment OKLab space stays possible later). HSV segments, flat
bands, the alpha and the fetch mode stay as `bake` has them. Prototype first (scratchpad `c7/`,
every preset baked both ways): the change is small on most presets (median mean ΔE_OK 0.004; the
dense-stop ones 0) and large on a few (Grayscale 0.083, Rave 0.030, Ember 0.026), where the sRGB
blend's lightness strays up to 0.12 from the line; 39 presets have entries outside the gamut, their
chroma kept at 0.82 or more. ⚠Plain OKLab, as CSS `color-mix(in oklab)` and Photoshop's perceptual
gradients use: its lightness runs darker than CIELAB's near black, so a ramp out of black stays dark
longer and a gray ramp's middle is darker (renders at the seahorse valley, off against on: Grayscale
22.7 levels apart, Rave 12.4, Behzad 5.9, Nebula 3.4); Ottosson's toe-corrected lightness (Lr) is
the variant if that is unwanted. No GPU change: the table is baked on the CPU, and off it is the old
table bit for bit. `ColoringSpec.palette_oklab`, view key `palette_oklab`, `--palette-oklab`; Reset
coloring settings turns it off (its hover now lists it, and Equalize, which C6 left out, in all 15
languages); `palette_adjust_sig` hashes it (only when on), so a deep view's average restarts and the
overview map redraws. Tests: color `oklab_tests` (every preset on the OKLab line: lightness within
2e-3, hue within 0.02 rad, no more chroma than the line, the sRGB bake's lightness 0.12 off as the
control; red to green's middle at the ends' mean lightness, the sRGB one 0.08 or more darker; HSV,
bands and alpha untouched; the ends at the stops; an overshooting Bézier in range; a bake with the
blend sabotaged fails three of them); self-test `palette-oklab` (the request the app builds carries
`bake_oklab`'s table on and `bake`'s off, bit for bit; every escaped pixel of a 1e10x nebula export
0.00% from the OKLab table read at its count, the sRGB table 98% apart, max 29.8 levels);
`coloring-reset` and `color-sig` cover it; uitest `palette-oklab` (the palette-aa view: 5.9 levels,
no pass, an export follows the switch; en-XA 6.1, the text fits).

**C6, done 2026-11-23** (branch `feat/color-c6-equalize`): Equalize, a slider under Scale, 0% to
100%: histogram coloring mixed into the fitted map. Prototype first (scratchpad `c6/`, six views
from 1x to 9.3e78x, `--render-lanes`): the CDF from the GPU's existing fine histogram
(`CTR_NORM_HIST`, 16 buckets a doubling on the 4x4 grid) is the exact rank-order CDF within 0.013 of
a sweep on five views and 0.056 at the 9.3e78 minibrot, so rank order needs no sort; the pure
histogram spreads the palette evenly and speckles least (neighbor step p95 0.07–0.34 against the
fit's 0.14–1.0), and flattens the filaments by the set to one color, which a mix with the fitted
map keeps (75% looked best). So the share is the user's: the coordinate before the offset, x =
sweeps·u (u from 0 at the window's floor to 1 at its top under the Scale's curve), becomes
(1 − share)·x + share·sweeps·R(u), R(u) the share of the picture at or below the value at u, over
the share at or below the top (`fractadyne_core::coloring::eq_knots`), held as 257 knots at fixed u
(256 put it within 0.07 of a sweep of the exact map on all six views; 128 left 0.25), slope 1
outside [0, 1] so values past the window cycle at the fitted rate as before. The table lives in the
color uniform (`ColorU.eq`, `.eq_knots`, `.fade_eq_knots`: 64 rows a table, knot 256 is 1), one for
the frame and one for a dissolve; the shader's `map_equalized` is an early branch of both
`coord_under` and the hook's `palette_map`, each of which keeps its old expression (one shared
function broke B10's bit-for-bit Smooth-hook check on 159 of 57,600 channels, under 0.005 levels:
last-bit codegen), and an equalized map measures from its floor in every mode (a linear one is
rewritten about it, the same colors). The palette AA's footprint
takes the remap's slope (`equalized_rate`). Live, the distribution is held as a QUANTILE FUNCTION
(`Quantiles`, 257 knots, from `NormHist::quantiles`), which needs no base, so readings blend knot by
knot: fed under the window's own decision (`eq_feed`: adopted at rest, eased 0.3 while moving, held,
taken again when a hold breaks; a partial walk's reading only while nothing is held) and shown
through a glide with the window's time constant (`eq_glide`); `NormMap.eq` carries the table, so
the carried phase, the dissolve's jump test and the linked Julia pane (lo − 1) see it through
`NormMap::coord`. The average's map signature hashes the held distribution, `palette_moving` its
glide, `norm_user_sig` the share. A single `--normalize` export takes the frame's own exact
distribution (`buffer_quantiles`, up to 2M samples). `ColoringSpec.equalize`, view key `equalize`
(Smooth), `--equalize`, Reset coloring settings resets it. Tests: core `equalize_tests` (inverses,
quantiles, CDF, the table, the remap's slope, equal areas: the fullest of 16 colors under 1.25/16
equalized, above 1.5/16 fitted); `eq_feed_tests`; the GPU's knot packing and `NormHist::quantiles`;
self-test `equalize` (every escaped pixel of a 1e10x export against `equalized` over the count lane,
linear, sqrt and log at shares 0.5 and 1: 0.00% apart, max 0.00 levels, controls 99–100%; equal
areas on the GPU's own counts: 7.4% linear and 6.4% log equalized against 68.1% and 10.6% fitted);
uitest `equalize` (the palette-scale-linear view at 75%: 60.1 levels, no pass, a table on the drawn
map). Found on the way and fixed first (`fix/color-c2-map-twins`, 3533614b): C2's curves were read as
linear by the carried phase, the dissolve's jump test and the Julia link. Not done (C6b): tours and
the zoom video (a held distribution per time-keyed anchor, blended between anchors as quantile
functions, so a dive's colors do not flicker), equalizing the orbit trap's fitted values (its own
histogram, `CTR_TRAP_HIST`), and the research's rank-order "detail at the high end" beyond what the
mix gives.

**C5, done 2026-11-21** (branch `feat/color-c5-lighting`): the relief light's surface and a
highlight, Effects ▸ Relief lighting ▸ Slope from the distance, Steep within, Highlight, Shininess,
Highlight color. The relief shades the surface whose horizontal direction of steepest ascent is the
stored slope normal n (the direction of z / (dz/dc)); with a slope k the surface normal is (k·n, 1),
and the light, `light_angle` round and h = `light_height` up (the Relief slider read as the tan of
the light's elevation), is (l, h). The diffuse shade is their dot product scaled so a face turned to
the light is 1, (k·(n·l) + h) / (k + h); at k = 1 that is the classic relief (n·l + h) / (1 + h)
exactly, so the classic is one case of the model, bit-identical (goldens 31/31). From the distance
the slope is `steep_px` / d, d the pixel's distance from the set in output pixels (the mean log over
its texels that have one; flat where none does): 45 degrees `steep_px` from the set, steeper nearer
and flat far away, so the shading gathers at the set's edges, the background stays evenly lit and it
looks the same at every depth. On that surface a Blinn-Phong highlight, (N·H)^shininess with the eye
straight above, added in the highlight's color and clamped; it peaks where the surface tilts halfway
toward the light, (90 degrees − elevation) / 2, at `relief_highlight_at` = `steep_px` / tan of that
from the set (22 px at 8 px and the default light). A surface of one slope at 45 degrees never tilts
that little at the default light (at most 0.2% at shininess 64), so the highlight is drawn only with
the slope from the distance, and its rows are grayed out without it, each with its reason on hover;
and only where a pixel has a distance (the inside and a pixel without one stay matte: the 3x3
normal lights the inside's edge pixels too). Prototyped first in NumPy on the lanes (B9): a low
shininess washed the flat background with the lobe's tail (0.94^24 = 0.22 at the default light), so
the default is 64 (about 2%); today's fixed-slope diffuse with the distance's highlight looked like
two different surfaces, so both use the one slope. `fractadyne_core::coloring::relief_slope`,
`relief_diffuse`, `relief_highlight`, `relief_highlight_at` are the CPU definitions. `ColorU`: a row
of the steepness (0 = the classic), the highlight's strength (0 without the steepness) and shininess,
a row of color; `ReliefLight` on `MandelbrotParams` and `ExportRequest`; a zoom video's window already
keeps every lane under relief lighting (`WindowTexels::All`, the distance with it). The app: `EffectsConfig.light_steep*`,
`light_highlight*`, `light_shininess`; `ColoringSpec` and view keys `light_steep`, `light_steep_px`
(8 px), `light_highlight` (0.5), `light_shininess` (64), `light_highlight_color` (white), five
field-table rows; `--light-steep`, `--light-steep-px`, `--light-highlight`, `--light-shininess`,
`--light-highlight-color`; 12 strings in 15 languages. Tests: core `relief_tests` (k = 1 is the
classic relief; the background is evenly lit from the distance; the highlight peaks at
`relief_highlight_at` and is 1 there, 2% on the flat, none facing away, at most 0.2% on a 45-degree
surface); self-test group `relief`: the classic relief and three slopes and highlights against the
CPU definitions applied to the export without the light, 0.00% apart (max 0.00 levels), controls
6.7-93.8% (on 16-px tiles, the pixels beside a tile's edge left out: the 3x3 normal is clamped to
its tile there, an export seam that predates this, TODO.md); where the highlight sits on the
overview at ss 1 and ss 2, 31.9 and 31.9 px (the brightening-weighted rim, beyond the 22.1-px peak
as the lobe trails outward), 16 px 1.74 times as far (the control); the zoom video window check
gains the slope from the distance (11 colorings, bit-identical); `--uitest` relief-classic,
relief-steep (11.7 levels, no pass), relief-panel. Sabotaged (the light vector unnormalized; the slope
read per texel, not per output pixel): the highlight cases 5.6% apart, the rim at 22.5 px at ss 1 and
11.3 at ss 2, both red. The color pass costs the same: 0.9 ms for a 1920x1080 ss 2 export on the RTX
3080, main and the branch, classic or with the slope and highlight (5 rounds interleaved).

**C10, done 2026-11-21** (branch `feat/color-c10-grid`): equipotential lines, Effects ▸
Equipotential lines; the equipotentials only, the rays waiting for D1 (an angle under every
method). `fractadyne_core::coloring::grid_weight` and `grid_cover` are the CPU definitions: a texel
d output pixels from the set is d · ln p pixels from the level one count away (|∇μ| = 1/(d · ln p),
the stored distance being G/|∇G|), so it draws the lines at the multiples of 1/L, L the power of two
that puts them `spacing` to twice that apart there, and fades in the next level's extra lines with
the fraction of the level (the finer set holds the coarser one, so nothing pops). A line's coverage
is the exact box filter of the line over the tap (`grid_cover`: over one line it adds up to the
width whatever the tap), each texel shaded before a pixel's texels are averaged (`grid_shaded`
around `shade_aa`, inside `edge_shaded`), the tap `tap_px` = a texel in output pixels × the
thumbnail stride × progressive supersampling's share (`aa_scale`); so a line keeps its width at
every anti-aliasing level, and a coloring hook's colors take the lines too. Faded out within 2 px of
the set (`GRID_SET_FADE`), and where μ's own f32 step, |μ| · 2^-23 of a count, reaches a quarter to
one output pixel (`GRID_PRECISION_FADE`): the count is stored as an f32 `iter + 1 − ν`, so far from
the set at a high count a line would move in whole-pixel steps (measured: past 2^17 counts with a
distance of hundreds of pixels; a deep minibrot's smooth surroundings lose their lines there). `ColorU`:
a row of on, spacing, width and strength, a row of color; `GridLines` on `MandelbrotParams` and
`ExportRequest`; a zoom video's window keeps the distance while they are on
(`WindowTexels::for_request`). The app: `EffectsConfig.grid*`; `ColoringSpec` `equipotentials`,
`equipotential_spacing` (16 px), `equipotential_width` (1.5 px), `equipotential_strength` (0.6),
`equipotential_color` (black); view keys of the same names (five field-table rows);
`--equipotentials`, `--equipotential-spacing`, `--equipotential-width`, `--equipotential-strength`,
`--equipotential-color`; the Effects rows (Spacing 4–64 px and Width 0.5–8 px, log sliders;
Strength; Color), 9 strings in 15 languages, and the Effects note for a family without a distance
estimate names them. The farm checks the new values. Tests: core `grid_tests` (a line's coverage
adds up to its width at every tap; the lines cover half to all of width/spacing at every scale from
a tenth of the spacing to ten thousand times it, whole-count lines from 0.1 to 5 times it as the
control; the fades); self-test group `equipotentials`: three cases against `grid_weight` of the
count and distance lanes mixed into the export without the lines, 0.00% apart (max 0.00 levels)
against controls 6–33% apart; the width in output pixels, the mean darkening 0.0290 at ss 1 and
ss 2 (0.1% apart), twice the width 0.0582 (the control); the spacing at three depths from the GPU
picture's own coverage, 1.08, 0.91 and 0.98 of width/spacing at the overview, 1e10x and 1e30x,
whole-count lines 0.86, 2.50 and 2.00 (the control); the zoom video window check gains the lines
(10 colorings, bit-identical). SABOTAGED (the window not told; the shader a level too fine): the
definition 16.9% apart (max 148 levels), the spacing 2.18/2.04/2.10, the window 35,312 pixels, all
red, the width green (it reads the mean, which a level does not move). `--uitest`
`equipotentials-off`, `equipotentials` (5.1 levels, no pass), `equipotentials-panel` (the rows).
⛔FOUND while building it (TODO.md, open bugs): the distance estimate is far too large near deep
minibrots past about 1e77x (4.04 px against a true 4.6e-5 px at the 9.3e78 minibrot's path, exact
at 1e70), so every distance coloring is wrong there; not fixed here. Not done: the rays (D1), a
frame-relative count to keep μ's fraction past 2^20 counts, and the plan's 2·area/perimeter width
measure (the mean darkening stands in for it).

**C3, done 2026-11-21** (branch `feat/color-c3-edges`): edge shading, Effects ▸ Edge shading.
`fractadyne_core::coloring::EdgeCurve` (linear, sqrt, square, smooth, hard; GPU numbers the list's
order) and `edge_weight`, `strength · (1 − f(min(d / width, 1)))`, are the CPU definitions. The
color pass shades each TEXEL before a pixel's texels are averaged (`edge_shaded` around `shade_aa`
in `fs_color`), so the line is anti-aliased with the rest of the picture and a coloring hook's
colors are shaded too; the distance is A9's per output pixel (`de_px_shift`); interior texels and
those with no distance estimate keep their color. Toward the inside's color (`EDGE_INSIDE`) it is
Chéritat's blend, the set's edge smoothed by its distance: the plan's "edge anti-aliasing", which
needs no supersampling. `ColorU`: the mode and the curve in the C2 row's pad words, a row of width
and strength, a row of color; `EdgeShade` on `MandelbrotParams` and `ExportRequest`; a zoom video's
window keeps the distance while the shading is on (`WindowTexels::for_request`). The app:
`EffectsConfig.edge*`; `ColoringSpec` `edge`, `edge_inside`, `edge_width` (2 px), `edge_strength`
(1), `edge_curve`, `edge_color` (black); view keys of the same names (six field-table rows);
`--edge`, `--edge-inside`, `--edge-width`, `--edge-strength`, `--edge-curve`, `--edge-color`; the
Effects rows (Width, a log slider 0.25–32 px; Strength; Curve; Color with "Inside color" beside it),
16 strings in 15 languages, and the Effects note for a family without a distance estimate names
it (a new id, `panel-effects-no-de`, translated where the old one was English only); the farm
checks the width, strength, curve and color. Tests: core `edge_tests`; self-test group `edges` (the
tour's point at 1e10x, 160x90, ss 1, point sampled): every curve at 4 px toward black, a
half-strength blue at 3 px and the inside's color at 1 px, each against `edge_weight` of the view's
distance lane mixed into the same export without the shading, all 0.00% apart (max 0.00 levels)
against controls 26–51% apart; the width in output pixels, the frame's mean darkening 0.2566 at
ss 1 and 0.2564 at ss 2 (0.1% apart), twice the width 18% apart (the control: the filaments are
dense there, so a first limit of 30% was not one this view can give); the zoom video window check
gains the shading under a point-sampled Smooth and under Distance (9 colorings, bit-identical;
SABOTAGED, the window not told, it goes red: 42,347 pixels); `--uitest` `edge-shade-off`,
`edge-shade` (toward white, 26.2 levels, no pass), `edge-shade-inside` (44.9 levels, no pass) and
`edge-shade-panel` (the rows, scrolled into view by a test-only flag). ⭐The `color-hook-*` steps
(B10) now set "Always fit range" off: they inherited it from `julia-linked-fit`, whose fit at the
home view engages or not by timing (see C2), and failed a comparison of two identical colorings
(4.2 levels in a full walk, 39.8 in a subset) once the walk's timing moved. Full self-test 590/590,
goldens 31/31; `--uitest` 169 steps 164/5/0. Not done: more curves (tanh, a power γ), an invert,
the distance's histogram, and the plan's 2·area/perimeter width measure (the mean darkening stands
in for it).

**C2, done 2026-11-21** (branch `feat/color-c2-transfers`): `fractadyne_core::coloring::Transfer`
(linear, sqrt, cbrt, root4, log, loglog, square; `apply` and `slope` are the CPU definitions) and
`Wrap` (repeat, mirror, clamp) with `wrap_coord`. The map's curve rides the existing `norm_mode`
(fixed GPU numbers: 0 linear and 1 log as before, 2–6 the others): the color pass takes v to
T(max(v − lo, 0)) (`transfer_of`), the palette anti-aliasing's footprint multiplies the rate by
`transfer_slope`, and the hook's `palette_map` follows it. Linear and log keep their expressions
bit for bit (goldens unchanged). A normalized map's rate is sweeps / T(span) (`curve_span`; log's
in f32 as it always was), so the window holds the same sweeps under every curve; a linear map
still takes the log form past `NORM_LOG_AUTO_RATIO`, a chosen curve never switches; the live map,
the export's `--normalize` and zoom-video assembly (whose dissolve goes to the chosen curve) all
build it the same way. Wrap and Steps are a new `ColorU` row: `stepped` cuts a cycle into
`steps` bands (each the color at its start); Mirror and Clamp read the palette held at its ends
(`palette_held`: a turn or an end is the last color, not the first) and box-filter over the
folded palette (`palette_psum_folded`: Mirror's period 2n holds the palette twice, Clamp extends
the end colors), so the anti-aliasing stays exact. The app: `ColoringConfig` holds the curve,
wrap and steps; log has ONE form in a spec and a view, the one older builds write and read (`log_palette` /
`log_scale=1`, `transfer` linear), the other curves `transfer=key` (`transfer_of_spec` reads
either; the full self-test's view round trip caught a first version that wrote log both ways); view keys
`transfer`, `wrap`, `steps`; `--transfer`, `--wrap`, `--steps` (`--log-palette` is `--transfer
log`); the panel's Scale list where the log checkbox was (a submenu in the Color menu), Wrap and
Steps under Offset; 18 strings in 15 languages (the log checkbox's 3 gone). Reset coloring
settings resets the Scale (a normalization switch) and keeps Wrap and Steps (choices). Tests: CPU
definitions (0 at 0, rising, slopes against differences, the fold of every wrap); the normalized
window spans the same sweeps under every curve; self-test group `transfer` (the tour point at
1e10x, the frame's range fitted to 2.5 sweeps, every escaped pixel colored on the CPU from the
count lane through `Transfer::apply`, `wrap_coord` and the LUT as the shader reads it: all seven
curves and four wrap/steps cases 0.00% apart, max 0.00 levels, against controls 17–100% apart);
`--uitest` `palette-scale-linear`, `palette-scale` (square root recolors, 62 levels, no pass) and
`palette-wrap-steps` (mirror and 6 steps, 30 levels, no pass) at the Julia-link point (at the home
view no gradient reading lands in a step's time, so "Always fit range" never engaged: `drawn=None`
in the `palette` trace, and the first try read 0.0 levels). Not done: atan (a bounded curve needs
a scale of its own); curves without normalization (the Scale is grayed then, as the log was).

**C1, done 2026-11-13** (branch `feat/color-c1-inside-color`): `ColoringSpec.interior_color`
(display space, default the old near-black), the app's `interior_color`, a color button beside the
Inside row while the inside is solid and the palette is not Duotone or Binary (they keep their dark
color there, which their own swatch sets). A Life universe and an L-system keep the near-black as
their background (`family_interior_color`). View key `interior_color` (shows for a solid inside
outside Duotone and Binary), the reader's lists, `ViewColoring`, `TOURS.md`; the command line's
`--interior`, `--interior-palette` and `--interior-color` (B5's choices had none: A6's rule), each
fatal when unreadable and said when it changes no pixel. Tests: the round trips (a variant where it
shows and one under Duotone where it does not), the self-test's view case, the old session's
fields-since list; uitest `inside-color` (every pixel of the inside's core exactly the color, the
outside as it was, no pass). Found: egui's `color_edit_button_rgb` reads its floats as linear light,
so its swatch showed a display-space color lighter than the view (0.2 drawn as 124, not 51); the
inside color and Duotone's pair now use `color_swatch` (the gradient editor's swatch and picker,
split out of `color_field`).

**C4, done 2026-11-13** (branch `feat/color-c4-inside-fit`). Smooth outside with the trap inside was
already B5's (method Smooth, Inside: Orbit trap, an Inside palette, any shape). What the research
prototype had besides was the inside's stretch, and that is this step: "Fit to the inside's range"
(`interior_fit`) spreads the inside's palette over `INSIDE_FIT_CYCLES` (1.5) sweeps of the trap
values measured INSIDE the set, their 1st to 99th percentiles. The GPU counts a second trap-value
histogram over the interior exits only (`CTR_TRAP_HIST_IN`, `trap_hist_commit(.., inside)`) and
publishes its window (`inside_window_out`, dropped by a twin's `headless`); the app feeds and glides
it whenever the trap colors the inside, the fit on or not (`inside_window_drain`: a settled view runs
no pass when the fit is ticked, so a window taken only with it on never came), hashes it into the
average's signatures only while the fit colors the frame (`inside_windows`), and maps it
(`inside_fit_map`). ⭐**Decided once at rest**: no reading moves it there (the key is the escape
signature and the trap's shape). With the trap fit's 25% break, a `--shot` of a 1e30x view at 1,500
iterations restarted the supersampling for 119 s without converging: the inside's 99th percentile
read 8.24 and 9.36 by turns under the jitter. Decided once, it converges in 4.4 s. An export of the view takes the live window, so it matches the screen; an
offline render has none and keeps the fixed rate. The trap method's own inside takes the Trap shading
under a fit (`for_view`'s `own_colors`). View key `interior_fit`, `--interior-fit`. Tests: the map
(unit), the layout and the shader's six commits (gpu), the round trips; uitest `inside-fit` at home
(the core's spread 50.9 against 2.7, the window 1.53..5.80 as the prototype measured, no pass, an
export over the core 1.26 from the screen against 41.0 unfitted). The supersampling runs only past
2^33 and never under a harness, so `--shot` of the 1e30x view with an inside (700 iterations,
4x AA) asks it: fit on and off each converge in one run (3.5 s), 1.49% of the panel differing.

**C8, done 2026-11-13** (branch `feat/color-c8-palette-aa`). The box filter (`palette_box`) was there
behind `FRACTADYNE_PALETTE_AA`, its footprint the palette coordinates of the next pixel right and
below. C8 sizes it from the distance estimate where the Smooth count has one: the stored DE is
G/|∇G|, so |∇μ| = 1/(d·ln p) with d in output pixels (`de_px_shift`), and the footprint is
|dt/dμ|/(d·ln p), dt/dμ the map's cycle (cycle/(μ−lo+1) under the log map). In the shader that is
`de_footprint`, for the dissolve's palette map too; `ColorU.aa_ln_p` is a new row (ln of
`formula::power` where `caps().distance_estimate`, else 0, which keeps the neighbors' footprint).
Unlike the neighbors' footprint it does not reach across to the next pixel, which at a boundary
can be another band of the field. `PaletteAa { Off, Neighbors, Distance }`; the panel's "Anti-alias
the palette" under Coloring (`ColoringSpec.palette_aa`, view key `palette_aa`, `--palette-aa`) is
Distance, off by default (the classic look; no golden moves). `FRACTADYNE_PALETTE_AA` stays as a
developer's override (`distance`, `neighbors`, `off`). The supersampling's signature hashes the mode.
Measured in a scratch study (800x500, Ember, mean absolute linear error against 8x8 samples, at the
default density and at Cycle 1.0): the overview at 2x, point sampled 0.0065 and 0.0081, neighbors
0.0046 and 0.0042, distance 0.0033 and 0.0026; the seahorse valley at 800x, 0.0465 and 0.0523, 0.0204
and 0.0166, 0.0141 and 0.0108; a view at 61x, 0.0253 and 0.0298, 0.0127 and 0.0102, 0.0086 and 0.0067.
Distance is 2.0–4.8× under point sampling and about 1.5× under neighbors, and keeps filaments the
neighbors' footprint flattens. Tests: the mode's word and the log base for every formula (gpu
unit), the round trips, the self-test's view case; self-test `palette-aa` (400x250 at the seahorse
valley: point sampled 0.065, neighbors 0.021, distance 0.014); uitest `palette-aa` (the view changes
by 3.96 with no pass; an export of it is 4.52 from 8x8 samples, 14.02 point sampled). Found: with
"Normalize deep colors" on, the uitest's control was captured while the window still glided after
the jump to the view, and the background's change passed for the anti-aliasing's; the two steps
fix the map. Not done: a thumbnail (the method sheet, the palette browser) sizes the footprint for
the panel's pixels, as it does its distance colors, so at its smaller size it keeps some aliasing.

**C8 on by default, 2026-11-13** (user; branch `feat/color-c8-aa-default`). Measured first, every
method and supersampling, against a reference of 32x32 samples a pixel (an 8x8 render at 4x the
size, box-averaged in linear light: `--ss` stops at 8, and the 8x8 frame is itself 0.007 off by the
seahorse valley). The other methods, which take the neighbors' footprint, gain or hold (Decomposition
0.083 → 0.044) with no seam lines (the 99.9th percentile falls too). Supersampling did not: the
footprint was the whole pixel's on every tap, so a 4x frame was filtered twice, 0.0133 against 0.0106
point sampled. A tap now takes its own share (a texel, 2^-de_px_shift of an output pixel, and
progressive supersampling's sample k 1/√(k+1) of that: `ColorU.aa_scale`, `MandelbrotParams` and
`ExportRequest.aa_sample`, the worker's samples too). That was not enough: the linear footprint
stayed near 0.013 from 1 sample a pixel to 16, because a tap whose center is near a filament spans
many cycles and takes the palette's mean, flattening the decorations' beads, and in the decorations
"near a filament" does not get rarer as the taps shrink. log_p(1 + s/d), what μ does across one
boundary, fixed the high counts but lost the gain at one sample (0.040 against 0.014): a whole pixel
there does hold many filaments. So the shader filters a tap only when it is at least half an output
pixel across (`AA_MIN_TAP`): ss 1 and 2, and at ss 1 progressive supersampling's first four samples.
Seahorse valley, point / anti-aliased: ss 1 0.047 / 0.014, ss 2 0.022 / 0.015, ss 3 and up identical;
the overview and the 61x view the same pattern. `ColoringSpec.palette_aa` defaults to true (a
session or tour from before it reads true; a view that states its coloring and leaves the key out
resets to on; off writes `palette_aa=0`); `--no-palette-aa`.

**C9, done 2026-11-20** (branch `feat/color-c9-fringe`, merged `20e2fff5`). A method of its own, "Fringe" under the
Distance heading (`ColorMethod::Fringe`, key `fringe`; the main lane only, a recolor wherever there
is a distance estimate). Its palette coordinate is the slope normal's direction in turns,
atan2(n.y, n.x)/2π, times a WHOLE number of sweeps (`fringe_sweeps`: Cycle·4 rounded, 1 to 4, so a
turn closes with no seam) plus Offset; the palette color there is then set to the OKLab lightness
0.12 + 0.78·√clamp(d / 1 px) (d the distance in output pixels), its hue and chroma kept and the
chroma bisected down until it fits the gamut (`with_lightness` in the shader; its CPU twin
`fractadyne_color::adjust::with_lightness`). The prototype's rainbow fringe fixed the hues; here the
palette gives them, so a palette of many hues gives the rainbow (the browser's `rainbow` tag: Unity,
Candy, Holi, ...) and every other palette, the browser's thumbnails and Brightness, Contrast and
Saturation apply as to any method. The palette anti-aliasing's neighbor footprint takes the step the
short way round the turn's seam (`coord_step`); without it every seam pixel averaged whole sweeps
into a gray ray. Prior art: zoomasm's `rainbow-fringe.glsl` (AGPL; written from its one-line
description, never read). Tests: `with_lightness` unit tests (the lightness exact and the hue kept,
the chroma given way out of gamut; black and white gray); the core table's pins; self-test `fringe`
(the seahorse valley at 800x, Unity: every escaped pixel recomputed on the CPU from the raw lanes,
16,000 px, 99th percentile 0.09 levels, max 1.22; anti-vacuity: dark and light pixels, the whole
turn, 74 levels from Distance); the coloring matrix's new `fringe` cells (its supersampling check, as
Distance's); uitest `fringe-recolors` (the settled Distance view switched: no pass, a different
picture). Not done: the fringe's line width (1 px) and its lightness curve as settings; the
research's chroma from a third statistic.

**C11, done 2026-11-20** (branch `feat/color-c11-linked-julia`). The Julia count at z = c is the
set's count at c minus 1, exactly, in the app as in the prototype: `--render-iter`'s smooth count
read 16.902029 against 15.902029 at c = −0.75+0.2i and 24.1249 against 23.1249 at −0.1+0.9i, the
same at 1e3, 1e10 and 1e30 (direct, df32 and floatexp). So the link is the set's palette map one
iteration on (`NormMap::one_iteration_on`: linear, the offset gains a cycle; log, the floor drops by
one), in the color pass's uniforms alone: no shader change, no iteration, a recolor. Live, the Julia
pane takes the set's final map of the same frame (the set's pane draws first; `Perf::view_map`), its
window, glide and carried phase with it, and dissolves to it as to any map; an export, and a tour's
dual frame, takes the set's export map shifted (`export_map`). Smooth only (`julia_linked_for`): a
stripe, a trap, a distance or an angle is each plane's own. The average's signatures carry the link
and, linked, the set's window (`accum_norm_sig`); `palette_moving(1)` follows the set's.
`ColoringSpec.julia_linked`, view key `julia_linked` (shown under Smooth), `--julia-linked`; the
panel's "Link Julia colors to the set" under the log scale, in the dual view only, grayed off Smooth.
Color ▸ Reset coloring settings keeps it (a choice). Tests: `NormMap` unit tests (both modes, a value
v colors as v + 1 did; anti-vacuity); self-test `julia-link` (exports of both panes centered on c at
1e5x: linked 0 levels apart under the classic map and under fitted ranges 10..40 / 0..400, unlinked
39 and 102, the control); `coloring-reset` keeps the link; the view round trips; uitest
`julia-linked-off` (control, 39.3 levels), `julia-linked` (0.3) and `julia-linked-fit` (0.2; the
Julia map exactly the set's one iteration on), read off the screenshot at each pane's center, also in
`en-XA`. Not done: the research's relative-potential bands (log2(G_c(z)/G_c(c)), its Q9 (b)), which
need the critical value's potential as a uniform; and a pixel-level match away from z = c, which the
planes' different gradients (about 2.8× at the prototype's c) do not give.

**Tests specific to this phase**: CPU oracles for C2 transfers and C7 OKLab round trip
(sRGB → OKLab → sRGB within 1e-5); C3 and C10 line widths measured as 2·area/perimeter in B1 at
ss 1 and 2; C6 temporal stability over a zoom tour (frame-to-frame palette shift).

---

## 6. Phases D to G

### D. Escape-data methods (tier 2)

| Id  | Method                                                                                                                                             | Needs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Size                                         |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| D1  | Angle colorings for every method: phase strength (KF), one-step hard binary decomposition, rays for the C10 grid, distance + dwell + decomposition | B8 verdict; hard decomposition today is reachable only with Cycle 0.125, Offset 0 and a two-color "Hard bands" gradient (derived, not run)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | M                                            |
| D2  | Exact iteration count past 8.4M                                                                                                                    | `main` has no free lane (count, normal x and y, distance), so not as the zoom-video strips do (`strip.wgsl:66-75`): each count stored less a per-frame base (a multiple of 2^16 one to two steps under the frame's lowest count, measured by a quarter-size pass when the budget reaches 2^21), the palette map rewritten about the base in f64 on the CPU (a linear offset plus base · cycle modulo 2, a curve's or an equalized map's floor less the base). Stage 1 done 2026-11-27: exports, stills, tours, farms' frames and lanes; at a resolved 5.2M frame the steps of half an iteration in a gradient are gone. Stage 2 done 2026-11-28: the live view, its base from the counts it drew (sticky), taken only by a pass that rewrites the whole texture, every pass colored at its texture's base | M (L with the live view)                     |
| D3  | Interior period tint, optionally trap-shaded                                                                                                       | the exact-repeat check's cycle length into the free interior lanes of `main`; direct and df32 loops only; a Newton pass for deep perturbed interiors later                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | M                                            |
| D4  | Smooth convergence inside attracting basins (pauldelbrot's method, Fractal Forums, 2026-11-18)                                                     | Julia views first, a new Inside choice through the second LUT; see the notes below; prototype first                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | M for Julia views, L for the parameter plane |

**D4 notes (2026-11-19).** pauldelbrot posted how he colors the basin of an attracting cycle
smoothly: the integer part is the iterations until the orbit first lands within ε of a cycle point,
over the period p; the fraction is (log\|z − a\| − log r)/(log ε − log r), where r = ε·\|λ\| is
that disk's image p steps later and λ the cycle's multiplier. He finds p by Brent's method with a
tolerance μ much smaller than ε, keeps the whole orbit in an array, finds the first entry by binary
search, and against banding fixes one cycle member as the target: the farthest from the cycle's
barycenter, or better the one with the largest immediate basin. What it could be here:

1. **Julia views.** Every interior pixel of a Julia set with c inside the set converges to the same
   cycle, and the GPU already holds the view's critical orbit (`crit_at`, `crit_len`, since 0.3.0),
   which converges to it. The CPU finds the cycle once per view: p from the critical orbit's tail,
   the points by Newton on f^p(z) − z, the multiplier at each. The GPU then needs no array, no
   back-walk and no binary search: at the end of an interior pixel's loop, the count over p plus
   the log-ratio fraction from the known multiplier, into the interior lanes, colored by the
   inside's palette. The dual view's Julia panel gets it too.
2. **A seam-free variant of his consistency fix (untested).** With the derivative known at every
   cycle point, a distance measured near any member can be carried to one chosen member exactly,
   multiplying by the derivatives between them: the same as a disk around each member scaled to
   its own petal. The choice of member then shifts the value by a constant only, and since it is
   evaluated once, at the end, it holds where BLA skipped the iteration of first entry.
3. **An early stop.** Interior pixels in the floatexp loops run to the iteration limit (the
   exact-repeat check covers the direct and df32 loops only). Stopping within μ of the known cycle
   could cut deep Julia views' interior work; measure before claiming it, and only where the inside
   needs no statistic from the rest of the orbit.
4. **The parameter plane, later.** Each pixel has its own cycle: Brent with a tolerance per pixel,
   then Newton for the cycle and its multiplier (log\|λ\| as a sum of log\|f'\|, since periods near
   deep minibrots run to thousands). With D3 and G2.

Edges: at a component's center λ = 0 and the superattracting log-log formula applies; near its
boundary \|λ\| → 1 and convergence is too slow, so those pixels keep the plain inside color; a
parabolic c has no attracting cycle. Prototype in NumPy first, his array method against the
variant in 2, on Julia sets with c near the main cardioid's edge and in the period-3 and period-5
bulbs, looking for seams. A new GPU regime: a capped first run, PLUTO first.

**D4 as built (2026-11-28).** Julia views (point 1); the parameter plane (4) and the early stop (3)
since 2026-12-07 ("D4 point 4 as built" and "D4 point 3 as built", below).

- The cycle: `fractadyne_core::cycle::attracting_cycle(c, d, 200000, 256)` on the CPU, once per
  constant and degree (`basin_for`, cached), for the families the series approximation covers
  (z^d + c, Mandelbrot and Multibrot 3-8). The member measured against is the farthest from the
  cycle's barycenter. No cycle (the parameter plane, another family, a constant that attracts
  none) is a basin of period 0: every interior pixel then reads -1, the inside one color, never
  the trap distance the lane would otherwise hold (caught by the self-test and the walk).
- The count: at the first iteration within ε of that member, `n/p + frac`, linear
  `frac = (ln d - ln r)/(ln ε - ln r)` with `r = ε|λ|` and ε = 1e-3; where `|λ| < 1e-2` the
  superattracting form `1 - ln(ln d/ln ε)/ln degree` with ε = 1e-2. The count is the same at every
  later visit (a period on, `n/p` gains 1 and the fraction loses 1), so reading the first visit
  the GPU sees is exact under BLA skips: point 2's carried distance was not needed (the prototype
  measured it equal to the fixed member, 11-19).
- The GPU: two uniform rows (`basin_a`, `basin_k`, `fractadyne_gpu::basin_rows`), part of the
  iteration key; the check at the end of `aux_step`, its count advanced over BLA runs
  (`aux_fold_run`); the count in the trap lane of interior pixels, -1 where the orbit never came
  within ε. The inside's rate is `BASIN_CYCLE` 0.35 palettes a period, with the palette's offset.
- Into or out of Basins calculates, though both it and the trap's inside read the trap
  statistic: the lane's contents differ (the Inside list says so; the self-test checks the claim
  against the GPU's lanes).
- Checked: the self-test group `basins` (the GPU's count against the CPU's on the direct and df32
  paths, linear and superattracting, the parameter plane one color, the switch claim), the walk
  steps `basin-solid`, `basin`, `basin-plane`, and renders looked at to 1e70 (floatexp) on the
  rabbit's α point and on Multibrot 3 and 5.

**D4 point 3 as built (2026-12-07): the early stop.** Measured first, as the note asked (the rabbit's
Julia set at its α point, 1280x800, RTX 3080): about 70% of the frame inside at 1e20 (df32), 1e30 and
1e50 (floatexp), and the iterate time in proportion to the limit in both modes (1e20: 135, 630 and
7,260 ms at 5,000, 20,000 and 80,000 iterations; 1e30: 320, 1,183, 4,860): ⛔the exact-repeat check
never fires in a deep Julia view (the reference is no cycle), so the inside ran to the limit in df32
too, not only in floatexp. ⛔The first measurement was of an all-inside view: centered on the α point
of the DECIMAL constant, which the app's f64 constant moves by 1e-17 (`archive/2026-12-21/local/julia-deep-export-2026-12-07/`).

- `fractadyne_core::cycle::stop_radius`: a disk about the cycle's first point that the period's map
  sends into `q` times itself, `q` halfway between |λ| and 1, checked on 128 samples of its edge
  (the maximum modulus principle carries the disk; by the Schwarz lemma every orbit in it then closes
  in by `q` a period). From 1e-2, at most a quarter of the way to the nearest other cycle point,
  halved until the samples land. ⛔Not "into half of itself": past |λ| 0.5 no disk does (the first
  version found none at |λ| 0.97).
- The app sends it (`cycle_stop_for`, uniform row `cycle_stop` after the custom parameters) for a
  Julia view of the families the series approximation covers, where the inside needs nothing more
  from the orbit: one color (Solid, the method's own but the trap's) or the basins; not where the
  frame holds the trap but for the basins (a recolor preview could show it), not under a radius f32
  cannot resolve about the point (1e-5), and not with `CYCLE_STOP` 0.
- The shader (`cycle_stop_at`): in the single-pass df32 and floatexp loops and their chunk passes,
  after the bailout test: within the radius, inside (the chunk passes' `stopped`, as at the limit);
  with the basins, only once their count is read.
- Measured (stop / none, `gpu_iterate`, the views above, Solid): 1e20 13 / 136, 17 / 643, 46 / 7,382
  ms; 1e30 64 / 322, 66 / 1,205, 66 / 4,763; 1e50 93 / 339, 96 / 1,238, 99 / 4,938; under Basins
  x3.9 to x187; every picture the same pixel for pixel. Deep Mandelbrot views, where the stop is off,
  against main: 81.6 / 85.5 ms (df32), 12.7 / 13.1 (floatexp), no cost.
- Checked: the core test (every orbit from a grid over the disk settles, none escapes: the rabbit, a
  period-5 bulb's, |λ| 0.97 by the cardioid's edge); the self-test group `basins` (with the stop and
  without, the main lanes the same bit for bit and the steps executed 31 and 21 times fewer, df32 at
  1e20 and floatexp at 1e30).

**D4 point 4 as built (2026-12-07): the parameter plane's basins, from the multiplier.** The user
chose it from the prototype (2026-12-07, "1y";
`local/research_notes/Fractal coloring methods/prototype/planebasins/README.md`, sheets in its
`out/`). What the prototype found:

- The member to measure against must be the one whose immediate basin holds the critical point
  (the limit of `z_{mp}`): the Julia views' farthest-from-the-barycenter member flips inside a
  component and draws a seam through it, with speckle.
- The Julia rule's switch to the superattracting form below |λ| 0.01 is a hard-edged disk around
  every component's center on the plane, where λ varies per pixel; the linear form read at the
  first entry leaves a faint ring there; read at the latest visit above the precision floor it is
  seamless, but at a period-159 minibrot that reading is rounding noise (its last two readings
  agreed within 1e-3 for 2.7% of the pixels).
- ⭐**To leading order the count is a function of the multiplier alone**: in coordinates scaled to
  the component the return map near that member is `z^d + c'` about its fixed point (exactly, for
  the main cardioid) and the orbit starts at the critical point. The model's count from λ matched
  the exact count, rescaled: the main cardioid 4.7e-6 (median), periods 2 to 18 about 0.02, the
  period-159 minibrot 0.003. No second pass, no member, no orbit precision.

As built:

- `fractadyne_core::cycle::basin_model_count(λ, d)`, the CPU twin: in `u = e/a`,
  `u ← (λ/d)·u·Σ C(d,k)·u^(k−1)` from `u₀ = −1`, read with the first Koenigs term once
  `|u| < 1e-9·|1 − λ|` as `n + 1 + (ln|e_n| − ln ε)/(−ln|λ|)`; below |λ| 1e-12 the first step in
  closed form. Unit tests hold it to the count read off the orbits of `z^2 + c` and `z^3 + c` in
  the main component (1e-4), and the shader's stop (`1e-3·|1 − λ|`) to the deep one (2e-5 of the
  count, against 4.6e-4 without the Koenigs term).
- The GPU: `Basin::plane(d)` (`basin_for` on the plane, for the families the series approximation
  covers), basin rows `w` 2. It turns on D3's walk (`walks_period`: the `PERIOD_WALK` pipelines,
  the period lanes, the four-target chunk passes), which also sums arg λ and hands back
  (period, count) where a period frame gets (period, log2 |λ|); `period_aux` puts the count in the
  trap's lane, -1 where no period was found, and the color pass colors it as a Julia view's count.
  ⛔The Julia basins' per-step check and chunk state now test `w == 1`, not `!= 0`.
- Limits, D3's: the direct and df32 loops (no period past the floatexp switch: the inside keeps one
  color), a period found only where the orbit repeats within the iterations (the rim).
- ⚠A plane Basins frame still accumulates the trap (the Basins inside reads it, for the Julia
  views' check): unneeded work on the plane. Measured (RTX 3080, 1280x800 ss 1, `gpu_iterate`,
  median of three interleaved, warm), Solid / Period / Basins: the overview 12.3 / 13.1 / 14.5 ms,
  the period-2 bulb 17.1 / 17.1 / 22.1, 1000x by the main cardioid's edge (direct) 15.0 / 16.4 /
  19.6, the period-159 minibrot at 1e7 (df32) 487 / 470 / 522. The Period inside shaded by the
  trap, which accumulates the same statistic, took 21.4 and 20.8 ms where Basins took 24.4 and
  19.5: the trap is most of what Basins costs over Period. TODO, "Coloring plan follow-ups".
- Checked: the self-test group `basins`, 8 of 8, the plane's three checks new, each in the render
  mode it names (direct at 1x: 572 samples read in both, 0 off by more than 0.02 + 0.1%, the worst
  0.18 at a count near 279, counts 1.4 to 279; direct at 1000x by the main cardioid's edge, |λ|
  0.97: 6,400, 0 off, the worst 0.005, counts 170 to 205; df32 perturbation at the period-159
  minibrot at 1e7, 40,000 iterations: 1,045, 0 off, the worst 0.019, counts 1.4 to 97, 34 read by
  the CPU alone, 3%). ⛔At 1000x a parameter-plane export is still direct: the first version of the
  second case was named df32 and never took the perturbed walk. The walk's `basin-plane` (`basin-plane-inside-counted`: 133 of 77,120 pixels the
  solid inside color, against all of the inside, 6.9% of the frame, before); renders looked at:
  the overview, the period-2 bulb, its center (no disk, no ring), the period-159 minibrot at 1e7
  (df32), each as the prototype's model pictures.
- ⛔Seen while looking (not this change's): D3's walk returns a multiple of the period (4 or 6 in
  the period-2 bulb) for a few samples, 8 of 144,000 near the period-2 center at 160x, the same
  samples under the Period inside, which colors them as that period; under Basins their count is
  the multiple's (about half). TODO, "Coloring plan follow-ups".

(2026-12-06, `local/research_notes/Fractal coloring methods/prototype/period`: "yes with Point trap as
a second option", the rim accepted).

- An Inside choice, Period (key `period`): the interior palette at a step of 1 − 1/φ a period, turned
  by the inside's offset, so neighboring periods land far apart; its OKLab lightness shaded by the
  cycle's multiplier (0.25 + 0.75·√(1 − |λ|): light at a component's center, darker toward its edge)
  or by the trap (0.30 + 0.70 × v = −log2 of the trap's distance across the inside's measured window
  of trap values, else 0 to 8), `interior_period_strength` of the way (default 1, the prototype's).
  View keys `interior_period_shade` (multiplier, trap) and `interior_period_strength`; CLI
  `--interior period`, `--interior-period-shade`, `--interior-period-strength`.
- The period: the exact-repeat check ends a pixel at its first bit-for-bit repeat, and a walk from
  there (`period_walk_direct`, `period_walk_pert`; bit 3 of `tail_on`) finds the period, summing
  log2 |λ| on the way. ⛔The bit-exact length is the rounding cycle's, a multiple of the period for
  50 to 75% of the pixels (the prototype); it is only the walk's bound. ⛔A return counts only where
  the cycle attracts (|λ| < 1 over it), and in mode 0 only at the same phase of the reference with δz
  back within 1e-4 of its own size, never by the full z: a period-159 satellite's orbit shadows its
  parent's cycle and came back within 1e-4 after 53 steps (|λ| = 2.6) and after 106 (|λ| < 1) at 3e6x.
  Direct: back within 1e-4 of z, where |λ| < 1. The walk goes no further than the iterations left,
  so a pixel never takes more steps than the limit. Into an interior pixel's aux lanes: the stripe's
  the period (0 for none), the triangle's log2 |λ|; the trap's lane kept for the trap's shading.
- The paths: the single pass; an export's iteration windows through the four-target passes
  (`ExportRequest::period_chunks`) with the repeat check KEPT between passes, the high words of z
  (direct) or δz (mode 0) in the fourth target's free lanes (`chunk_exp_kept`): saved afresh in each
  pass, as before, mode 0's bit-exact cycles (100 to 5,400 steps there) were never found in a pass of
  1,000 and the inside came out one color. The live view iterates a Period frame whole
  (`period_iterates_whole`), as a frame with statistics. The tiled path (lanes, the corrected and the
  normalized exports) carries the aux plane for it (`Carry::reads_aux`) and does not chunk it. Zoom
  videos refuse it (strips keep no aux lanes).
- Where there is no period: the z^d + c family only (Mandelbrot, Multibrot 3 to 8); none past the
  df32 range (floatexp, from 1e28x: no repeat check); the rim, where an orbit repeats after the
  iteration limit; a Julia view has one period for its whole inside (the basins, D4, are its choice).
- Frames without Period: the same to the pixel (seven kinds: direct, mode 0, the trap inside, Stripe,
  the trap method, a Julia set's basins) and the same iterate time within the runs' spread (RTX 3080,
  1920x1080 ss 2, nine interleaved rounds: the overview 38.7 ms against main's 38.3, the seahorse
  147.3 against 149.2, a mode-0 minibrot 698.4 against 709.1). ⛔The three-target chunk passes, which
  every export's tiles run (one window a tile where it fits), carry NO period code: with the walk at
  their exits behind a runtime test, the seahorse took 4 to 5% longer (bisected over the branch's
  builds: 146.9 ms before the kept check, 153.3 after, main 146.4); the walk at a chunk exit and the
  kept check are behind CHUNK_AUX, the pipeline constant, and only the four-target passes, the ones a
  period frame runs, have them.
- ⛔Compiled into a period frame's pipelines alone, and IN A MODULE OF ITS OWN. Every pipeline cut
  from the fixed module carried the walk (a second copy of the step, every Multibrot family's
  perturbed step among them, at four exits), and each paid for it in its cold compile, after every
  update and for every new custom formula: the UI walk's step `formula-apply-async` (a z^4 formula
  compiled off the render thread, cold by its nonce) failed on both cards of the gate, 4.5 and 4.2 s
  against 1.8 and 1.9 s in the gate before it, and the self-test group `cycle-check` took 18.4 s cold
  against 15.6 s. The walk is
  behind a pipeline constant (`PERIOD_WALK`, `iter_constants`), set for a frame whose inside is
  colored by the period on the fixed module (`MandelbrotParams::period_walk`,
  `ExportRequest::period_walk`): the live pairs beside the trap tiers', the start-up worker building
  the base's; the export cache's iterate and chunk pipelines keyed by it. Behind the constant alone
  the driver still compiled the walk's functions, since a call named them (the z^4 formula 2.27 to
  2.41 s cold against 1.91 to 1.99 s on main, three rounds each, RTX 3080), so the four calls are in
  the walk's module alone (`renderer_wgsl_walk`): every other module, the custom formulas', the strips'
  and the gather's among them, has their lines blanked byte for byte (`renderer_wgsl`). After: the
  formula 1.89 to 2.51 s against main's 1.87 to 2.07 s over six rounds, one high reading among them.
- Also: the view writes the inside's palette under Basins and Period too (it did only under the
  trap: a Basins view reopened with the session's palette); the trap's rows, and the trap's phase
  animation, count the period's trap shading as drawing the trap (`inside_reads_trap`).
- Checked: the self-test group `period-inside` (7 checks: the GPU's period and |λ| against the CPU's
  in f64 on the direct path, 0 off of 2,288 Mandelbrot and 1,764 Multibrot 3 pixels, and df32, 0 off
  of 363 at a period-159 minibrot at 3e6x; a frame in iteration windows the single pass's to the
  texel, direct and df32; the switch claim; the trap shading's lanes); the walk steps `period-solid`,
  `period`, `period-trap` (the inside changed and varied, the outside not; the claim; an export of the
  view is the screen); core's `the_period_inside_shades_as_chosen_and_walks`. The group found the
  aux plane dropped by the lanes path, the long cycles lost in passes and the satellite's shadows.

**D1 as built (2026-11-29).** Angle phase, Binary decomposition and the rays, as the user chose from
the prototype (2026-11-28; `local/research_notes/Fractal coloring methods/prototype/angle`). The
classic look (distance, dwell and decomposition) is no setting of its own: Binary decomposition
with Edge shading (C3) and Steps (C2).

- The angle is the lane B8 made, `atan2 / 2π + 0.5` at escape, carried with any method when one of
  the three is on (`ColoringConfig::orbit_stats_with`). It is exactly 0 where a frame carries none,
  which no angle but one gives, so a texel without it (the picture on screen until the new frame
  lands, a tile not yet drawn, Newton, a strip) keeps its color.
- How fast the angle turns needs no lane: `|∇arg z_N| = ln|z_N| / d` exactly, ln|z_N| from the
  count's fraction, since ν = log_p log2|z_N| is within one of its floor at the escape radius
  (`AngleForm`; Multibrot 8's radius is 128). Checked against the angle's change to the next pixels
  in the GPU's lanes: the median ratio 1.0000 in seven frames (direct, df32 and floatexp, degrees
  2, 3 and 8, a Julia set, Phoenix).
- Angle phase adds `phase · arg/2π` to the palette position after the map. Its anti-aliasing
  footprint joins the count's as the sides of a right triangle (the two gradients are
  perpendicular). Binary decomposition takes `1 − strength · share` of the OKLab lightness, the
  share of a tap below the real axis box-filtered (`binary_below`).
- The rays: the lines a_N = i/K of band N's angle, K a power of a base b (2 for degrees 2, 4 and
  8, else the degree), so a ray goes on across the bands; spacing to b times that apart, the next
  level fading in (`ray_weight`). Powers are multiplied out (`ray_lines`), since a GPU's `exp` is
  a few rays off. They fade near the set, where the count's step shows, and where the angle's
  does. Below one ray a turn (near the set) the ray at angle 0 is drawn, faded by how much too
  dense it is.
- The corrector (its gather pass too) and the normalized export carry the final angle
  (`render_iter_tiled_aux`, `color_iter_aux_ss`), so Decomposition takes glitch correction as well.
  ⛔Not the normalized export: as merged, D1 let Decomposition in, and fitted to the range of the
  escape count its angle, 0 to 1, came out one flat color. The self-test's normalized check had
  only Smooth with Binary decomposition. Found 2026-11-29 from the user's question and refused
  again, as before D1, with a check that failed first. A normalized export that carries the angle
  does not split across cards. Zoom videos refused it (a strip keeps the angle, but assembly
  carried the main lane alone): since §11 item 4b they carry it ("D1 in zoom videos" below).
- Angle phase swamps most methods: at -1.5, Smooth, Distance, the orbit trap's outside and
  Decomposition look alike, so a method switch can look as if it did nothing (the user,
  2026-11-29). The switch itself is right: live, with the palette fitting off, Decomposition to
  Smooth is 0.00 levels from Smooth opened directly, at 0 and at -1.5 (the shots repeat exactly;
  the two methods are 22.1 and 13.9 apart). A line under the Angle phase slider says it is on
  while it is, and a click sets it to 0 (the user's choice; the walk's `angle-note-click` clicks
  it). It was under Method until 2026-12-09, above the slider, where it appeared mid-drag, moved
  the slider down and stopped the drag (the user; the walk's `angle-phase-drag`).
- Normalized exports, tours and zoom videos fit only Smooth (the user's choice, 2026-11-29),
  as the live view does: Distance and Fringe lost their colors too, which predates D1 by the
  code.
- **Cost, measured:** the color pass takes about 0.7 ms more with everything off: 2.4 against
  3.1 ms at the seahorse at 150x, 2.7 against 3.4 at the overview (3840x2160 at ss 2, RTX 3080, GPU
  timestamps, whole runs alternated against main with a nudged constant, 5 rounds). Each option on
  adds 0.7 ms more at the seahorse and 1.1 at the overview, all of them together no more; the
  iterate pass showed no clear change. Taking out one part at a time left it at 3.1; keeping one at
  a time, Phase's color and its footprint cost nothing (2.4), and Binary decomposition and the
  rays each cost the whole 0.7. It is the code and not the aux plane's fetch: with the angle read
  from a uniform it took 3.0. A fetch of the angle's own, made only when drawn, made it 3.7 and
  was taken out. The jumps would fit a step in the shader's register use, which is not shown.
- **The cost, fixed (2026-12-06, §11 item 1, `perf/color-angle-gate`):** Binary decomposition and
  the rays are compiled only into the color pipelines of frames that draw one (the shader's
  `ANGLE_LINES`; `fractadyne_gpu::angle_lines` asks it of the words the frame's uniforms carry), as
  the trap shapes are into the iterate pipelines. Measured again on main first (RTX 3080, 3840x2160
  at ss 2, five interleaved rounds): 3.1 ms at the seahorse and 3.5 at the overview; with the two
  cut out 2.5 and 2.9; behind the constant 2.7 and 2.7; main with a nudged constant 0.00 from main.
  The fix: 2.8 and 2.7 against main's 3.1 and 3.5; with Binary decomposition on, 3.8 and 5.0
  against 3.9 and 4.7, inside the runs' spread. On this PC's RTX 3070, a slower card, it saves more:
  3.2 and 3.9 ms against 4.3 and 5.1, and with Binary decomposition on 5.6 and 7.2 against 5.7 and
  7.2. Every picture is main's to the pixel: two views by
  five option sets through `--render`, and live (`--shot`), opened with each and switched on in a
  running view, each with a control that the option drew. The live view's pipeline with them is
  built on a worker after start-up (`warm_color_lines`, about 20 ms; on OpenGL by the first frame
  that needs it), a coloring hook's by its first frame that needs it; exports build the one they
  need; zoom videos build the one with them on their first frame that draws one (§11, item 4b).
  Sabotaged (`angle_lines` always false), the self-test `angle-colorings` fails 5 of its 13 checks
  (each coloring's definition, the corrected and the normalized exports). ⛔The walk's
  `angle-binary-recolors` passed the sabotage: it compared Binary decomposition's picture with the
  step before, where Angle phase was on, so Angle phase going off changed the picture; the rays'
  step would have passed the same way by Binary decomposition going off. Each angle step's picture
  is now compared with `angle-off`'s, the passes still with the step before's: the sabotage fails
  both (0.0 levels apart), the fix passes them (14.6 levels for Binary decomposition, 2.2 for the
  rays; 1 or more wanted).
- Checked: core's `angle_tests`; the self-test group `angle-colorings` (12 checks). Each option is
  its CPU definition on those seven frames, with controls; a frame without the angle keeps its
  colors to the bit; the footprint; the gather's angle equals the tiled pass's to the bit. At a
  Julia view the corrector works on, all 20 of the replaced pixels whose angle can be judged have
  their own (none before the correction). ⛔The judge is a double-double orbit: an f64 one was off
  by up to 0.41 of a turn there (the view is centered on the critical point, so one rounding of
  z0² + c moves the pixel by thousandths of itself), and the pixels lie 2^-6 to 2^-72 px from the
  set, so only those turning at most 2,500 times a pixel are judged. Sabotaged, each caught by its
  own check alone: the corrector keeping the old angle, no footprint for the phase, no test for a
  missing angle.

**D1 in zoom videos (2026-12-07, §11 item 4b, `feat/zoom-video-angle`).** A strip has kept each
texel's final angle from the start (`T`, the strip module's `strip_aux`: the expression of the flat
resolve's `aux_angle` on the same z), and assembly refused what reads it. Now:

- A frame colored by the angle (`WindowLayout::reads_angle`: Angle phase, Binary decomposition and
  the rays over any method, Decomposition, a hook reading `l.angle`) has a window holding it beside
  the main lanes, an R32 array laid out as the strips' pieces, and the reprojection
  (`fs_assemble_angle`) writes the frame's aux target, `(0, 0, 1e30, angle)` where the texel escaped
  and `AUX_NONE` elsewhere, as an iterate pass of a frame carrying the angle alone writes it. The
  color pass reads it as any export's; the pipeline with Binary decomposition and the rays is built
  on the first frame that draws one. Strips rendered in the run give their aux target's last lane
  (`strip_angles`), strips from a folder their `T` (`strip_texels`).
- Decomposition goes through strips (`Capability::Strips`: no running statistic), with Smooth's
  window (`WindowTexels::for_colour`); before it held everything, as any aux method did.
- ⛔Binary decomposition reads the distance estimate whatever the palette's anti-aliasing (its box
  filter's width is the angle's slope, `angle_slope`), so a point-sampled Smooth window, the count
  alone, drew its halves wrong: 42,346 pixels of 76 frames in the self-test's window check, which
  failed first. `for_request` counts it among what reads the distance, and the dialog's estimate asks
  the same (it also left out edge shading and the lines).
- Checked: the self-test group `assemble`, 8 of 8. The geometry check with the angle: 311,022
  samples' aux the angle of the texel `locate` names, 0 wrong. The window check by 8 colorings by the
  angle (each anti-aliased and point sampled), with its controls (the angle held in 2,516 escaped
  samples of a frame, each coloring changing 21,060 pixels or more, each refused by a window without
  the angle for the angle's sake). Against the flat render the angles agree better than the shifted
  control's at every depth (81.7% within 0.01 turn against 66.2% at 1x), and a frame colored by them
  is `color_iter_aux_ss`'s on the same samples to the bit. Sabotaged (`strip_angles` mirrored), that
  check fails at 3 of 5 depths (1.9% against 66.2% at 1x); at the other two the control is near
  chance. The walk step `zoom-video-angle`. Stills against the video's frames, looked at, at 2^14
  and 2^20 for each coloring: the same cells, rays and fans; Binary decomposition's dark halves on
  99.1% and 96.4% of the same pixels (chance 50%). The video normalizes its palette by default and a
  still does not, which is the remaining difference.
- Measured (RTX 3080, the seahorse dive to 2^14 at 1080p, 421 frames, two runs of three
  interleaved rounds): the GPU 18.8 to 19.0 ms a frame plain, 19.3 to 19.5 with Binary
  decomposition, 19.1 with Decomposition; the window 508 → 762 MB, the frame 100 → 133 MB.

### E. Statistic combinations (tier 1 after B3)

| Id  | Combination                        | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Size |                                                                                                                        |     |
| --- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | ---------------------------------------------------------------------------------------------------------------------- | --- |
| E1  | Statistic-warped bands             | position = rate·μ + offset + λ·(s − center); center fixed at first (no stripe/TIA histogram exists). Done 2026-11-26 as Band texture under Smooth (stripe or triangle inequality; centers 0.5 and 0.34; self-test group `band-texture`)                                                                                                                                                                                                                                                                                                                                                                                 | S    |                                                                                                                        |     |
| E2  | Statistic near filaments           | weight exp(−d_px/k); needs A9. Done 2026-11-26 as the band texture's Near the set (the shift weighted, not two colors mixed: the fur grows out of the filaments into plain bands)                                                                                                                                                                                                                                                                                                                                                                                                                                       | S    |                                                                                                                        |     |
| E3  | Two-layer blend                    | statistic over smooth with multiply, screen, overlay, hard light and soft light; second LUT from B5. Done 2026-11-26 as the Layer under Smooth: a GRAY layer (Very Plotter's hard-light stripe), the stretch fixed (contrast 4 about the statistic's center: the GPU has no histogram, and it matched the prototype's 1st-99th percentile stretch); a palette-colored layer through a third LUT slot left for later. 2026-12-09: the stretch is the picture's own instead (its median and 1st-99th percentiles, the live view from a GPU histogram: `layer_fit`), since the fixed one clamped deep views black or white | M    |                                                                                                                        |     |
| E4  | Statistic bump map                 | screen-space differences of the statistic (analytic gradients measured as noise), reusing the palette-AA neighbor fetch and the relief low-pass. Done 2026-11-26 as the Bump under Smooth: the layer's gray (contrast 4) as a height, each NEIGHBOR PIXEL'S MEAN (0.89 of the structure held against a shifted render; one sample a neighbor 0.56), added to the relief's surface H = k·n + b (shade (H·l + h)/(                                                                                                                                                                                                        | H    | + h), the old expression kept to the bit without a bump), lit alone with the relief off; exports take the apron for it | M   |
| E5  | Specular strength from a statistic | after C5. Done 2026-11-27 as the Gloss under Smooth: the relief light's highlight times `gloss_weight` = 1 − amount + amount · g, g the pixel's mean gray of the stripe or triangle inequality (the layer's, contrast 4), amount 1 by default (the prototype `e5_shine.py`: the sheen broke into strands along the field lines; at 0.5 faint); drawn only where the highlight is, its row grayed out without one; off, the highlight to the bit                                                                                                                                                                         | S    |                                                                                                                        |     |

Every E step shows "slower at depth" in the picker: it needs the statistic, so it pays the aux
restrictions under Smooth.

### F. New per-iteration statistics (tier 3)

| Id  | Statistic                                                      | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Size          |
| --- | -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| F1  | Exponential smoothing for Newton and convergent formulas       | direct loop only, no BLA; can borrow an unused aux lane under Newton                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | S             |
| F2  | Second aux target and a fifth BLA vec4                         | (2026-11-24: the inside's own trap did not need it: a pixel is escaped or interior, so the trap lane holds the method's trap or the inside's, and the node's fifth vec4 had lanes spare; F2 remains for a fifth statistic such as F3) all four aux lanes and the node's fourth vec4 are full; touches the seed pass (`wgsl:3668-3681`), the color binding (3649), the G-buffer, strips, bytes per sample, `reference.rs` node stride and `bla_fold.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | L             |
| F3  | Orbit shape: spike (the curvature average), swirl, area, swept | done 2026-12-07 on the stripe's lane, freed while it is chosen (F2 not needed); see "F3 in detail" and "F3 as built" below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | M             |
| F4  | Trap position, placement on the cycle, new shapes, tail window | In this order, from the trap-shape study (2026-11-13, research doc "Trap shapes and placement"; prototype `local/research_notes/Fractal coloring methods/prototype/traps/`). Inside a component the look depends on whether the trap passes near the attracting cycle: at the maintainer's period-2 view the inside's spread was 0.4–0.9 far from it and 9–15 on or through it, whatever the shape. So: (1) center, rotation, scale (done 2026-11-24, `TrapPlace`: a shape ignores what it does not use, the point its turn and size, the cross its size, the circle its turn; self-test group `trap-place`); (2) "place on the cycle": the trap on the attracting cycle of the component at the view's center (done 2026-11-24, `fractadyne_core::cycle`: not the nucleus finder, whose cycle is the nucleus's, far from the center's at shallow zooms; the center's own in f64 up to 2^40x and every Julia view's c, the live reference's tail deeper; each press moves the outline onto the cycle's next point); (3) shapes, mainly for the outside, where each makes its own picture (rank correlation 0.22–0.67 with the closest existing shape in the seahorse valley): sine wave, star, polygon, S curve, line, ring with radius (done 2026-11-24: line, square, hexagon, 5-point star, sine wave, S curve; the ring is the circle with its size; the study's grid of points left out, half the spread and the most speckle); (4) custom outlines from SVG: a heart prototype showed its outline at the overview and arcs at depth; a 2048² distance texture left 9% of the seahorse view off by more than 0.05 cycle, so exact segment distances through a coarse grid of per-cell segment lists, the path stored in the view, the file treated as untrusted; text in a chosen font is a second source of outlines (user, 2026-11-14; TODO.md "Orbit trap shape from text in a chosen font"): glyph contours flatten to the same segments; (5) tail window (Fractal Zoomer and Fracturing Fog have one; done 2026-11-26: an aged minimum, each hit's distance doubled for every tail length of iterations before the orbit's end, `Trap::tail`, the BLA nodes' aged lanes; at the seahorse at 1e20x the line trap's spread 0.000 whole and 8.1 at 256, where a hard window of the last iterations was noise, the late orbits already chaotic; prototype `traps_tail.py`, self-test group `trap-tail`). Lanes rebuilt per slider change. Not now: the fractal as its own trap (clean at the overview, blocks at depth from stored fields; the exact form costs an iteration per orbit point and has no BLA fold) | M, L with SVG |
| F5  | Atom domains and a gated period tint for the exterior          | record minimum index and z_p; the hard tint failed on seams, so only the near-filament version                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | L             |
| F6  | Pixel-width traps                                              | save \|dz/dc\| at the trap's best iteration; no derivative inside BLA skips                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | M             |

Every F step is a new GPU regime: rule 11 (capped first run, PLUTO first).

#### F3 in detail: orbit shape (2026-12-03)

The user asked for colorings by the shape of an orbit (its vorticity, the area it encloses, how
spiky it is). A CPU prototype the same day (`local/research_notes/Fractal coloring
methods/prototype/orbitshape/`; its README.md holds the definitions, checks, renders and verdict)
gave four colorings, built as one method with four choices. It replaces the curvature average, which
is one of them (spike).

- **Goal**: color by how the orbit turns and what it encloses, outside and inside: spike (how
  sharply it turns), swirl (which way and how fast it turns), area (the signed area it encloses, per
  step) and swept (the area it sweeps around 0, per step).
- **Depends on**: F2, or a lane freed while the method is chosen (decide that first: F2 is size L).
  **Size**: M.
- **Definitions** (the prototype's): d_n = z_n − z_{n−1}; θ_n = arg(d_n · conj d_{n−1}); spike = the
  mean of |θ|/π; swirl = the mean of sin θ; area = ½ Σ Im(conj z_{k−1} · z_k) per step; swept = the
  same with |·|. Each term is weighted by a window on its points (1 while |z| ≤ 2, a smoothstep down
  to 0 at |z| = 4), so an escaping orbit's terms fade out and there are no band seams and no
  escape-fraction blend; the turning terms also by a ramp on both step lengths (0 below 1e−10, 1
  above 1e−8), so a converged orbit's rounding noise never counts. A mean is the weighted sum over
  the summed weight: two floats a statistic, spike and swirl sharing one weight, area and swept
  another.
- **Work**: a `Stat` row and its accumulation in the statistic step (`aux_step`); the method row
  (`MethodSpec`) with the choice as its parameter; the inside colored by the same statistic (in a
  cardioid spike is |arg λ|/π, the multiplier's rays; in a bulb one color by its rotation number);
  the fitted range (Always fit range) for every choice; the BLA aggregate (inside a block the
  pixel's orbit follows the reference, so the block's sums are the reference's, as the stripe's and
  TIA's are); a tail window if the deep check below asks for one.
- **Tests**: the prototype's known sequences as a core unit test (regular polygons both ways, back
  and forth on a line, a spiral, points past |z| = 4); the mirror (spike and swept equal at conj c,
  swirl and area negated); the shader against a CPU judge at the B1 views; BLA on against off, as
  `aux-bla`; the coloring matrix.
- **Done when**: the four draw the prototype's pictures at its views (LOOK), deep views keep their
  detail with the range fitted, and the timing passes the bench-matrix rule.
- **Traps**: ⛔the plain signed angle (mean θ/π) draws seams wherever an orbit doubles back; that is
  why swirl takes the sine. ⚠The range shrinks with depth (at 4e6× spike spans 0.940 to 0.948), so a
  range centered on 0 shows one color: fit it. ⚠Far deeper, most of every orbit is the reference's,
  so the variation may fall below what f32 sums keep: check that before the BLA work, and add a tail
  window (as the stripe tail and the trap's aged tail) if so. The overview's corners past |c| ≈ 2.6
  have no terms.
- **Not measured**: the cost (estimated: one atan2, one sin and a few multiplies an iteration), f32
  sums on the GPU at depth, Julia views. A new GPU regime: rule 11.

#### F4's text outlines as built (2026-12-07)

The second source of F4 part 4's outlines (the user, 2026-11-14): text in a font, flattened as an
SVG drawing's paths are (`trap_outline::outline_from_subs`, shared), so the trap and its GPU path are
part 4's unchanged. `trap_text.rs`; the TODO's points to settle, settled:

- **Where fonts come from**: the five the app already carries (Spline Sans, Barlow Condensed
  SemiBold and Bold Italic, Routed Gothic, Share Tech Mono; SIL Open Font License), or a TrueType or
  OpenType file the user picks, the dialog opening in the system's font folder (a collection's first
  face). Not an enumerated list of the system's fonts: reading every installed font for its name is
  per platform and slow, and a file dialog in the font folder names them anyway. `ttf-parser` was
  already a dependency (the interface's CJK fonts); a file is at most 64 MB and untrusted.
- **What the view stores**: the outline, as for SVG, its name the text and the font (“Fd” (Spline
  Sans)), so it opens the same without the font.
- **Layout**: one line, at most 64 characters, one glyph a character by its advance, kerned by the
  `kern` table (a font that kerns only through GPOS by its advances); no shaping, so a script whose
  letters join or reorder draws its isolated forms in typed order. Quadratics become cubics exactly.
- **Distance**: to the outline, as SVG's (not to the filled glyph).
- **Refusals in words**: no text, too long, a control character, a character the font has no glyph
  for, a glyph drawn as a picture (a color emoji), a file that is not a font. Spaces only advance.
- **The UI**: Text… beside Load SVG…, a window with the text, the font (and Font file…) and a
  preview of the outline as it will be used; Use sets it. ⛔Picking the Outline shape with none
  loaded opened the SVG file dialog and put the shape back when it was canceled, so Text… (in the
  row that shape shows) was out of reach: it now starts from the window's example text and opens
  the window.
- **Tests**: unit `tests/unit/trap_text/tests.rs` (every carried font draws a word in the unit
  frame, contours closed, a space advances, the refusals, the name); the walk's `trap-shape-text`
  (another picture than the drawing's, the view carrying it).

#### F3 as built (2026-12-07)

- **The lane.** No F2: the shape takes the stripe's lane while the method is chosen, its sum in the
  stripe's sum and its weight in the stripe's previous sum, and the BLA node's stripe and window
  lanes carry the run's Σ w·term and Σ w (`shape_lanes`, merged window-weighted with the tail on).
  The two never meet: `StatSet::lanes_resolved` drops the stripe when the shape is accumulated, and
  `--lanes` refuses both. The node's lane parameter is `bla_lane_freq` (−1 − the kind), so a kind
  change patches the tree's lanes as a stripe density change does. ⛔Two tree builders passed the
  stripe density instead (`build_bla`, the glitch pass's): a live rebuild gave a shape frame stripe
  sums.
- **The definitions**, as the prototype's but for one change: the step-length ramp weighs every kind,
  not only the turning ones, on the step relative to |z| (`rel2 = |d|²/|z|²`, 0 below 1e−10, 1 above
  1e−8). Without it the area's mean depended on the iteration limit, a converged orbit adding its
  last term to the sum at every iteration. Core: `ShapeKind`, `ShapeSum` (the CPU twin), unit tests
  `shape_tests.rs` (polygons, a line, a spiral, far points, the mirror, the prototype's turns, settled
  orbits).
- **The value** the lane holds is the mean mapped into the trap histogram's units
  (`fractadyne_gpu::shape_value`: spike −8 + 76m, swirl 30 + 38m, area 30 + 9.2·asinh(30m), swept
  −8 + 18.4·asinh(30m)), so the fit, Scale and Equalize are the trap's machinery: the method is always
  fitted (`own_fit_on`), live from the histogram, offline by `fit_trap_to_frame`, in the method sheet
  by a pre-pass on the sheet's thread (`fit_cell`; at the trap's fixed rate its cells were nearly one
  color). ⛔asinh(1000m) drew a sharp line along the real axis, where the area is 0: 30.
- **The tail** (`shape_tail`, `shape_tail_len`, off by default) is the stripe's exponential window
  on both sums. A 64-iteration tail was grainy at 6.4e6x, so the whole orbit stays the default.
- **The series.** A BLA view whose reference escapes early forces the series on (`sa_short_escaper`),
  and the shader folds the skipped prefix's terms from the reference's points (z ≈ Z). The series is
  valid far past where that holds: at the star e98 target at 1e40x its 642-iteration skip had pixels
  3.2e−3 of |Z| from the reference, and put spike 4% and area 18% of the frame's spread off at the
  median. A shape frame's series stops where any pixel could leave BLA's own level-0 radius
  (`shape_series_cap`: |A_n|·|δc| ≤ 2·eps·|Z_n|/(d−1), with A_n carried as a complex value: its
  magnitude alone missed the early steps' cancellation and capped 4x short). There it skips 579 and
  every case judges 0.00% at the median. A reference built for another method keeps its longer
  series, which a shape frame then goes without (`RefCache::sa_shape_ok`, BLA alone) until the next
  build. ⛔The first theory, that the error came from the reference's escape, was wrong: the cap it
  gave (2,261) never bound.
- **The landing.** Where a skip (BLA, the series' prefix) lands, the next turn needs the step that
  reached the landing point: it is the reference's (`aux_landed` reads the two samples; inside a
  skip z ≈ Z), with the window of the point before. Left unknown, that turn weighed 0, a term
  dropped at every skip: invisible in the Mandelbrot set's judged views, 8% of the spread for the
  spikes and 4% for the swirl in Multibrot 3 at 1e30x, whose whole spread is 0.12 (the gate's
  coloring matrix, 2026-12-07); after, 0.01%. The areas, which need no step before, were exact.
- **The cost.** Behind its runtime bit alone, the shape's step cost a stripe frame at 1e40x 17% (31.3
  to 36.5 ms, RTX 3080, interleaved against main); compiled out by text the frame ran as main. It is a
  pipeline constant, `SHAPE`, on only for a frame that accumulates the shape (`iter_constants`; the
  live renderer's pairs, the export's, the tiled scaffold's, a custom formula's); after it the four
  frames timed (1e40x stripe, trap and Smooth, a stripe seahorse) are within noise of main, and every
  non-shape picture of ten (Direct, df32, floatexp; stripe, its tail, trap, basins) is identical to
  main's. The start-up worker builds the shape's pair after the walk's.
- **Tests**: the self-test group `orbit-shape` (21 cases: the GPU lane against `ShapeSum` along each
  sampled pixel's own orbit in arbitrary precision, as a share of the frame's spread; direct, df32,
  floatexp with BLA and its series, without the series, without BLA, a tail; Multibrot 3 at 1e30x);
  the coloring matrix draws the shape fitted, as an export does (at the trap's fixed rate a deep
  view's cells were flat); core
  `the_shape_lanes_are_the_reference_orbits_own_sums`, `the_shape_series_cap_is_where_pixels_leave_the_bla_radius`;
  the walk's `orbit-shape-spike/-area/-tail` and the method sheet's `sheet-shape-cells-fitted`; the
  view, sheet, matrix and lanes pins.
- **Cold compile**: a custom formula's module compiled cold off the render thread (the walk's
  `formula-apply-async`, three rounds each, interleaved) took 1,703 to 1,928 ms on main and 1,759 to
  1,929 ms with the shape (medians 1,734 and 1,895): within the rounds' spread, not resolved further.
- **Not built**: the inside colored by the shape (the plan's "Work"). Not measured: Julia views,
  the RX 6800 XT and the RTX 3070, the full self-test's cold compile.

### G. Research methods (tier 4, unproven)

| Id  | Method                                                              | Notes                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| G1  | Interior DE and two-sided glow                                      | read the TODO.md entry first: the math worked and was reverted because the chunked direct render stopped being bit-identical; carry c through the chunk→resolve handoff before re-applying. Also fix the glow's mixed-tap DE average |
| G2  | Interior coordinates (multiplier rings and rays), Lyapunov interior | after G1's period and cycle machinery                                                                                                                                                                                                |
| G3  | Second-derivative shading                                           | under BLA z'' needs A·z'' + C·z'² + E·z' + F, three more coefficients per node (derived, checked numerically)                                                                                                                        |
| G4  | DE for fold families                                                | Jacobian (2×2) derivatives, as KF did in 2.13.2                                                                                                                                                                                      |
| G5  | Mandelbrot + Julia ideas                                            | Tan Lei texture transfer (median defect 0.01–0.06 iterations, about 10% of pixels off by more than one), derivative-ratio deviation, post-critical trap for the Julia view                                                           |
| G6  | Multi-degree ideas                                                  | auto light angle at arg σ + 180°, crossing-point navigator, degree channels                                                                                                                                                          |
| G7  | Texture effects                                                     | supersample variance, LIC, thin film, material shading, zoom-anchored phase, rebase-event sampling                                                                                                                                   |
| G8  | User-scriptable coloring                                            | done as B10 (`2f9648d2`, merge `2f5db211`): a WGSL function over the lanes, Color ▸ Custom coloring…, `--coloring-hook FILE`                                                                                                         |

Each G item starts with a prototype on the B1 view set and a written verdict before any shader
work. The period-locked palette is not listed: its prototype failed.

---

## 7. Testing in detail

### 7.1 Layers

| Layer           | What                                                                                                                                               | Where                                       |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| CPU oracles     | transfers, OKLab, blend weights, LOD level choice, line-width math, period detection                                                               | `crates/*/tests/unit/`                      |
| Layout          | every `ColorU`, `IterUniforms` and BLA node change                                                                                                 | `gpu/tests/unit/uniform_layout_tests.rs`    |
| Selftest        | per method: coherent, differs from Smooth, BLA and SA A/B where claimed, determinism, `.fdn` round trip; one golden per method at 1e6× once stable | `harness/selftest.rs`, new tags in `GROUPS` |
| Coloring matrix | families × depth bands × methods: pictures, A/Bs, timings                                                                                          | `--coloring-matrix` (B1)                    |
| Live            | a method tour through the bands; motion and settle with each method                                                                                | `--livetest tours/coloring-methods.toml`    |
| UI              | picker, preview sheet, disabled states, `en-XA`                                                                                                    | `--uitest`                                  |
| Second machine  | the matrix and the live tour on the RTX 3070 and RX 6800 XT                                                                                        | field agent                                 |

### 7.2 Performance budget

Per method and band, from B1 (iterate ms relative to Smooth on the same view):

- color-pass methods (C, E without a new statistic): iterate time unchanged; color-pass time
  under 2 ms at 1080p on the RTX 3080;
- methods that need the aux statistic: report the ratio in every band; the picker's "slower at
  depth" badge comes from these numbers, not from guesses;
- a regression above +35% (and 1 ms) against the card's own baseline is a warning to investigate
  with an interleaved A/B, not a fail.

### 7.3 Looking at results

Every step that changes a picture ends with its contact sheet looked at, at 1:1, before merge;
the step's PR description names the sheet and what was checked. Metrics catch regressions; they
do not prove a picture is right.

---

## 8. The accumulate mask: every switch

| Switch                        | Location                                                            | Today                                     | With the mask                                                                                                                                 |
| ----------------------------- | ------------------------------------------------------------------- | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `method_needs_aux`            | `gpu/src/lib.rs:3448-3454`                                          | method ∈ {1,2,3,5}                        | two predicates: accumulates (mask ≠ 0) and display reads aux                                                                                  |
| `aux_on_word`                 | `gpu/src/lib.rs:3440-3446`; `wgsl:863-866`                          | bit 0 aux, bit 1 tail, bits 2.. length    | bit 0 from the mask; tail gated on the stripe bit (`wgsl:1357-1359`); mask the shift at 1361                                                  |
| `IterUniforms.color_method`   | `gpu/src/lib.rs:69`; `wgsl:860`                                     | read at 1012, 1358, 1381                  | becomes the mask; setters `lib.rs:3969-3976`, `export.rs:1789-1796` and the three aux-off paths (`export.rs:2728-2731, 3288-3291, 3581-3584`) |
| `aux_step` / `aux_pack`       | `wgsl:1374-1436`; `gpu/src/custom.rs:1097-1110`                     | selected statistic only                   | per bit                                                                                                                                       |
| `IterKey`                     | `gpu/src/lib.rs:422-457`                                            | method, stripe freq, trap type            | mask plus enabled parameters (plus A4's tail fields)                                                                                          |
| `settings_hash`               | `render.rs:8585-8621`; walk signature `render/decide.rs:1956-1977`  | method and parameters                     | mask plus enabled parameters                                                                                                                  |
| `bla_eligible` / `aux_bla_ok` | `render.rs:3683-3701`                                               | method ∈ {1,2,3}                          | per-bit fold table                                                                                                                            |
| SA (`do_sa`)                  | `render.rs:3177-3181, 3452-3456, 3873-3878, 9286-9292`              | `!blocks_iter_skip`                       | from the mask                                                                                                                                 |
| Aux staleness                 | `render.rs:9939-9988`; `live_ref_fields` 3644-3653                  | method 1 + freq, method 3 + trap          | stripe bit + freq, trap bit + trap                                                                                                            |
| Chunked walk                  | `render/frame_plan.rs:396-399`; `build_params` 8582-8584, 8757-8760 | `!needs_aux`                              | mask = 0 (or angle-only after B8)                                                                                                             |
| Band BLA                      | `render.rs:6752-6762`                                               | `!needs_aux`                              | from the mask                                                                                                                                 |
| Corrector, normalized export  | `render.rs:4858, 4967`                                              | refuse aux methods                        | refuse mask ≠ 0                                                                                                                               |
| Renormalized step             | `wgsl:1077-1080`                                                    | off when aux                              | off when mask ≠ 0                                                                                                                             |
| Trap histogram / fit          | `wgsl:1011-1017`; `render.rs:2202-2212, 2279-2287`                  | method 3                                  | trap bit and display = trap                                                                                                                   |
| Multi-GPU twin                | `motion_worker.rs:312`                                              | `method_needs_aux`                        | accumulates predicate                                                                                                                         |
| Strips and assembler          | `assemble.rs:735-739`; `gpu/src/assemble.rs:60-89`                  | refuse aux                                | display predicate                                                                                                                             |
| Reference cache               | `main.rs:5728-5735`; `render.rs:434-441, 10279-10287, 9120`         | stripe freq and trap type always compared | only enabled bits                                                                                                                             |
| Accumulation signature        | `main.rs:16163-16219`                                               | method and parameters                     | add the mask                                                                                                                                  |

---

## 9. UI design

### 9.1 Choosing a method

The Coloring section keeps its place (`ui/panels.rs:166-407`). Top to bottom:

1. **Method**: a combo whose list is grouped under small headings (`menu_section` style):
   - Escape count: Smooth (default), and with C2 the transfer appears as a setting, not a method;
   - Distance: Distance estimate, Rainbow fringe (C9);
   - Orbit statistics: Stripe average, Triangle inequality, Curvature (F3), Orbit trap;
   - Angle: Decomposition, Phase (D1);
   - Layers (E): Warped bands, Statistic near filaments, Two-layer blend.
   Each item has a one-line tooltip: what it shows, then its cost from the B4 table, for example
   "Recolors instantly", "Re-renders the view", "Slower past 1e4× (no series approximation)".
   Disabled items say why ("Needs a derivative; Burning Ship has none").
2. **Method settings**: only the chosen method's rows (stripe density and tail, trap shape and its
   parameters, layer weight).
3. **Inside** (B5): a small combo, Solid color (picker), Trap, Period (D3), later Distance (G1),
   with the interior palette below it when it is not solid.
4. **Palette** and its rows, unchanged.
5. **Preview methods…** button with the `GALLERY` icon, beside the method combo; also Color ▸
   Preview methods… in the menu.

The Effects section gains specular and light color (C5), DE darkening (C3) and the grid (C10).

### 9.2 The method preview sheet

- An `egui::Window` with id `fractadyne.method-preview`, laid out like the palette browser: a grid
  of cells, each the current view (view 0) in one method, labeled with the method name and a cost
  badge; a row per group; the current method outlined.
- Cells that recolor from the G-buffer appear at once. Cells that must re-render show a progress
  spinner and fill in one per frame; at depth, a cell whose estimate exceeds a budget (for
  example 2 s) shows the estimate and a Render button instead.
- Hover previews the method on the main view after 0.3 s (the palette preview rules); moving off
  restores; click applies and keeps the sheet open; Close closes.
- Parameter variants appear as extra cells where they matter: the three trap shapes, stripe
  density 3 and 6.
- Invalidation: the view's writes, `accum_color_sig`, the mask. While the user zooms or pans, the
  sheet pauses re-renders and redraws recolor cells at most every 400 ms, like the palette atlas
  (`REDRAW_PACE`).
- Dual view: the sheet previews view 0; a later option can switch it to the Julia panel.

### 9.3 View rotation (planned separately; where it meets this work)

Rotation (TODO.md, "Rotation for views", user 2026-11-01) is its own project, but it touches
coloring in these places, so sequence the two with care:

- **The distance estimate's pixel size.** `de_log2` takes the texel size from `abs(iu.step.x)`
  (`mandelbrot.wgsl:646-657`). If rotation turns the per-texel step into a rotated complex step,
  that must become the step's LENGTH, or every distance is wrong by `|cos θ|` (a 45° view reads
  distances half an octave off). A distance itself is rotation-invariant, so A9's per-pixel
  correction needs no change.
- **Normals and the light.** The stored slope normal is in plane coordinates. Decide whether the
  light stays fixed on screen (rotate normals by the view angle before lighting) or turns with the
  image; the same choice applies to specular (C5), bump maps (E4) and the auto light angle (G6,
  arg σ is a plane angle).
- **Angle colorings** (Decomposition, D1, the grid's rays in C10) read arg z, which does not
  change with the view; they turn with the image, which is right.
- **The `.fdn` file.** Rotation adds a view key next to A1's coloring keys: do them one after the
  other, with one writer-⊆-reader update each.
- **Reprojection** (the frozen-frame uv transform, `ColorU.uv_off`/`uv_scale`) gains a rotation;
  A9's zoom factor is unaffected because rotation does not change texel size. The method preview
  sheet (B7) and the palette atlas reuse the live texture and are unaffected.
- **Screen-space differences** (palette anti-aliasing's +x/+y footprint, the relief's 3×3
  low-pass, E4) stay in screen pixels and need no change.
- **Tests.** B1's view set gets one rotated view per family (30° and 45°); the angle colorings and
  lighting are checked there.
- **Importers.** `.kfr` carries `RotateAngle`; the importer reads only center, zoom and iterations
  today.

### 9.4 Consistency

- Every method has a key, a label, a tooltip, a capability row and a selftest tag; adding a method
  without all five fails a unit test that walks `ColorMethod::ALL`.
- Labels fit the 104 px label column (`ui/panels.rs:5-32`); check in `en-XA`.

---

## 10. Status

| Step      | State                                                                                              | Commit                                                                                    |
| --------- | -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| A9        | done, merged                                                                                       | `33c6527e` (merge `3d202f30`)                                                             |
| A6        | done, merged                                                                                       | `2c898852` (merge `38d93def`)                                                             |
| A2        | done, merged                                                                                       | `3e5aa578` (merge `2a14e005`)                                                             |
| A4        | done, merged                                                                                       | `475e2190` (merge `b9812c74`)                                                             |
| A8        | done, merged                                                                                       | `095a7131` (merge `1db50a24`)                                                             |
| A1        | done, merged                                                                                       | `c15bd9c7` (merge `aa5b22e7`)                                                             |
| A3        | done, merged                                                                                       | `3ee690d7` (merge `3c8a59e7`)                                                             |
| A5b       | done, merged                                                                                       | `fddc6ada` (merge `e11d1890`)                                                             |
| A5a       | done, merged                                                                                       | `05306f71` (merge `45c2e84d`)                                                             |
| A7        | done, merged                                                                                       | `603275eb` (merge `1bfdc833`)                                                             |
| A10       | done, merged                                                                                       | `aaffca7f` (merge `6ec2fc76`)                                                             |
| B1        | done, merged (agent v41, deployed)                                                                 | `312c54a8` (merge `4efdbbb3`)                                                             |
| B1 fixes  | Distance NaN; Newton's statistics methods                                                          | merges `91fa8f91`, `7722b660`                                                             |
| B1b       | done, merged                                                                                       | `dc457c3f` (merge `2c51a6be`)                                                             |
| B2        | done, merged                                                                                       | `c017a577` (merge `dcfd776b`)                                                             |
| B3        | done, merged                                                                                       | `412fafc6` (merge `542a5264`)                                                             |
| B4        | done, merged                                                                                       | `a5d7d74b` (merge `ba452e9c`)                                                             |
| B6        | done, merged                                                                                       | `c1e4bd61` (merge `35001f80`)                                                             |
| B7        | done, merged                                                                                       | `9e1efa0e` (merge `97c91c32`; step 1 `17b6d60d` with the browser's dual view, `ef2acde7`) |
| B5        | done, merged                                                                                       | `b2b927d6` (merge `e3e53257`)                                                             |
| B8        | done, merged                                                                                       | `fad9c868` (merge `d7593385`)                                                             |
| B9        | done, merged                                                                                       | `6d18af38` (merge `23d32dc5`)                                                             |
| B10       | done, merged                                                                                       | `2f9648d2` (merge `2f5db211`)                                                             |
| C1        | done, merged                                                                                       | `58d6dce3` (merge `84af4b0d`)                                                             |
| C4        | done, merged                                                                                       | `e99bfafd` (merge `9a3f9ff9`)                                                             |
| C8        | done, merged; on by default on `feat/color-c8-aa-default`                                          | `5430aa2c` (merge `49153662`)                                                             |
| C11       | done, merged                                                                                       | `b8a24c8f` (merge `a14b2296`)                                                             |
| C9        | done, merged                                                                                       | `0b0c5f03` (merge `20e2fff5`)                                                             |
| C2        | done, merged                                                                                       | `ca8acfe6` (merge `1694d7e4`)                                                             |
| C3        | done, merged                                                                                       | `b0bd9259` (merge `550139a7`)                                                             |
| C10       | done, merged                                                                                       | `43368601` (merge `cc471188`)                                                             |
| C5        | done, merged                                                                                       | `ed36a532` (merge `2eb22119`)                                                             |
| C6        | done, merged (after the C2 map fix, merge `c44d9d35`)                                              | `2674cffe` (merge `61325df2`)                                                             |
| C6b       | done, merged (tours, zoom videos)                                                                  | `5d53ce76` (merge `9d08ac0d`)                                                             |
| C6c       | done, merged                                                                                       | `92836a58` (merge `e5a0432a`)                                                             |
| C7        | done, merged                                                                                       | `3535dd38` (merge `e472c5ce`)                                                             |
| F4 (1)    | done, merged                                                                                       | `559bb679` (merge `a9c8704e`)                                                             |
| F4 (2)    | done, merged                                                                                       | `bbabc385` (merge `0c082800`)                                                             |
| F4 inside | the trap method's inside with a trap of its own: done, merged                                      | `f8140294`, `6580ee12` (merge `67cf1e67`)                                                 |
| F4 (3)    | done, merged (six shapes, compiled only into frames that draw one)                                 | `864af084`, `849bc9a5`, `e42772d9`, `08df4c87` (merge `99d5f8d6`)                         |
| F4 (4)    | done, merged: outlines from SVG, in pipelines of their own (text next)                             | `24f4441e`, `f75980ed`, `10ea8fcf` (merge `933dd9fd`)                                     |
| F4 (5)    | done, merged: the tail, every hit aged by its distance from the end                                | `c22e3c60` (merge `933dd9fd`)                                                             |
| E1        | done, merged: Band texture, a statistic feathering Smooth's bands                                  | `9b27eaa1` (merge `933dd9fd`)                                                             |
| E2        | done, merged: the band texture near the set                                                        | `1d366379` (merge `933dd9fd`)                                                             |
| E3        | done, merged: the Layer, a statistic's gray merged over Smooth in five blends                      | `7530f39a` (merge `9796fa82`)                                                             |
| E4        | done, merged: the Bump, a statistic's height lit by the relief light                               | `4b27de42` (merge `9796fa82`)                                                             |
| E5        | done, merged: the Gloss, a statistic's gray weighing the relief light's highlight                  | `79dd16c8` (merge `d3aa942a`)                                                             |
| D2        | done: the count base, stage 1 (exports, stills, tours, lanes) merged, stage 2 (the live view) done | stage 1 `cfa04833` (merge `5f765664`); stage 2 recorded with the next step                |
| D4        | done: the basins inside for Julia views (z^d + c), the parameter plane one color                   | recorded at the merge                                                                     |
| D1        | done: Angle phase, Binary decomposition and the rays, over any method                              | recorded at the merge                                                                     |
| §11 (1)   | done: Binary decomposition and the rays compiled only where drawn (`ANGLE_LINES`)                  | recorded at the merge                                                                     |
| D3        | done: the inside by its period, shaded by the multiplier or the trap                               | recorded at the merge                                                                     |
| F, G      | not started (F4 from part 4's text outlines; G8 shipped as B10)                                    |                                                                                           |
| F3        | done: the orbit-shape method, on the stripe's lane (F2 not needed)                                 | recorded at the merge                                                                     |

## 11. Release target: 0.4.0-beta.1 (2026-12-03)

The user (2026-12-03): "For the .4 beta 1 release, let's target finishing the coloring work with
these items" (the orbit-shape colorings, F3). The work comes after the deep-drag work (stage 3 of
`VALUE_REFRESH`, which has its own plan), in this order unless a dependency says otherwise. The user confirmed this scope
and order (2026-12-03, "yes").

| Order | Item                                                                                                                                                                                                                                                                                                                                                                                                                   | Why in this release                                    |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| 1     | The color pass's 0.7 ms with the angle options off (TODO.md, "Coloring plan follow-ups"): done 2026-12-06 (D1, "The cost, fixed")                                                                                                                                                                                                                                                                                      | every frame pays it                                    |
| 2     | D3: the inside by its period: done 2026-12-06 ("D3 as built")                                                                                                                                                                                                                                                                                                                                                          | small; G2 and the parameter plane's basins build on it |
| 3     | D4 follow-ups: basins for the parameter plane (done 2026-12-07, "D4 point 4 as built"); stop an interior orbit at the cycle (done 2026-12-07, "D4 point 3 as built")                                                                                                                                                                                                                                                   | finishes D4                                            |
| 4     | D1 follow-ups: zoom videos say what they drop (done 2026-12-06, refused by name); the angle options in a zoom video (done 2026-12-07, "D1 in zoom videos"); a normalized export with the angle on several cards (done 2026-12-06)                                                                                                                                                                                      | finishes D1                                            |
| 5     | F2: a fifth aux lane: not needed (2026-12-07): F3 takes the stripe's lane while it is chosen, the plan's alternative                                                                                                                                                                                                                                                                                                   | F3 needs a lane                                        |
| 6     | F3: orbit shape: done 2026-12-07 ("F3 as built")                                                                                                                                                                                                                                                                                                                                                                       | the user's request (2026-12-03)                        |
| 7     | F4's text outlines: done 2026-12-07 ("F4's text outlines as built", in §6 F)                                                                                                                                                                                                                                                                                                                                           | the user's request (2026-11-14)                        |
| 8     | A demo tour through every coloring method (the user, 2026-12-07, "when all of the coloring is done"): `tours/coloring-showcase.toml`, on tour format 6's keyframe `coloring`; done 2026-12-07; revised 2026-12-08 at the user's word (captions up for their reading time, the pan onto the spiral at low zoom, the view turning as it zooms, other fractals, and color cycling with the new keyframe `palette_offset`) | the user's request (2026-12-07)                        |

Proposed for after 0.4.0-beta.1: F1 (exponential smoothing for Newton), F5 (atom domains), F6
(pixel-width traps), G1 to G7 (research; each starts with a prototype; G8 shipped as B10).

Added to 0.4.0-beta.1 at the user's word (2026-12-08), beside the live trap walk: a phase for every
trap shape that turns (one step of the shape's symmetry every 360°, `TrapSpec::period`) and a pivot
to turn a trap around (`TrapPlace::pivot`), both folded into the trap's placement by
`TrapPlace::for_shape`, so no shader changed.

## 12. Release target: 0.4.0-beta.2: standing waves as trap shapes, round and polygonal (2026-12-08)

The user (2026-12-08): "Consider what would be interesting to add for circular standing waves as a
trap shape"; after a CPU prototype (`local/research_notes/Fractal coloring methods/prototype/circular-waves/`,
`proto.py`, `sheet1.png`): "Plan all of these for beta 2". The user's answers to the plan's three
questions (2026-12-08): the ring also runs ("y"), the ripples fill the view, and the drum's second mode
is any (m, n), with a curated list of suggestions. Then: "Also consider standing waves on the edges of
polygons - how might that look and be handled": a fourth shape, the vibrating polygon (`poly.py`,
`sheet2.png`, `anim2.gif`), and the square plate's Chladni figure as the drum's second shape. Both
confirmed by the user the same day ("Yes to all"). Each shape is placed, sized, turned, pivoted and
phased as every other (§11's additions). The same release carries the masses, points that pull, push or
swirl the orbits themselves (the user, 2026-12-08: "Plan masses for beta 2"): `design/masses.md`.

| Shape                              | What it is, in the trap's unit frame                                                                                                                                                                                                                                                                       | Its phase                                                                                                                                                                                                                                                                                                                                                                                                      | Its settings                                                                                                                                                                                 |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Vibrating ring (`ring-wave`)       | r(θ) = 1 + a cos(nθ) cos φ standing, 1 + a cos(nθ − φ) running: a ring in its n-th mode of vibration                                                                                                                                                                                                       | standing: alternate lobes swell and shrink in place, the plain circle at 90°, one full swing every 360°; running (the user, 2026-12-08): the lobes run round, one lobe every 360° (a wave running round a ring is the ring turned: §11's turn with a period of 360°/n, no new shader code)                                                                                                                     | Wave (standing or running), Lobes n (2 to 24, default 6), Amplitude a (0 to 0.9, default 0.3)                                                                                                |
| Ripples (`ripples`)                | circles every 1/N from the center out to the escape circle (the user: fill the view), r_k = (k + φ/360°) / N for k = 0, 1, …; past the last one inside the escape circle, that one                                                                                                                         | outward, one spacing every 360°: a ring grows from the center as the others move out, so the animation never jumps                                                                                                                                                                                                                                                                                             | Rings N within the trap's size (1 to 32, default 4)                                                                                                                                          |
| Drum (`drum`), round               | the still lines of a round drum's (m, n) mode, J_m(j_mn r) cos(mθ) = 0: m diameters, the circles at J_m's zeros inside the rim, and the rim; beyond the rim, the rim                                                                                                                                       | one mode: turns it, 180°/m every 360° (its symmetry; m = 0, a phase does nothing); two modes: blends them, cos φ · mode 1 + sin φ · mode 2, a Chladni figure changing between two resonances                                                                                                                                                                                                                   | Shape (round or square), Mode (m 0 to 8, n 1 to 4, default (3, 2)); Second mode (off, or any m, n); a list of suggested pairs beside it (the user: curated), chosen in step 1                |
| Drum (`drum`), square              | the square plate's Chladni figure (the user, 2026-12-08, "Yes to all"): with A = cos(nπX) cos(mπY), B = cos(mπX) cos(nπY), X and Y across the square from 0 to 1 (the square trap's square, inscribed in the unit circle), the still lines of A − B = 0 inside it, and its outline; beyond it, the outline | one mode: mixes the pair, f = cos φ (A − B) + sin φ (A + B) ((n, m) and (m, n) ring at the same pitch, so every mix is a mode, as cos mθ and sin mθ are for the round drum, whose mix is its turn): the classic figure at 0°, the straight grid of A at 45°, the other figure (A + B) at 90°, B's grid at 135°, the same lines again from 180°; two modes: blends their classic figures as the round drum does | Mode (n, m, 0 to 8 each, n ≠ m); Second mode (off, or any n ≠ m); suggested pairs, as the round drum's                                                                                       |
| Vibrating polygon (`polygon-wave`) | a regular polygon, corners on the unit circle, whose edges are strings pinned at the corners, each in its k-th mode: an edge's points move out along its normal by a L sin(kπt) (t from one corner to the next, L the edge's length)                                                                       | a standing wave, each edge's swing cos φ, the edges together (the polygon breathes: k = 1, a rounded polygon, then a curved star), alternately (even sides only: half bow out as half bow in), or in turn (edge j's swing cos(φ − 360°·j/n): the swell walks round the frame, one edge every 360°/n)                                                                                                           | Sides n (3 to 12), Mode k (1 to 8), Amplitude a (a part of the edge, below where bowed-in edges meet at the center: 1/(2 tan(180°/n)) less a margin), Edges (together, alternately, in turn) |

How each is measured (first order where the curve is not lines and circles, as the sine wave is):

1. The ring: |ρ − r(θ)| / √(1 + (r′(θ)/ρ)²).
2. The ripples: exactly, the distance to the nearest circle r_k (inside the innermost, to it; past the
   last circle inside the escape circle, to that one). ⛔NOT UNBOUNDED: the trap measures every z the
   orbit visits below the bailout (|z| up to 256, `bail2_of`; `aux_step` before the escape test), and
   rings without end put every such point within half a spacing of a ring, so the outside turns to
   noise, with the escaping point measured or not (`ripples_fill.py`, `ripples_fill.png`, 2026-12-08).
   Rings out to the escape circle fill the view and stay clean. In the trap's frame the last ring is
   the last inside (2 + |center|) / size, so the rings cover the escape disk wherever the trap sits;
   for a formula with another escape radius, its own (step 1 checks Multibrot and Julia).
3. The drum with one mode: EXACTLY, and with no Bessel function: the nearest of its m lines through the
   center (the zeros of cos mθ) and its circles at radii j_mk / j_mn, k ≤ n (a table of J_m's zeros
   in the code). With two modes the still lines curve: |f| / |∇f|, f from a table of J_m over the
   radius uploaded with the reference buffer after the outline (the outline's base row is the
   pattern), and the rim's distance beyond the rim. Any (m, n) for the second mode: the table covers
   m 0 to 8 out to j_8,4.
   The square plate: |f| / |∇f| with the gradient in closed form (cosines and sines only, no table),
   the nearer of that and the square's outline inside the square, the outline outside it. With n = m,
   A − B is zero everywhere: the mode row refuses it (n ≠ m).
4. The polygon: w's edge j from its angle (one atan2, the sector), then in that edge's frame (u along
   it, v out from it) |v − y(u)| / √(1 + y′(u)²), y = a L sin(kπu/L), for edge j and its nearer
   neighbor, the nearer of the two: an edge leaves its corner at atan(akπ) to the straight edge and
   crosses the corner's ray from the center once akπ > cot(180°/n) (a triangle's at ak > 0.18, a
   square's at 0.32). Past a corner along the edge, the corner's distance. The corners are pinned, so
   the outline is closed at every phase and the corners are its still points; with k odd an edge is
   mirror-symmetric, with k even an S (a square's S edges make a pinwheel whose sense flips every half
   swing), so one rotate-into-the-sector form serves every k rather than the hexagon's reflections.
   ⛔NOT A WAVE RUN ROUND THE PERIMETER: each edge moved along its own normal, the corners part, gaps
   where the outline bows out and crossings where it bows in, which the distance would need joins
   for (`sheet2.png`, eighth panel).

What the work changes (the rules §11's trap work left, kept):

1. **Placement.** `TrapPlace` gains `wave` (standing or running), `lobes`, `amplitude`, `rings`,
   `drum_shape` (round or square), `mode` and `mode2`, and for the polygon `sides`, `edge_mode` and
   `edges` (together, alternately, in turn), each with a default of its own (as the sine wave's
   overlaid count has: a value carried from another shape must not change a picture). The polygon
   shares the ring's `amplitude`, clamped to its own bound; the square drum reads `mode` as (n, m),
   a pair carried from the round drum clamped into its range and kept apart (n ≠ m). `for_shape`
   resets what a shape ignores, and keys hash the rest.
2. **The GPU uniform.** A trap's row (`TrapU`) is full, eight words, and its count word carries one
   integer; the new shapes need a float and more integers. One more vec4 a trap in the iterate
   uniform (amplitude, the packed counts: lobes or rings or sides with the edge mode and the edges'
   motion, the second mode), in every pipeline's layout: a uniform change, so every pipeline compiles
   anew once; measure the cold start and every frame's speed.
3. **Tiers.** The ring, the ripples and the polygon in `Waves` if their code there costs the sinc and
   square wave frames under 2% (measured), else a tier of their own; the drum, round and square, in
   a new `Drum` tier (its table reads and gradients), compiled only into frames that draw it.
4. **The CPU twin** (`TrapType::unit_dist_at`) for each: the BLA aggregates and the self-test's judge
   read it.
5. **The phase.** The standing ring, the ripples and the polygon are `phased` (their phase is their
   wave's, not a turn). The running ring turns, 360°/n every 360°, and the drum with one mode turns
   by its symmetry, 180°/m: both depend on the placement, not the shape's row (`TrapSpec::period` is
   per shape today: a period read from the placement). The square drum and either drum with two
   modes are `phased`. The pivot works as for every shape.
6. **Pricing** (the live trap walk, `trap_price_weight`): the ring, the ripples and the polygon at the
   shapes' price if their measured steps allow it (the polygon's atan2 and two sines); the square
   drum's step and the round drum's two-mode step measured and priced on their own.
7. **Place on the cycle:** each is closed (the ring, the ripples' size, the round drum's rim, the
   square drum's outline, the polygon's corners) and is scaled through the cycle point.
8. **Plumbing,** as the pivot's: the session (the trap's and the inside's own), view-file keys, tour
   fields and TOURS.md, the command line (`--trap ring-wave|ripples|drum|polygon-wave`,
   `--trap-wave standing|running`, `--trap-lobes N`, `--trap-amplitude A`, `--trap-rings N`,
   `--trap-drum round|square`, `--trap-mode M,N`, `--trap-mode2 M,N`, `--trap-sides N`,
   `--trap-edge-mode K`, `--trap-edges together|alternate|turn`, and the inside's), the panel's rows
   shown per shape (the drum's suggested pairs as a menu beside its modes; alternately offered only
   with even sides, and n = m refused on the square drum: ⛔egui shows no hover text on a disabled
   widget, so say why beside it), the shapes' names; the new messages in all 14 languages.
9. **Tests:** unit (each CPU distance against a brute-force distance to the sampled curve; each
   shape's symmetry and phase loop; the running ring at φ + 360°/n is the ring turned one lobe; the
   ripples' rings stop at the escape circle; the drum's lines and circles at J_m's zeros; two modes'
   still set where f = 0; the square drum's classic figure through the diagonal X = Y, where A = B,
   its figure the same again 180° on, and its distance on the outline 0; the polygon's corners on its outline at every phase, together's n-fold
   symmetry and alternately's n/2-fold, in turn at φ + 360°/n the shape turned one edge), the
   self-test's `trap-place` rows per shape (the GPU against the CPU twin, as F4 part 3's), the
   coloring matrix's trap cells, UI walk steps for the new rows (in English, en-XA and a long
   language), and the trap matrix's speed on the RTX 3080, RTX 3070 and RX 6800 XT.

| Order | Step                                                                                                                                                                                                                                                                                                                                       |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1     | The defaults, in the NumPy prototype: lobes and amplitude, the ripples' count and their reach for Multibrot and Julia sets, both drums' modes and suggested pairs (and the square's phase cycle, looked at moving), the polygon's sides, mode and amplitude, at the overview, the seahorse, a deep minibrot and a Julia set, looked at 1:1 |
| 2     | The placement fields and the uniform row, with no new shape: every picture bit for bit as before (the gate)                                                                                                                                                                                                                                |
| 3     | The vibrating ring, standing and running                                                                                                                                                                                                                                                                                                   |
| 4     | The ripples                                                                                                                                                                                                                                                                                                                                |
| 5     | The vibrating polygon                                                                                                                                                                                                                                                                                                                      |
| 6     | The round drum with one mode (exact)                                                                                                                                                                                                                                                                                                       |
| 7     | The square drum (no table), one mode and two                                                                                                                                                                                                                                                                                               |
| 8     | The round drum with two modes (the J_m table), and both drums' suggested pairs                                                                                                                                                                                                                                                             |
| 9     | The translations, CHANGELOG, Help, the gate (self-test, both cards' walks, PLUTO)                                                                                                                                                                                                                                                          |

Nothing is left to ask before the work starts: the user answered every question on 2026-12-08.

### §12 as built (`feat/standing-waves`, from 2026-12-10)

1. **Step 1, the ring and the ripples** (2026-12-10): `circular-waves/defaults_ring.py` drew the ring
   (standing at 0° and 60°, running at 30°; lobes 3, 6 and 12; amplitude 0.15, 0.3 and 0.5) and the
   ripples (2, 4, 8 and 16 rings; phase 0° and 180°) at the overview, the seahorse valley, the
   period-3 minibrot whole and a Julia set (c = -0.8 + 0.156i), looked at 1:1. The plan's defaults
   hold: six lobes and 0.3 read clearly at every view, 0.15 is faint and 0.5 crowds the set; four
   rings stay clean where eight and sixteen turn busy. ⛔A frame INSIDE a minibrot shows nothing of a
   trap but rays from its center: frame a minibrot whole. The drums' and the polygon's defaults are
   still to look at (their steps).
2. **Step 2** (2026-12-10): `TrapWaves` (core) on `TrapPlace::waves`, reset to its defaults by
   `for_shape` for every shape that reads none (`TrapType::reads_waves`, none yet); `TrapWaves::words`,
   the shader's four words a trap (`trap_wave`, `trap_in_wave`: two rows at the end of the iterate
   uniform, so no field moved), zeros for such a shape; the placement's key bits 7 words to 11 (the
   keys live in memory only). Gate: 21 `--render`s (every shape, a moved, a phased, a pivoted trap, the
   tail, the inside's own trap, a Julia set, 1e12x, two non-trap methods) bit for bit the old build's,
   RTX 3080.
3. **Step 3, the vibrating ring** (2026-12-10): `TrapType::RingWave` (`ring-wave`, GPU id 12), in the
   Waves tier. Its distance (`ring_wave`, the shader's `trap_ring_wave`): the planned first-order form,
   ⭐held to the band 1 ± |a| the ring lies in, so a point nearer the center than 1 − |a| is at least that
   far. Without it the first-order form falls to 0 at the center (r′/ρ grows without end; in f32 it
   overflows), and every orbit passing near 0 drew as on the ring; against a brute-force distance to the
   sampled curve (`circular-waves/ring_dist_check.py`) twelve lobes' median error went from 0.29 to
   0.04. At ρ = 0 exactly, 1 − |a| (WGSL leaves atan2(0, 0) to the implementation). Standing: phased,
   the swing a·cos φ in the shader. Running: `TrapType::phase_rule` folds the phase into the turn,
   360°/n a full wave, as the plan said; no shader code of its own. The lobes ride `trap_harm` (the
   count, `TrapPlace::count`), the amplitude `trap_wave`; each shape packs only what it reads
   (`TrapWaves::words`). Closed (`unit_radius_waves` for Place on the cycle). Measured on the RTX 3080:
   the GPU's trap lane against a float64 twin at the overview, median relative error 2e-7 (the circle
   trap's tail of diverging boundary orbits, 186 pixels over 1e-3, the same for the ring at amplitude 0,
   and the ring's own close to it); its step costs 1.34 direct steps (the neck at 1e3x, 800x500, 50,000
   iterations, 146 ms against Smooth's 62.5; the circle 0.37 in the same runs), priced 1.5; the square
   wave's frames with its code in the tier, +0.7% over eight alternated rounds (+2.0% over the first
   three), the sinc's −0.5%: in Waves. The gate's 21 renders still bit for bit. Plumbing: the session
   (`trap_wave`, `trap_lobes`, `trap_amplitude` and the inside's), view keys, tour fields and TOURS.md,
   `--trap-wave|lobes|amplitude` and `--interior-trap-…`, the panel's Wave, Lobes and Amplitude rows,
   nine messages in all 15 languages (drafts). Self-test cases in `trap-place` and the BLA fold group.
   ⛔Not run yet: the self-test, a UI walk with the new rows, PLUTO (the session was locked).
4. **Step 4, the ripples** (2026-12-10): `TrapType::Ripples` (`ripples`, GPU id 13), in the Waves tier,
   phased, not turned (round), closed (its size is its outline: Place on the cycle scales it). Exact
   distance (`ripples`, the shader's `trap_ripples`): the nearest of r_k = (k + off)/N, rounded as +0.5
   and floor in both (WGSL's `round` breaks ties to even), held to ring 0 and the last. The last ring is
   the placement's (`TrapPlace::wave_words`, `ripples_last`): the last inside the escape circle, radius
   2 about the origin (`ESCAPE_REACH`), which reaches (2 + |center|)/size of the trap's units from its
   center, clamped to 4095 rings; it rides `trap_wave`'s third word, the rings `trap_harm`. ⛔`words`
   moved from the settings alone to the placement for this. RTX 3080: the trap lane against a float64
   twin, absolute error median 6e-8, 99th percentile 1.4e-6 (relative errors run larger, as every
   ripple distance is small; the 0.4% of pixels over 1e-5 are mostly late or never escaping orbits,
   where the f32 and f64 orbits part); the step measured 0.80 direct steps (112 ms against Smooth's 62,
   six rounds), priced 0.9; with its code in the tier the square wave's frames +0.1%, the ring's +1.3%
   (six alternated rounds each): in Waves. The gate's 21 renders and two ring renders bit for bit the
   step before's. Looked at: the overview and a Julia set, rings out to the escape circle and a smooth
   outside beyond it. Plumbing as the ring's (`trap_rings`, `--trap-rings`, the Rings row, three
   messages in 15 languages); unit tests (the nearest ring, the phase, the last ring from the center
   and size, clamps, closed) and self-test cases. ⛔Not run yet, as the ring's: the self-test, a UI
   walk, PLUTO.
5. **Step 5, the vibrating polygon** (2026-12-10). Step 1 for it first
   (`circular-waves/defaults_poly.py`, the four views): five sides, mode 1, together, at the shared
   amplitude; ⭐the amplitude held under 0.75 of where bowed-in edges meet at the center
   (`polygon_amplitude_max`), not the prototype's 0.9: at 0.9 the triangle's star collapsed onto its
   center and broke a minibrot up. `TrapType::PolygonWave` (`polygon-wave`, GPU id 14): the sector's
   edge and its nearer neighbor, first order in each edge's frame. ⭐Two fixes to the planned form,
   both found by the unit tests: past a corner the corner's distance, but "past" across the CURVE's
   normal there, not the straight edge's (across the straight edge's normal the field jumped by
   √(1 + y′²), 27% at amplitude 0.3: the prototype's faint straight lines from the corners); and each
   edge's first-order distance held to its band |v| ≥ |amp| (a hexagon in mode 3 had a median error of
   16% against brute force without it). Alternately is together for odd sides (`for_shape`); the panel
   grays it out and says why beside it. Place on the cycle: the outline's radius along the ray by
   halving. RTX 3080: the trap lane against a float64 twin, absolute median 1e-7 (99% 2e-6; ~0.5% over
   1e-5, as the circle's diverging orbits); its step measured 2.65 direct steps (224 ms against Smooth's
   61), priced 3.0. ⛔IN THE WAVES TIER IT SLOWED THE OTHER WAVES' FRAMES 9-10% (the ring 142 to 155 ms,
   the square wave 145 to 160, six alternated rounds): over the plan's 2%. ⛔Nor in the outline's: there
   the outline's code made the polygon's own frames 80% slower (218-229 ms to 404-409, four rounds),
   though the polygon's code cost the outline's only 0.3%. ⭐So a tier of its own, `TrapTier::Polygon`
   (`TRAP_EDGE_WAVES`), BETWEEN the waves' and the outline's: its pipelines carry the waves' code and
   not the outline's, and the outline's carry it. Measured again, four alternated rounds: the polygon
   220.6 ms against 221.7 in the waves' tier, the outline +0.7%, the square wave 0, the ring −0.3%.
   The start-up worker builds its pair after the waves', and the trap windows' chunk pipelines for it.
   ⛔Five tiers need a third bit for the tier in the constants maps' index, where the period walk's bit
   was: the maps, the pipeline slots and the custom formula's pairs are now strided by `TIERS`, and a
   unit test checks every combination of switches whole (`every_switch_combination_has_its_own_...`).
6. **Step 6, the round drum with one mode** (2026-12-10). Step 1 for it first
   (`circular-waves/defaults_drum.py`, the four views): (3, 2) as planned, three diameters and one
   circle inside the rim, clear at all four; (2, n) plainer, (6, 3) on crowded. `TrapType::Drum`
   (`drum`, GPU id 15): exactly, the nearest of its m diameters (ρ·|sin| of the angle from the nearest
   one), its circles and its rim, beyond the rim the rim. ⭐No table in the shader: J_m's zeros are
   core's (`BESSEL_ZEROS`, mpmath, checked against scipy and by a unit test against J_m's series), and
   the CPU sends the mode's circles inside the rim, at most three, as f32 in the shape's words
   (`drum_radii`; m in the count). A phase turns it by its symmetry, 180°/m every 360°
   (`phase_rule`); with m = 0 a phase does nothing and the panel offers none (`TrapPlace::takes_phase`
   now asks `phase_rule`). Closed: its rim. Its own tier, `TrapTier::Drum` (`TRAP_NODAL`, not
   `TRAP_DRUM`, the shape's id), between the waves' and the polygon's: in the waves' its code slowed
   the ripples' frames 4.4% (108.3 to 113.1 ms, six rounds); in its own, the ripples −1.7%, the
   square wave +0.3%, the polygon +1.5% (its pipelines carry the drum's now), the outline −0.1%. Its
   step 1.38 direct steps (146.5 ms in its own tier, against Smooth's 63), priced 1.5, as the ring.
   RTX 3080, headless: the trap lane against a float64 twin at five modes and phases (m = 0 and 8
   among them), absolute median 6e-8 (99% 1e-6; ~0.3% over 1e-5, the circle's boundary-orbit tail);
   the gate's 21 renders, a polygon and an outline render bit for bit. Rows: Diameters and Circles
   (`--trap-mode M,N`, keys `trap_mode_m`/`_n`). The square plate and a second mode (steps 7 and 8)
   are reset by `for_shape` until then. ⛔The first full beta.2 self-test (on step 5: 863/865, goldens
   37/37) failed two literals from step 3 that left the inside's wave at its default or equal in both
   halves of a round trip: fixed here.
7. **Step 7, the square plate, one mode and two** (2026-12-10). Step 1 for it first
   (`circular-waves/defaults_square.py`: the plates alone, then the four views): the classic figures
   read as Chladni's, the phase cycle runs classic, A's grid, the other figure, B's grid as planned,
   and the shared default (3, 2) reads clearly (the same lines as (2, 3)), so the plate keeps it. ⭐The
   mode is `[m, n]` for both drums, the plate's A = cos(nπX) cos(mπY) (the plan wrote it (n, m)), so
   `--trap-mode M,N` and the keys mean the same letters on both. `DrumShape` keys `round`/`square`;
   `plate_mode` keeps m and n apart (equal: n up one, down one from 8); the panel refuses an equal pair
   and says why beside it for two seconds. The second mode is `mode2`, (2, 5) when first turned on, its
   numbers not kept while off. Its phase is its own (`phase_rule`: phased). Exact outside (the square's
   outline); inside |f| / |∇f| with the gradient in closed form, the nearer of that and the outline.
   ⭐First order is close by its lines and long far from them: within 0.03 of a line the median error
   is under 2% (90% under 9%), by an antinode, where the gradient vanishes, it reads half as far again
   (`plate_err.py`); a floor on the gradient (`plate_floor.py`, κ 0.2 to 0.5 of its largest) cut that
   only by losing the near lines' accuracy, so none. Its own tier, `TrapTier::Plate` (`TRAP_CHLADNI`),
   chosen by the placement (`tier_for`), between the drum's and the polygon's: in the drum's its code
   slowed the round drum's frames 4.3% (144.5 to 150.7 ms); in its own, the round drum +0.1%, the
   polygon −1.1%. Its step 1.41 direct steps with one mode (147.5 ms), 1.63 with two (161.0), priced
   1.5 and 1.8 by the placement (`trap_place_steps`; `trap_steps` takes the placement now, not the
   count). RTX 3080, headless: against a float64 twin at six modes and phases, two blends among them,
   absolute median 5e-8 (99% 1.2e-6); the gate's 21, a round drum and a polygon render bit for bit.
   Looked at the overview with one mode and two, and the antenna's minibrot ((1, 3) has a line along
   y = 0 at every phase: the real axis's orbits draw a bright streak, as the cross does).
8. **Step 8, the round drum's second mode and both drums' suggested pairs** (2026-12-10). Step 1
   (`circular-waves/defaults_drum2.py`, an even blend, 45°, at the overview; the minibrot's sheets
   were stopped, scipy's Bessel per orbit point being too slow there): the default second mode (1, 3),
   and six pairs a drum, each unlike the others (`DRUM_PAIRS`, `PLATE_PAIRS`), in a Suggestions menu
   beside Second mode. ⭐The table as planned, smaller: not J_m for every m but the frame's two modes'
   radial profiles, R(r) = J_m(j_mn r) and R′, 512 samples over the radius (`drum_table`, core's own
   J_m by its series, checked against the series in the tests and scipy in the prototype), appended to
   the reference buffer after the outline, the trap's then the inside's (`drum_table_modes`), live (a
   key, `last_drum_tables`) and in exports; the drum's third word says where (`trap_wave_rows` fills
   it in; core leaves 0, so no key moves with the buffer). R by cubic Hermite, R′ linearly
   (`drum_table_at`; the shader's `trap_drum_table` the same): R within 2e-6, R′ within a part in a
   thousand of its largest. The CPU twin reads the same table (`with_drum_table`, cached a thread), so
   GPU and CPU agree to f32's reach. ⛔Found here, a step-7 bug: a second mode equal to the first (on
   the plate, also its swap, whose figure is the first's negated) blends to nothing at one phase and
   leaves the whole drum still; `second_mode` keeps them apart and the panel refuses such a pair,
   saying why. In the Chladni tier (renamed from Plate: the square plate and the two-mode drum), its
   code cost the plate's frames +1.7% (one mode and two), the round drum −0.5%, the polygon +0.45%
   over twelve rounds (+2.1% in a first six, noise). Its step 2.11 direct steps (192.3 ms), priced
   2.5. RTX 3080: against a float64 twin at five pairs and phases, absolute median 6e-8 (99% 1e-6);
   the gate's 21, a round drum, the plate's two and a polygon render bit for bit; the live window
   (`--shot` of a two-mode view) draws it as the export does.
9. **Step 9, the gate** (from 2026-12-10). ⛔The full self-test's coloring matrix found the round
   drum's BLA render 92% apart from its plain one at `burning-ship-deep-2e28` (every other trap there
   within a few percent). The cause, in f32: the distance to a diameter was ρ·|sin(a − θ)|, and near
   90° atan2's angle moves in steps of about 1e-7, so a point 3.4e-9 off the vertical diameter read 0
   there; the CPU's f64 trap minimum, which BLA folds over the spans it skips, read 3.4e-9. Now the
   point's projection on the diameter's normal, |cos θ·y − sin θ·x|, with |x| exactly for the vertical
   diameter (`drum_diameter_dist`; the shader's `trap_drum_diameter`). ⛔WGSL: the first version's
   sector index, a signed `%` of a negative k, behaved as unsigned on the RTX 3080 and picked the
   wrong line (errors up to 0.26 against the twin); now `u32(k + 2m) % m`. After: old and new builds
   agree to 5e-7 away from that case; the twin's check as before ((3,2) 196 samples over 1e-5, (5,4)
   186, (8,1) 187, (1,2) 217); BLA against plain at the deep Burning Ship 1,588
   px of 64,000 (the circle's 2,867, the ring's 4,310, the polygon's 2,970). ⛔PLUTO's battery on
   dev.72 (the RTX 3070) found the step-7 plate's `trap_plate_fields`, which returned
   `array<vec3<f32>, 2>`, refused by DirectX 12: naga's HLSL declared it as returning float3, FXC
   failed the whole module (X3017) and every DX12 start panicked; Vulkan, where everything else here
   ran, takes it. Reproduced on the RTX 3080; now a struct (`PlateFields`), the plate's pictures bit for
   bit as before (six views), the GPU primitive self-test's DX12 sweep as main's; a test keeps any
   function from returning an array (`wgsl_portability_tests`).

## 13. G1 for 0.4.0-beta.2: the inside by its distance (2026-12-12, `feat/interior-de`)

The user (2026-12-11), after the Fractal Forums thread "Julia set outlines: why bother with inverse
iteration method?": "yes, let's work on these items next as part of beta 2" (interior distance
estimation, convergent custom formulas' basins, a mean |z| for coloring hooks). This is the first.

**The prototype** (`local/research_notes/Fractal coloring methods/prototype/interior_de/`, `ide.py`): the
formula of the TODO entry (2026-08-14's attempt) holds its anchors: c = 0 gives d = 0.5 (the true distance
0.25; a distance estimate is within a factor of about 2), the period-2 nucleus 0.25, and near the
cardioid's neck no period is found (one flat color, as intended). Shaded by log2 of the distance in
pixels, every component, satellites included, draws a clean gradient toward its edge; no mottle once the
period is found with a tolerance.

**The plan.**

1. **Inside: Distance** (`InteriorMode::Distance`, key `distance`, `InteriorShading::Distance`), beside
   Solid, Trap, Basin and Period, as §9's Inside combo foresaw. The interior palette at log2 of the
   distance in output pixels times the interior's rate plus its offset, as Basin and Trap read their
   values; one color where no period was found.
2. **D3's walk computes it.** The walk (`period_walk_direct`, `period_walk_pert`) already starts on the
   cycle, steps one period and accumulates log2 |λ|; with Distance it also carries the three other
   derivatives (∂c, ∂z∂z, ∂c∂z, in floatexp: they grow as the component shrinks) and hands back
   log2(d / texel) where it handed back log2 |λ| (which Distance does not read). So the value travels
   exactly where the period's lanes already go: the single passes' aux, and from a chunk pass's exit
   through the meta texel to the resolve (`period_aux_resolved`). The handoff that sank 2026-08-14's
   attempt (the resolve had no `c`) does not arise: the walk has `c`, and the resolve only reads a
   number. A `tail_on` bit (16) says to compute it; Period frames keep their arithmetic and text paths.
3. **Where.** Where D3's period is found: the direct and df32 loops, `z^d + c` (d from 2 to 8, item 5),
   the parameter plane (item 6), no masses, no custom formula. Floatexp and the rest: one
   color, as Period. Every switch that asks "does the inside need the walk" asks
   `InteriorMode::walks()` (Period or Distance): the walk pipelines, the whole live iterate, the
   chunked exports that keep the repeat check, the zoom video's refusal.
4. **Checks.** A CPU twin (`cycle::interior_distance`, the anchors as unit tests); the self-test's
   period-inside group: the GPU's distance against the twin on direct and df32 views, chunked as one
   pass bit for bit, and frames without Distance bit for bit as main's; a walk step with the Inside
   combo on Distance; PLUTO.

**As built (2026-12-12).**

5. **The families.** The walk's formulas are `z^d + c` for d from 2 to 8 (the `fam_holo` families are
   Multibrot 6 to 8, plain powers), so all of them take the distance, not only d 2 to 5.
6. **A Julia view: one color.** Its pixels share `c`, so the parameter plane's estimate would give its
   whole inside one value; a Julia set's own interior distance is by the starting z, another estimate.
7. **⛔The Multibrot nucleus.** For d ≥ 3, f'' is 0 on the main component's cycle at c = 0, so the
   denominator vanishes there and the estimate runs off to infinity nearby (the CPU twin says `None`
   at exactly 0): the palette wrapped into rings at the center. The color pass caps the distance at 16
   times the output's size. ⛔Not the output's size itself: zoomed into a component every distance was
   past it and the whole view drew one flat color.
8. **Checked (RTX 3080).** The twin's unit tests: the anchors, the main cardioid's closed form
   (d = (1 − |λ|²)·|1 − λ| / 2), the period-2 bulb within a factor of 2 of its true distance and going
   to 0 at its edge (three of the four fail when ∂z is advanced first). The self-test's period-inside
   group 12/12: the GPU's log2 distance within 0.0007 of the twin's on the Mandelbrot set and Multibrot
   3 (direct) and a period-159 minibrot at 3e6x (df32), chunked frames (2 and 77 passes) their one pass
   to the texel; sabotaged the same way, the three comparisons fail (off by up to 2.7). Without
   Distance: the 32 gate renders, and Period (direct, Multibrot 3, two minibrots, shaded by the trap) and
   a Julia set's basins, bit for bit as main's build 8485 in PNG and EXR; `--gputest` the declared lines.
9. **Cost.** As the period at the overview, the period-2 bulb and the df32 minibrot; about twice the
   period's at a minibrot at 300x (38 against 20 ms, 960x720), whose large inside walks a moderate period
   in floatexp. Frames without Distance are untouched.
10. **The period's own speckle.** Inside a minibrot (300x) the period finds a multiple of the period,
    or none, at scattered pixels (main's build draws the same speckle in Period); in Distance a multiple
    gives about the same distance, so only the pixels with no period show (one color), near the
    nucleus. And a view at a minibrot's nucleus in df32 (the airship at 1e8x) finds no period at all,
    in Period as in Distance. D3's, not this step's.
11. **⛔The live band had no walk (a D3 bug, found here).** In the df32 range the live view renders in
    floatexp with BLA (`band_bla`, `BAND_FLOATEXP`), whose loops never walk the cycle: an inside colored
    by the period drew one flat color there in the window (main's build 8485 too, while its exports
    colored it), and by the distance nested squares (the inside's lanes held what the BLA left). PLUTO's
    live shots of the period-159 minibrot at 3e6x showed it first. `band_bla_if` now keeps the df32
    loop for an inside that walks: the window draws Period and Distance as exports do (whole frames, as
    D3's are; the longest iterate pass 55 and 67 ms there, 40,000 iterations).
12. **DX12** (FXC compiles the walk with the distance's floatexp struct): Period and Distance at the
    overview and both minibrots as Vulkan's, at most 0.01 of mean difference (a few boundary pixels).
    **PLUTO (dev.78):** the period-inside group passes on the RTX 3070 and the RX 6800 XT with the
    3080's numbers (the distance within 0.0007 of the twin's); live shots of the three views on both
    cards draw the inside alike (identical but for the exterior's chaotic pixels).
13. **The live palette fit varies.** Live shots of the df32 minibrot with "Normalize deep colors" on
    landed on different palette windows run to run (this branch's two shots 42 apart in mean, main's
    three within 5); with the fit off the two builds' shots are identical to the pixel.
14. **⛔A trap's tail left on blacked the inside (a D3 bug, found here).** The full self-test's round
    trip failed for every distance method with the Distance inside, 4 levels off, restored by
    `trap_tail`. The tail stays in an export request whatever the method (the shader ignores it
    without the trap, `trap_tail_row`), but `period_chunks` read the setting alone: a period frame with
    a stray tail took the plain three-target windows, which keep no repeat check, so the walk never ran
    and the inside drew black, Period as Distance (main's build 8485 too, in every rendered image).
    `ExportRequest::trap_tail_on` (set AND the trap accumulated) now gates `period_chunks` and
    `trap_chunks`. A period-inside check renders the overview with and without a tail of 64 for both
    insides: before the fix 2372 of 25,600 texels differed (every inside one), after it none. The
    failing round trip had also doubled the self-test's time (386 s to 1809 s for that group: it
    re-renders once per changed setting to find the culprit).

## 14. The mean |z| for coloring hooks, for 0.4.0-beta.2 (2026-12-12, `feat/shape-modulus`)

The third of the Fractal Forums items the user put in beta.2 (2026-12-11; the thread on Julia
outlines): Jux colors by tanh of each orbit's mean |z|, and a hook could not reach any such value.

1. **A fifth orbit-shape kind, not a sixth statistic.** The four aux lanes are taken (stripe,
   triangle, trap, angle); F3's shape already shares the stripe's lane, with its BLA aggregate, chunk
   state, tail and fit. `ShapeKind::Modulus` (key `modulus`, "Mean |z|"): the term |z_n| where each
   step lands, weighed by the window there and the step ramp, as the areas are. The ramp keeps a
   settled orbit's mean off the iteration limit (the unit test `a_settled_orbit_reads_the_same_at_
   any_iteration_limit` holds every kind to it); a plain mean, as Jux takes, would drift with it.
   `shape_value` maps it linearly, −8 + 30.4 m (m from 0 to 2.5, the window fading past |z| = 2).
2. **The kind needs a third bit:** `aux_on` bits 23-25 (`& 7`), 25 to 31 were free.
3. **Hooks read `l.shape`, the kind's own mean**, not the lane's mapped value: the color uniform gains
   a row with the kind (`ColorUniforms::shape_kind`), and the hook interface's `shape_mean` undoes
   `shape_value` per kind. A hook that reads `.stripe` and `.shape` together does not build (one
   lane). While a hook reads the shape, the panel shows the Shape rows whatever the method,
   `lane_tail` takes the shape's tail, and a view keeps the kind and the tail (`shape_used`); the
   stripe's settings likewise for a hook that reads `l.stripe` (`stripe_used`, which only asked
   the method and Smooth's textures before). Example hook `mean-z.wgsl`: `palette(tanh(l.shape *
   p2()) * p1() + palette_offset())`.
4. **Not done:** a hook cannot choose the kind itself (a `// @shape` line); the Shape choice is the
   view's.
5. **Checked (RTX 3080, Vulkan).** Self-test `orbit-shape` 26/26: Mean |z| against core's
   `ShapeSum` along each pixel's orbit in arbitrary precision, direct, df32 and floatexp with BLA,
   without the series and without BLA: 0.00% of the frame's spread at the median, at most 0.5% at the
   90th percentile, its worst pixels (11 to 32%) like the other kinds'. Self-test `hook`: each kind's
   hook (the kind's map of `l.shape` through `palette_map`) within 0.00 levels of the Orbit shape
   method; `l.shape` as a gray is the same bit for bit under Smooth, Orbit shape and Stripe.
   Sabotaged (Mean |z| unmapped by 30 for 30.4; the view rules without the hook), the hook check
   failed (6.58 levels) and the round trip's two new drawings failed in every format (21 and 20
   levels off, the second restored by `orbit_shape`). Unit tests 2858.
6. **Pictures.** Mean |z| fills the overview's frame: an orbit that starts past |z| = 2 reads its own
   |c| while the window fades it, a gradient where spike and area are flat. In the seahorse valley its
   texture is neither spike's nor area's; at 1e20 the method draws a full texture. The example hook
   cannot fit itself to the screen: rate 8 and sharpness 1 suit the overview and the seahorse
   valley; deep, the rate has to rise (the means of neighboring orbits differ by a few hundredths).
7. **DX12.** `--gputest` as main's (its 108 FAIL lines are the backends' diagnostic sweep). Mean |z|
   and the hook as Vulkan's at the overview and in the seahorse valley (a few hundred boundary pixels
   apart). At the star at 1e20 the hook differs in 1.2% of pixels (chaotic ones) and the method in 89%,
   by 2.1 levels on average: the fit's window moved a bucket. Mean |z|'s spread there is about 19 of
   the histogram's 1216 buckets (spike's 29, whose frame moved 0.27). Every DX12 render of an
   orbit-shape frame spends 5 to 6 minutes in FXC and fails the log check's hang count, main's build
   8485 too (390 s against this branch's 307 to 326 s).
8. **The full check** (d19925e4, RTX 3080): unit tests 2858; the self-test 903/903 and 37/37 golden
   images; the uitest walk 283 steps, main's five warnings and one failure, `sheet-shape-cells-fitted`,
   which counted 4 shape cells (now `ShapeKind::ALL.len()`; the method-sheet steps alone then 11/11,
   Mean |z|'s cell fitted with a luma spread of 74).
9. **Not checked:** PLUTO's cards; the uitest walk has no Mean |z| step of its own.

## 15. Mean step, Path length, a sequential palette and the inside by the orbit's shape (2026-12-19, `feat/orbit-path-inside`)

The user, 2026-12-18, after a CPU prototype of each orbit's path
(`local/research_notes/Fractal coloring methods/prototype/orbitshape/pathlen.py`, sheets
`out/path-*.png`): "add all three options not already in the app". The sheets colored the outside and
the inside of every panel; in the app Orbit shape colors only the outside. Asked, the user chose to
add the inside in the same branch (2026-12-19: "All in one branch").

1. **Mean step, a sixth kind** (`ShapeKind::Step`, key `step`): the term `|d_n| = |z_n − z_{n−1}|`,
   weighed as the swept area is (the window at both ends of the step, times the step ramp), so an
   escaping orbit's steps fade out and a settled orbit's stop counting. Measured on the prototype's
   five views (2,000 to 30,000 iterations): 0.003 to 3.4 a step. `shape_value` maps it as the areas
   are, linear below about 0.03 and logarithmic above: −8 + 13.8 asinh(30 m), 0 to 4 across the
   histogram's domain.
2. **Path length, a seventh kind** (`ShapeKind::Path`, key `path`): the same weighted sum, NOT
   divided by its weight: the length of the path the orbit travels while it counts. Its statistic is
   the sum (`ShapeKind::totals`, `ShapeSum::stat`); `shape_value` maps its log, 12.7 + 6.9 log10 s, s
   from 1e-3 (−8) to 1e8 (68). The prototype's views ran −2 to 4.3. ⚠The shader's f32 sum stops
   growing near 2^24 ≈ 1.7e7 (log 7.2), where a step of about 1 no longer adds anything: a bulb's
   inside at tens of millions of iterations reads its ceiling. With a tail the sum is the tail's
   (each step keeps `1 − 1/length` of the sum before it), about the length times the mean step.
3. **The inside by the orbit's shape** (`InteriorMode::Shape`, key `shape`, "Orbit shape";
   `InteriorShading::Shape`, `INTERIOR_SHAPE`): an interior pixel's shape value, the Orbit shape
   method's own kind and tail, through the inside palette, ALWAYS fitted to the inside's own range
   (the 1st to 99th percentiles of `CTR_TRAP_HIST_IN`, which the shader already counts for the shape
   wherever the trap does not color the inside), `INSIDE_FIT_CYCLES` sweeps from the inside's offset.
   - **Under the Orbit shape method only.** The shape takes the stripe's lane (`lanes_resolved`); a
     shape inside under Stripe, Smooth's stripe texture or a hook reading `l.stripe` would take it
     from the outside. So `interior_of` gives a stored Shape inside as one color under every other
     method (the choice is kept for a return), and the Inside list grays it there, saying why. Under
     Orbit shape the frame already holds the shape: choosing it only recolors.
   - **Past a repeat.** The direct and df32 loops end an interior orbit at its bit-exact repeat
     (`cycle_check_on`, coloring plan "ORBIT STATISTICS TOO": 85% of a trap frame's iterations went to
     0.5% interior samples). That was free for the shape while it colored only the outside; inside,
     a period-2-or-more orbit's mean and total would stop there, at a time that depends on how fast
     it converges and on the arithmetic (the floatexp loop has no check). So the loops keep the
     shape's two sums where they keep z (`cyc_s`, at each save), and `aux_past_repeat` folds the
     whole cycles left in closed form: one cycle's sum and weight are the sums now less the saved
     ones (the saved ones aged by `keep^p` with a tail; then the geometric series `K^m`,
     `(1 − K^m)/(1 − K)`), and the odd iterations after them, fewer than one cycle, run as usual.
     (Credited as a share of a cycle instead, they left the inside of the period-159 minibrot 4e-5
     off its total at every pixel, 0.93% of the inside's fitted span for Mean step.) A fixed point
     needs nothing: its steps weigh 0 by the ramp long before it repeats. With the trap's tail on as
     well, the fold covers the cycles the trap's skip covers and the rest run as before.
   - **The early stop** (`cycle_stop`, D4 point 3, a Julia view's) is sent only where the inside
     needs nothing more from the orbit: never with a shape inside.
4. **A sequential palette** for both sides, the prototype's plain ramp (`sh.SEQ`), "Dawn Meadow"
   (id `dawn-meadow`): dark indigo, blue, teal, green, yellow. The prototype clamped its ramp; the
   app wraps every palette (the color pass takes the position's fraction, and no palette ends on
   another color than it starts), so a plain ramp would draw a seam where the top of one sweep
   meets the bottom of the next, the fit's few values past its window included. So it climbs over
   the first 90% and falls back to indigo over the last 10%, as Thermal does. Palettes are saved by
   id (since 0.3.0-beta.27), so the list's order is free, but the lists' headings pin thirty
   palettes before the first collection: it goes 31st, the last before Holidays, and every
   collection's range moves up one.
5. **Hooks:** `l.shape` for the two new kinds is the mean step and the total (`shape_mean` undoes
   their maps).
6. **The inside's window under a recolor.** The inside's fitted window was fed only while the trap
   colored the inside, and each reading was consumed while it was cleared; under Orbit shape,
   choosing the shape inside only recolors, so no pass ran and no window came (the new walk step
   `inside-shape`: "window None", the inside at the fixed rate). It is now fed under Orbit shape
   whenever the frame holds no trap (then the inside's histogram holds the shape's values).
7. **Checked (RTX 3080, Vulkan).** Unit tests: core 584, color 114, app 1899. The full self-test
   940/940, golden images 37/37. Self-test `orbit-shape` 40/40: Mean step and Path length against
   core's `ShapeSum` in arbitrary precision in every loop (direct, df32, floatexp with BLA, without
   the series, without BLA, a tail of 256), 0.00% of the spread at the median; the inside, 192
   pixels a case (every inside pixel, evenly thinned): the set at 1.8x in the direct loop (Path
   length, Mean step, Spikes, Path length with a tail of 64) 0.00%; the period-159 minibrot at 3e6x
   in df32, 0.05% (Path length) and 0.25% (Mean step) of the inside's fitted span, one histogram
   bucket there (the inside's own spread 0.0004 and 0.0019: a deep minibrot's orbits all follow one
   cycle, so its inside is one color). Sabotaged (no fold), four inside cases fail, up to 122% of the
   span, and the minibrot's inside spreads 8.7: a picture of when each orbit happened to repeat.
   `--gputest` as main's. The full English walk 344 steps, 339 pass, beta.5's five warnings, no
   failure (the two new steps `inside-shape-solid`, `inside-shape`: the inside changes by 122 and
   spreads 49 in luma, the outside by 0.01, no pass, the window measured). Warm timing at 96x60 against main's standard build: Smooth frames equal
   (3.5 ms direct, 36 ms df32), shape frames 2-3% slower (12.0 against 11.6 ms, 57.7 against 56.4).
   Pictures: the overview's main cardioid rings by Path length, as the prototype's did; the
   seahorse valley's outside a smooth field with ripple bands; the minibrot's inside one color.
8. **Not checked:** PLUTO's cards; DX12 (an orbit-shape frame spends minutes in FXC, §14); the
   translations are drafts, as the rest.
