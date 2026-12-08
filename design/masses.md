# Masses: points that pull or push the orbits (plan, 0.4.0-beta.2)

The user (2026-12-08): "Consider this: the ability to place attractors and repulsors that perturb the orbits
like gravity. How might that work and look?"; after a CPU prototype
(`local/research_notes/Fractal coloring methods/prototype/gravity/`: `grav.py`, `sheet1.png`, `grav_anim.py`,
`circling.gif`): "Plan masses for beta 2". The release target beside the standing-wave traps
(`design/coloring-plan.md` §12).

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
| Momentum μ | (if kept, §8 question 2) v ← μ v + Σ F_k(z), z ← f(z, c) + v: an orbit keeps part of its last pull                          | spreads the change further, with some speckle                                            |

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
   z)*conj(p1 - z) + 0.0025)`, p1 the position, p2 the strength); the built-in masses apply to built-in
   formulas (§8 question 1).

## 3. What else it touches (rules)

1. **The derivative.** Every coloring and tool that reads the complex derivative (the distance estimate,
   lighting, the minibrot and Misiurewicz solvers, anything else found in step 2) is unavailable with masses,
   as with a fold family, and the panel says why (⛔egui shows no hover text on a disabled widget: the reason
   beside it). Orbit statistics (traps, stripes, orbit shape) read the moved orbit and work unchanged.
2. **The repeat check** (a cycle found when z repeats bit for bit) stays valid: the step is still a fixed
   map of z. With momentum the state is (z, v): both must repeat.
3. **Keys and caches.** The masses are part of the formula: the iteration key, the reference's, the export
   cache's, the thumbnails' and the view file's. Any change recalculates.
4. **Pricing.** Each mass adds work to every step: its cost measured on the RTX 3080 in direct steps and
   priced into the live budget as the traps are (`trap_step_weight_of`). ⛔Priced from a MEASUREMENT, not a
   guess: on 2026-12-08 a trap shape priced at 8 steps where it costs under 1 cut cheap frames into many
   small passes, and PLUTO's RTX 3070 captured them unfinished.
5. **Momentum's state.** v is a second per-pixel value that a chunked walk must carry between passes, and the
   four state targets are full (z, δz and the trap's aux). Momentum frames draw in tiles only, priced to stay
   short, unless a fifth target is added (measured first).
6. **Precision of a position.** p is f64. Past about 1e13x a drag cannot move a mass by a pixel; there the
   markers hide and positions are typed.
7. **Julia sets** take the masses too (the same step, c fixed); the dual view shows both.
8. **Determinism.** The pull divides: GPUs and the CPU twin round differently, so the self-test compares
   with tolerances (as the custom formulas' gates), and the cross-GPU goldens get a masses view.

## 4. The interface

1. A **Masses** section in the Controls panel: Add mass; each mass's row: position x and y, pull, swirl,
   softness, a remove button; below, falloff (1/r or 1/r²) and momentum (if kept).
2. **Markers on the view**: each mass drawn where it sits (a plus for a pull, a minus for a push, a spiral
   for a swirl), dragged to move it. At shallow depth the picture follows the drag live (direct arithmetic,
   no reference); deep, the marker moves and the picture recalculates on release.
3. **Tours**: position, pull and swirl are keyframe fields, so a tour can move a mass (as `circling.gif`).
4. **Command line**: `--mass X,Y,PULL[,SWIRL[,SOFT]]` (repeatable), `--mass-falloff 1|2`, `--mass-momentum M`.
5. **View files and the session**: the masses as keys; the tour format's next number.

## 5. The order

| Step | What                                                                                                                                                                                             |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1    | Evidence first: the custom formula above, run in the app at the overview, 1e10x and 1e30x (does its deep path take the term, and at what speed); the defaults and slider ranges in the prototype |
| 2    | Core: `Masses` (up to four), the f64 CPU twin, the bignum reference step, ΔF in its safe form; the list of what reads the derivative                                                             |
| 3    | GPU direct and df32 under `MASSES`; every frame without masses bit for bit (the gate); each mass's cost measured and priced                                                                      |
| 4    | Deep: the perturbation step in df32 and floatexp, no SA, no BLA; its deep speed measured                                                                                                         |
| 5    | The 2×2 BLA, if step 4 asks for it                                                                                                                                                               |
| 6    | App plumbing: session, view keys, tour fields and keyframes, the command line, caches' keys, the derivative's tools off with their reasons                                                       |
| 7    | The interface: the panel section, the markers and their drag                                                                                                                                     |
| 8    | Momentum, if kept                                                                                                                                                                                |
| 9    | A showcase tour (a mass circling the set); translations, CHANGELOG, Help; the gate (self-test, both cards' walks, PLUTO)                                                                         |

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

## 8. To ask the user when the work starts

1. Which fractals in beta.2: the Mandelbrot set, the Multibrot sets and their Julia sets (proposed), or the
   fold families too?
2. Momentum in beta.2 (its frames would draw in tiles only, rule 3.5), or later?
3. Up to four masses (proposed), or another number?
