# Custom formulas — design

Status: **in progress** (2026-09-29): phases 0 and 1 done, results in §5.1. Supersedes the unbuilt
M6 sketch in `DESIGN.md` §8 where they differ. Evidence behind every claim is in §3 (measured on
this codebase) or cited.

## 1. Goal

Let a user render formulas that are not among the ten built-in families, without giving up what the
program is for: deep zoom. Concretely:

- **Any formula renders.** A user formula always renders at shallow depth, however exotic.
- **Deep zoom is automatic where the math allows it**, and the program says plainly where it does not.
- **Existing formulas and files keep working**, and the ten built-ins render exactly as today.
- **A custom formula cannot take the machine down**: it gets the same dispatch ceiling, dead-man and
  watchdog protection as a built-in, calibrated to its own cost.

### Non-goals

- Adopting Ultra Fractal's full language (classes, arrays, `global:`, plug-ins, layers).
- User-written coloring algorithms (a separate project; the IR below does not preclude it).
- Pixel-perfect reproduction of every Fractint quirk (`rand` order, `whitesq`, `LastSqr`).
- Porting code from Kalles Fraktaler, Fraktaler-3, `et`, Imagina or any GPL/AGPL project (§10).

## 2. What exists today

- **Ten hand-written families.** Each family's step is written six times, once per numeric form: the
  bignum reference (`core::reference::step_bf`), the f64 overlay (`orbit_points`), three WGSL paths
  (direct df32, df32 perturbation, floatexp perturbation) and the SA recurrence (`ARCHITECTURE.md`).
- **One fixed shader.** `mandelbrot.wgsl` (3,037 lines) is compiled once from `include_str!`; the
  formula is a runtime uniform tested in 74 places.
- **Formula identity is a `u32`.** `FractalKind` is converted with `formula_id()` and never matched;
  capabilities are ~20 hard-coded id gates (`formula_id() <= 3` for SA/finders/resumable passes,
  `== 0` for BLA, `formula <= 3` in the export paths).
- **No formula parser.** The coordinate-expression parser in `core/src/bignum.rs` (complex, bignum,
  trig/log/exp tables, recursive descent) evaluates constants only.
- **KFR import ignores the formula.** `parse_kfr` reads Re/Im/Zoom/Iterations and the app forces
  Mandelbrot (`main.rs:9573`).
- **Per-formula cost factors** for the dispatch ceiling are measured on the RTX 3080 at all-interior
  views and compiled in (`validation/calibration/ceilings.toml`).

## 3. Assumptions, validated

| #   | Assumption                                                                                                                 | How it was checked                                                                                                                        | Result                                                                                                                                                                                                                                                                                                |
| --- | -------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A1  | Fractint `.frm` is the de facto interchange format with the largest corpus                                                 | Survey of readers (Ultra Fractal, ChaosPro, Gnofract 4D, Iterated Dynamics) and corpora                                                   | Holds. Orgform: 29,348 entries, **20,181 distinct formula bodies** (counted)                                                                                                                                                                                                                          |
| A2  | Nothing in `.frm` or the UF corpus supplies deep-zoom forms                                                                | Survey                                                                                                                                    | Holds. UF6 perturbation sections appear in 2 shipped and 3 public UF formulas; `.frm` has none                                                                                                                                                                                                        |
| A3  | The Fraktaler-3 / Kalles Fraktaler hybrid opcode model covers the deep-zoom community's formulas and 8 of our 10 built-ins | `crates/fractadyne-core/tests/opcode_equivalence.rs`: the opcode program applied at every point of the core's own orbits (~120,000 steps) | **Bit for bit** for Mandelbrot, Multibrot 3/4/5, Tricorn, Burning Ship, Celtic, Buffalo. Phoenix and Newton are not expressible                                                                                                                                                                       |
| A4  | The opcode perturbation rules (reimplemented from the published math, incl. `diffabs`) are cancellation-free               | Exact rational arithmetic vs the f64 perturbed update, 3,000 cases per program, deltas 1e-9…1e-14, including deltas straddling a fold     | Worst error **1.0e-15–2.7e-15 relative** for all eight programs; naive f64 differencing: up to **178%**                                                                                                                                                                                               |
| A5  | A first `.frm` subset without the screen/random features covers most of the corpus                                         | Scan of Orgform (excluding `whitesq scrnpix scrnmax rand lastsqr cosxx`)                                                                  | **88.5%** of distinct bodies; adding `cosxx` (4.8%, = conj(cos)) makes it ~93%. `fn1..fn4` in 34.5%, `p1..p5` in 70%, `if` in 8.5%                                                                                                                                                                    |
| A6  | A generated per-formula shader compiles fast enough to use                                                                 | `crates/fractadyne-gpu/examples/shader_compile_bench.rs`, RTX 3080, Vulkan, cold driver cache                                             | naga parse+validate ~10 ms. Today's all-formula module: iterate **~4.0–4.2 s**, resumable 0.32–0.36 s, resumable-floatexp 1.4–1.7 s. Specialized to one formula: iterate **0.9–1.6 s**, 0.29–0.32 s, 0.58–1.1 s (1.8–3.0 s for the three). **Too slow per keystroke; fine per "apply", cached after** |
| A7  | Real deep-zoom parameter files carry their formulas                                                                        | Kalles Fraktaler's 88 example `.kfr` files                                                                                                | 74 carry `HybridFormula` strings (e.g. `0/1\|0,0,0,0,2,1,0;0,0,0,0,0,0,0;0`)                                                                                                                                                                                                                          |
| A8  | Automatic deep zoom is feasible only for a class of formulas                                                               | Published theory (§11) and the corpus classification                                                                                      | Orgform bodies: polynomial 10.3%, +abs/conj 5.7%, rational 15.9%, non-integer powers 7.7%, transcendental/`fn` 40.4%, branching 17.4%                                                                                                                                                                 |
| A9  | Our license forbids porting the reference implementations                                                                  | `Cargo.toml`: `MIT OR Apache-2.0`; KF/F3/`et`/Imagina AGPL, Iterated Dynamics / formula-compiler GPL                                      | Holds: reimplement from the published math                                                                                                                                                                                                                                                            |

Not yet measured: compile times on the RX 6800 XT; UF6 `#z` semantics inside `perturbloop` (inferred
from shipped code, not documented).

## 4. Design

### 4.1 One intermediate representation

`fractadyne-core::ir` holds an **expression IR**: instructions in SSA form, each computing one complex
value from earlier ones. That makes it a linearized expression DAG, so a shared subexpression is computed once. Its values are
`z`, `c` (the pixel), the previous iterate (for Phoenix-like formulas), parameters, constants,
`+ − × ÷`, integer and complex powers, `sqr`, real scaling, `conj`, negation, `abs` per component,
real/imag parts, `|z|²`, and the elementary functions (`exp log sqrt sin cos tan` and hyperbolics;
inverses to follow with the `.frm` reader). A formula is one step program per **phase** (hybrid
lines interleave, iteration `n` runs phase `n mod len`). Still to come with the front ends:

- `init`: statements setting `z` (default `z = 0` for parameter-plane formulas);
- `bailout`: a predicate (default `|z|² ≤ R²`), or a convergence test for Newton-type formulas;
- parameter declarations with defaults and UI metadata (values are already an evaluation input).

Division, powers and every elementary function evaluate in bignum too (astro-float, and rug when
enabled), so a custom formula's reference orbit may use them. The two backends agree on them only to
within their rounding, not bit for bit as on the ring operations. That is harmless for a custom
formula, whose orbits are never cached or shared, and it is why no built-in uses them. `log`, `sqrt`
and non-integer powers are principal values, cut along the negative real axis, and every field (f64,
both bignums, the GPU's sign tests) puts a point ON the cut on its upper side. Only a perturbed
step's own operations (`DiffAbsRe`, `DiffLog`, …) stay `f64`-only. `Program::bignum_evaluable` says
which programs qualify.

Everything else is **generated from the IR**:

| Artifact                                          | How                                                                  |
| ------------------------------------------------- | -------------------------------------------------------------------- |
| Bignum reference step                             | tree-walking interpreter over astro-float (and rug when enabled)     |
| f64 overlay step, CPU oracle                      | the same interpreter over f64                                        |
| WGSL direct step (f32 / df32)                     | code generation, one expression per statement                        |
| WGSL perturbed step (df32, floatexp)              | rule-table derivation (§4.4), where the IR is in the deep-zoom class |
| Derivatives (distance estimate, Newton zoom, BLA) | forward-mode duals over the IR                                       |
| Capabilities                                      | computed from the IR (§4.3)                                          |

### 4.2 Front ends

1. **Hybrid / opcode formulas** (deep-zoom first class). Reads the Fraktaler-3 `[[formula]]` blocks
   (`abs_x abs_y neg_x neg_y power`, or `opcodes = "store sqr mul absx absy negx negy rot{deg} add"`)
   and Kalles Fraktaler `HybridFormula` strings; several lines interleave one per iteration (phases).
   Lowered to the IR. Also a simple in-app editor for these (the KF/F3 row-of-checkboxes UI).
2. **Fractint `.frm` subset.** `Name(sym) { init : step , bailout }`; complex-only variables;
   `p1..p5` → parameters; `fn1..fn4` → a user choice from Fractint's list, fixed at compile time;
   `if/elseif/else/endif`; real-part comparisons and non-short-circuit `&& ||` as in Fractint; `|x|` as
   the squared modulus; `cosxx`. Out of the first subset: `whitesq scrnpix scrnmax rand LastSqr`
   (reported as unsupported, not silently mis-rendered). Symmetry annotations are ignored (we do not
   force symmetry). *As built (§5.1, phase 3):* `fn1..fn4` become Fractint's defaults (sin, sqr,
   sinh, cosh) written into the text, editable there; `center magxmag rotskew` (they change with the
   view) join the unsupported; `maxit`, `ismand`, the rounding functions and assignment as a value
   are in.
3. **Optional author-supplied perturbation**, in the model of Ultra Fractal 6: `perturbinit:` /
   `perturbloop:` statements updating `#dz` from the reference `#z`, `#dpixel` and parameters, with a
   `perturb` guard. Used when automatic derivation (§4.4) does not apply.
4. **Raw WGSL** (later, optional): a fixed hook signature validated by naga, shallow only unless the
   author also supplies the perturbed step.

### 4.3 Capabilities, not id ranges

Every formula — built-in or custom — carries a `FormulaCaps`:

| Capability                                                                      | Built-ins today | Custom                                                      |
| ------------------------------------------------------------------------------- | --------------- | ----------------------------------------------------------- |
| `julia`                                                                         | spec table      | yes unless convergent                                       |
| `perturbation` (df32 / floatexp)                                                | all but Newton  | IR in the deep-zoom class, or author-supplied `perturbloop` |
| `series_approximation`                                                          | 0–3             | integer-power holomorphic polynomials                       |
| `bla`                                                                           | 0               | opcode class (2×2); polynomial holomorphic later            |
| `resumable_passes` (chunked walk / export tiles)                                | 0–3             | any generated formula whose state fits the attachments      |
| `distance_estimate`                                                             | 0–3, Phoenix    | any formula with a derivative                               |
| `nucleus_finder`                                                                | 0–3             | integer-power polynomials                                   |
| `feature_solvers` (Misiurewicz explorer, feature go-to, snap, autopilot target) | 0               | quadratic polynomials first                                 |
| `export_glitch_correction` policy                                               | Julia or id > 3 | as for abs-family built-ins                                 |
| `convergent`                                                                    | Newton          | from the bailout kind                                       |
| cost factors (direct, df32)                                                     | `ceilings.toml` | measured at compile time (§4.6)                             |

**Phase 0 replaced the id gates with these flags, byte-neutral** (`formula::caps`; the gates that
existed as id ranges: series approximation, BLA, resumable passes, the two finder rows, glitch
policy, convergent). `julia` and `perturbation` are still the app's `FractalSpec` flags, and
`distance_estimate` is still per-method; they move when custom formulas need them. The same
structure is what the live-render plan's W7 ("typed capabilities") needs; this design supplies its
formula half.

### 4.4 Deep zoom: what is derived automatically

Perturbation replaces `z` by reference `Z` plus small `δ` and iterates `δ` in low precision. The perturbed
step must avoid cancellation. For the IR it is derived by a **fixed rule table** over the tree (not
general symbolic algebra), with `W = Z + δ` (widened) and `B = Z` (reference):

- `P(f + g) = P(f) + P(g)`; `P(f·g) = P(f)·W(g) + B(f)·P(g)`; `P(fⁿ)` by the difference-of-powers
  sum; `P(sqr f) = (2·B(f) + P(f))·P(f)`;
- `P(|f|ₓ) = diffabs(B(fₓ), P(fₓ))`, and likewise for the imaginary part; negation and conjugation
  pass through;
- `P(f/g) = (P(f)·B(g) − B(f)·P(g)) / (B(g)·W(g))`; `P(exp f) = exp(B(f))·expm1(P(f))`;
  `P(sin f) = 2·cos(B + P/2)·sin(P/2)` and its cos, sinh, cosh kin; `P(tanh f) = sinh(P)·sech(B)·sech(W)`
  for a small `P`, `tanh W − tanh B` for a large one (an op of its own, `DiffTanh`; tan likewise).
  `P(log f) = log1p(P/B) + 2πi·n` (n from a crossing of the cut), `P(sqrt f) = P/(√W + √B)` or
  `√W − √B` across the cut, `P(f^k) = B^k·expm1(k·P(log f))` or `W^k` at `B = 0`, for a fixed `k`.
  Implemented as listed (§5.1, "Functions and division", "log, sqrt and powers"); a power whose
  exponent varies with `z` or `c` is not.

Tiers, by what the rest of the pipeline also needs:

| Class                                 | Perturbation                                                   | Rebase / critical point                                                                                     | BLA                                                                     | SA                                   |
| ------------------------------------- | -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- | ------------------------------------ |
| **Opcode programs**                   | rule table                                                     | critical point 0, one reference per phase                                                                   | 2×2 Jacobian from duals; radius from per-op bounds, **validated by us** | no                                   |
| Holomorphic integer-power polynomials | rule table                                                     | critical points = roots of f′, found once in bignum                                                         | A, B from duals; radius from the second derivative bound                | yes (general coefficient recurrence) |
| Rational / transcendental             | rule table (or author `perturbloop`)                           | must be found; may need the formula conjugated so a critical point sits at 0 (the "perturbing Nova" lesson) | none                                                                    | none                                 |
| Branching bodies, non-integer powers  | none (the reference and the pixel may take different branches) | —                                                                                                           | —                                                                       | —                                    |

A formula outside the automatic tiers still renders; the status bar states the depth limit ("this
formula renders to 1e4× — no deep-zoom form"), as the program already does for other limits.

### 4.5 GPU code: a template with generated slots

Today's module compiles all ten formulas into every entry point (A6: ~4 s cold for `fs_iterate`).
The shader is restructured so every formula-specific piece sits behind **named functions** —
`step_direct`, `deriv_direct`, `step_pert_df32`, `step_pert_fe`, `deriv_pert`, `bla_step`, `power_f`,
`bailout`, `init_z` — and the dispatch over `iu.formula` happens only inside them. Then:

- **Built-ins** keep the fixed module exactly as compiled today (the functions dispatch on the id).
- **A custom formula** gets a generated module: the same template with those functions replaced by
  generated bodies and no built-in code at all. Measured specialization cost: 0.9–1.6 s for the
  iterate pipeline, 1.8–3.0 s for all three iterate entry points (A6).
- **Compile policy:** a small direct-only preview pipeline while editing (one entry point); the full
  set compiled in the background on "apply"; a pipeline cache keyed by the IR's hash, persisted with
  wgpu's `PipelineCache` where the backend supports it, and the driver's own cache otherwise.
  **Measured after building it (phase 2):** the module `custom::build` generates (direct path only,
  perturbation paths cut) compiles its `fs_iterate` pipeline in **74–119 ms cold** on the RTX 3080,
  against 3.98–4.15 s for today's all-formula module in the same run. That is fast enough to recompile
  on every edit, so the preview needs no separate pipeline. The perturbation paths are the cost.
- The restructuring of the fixed module is its own **byte-neutral** step, gated by the goldens, the
  self-test's bit-exact checks and the F3 corpus, before any generated code exists.
- **Parameters are not part of the module (2026-11-30).** Their values were constants in it, so each
  one was a compile. The generated steps read them from the iterate uniform (`IterU.cparam`, a df32
  pair for each part), which costs nothing measurable (0.985 to 1.017 of the time with constants,
  RTX 3080, in direct, df32 and floatexp). The pictures are the same but for how a power's exponent
  rounds, as a constant or from the uniform (61 of 2,073,600 pixels of the `z^p1 + c` golden, no
  further from 60-digit arithmetic). So a module has two keys: `CustomShader::key`, its
  pipelines' and the same for every value, and `CustomShader::picture`, with the values, which
  everything that keeps a picture goes by.

### 4.6 Cost and safety

A custom formula's per-step cost is unknown, and the dispatch ceiling depends on it. On compile, the
program runs a short **no-escape calibration pass** (escape test disabled, fixed pixel count, wall-clock
timed after a warm-up pass — the method the `live-split` self-test uses) for the formula and for
Mandelbrot on the same card, and uses the ratio as the formula's factor (clamped ≥ 1, as today).
Until it has run, the formula uses a conservative default factor. The dead-man, the lethal-frame latch
and the fixed ceiling apply unchanged. Loops inside a formula's step are not allowed in the `.frm`
subset (Fractint has none), so a step's cost is bounded by its size.

### 4.7 Persistence and identity

- `.fdn`, sessions and PNG metadata store `fractal=Custom` plus the formula **source text** and its
  front end (`hybrid`, `frm`), parameters, and a hash of the normalized IR. Files written before this
  stay valid (`writer ⊆ reader`).
- The on-disk orbit cache keys on the IR hash instead of the numeric id for custom formulas.
- KFR import maps `FractalType`/`Power` to a built-in where one matches, and otherwise
  `HybridFormula` to an opcode program — instead of forcing Mandelbrot. F3 `.f3.toml` import reads the
  `[[formula]]` blocks.
- **A formula's sliders are in its text (2026-11-30)**, as comment lines: `; @param p1 "Name" min max
  default`, the form of a coloring hook's. The text is the formula's identity and the one thing
  every store keeps, so no file format changed, and a reader without sliders sees a comment. The
  values stay where they were. A value not given is its slider's default, else 0.

### 4.8 User interface

First: a formula dialog with a text field, the front-end choice, parameter widgets from the formula's
declarations, compile errors mapped to lines (naga spans for generated WGSL are ours, not the user's —
errors are reported against the source text), and a capability line ("deep zoom: yes / to 1e4× only,
because …"). **Sliders (2026-11-30):** a section at the top of the Controls panel, while a formula that
has any is showing (the panel scrolls to it as the formula appears), so that they work with the dialog
closed; the dialog adds, edits and removes
their lines. A drag leaves the reference build in flight to finish, and throws its orbit away when
it is for an older value. The hybrid editor is a grid of per-line checkboxes and a power, as in KF/F3. The fuller
editor of mockup `07` comes later.

### 4.9 Slices (2026-12-01)

A picture is a plane through the formula's parameter space. One that keeps it conformal and moves
`c` is the plane of `c` with something else an affine function of `c` (pauldelbrot, "Slicing
parameter spaces at arbitrary angles", Fractal Forums). The Slice tool tilts one thing at a time.

- **It is a rewrite of the IR** (`ir::slice`), so everything made from the formula is the slice's:
  the shader, the perturbed step, and the derivative the distance estimate uses. A tilted parameter
  reads `offset + slope·c`. A tilted start `z₀ = s = offset + slope·c` is `w' = f(w + s) − s` from
  `w = 0`. The formula the user wrote is kept beside it: its parameters, its sliders and the
  orbit overlay are that one's.
- **The slope and the offset are two more rows of `IterU.cparam`**, which no text can name, so only
  tilting something else compiles.
- **The anchor is decimal text.** `offset = value − slope·anchor`. At depth an f64 offset is
  another plane, so the reference orbit takes it in bignum (`reference_orbit_at`), read from the
  text at its own precision. A `BigFloat` made from the text will not do: one from "0.1" has 64
  bits, and printing it and reading it back gives another number and a longer text. The GPU's df32
  offset is enough, as it only adds `slope·δc`. ⛔The anchor is part of `CustomShader::picture`
  (`tagged`): the rows are equal for two anchors that differ past f64.
- ⛔**A tilted start is drawn directly.** Perturbed, its picture looks right and is wrong when deep
  (seen between 1e13x and 1e16x in the seahorse valley). The likely reason, not tested: an orbit
  that passes near 0 has no reference to go on from, as the reference starts elsewhere. Julia
  views have a second reference for that, from the critical point. A slice would need one with
  δc, and the formula's critical points. A tilted start written as text has the bug too (TODO).
  Two entries of the collection were written so until 2026-12-01, and are slices now.
- **A tilted exponent is drawn directly too**, at any slope: it varies with `c`, and such a power
  has no deep form (§5.1). The formula alone may have one, so the Slice section says what the
  slice has (`slice_depth_note`). The formula dialog's note is for the text alone.
- **In a Julia view** the start is the pixel, so a tilted start is flat there (slope and offset 0).
  A tilted parameter takes its value at the Julia constant.
- **Stored** as one line (`p1;slope;anchor`, or `start;slope;anchor;start`) in view files (format
  8), sessions, the formula library and tours (format 5). The format numbers are for older
  builds, which would otherwise ignore the key and draw the formula untilted. A line that does
  not read is an error, never no slice.
- **The dialog** has no field for the slice, and two formulas can differ in their slice alone. A
  loaded entry keeps its own until it is shown or the panel changes the slice on screen. Otherwise
  the dialog's formula has the slice on screen while it is the one showing, or still compiling to
  be (`FormulaDialog::slice_line`).
- **Tests:** unit tests of the rewrite (against text written out, and the perturbed step against
  bignum), the model and the stores; the self-test group `formula-slice` (every mode against the
  formula worked out by hand, the cut anchor as a control, views, the dialog); and the UI steps
  `formula-slice-flat`, `-param` and `-start`.

### 4.10 A deep view while its values change (2026-12-01, in progress)

New values need their own reference, and in a deep view their picture takes several frames. While a
slider or a tour moves them, such a view shows its old picture until they stop. Two rules do it.
The frame a reference arrives in must hold the picture (`hold_unreferenced`, which stays), and by
the next the values have moved again. And the reuse hold keeps a picture until the zoom has
drifted, and does not ask about the values.

- **The answer:** a moving view draws one set of values until their picture is on screen, and then
  takes up the latest. The reuse hold may keep only a picture of the values being drawn, for the
  whole of a refresh. The frame goes down the path a deep zoom's refresh takes, with its budgets.
- ⛔**A refresh stops before any pass on other values than its own.** This is asked before the
  pin's verdict, and of a split refresh too. `WalkSig` has the values, so a walk that is not
  pinned restarts; a pinned one skips that test, and would resume one value's state under
  another's. Today the dropped reference ends it first.
- **Values that are never shown do not hold the view.** A refresh that ends without being shown
  (`PinStop::Blank`: nothing escaped) gives way to the latest values, and so does a wait of
  `VALUE_WAIT_FRAMES`. ⛔A refresh that stopped because the values changed is not one of the new
  values: counted as one, it skips their picture. Another module (another text, or a slice that
  tilts something else) is never put off.
- **Stage 1 (done):** the frame record's `val_bits` and `val_seq` (schema 13,
  `render::value_refresh`), which say what the app does today. The rules above are written as pure
  functions, with unit tests that go through every case and through whole drags, a new value on
  every frame included. Each goes in with its first use.
- **Stage 2, part 1 (done, off by default):** with `VALUE_REFRESH` on, a pinned refresh stops when
  its values change (`value_refresh::must_stop`, `PinStop::Values`). The self-test `value-stop`
  plans frames with the reference kept, and draws nothing. Off, it must mix values; on, it must
  not. The values a split refresh records as it starts are for stage 3's tests.
- **Stage 2, part 2 (done, off by default):** a moving deep view draws one set of values at a
  time (`choose_drawn`, `to_draw`). `build_params` puts that formula in `self.custom` while it
  builds the frame, and the one set back after, so all of a frame is of one set, and an export, a
  rendered tour or the panel sees only the one set. The reference outlives a change of the values
  set, so it says which it is for (`RefCache::ref_values`). It is checked as it is installed (a
  build started ahead is for the values set) and before every frame (the values may have changed
  while the view drew directly), and `same_reference` compares it.
- ⛔**Only the first refresh of a set of values keeps them.** When one ends unshown, the next
  starts in the same frame, of the same values. If that kept them too, a drag into values that
  are all inside would stick until it ended. `must_stop` ends the next one before its second
  pass. The self-test `value-drawn` found this, not the unit tests: their simulation started the
  next refresh a frame later than the app does. It follows the app's order now, and one of its
  tests must show the old rule sticking.
- ⛔**Where frames are slow, a deep drag sends passes while it moves, today.** At 47 ms a frame
  (RX 6800 XT, the setting off), some values are kept for more than the 180 ms that end a motion.
  The app took the drag as stopped 8 times and began a full-size walk each time. The next value
  left it unfinished, the reuse hold refused it, and a pinned refresh started: 8 times. Each sent
  one pass, as the reuse hold has its way again on the next frame and the refresh is dropped. So
  a deep drag is not always a drag with no passes: compare a run with the setting on with one of
  it off, on the same card.
- The self-test `value-false-stop` plans that drag, off and on, and draws nothing. Off, it does
  what the card did. On, stops of one frame send nothing, as the reference for the values they
  take up is not there yet. Once a stop lasts until a picture is begun, on starts 8 refreshes,
  one a stop. Off starts as many (8) where references come quickly, as in a release build. In a
  slower debug build off starts 5 or 6: each new value drops the reference, and the next can come
  too late. On keeps it, and still starts 8. ⛔The first count, 8 against 7 in a release build,
  came from cutting the drag at its last new value, before off's eighth. No refresh sends a
  second pass, nothing mixes, and no pass has more steps. ⛔A fixed number of frames will not do
  for those stops: how soon a
  reference comes depends on the machine. In a debug build three frames started none, so the
  check passed with nothing to check, and missed a planted fault. It now fails when none starts.
- ⛔**For stage 3:** when a running refresh may go on with the setting on (planted, planned only),
  this drag plans about 100 more passes while it moves (96 to 105 in four readings of a debug
  build); off, the same change plans 0 or 1. The plan has no
  readings, a fixed budget and no wait for a pass to land. It says that many passes will be asked
  for, not how many a card would run.
- **In real windows (2026-12-01), off and then on, on four cards** (PLUTO's RX 6800 XT and RTX
  3070, this PC's RTX 3070 and RTX 3080; 3 deep drags and 3 at home each way, 48 in all, with
  `FRACTADYNE_TRACE=gpu` so every deep pass has a time): no stop rule was met. On the two slow
  cards (45 to 47 ms a frame), on sent at most one refresh of one pass a stop, no larger than
  off's (PLUTO's RTX 3070: 4, then 0 and 0; off 4 in each). On the two fast ones (about 18 ms),
  a drag is never taken as stopped, and nothing was sent while it moved, off or on. The longest
  deep pass took 24 ms, and every final picture was right. The picture on screen did not change
  during the drag, as stage 2 does not change it.
- ⛔**A GPU time that lands on a frame that only reprojects is dropped where there is no
  calibration** (`Perf::paired_reading_prices`): on both RTX 3070s (`ceilings.toml` has the RTX
  3080 and the RX 6800 XT only), and in floatexp on every card (`calibration::opening_for`). The
  app then learns nothing from that pass. The drags were at 2^42, a mode the RX 6800 XT is
  calibrated for.
- **Stage 3, step 1 (built, off by default; `VALUE_REFRESH=2`, nothing drawn yet).** The user
  approved the plan and its limits (2026-12-01). The one rule (`value_refresh::wants_picture`): a
  moving deep view keeps the picture on screen only if it is of the values it draws; otherwise the
  frame refuses the reuse hold and a refresh starts, marked as a value refresh
  (`PinnedRefresh::value`). ⛔The reuse hold must stand aside on that refresh's own frames too: a
  zoom's refresh is left alone because its view has drifted from the picture on screen, and a value
  refresh's has not, so the hold took its second frame and dropped every one after a pass, as in
  the slow-frame stops above. The self-test `value-motion` found it.
- The limits, for value refreshes only, whatever the card (`value_refresh::Limits`): one pass in
  flight, and the pin gate never escapes; a pass still in flight past the gate's wait stops the
  refresh (`PinStop::Limit`), and none starts until the view's pin passes have all finished; the
  frame that opens one carries no more than the start-up budget (`Perf::bootstrap_steps`), and each
  later pass no more than a cap that starts at the first pass's size, grows only by the refresh's own
  GPU readings (to what fits 10 ms, at most twice the pass) and shrinks on any time over 10 ms; a pass
  of 50 ms or more, by its GPU time or, with none, its completion less two frames, stops value
  refreshes until the view is still. The record's `val_bits` 32, 64 and 128 say which applied.
  `VALUE_REFRESH_SIDE`, for tests, bounds a value refresh's longest side.
- `value-motion` plans whole drags with a made-up GPU: a pass finishes after its case's time and
  completes the pin gate's and the motion jam's counts as `update` does, and its GPU time comes in by
  the app's own reading path, or never. Ten cases (fast, slow and very slow frames; passes of 60,
  180 and 300 ms, and one that never finishes, after which a still frame and new values must find
  refreshes held while it runs; dropped times; a card whose worst rate is low; the control), each
  failing if it did not see what it is there for. A fault planted in each limit is caught. What
  they taught: a pass just past the gate's 170 ms wait finishes before a frame can see it late, and
  its time cuts out instead; with no GPU reading at all a refresh's passes stay at their first size,
  so a card that never gives one shows almost nothing while moving; the start-up cap only binds where
  a card's worst measured rate is low next to what a 10 ms pass affords (while the budget is
  unconfident the admission is already that size, and on the RTX 3080 its calibrated opening is
  above every pass the test sends). ⚠A resize in the middle of a value refresh stops it and starts
  an ordinary refresh, as a zoom does, which is not held to these limits: its pass may go out while
  the value refresh's last one runs (for step 4).
- **Stage 3, steps 2 to 4 (done; ON BY DEFAULT since 2026-12-06, the user's yes).** Step 2 drew
  value pictures at 32 pixels on PLUTO's two cards and this PC's; step 3 doubled the size on each;
  step 4 ran the other cases (a slider end that puts the whole view inside, a tour's gliding values,
  the dual view and a second graphics card, tilted slices, a floatexp view, slow frames and an
  outside load) on the RTX 3080, this PC's RTX 3070 and PLUTO's RX 6800 XT and RTX 3070. What they
  changed: at the stop, a value refresh that ends blank ends the stop (`Limits::ended_blank`); value
  passes on an uncalibrated mode stay at the start-up budget (`pass_cap`); a value refresh's licenses
  hold at its own pixels; a second card's frames carry their values and go on screen only at the
  values drawn (`motion_worker::takes_values`); at the stop, a refresh is sized by the motion's GPU
  readings (`DragReadings`). ⚠On a slow card a view all inside the set brings the stopped values'
  picture up to the 3 s stop cap later than with it off: nothing escapes, so the stop's refresh
  cannot end early. The record of every run: `local/deep-value-motion-2026-11-30/stage3-plan.md`.

## 5. Phases and gates

| Phase | Content                                                                                                                                                                               | Gate (must be green before the next phase)                                                                                                                                                                                                                              |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0** | `FormulaCaps`; the ~20 id gates replaced                                                                                                                                              | Byte-neutral: self-test all checks, goldens 19/19, F3 corpus, `cargo test` count never decreases                                                                                                                                                                        |
| **1** | Expression IR; f64 and bignum interpreters; opcode programs lowered to IR                                                                                                             | The eight opcode programs reproduce the built-ins through the IR bit for bit (A3 generalized); bignum IR orbit = `step_bf` orbit bit for bit                                                                                                                            |
| **2** | Shader restructured into formula functions (byte-neutral); generated direct (shallow) WGSL; pipeline cache; compile-time cost calibration; minimal formula dialog; `.fdn` persistence | Fixed module byte-neutral as in phase 0; a generated Mandelbrot/Burning Ship renders equal the built-in at shallow depth (bit for bit or within a stated tolerance, measured); GPU vs CPU interpreter equivalence over a formula set                                    |
| **3** | `.frm` subset reader                                                                                                                                                                  | Parses ≥ 88% of Orgform's distinct bodies (A5); rendered spot checks against the CPU interpreter; unsupported features reported, never mis-rendered                                                                                                                     |
| **4** | Deep zoom for opcode programs: generated df32/floatexp perturbation, per-phase references, rebasing, 2×2 BLA with our own radius validation; KFR/F3 formula import                    | Generated perturbation renders of the eight built-in programs vs the hand-written built-ins at the corpus depths (difference measured and bounded); perturbed vs CPU bignum per-pixel oracle at 1e30, 1e100, 1e300; BLA on vs off identical within the corpus tolerance |
| **5** | Polynomial / rational deep zoom (rule table beyond opcodes, critical points, SA for polynomials); UF6-style author `perturbloop`                                                      | Oracle checks as in phase 4 on a formula set with known critical points; Nova-type formula handled or refused explicitly                                                                                                                                                |
| **6** | Raw WGSL tier (optional)                                                                                                                                                              | naga validation, shallow equivalence                                                                                                                                                                                                                                    |

Built-ins stay on their hand-written paths throughout. Switching a built-in to generated code is a
separate, later decision, and only if phase 4 shows the generated render is identical.

### 5.1 Results

- **Phase 0** (`1bcf16e`). `formula::caps` answers exactly as the replaced id expressions for ids
  0..1000, out-of-range ids included (unit test). `cargo test` 923 passed, 0 failed; self-test
  203/203, goldens 19/19.
- **Phase 1**. Gates in `crates/fractadyne-core/src/ir/tests.rs`, each asserting a count floor:
  - `f64`, 9 escape-time built-ins (eight opcode programs + Phoenix) vs `orbit_points`: 2,000 orbits
    each, 28,565–78,512 points per family, **all bit-identical**. Newton's step: 15,886 steps, bit-identical.
  - bignum vs `reference_orbit_t_in` (every sample, the length, and the full-precision tail): 9 families ×
    p = 64, 128, 320, 1088 × 17 cases, 1,000 iterations, **bit-identical in astro-float and in MPFR**
    (GNU toolchain, `--features rug`). Plus 5,000-step orbits: the real axis (chaotic) and a complex orbit
    spiraling into a fixed point with multiplier 0.995.
  - `PowI` reproduces the Multibrot 3/4/5 chains bit for bit; hybrid phases rotate per iteration
    (checked against the hand-written steps, `f64` and bignum).
  - **Controls.** Computing `Re z²` as `(x+y)(x−y)` turned 7 of the 11 tests then present red. The
    long-orbit test stayed green because on the real axis `y = 0` makes the two forms identical, so
    the complex long orbit was added; under the same mutation it goes red. Removing the sign fold (computing `(−a) + b` literally)
    keeps every gate green: astro-float's `(−a) + b` and `b − a` agree on these cases, so the fold is
    kept for cost (negation is free), not because identity needs it.
  - `cargo test` 935 passed, 0 failed (+12).
- **Phase 2, slice 1 (generation).** `fractadyne_gpu::custom::build` turns a formula into WGSL using the shader's own df32
  helpers and splices it into the fixed module at two marker comments (`@@CUSTOM_STEP`, `@@CUSTOM_CUT`).
  The fixed module gained comments only: self-test 203/203, goldens 19/19. All ten built-in steps,
  hybrids, parameters, every elementary function and the whole op set generate modules that naga
  validates; generated built-in steps are exactly the built-in helper calls (Mandelbrot `c_sqr` then
  `c_add`). Elementary functions run at `f32` precision for now (`Precision::F32`). The
  `escape_degree` of the IR sets smooth coloring's power, with 2 where no power law holds.
  `cargo test` 942 passed.
- **Phase 2, slice 2 (GPU equivalence).** `ExportRequest::custom` carries a generated module through
  the export paths. The self-test group `custom-formula` (8 checks; full run 211/211, goldens 19/19):
  - Generated Mandelbrot, Multibrot 3, Tricorn and Burning Ship vs the built-ins, direct mode:
    **0 pixels differ** (31,835–45,478 escaped pixels each). The first attempt differed by 1–2 ulps of the
    smooth value on 1,292–15,848 pixels. The cause was isolated by experiment: cutting the perturbation
    paths changes nothing (0 px), while the generated step differs. The difference was `log(power_f)` folded
    at compile time, where the fixed module computes it on the GPU. The generated power is therefore kept opaque
    to the compiler. Two further red gates showed what that takes. A condition the loop guard decides
    (`max_iter == 0`) is folded. So are equal arms (`select(2.0, 2.0, …)` for Mandelbrot).
  - GPU vs the CPU interpreter, at the shader's own pixel centers: a two-phase hybrid 0.76% and a
    parameterized quadratic 0.36% of pixels disagree (boundary chaos). None of the ~42,000 pixels that
    escape within 20 iterations disagree. Each f32-tier function evaluated once per pixel
    (`z + 8·(f(c) + 1 + 2i)`): 1 of 371,940 informative pixels. A sign error planted in `cos`
    turned that check red (75,838 px), as it should.
  - **Two rendering bugs found and fixed in the generated module** (the built-ins cannot reach either
    from their views): (1) an escaping step of a steep formula overflows f32 (`sin z + c` jumps to
    |z|² ≈ 1e50–1e158), and the smooth value of an infinite `z` is −∞, which the color pass paints as
    interior. 3,044 pixels were affected; `custom_tame` now clamps a non-finite or ≥1e15 component
    (bit tests, since a compiler may assume floats are finite). (2) The smooth value
    `n + 1 − log(log₂|z|)/log d` is negative for an escape at n ≤ 2 or far past the bailout, which
    also reads as interior. It is now clamped at 0 through a third marker pair; every value ≥ 0 keeps its bits.
  - `sin z + c` iterated disagrees on 3.0% of pixels and cannot do better. The family expands by
    |cos z| ≈ cosh(Im z) per step, so f32 rounding reaches O(1) within about 10 iterations. "No
    disagreement among early escapes" is therefore not a bug detector for expansive formulas. That
    check's gate is 0 non-finite smooth values (the overflow guard).
- **Phase 3 core, brought forward** (`defa724`). A custom formula needs a text form before it can be typed
  or saved, so the expression core of the `.frm` reader came first: `ir::parse`, Fractint-style
  statements (`z = z^3 - p1*z + c`, temporaries, `;` comments, `|z|` as the squared modulus,
  p1–p5, 20 named functions). Typed built-ins reproduce the built-ins bit for bit in f64 and bignum.
  `init:`/`bailout:` sections, `if` and `fn1`–`fn4` are errors that name the feature. They remain
  phase 3, together with the corpus gate.
- **Phase 2, slice 3 (the app).** `FractalKind::Custom` (the last variant, id 1000, outside
  `ALL`, `supports_perturbation: false`, so direct mode comes from the existing mode selection). The
  formula lives on the app as `CustomFormula` (text, parameters, IR, shader). The live renderer caches
  the custom `fs_iterate` pair per shader key, and the shader key joins every cache keyed on the formula
  id: the iterate key, the settings hash, `view_key`, the minimap and the orbit overlay (which iterates
  the IR). Persistence: `.fdn`, exported images and the crash view carry `formula=` (one escaped line)
  and `formula_params=`, written only for Custom views, so built-in views are byte-identical. Sessions
  keep the formula. A view whose formula does not compile is reported, and the view is not switched.
  Tours refuse Custom for now. The dispatch ceiling prices a custom formula by
  `custom::cost_factor` (a static estimate that over-prices every measured built-in, tested), or by 3×
  before one is applied. UI: Fractal > Custom formula… and the toolbar picker open a dialog (live syntax
  check, parameters, examples, depth note), plus `--formula` / `--formula-params` on the command line.
  Checked by looking: a `--render` export, a `--shot` live window loading a Custom `.fdn` (the dual
  view's Julia panel included), and two new `--uitest` screens (47 steps, 0 fail; the one WARN,
  `live-floatexp-1e30`, predates this work). `cargo test` 953, self-test 212/212, goldens 19/19.
- **Still open in phase 2:** the compile-time cost calibration (§4.6) to replace the estimate; a
  persisted pipeline cache (compiles take ~0.1 s, so this can wait); distance estimation for custom
  formulas (forward-mode duals). Compile times on the RX 6800 XT are not yet measured.
- **The direct path's real depth limit (field report, measured 2026-09-30).** A custom formula
  bricked past ~2×10⁴× (`sin z + cos z·cos z + c`: 21×5-px bricks at 549,309×). The first
  explanation, single-precision elementary functions, was WRONG as the whole story. On the RTX 3080
  (Vulkan, NVIDIA 616.92) `--gputest` still shows `two_sum`/`quick_two_sum` folded by the compiler
  (df_add error 8.1e-8). The pixel's `c` is therefore single precision for EVERY formula. A linear
  formula with no functions, `z + 5e7·(c − c₀) + 40`, showed the same 17×4-px bricks at the same
  view: 338 distinct values in 48,400 pixels, against 17.5×4.4 predicted from one f32 step of `c`
  at −1.64+0.36i. Double-single elementary functions therefore cannot help on this hardware, and are
  dropped; AMD folds the multiply family, so it would not help there either. A precision check that
  would have gated them (`z + M·(f(c) − f(c₀))` over a 1e-6 view) failed 98.6% of 482,520 pixels
  on the f32 functions, as a control should. It was not kept, because no current GPU can pass it.
  The limit is where one f32 step of `c` spans a pixel: ~1e4–1e5× for any custom formula. Past it,
  only a perturbed step helps, which is how the built-ins get past 1e4× on the same card (phase 4).
  The dialog note and Help now state the measured limit.
- **Phase 4 brought forward, stage A: the rule table** (`f170a34`). `ir::perturb` rewrites a step into
  one computing `δz'` from `Z`, `C`, `δz`, `δc`, as an ordinary IR program (new inputs `Delta`,
  `DeltaC`, and `DiffAbsRe`/`DiffAbsIm` for the folds). It covers the ring (sums, products, integer
  powers, scale, negation, conj, re/im, |·|², abs folds). It refuses, naming the feature, division,
  non-integer powers, the elementary functions and `z_prev`. Against the exact difference in 256-bit
  bignum, the eight built-in programs and eight typed formulas give a worst error of **3.2e-16 to
  5.0e-15 relative** (400 cases each, δ at 1e-8…1e-13). Naive f64 differencing of the same cases is
  off by up to **100%**. Iterated at a 1e-20 offset, a single-phase and a hybrid formula track the
  pixel's exact bignum orbit for 200 steps.
- **Stage B: the generated perturbed step on the GPU (mode 0, df32).** Three more marker pairs
  (`@@CUSTOM_PSTEP`, `@@CUSTOM_REBASE`, `@@CUSTOM_SMOOTH0`) put the generated `custom_pstep` into
  mode 0 of the generated module; only mode 2 (floatexp) is still cut. A hybrid rebases
  phase-aligned: `iter % phases` becomes the new reference index, so the rebased pixel continues
  with the phase it is in. Self-test (+12 checks, full run 224/224, goldens 19/19):
  - The generated perturbed step of each opcode family vs its hand-written one, on the same
    reference, SA and BLA off, 1e6× on the family's own boundary plus the seahorse valley at
    1e8×. Bisection from `c = 0` lands on a main component's boundary, where escape by
    `max_iter` is chaotic. Between the two renders, 0–26% of pixels differ, and **evenly**: the CPU
    interpreter sides with the built-in on 2,408 and with the generated step on 2,432 (Multibrot 3).
    So the CPU settles every pixel. The gate: the generated step is right no less often than the
    built-in (3σ of a fair coin), and its median smooth-value error against the CPU is no larger
    (×1.25 + 1e-4; measured 0.00002–0.0036 for both). Three planted bugs each turned the gate red:
    dropping δ² from the square (all 12 perturbation checks), and dropping either abs fold (Burning
    Ship, Buffalo, and Celtic for Re). The first views bisected into the first quadrant, where
    the Burning Ship's |Im| fold never engages (`Im z' = 2|x||y| + Im c > 0`). The Im-fold bug passed
    every built-in view there, and only the hybrid caught it. The built-ins now bisect into the third
    quadrant.
  - Formulas no built-in covers, perturbed at 1e6× against the CPU interpreter in f64 (reference
    orbit = the IR's own bignum orbit): a two-phase hybrid 0.012%, `z² + p·z + c` 0.145%,
    `|z|·z·0.3 + conj(z)² + c` 0.021% of pixels disagree (tolerance 0.01 iteration).
  - The generated module now compiles in **0.40–0.45 s** (`fs_iterate`, RTX 3080), up from
    74–119 ms without mode 0; the all-formula module takes 4.4 s.
- **Stage C: deep zoom in the app.** One mode rule for every caller, `render_mode(fractal, julia,
  mag)`: a custom formula with a perturbed step perturbs past 1e4× like a built-in, in df32 only
  (its module has no floatexp path). Its reference is the IR's bignum orbit
  (`render::custom_reference`), at the view center, or the longest of a 3×3 grid when the center
  escapes early. No candidate pick, extension, disk cache, SA or BLA: each is keyed or implemented
  per built-in id. Export glitch correction is off for `CUSTOM` in `caps`: it builds its extra
  references by formula id. Before that, a custom export ran 52 references of the wrong orbit;
  `z² + c` hid it, since id 1000 fell through to the Mandelbrot step. Re-applying a formula while
  Custom shows now drops the old reference (`set_fractal` returns early for the same family).
  Measured:
  - The depth limit. Custom `z² + c` against the built-in Mandelbrot (floatexp past 1e28×) on the
    corpus spiral, 400×300 at 60,000 iterations, per-channel mean Δ: 3.5–3.9 (filament aliasing,
    as at 1e12×) at 1e24–1e34×, 5.1 at 1e36×, 67 at 1e38× (broken: offsets under f32's exponent
    floor). `CUSTOM_PERT_LIMIT` = 1e36× drove the status bar's "depth limit" (gone since the
    floatexp entry below). The dialog states the limit for the text as typed, naming what keeps a
    formula on the direct path.
  - Self-test +6 (full run 230/230, goldens 19/19): the app's deep pipeline end to end (formula
    applied as the app holds it, the export request built as for any view) at 1e12× and 1e20×
    against the IR in bignum at 1,024 sampled pixels. A Mandelbrot/Burning Ship hybrid gives 0
    disagreements, `z² + p·z + c` 0, a Mandelbrot/Tricorn hybrid 6 at 1e12× and 0 at 1e20× (same
    status and within 2 iterations; median |Δ| 0.00000–0.00013). Building the reference without
    the formula's parameters (a planted bug) gave 36% and 60%. Two traps in picking views:
    - A boundary where the escape time varies smoothly is, at 1e20×, a single level curve of
      |z₂₀₀₀|. Every pixel had |z|² within 1e-8 of the bailout, which no f32 escape test resolves:
      f64 perturbation and bignum split the pixels, and the GPU called them all interior.
      Pixels within 1e-4 of the bailout at a deciding step are therefore left out. A view must be
      ≥90% decidable, and the view search tries four bisection rays for one that is.
      `|z|·z·0.3 + conj(z)² + c` has none, so conj is covered deep by a Mandelbrot/Tricorn hybrid.
    - Single-precision perturbation drifts 0.01–11 iterations from the exact value on pixels
      escaping late (past iteration 1,860 of 2,000) in a chaotic region. The built-ins do the same
      there, so the pipeline check uses the twin check's tolerance, not 0.01.
  - Live: a `--shot` of custom `z² + c` at 1.1e30× draws the built-in's spiral.
  - A report-table fix: a `|` in a check's name (`|z|`) split the markdown row; cells are escaped.
- **Resumable passes for custom formulas.** The field report's blocky views had two causes. One
  was the direct path's precision, which is solved by perturbation for ring formulas and inherent
  to functions until phase 5. The other was a high iteration count with no resumable passes: the
  live frame could not split along the iteration axis, so it shrank (188×144). The chunk pass
  (`fs_iterate_chunk`) and its resolve now carry six more marker pairs, filled like the
  single-pass ones: the direct step, both smooth clamps, the perturbed step, the phase-aligned
  rebase, and the resolve's distance estimate. A custom step has no derivative, so the state slot
  a built-in keeps its derivative in carries z_{n-1} instead. It starts at 0, as `zprev` does,
  even in Julia mode, where the built-ins' derivative starts at 1. `caps(CUSTOM).resumable_passes`
  is set, and every chunk pipeline for a custom request is built from the custom module: the live
  renderer's (`CustomPipelines::chunk`), the export tile chunker's (already), and
  `render_iter_chunked`'s. The fixed module would read id 1000 and iterate the Mandelbrot step.
  Measured:
  - Self-test +7 (full run 237/237, goldens 19/19): chunked = single pass, 0 texels differ, with
    6–17 passes asserted per render. Rows: Phoenix's step (reads z_{n-1}), `sin z + c`, a hybrid
    with odd windows (boundaries mid-phase), a parameter, Phoenix in Julia mode, and perturbed at
    1e6× with and without a 7-sample reference. The first try cut the reference to the built-ins'
    97 samples, which was never reached: pixels Zhuoran-rebase about every ten iterations there,
    and both renders gave the same 14.9M rebases. At 7 samples the storm makes 18.0M. Dropping the
    zero start of z_{n-1} (a planted bug) turned the Julia Phoenix row red (48,400 texels).
  - Live, `sin z + cos z·cos z + c` at 1,000,000 iterations renders at the panel's full
    resolution in 57,718-iteration windows.
  - First use of a formula now compiles `fs_iterate` (0.41–0.46 s), `fs_iterate_chunk`
    (0.26–0.29 s) and `fs_resolve` (0.03–0.09 s) on the RTX 3080: about 0.8 s once per formula, on
    the render thread. Building them off that thread is the obvious follow-up.
- **Apply compiles off the render thread.** `fractadyne_gpu::compile_custom_async` builds a
  formula's pipelines on a worker, against the live renderer's own bind-group layouts. The dialog's
  Apply keeps the view rendering what it shows, then installs the pipelines and switches, in one
  update (`poll_formula_compile`). No frame ever skips its dispatch, so no live-render state
  machine sees a gap. Every parameter change is a new module (parameters are baked in), so this is
  the common case, not a first-use one. The `formula-apply-async` uitest step measures it:
  compiled off-thread in 689–819 ms, longest frame 19–23 ms. A planted render-thread compile froze
  a frame for 858 ms and failed. Two traps, each found by a control:
  - The driver keeps its own on-disk shader cache. With a fixed parameter the second walk
    recompiled the same module in ~20 ms, and the planted bug PASSED. The step's parameter now
    carries a per-run nonce (below 1e-6, invisible).
  - Both checks passed on a frame showing the WRONG formula: the `formula` step's
    z³ − 0.5z + c three steps earlier, 0.0 difference. The live chunk walk's signature (view,
    zoom, reference length, jitter, iterations, resolution) did not cover what is iterated. Since
    custom formulas gained resumable passes, a switch at an unchanged view (Custom's home is
    Mandelbrot's) resumed the finished walk of the earlier formula. The walk signature now folds
    in the settings hash the tiled settle's key uses (formula id, custom key, Julia and its c, the
    color inputs). The step also checks that its picture differs from the z³ step's, in the band
    right of the dialog: 5.4 fixed against 0.0 stale.
- **Functions and division in deep zoom.** The rule table gained division, `exp`, `sin`, `cos`,
  `sinh`, `cosh`, `tan` and `tanh` (§4.4), so a formula like `sin(z) + cos(z)·cos(z) + c` perturbs
  past the direct path's ~1e5× wall. Only `log`, `sqrt`, non-integer powers and `z_prev` stay
  direct. Each rule is an identity whose small-argument part goes through an internal function
  accurate RELATIVE to its argument (`SinSmall`, `SinhSmall`, `Expm1`). On the GPU these are Taylor
  series through the 9th power below 0.5, because a GPU's `sin` is accurate only in absolute terms
  (~5e-7, all of a 1e-10 offset). Against the exact difference in 256-bit bignum, the eight new
  formulas give a worst error of **5.9e-16 to 2.3e-14 relative** (400 cases each). Naive f64
  differencing is off by up to 100%. The reference needs the functions in bignum
  (`Transcendental`, over astro-float's cached constants and rug). That costs **110–560 µs a
  bignum iteration** at 128–512 bits (sin, the user's formula), about 1,000× a ring step.
  Measured on the GPU, three traps, each found by a failing check:
  - Explosive escapes. `sin z` jumps past f32's range in one step, and the perturbed δ became inf,
    then NaN, which never escapes. `custom_tame` (±1e15) now clamps the perturbed step as it
    clamps the direct one. Status disagreements at 1e6× fell from 2,406 to 10 (`sin z + c`) and
    from 6,604 to 3 (the user's formula). The reference's last sample could hold the overflow too;
    `trim_reference` drops such samples.
  - tanh (tan likewise), in three attempts. `sinh(P)/(cosh B·cosh W)` overflows f32 once the real
    parts sum past ~89, where the value is tiny: 2,263 of 48,400 pixels of `z²·tanh z + c`
    escaped early on the clamp (4.7%). `tanh(P)·(1 − tanh B·tanh W)` cancels to exactly 0 in f64
    there (both tanh round to ±1): the rule test's error went to 99%. `sinh(P)·sech B·sech W`,
    with an overflow-free sech (`2e^−s/(1 + e^−2s)`), is relatively accurate for a small P but
    inf·0 once P is large, near escape: 72 pixels escaping by iteration 43 rendered interior. No
    product of separately evaluated factors holds for both a deep pixel's tiny P and an escaping
    orbit's huge one. `DiffTanh(b, p)` / `DiffTan` is therefore an op of its own (as `DiffAbsRe`
    is), with the product below |Re p| = 40 and the plain difference above (it cannot cancel much
    there). Result: 2 pixels. The direct `tan`/`tanh` also moved to double-angle forms divided
    through by cosh 2y, which tend cleanly to ±i / ±1 where the quotient was inf/inf, at ~44 in
    f32 and ~355 in f64.
  - The 2% bound of the perturbation check had let the 72 through (0.149%). The check now also
    counts pixels escaping 10+ iterations before the budget that the GPU calls interior. With the
    step correct that is 0–3 per case; the bound is ≤10. Re-planting the product form turned it
    red at 67.

  Self-test +6 (perturbation, 1e6×): `sin z + c` 11 px, the user's formula 1, `½·exp z − ½ + c` 3,
  `½·sinh z + c` 2, `z²·tanh z + c` 2, `z² + c/(z + 2)` 0 of 48,400. Plain `exp z + c` escapes at
  c = 0, and `sinh z + c` is parabolic there, so the half forms give an interior to bisect from.
  These run 60 iterations: on a boundary view, long orbits of a function formula are chaotic
  transients that no single-precision path follows (measured at 2,000: direct f32 at 1e2× missed
  50% of `sin z + c`'s smooth values, perturbation at 1e6× 33%, the f64 perturbed step on the CPU
  none of those sampled). Self-test +3 (the app's deep pipeline against bignum): `sin z + c` at
  1e11×, the user's formula at 1e12×, the quotient at 1e10×, 0 disagreements each. At 60
  iterations the view is on the level curve |z₆₀| = bailout. The band of pixels too close to it
  for an f32 escape test has a fixed width in c: 27% of a 1e12× view of `sin z + c`, more of the
  quotient's. Those formulas therefore test at the deepest of 1e12…1e9× where a view is ≥90%
  decidable. The bignum oracle alone picks the depth, never the GPU's render.
- **Floatexp (mode 2): no depth limit.** Past 1e28× a custom formula now switches to floatexp
  perturbation like a built-in; the 1e36× "depth limit" and its status-bar warning are gone.
  - The generated **floatexp step** (`custom_fstep`) types each value of the perturbed program as
    reference-side (no δ in it: df32), full-size (`B + P`, `B + P/2`: df32) or a perturbation
    (floatexp), and maps each rule onto the floatexp helpers (`fe_mul_cdf`, `fe_div_cdf`,
    `sf_diffabs`, and new `fe_sin_small`/`fe_expm1`/`fe_tanh_diff`, which collapse to the df32 forms
    from 2^-60 up and take the first series term below). The rule table never multiplies two
    perturbations, so no `fe_mul` of two floatexp values appears.
  - The custom module's mode 2 is its own loop, not the fixed one (no BLA, SA, glitch detection
    or derivative): the `@@CUSTOM_FE` slot, and `@@CUSTOM_CHUNK_FE` around the whole
    `fs_iterate_chunk_fe` for resumable passes. Both paste one step-and-rebase text, so a split
    cannot change a pixel. The df32 tail runs the df32 step once |δz| ≥ 2^-60 (memoryless, as the
    built-ins'). The full `z` and Zhuoran's test are in extended range; the rebase is
    phase-aligned. An extended-range reference dip reads 0 in the step itself, as it does for
    every built-in but Mandelbrot and Phoenix.
  - Measured on the deepest corpus spiral, custom `z² + c` against the built-in Mandelbrot, 400×300
    at 60,000 iterations: mean Δ (channel 0) 4.2 at 1e30×, 3.9 at 1e38× (67 with df32 alone), 3.6
    at 1e50×, 3.5 at 1e100×: the filament aliasing the two show at 1e12× too. At 1e100× the two
    iterate 26,082,925 and 26,082,236 steps and rebase 1,860,441 and 1,860,370 times. GPU time 60
    against 13 ms: the built-in's BLA skips the small-δ steps, so its full steps are all df32 tail;
    the custom formula's are 14% tail.
  - Self-test +23 (group 65/65). Every (b) case also renders with mode 2 forced and the tail off
    (the tail would take every step at 1e6×): the same 0–70 disagreeing pixels as mode 0. Every
    (c) view renders three ways against one bignum truth: as the app picks the mode, with mode 2
    forced and the tail off, and that again in passes (0 texels differ). Ring formulas now also
    test at 1e40×, where the app picks mode 2 itself; the Mandelbrot/Burning Ship hybrid and
    `z² + p·z + c` get views there, the Mandelbrot/Tricorn hybrid stays at 1e20×, and a check
    asserts at least one formula reached a floatexp depth.
  - Two planted bugs: a rebase restarting at sample 0 turned five hybrid checks red (2.8–41.5%);
    an untamed floatexp step passed every (c) check, whose ~1e-11-wide views escape without
    overflowing, and turned three (b) checks red (sin 10.8%, the user's formula 20.2%, sinh 16.7%).
    That is why (b) got its floatexp twin.
  - Two traps in picking the deeper views, both now in the probe. The bisection needed ~1e-44 at
    1e40×, below what an f64 offset from one base point resolves (~2e-22 of a 1e-6 bracket), so it
    re-centers on the inside end and bisects again. And a view must be MIXED and STABLE, not only
    decidable: the hybrid's first 1e40× view was one escaping sliver thinner than the sample
    spacing (all 1,024 samples interior), and its next was chaotic. There, at 1e12×, six sampled
    pixels escaped at 470–1,714 in bignum and changed status or moved by 90–1,300 iterations with c
    moved by 1e-12 of a pixel. f64 perturbation and the GPU each gave other values again (83% of
    samples "disagreed"). No finite precision follows such a view, so the probe now requires the
    nine points to keep their escape (±2) under that nudge.
  - Compile cost. The dialog's off-thread compile went from 0.69–0.82 s to 1.38–1.45 s: 1.1 s
    without the floatexp chunk pair, so the pair costs ~0.3 s and the mode-2 branch of
    `fs_iterate` (compiled for both of its pipelines) the rest. A formula entered any other way (a
    saved session, a view file, `--formula`) was compiled by the paint callback, now 1.6 s cold,
    which the live stall guards read as a pass in flight in the lethal band and a blind frame
    budget: the uitest's logcheck failed, but only on a build's first run, because the driver's
    own shader cache made later runs compile in ~20 ms. Two changes. The uitest's direct-apply
    step now takes a per-run nonce parameter, as the async one already did, so every run compiles
    cold. And `draw_central` builds a missing custom module itself (`prepare_custom_now`), timed;
    the next frame interval leaves that time out, as it leaves out the frame-cap sleep
    (`Perf::ui_compile_ms`). Measured: 1,408 ms compiled on the UI thread, no stall line, logcheck
    PASS. The window still freezes for that compile on those paths; only the dialog's Apply is
    asynchronous.
- **log, sqrt and powers in deep zoom; custom goldens.** Every step now perturbs except a power
  whose exponent varies with `z` or `c` (`z^c`), which stays direct.
  - Three perturbed-step ops, each branching on the full values as `DiffAbsRe` does:
    - `DiffLog(B, P)` = `log1p(P/B)` + `2πi·n`, n = ∓1 where B and W straddle the negative real
      axis (the signs of the imaginary parts decide it, both in the left half-plane), or
      `Log W − Log B` past |P/B| = 0.5;
    - `DiffSqrt(B, P)` = `P/(√W + √B)`, or `√W − √B` where the two roots point apart (the sum would
      cancel; both forms are exact, since `(√W − √B)(√W + √B) = W − B` for any pair of roots);
    - `DiffPow(B, P, k)` = `B^k·expm1(k·DiffLog)`, `W^k − B^k` past 0.5, and `W^k` itself at
      `B = 0`, which the product form reaches as 0·∞, and which is every step after a rebase in
      the parameter plane. The IR's first three-operand op (the exponent may be a parameter).
  - The reference needs log, sqrt and powers in bignum: `Transcendental` gains sqrt, ln, atan, π and
    a sign test; `arg` is atan with its quadrants, a zero imaginary part on the upper side. f64's
    `clog`/`csqrt` agree via `y + 0.0` (IEEE's `atan2(−0, −1)` is −π).
  - GPU: `log1p` and `atan` as series below 0.5 and 0.25 (a GPU's `log`/`atan` are accurate only in
    absolute terms near 0); floatexp forms, with `fe_pow`/`fe_sqrt` for the zero reference.
  - Core: the seven new rule-table formulas give 5e-16 to 2.4e-15 relative against 256-bit bignum
    (naive: up to 14%). A branch-cut test (references above, below and ON the cut, a non-crossing,
    the positive axis, a power's zero reference) caught a sign error on its first run: the jump
    was added the wrong way round.
  - Self-test +20 (group 85/85). (b) and (c) gain `z^2.5`, `z² + 0.1·log(z + ½)`, `√(z⁴ + c)` and
    `z^p` (p = 2.2 + 0.3i), at the functions' 60-iteration budget. At 2,000 iterations 8–18% of
    their 1e6× pixels disagreed with f64 (single-precision log/pow, long orbits), while their deep
    bignum checks showed 0 of 1,024. Deep views at 1e10–1e12×, 0 disagreements. Three traps:
    - The f64 bisection counted an escape only before the budget's last step, where everything
      else counts the last step too. For `√(z⁴ + c)` it settled on the curve between escape at 59
      and at 60, whose inside end bignum calls escaped: no deep bracket on any ray. Fixed; views
      then sit on the budget's own level curve, whose undecidable band covers 16–20% of some, so
      "decidable" is now ≥75% of the samples (was 90%).
    - No view crossed a cut. A sqrt that never took its difference branch passed everything, so
      the formulas are also checked ACROSS THE CUT: bisected along the negative real axis, the
      reference ON the cut, half the pixels below it. That view caught the planted sqrt (49%). A
      log that never saw a crossing failed only the complex power, because `log(z + 1)`'s argument
      stays positive on the axis; with `log(z + 0.5)` its ordinary deep view fails too (50%).
    - A crossing's jump is O(1) (`−2i√x`, `2πi`), where a fold's is as small as the reference's
      distance from the fold. In single precision it swallows the pixel's own offset: at 1e12×
      exactly half the samples of `√(z⁴ + c)` and `z^2.5` on the cut were wrong (all pixels
      below then follow the conjugate of the reference's orbit), and the log and `z^2.5` cut views
      stay 10–15% off even at 1e4–1e5×, while the f64 perturbation of the same reference agreed
      with bignum on every pixel sampled. The rules are exact; a pixel on the other branch wants a
      reference of its own (multi-reference correction, not done). So the cut views run at 1e5×
      for `√(z⁴ + c)` and the complex power only, and Help states the limit.
  - Goldens +7 (`custom-*`, 1080p, 20.4 MiB), one per path a generated module takes: the sin/cos
    formula direct (f32 functions) and perturbed at 1e6×; `log(z + 1)` at 1e6×; the complex power
    ON the cut at 1e5× (its seam is the formula's own; the planted crossing bug broke it, meanΔ 43);
    `√(z⁴ + c)` at the seahorse at 1e6× (it IS the Mandelbrot set in w = z², and renders as the
    built-in's does with the sqrt's cut crossed at every turn); `z² + p·z + c` at 1e40× and `z² + c`
    on the corpus spiral at 1e100× (floatexp, chunked). Deep coordinates are the group's own
    bignum-vetted views; iteration counts stay short where functions run, since a golden must hold
    on another card. Rejected after looking: the 60-iteration views at 1e12× (flat level curves),
    `z^2.5` at 1e6× (speckle: chaos), the crossing log at any structured depth (chaos).
- **The RX 6800 XT (betas 10–12).** All seven goldens pass cross-GPU. The one new failure, the f32
  `sin z + c` stress check (7.1% of pixels vs a <5% bound fitted to the 3080's 3.0%), was a real
  bug that a looser bound would have hidden: judged only where the CPU value survives c ± 1e-5 (3080:
  0 of 43,692), the Radeon had 1,924 wrong, all at the escape step. `sin z` overflows f32 there,
  the df32 add of `c` runs `∞ − ∞` in its two-sum (folded to ∞ on the 3080's stack, NaN on the
  Radeon's), and `custom_tame` mapped NaN to 0. A CPU model of exactly that predicted 1,924; NaN →
  +TAME fixed it (Radeon: 0 of 43,692). A first theory, AMD's sin range reduction, was emulated on
  the 3080 and changed nothing.
- **Constants are doubles.** Literals and constant sub-expressions fold to f64 at parse time, and
  the bignum reference takes that f64 exactly: the picture is self-consistent (reference and
  pixels agree), but it is the fractal of the ROUNDED constant. A real constant factor becomes
  `Scale(x, fl(k))`; division by a constant that is not a power of two stays a true `Div`, exact at
  working precision. Measured on the `custom-zpc-1e40` view: `(0.25, −0.1)·z` against
  `0.25·z − i·z/10` differ on 11 and 42 of 29,760 pixels at 1e6× and 1e12× (boundary noise), 4.8%
  at 1e15×, 37% at 1e17× (the same boundary shifted ~10 px of 240), 100% at 1e20×. Carrying
  constants exactly (the text is stored, so no format change is needed) would change every saved
  deep view that uses a non-dyadic constant: the user's call. Help states the rule.
- **Formula library and formats.** `formula_library.rs` + `ui/formula_library.rs`: entries are TEXT
  (source, parameters as typed), keyed by name (save = update, as the gradient library); Import
  merges without replacing (same formula skipped, taken name → "name (2)"); `formulas.toml` is
  written atomically and an unreadable one is moved aside, never overwritten; a library file is an
  export file. The formats audit found three gaps, now closed: a comment past Latin-1 made the PNG
  export FAIL and the EXR export PANIC (both containers are Latin-1) — the formula line escapes to
  ASCII `\u{hex}`, and the writers fall back to `iTXt` / return an error; tours refused
  `fractal = "Custom"` — keyframes carry `formula` / `formula_params` (inherited, stepped, each
  compiled once) and "Tour from current view" writes them; beta.9 opened a custom view as whatever
  family it showed — a Custom view writes `format_version=2` (every other view still writes 1).
- **Phase 3, the `.frm` reader.**
  - *IR.* `Op::Var` (a variable kept from step to step), `Cmp`/`And`/`Or` (real parts, 1 or 0),
    `Select` (an `if` block: both branches computed), `MaxIter`, `Round`; `Program` carries the
    variables it sets and an optional bailout condition, `Formula` an init program. A formula with
    sections is f64 only (no bignum, no perturbation) and not resumable; one with rounding or
    `maxit` alone is direct but resumable (z is all its state). GPU: `CUSTOM_INIT` and
    `CUSTOM_BAILOUT` slots, the variables as `var<private>`, the bailout replacing the escape test;
    `maxit` reads the iteration uniform (a baked constant would mean a module per budget change).
  - *Language, Fractint's semantics.* A name read before its statement is the step before's value
    (init's, or 0); the predefined names (`pixel p1..p5 pi e maxit ismand`) may be assigned and hold
    their value until they are — `c`, the language's pixel, may not; an assignment is a value only
    chained or opening parentheses (`a = b = pixel`, `if ((d = |w|) < r)`; `p1^z = 2` stays an
    error); `if (a) || (b)`; `sin(1, 2)`; a loop of only a bailout test is a step. The parse
    snapshot moved on 74 of 2,100 inputs, every one a construct newly read.
  - *Reader* (`ir::frm`). `fn1..fn4` → sin, sqr, sinh, cosh; Fractint's `c` → `c_` (the first free
    `c_…`); names lower-cased; blanks inside a word dropped, as Fractint drops them (`end if`,
    `else if`, `sqrt 5` — that last the variable `sqrt5`, 0); `\` continuation, blanks after it
    allowed; a name nothing sets → `name = 0` in the init section; a final bare expression that
    does not compare → `(x) != 0`, as Fractint's last statement is always the test. Each change is
    a note, which the library shows in the entry's `about`.
  - *Gate.* Orgform, read locally (`FRACTADYNE_FRM_CORPUS`, an ignored test; never bundled): 320
    files, 29,351 entries, 20,758 distinct bodies (after translation, comments and blanks out),
    **18,396 read = 88.6%** (gate 88%). The way there, each step measured on the corpus: 66.4% on
    the first run; 85.8% with assignment as a value, assignable predefined names, the free-running
    `if` condition, bailout-only loops and 0 for unset names; 87.9% with `maxit`, `ismand` and
    rounding (a body counts only when ALL its blockers go: of the remaining 2,950, those three
    alone freed 520, the view variables 547 more); 88.6% with blanks dropped. Left: `whitesq`
    1,336, `rotskew` 386, `center` 215, `lastsqr` 130, `scrnpix` 97, prose inside braces about
    100. The first run also found a parser panic on `p0` (`then_some(n − 1)` evaluates its
    argument; release builds wrapped silently).
  - *Spot checks.* Eight sectioned classics joined the collection (Magnet I/II, Lambda parameter
    plane, Nova, Barnsley M1, Spider, Manowar, Phoenix with its parameter free), each passing the
    CPU judge at its view and looked at, on the CPU and through `--render` on the GPU; the judge's render now ends an orbit where a formula's own test does, as the shader does
    (before, a Magnet orbit stopped by its test read as inside). Manowar's first view passed the
    judge and was wrong to the eye (a flat frame with a speck: the set is 0.7 wide); it is framed on
    the jellyfish now.
  - *The GPU, LOOKED AT, found a bug no check had.* `--render` of the first seven drew Lambda black,
    Spider black, Nova flat, Magnet's outside black. The export path's three chunk-scope tests read
    the formula FAMILY's `resumable_passes` (true for Custom), never the shader's own `resumable`,
    so a sectioned formula ran in the iteration-chunk pass, which has no init slot and carries no
    variables (the live path had been fixed, the export path not). One rule now,
    `ExportRequest::resumable()`, at every site. The self-test's GPU = CPU checks could not have
    seen it: `render_iter` is a single pass. New: "chunked render = single pass" for Manowar (0
    chunk passes, bit-identical) against a control that must chunk (z² + c: 7 passes, identical);
    with the old test restored it goes red (7 passes, 48,396 texels differ).
  - *GPU = CPU on sections* (self-test, RTX 3080): Manowar 0.49% of pixels (0 early escapes),
    `maxit` + the four roundings 0.22%; Magnet I and Barnsley M1 judged on pixels stable under
    c ± 1e-5, as `sin z + c` is: Magnet 0 of 44,160 (its 2.9% overall are orbits lingering by the
    repelling |z| ≈ 4 of its far map z²/4, ×2 a step, early escapes 0.01–0.6 apart), Barnsley 32
    of 47,156 — every one CPU-interior and GPU-escaped at the rim of its oval, mirror-symmetric in
    the four quadrants: each step multiplies by |c| > 1 there, so rounding injected every step
    kicks off an orbit that a one-time move of c leaves bounded.

## 6. Validation plan

- **Conformance corpora, never bundled:** a script fetches Orgform (Wayback copy), id-libraries and
  fract4d/formulas into `local/` for parser and render conformance runs. The MIT-licensed
  fract4d/formulas set (outside its `orgform/` folder) may be vendored in small samples.
- **Oracles:** the IR's own bignum interpreter per pixel (slow, exact) for deep checks; the f64
  interpreter for shallow checks; the built-ins' hand-written paths for the eight opcode programs.
- **Device safety:** the calibration pass and ceiling are exercised on the RX 6800 XT through the
  field agent before custom formulas ship; a deliberately dear formula must be ceiling-bounded.
- **Every gate names its counts** (formulas parsed, pixels differing, tests run), per the project's
  rule that a check which cannot go red is not a gate.

## 7. Risks

| Risk                                                                   | Mitigation                                                                                   |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Restructuring the fixed shader changes built-in output                 | Its own byte-neutral phase, gated by goldens and bit-exact self-tests                        |
| Compile times on other GPUs (only the RTX 3080 measured)               | Measure on the RX 6800 XT early in phase 2; preview pipeline stays small                     |
| BLA radii for opcode formulas are heuristic (F3 marks them unverified) | Our own validation (BLA on vs off at depth, per formula class) before enabling               |
| Fractint semantics are underspecified                                  | Document our choices; test against the corpus with a CPU oracle; report unsupported features |
| Licensing of corpora                                                   | Fetch at test time; no bundling; cite                                                        |
| Scope creep toward UF's language                                       | Non-goal; `perturbloop` is the only UF import                                                |

## 8. Relation to other work

- **Live-render plan (`design/live-render-robustness.md`).** Independent layers: W4–W6 decide what to
  dispatch and never look inside a formula. The coupling is `FormulaCaps` (W7's formula half) and the
  per-formula cost factor (W2/W3's price). Phase 0 here can go before or with W7.
- **Imagina-strategy work** (`local/…`): its linear-approximation scope order (Mandelbrot → Julia →
  Multibrot → abs families as 2×2) matches phase 4's BLA.

## 9. Open questions

1. How much of the ~4 s all-formula compile is a startup cost users pay today on a driver update? (A6
   suggests specializing the built-in module too could cut first-launch time; out of scope here.)
2. Should the `.frm` reader accept `whitesq` (6.5% of the corpus) as a per-pixel checkerboard value,
   accepting that supersampling changes its meaning?
3. Newton-type (convergent) custom formulas: a separate bailout kind and coloring; phase 3 or later?
4. Phoenix-like formulas (previous iterate): in the IR from phase 1, deep zoom only with an author
   `perturbloop` (as UF does) unless the rule table is extended to two-term state.

## 10. Licensing

Fractadyne is `MIT OR Apache-2.0`. Kalles Fraktaler 2+, Fraktaler-3, `et` and Imagina are AGPL-3;
Iterated Dynamics and its formula-compiler, Fractal Zoomer and Mandelbulber are GPL-3. None of their code
is copied or ported: the algorithms come from the published papers and blog posts (§11), and their
**file formats** (`.f3.toml`, `.kfr`, `.frm`) are read as data. Formula corpora carry no clear
redistribution terms and are not bundled.

## 11. References

- Fractint 20.04 documentation §2.35 "Formula"; B. Beacham, *FRMTUTOR* (1995); Fractint parser source
  (github.com/LegalizeAdulthood/fractint-legacy).
- Ultra Fractal manual — formula sections and perturbation equations
  (ultrafractal.com/help/writing/formulas/fractalformulas.html, …/perturbationequations.html,
  …/writing/tips/compatibility.html).
- Fraktaler-3 3.1 manual (formula window, formula parameters) and fraktaler.mathr.co.uk.
- Kalles Fraktaler 2+ manual (mathr.co.uk/kf/manual.html) — hybrid formula designer, `.kfr` keys.
- C. Heiland-Allen: "Perturbation algebra" (mathr.co.uk/blog/2018-03-12), "Deep zoom theory and
  practice" (2021-05-14) and "… again" (2022-02-21), "Generalized series approximation" (2021-09-08),
  "Perturbing Nova" (2021-09-27), mathr.co.uk/web/deep-zoom.html.
- Corpora: Orgform (Wayback copy of nahee.com/Fractals/ORGFORM.ZIP), github.com/LegalizeAdulthood/id-libraries,
  github.com/fract4d/formulas, the Ultra Fractal public formula database (ultrafractal.com/formulas).
- The survey behind this document, with verbatim samples and per-source notes, is kept outside the
  repository (it quotes third-party formulas).

## 12. Convergent formulas: their basins and the distance to them (0.4.0-beta.2, 2026-12-12)

The last of the Fractal Forums items the user put in beta.2 (2026-12-11; the thread on Julia outlines,
where a rational map with no attractor at infinity came up), and §9 question 3. A formula whose own
test stops an orbit that settles (Newton's method, Nova, Magnet's fixed point 1) drew every settled
pixel as escaped, colored by its plain count: no basin told from another, no edge between them.

1. **The user's choice (2026-12-12): a settled pixel is INSIDE.** Inside ▸ Basin colors each basin by
   its attractor, shaded by how fast the orbit settled; Inside ▸ Distance draws the basins' edges from
   a distance estimate. Pixels that escape (Magnet's outside) stay outside, every method as before.
   The library's convergent entries open with Inside ▸ Basin.
2. **Settled or escaped.** Where the formula's own test stops an orbit: settled if the last step was
   under 1% of `max(|z|, 1)` (`ir::deriv::settled`), else escaped. *As built:* not `|z|² ≤ 4` as
   planned: many Fractint formulas use their own test as a small escape radius (`|z| < 4`, Fractint's
   `|z|` the squared modulus), and a slow escape stops with a step as large as the orbit. Without its
   own test nothing settles.
3. **Derivatives of a formula (§4.1's "forward-mode duals over the IR", built here).** `ir::deriv`
   rewrites a step into one computing `dz' = ∂f/∂z·dz + ∂f/∂c·dc` by a rule table, as `ir::perturb`
   rewrites it into δz'. *As built:* the result is an ordinary formula whose persistent variables
   carry the derivatives (`V + j` each variable's, `2V` the iterate's, `2V + 1` the step before's;
   `dc` a constant, 1 for the parameter plane, 0 for a Julia view), so the interpreters and the WGSL
   generator run it unchanged, with no new operation. Only what feeds the
   iterate needs a rule: a variable or test that reads `|z|`, `re`, `conj` or an abs fold feeds no
   derivative unless the iterate uses it; one that does makes the formula non-holomorphic, and it has
   no distance estimate (a settled pixel then still shows its basin).
4. **The distance estimate.** The escape estimate run on the last step: with `v = |z_n − z_{n−1}|`,
   `d = v·|ln v| / |dz_n − dz_{n−1}|` (the form in the Fractal Forums thread "convergent distance
   estimation" and Ultra Fractal's MMF Newton estimator, which scale `v` by `(p − 1)/2` for `z^p − r`:
   a constant factor, an offset in log2 that the inside's rate and offset absorb). Exact for a
   superattracting fixed point (the local Böttcher coordinate of `1/(z − z*)`); for one that attracts
   only linearly (Nova's roots with a relaxation, Magnet's 1) an approximation, measured below.
5. **The basin.** The attractor is where the orbit stopped. Its key, the palette position Basin colors
   the basin by: `turn(z) + ¼·log₂|z|` (wrapped), so roots on one ray (1 and 2) part as well as roots
   round a circle; in a parameter plane, where each pixel has an attractor of its own, the key varies
   smoothly with `c`. The shading: the count, smooth as D4's superattracting count from the last two
   steps' sizes.
6. **Lanes and passes** (a settled pixel's aux, as an interior one's): the key in the stripe's lane,
   `log2` of the distance in texels in the triangle's (G1's lane and units: Inside ▸ Distance reads it
   as it reads G1's), the count in the trap's (Basin's lane). The color pass learns the frame is a
   convergent formula's from a word in the shape kind's row (§14 of the coloring plan).
7. **Steps:** (a) `ir::deriv` with the f64 interpreter as its twin, unit tests against finite
   differences; (b) the WGSL derivative step and the settled branch in the custom direct loop; (c) the
   color pass, the Inside list for custom formulas, the library (a Newton's basins entry, Basin by
   default); (d) checks: GPU against the CPU twin (key, count, distance) on Newton's basins, Nova and
   Magnet, the round trip, the walk; CHANGELOG, docs, i18n.
8. **⛔The direct loop is f32 (found here).** The shader says it: its df32 runs as plain f32 on the
   shipping stacks. A converging z stops changing once its step falls under one f32 unit, and the last
   step read 0: on Newton's basins the count jumped by 2.3 and the distance went missing in rings
   (where the stop step changes), against an independent NumPy twin. So the count and the distance
   are read at the LATEST STEP f32 RESOLVES WELL, over `SETTLE_RES` = 2⁻¹² of `max(|z|, 1)` (both
   values are the same at any step of the convergence; the derivative's cancellation, `dz −
   d(f/f′)`, is worst at the last). Not a few f32 units: at four, Nova's linear rate from two noisy
   steps made its count grainy. An orbit starting within 2⁻¹² of its attractor keeps no step (count
   0, no distance). The twin keeps the same step (`Settled::kept`). Against it, on the GPU: Newton's
   key to 1e-8, its count to 2e-6 and its distance to 7e-6 in log2 at the median (p99 1.2e-4 and
   2.7e-4); Nova's count to 1.5e-4 (p99 0.12, chaotic pixels), its grain the twin's.
9. **The colors (prototyped on the GPU's lanes, 2026-12-12).** Basin: the key plus a quarter of the
   inside palette, the count running back and forth through it (a triangle wave, no seam). Not the
   key's color with the count as its lightness: one attractor (Magnet's 1) is one color, and a dark
   palette color showed nothing. Distance: as G1's, `log2` in texels under the inside's rate.
10. **The distance against the truth.** Newton's basins, 40 random points, against a brute-force
    distance to the nearest point of another basin (256 rays, bisection): read at the last step 0.65
    to 1.10 times it (median 0.85), at the kept step 0.65 to 1.00 (median 0.84).
11. **What changed for existing views.** A settled pixel is inside: a convergent formula with a
    solid inside draws its basins one color (Newton's plane all of it). The collection's convergent
    entries (Nova, Magnet I and II, and the new Newton's basins) open with Inside ▸ Basin
    (`StartView::inside`); a saved formula keeps Basin or Distance in its view. The self-test judge of
    the custom formulas reads a settled stop as inside.
12. **The checks (full, at 7356f4a8 on the RTX 3080).** The self-test group `settled-basins`
    renders Newton's basins (a Julia view, Distance), Nova (Basin) and Magnet I (Distance) at 96×96
    and holds the GPU's lanes to the f64 twin (`ir::settle_f64`, `settled_lanes`): at least a quarter
    settled, 98% agreeing on which, each settled pixel inside under a solid inside, the key's p99 1e-4,
    the count's p95 0.02, the distance's p95 0.02 in log2. Sabotage (the distance without `|ln v|`, a
    wrong `SETTLE_LREF`) fails all three. Newton's basins on DX12 and Vulkan differ at 0.4% of pixels,
    at the boundaries' chaos. The rest as main: unit tests 2869, `--gputest`, the self-test 906/906
    and 37/37 goldens, the walk (283 steps, 0 failures; Magnet I opens with Basin, its basin of 1 in
    count rings, the bodies that never settle black).
