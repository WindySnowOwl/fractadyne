# Masses: points that pull or push the orbits (plan, 0.4.0-beta.2)

The user (2026-12-08): "Consider this: the ability to place attractors and repulsors that perturb the orbits
like gravity. How might that work and look?"; after a CPU prototype
(`local/research_notes/Fractal coloring methods/prototype/gravity/`: `grav.py`, `sheet1.png`, `grav_anim.py`,
`circling.gif`): "Plan masses for beta 2". The release target beside the standing-wave traps
(`design/coloring-plan.md` §12). The user's answers to §8 (2026-12-08): Burning Ship included, momentum in
beta.2, up to four masses for now. Then: "Could we add orbital simulations for the masses?": §9, the masses
moving in each other's fields (`orbits.py`, `orbits.gif`), CONFIRMED for beta.2 (the user, 2026-12-08: "yes,
beta 2"; pushes and swirls move as pulls do; masses that meet pass through each other).

## 1. What it is

A mass k sits at p_k in the orbit's plane, with a strength g_k and a softness s_k. Each step of the orbit adds
every mass's pull to the fractal's own step f:

    z ← f(z, c) + Σ_k F_k(z),    F_k(z) = g_k (p_k − z) / (|p_k − z|² + s_k²)

| Part       | What it does                                                                                                                | In the prototype                                                                         |
| ---------- | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Position p | where the mass sits, in the plane the orbit moves in (the overview's own coordinates)                                       | dragged on the view                                                                      |
| Pull       | the real part of g: positive pulls the orbit toward p, negative pushes it away                                              | ±0.02 to ±0.1 shows clearly; a mass matters only where orbits pass (within about 1 of 0) |
| Swirl      | the imaginary part of g: the pull turned sideways, round the mass                                                           | twists the set round the mass                                                            |
| Softness s | keeps the pull finite at p: the pull is strongest at distance s                                                             | 0.05                                                                                     |
| Falloff    | the plane's own gravity, 1/r (above), or 1/r², the same with the denominator to the power 3/2: sharper and shorter-reaching | 1/r² makes a tight whirl next to the mass                                                |
| Momentum μ | (in beta.2: the user) v ← μ v + Σ F_k(z), z ← f(z, c) + v: an orbit keeps part of its last pull                             | spreads the change further, with some speckle                                            |

The set itself changes: an attractor grows hooks, curls and new buds toward itself, a repulsor bites into the
set and turns parts of it to dust, a swirl twists it. The coloring-only reading (the plain orbit, colored by
the pull it felt) was prototyped and dropped: it reads as a map of the field, a weaker cousin of the point
trap.

⛔**Names.** The app's "attractor" is the attracting cycle (the basins, D4; the period inside, D3). In the
interface a mass pulls, pushes or swirls; "attractor" and "repulsor" stay out of its messages.

## 2. The arithmetic, tier by tier

The pull reads |p − z|², which takes the conjugate: the step is no longer a complex-analytic map, and its
linear part in z is a real 2×2 matrix (the multiply by f′ plus the pull's Jacobian), as a fold family's is
(Burning Ship, Tricorn, Celtic, Buffalo: `design/power-families.md`, `reference/bla_fold.rs`). Every tier
follows from that.

1. **Direct and df32** (shallow): the term added in the step, under a pipeline constant (`MASSES`) so a frame
   without masses keeps its pipelines and its pictures bit for bit, as the trap tiers do.
2. **The reference** (deep): the orbit of the view's center in arbitrary precision, with the masses' term
   (the bignum path already divides and conjugates for custom formulas). Moving a mass at depth builds a
   new reference.
3. **The perturbation step** (deep): δ' = f's own δ-step + ΔF, with ΔF in a form that never subtracts two
   nearly equal values. With d = p − Z (Z the reference) and D = |d|² + s²:

       ΔF = F(Z + δ) − F(Z) = g · (2d·Re(d δ̄) − δ·D − d·|δ|²) / (D · (|d − δ|² + s²))

   every term of its numerator is of order δ. For 1/r² the same, with the powers 3/2 (worked out and
   tested against bignum before it is written in WGSL). In df32 and in floatexp.
4. **No series approximation** with masses (it assumes a complex-analytic step). **BLA:** first none, and
   the deep speed measured (the custom formulas run deep without it at about the built-ins' speed); then,
   if the measurement asks for it, the fold families' 2×2 BLA with the masses' Jacobian in its linear part
   and its radius from the term's second-order bound, which grows near a mass (g |δ|² / D^(3/2)).
5. **Custom formulas** keep writing their own term (they can today: `z = z^2 + c + p2*(p1 - z)/((p1 -
   z)*conj(p1 - z) + 0.0025)`, p1 the position, p2 the strength). The built-in masses apply to the
   Mandelbrot set, the Multibrot sets, their Julia sets, and Burning Ship (the user, 2026-12-08). Burning
   Ship already folds, so its step's linear part is a 2×2 map before any mass: the masses add their
   Jacobian to it, and its deep path (its own δ-step and 2×2 BLA) gains ΔF as the others do. Its higher
   powers share its code and come with it unless step 1 finds otherwise; the other fold families
   (Tricorn, Celtic, Buffalo) stay out until asked.

## 3. What else it touches (rules)

1. **The derivative.** Every coloring and tool that reads the complex derivative (the distance estimate,
   lighting, the minibrot and Misiurewicz solvers, and the rest found in step 2: §11) is unavailable with
   masses, as with a fold family, and the panel says why (egui drops `on_hover_text` on a disabled widget:
   the reason goes in `on_disabled_hover_text`, as since c6df9b4c, or beside the control). Orbit statistics
   (traps, stripes, orbit shape) read the moved orbit and work unchanged.
2. **The repeat check** (a cycle found when z repeats bit for bit) stays valid: the step is still a fixed
   map of z. With momentum the state is (z, v): both must repeat.
3. **Keys and caches.** The masses are part of the formula: the iteration key, the reference's, the export
   cache's, the thumbnails' and the view file's. Any change recalculates.
4. **Pricing.** Each mass adds work to every step: its cost measured on the RTX 3080 in direct steps and
   priced into the live budget as the traps are (`trap_step_weight_of`). ⛔Priced from a MEASUREMENT, not a
   guess: on 2026-12-08 a trap shape priced at 8 steps where it costs under 1 cut cheap frames into many
   small passes, and PLUTO's RTX 3070 captured them unfinished.
5. **Momentum's state** (in beta.2: the user). v is a second per-pixel value that a chunked walk must carry
   between passes, and the four state targets are full (z, δz and the trap's aux). Momentum frames draw in
   tiles only, priced to stay short, unless a fifth target is added (its cost measured first); the
   perturbation step carries v's own δ beside δz, and the reference v beside Z. (As built, neither: v
   rides in the derivative's state, which a frame with masses does not use, §17 item 1.)
6. **Precision of a position.** p is f64. Past about 1e13x a drag cannot move a mass by a pixel; there the
   markers hide and positions are typed. ⛔And past about 1e16x the picture depends on every bit of every
   mass's position, pull, swirl and softness (step 1, §10): view files, tours and the session keep them
   exactly (a float64 written so it reads back to the same bits), and a test's truth iterates with the
   float64 values, never the decimals they were typed as.
7. **Julia sets** take the masses too (the same step, c fixed); the dual view shows both.
8. **Determinism.** The pull divides: GPUs and the CPU twin round differently, so the self-test compares
   with tolerances (as the custom formulas' gates), and the cross-GPU goldens get a masses view.

## 4. The interface

1. A **Masses** section in the Controls panel: Add mass; each mass's row: position x and y, pull, swirl,
   softness, a remove button (up to four masses: the user, for now); below, falloff (1/r or 1/r²) and
   momentum.
2. **Markers on the view**: each mass drawn where it sits (a plus for a pull, a minus for a push, a spiral
   for a swirl), dragged to move it. At shallow depth the picture follows the drag live (direct arithmetic,
   no reference); deep, the marker moves and the picture recalculates on release.
3. **Tours**: position, pull and swirl are keyframe fields, so a tour can move a mass (as `circling.gif`).
4. **Command line**: `--mass X,Y,PULL[,SWIRL[,SOFT]]` (repeatable), `--mass-falloff 1|2`, `--mass-momentum M`.
5. **View files and the session**: the masses as keys; the tour format's next number.

## 5. The order

| Step | What                                                                                                                                                                                                                   |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Evidence first: the custom formula above, run in the app at the overview, 1e10x and 1e30x (does its deep path take the term, and at what speed; done 2026-12-10, §10); the defaults and slider ranges in the prototype |
| 2    | Core: `Masses` (up to four), the f64 CPU twin, the bignum reference step, ΔF in its safe form; the list of what reads the derivative                                                                                   |
| 3    | GPU direct and df32 under `MASSES`; every frame without masses bit for bit (the gate); each mass's cost measured and priced                                                                                            |
| 4    | Deep: the perturbation step in df32 and floatexp, no SA, no BLA; its deep speed measured                                                                                                                               |
| 5    | The 2×2 BLA, if step 4 asks for it                                                                                                                                                                                     |
| 6    | App plumbing: session, view keys, tour fields and keyframes, the command line, caches' keys, the derivative's tools off with their reasons                                                                             |
| 7    | The interface: the panel section, the markers and their drag                                                                                                                                                           |
| 8    | Momentum                                                                                                                                                                                                               |
| 9    | Orbital motion (§9), confirmed 2026-12-08; built 2026-12-12 (§18)                                                                                                                                                      |
| 10   | A showcase tour (masses in orbit round the set); translations, CHANGELOG, Help; the gate (self-test, both cards' walks, PLUTO); built 2026-12-13 (§19)                                                                 |

## 6. Tests

1. **Unit:** the CPU twin's step against bignum; ΔF's safe form against F(Z + δ) − F(Z) in bignum, at δ from
   1e-3 down to 1e-300 (floatexp); a mass on the real axis keeps the picture's mirror symmetry; pull and
   swirl zero is bit for bit no masses; the softness bounds the pull (no NaN at p).
2. **Self-test:** GPU against the CPU twin at shallow views (each falloff, a pull, a push, a swirl); deep
   pixels against bignum at 1e10x and 1e30x (as the custom formulas' deep gate); a masses view in the
   goldens; the coloring matrix with masses.
3. **UI walk:** add, drag (shallow, live), drag deep (release recalculates), remove, the derivative's
   methods off with their reasons, in English, en-XA and a long language.
4. **Speed:** the live price against a measured frame (cards: RTX 3080, RTX 3070, RX 6800 XT).

## 7. Risks

1. A mass near where most orbits pass can make the deep reference escape early or the δ-steps grow fast:
   the rebasing and glitch handling of the fold families are the model; step 4 looks for it at the seahorse
   valley and a minibrot with a mass beside it.
2. The pull near p is steep for a small softness: a floor on the softness (set in step 1) keeps f32 from
   overflowing.

## 8. The user's answers (2026-12-08)

| Question                                                                                               | Answer                              |
| ------------------------------------------------------------------------------------------------------ | ----------------------------------- |
| Which fractals: the Mandelbrot set, the Multibrot sets and their Julia sets, or the fold families too? | "include burning ship" (§2 point 5) |
| Momentum in beta.2 (its frames in tiles only, rule 3.5), or later?                                     | beta.2                              |
| Up to four masses, or another number?                                                                  | four, "for now"                     |

## 9. Orbital motion for the masses (CONFIRMED for 0.4.0-beta.2, the user 2026-12-08)

The user: "Could we add orbital simulations for the masses?" Prototype: `orbits.py`, `orbits.gif` (a binary
pair, the figure-eight, a planet round a fixed sun; each frame the set re-rendered with the masses where
they are, and their trails).

1. **The model.** Each mass moves in the field the others make at its position: the same field the
   fractal's orbits feel (its pull, push and swirl, the falloff, the softness). A pull draws the others in,
   a push drives them off, a swirl sends them round it. A pinned mass stays put (a sun). With strengths of
   different signs the forces are not equal and opposite (a pushed mass chases the one it pulls): allowed,
   and the presets do not use it.
2. **The integrator.** f64 on the CPU, a fixed step, kick-drift-kick leapfrog (symplectic: its energy error
   oscillates instead of drifting), with sums, products, quotients and square roots only (no `mul_add`, no
   transcendental functions): every machine computes the same bytes, so the farm's clients, PLUTO and an
   export agree on where every mass is at time t. Up to four bodies cost microseconds a step. The fixed step
   comes from the softness and the strengths, so a close pass stays accurate.
3. **Time.** The view stores the start state (each mass's position and velocity) and a time t; the masses
   at t come from stepping the start state t/dt times, with checkpoints kept for scrubbing. A Motion row
   plays, pauses, steps, resets and sets the speed; a tour keyframes t, or plays it at a rate.
4. **Velocities.** Each mass's row gains vx and vy, and its marker an arrow to drag (a throw); presets fill
   them.
5. **Presets that loop.** The binary pair (closes to 1e-7 in the prototype), a planet on a circle round a
   fixed sun, the Lagrange triangle (three equal pulls turning rigidly), and the figure-eight (three equal
   pulls, 1/r²). The softening breaks the figure-eight's exact choreography: in the prototype it closes to
   about 2% of its size after a period, so step 1 searches for the softened system's own periodic start
   (a shooting search) and stores it with the preset. A preset with a known period lets a tour or zoom
   video render exactly one period and repeat without a jump. An eccentric orbit under 1/r precesses into a
   rosette and does not loop (offered as it is).
6. **Rendering.** Every time step is a new formula, so a full recalculation: live at shallow depth (direct
   arithmetic, priced as a drag is, a lower resolution while playing and the full one when paused),
   offline at depth (tour renders, zoom videos and the farm render each frame on its own, from t). No reuse
   between frames while playing (reprojection and the reuse of earlier passes are off).
7. **Trails.** An overlay of each mass's recent path, as the orbit overlay is drawn; optional.
8. **Relation to `design/simulations.md` §4.5** (gravity as a picture source, tens of thousands of bodies
   on the GPU): it shares the leapfrog and the figure-eight's gate only. Four bodies on the CPU have none
   of that proposal's open determinism questions (its §6 and §8 question 1).
9. **Tests.** The binary's period against its formula; energy bounded over 10⁴ steps for equal pulls
   under 1/r²; the same t giving the same bytes in two runs and in a farm client; each looping preset
   closing within its tolerance; the GPU's frame at t against the CPU twin; a UI walk step that plays,
   pauses and scrubs.
10. **Answered (the user, 2026-12-08):** in beta.2 ("yes, beta 2"); pushes and swirls move as the pulls do
    ("all 3"); masses that meet pass through each other, the softening keeping a close pass finite ("pass
    through"), never merge.

## 10. Step 1 as found (2026-12-10)

The custom formula of §2 point 5, `z = z^2 + c + p2*(p1 - z)/((p1 - z)*conj(p1 - z) + 0.0025)`, one pull
of 0.05 at 0.35 (p1 = 0.35, p2 = 0.05), run headless by main's build 8453 on the RTX 3080 (`--render`,
`--render-iter`), against escape counts at radius 256 in 50 digits (stable at 100 and 200). Scripts and
pictures: the prototype's `gravity/step1/` (`masses_deep.py`, `precision_check.py`, `pixel_grid.py`,
`rate.py`).

1. **The overview** (direct arithmetic) draws what the prototype did: the cusp becomes a crescent facing
   the mass, the period-2 bulb thins to a spindle, the boundary roughens. With p2 = 0 the formula draws
   the plain Mandelbrot set.
2. **The deep path takes the term.** At a boundary point found by bisection, 25 pixels a view against the
   truth: 1e10x (df32) 25 of 25, one of them a pixel whose half-pixel neighborhood is 8 of 49 inside,
   where the app read inside; 1e20x (df32) 25 of 25; 1e30x (floatexp) 25 of 25. The app's smooth count
   runs 2 to 3 below this escape count, as it does for the plain set (the controls: `z = z^2 + c`, and the
   formula with p2 = 0, the same counts as each other).
3. ⛔**The truth must use the float64 constants.** A formula's numbers are doubles, and the deep
   reference iterates with exactly those: 0.0025, 0.35 and 0.05 are each a few parts in 1e17 off. With
   decimal constants the truth found a boundary point 3e-14 away from the app's, and at 1e30x it scored
   a correct render 0 of 25 (the app's flat picture there, every pixel escaping at step 180, is the
   float64 formula's). Hence §3 rule 6's second half.
4. **Speed.** 400x300, 6,000 iterations, two runs each, in billions of steps a second:

   | Depth | `z^2 + c` | the term, p2 = 0 | a pull of 0.05 |
   | ----- | --------- | ---------------- | -------------- |
   | 1e10x | 41        | 19               | 15             |
   | 1e20x | 52-57     | 24-25            | 12             |
   | 1e30x | 18-19     | 10.3             | 8.5            |

   The term's arithmetic alone halves the custom formula's step rate. With a pull, the pixels rebase
   onto the reference's start about once every 3 steps (the plain set: almost never): where orbits pass
   near the mass they leave the reference at once, and the reference stops helping (§7 risk 1). The
   built-in step (§2) has to do better than this: its cost is measured in step 3 against these numbers.
5. **Deep pictures are streaks.** The pull is not complex-analytic, so the step stretches one direction
   far more than the other, and at 1e10x to 1e30x a boundary point shows diagonal stripes with bands of
   speckle between them (structure finer than a pixel), not minibrots. Deep zooms with masses will look
   like this; the showcase (step 10) belongs at shallow depth and in motion.
6. **The ranges and defaults** (the prototype, `step1/ranges.py`: `sheet-pull.png`, one mass at 0.8i,
   pulls and pushes against softness; `sheet-swirl.png`, swirls under each falloff). Looked at:

   | Setting  | Slider      | A new mass | Why                                                                                                                                                                                                           |
   | -------- | ----------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | Pull     | −0.2 to 0.2 | 0.05       | 0.01-0.02 barely shows (a notch by the mass); 0.05 a clear hook; 0.1 the top curls and the set shifts; 0.2 a plume curls toward the mass and the whole set warps. Pushes: −0.05 a dent, −0.1 the top flattens |
   | Swirl    | −0.2 to 0.2 | 0          | under 1/r, 0.05-0.1 twists the whole set gently; under 1/r² the same swirl draws a whirlpool of rings at the mass and an echo of it where the orbits it turned land (lower left)                              |
   | Softness | 0.01 to 0.2 | 0.05       | 0.01 to 0.05 look alike at the overview (a small eye at the mass); 0.2 softens the curl. The floor 0.01 draws cleanly in float64                                                                              |
   | Falloff  | 1/r or 1/r² | 1/r        | 1/r² is far stronger close in (its peak pull about 0.4 g/s², 1/r's g/2s) and far weaker away: tight whirls                                                                                                    |

   ⚠The floor is checked in float64 only. Under 1/r² at softness 0.01 the step's slope near the mass
   reaches about g/s³ (2e5 at a pull of 0.2): step 3 compares the GPU's f32 with the CPU twin there,
   and raises the floor under 1/r² if f32 shows noise near the mass.

## 11. What reads the derivative, or assumes the plain step (step 2, 2026-12-10)

A sweep of the three crates and the shader (spot-checked: the caps, the shader's derivative condition, the
period walk's gate, the hard-coded Mandelbrot tests in the reference). ⛔**Every gate today is keyed on the
formula id**, so Mandelbrot, a Multibrot or Burning Ship with masses passes all of them as it is. Two
inputs are needed: the core's `formula::caps` taken for (formula, masses active), so the app's gates follow
as they do for a fold family; and the shader's `MASSES` constant added to every condition below that
tests `iu.formula`.

**Off through the caps once they take the masses** (each already off, with its reason, for the folds):

- The Distance and Fringe methods (`Lacks::DistanceEstimate`), relief lighting and gloss, distance glow,
  edge shading, equipotential lines and rays (`caps.distance_estimate`; the shader writes no derivative
  unless `iu.formula <= 3u || iu.formula == 8u || fam_holo(...)`, wgsl ~2816, 3347, 3617, which
  `de_gate_tests.rs` pins to the caps).
- The minibrot finder (`nucleus_finder`), the feature go-to, the Misiurewicz explorer and the
  autopilot's Misiurewicz target, snap to nearest center (`feature_solvers`).
- The series approximation (`series_approximation`), which also stands for "z^d + c" in `basin_for` and
  `cycle_stop_for` (`render.rs`, Julia basins and the early stop, `cycle.rs`'s complex Newton and the
  Schwarz lemma's stop radius) and in placing the trap on the cycle (`trap_cycle.rs`).
- Resumable chunk passes (`resumable_passes`): their resolve computes the derivative unconditionally.
- The zoom video and its strips (`zoom_video_family`, a list): `kf_count` steps back by the plain step.

**Gates that test the id directly, each needing the masses too:**

- The periodic reference (`reference.rs` 1217, 2931, 4016: `formula != MANDELBROT`), which feeds the
  shader's fold wrap, the reference pick's nucleus hint, `cycle_of_reference` and the renormalized step
  (`render.rs` ~1897, shader `rn_on`). With masses on Mandelbrot it would run.
- Snap zoom to features (`zoom_snap.rs` 98, `== Mandelbrot`; its real-axis snap also assumes the mirror
  symmetry an off-axis mass breaks).
- The reference's precision schedule (`reference.rs` ~546-800): complex dZ/dc, or the folds' 2×2
  Jacobian without the masses' term. Extend it with the term's Jacobian or switch it off with masses.
- The shader's other id tests: `period_holo` (the inside by its period, D3, and the parameter plane's
  basins: their walk re-steps without the masses), `bla_formula`/`bla_fold` (a complex BLA applied to
  Mandelbrot with masses would be wrong: none, or the 2×2 tree with the masses' Jacobian, step 5),
  `rn_on`, `tail_df32_ok` (the df32 tail phase hard-codes 2Zδz + δz² + δc), `honest_power` (Multibrot
  Julia views replace the whole step).
- The reference pick's perturbation scoring (`perturb_scoring_supported`, the z^d + c δ-step).

**Not grayed today for the folds either** (they fall back without a word; with masses the same): palette
anti-aliasing's distance footprint, the band texture's "only near the set", coloring hooks (they get the
no-distance sentinel), the angle colorings' distance-filtered edges, the Inside-by-period choice, the
trap's Place on the cycle button (a toast only), snap zoom's checkbox. The autopilot's Detail target falls
back to escape counts only if the shader writes the sentinel, not a wrong distance. TODO.md lists 45
disabled controls with no reason yet; the masses' new gates give theirs.

**Unaffected:** the exact-repeat cycle check (§3 rule 2), Pauldelbrot glitch detection (a precision
test), auto-iteration, orbit statistics, traps. (The orbit overlay was listed here and was NOT: it
iterated the plain step until §20.)

## 12. Step 3 as built (2026-12-10): direct mode

1. **The shader.** `MASSES` (a pipeline constant) adds `masses_df(z)`, Σ F in df32, after the step in the
   direct loop and in its chunk twin; every setting goes up in df32 (`mass_rows`: three rows a mass after
   the standing waves' rows), so the direct picture follows the float64 settings to df32's reach, and a
   new `df_sqrt` serves 1/r². The three distance writes test `!MASSES && (...)` (`de_gate_tests`).
2. **The pipelines.** `iter_constants` takes the masses (128 maps), the live renderer's slots double
   (`ITER_SLOTS`, 55, built when a frame with masses first needs one), and the export cache keys on them.
   A frame or request with masses never chunks (`ExportRequest::resumable`): the chunk passes have no
   term. Keys: `Masses::key` (every setting's bits) in the GPU's `IterKey` and the app's `settings_hash`.
3. **Only direct mode so far.** An export past direct arithmetic's reach is refused
   (`GpuError::MassesTooDeep`); the live view leaves the masses off a deeper frame (step 4 brings both
   perturbation modes).
4. **The command line.** `--mass X,Y,PULL[,SWIRL[,SOFT]]` (up to four) and `--mass-falloff 1|2`, for
   every launch (a window too, which is how the live path was checked before the panel exists). A value
   `Mass::held` would repair is refused instead.
5. **Checked.** Without masses, the gate's 21 renders pixel for pixel as the build without the code.
   With them, against a float64 twin over every pixel (`twin_check.py`): five views 0.05 to 0.5% of
   counts off by more than 1.5, 0.004 to 0.1% inside against outside. The seahorse valley with a strong
   mass in view (softness 0.02) 20%: that view's own float64 twin moves 9-11% of its pixels when every
   c moves by 1e-14 to 1e-12, and the same view without masses (df32 against float64 there) is 2.3%
   off where it moves 0.26%: every view sits 2-9 times above its own sensitivity, the masses' or not.
   The live window (`--shot` with `--mass`) draws them in both panes of the dual view.
6. **The price** (`masses_steps`): the RTX 3080, an all-interior view with the exact-repeat check off,
   masses far off with tiny pulls: 1 to 4 masses 1.22, 1.71, 2.22, 2.71 plain steps a step under 1/r,
   1.32, 1.93, 2.55, 3.14 under 1/r²; priced at 1.25, 1.75, 2.25, 2.75 and 1.35, 2.0, 2.6, 3.2. It joins
   a trap's in the live budget (`trap_price`, `MandelbrotParams::trap_step_weight`) and scales an
   export tile's work.
7. ⛔**A count below 0 is the inside.** At the softness floor under 1/r² (a swirl of 0.2, softness 0.01,
   the view on the mass), 690 pixels the float64 twin let escape read inside; a 50-digit referee sided
   with the twin on all 16 sampled. Not the arithmetic: step 1's pull puts such an orbit within 0.005
   of the mass, step 2's (715) throws it to |z| = 716, and its smooth count, 2 + 1 − log2(log2 716) =
   −0.25, reads as the inside to every reader. The count is clamped at 0 under `MASSES`
   (`smooth_count`), as a custom formula's module clamps its own: 10 pixels apart after, 0.008%. The
   floor holds otherwise: a pull of 0.2 there, 1/r² 0 pixels off and 1/r 0.05%.
8. **Open.** The masses' pipelines build cold on the UI thread (10 s on the RTX 3080 the first time):
   warm them on a worker when masses appear (step 7, with the panel). Not on the RTX 3070 or the
   RX 6800 XT yet. The self-test (step 10) should hold a view like item 7's: no escaped pixel inside.

## 13. Step 4 as built (2026-12-10): the perturbation modes, for exports

1. **The reference.** `reference_orbit_masses_t` (core) adds Σ F(Z_n) after each step, in arbitrary
   precision at the build's bits (`Masses::force_bf`, carried into the backend exactly); every step
   at full precision (the precision schedule reckons the fractal's own derivative), no periodic stop,
   the generic loop in either backend (MPFR's in-place loop has no term). The tail keeps the masses,
   so `extend_reference_orbit` continues the same map. Unit tests: the samples follow an orbit
   iterated by hand (c plane and Julia, Mandelbrot and Burning Ship, both falloffs; the pull taken
   at Z_{n+1} instead fails at step 1), an extension equals the build at once, and still masses
   build the plain orbit bit for bit.
2. **The app's reference.** A build with masses takes the custom formula's path (`center_reference`):
   the view center, or the longest of a 3×3 grid when it escapes early; no pick, no series, no BLA,
   no critical orbit, no extension, no disk cache. Its key (`reference_step_key`: a custom formula's
   picture key XOR `Masses::key`) is what every test of a reference against the values compares, so a
   reference for other masses never draws a frame.
3. **The shader.** ΔF in the safe form of §2 point 3: `masses_delta_df` (mode 0) and
   `masses_delta_fe` (mode 2; the ordinary factors d, D, D′ in df32, δ and the numerator in
   floatexp), added after the formula's own δ-step from Z_n and δz_n. Under `MASSES` none of the
   shortcuts that assume the fractal's step: the series skip, BLA, the renormalized step, the df32
   tail, the critical orbit, the period walk (that last one in direct mode too: it re-stepped
   without the masses since step 3), and no derivative is carried (nothing reads it; leaving it out
   made a mass's ΔF about 25% cheaper). The direct mode's refusal of deeper exports is gone.
4. **⛔The live view still shows masses only in direct mode** (`live_masses`): its references carry
   none (`masses: None` in the live, hold and lookahead builds; `custom_reference_key` is the live
   key, `export_reference_key` an export's), and an export borrows no live reference while masses are
   set. A live deep frame with masses waits for its pricing to be checked on hardware: the live
   budget prices a frame's pixels by `trap_price`, but the dispatch ceiling
   (`calibration::ceiling_for`) and the live-refresh admission count plain steps, and a step with
   masses costs 8 to 24 of them. To try on PLUTO first (a device loss here takes the user's session).
5. **Checked** (RTX 3080). Without masses, 21 shallow and 11 deep renders (df32 with the series and a
   trap, the period inside, floatexp with BLA and the tail, a minibrot's renormalized step, a deep
   Julia set, Burning Ship, Multibrot 3) pixel for pixel as step 3's build. With masses, against 60
   digits (`prototype/gravity/step4/masses4_truth.py`, 25 pixels a view, 6,000 iterations): one pull
   under 1/r at a boundary point 24 of 25 at 1e10x (mode 0), 1e30x and 1e40x (mode 2), each miss a
   pixel whose half-pixel neighborhood runs from 157 steps to the inside; a pull with a swirl and a
   push under 1/r² 25 of 25 at all three, every count 2.0 to 3.0 below the escape count. Against the
   float64 twin in mode 0 (1e6x, 1e9x, every pixel): the 1/r² pair 0.02% apart; the 1/r pull 2 to
   4%, where the twin itself moves 2.6% of its pixels when c moves by 1e-16. Sabotaged (no ΔF), the
   same truth scores 12 to 13 of 25. Deep pictures are the streaks §10 item 5 found.
6. **Speed and price.** Per executed step on the RTX 3080, an all-inside Julia view (every pixel runs
   every step), masses far off with tiny pulls, plain without BLA, tail or renormalized step; 320x200
   (the mode's own ratio) and, for one mass, 1024x768 at full occupancy (the absolute cost):

   | Mode         | plain, 320x200 | 1 mass  | 4 masses | In the mode's steps | 1 mass, 1024x768 |
   | ------------ | -------------- | ------- | -------- | ------------------- | ---------------- |
   | direct (1)   |                |         |          |                     | 0.052 ns         |
   | df32 (0)     | 0.043 ns       | 0.34 ns | 0.98 ns  | 8 to 23             | 0.29 ns          |
   | floatexp (2) | 0.10 ns        | 0.40 ns | 1.08 ns  | 4 to 11             | 0.23 ns          |

   Either falloff alike. `masses_step_weight` prices the live budget in the mode's own steps.
   `masses_direct_steps` prices an export in the card's direct steps (`card_step_ms(1)`, the dispatch
   ceiling's calibrated 5.35e-9 ms on the 3080, ⛔not a direct step measured here, 0.013 ns, which
   first made the table 2.4 times low): one mass about 10, 54 and 44 of them direct, df32 and
   floatexp, four masses 1.2, 2.9 and 2.7 times that; priced a little above. ⛔Direct mode's cost
   depends on the view: in the c plane (inside the cardioid, 800x500 and 1024x768) one and four masses
   cost 1.6 and 3.2 plain direct steps, as step 3 measured, in this Julia view 4.6 and 5.1; not
   understood (one difference: the c-plane renders chunked, the Julia renders ran whole). The export
   prices the Julia view's; the live view's direct price (`masses_steps`) is still the c plane's.
7. **⛔⭐A frame with masses is LATENCY bound: an export chunks it.** Smaller tiles did not help: a
   16x16 render (about one warp group) of the all-inside view costs per step, along one pixel's chain,
   1.5 and 2.0 us direct, 5.6 and 15 us in df32, 8.7 and 23 us in floatexp with 1 and 4 masses
   (plain 0.33, 1.0, 2.5), so a 150,000-iteration floatexp render with masses would hold one dispatch
   for seconds whatever its tile (as an outline trap's did, 2026-12-03). Step 3's "never chunks" was
   the hole. Now an export's chunk passes compile the term in (`chunk_constants(.., masses)`; the
   df32 and floatexp chunk loops add ΔF as the single pass does, carry no derivative, take no series
   or BLA; the resolve writes no distance when the masses' uniform head counts any), the pricer opens
   each tile's first window from `masses_serial_ms` (four times the 3080's chain, as the trap shapes'
   serial costs are), a frame with masses takes no step-bounded tiles (their prior is a plain step's),
   and the glitch corrector's gather pass (whose dispatch is one pixel's whole chain, and which has no
   term) leaves its pixels to the tiled path. A chunked tile is not shrunk by its whole ask (its
   windows bound each dispatch): weighed so, 400x300 at 6,000 iterations ran as 27 tiles of one
   window each, each its slowest chain's ~86 ms, 2.3 s; now 2 tiles, 0.35 s. A frame that cannot chunk
   (Burning Ship's family has no resumable passes; a device without the state targets; stripes and the
   other statistics that add up along the orbit) opens its tiles at what one pass may hold at
   `masses_serial_ms` (Burning Ship with one mass in df32: 18,181 iterations) and climbs from there by
   measured time where points are left (`climb_ask`, 2026-12-25); it is refused only where a tile of
   8 px cannot (`GpuError::MassesTooLong`). Until then every such frame asking for more was refused. Checked: chunked against single-pass renders (the build before, which
   never chunked masses) bit for bit in every EXR channel, in direct, df32 and floatexp (one PNG
   83 pixels apart with its EXR identical: the color pass's whole-frame readings sample a grid per
   tile, and the tiles moved); two masses under 1/r² at 1e30x and 100,000 iterations: 2 tiles, 28
   passes, the longest dispatch 352 ms, 3.7 s (320x200); Burning Ship at 3,000 iterations drawn, at
   100,000 refused.
8. **Open.** The live deep frames (item 4), and the live view's own walks with masses (its chunk
   pipelines never take the term, so a live direct frame with masses still runs whole: a frame at a
   high iteration count is exposed as step 3 left it). Burning Ship with masses past the guard's
   count. Speed: a mass costs about 0.3 ns a step in df32 and floatexp, where in direct mode in the
   c plane it costs about a quarter of a direct step (§12 item 6); in step 1 the custom formula's
   leaner floatexp loop ran about 3x faster at the same 1e30x view; to try: ΔF's ordinary factors in
   f32, a leaner loop. A reference with masses is never extended or reused across pans (deep live
   frames will want it), and every pan builds a new one.
9. **On PLUTO (2026-12-11, field agent v44, dev.74).** The step's exports on the RTX 3070 and the
   RX 6800 XT. The 3070's EXR channels are the 3080's bit for bit in all six views. The 6800's df32
   at 1e10x differs from NVIDIA's only in chaotic pixels and is as right against the 60-digit truth:
   view A 25, 24 and 24 of 25 at 1e10x, 1e30x and 1e40x, view B 25 of 25 at all three; on the 24
   pixels where the cards disagree, the truth sides with the 3080 on 6 and with the 6800 on 5. The
   longest dispatch of the 100,000-iteration renders: 374 ms on the 3070 and 195 ms on the 6800
   (391 ms on the 3080). The 6800 runs floatexp with masses about 3.5 times faster than the 3080
   (1.0 s against 3.7 s). Not tried there yet: the live deep frames (item 4).

**Steps 1 to 4 merged into main 2026-12-11** (`59bff160`, the user: "Merge masses"): `--mass` and
`--mass-falloff` from the command line. The rest of §5's order goes on a new branch.

## 14. The live view's deep frames (2026-12-11, `feat/masses-live`; the user: "Continue")

Step 4 left the window drawing masses in direct mode only (§13 item 4), and its walks without them, so a
live frame with masses ran whole: one dispatch a tile over every iteration, one pixel's latency-bound
chain bounding it whatever the tile's size (a direct frame at a high iteration count since step 3 too).

1. **The live view's references carry the masses at any depth** (`masses_now` in the live, hold and
   lookahead builds, which take `center_reference` as an export's do). The key every reference is held
   to (`custom_reference_key`) is now the custom formula's values and the masses, live or exported (the
   export's own key, `export_reference_key`, is gone), so a reference for other masses is dropped
   before a frame draws (`drop_refs_of_other_values`). An export borrows the live reference only when
   it was built for the view's values and masses (`RefCache::ref_values`, asked in `live_ref_fields`;
   before, it refused whenever masses were set).
2. **The live walks take the term.** The live renderer's chunk pass with `MASSES`, three state targets
   in direct mode and df32 (`fs_iterate_chunk`) and four in floatexp (`fs_iterate_chunk_fe`), kept in
   `masses_chunk` and built by the app before the frame that first walks (`prepare_masses_chunk_now`),
   the paint callback's build the fallback; its resolve is the plain one, as an export's is. A trap
   walk's pairs with the term too (`trap_walk_slot(.., masses)`, 4 × 7 slots). ⛔Never the plain chunk
   pass for a frame with masses: none (the dispatch clamped) where the device lacks the targets.
3. **A frame with masses is resumable** (the app's `resumable`, and `MandelbrotParams::resumable`,
   which a second GPU's worker asks: `worker_draws`, `LiveTwin::walk`), so the live budget walks it in
   iteration windows as any other, and the worker takes its moving frames, its passes priced at the
   masses' weight (`trap_step_weight`).
4. **Priced in every band:** `trap_price` adds `masses_step_weight` for the live band (before: direct
   only), so every pixel count the budget prices, and the dispatch ceiling's, is weighted.
5. **The df32 band stays df32 with masses** (`band_bla_if`): a frame with them takes no BLA, and
   floatexp without it costs more a step than df32 (§13 item 6).
6. **⛔A Julia set's early stop and basins assumed the plain step** (§11's `series_approximation` gate,
   which masses do not change): `cycle_stop_for` found the cycle of z^d + c, and the masses move it.
   In a deep Julia view (the stop runs in the perturbation loops only) where orbits pass through the
   plain cycle's disk and then escape, main's build (8473) drew 120,000 of 120,000 pixels as the inside
   where the stop switched off (`--set CYCLE_STOP=0`) drew 1 (c = −0.5+0.1i, a push of 0.08 at
   (0.2, 0.2), the view at (−0.455, −0.055) and 1e7x, 3,000 iterations; found by a NumPy scan of the
   map for pixels that enter the disk and escape, `cyc_scan.py`). Now `cycle_stop_for` gives none with
   masses, and `basin_for` the one-color basin of a family that is not z^d + c.
7. **Checked** (RTX 3080): the self-test's new "a live chunked walk with masses is its one pass, bit for
   bit", on the app's own params for view B (`build_params`, a reference the live view built with the
   masses), walked in windows and by the worker's own walk (`LiveTwin::walk`, step-bounded in
   floatexp, at a 1 ms pass target): 0 of 184,320 channels differ in the df32 band (mode 0, which the
   check asserts) and in floatexp at 1e30x (mode 2); the same frame without the masses differs in
   about 10,000 to 11,000. ⛔Its first run found the worker's walk refusing the frame
   (`MandelbrotParams::resumable` still said no to masses).
   Sabotaged (the masses' arms handed the plain chunk passes), both fail: the walk is the frame
   without the masses, 11,361 and 10,261 channels from its one pass.
8. **On PLUTO (2026-12-11, dev.75).** Live `--shot`s with view B's masses on the RTX 3070 and the
   RX 6800 XT: 1e10x (df32) and 1e30x (floatexp) at 100,000 iterations, 1e30x again with the
   exact-repeat check off (`CYCLE_CHECK=0`: every inside pixel runs every step), and a direct-mode
   Julia view at 200,000 iterations with the check off. No device lost, no lethal-band frame, every
   frame walked in chunks; the longest iterate pass the frame record timed: 67, 167, 164 and 73 ms on
   the 3070, 27, 152, 147 and 23 ms on the 6800. The two cards' shots agree (the Julia panes too, once
   seen at full size; both walks had reached 200,000). The 3070's 1e30x shots hit the 300 s cap
   before supersampling converged (the 6800 finished in about 70 s: its floatexp with masses is about
   3.5 times faster, §13 item 9). The 6800's first run of the build tripped the log check's
   `budget-blind` on a 1.3 s frame 3 (a new build's cold driver cache on that card, known since
   2026-11), and three of its five runs `timing-starved` (25 to 32 lines, all while the reference
   with the masses was building, 4.6 to 5 s, with no iterate to time): the start-up flap PLUTO's
   plain shots had in October (22 to 40 lines, both cards, no masses). The masses make it likely: a
   reference with them takes every step at full precision and no periodic stop.
9. **Open.** The direct price is still the c plane's (§13 item 6, where a Julia view cost 4.6 to 5.1
   plain steps): the Julia shots' longest passes (73 and 23 ms) say it is safe there. The masses'
   pipelines compile on the UI thread the first time a frame needs them (on the RTX 3080, cold, about
   6 s for the floatexp chunk pass; on the 6800 2.2 s, beside 7.7 s for the iterate pair): to warm
   on a worker when masses appear (step 7). A reference with masses takes seconds at 100,000
   iterations (4.6 s at 1e10x on PLUTO's CPU) and is built again when the view outgrows it.

**Merged into main 2026-12-11** (`0dfac5d5`, the user: "Yes"): the window draws masses at any depth.

## 15. Steps 6 and 7: the masses kept, and placed (2026-12-11, `feat/masses-plumbing`; the user: "Go")

Step 5 (the 2×2 BLA) waits: §5 makes it conditional, and the deep speed it would buy matters less than
placing masses at all. Steps 6 and 7 go together on one branch: a session that kept the masses without a
panel to remove them would leave a single `--mass` launch on for good.

1. **View files (format 9).** `mass1=` .. `mass4=` (`X,Y,PULL,SWIRL,SOFT`, the command line's form) and
   `masses_falloff=2` under 1/r² (`masses_text`), each number in its shortest exact form (`{:?}`).
   Written only by a view with masses, of a family that takes them, so every other file is unchanged
   byte for byte; read as `--mass` is (three to five numbers; more are a newer format's, ignored),
   repaired rather than refused (`Mass::held`, said as "masses" in the load's note), and a file without
   them has none: the reader never keeps the masses on screen. Bookmarks, Share, `.fdn`, the images'
   embedded views and the crash view's `.fdn` (`CrashView`) all carry them.
2. **Keys.** The ambient period readout's view key and the overview map's key take the masses
   (`values_key_now`), the method sheet's place hash their lines. The tour's shared deep reference and
   reference chain serve no frame with masses (its reference is built fresh at its center).
3. **Tours (format 7).** A keyframe's `masses = [[X, Y, PULL, SWIRL, SOFT], ..]` (`[]` for none) and
   `masses_falloff`, inherited forward from none, refused in an older format (an older build would play
   the plain set), refused when a value is not finite, the softness below `SOFT_MIN`, more than four, or
   on a family that takes none. They glide where the next keyframe has as many under the same falloff
   (`masses_between`) and step otherwise; a tour leaves you on its masses, as on its formula. Every path
   that sets a frame puts them on (`install_tour_masses`; the successor's reference is built with the
   successor's). "Tour from current view" writes them (format 7).
4. **Checked.** Unit: `masses_text` (9: bit-for-bit round trip of values with no short decimal, a
   negative zero and the smallest normal; the command line's short forms; repairs; unreadable lines;
   numbers past the fifth; key gaps; the session's text), tours (4: glide, step, `[]`, refusals), the
   crash view. Self-test `round-trip`: a drawing with two masses under 1/r², and every way (view text,
   `.fdn`, Share, bookmark, five image formats, and since item 7 the session) must bring back the
   masses' lines exactly; the scrambled session has other masses or none, so a way that kept the ones
   on screen fails. 12/12, again with the session. ⛔Its first runs tripped the
   log check's `possible hang`: a NEW EXE PATH is a cold driver cache here (400 s of compiles, single
   ones up to 46 s), and the drawing first had the kitchen-sink coloring, the largest pipelines with the
   masses on top; now Smooth with a plain inside, and the self-tests run from one path (`fd-wt.exe`):
   warm, 18 s of compiles, the group 265 s, the log check passes.
5. **The derivative's tools off, with their reason** (§3 rule 1, §11). `caps_now`: the family's
   capabilities with the distance estimate, the minibrot finder and the feature solvers off while
   masses move the orbits. The method list, its note, the method sheet's plan, Effects, gloss, the
   inside color for edges, Tools ▸ Find minibrot and Solver, the minibrot finder, Go to's features,
   Misiurewicz browsing, the autopilot's Misiurewicz target, click-zoom's snap and the wheel's snap
   zoom ask it; each says the masses are why where the family has the tool
   (`masses-no-derivative`, `masses-method-no-derivative`, `masses-effects-no-de`, `masses-no-solver`,
   drafts in all 15 languages). `--mass` with `--method distance` or a distance effect says it changes
   nothing. Looked at: a shot with Distance chosen under a mass shows the masses' note.
6. **`--mass` wins over a harness's location file** (`keep_cli_masses`): `--shot`, the soak and the
   zoom test load their location after the command line, and a file without masses has none (item 1),
   which would have dropped the masses PLUTO's live runs (§14) gave on the command line.
7. **The session.** `SessionState.masses` holds the view file's lines (`masses_text::lines`; empty for
   none), whatever family is shown; only a family that takes masses draws them (`masses_now`). At start
   they are read back as a view file's are (`read_text`: repaired, a line that does not read left out
   and logged), before `--mass`, which replaces them. Kept after a GPU-loss relaunch: it opens at Home,
   where masses are direct arithmetic.
8. **The panel** (§4 point 1). Controls ▸ Masses, above Effects, for a family that takes masses, open
   when there are some. Each mass: its number and a remove button, then x, y, pull, swirl and softness,
   each a slider that never clamps a value outside its reach (softness logarithmic; a double-click puts
   back the new mass's value, or its place for x and y) and the formula sliders' exact field, so a
   typed value is kept as typed (§3 rule 6). Add mass (grayed at four, its hover says why) puts the new
   one at the first of the set's top, bottom, left and right that no mass sits on (`new_mass`). The
   falloff (1/r or 1/r²) shows once there is a mass. A change, compared bit for bit, replaces the
   masses whole (`Masses::new` holds each value to what the arithmetic takes). 21 new strings, drafts
   in all 15 languages.
9. **The markers** (§4 point 2). A ring at each mass on the view, a plus for a pull or a minus for a
   push, an arc for a swirl, and its number; the one under the pointer or being dragged in the accent
   color. Both panes of the dual view show them: a mass sits in the plane the orbits move in, so its
   numbers are the same in the parameter plane and in a Julia set's. A press within 12 pt of a marker
   drags the mass, not the view (the pane's pan and turn step aside). In direct arithmetic the picture
   follows the drag; deeper, each position would need a new reference orbit, so the marker follows and
   the release puts the mass there. The markers hide past 2^43 (about 1e13x, §3 rule 6: deeper a drag
   cannot move a mass by a pixel, and positions are typed in the panel) and while a tour plays.
10. **Checked (items 7 to 9).** Unit: the session's text reads back (`masses_text`), a new mass takes
    the first free place (`ui::masses_panel`). `--uitest` steps `mass-marker-base`, `-drag` and
    `-drag-deep`: one mass, its marker pressed and dragged through egui's own input. At 1x (direct)
    and at 1e9x (perturbation, asked of `live_render_mode`, not assumed) the mass ends 0.00 px from the
    release and the view does not move; the check that the view stayed put is what catches a press that
    missed the marker, since a pan carries a mass under the release too. ⛔The drag step first in a
    walk failed that way: a walk's first step is set up before the window has its size (its mass
    placed by a view 1280x720 px, pressed at 976x735), hence the base step. Looked at: the Masses
    section with two masses, and the markers on both panes of the dual view (`--shot`); the drag's
    picture, the set pulled toward the mass where it was let go. Not checked: a drag on the dual view's
    panes (the uitest presses the single view), a turned view's drag, and the panel's sliders and fields
    through the pointer.

**Merged into main 2026-12-11** (`bf3f7fe2`, the user: "yes"): the masses kept, placed and dragged.

## 16. Step 5: the masses' BLA (2026-12-11, `feat/masses-bla`; the user: "Go")

§5 makes the step conditional on step 4's measurement. On the RTX 3080, the deep gate's minibrot at
9.3e78x and 200,000 iterations iterates in 36 ms with BLA and 1,297 ms without (36x), and view B with
its two masses at 1e30x and 100,000 iterations took 5.9 s with the longest dispatch 464 ms: it asks.

1. **The masses' linear part** (`Masses::linear_part`). The Jacobian of Σ F, a real 2×2 matrix:
   M(g)·(−D^(−k)·I + 2k·D^(−k−1)·d·dᵀ), with d = p − z, D = |d|² + s², k = 1 for 1/r and 3/2 for 1/r².
   And a bound on what it leaves out, |ΣF(z + δ) − ΣF(z) − J·δ| ≤ b·|δ|² while |δ| ≤ cap: the second
   derivative of d·D^(−k) in a unit direction is at most (6k + 4k(k+1))·D^(−k−½), and while
   |δ| ≤ √D/8 every point between has D at least (7/8)²·D, so b = Σ 10.5·|g|·D^(−3/2) (1/r) or
   Σ 20.5·|g|·D^(−2) (1/r²), cap the least √D/8. ⛔A first cap of √D/2 cost a factor of 8 to 16 in b,
   and the tree barely skipped at δc = 1e-9 (1,993 operations of 2,000). Unit test against 2048 bits:
   the bound holds from cap down to a millionth of it, both falloffs, z far from the masses, near
   and on each, and is within 1,000 times of what it bounds at worst; sabotaged (half the d·dᵀ
   term), it fails.
2. **The tree** (`build_bla_masses`, `bla_tree_masses_gpu`). A step's node is the fractal's own
   linear part (the complex d·Z^(d−1) as a matrix for a `z^d + c` family, the fold's matrix for
   Burning Ship) plus the masses' Jacobian, valid while what both leave out, at most
   (C(d,2)·|Z|^(d−2) + b)·|δ|², stays within eps of the least the linear part keeps, σ_min(A)·|δ|:
   r = eps·σ_min(A)/(C(d,2)·|Z|^(d−2) + b), within the masses' cap and the fold's own radius. Without
   masses that is the complex tree's 2·eps·|Z|/(d−1). Merged and packed as a fold's tree
   (`fold_levels`, shared with `build_bla_fold`). Unit tests: at an interior reference with view B's
   masses, the skips reproduce the exact perturbation (with ΔF) to 3e-11 while taking 253, 12 and 257
   operations of 2,000 (Mandelbrot and Burning Ship under 1/r², Multibrot 3 under 1/r, δc = 1e-12;
   at 1e-9 the masses' curvature binds Burning Ship's skips, 610); at view B's center at 1e-30 every
   skip of `bla_masses_walk` lands within 1e-4 of the exact steps, both falloffs, and the counts agree
   at the stable pixels as the folds' test asks. Sabotaged (no masses' Jacobian in the nodes), both
   fail (1.6e4 relative; a skip 46% off at its second step).
3. **The app** builds it wherever a tree is built: an export's reference (`finish_reference`), the
   live view's (`build_bla`: the cached reference is the masses' own, and so is its orbit id, the
   tree's cache key), and a glitch correction's re-reference. ⛔**The live band stays df32 with
   masses** (`band_bla_if`), though plain frames take floatexp with BLA there: tried, the window took
   view B at 1e10x (6,000 iterations, the RTX 3080, warm) 35.5 s in floatexp with the tree against
   21.3 s in df32, and an inside view only 19% less (27.0 s against 33.4): df32 is quick in the band,
   and a boundary view skips little. The tree works where floatexp runs anyway: past the band, and in
   exports' floatexp.
4. **The shader.** Both floatexp loops (the single pass and the chunked walk) walk the tree under
   `MASSES` and apply its nodes as matrices (`fe_mat`, the folds' apply), carrying no derivative.
   ⭐**Level 0's radius rules the search out first** (`masses_no_skip`): a node's radius is at most its
   first child's, so a |δz| past level 0's at the step leaves every level out with one read. Without it
   view B, where almost nothing skips, ran 4.5 s with the tree against 2.9 s without. The early-out
   changes no pixel (the deep EXRs bit for bit with and without it).
5. **⛔Fixed on the way: a glitch correction's references took no masses.** `compute_reference`
   built the plain orbit while the pass's pixels took the masses' term. The correction runs by default
   for every Julia export and for Burning Ship's; now it builds the masses' orbit
   (`reference_orbit_masses_t`). Found by reading, then shown: §14 item 6's deep Julia view (c =
   −0.5+0.1i, a push of 0.08 at (0.2, 0.2), (−0.455, −0.055) at 1e7x, 3,000 iterations, 400x300),
   exported with the correction on and off (a session file saying `glitch_correct = false`). Main's
   build (8480) drew a black stripe with the correction, 4,348 near-black pixels where an f64 truth of
   every pixel has none inside (7 without the correction); this build draws 7 either way. Uncorrected,
   the two builds' pictures are the same, and their iteration EXRs agree with the truth at all 34,963
   pixels stable under quarter-pixel nudges. (`corr5.sh`, `juliatruth.py`, `black_count.py`.)
6. **Checked** (RTX 3080). Without masses, the 21 shallow and 11 deep gate renders bit for bit as
   main's; `--gputest` the 3080's 52 declared lines exactly. With masses, the 60-digit truth: view A
   24 of 25 at 1e10x (df32, which takes no tree; the same pixel as step 4) and 25 of 25 at 1e30x and
   1e40x (step 4: 24 and 24), view B 25 of 25 at all three. Speed, 400x300 at 1e30x and 100,000
   iterations, GPU iterate time with the tree and without:

   | View                               | With the tree | Without  | Steps skipped |
   | ---------------------------------- | ------------- | -------- | ------------- |
   | View B (boundary, two masses)      | 3.1 s         | 2.9 s    | 1%            |
   | View A (boundary, one pull)        | 1.84 s        | 1.61 s   | 3.6%          |
   | Inside, (−0.9, −0.3) with view B's | 18.5 ms       | 2,766 ms | 99.98%        |

   ⛔**What the tree buys depends on the view.** Where a pixel's orbit follows the reference's (inside
   its component, near a minibrot of the masses' set) it skips nearly everything, 150 times faster;
   at a boundary at 1e30x a pixel's δz outgrows any radius within about a hundred steps and its inside
   settles on another cycle than the reference's (view B: two billion rebases at 100,000 iterations),
   so almost nothing skips and the search costs 5 to 14%. The plain set's references are picked for
   the first case (`pick_reference`); the masses' are the view's center (§13 item 2).
7. **In the window** (live `--shot`s with view B's masses, the RTX 3080, 6,000 iterations: a chain
   of 6,000 steps is short whatever the pricing; warm, main's build 8480 against this one):

   | View          | Main's, until settled | This build's | Longest iterate pass (main, this) |
   | ------------- | --------------------- | ------------ | --------------------------------- |
   | View B, 1e30x | 150.8 s               | 95.3 s       | 287 ms, 254 ms                    |
   | Inside, 1e30x | 202.3 s               | 7.9 s        | 402 ms, 3 ms                      |

   No lethal-band frame, no device lost, every log check passed. The long passes are the settle walk's
   by design: a frame that has the budget admits windows up to the device's ceiling (in the band's
   floatexp trial, item 3, one priced at 6.8e9 steps ran 8.05e9, under the 400 ms ceiling's 11.2e9),
   and main's build ran them as long.
8. **On PLUTO (2026-12-11, dev.76).** Views A and B at 1e30x and 1e40x (6,000 iterations): the RTX
   3070's iteration EXRs are the 3080's bit for bit in all four; the RX 6800 XT's differ only in the
   smooth count, by 6e-5 of an iteration at most, and agree with the 60-digit truth 25 of 25 in all
   four. At 1e30x and 100,000 iterations, view B took 3.74 s on the 3070 (longest dispatch 270 ms)
   and 1.87 s on the 6800 (206 ms); the inside view 57 ms and 6.5 ms. Live `--shot`s of view B and the
   inside view at 1e30x and 100,000 iterations: no lethal-band frame, no device lost, the longest
   iterate pass 170 and 16 ms on the 3070, 157 and 6 ms on the 6800; the log checks passed but for the
   6800's inside shot, `timing-starved` (32 lines), 63 of its 64 timing lines while the masses'
   reference was building (0.8 to 5.8 s, nothing iterating): §14 item 8's start-up flap.

## 17. Step 8: momentum (2026-12-11, `feat/masses-momentum`; the user: "Go")

The plan (§1, §3 rule 5): v ← μ·v + Σ F(z), z ← f(z, c) + v, from v₀ = 0, μ in 0..0.95. At μ = 0 it is the
masses' step exactly (v is that step's pull). The plan foresaw a fifth state target; none is needed:

1. **Where v rides.** A frame with masses carries no derivative (§13 item 3), so the derivative's state
   carries v between passes: `st_dz` its df32 value (direct mode: v; perturbation: δv), and in floatexp
   `st_dz` the mantissa and `st_exp.x` (the derivative's exponent) the exponent; the trap's running
   statistics keep `st_exp`'s y, z and w. The single pass keeps v in a local.
2. **The perturbation step.** δv ← μ·δv + ΔF(Z, δz), δz ← (f's δ-step) + δc + δv: v enters linearly, so
   δv's recurrence needs no reference value. The reference's V_n is read only at a rebase (δv ← V_m + δv
   as the pixel restarts at V₀ = 0) and by the exact-repeat check (a cycle repeats z AND v).
3. **The reference.** The bignum loop carries v beside z (`run_orbit_gen`: v ← μ·v + Σ F, at the build's
   precision); V's samples, df32 as Z's, go after the orbit in the reference buffer where the BLA tree
   would go: with momentum the state is four-dimensional and no 2×2 tree applies, so a frame with
   momentum takes no tree (§16). The tail carries v, so an extension continues the same map.
4. **The GPU's μ.** In df32 in mass 0's third row's free half (`mass_rows[2].zw`), and a uniform branch
   on μ ≠ 0, not a pipeline constant: the masses' pipelines are not doubled again (their cold compiles
   are the cost, §13), and at μ = 0 the arithmetic is the masses' step's bit for bit.
5. **The interface.** The Masses section's Momentum slider (0 to 0.95, under the falloff), `--mass-momentum
   M`, view files' `masses_momentum=` (written only when not 0), tours' `masses_momentum` (glides as the
   masses do), the session.
6. **Checks.** Unit: the reference's Z and V against an orbit iterated by hand; μ = 0 builds the masses'
   orbit bit for bit. GPU: the no-masses gates and the masses' renders without momentum bit for bit as
   before; with momentum, the 60-digit truth (`masses4_truth.py` taught the momentum); chunked against
   single-pass bit for bit; the live walk's self-test case with momentum.
7. **As checked (2026-12-11, RTX 3080).** 2852 unit tests. Without masses the 32 gate renders bit for bit
   as main's build 8484, and with masses but no momentum 9 renders (direct, df32 and floatexp, views A and
   B, a deep Julia) bit for bit in PNG and in every EXR channel; `--gputest` exactly the 3080's declared
   lines. With momentum 0.6, against the 60-digit truth at 1e3x (direct), 1e10x (df32), 1e30x and 1e40x
   (floatexp): view A (one mass, 1/r) 25 of 25 at all four; view B (two masses, 1/r²) 25, 25 and 24 of 25,
   and 24 of 25 at 1e3x where the miss is within its half-pixel stencil. The 1e30x miss (the truth escapes
   at 287, the render stays) is a pixel whose fate flips five times within 0.01 px of its center, inside
   at 0.002 px: finer than floatexp's 48-bit steps can follow through 287 chaotic steps (step 4's view A
   had one such pixel too). A control: the same renders against the truth WITHOUT momentum agree 13 and
   0 of 25. The self-test's live walks with momentum (df32 1e10x, floatexp 1e30x) are their one pass bit
   for bit over 5 windows each, about 4,000 of 23,040 pixels staying to the limit; sabotaged (a resumed
   pass dropping δv) both fail with 22,000 channels apart, the other 19 checks still passing. Live
   `--shot`s of both views at 1x, 1e10x and 1e30x: no lethal-band frame, no device lost, the log checks
   passed, the longest iterate pass 289 ms (view B at 1e30x, 6,000 iterations). On DX12 (FXC compiles
   the momentum's code): the same truth scores. Against Vulkan, 0.01 to 0.04% of view A's pixels and
   0.3 to 0.8% of view B's flip between escaped and inside; at 24 of them per view neither backend
   tracks the truth better (Vulkan right at 5 and 7, DX12 at 8 and 3, most of both within the half-pixel
   stencil): chaotic pixels, as step 4's two cards' were (§13 item 9). Speed: a frame with
   momentum takes no tree, so an inside view costs what step 4's did (the tree's 150 times does not apply).
8. **⛔A short decimal center is another place at depth.** The truth's centers must be found on the map
   WITH the momentum (`masses4_truth.py find`; `scan` shows where it is bounded: 0.6 under view B's masses
   tears most of the set away). And their real parts must be exact in binary (here −0.125 and −1.125): a
   view file and the self-test read a short decimal at its natural 64 bits (`parse_bf`), while `--center`
   reads at the depth's precision. With −1.133 the view file's 1e30x view sat 1e-20 from the CLI's, 1e10
   view widths away, all inside, and it looked exactly like a broken live path (its orbit was the 64-bit
   point's: `masses4_truth.py orbit` with `CPREC=64` reproduced it).
9. **On PLUTO (2026-12-11, dev.77).** Live `--shot`s of view files that carry the masses and the momentum
   (agent v44 knows no `--mass-momentum`; a view file needs no flag): views A and B at 1e30x, view B at
   1e10x and its overview (6,000 iterations), view B at 1e30x with 100,000. On both cards every shot
   exited 0, no lethal-band frame, no device lost; the longest iterate pass 206 ms (RTX 3070, the
   100,000-iteration shot) and 247 ms (RX 6800 XT, view A at 1e30x). The two cards' views agree (mean
   difference 0.01 to 1.33 of 255, at most 1.5% of pixels apart by more than 32: view B's chaotic
   pixels, as DX12 against Vulkan), and look as the 3080's. The 6800's log checks failed twice on the
   known flaps: `budget-blind` on frame 3 (1.39 s: the masses' chunk pipeline compiling on the UI
   thread, 1,470 ms), and `timing-starved` between 2.3 and 5.8 s while the masses' reference built
   (§14 item 8). Exports with momentum on PLUTO would need agent v45 (`--mass-momentum`): not run.

## 18. Step 9: the masses in orbit (2026-12-12, `feat/masses-motion`; the user: "go")

§9's plan, built. What was decided on the way:

1. **The integrator** (`masses::motion`): each mass accelerates by the field the other masses make at
   its place, `Masses::force`'s terms in its order (a unit test holds them equal bit for bit); a pinned
   mass has none and stays put. Kick-drift-kick leapfrog in f64 with sums, products, quotients and
   square roots only (no `hypot`: it is the C library's, and two machines' may differ). The step is a
   power of two (`t / dt` exact): the quickest turn any mass can make, τ = √(s/a) at the distance its
   pull peaks (τ² = 2s²/|g| under 1/r, 3√3 s³/(2|g|) under 1/r²), over 64, down to a power of two, at
   least 2⁻¹⁴ (the binary 2⁻⁸, the eight 2⁻⁹). Times run 0 to 1000 (at most 16 million steps, once).
2. **A track** (`Track`) steps a start to any time: whole steps from the nearest point below already
   reached (a checkpoint every 4096 steps, or the latest step), then one step of what is left. The
   same time gives the same bytes from the start, a checkpoint, the latest step or a fresh track (unit
   test, sabotaged by caching the partial step: fails).
3. **The presets**, round (−0.5, 0), softness 0.05: the binary pair (pulls 0.05, 1/r, period 17.91,
   closes to 4e-7), a planet on a circle round a pinned sun (0.08 and 0.03, 1/r, 20.02), the rosette
   (the planet at 0.75√g, no period), the Lagrange triangle (three 0.04, 1/r, 18.87; ⛔under 1/r² it
   breaks up within ten turns, under 1/r its error only grows linearly, 1e-5 after 20 turns), and the
   figure eight (three 0.012, 1/r², 22.73). ⛔The softening moves the eight off Simó's start (it closed
   within 0.06): least squares over this very step (scratchpad `motion/proto.py eight`, the Python
   twin's arithmetic in the Rust order) found the softened system's own periodic start, which closes
   within 6e-12 a period and 2e-10 after ten; the Rust track closes within 1e-9 (unit test).
   `Preset::of` knows a preset's start bit for bit, so its motion loops: play wraps the time into the
   period.
4. **Where the motion lives.** In `Masses` itself (`with_motion`, `motion()`, `moving()`), as the
   masses' START: so the view file, the session, the tours, the command line and the panel carry it
   with the masses. A renderer only ever sees `Masses::moved()` (the masses at the time, no motion of
   their own), through `masses_now`, which the app caches with its track (`mass_motion.rs`,
   `masses_moved`): playing on steps on from the last time, scrubbing back from a checkpoint. The key
   of masses with a motion includes it.
5. **The panel** (the Masses section): each mass's Velocity (two exact fields) and Pinned; the Motion
   rows: a preset, play or pause, step (a quarter second of play), reset, the time (a slider over the
   preset's period, else 0 to 100, a typed time to 1000), the speed (0.1 to 10 time a second), trails.
   The rows are the START; the markers show the masses at the time. ⛔A drag at a time past 0 first
   makes the masses' places and velocities then their new start (`motion::rebased`: going on from it is
   going on from before, bit for bit at a whole step) and pauses: it picks the mass up where it is on
   screen. A velocity's arrow reaches where the mass would be 2 time units on; its tip drags the
   velocity, and Shift-drag on a ring throws the mass. Trails: each mass's places over its last 30
   time units, stepped once through (`Track::path`).
6. **Playing.** At shallow depth the time moves with the wall clock at the speed (a stall counts at
   most 0.1 s), and the picture follows as it follows a drag. Past direct arithmetic every time is a
   new reference orbit, so the time moves on by one frame's worth (1/30 s of play) only once every pane
   has settled (a frame of the last time in flight and done, or 0.3 s with none started). A tour, a
   view loaded or a drag pauses it.
7. **The keys.** View files format 11: a mass line's sixth to eighth numbers (VX, VY, PIN 0 or 1) and
   `masses_time=` (both only for masses that move). Tours format 9: a mass's `[.., VX, VY, PIN]`,
   `masses_time` (gliding: two keyframes play the motion between their times, steadily with `ease =
   "linear"`) and `masses_preset`; the masses' start glides bit for bit where both keyframes have the
   same (`masses_between` of equal values is exact), so one track serves the whole glide. The command
   line: `--mass` takes eight numbers, `--mass-time T`, `--mass-preset NAME`.
8. **The distortion grid** (the user, 2026-12-12: "an optional grid overlay that shows the local
   distortion of space around the gravitational point"). Masses ▸ Distortion grid draws, on the view
   with the markers, lines at multiples of a power of two in the plane (about 48 points apart, so
   the grid moves with the picture), each point where the masses move it: mass k alone moves an
   orbit's point by its pull, q → p + (q − p)(1 − g/D^k), and the grid draws the factor as
   exp(−G·g/D^k), G the strength (1 to 10, default 3). Where G·g/D^k is small that is G times the
   pull an orbit's step takes (a unit test, far off: within 1%); near the mass it never carries a
   point past it. The exponent is capped softly (tanh): a pull shrinks a point's distance at most
   e^1.4, a push grows it at most e^0.35, a swirl turns it at most 0.8 radians, so one mass never
   folds the grid (a pull's map is monotonic in the distance whatever the cap; a push's is with its
   cap: 2x·sech²(x/0.35) stays under 0.31; unit tests along a ray at strength 10). The masses' moves
   are added, each held back near the others (changed 2026-12-13, §19 item 5). Prototyped first (scratchpad `motion/gridproto.py`): holding every move under half a cell
   flattened the wells; the exponential without caps flung the grid across the view round a push.
   Not kept between sessions, as the trails are not.
9. **As checked (2026-12-12, RTX 3080, at 8b7789f0).** 2888 unit tests; the full self-test 910/910
   (`mass-motion` 4 new) and 37/37 goldens; the full walk 287 steps, 0 failures, main's 5 warnings.
   `--gputest` not run: no shader changed. Merged `5e3976bd` (the user: "if everything is good,
   merge").

## 19. Step 10: the showcase and the gate (2026-12-13, `feat/masses-showcase`; the user: "continue")

1. **The tour** `tours/masses-showcase.toml` (format 9, 141 s): a pull, a push and a swirl turned up
   one at a time on the set (three masses that move nothing from the start, so each one's strength
   glides up from 0), momentum, 1/r²; the binary pair, the planet and the figure eight each playing
   exactly one period (`masses_time` from 0 to the period with `ease = "linear"`: one unit of time a
   second, back where it started); the eight's second period with the camera closing in. Rendered
   at 320×180 and 2 fps to check (283 frames, 3 s) and looked at: ⛔centered on the middle at 20x the
   close-in ended mostly the escape color (the eight's third mass sits at the middle at time 0);
   stills at 3 to 12x over three times put it at (−0.3, 0.05) and 5x, where the eight's bands fill
   the frame. ⛔A keyframe that set the time back to 0 under the same preset would glide it
   BACKWARDS through a whole period in a second: the third chapter goes on into the second period.
   Rendered at 3840×2160 on the user's word (2026-12-13, 4223 frames). ⛔Its caption "The same time
   gives the same picture on every machine" claimed too much: the masses' places are the same bytes
   (item 2), chaotic pixels can differ between cards; it now says "puts the masses in the same
   places", as do the hover text, the help and the tour reference.
2. **The same bytes on every machine, checked** (§9 items 2 and 9). `EIGHT_PIN_KEY`: the figure eight
   moved to 12.3 (past a checkpoint, between steps) has the key 0x64e60ee0092801cb on the RTX 3080 box;
   a core unit test and the self-test `mass-motion` hold the integrator to it, so the self-test on any
   machine says whether it computes those bytes.
3. **PLUTO** (dev.79, the RTX 3070 and the RX 6800 XT, Vulkan). `mass-motion` 4/4 on both, each with
   the key 0x64e60ee0092801cb: PLUTO's CPU computes the masses' places bit for bit as this box's. GPU
   frames at a time bit for bit as the masses standing there (64,000 of 64,000), the picture moving
   (96.8% and 96.7% of pixels), the eight coming back (0.006% and 0.000%). The walk's `mass-motion-*`
   and `mass-grid` steps 4/4 on both (play from 7.3 to 9.47 and 9.43 in two seconds; the drag's
   pick-up bit for bit), the screenshots alike and as the 3080's. A live `--shot` of a view file
   holding the moving eight (format 11): the 3070 sharp, its markers and trail over the masses. ⛔The
   6800's first shot was a coarse frame with its markers about 200 px below the picture: its first
   frame took 10.7 s (cold shader compiles on a new exe; the masses' chunk pipeline 2.2 s on the UI
   thread, the known `budget-blind` flap of §14 item 8), the window resized from 1280×800 to
   1920×1200 at 11.4 s, and the shot captured 1.7 s later, with the markers placed for the new size
   over a picture of the old one. Run again with a warm cache it resized at 0.9 s and the shot is
   sharp, its markers aligned, as the 3070's, its log checks passing. Open, not looked into: whether
   the window draws the markers for a new size over the old picture for a frame in ordinary use (the
   markers have drawn this way since step 7), and why the shot took its capture before the new size's
   picture had converged.
4. **Markers in a tour** (2026-12-13, `feat/tour-mass-markers`; the user, on the 4K video: "can you
   add a marker that identifies the locations of the masses"). A keyframe's `mass_markers = true`
   (tour format 9, which no release has read yet; stepped, as the orbit overlay is) shows the
   window's ring with its plus, minus or turning arc (`mass_markers.rs::marker_lines`, one shape for
   both) at each mass where it is at the frame's time, without the handles, in live playback and in
   rendered frames, under the captions. Twice the window's size on a frame 1080 lines tall. A marker
   is as opaque as its mass is strong (full from 0.01), so one whose pull glides up from 0 fades in,
   and it fades out before it touches the frame's edge: in the showcase's closing still a mass rests
   4 pixels from the left edge, and half a ring would have hung there for five seconds.
5. **The grid in a tour** (the user: "can you also add the mesh overlay for rendering"). A
   keyframe's `mass_grid`, 0 (none) to 10, gliding; below 1 the grid fades. The lines are the
   window's (`grid_lines`), in cells of at most 128 pixels at 1080 lines, and where the camera moves
   in the lines between fade in until the cell halves, so a film has no jump. ⛔With the markers on,
   the grid's pinches were seen NOT to be at the masses: plainly adding the masses' moves carries
   each mass's point off by the others' pulls (up to 18% of the picture's height in the figure
   eight), and between two pulls the grid folded into a ribbon (30% of the closing still). Each
   mass's move is now held back near every other by u²/(u² + (d/2)²), u the distance to the other
   and d the two masses' distance: every mass stays put exactly, nothing folds in the showcase, far
   off the moves still add up, and one mass alone is as it was. The window's grid is the same
   function. Prototype: scratchpad `motion/gridfix.py`. ⛔A frame's pixels are DISPLAY values
   (sRGB), though older comments in `scripting.rs` call them linear: converting them again drew the
   grid at a third of its white.
   Checked (RTX 3080): unit tests for both, each sabotaged; the walk's new `mass-tour-markers` step
   reads both from a playing tour's screenshot (sabotaged: markers 6 points off fail); the tour
   rendered with and without markers differs at the markers only; live and rendered grid lines
   measured alike. The dual view's two panes and a turned view: rendered frames looked at, and the
   walk's `mass-tour-dual` reads the markers in both panes of a dual view whose set is turned 30°
   (2026-12-13); `mass-marker-drag-turned` drags a mass on a turned view (0.00 px from the release).
   Not checked: an AMD card; a drag in the dual view.

## 20. The orbits themselves (2026-12-13, `feat/showcase-orbits`; the user: "can we add some views of the orbits themselves getting warped by the masses?", "to the showcase")

1. **The overlay was wrong with masses, in 0.4.0-beta.2 too.** The window's `draw_orbit` and the rendered
   tours' `stamp_orbit` each stepped the plain formula (the second `z² + c` whatever the fractal), so
   with a mass placed the path was not the picture's; §11 had listed the overlay as unaffected. Now both
   take the masses as the picture has them (`Masses::orbit_points` in `f64`; past 1e12x the bignum
   reference with masses), and the overlay's cache key holds `Masses::key`.
2. **What a tour can ask for** (format 10: beta.2 reads 9 and refuses it): `orbit_steps` (glides, a part of
   a step drawn as that part of the last piece, so nothing jumps), `orbit_unbent`, `orbit_count` with
   `orbit_to` (glides), `orbit_style`. `orbit_marks.rs` makes one set of strokes and dots, in the
   viewport's pixels, which the window paints and a rendered frame stamps; both at `tour_scale`. A tour
   with none of the five keys plays with the window's overlay as before, the racing dot included; rendered,
   it has the same path in place of a line one pixel wide at any size. The orbits lie under the grid,
   the markers and the captions.
3. **What to look at.** Sketched first in NumPy (scratchpad `orb/`). A fan of nearby points and the flow
   near the cusp were clutter. Two views read at once:
   - *One orbit* of the main cardioid near its edge, c = 0.28191 + 0.44837i, whose step turns by nearly
     the golden angle, so its path is a star. A pull of 0.02 and a swirl of −0.02 at 0.25 + 0.25i bend it
     smoothly (median move of a step between frames at 30 a second 0.0015, no jump over 0.05), and a push
     of 0.02 throws it out: c is then outside the set, which is why the set changes shape. ⛔Sliding the
     mass about at a constant pull takes the orbit through chaos: 13 to 98 of 180 frames jump. Turn a
     mass up in place.
   - *A Siegel disk*, c = −0.39054 − 0.58679i (the golden mean): fourteen orbits, each on a closed curve of
     its own, the same after 20,000 steps. ⭐A pull of 0.002 makes the middle attract: every curve opens
     into a spiral (13 of 14 reach it, one leaves), and a push of 0.002 sends all fourteen to one shared
     curve between 0.219 and 0.363 from the middle. The set itself barely shows a mass that weak, so a
     tour's markers show in full from 0.002 (item 6; 0.01 in beta.2) and fade in below it by the 0.4th
     power of the strength, not in step with it.
4. **The tour**: chapter 2 of `tours/masses-showcase.toml`, 47 to 98 s, the later chapters 51.1 s later;
   192 s in all. ⛔Where two scenes have different cameras the first one's hold must run to the second's
   keyframe exactly: a gap of 0.1 s glided the camera across in three frames before the dissolve.
5. **Checked** (RTX 3080): core units hold `orbit_points` to the bignum reference, both falloffs, with and
   without momentum, three families; units for the marks, the stamped line's and dot's areas, a line
   from millions of pixels off; the walk's `mass-tour-orbits` and `mass-orbit-cursor` read the screenshot
   at the places the core gives: lit along the orbits with the mass, dark along them without it. With the
   masses taken out of the overlay both steps fail (2026-12-14), and the full walk is 288 pass, the 5
   standing warnings, 0 failures of 293.
6. **The strength, on the marker** (2026-12-14, the user, on the preview: "can we have a visual indicator of
   the strength of the push and pull"). Four arrows round each mass along its force, −(pull + i·swirl)·d at d
   from it: in for a pull, out for a push, round for a swirl, slanted for both
   (`mass_markers.rs::force_arrows`, the window's and a tour's, live and rendered). Their length goes by the
   square root of |pull + i·swirl|, 60 points (a tour's twice that at 1080 lines) at the slider's end, 0.2,
   and no longer past it: the showcase's strengths run from 0.002 to 0.08, and in step with the strength
   the slightest pull's arrows would be 1 pixel where the sun's are 48. So it is a reading of weaker and
   stronger, not a scale to measure on; the panel has the number. A dark edge keeps them readable on a
   bright picture. Tried in NumPy on the preview's frames first (scratchpad `arrows/proto.py`).
   ⛔**The arc was backwards, in 0.4.0-beta.2 too**: a positive swirl moves the orbits clockwise (a point to
   the right of the mass goes down), and so does the grid, but the marker's arc turned counterclockwise.
   Its unit test held only that the two signs mirror each other. The arc and the arrows are now held to
   `Masses::force` itself.
   **Checked** (2026-12-14): the walk reads the arrows from the screenshot in `mass-tour-markers` and
   `mass-tour-dual`, and fails on a build without them. On the RTX 3080 the full walk again 288 pass, the 5
   standing warnings, 0 failures; on PLUTO's RTX 3070 and RX 6800 XT (dev.81) the masses' 12 steps pass. The
   showcase rendered at 720p and looked at. Not checked: the orbit overlay with masses past 1e12x in the
   window (the core tests hold the bignum reference it draws from; the drawing itself was not run).

## 21. The three-body film: the dual view rendered as the window shows it, and trails (2026-12-15, `feat/three-body-film`; the user, 2026-12-14)

The user, with a screenshot of the window (dual view, three masses at the figure eight's start under 1/r,
their trails, the inside shaded blue by a drum trap): "consider rendering a 1000s second video with the
dual mandelbrot and julia view as shown in this screen shot", then "fix the issues. also, have the option
to make the trails have a palette and that can fade. For the trails, have an option to make them like
comets where they are wider near the mass and thin down towards the tail." A test render from a copy of
the session showed three differences from the window.

1. **The inside was flat in a dual frame.** A tour's single frame fits the orbit trap's palettes, the
   inside's with them, to its own values (`fit_trap_to_frame`, as the live view fits them to the
   screen's), and the statistics layer likewise (`fit_layer_to_frame`); the dual branch drew both panes
   without either, so an inside colored by the trap with its fit (`interior_fit`) came out at the fixed
   rate, one flat color where the window spreads the palette. Each pane is now fitted to its own values,
   as the window fits each pane's (`perf.*[1]` for the Julia pane: `req.julia` says which). The command
   line's dual still (`--render` of a dual session, side by side or two files) had the same gap and is
   fitted the same way.
2. **A tour could not frame the Julia pane.** The renderer put it at 0, 3.2 units tall, unturned, whatever
   the window showed. Format 12 adds `julia_view_re`, `julia_view_im`, `julia_view_zoom` (1: four units
   tall, the window pane's start) and `julia_view_rotate`, inherited forward and gliding as the camera
   does (`JuliaView::toward`: the zoom in log space, the turn unwrapped, an unmoved center exact). Live
   playback frames the window's pane with them. A tour that states none renders and plays as before.
3. **Trails in rendered frames, and how they look.** The window drew each mass's last 30 units of time as
   a white line, 1 point, 150 of 255 over the picture, and a tour drew none. `TrailLook` (`mass_motion.rs`)
   is now how both draw them: the colors (white as before, the picture's own palette, or a palette of the
   list, which runs along the trail from its start at the tail to its brightest color at the mass and
   covers the picture in full: the palettes are made to cycle, most starting and ending dark, so run
   whole they put a dark color at the mass, as the first test frame showed with Ember), a fade toward the tail (the cover times 1 − fade·(1 − u), u from 0 at the tail to 1 at
   the mass), a width (0.5 to 16 points), and a comet: the width times u^0.5, full at the mass and nothing
   at the tail, fuller near the head than a straight taper. The window draws a trail as one mesh with its
   width and color at every point and a round end at the mass, feathered as egui feathers its lines
   (`ui/masses_panel.rs::trail_mesh`); a tour's frame stamps it (`mass_markers.rs::stamp_mass_trails`),
   the pixel nearest each piece covered by its distance, the one that covers more counting where trails
   overlap, under the markers and over the grid, at the markers' scale. Thinner than a pixel (a feather
   in the window), a trail is that wide and fainter, so a comet's tail thins away rather than breaking
   up. Masses > Trails has the four controls; a tour has `mass_trails`, `mass_trail_colors`,
   `mass_trail_fade` and `mass_trail_width` (both glide) and `mass_trail_comet` (format 12). The look is
   not saved with the session, as the grid is not.
