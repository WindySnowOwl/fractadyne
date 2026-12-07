# Simulations — chaotic and stochastic systems as picture sources

Status: **proposal** (2026-12-06), not started. The user: "explore adding 'chaotic' stochastic type
simulations, such as multi-body gravity, electric arcing, crystal formation, and other types …
proposals, estimates of work involved, and how they might be implemented." Integration facts in §2
come from reading `design/automata.md`, `ARCHITECTURE.md`, `life.wgsl`, `life_display.wgsl`,
`gpu/src/life.rs` and `app/src/fractal.rs` at the working tree of 2026-12-06. Nothing here has
been prototyped yet. Every throughput figure is an estimate that needs measuring on the RTX 3080
and the RX 6800 XT, and each is marked as an estimate where it appears.

Reviewed 2026-12-07: the review's findings are folded into §2, §3.2, §4.2, §5 (the "First needs"
column and a new list of costs the estimates leave out), §7, §8 question 7, §9 and §12.

## 1. Goal and framing

Add a family of **time-evolving, stochastic or chaotic systems** whose pictures are fractal or
close to it: aggregates, discharges, crystals, attractor densities, gravitational swarms,
excitable media. These pictures are still colored, explored, saved, toured and exported the way
the app's existing pictures are.

The app's existing classes give two ways a picture can relate to zoom, and these simulations add
a third. It is worth stating up front because it decides what "zoom" means for each proposal:

| Relationship                                                                               | Example today                          | Simulations that fit it                                                            |
| ------------------------------------------------------------------------------------------ | -------------------------------------- | ---------------------------------------------------------------------------------- |
| **Zoom in forever** (the picture is defined at every scale)                                | escape-time, digit automata, L-systems | strange attractors and IFS (an invariant measure: §4.1), Buddhabrot (shallow only) |
| **Zoom out over time** (the picture grows; detail is bounded by the cell or particle size) | Life on the unbounded plane            | DLA, DBM arcs, sandpiles, snowflakes, Physarum, Eden/percolation                   |
| **Fixed frame, evolving** (resolution-bound; the picture is the dynamics)                  | none                                   | N-body, reaction–diffusion, Ising/Potts, fluids                                    |

Most of the proposals are in the second and third rows. Their natural "deep" artifact is a
**tour that zooms out while the system grows** (a DLA cluster from 10 to 10⁷ particles, a sandpile
from 2¹⁰ to 2²⁴ grains), which Life's generation track (automata.md §5) already describes.

### Non-goals

- A physics package. Each model is chosen for its pictures and implemented from its published
  definition. Fidelity goes as far as the published model, and no further.
- 3-D simulation in the first phases (§8, question 3). Every engine below is 2-D. A 3-D DLA or
  N-body projected to the screen is a later extension of the same engines.
- Porting GPL code (flam3, Golly-style tools); see §11.

## 2. What exists today (the seams)

- **The class layer is built.** `FractalClass` sits on every `FractalSpec` row: `EscapeTime`,
  `Life` (id 1100) and `LSystem` (id 1200). New kinds get ids outside the shader's range, so no
  escape-time path can be handed one, and `caps()` answers "none" for them. A new engine is a new
  class with its own id block (proposed: 1300–1399).
- **Compute pipelines exist.** `LifeGpu` (`gpu/src/life.rs`) is the app's first compute pipeline:
  ping-pong storage buffers, one bounded dispatch per generation, batches of 16, a stats pass read
  back once per batch, and a capability check (`life_available`: workgroups per dimension, 64
  invocations per workgroup, seven storage buffers). The check tests compute limits, not the
  backend; on a device that falls short, a Life frame says so and draws nothing new (§9 asks what
  a simulation does there). Every engine below follows this pattern.
- **The iteration texture is the contract.** A display pass writes main = (value, normal.x,
  normal.y, DE) and aux = `AUX_NONE`, with interior marked by value < 0. It also commits
  `CTR_ESC_MIN/MAX/COUNT` on the iterate shader's slots (`life_display.wgsl`). Once those are
  written, `fs_color` (palettes, the gradient editor, cycling, vignette, AA) colors the picture
  unchanged. Two lanes Life leaves idle are directly useful here:
  - **normal (main.g, main.b)** turns on relief lighting. A scalar field (reaction–diffusion
    concentration, sandpile height, trail density) gets an embossed, metallic look for the cost of
    a finite-difference gradient in the display pass.
  - **DE (main.a)** turns on distance glow. A distance field to an aggregate or an arc channel
    (§3.4) yields the glow halo that makes a Lichtenberg figure read as electrical.
- **Time exists for Life**: the frame asks for a *target* step, not a count, because egui may lay
  out twice and paint once. `IterKey` carries the step, and a Life frame skips `build_params` (no
  settle grid, accumulation or reprojection). Every simulation reuses this unchanged.
- **Frame-cost control**: every dispatch is priced against a measured budget (TDR safety), with
  rows in `ceilings.toml`. An O(N²) N-body step or a multigrid V-cycle is priced like any other
  dispatch.
- **The validation culture is exactness.** Every Life engine has a CPU twin and matches it bit for
  bit, with mutations that must go red. This is the main design tension (§6). Several of these
  systems are integer and can meet that standard. The chaotic floating-point systems cannot, by
  construction, past a short horizon.
- **WGSL constraints that shape the design**: storage atomics are `i32`/`u32` only (no float
  atomics in core WGSL), there are no 64-bit integers, and workgroup storage is guaranteed only to
  16 KiB. §3.1 and §3.2 turn the first constraint into an advantage.

## 3. Shared foundations (built once, used by many proposals)

The proposals cluster onto four engines. Building the engines first keeps each simulation small.

### 3.1 F1 — Simulation class, time and reproducibility (≈ 0.3 L)

- `FractalClass::Simulation(Engine)`, with `Engine ∈ {Accumulate, Field, Growth, Particles}`, and
  one `FractalKind` per simulation in the 1300 block. Gating works as it does for Life: Julia,
  iterations, nucleus finder and autopilot are hidden.
- **The time panel is generalized from `life_view.rs`**: play, pause, step 1, step N, speed, reset,
  seed, plus step and population/energy readouts in fixed-width status fields.
- **Counter-based RNG, identical in Rust and WGSL.** Every random draw is `hash(seed, step,
  entity_id, stream)`, with no RNG state carried between steps. Draws then do not depend on thread
  scheduling, dispatch batching or which engine (CPU or GPU) ran the step. The proposal is
  **`pcg4d`** (Jarzynski & Olano 2020), which uses only 32-bit multiply/xor/shift, so it ports to
  WGSL with no 64-bit emulation. Philox4x32 is the stronger generator but needs a 32×32→64
  multiply-high, which WGSL lacks. A shared test vector (the same 10⁴ outputs from both sides) is
  the first gate.
- **Snapshots.** A view or session stores the model, its parameters, seed and step. For integer
  engines, replay from step 0 reproduces the state exactly. For chaotic float engines it may not
  on another GPU or driver (§6), so a **state sidecar** (`<view>.simstate`, zstd-compressed
  buffers) is written beside the view, as Life writes large patterns beside its view. On load,
  the sidecar wins when present.

### 3.2 F2 — Accumulation engine (density histograms) (≈ 0.4 L)

Many independent walkers each iterate a map and **splat** every visited point into a histogram.
Afterwards, a display pass converts density to a picture.

- Histogram: `array<atomic<u32>>` at view resolution × supersampling (optionally 4 channels).
  Splats are `atomicAdd` of integer counts. **Integer adds are associative, so the histogram is
  bit-identical whatever order threads land in.** The WGSL restriction therefore forces the
  property the validation culture wants.
- ⚠ **The batch size stays a runtime value.** Integer adds make the sum order-independent, but
  the visited points come from float iteration of the map. If the batch size were a compile-time
  constant, each batching would be a separately compiled entry point, and this repo has measured
  separately compiled entry points giving different floating-point results. S1's "bit-identical
  across dispatch batchings" gate holds only when every batching runs the same compiled code,
  with the batch size in a uniform.
- ⚠ **Overflow**: a u32 bin wraps at ≈ 4.3×10⁹ counts, which bright bins of a 10¹⁰-sample flame
  (§8, question 2) can reach. Each batch is sized so that no bin can exceed 2³¹ in one batch,
  and the GPU bins are then flushed into u64 accumulators on the host (or a two-word carry on the
  GPU). Both keep the sum order-independent.
- Display: value = log(1 + density)/log(1 + max) → main.r, with the escape-range counters
  committed as Life does. An optional density-estimation blur (Draves' variable-width kernel)
  smooths sparse regions.
- Re-render on view change: a pan or zoom clears the histogram and re-accumulates, and a
  progressive accumulation refines while the view is still. This is the opposite of a time
  simulation: the "steps" are samples, and the picture converges. The existing settle logic fits
  this better than Life's always-running clock.
- **Byproduct**: this is the GPU histogram infrastructure that `ARCHITECTURE.md` §6 lists as the
  blocker for histogram-equalized coloring of escape-time pictures.
- **The render farm fits it perfectly**: machines accumulate disjoint sample ranges (different
  `stream` values), and the controller sums u32 histograms exactly.

### 3.3 F3 — Field engine (grids of f32/u32 cells with a stencil) (≈ 0.4 L)

- Ping-pong storage buffers of 1–4 channels per cell, with dense W×H (power of two, torus or
  clamped edges). A generic 5- or 9-point stencil kernel scaffold is filled in per model. Batched
  steps per dispatch, priced as cells × steps.
- Display: channel k → main.r, the central-difference gradient → normal (relief lighting), and
  optionally a second channel → DE for glow.
- Brush input from `life_view.rs`'s editing path: paint, perturb or seed cells with the mouse.
- Unlike Life, the field is dense, not tile-sparse. These models fill their domain, and sparsity
  would buy little. Sandpile (§4.6) is the one exception to consider.

### 3.4 F4 — Distance lane via jump flooding (≈ 0.15 L)

The **Jump Flooding Algorithm** (Rong & Tan 2006) computes an approximate distance transform of a
binary mask in ⌈log₂ N⌉ passes. Its outputs:

- DE for distance glow and relief around aggregates, arcs and crystals (§2).
- **Walker acceleration for DLA (§4.3)**: a walker at distance d from the cluster may jump to a
  uniformly random point on a circle of radius slightly under d. This is the standard DLA
  speed-up, and it reuses the same field. It is **exact only off-lattice** (Brownian motion's
  exit distribution from a disc is uniform on its circle); on a lattice it is an approximation.
  Jump flooding's distances are approximate too, so the jump radius keeps a margin (e.g.
  d − 2 cells). For the exact gate, jumps use integer lattice offsets from precomputed tables
  indexed by the F1 hash, never float sin/cos (§4.3).

## 4. Proposals

Effort is measured in **L**: the size of Life phases 0–2 as built, about 245 KB of source
including core, GPU, app, harness and unit tests (bytes measured from the tree; lines not
counted). Estimates are
inferential, by analogy to that unit. They assume the same standard of tests and harness checks
Life met, and they are each **in addition to** the foundation they name. Calendar time is not
estimated: the design docs suggest Life and L-systems each landed within roughly a day of
sessions, but how many hours that was cannot be verified from the tree.

### 4.1 Strange attractors and chaos-game IFS — on F2 (≈ 0.3 L)

**Pictures**: Clifford, de Jong, Svensson and Bedhead attractors (smoke-like filaments), Lorenz,
Rössler and Thomas projected to 2-D, the Barnsley fern and Sierpinski via the chaos game, and
Pickover-style maps. Changing one parameter morphs the filaments continuously, so a parameter
track in a tour animates well.

**Implementation**: one thread per walker (≈ 10⁶ walkers), each burning in ~20 steps and then
iterating k steps per dispatch and splatting each point. Maps are written in the custom-formula
style (ids, a small library, user entries). The IFS map choice uses the F1 hash. The continuous
flows (Lorenz, Rössler, Thomas) are ODEs, not maps, and need an integrator (fixed-step RK4) in
the walker kernel: a small addition the estimate includes.

**Zoom**: the density is an invariant measure, so a zoomed view is correct if samples outside it
are discarded. The cost per useful sample grows as 1/μ(view), the measure of the view, and f32
trajectories limit useful depth to roughly 10⁵–10⁶× (estimate) before rounding dominates.

An affine IFS supports a **deep zoom by address**, which is the analog of automata.md §4.4's digit
automata. Stated correctly: the attractor equals the union, over all addresses σ of length L, of
its images w_σ(A); the part of A inside the view is covered by those w_σ(A) that meet the view.
The view's density is therefore the sum, over the covering addresses, of the attractor's density
pushed through w_σ and weighted by the address's probability p_σ. Rendering samples the whole
attractor once and maps it through each covering w_σ. The cost is proportional to the number of
covering addresses. That number stays bounded as L grows only when the pieces do not overlap
(the strong separation condition, e.g. Sierpinski-type sets) and the view does not straddle an
unbounded number of piece boundaries. With overlapping maps it can grow with depth. This is
therefore a hypothesis to be measured per IFS, not a constant-cost guarantee.

**Gates**: CPU twin, same hash, same splats; agreement is per bin within a tolerance rather than
bit-exact (NVIDIA's FMA folding, already found by `gputest`, alters f32 trajectories). Lorenz's
largest Lyapunov exponent ≈ 0.906 at σ=10, ρ=28, β=8/3, estimated from a tangent-vector run. The
chaos-game Sierpinski triangle checked against the digit automaton's triangle by **containment**
(every pixel the chaos game reaches is in the automaton set) and **coverage** (at least a stated
fraction of the automaton's pixels reached after N samples). Exact equality is not a valid gate
at a finite sample count.

### 4.2 Crystal formation I — Reiter and Gravner–Griffeath snowflakes — on F3 (≈ 0.3 L)

**Pictures**: six-fold dendrites, stellar plates, sectored plates, varying with two parameters
(β, background vapor; γ, vapor addition). The model also has a diffusion weight α, which Reiter
holds fixed in the parameter studies.

**Model**: Reiter's hexagonal automaton holds real-valued water content per cell; a cell is
frozen at ≥ 1. Receptive cells (frozen or bordering frozen) gain γ, and non-receptive water
diffuses by averaging over the six neighbors. Gravner–Griffeath's 2-D mesoscopic model is
diffusion-limited aggregation with anisotropic attachment kinetics and an idealized quasi-liquid
layer. It gives far more realistic faceting at the cost of several more parameters (to be
counted from the paper when the phase starts).

**Implementation**: hex grid stored in axial coordinates on a square buffer (the six neighbors are
a fixed subset of the 3×3 stencil). The display pass renders hexes or smooth cells. Value is the
freeze time (growth rings via the palette), and the DE lane from F4 gives an icy rim glow.

**Gates**: D6 symmetry of the frozen set (the anti-vacuity check). A fixed summation order is not
enough: the order itself is not symmetric under rotation, so rounding can still break the
symmetry by a cell. The neighbor sum is therefore formed symmetrically (the three opposite pairs
summed first, then the pair sums), or the field is held in fixed point, which makes the sum
exact. CPU twin within a
tolerance per step for 10³ steps; Reiter's published parameter table reproduced qualitatively
(β = 0.35/γ = 0 and β = 0.4/γ = 0.001 are among the parameter sets on his auxiliary materials
page of May 2004; which of the paper's figures each belongs to is not yet checked).

### 4.3 Crystal formation II — diffusion-limited aggregation — on F4 + growth engine (≈ 0.5 L)

**Pictures**: Brownian trees (coral, frost on glass, electrodeposits, mineral dendrites). Colored
by **attachment index**, the palette turns the growth history into rings.

**Model**: walkers launched from a circle just outside the cluster's radius walk until adjacent to
it and stick with probability s, and are killed far away. Variants: line seed (frost), several
seeds (competing crystals), drift (electrodeposition), and sticking probability < 1 (denser,
"fuzzier" growth).

**GPU parallelism, deterministically**: thousands of walkers step at once. Two walkers can reach
the same perimeter site in one step. Resolution is **claim then commit**: each walker that wants
to stick `atomicMin`s its id into the site's claim cell, and only the minimum id sticks. The
outcome is then independent of thread order, so **GPU = CPU bit for bit** on a lattice, matching
the Life standard. This holds only if every walker step is integer: lattice moves from the hash,
and distance jumps from integer offset tables (§3.4). A float jump would make CPU and GPU walkers
land on different sites.

⚠ Many simultaneous walkers are not the same model as one-at-a-time DLA. A dense walker gas grows
more compact clusters. Published simulations report Df ≈ 1.71 for dilute regimes, so the walker
count must stay low relative to the perimeter. Distance-field jumps (F4) recover the throughput
that a small walker count loses.

**Gates**: GPU = CPU exactly (lattice). The mass–radius fractal dimension over 10⁵–10⁶ particles
lands near 1.71 (lattice DLA differs slightly, and large lattice clusters drift toward the
lattice axes; the gate is a band, e.g. 1.65–1.75). Lower sticking probability makes clusters
denser at small scales, but the asymptotic dimension is generally reported unchanged. That gate is
therefore stated at a fixed cluster size, as a crossover: at N = 10⁴, s = 0.1 measures a higher D
than s = 1, and the difference shrinks as N grows.

### 4.4 Electric arcs — the dielectric breakdown model (Lichtenberg figures, lightning) — on F3 + F4 + growth (≈ 0.6 L)

**Pictures**: branching discharge trees. η controls the character: η ≈ 1 resembles DLA, η ≈ 2–4
gives thin, lightning-like channels, and η → 0 gives a compact Eden blob. With F4 glow, a bright
core and blue-white halo via the palette, these read as electricity. Two secondary pictures come
almost free: the potential φ itself (equipotential bands via stripe coloring) and a
**return-stroke animation** (pick a tip, walk the tree back to the root, and brighten that path
for a few frames).

**Model** (Niemeyer–Pietronero–Wiesmann 1984): solve Laplace's equation ∇²φ = 0 with φ = 0 on the
discharge and φ = 1 on the outer electrode; a perimeter site is added with probability
∝ |∇φ|^η. Repeat.

**Implementation**: the Laplace solve dominates the cost. The proposal:
1. Warm-started **multigrid** (V-cycles of red–black Gauss–Seidel on F3) or, simpler first, SOR.
   The cluster changes by one site per step, so the previous φ is an excellent initial guess.
2. **Batch growth**: add k sites per solve, chosen by sampling the ∝|∇φ|^η distribution with the
   F1 hash (a prefix sum over perimeter sites, then k uniform draws). k = 1 is exact DBM; k > 1 is
   an approximation that must be shown visually indistinguishable on a gate set before it is
   allowed above a cutoff. (Uncertain how large k can go.)
3. Optional channel resistance (the "streamer" variant): φ inside the channel is not 0 but falls
   along it. This produces more realistic lightning stepping.

**Cheap alternative, no physics** (≈ 0.05 L): stochastic lightning as an L-system library entry
using the stochastic productions phase 4 already has, rendered with a glow. Useful as a quick win
and a point of comparison.

**Gates**: the residual of each Laplace solve is below a tolerance, checked on the CPU. η = 1 gives
a dimension statistically near DLA's, and η = 0 gives D → 2. The probabilities over the
perimeter sum to 1. GPU = CPU within solver tolerance on φ, and exactly on the growth sequence
given the same φ (the sampling is integer after quantizing the CDF).

### 4.5 Multi-body gravity — on F2 + particle engine (≈ 0.6 L direct; + 1.0 L Barnes–Hut)

**Pictures**: colliding disk galaxies with tidal tails and bridges (Toomre & Toomre 1972), ring
galaxies, cold collapse into filaments, Plummer spheres, and three-body choreographies
(figure-eight) as glowing trails. Density is splatted into the F2 histogram, and an exponential
decay of the histogram each frame gives trails. Color is by speed, potential energy or origin
(which galaxy).

**Model**: Newtonian gravity with Plummer softening ε, kick-drift-kick leapfrog (symplectic, so
energy error oscillates rather than drifts at fixed dt). A variable timestep is unsafe for
symplecticity, so dt is fixed per run.

**Implementation**:
- **Direct sum**: the GPU Gems 3 ch. 31 tiled kernel. Bodies are loaded into workgroup memory in
  tiles of 256 (4 KiB of vec4, within the 16 KiB guarantee), and every thread accumulates the
  force from the tile. Rough estimate: 64 Ki bodies ≈ 4.3×10⁹ interactions per step; on the RTX
  3080 this is plausibly 10–30 ms a step (unmeasured, to be priced). Interactive scale is
  therefore ~10⁴–10⁵ bodies.
- **Barnes–Hut** (Burtscher & Pingali 2011): a GPU quadtree build, summarization, sort and θ-walk
  for 10⁶+ bodies. Large and intricate, with the most risk in the proposal. Defer until direct
  sum shows a need.
- **Charged particles** (≈ 0.1 L extra): the same kernel with signed charges, plus a uniform
  magnetic field via the Boris pusher. Spirals and plasma sheets.

**Gates**: momentum conserved to rounding; energy error bounded (not growing secularly) over 10⁴
steps; the two-body Kepler period within tolerance; the **figure-eight** (Simó's initial
conditions: x₁ = −x₂ = (0.97000436, −0.24308753), x₃ = 0, v₃ = −2v₁ = (−0.93240737,
−0.86473146), G = m = 1) closes after its period of ≈ 6.326 for several periods. GPU vs CPU
agree within tolerance for a short horizon only. Past that the system is chaotic and they must
diverge, which the gate states explicitly rather than tolerating silently.

### 4.6 Abelian sandpile — on F3 (u32 channel) (≈ 0.3 L)

**Pictures**: n grains dropped at the origin relax into a strikingly ornate four-fold fractal
pattern, with heights 0–3 → four palette bands, plus relief. The identity element of the
sandpile group on a rectangle is another famous fractal picture. The pattern's diameter grows as
√n, so a zoom-out tour from n = 2¹⁰ to n = 2²⁴ is the natural video.

**Model**: a cell with ≥ 4 grains topples, giving one to each of its four neighbors; repeat until
stable.

**Why it fits unusually well**: the **abelian property** (Dhar): the final configuration and the
number of topplings at each site do not depend on the order of topplings. A parallel GPU sweep
and a serial CPU queue therefore must give identical final states. That is a bit-exact gate that
holds even though the GPU's order is arbitrary. **Multi-toppling** (topple ⌊h/4⌋ times at once)
is also order-independent and cuts the step count by orders of magnitude for the origin-drop.

**Gates**: GPU = CPU exactly; grains conserved except at an absorbing boundary; the identity
element computed two ways (e.g. (2·max − (2·max)°)° vs a direct reference) agrees.

### 4.7 Ising and Potts models — on F3 (≈ 0.3 L)

**Pictures**: below the critical temperature, domains coarsen into meandering territories; at
T_c, clusters are scale-invariant (a genuinely fractal picture at every scale of the lattice);
above it, noise. The **q-state Potts** model at low temperature shows polycrystal grain growth,
which is crystal formation in the metallurgical sense, with each grain a palette entry.

**Implementation**: checkerboard Metropolis (or heat-bath) updates; the energy change is an
integer, so the acceptance probability comes from a small table of integer thresholds compared to
the hash. The whole update is integer, so **GPU = CPU bit for bit**.

**Gates**: exactness; the 2-D Ising T_c = 2/ln(1 + √2) ≈ 2.269 (J = k = 1; Onsager 1944);
measured magnetization against M = (1 − sinh⁻⁴(2/T))^{1/8} below T_c, within a statistical band
and away from T_c, where finite-size effects dominate. The formula was announced by Onsager in
1949 without proof; the first published derivation is Yang 1952.

### 4.8 Reaction–diffusion and excitable media — on F3 (≈ 0.35 L)

**Pictures**: Gray–Scott's catalog (Pearson 1993): spots that divide (mitosis), labyrinths,
coral, worms, solitons. FitzHugh–Nagumo/Barkley spiral waves, and the BZ reaction's target
patterns. With relief from the gradient lane, Gray–Scott looks like etched or cast metal.

**Implementation**: explicit Euler on the field stencil with dt within the explicit stability
bound (dt ≤ h²/4D in 2-D). Presets follow Karl Sims' tutorial: coral f = 0.0545, k = 0.062;
mitosis f = 0.0367, k = 0.0649. Those values hold only in Sims' convention (feed adds to A;
feed + kill removes B; diffusion rates 1.0 and 0.5 on a unit grid). Other sources write the B
term with kill alone, or scale the diffusion differently, and their f, k are not interchangeable.
The model is sensitive: kill 0.062 and 0.063 can give visibly different regimes. Pearson's paper
remains the reference for the pattern catalog, in its own parameterization. Brush seeding. An optional
parameter-gradient domain (F varying across x, k across y) shows the whole map in one picture.

**Gates**: CPU twin within tolerance per step; a homogeneous steady state with no seed stays
homogeneous (anti-vacuity: the pattern must come from the instability, not from the stencil);
mass behavior of the linear diffusion part against the analytic Gaussian spread.

### 4.9 Physarum transport networks — on F3 + particle engine (≈ 0.35 L)

**Pictures**: slime-mold vein networks that form, thicken and reorganize. They range from
organic to near-neural and are among the most visually striking models per line of code.

**Model** (Jones 2010): millions of agents each sense the trail map at three points ahead (sensor
angle SA, offset SO), turn toward the strongest, step and deposit. The trail map diffuses and
decays. SA, rotation angle and SO control the network's grain.

**Implementation**: agents in a storage buffer; deposits as **fixed-point `atomicAdd` on u32**
(order-independent); diffuse/decay on F3 in fixed point; ties broken by the hash.

**Determinism, stated carefully**: fixed-point deposits make only the trail map
order-independent. The agents are bit-exact only if their state is integer too: positions in
fixed point, headings as an integer index into a precomputed sin/cos table, and sensor offsets
from that table. Jones' model also has an occupancy rule (a move into an occupied cell fails and
the agent turns randomly). Under parallel updates that is a contested write, resolved by
claim-then-commit as in §4.3. With all three, GPU = CPU bit for bit. With float positions or
trigonometry, Physarum belongs with the tolerance-gated engines (§6).

**Gates**: GPU = CPU bit for bit (with the integer agent state above); qualitative parameter-map
reproduction.

### 4.10 Smaller add-ons on existing engines

| Model                                                     | Engine | Pictures                                                                  | Effort                                                             |
| --------------------------------------------------------- | ------ | ------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Eden growth / invasion percolation / ballistic deposition | Growth | compact blobs; river-like fractal invasion fronts; columnar deposits      | ≈ 0.1 L each                                                       |
| Percolation at p_c                                        | Field  | fractal spanning clusters, each cluster a color                           | ≈ 0.05 L                                                           |
| Fractal flames (Draves & Reckase)                         | F2     | the flame look: variations, color coordinate, log-density tone map        | ≈ 0.6 L (see note)                                                 |
| Buddhabrot / Nebulabrot                                   | F2     | the escape-time formulas as orbit densities; three iteration limits → RGB | ≈ 0.4 L                                                            |
| Kobayashi phase-field dendrites                           | F3     | realistic anisotropic dendrites with side-branching                       | ≈ 0.3 L                                                            |
| Stable fluids (Stam 1999) with dye                        | F3     | Kelvin–Helmholtz curls, smoke                                             | ≈ 0.5 L                                                            |
| Lenia / SmoothLife                                        | F3     | continuous "creatures"                                                    | ≈ 0.3 L (automata.md listed these as a non-goal *for that design*) |

Notes:
- **Flames need RGB accumulation**, which does not fit the iteration texture's single value. The
  options are (a) the mean color coordinate in main.r and density in another lane, colored by a
  built-in coloring hook, or (b) RGBA accumulation (the palette is looked up at splat time) with a
  direct-color bypass of `fs_color`. (b) matches the reference algorithm; (a) keeps palette
  editing live. This needs a decision when flames are scheduled.
- **Buddhabrot** reuses the escape-time step functions in direct (df32) mode only. Perturbation
  does not apply to random-c sampling, so it is a shallow-zoom picture. Zoomed views use
  Metropolis–Hastings sampling of c, a technique known from informal sources rather than a paper;
  its correctness needs checking against uniform sampling at shallow depth.

### 4.11 Lava lamp — three tiers, from faked interface to full two-phase flow

The user: "a lava lamp simulator where you have heating, cooling, density changes and heat
transfer … Could something simpler but visually similar be implemented at first?"

**The physics.** A wax and a carrier liquid that do not mix. Paraffin alone is lighter than
water; additives (historically carbon tetrachloride) make the wax slightly denser than the
carrier at room temperature. The wax expands more than the carrier when heated, so the densities
cross at some temperature T*. The wax is **solid at room temperature** and melts as the bulb
heats it. Once melted and above T*, it rises; it cools at the top, its density passes back
through the crossing, and it sinks. The bulb's heat also lowers the carrier's surface tension. A
real lamp takes on the order of an hour to warm up to freely rising blobs, much of it melting. A faithful model needs (1) buoyancy-driven flow (Boussinesq: density
differences enter only as a buoyancy force), (2) heat diffusion and advection, and (3) a sharp
wax/liquid interface with surface tension, so blobs coalesce, neck and pinch off. (1) and (2) are
routine; **(3) is the hard part** (level set, volume of fluid or phase field on top of a flow
solver). Without (3) the result is convection with dye, which does not read as a lava lamp.
The tiers below therefore fake (3) first and treat (1) and (2) honestly.

#### Tier 0 — metaball particles with real heat and buoyancy — on 4.5's particle kernel (≈ 0.15–0.2 L)

A wax parcel is a particle (x, v, T); a blob is a cohesive group. N ≈ 200–2,000.

- **Density and buoyancy**: ρ_wax(T) = ρ₀(1 − β_w(T − T₀)), ρ_liq ≈ constant (or a smaller β_l);
  acceleration g(ρ_liq − ρ_wax)/ρ_wax. The sign change at T* produces the cycle with no
  scripting.
- **Heating and cooling**: dT/dt = k_h·w_heater(y)·(T_heater − T) + k_c(y)·(T_amb − T), with
  w_heater concentrated at the base and k_c largest near the top.
- **Conduction**: ΔT_i += κ Σ_j (T_j − T_i)·W(r_ij). Pairwise antisymmetric, so total heat is
  conserved exactly when heating and cooling are off.
- **Cohesion**: short-range attraction with shorter-range repulsion (a Lennard-Jones-like or
  SPH-pressure-like pair force) holds a blob together while letting it stretch; a group heating
  faster pulls away from a cooler group; touching blobs fuse.
- **Drag** −c·v (low Reynolds number); collisions with the lamp's tapered silhouette.
- **Melting (optional, recommended)**: below a melting temperature T_m a particle is rigidly
  bonded to its neighbors (no relative motion); above it, viscosity (the drag and the cohesion's
  damping) falls with temperature. Cohesion strength also falls with temperature, standing in for
  the lower surface tension. Without melting, the model has no solid phase and its warm-up is
  only a heating delay.

**Rendering carries the illusion.** A compact-support metaball field thresholded at f₀ merges
neighbors into one smooth surface and separates them through a stretched neck. The kernel is
Wyvill et al.'s soft-object polynomial, g(r) = 1 − (4/9)(r/R)⁶ + (17/9)(r/R)⁴ − (22/9)(r/R)² for
r ≤ R and 0 beyond, or the simpler (1 − r²/R²)³ from the same compact-support family. Either is
binned on a grid, so the cost is local. Into the iteration texture:

- main.r: f, or a temperature-weighted value, so hot wax reads brighter through the palette;
- normal: ∇f → relief lighting, a glossy, rounded look;
- DE: distance to the f = f₀ surface → distance glow as a soft halo in the liquid.

**Cost**: the pair forces at N ≈ 2,000 are a trivial direct-sum dispatch (estimate: well under
1 ms; to be priced). With 4.5 built, the new work is the force function, the presets and the
metaball display pass.

**Cold start**: beginning with all wax pooled and cold imitates the real lamp's warm-up (a long
wait, then the first blob bulging and breaking free); the speed control compresses it. With the
melting option, the wait comes from the solid phase as it does in a real lamp. It is still not
a quantitative model of warm-up time, since latent heat and the bulb's real heat flow are not
modeled.

**What it fakes**: the carrier liquid does not flow. A rising blob drags no liquid and leaves no
wake, so blobs move more independently than in a real lamp. Judged unlikely to be noticed by most
viewers; it is the first thing Tier 1 corrects.

#### Tier 1 — SPH with temperature (≈ 0.4–0.5 L more)

Tier 0's ad hoc forces become smoothed-particle hydrodynamics: SPH pressure, viscosity, heat
diffusion via the SPH Laplacian, and a surface-tension model (cohesion plus curvature, e.g.
Akinci et al. 2013). Carrier-liquid particles are added, so the liquid flows and blobs make wakes
and plumes and interact through the flow.

- **New infrastructure**: a uniform-grid neighbor search (counting sort by cell + prefix sum on the
  GPU), so N can reach ~10⁵ (estimate); a CFL-limited fixed time step (SPH is sensitive to it).
- **Carried over unchanged**: the particle state, the heating/cooling/density laws, the metaball
  renderer, the presets.
- **Other pictures from the same engine**: Rayleigh–Taylor fingering, convection plumes.

#### Tier 2 — grid two-phase flow with a phase field — on F3 + 4.4's solver (≈ 1.2–1.5 L more)

Stable fluids (Stam 1999) with Boussinesq buoyancy, an advected temperature field, and a
Cahn–Hilliard phase field φ for the wax/liquid interface (Navier–Stokes–Cahn–Hilliard, "model
H"). Coalescence and pinch-off now come from the physics, and φ takes the metaball field's place
in the display pass.

- **Shared work**: the pressure projection is a Poisson solve, the same multigrid solver as the
  DBM's Laplace equation (4.4). The estimate assumes 4.4 is built first and is the least certain
  figure in this section.
- **Not a straight upgrade from Tier 1**: the grid replaces the particles. The physical laws,
  presets, time panel and renderer contract carry over; the solver does not.

#### Fit, zoom and gates

- **Zoom**: fixed frame, evolving (§1). Zoom has no meaning; the picture is the motion. It suits
  live play and tour/video export more than exploration.
- **Determinism**: all tiers are float and chaotic, so §6's invariant and statistical gates apply.
- **Gates**:
  - heat conserved by the conduction term with heating and cooling off (to rounding);
  - a parcel held at T* neither rises nor sinks;
  - heater off → all wax settles to the bottom and stays;
  - heater on → a statistically steady cycle (blob count and rise period in a stable band over a
    long run);
  - Tier 1: SPH density error within its tolerance; Tier 2: projection residual below tolerance,
    φ's total mass conserved.

### 4.12 Neutronics and criticality — branching transport, clustering, flux and xenon

The user: "is there something interesting that could be simulated related to neutronics and
criticality?" Four pictures. Two are stochastic and genuinely fractal; two are deterministic and
dynamic. All four share one control the others lack: k, which tunes the system across a phase
transition at exactly 1.

**Non-goal, stated explicitly**: this is a teaching and picture tool with synthetic or benchmark
one- and two-group cross sections. It is not a criticality-safety or design code, does no
nuclear-data processing (no ENDF), and its results are labeled as illustrative wherever shown.

#### (a) Fission-chain genealogies — on F2 + particle engine (≈ 0.4 L)

**Pictures**: one source neutron; analog Monte Carlo transport in a 2-D slice (geometry infinite
in z, flight directions isotropic in 3-D and projected, the standard reduction for an infinite
prism); each collision scatters, captures or fissions; a fission emits ν neutrons sampled about
ν̄. Every track is splatted into the F2 histogram, colored by generation. Below k = 1 the result
is a small bouquet that dies out; at k = 1 sprays of every size, resembling the DBM's discharge
trees; above it a bloom, capped by a population limit with a message, as Life's pool-full stop
does. A k slider (scaling νΣ_f) across 1 is the whole point of the picture.

**Why it is fractal**: the chain is a branching process. For a critical Galton–Watson process the
total-progeny distribution is a power law with exponent −3/2; away from criticality it is
asymptotically exponential. Spatially, the chain is a branching random walk, whose critical
genealogies are self-similar.

**Gates**:
- infinite homogeneous medium: k∞ = ν̄Σ_f/Σ_a recovered within its statistical error;
- the Sood–Forster–Parsons analytical benchmark set (LANL LA-13511; Prog. Nucl. Energy 42
  (2003) 55–106): 75 problems with k accurate to at least five significant digits, in one-
  and two-group, one- and two-media geometries. The subset the 2-D-slice geometry can represent
  (infinite media, and infinite cylinders if the set includes them; ⚠ to be checked against the
  report) gives critical dimensions with k = 1 within statistical error;
- at k = 1, the chain-size histogram's log–log slope within a band of −3/2; at k = 0.5 an
  exponential tail.

**Determinism**: histories use the F1 hash keyed (seed, history, collision); free paths and
geometry are float, so histories can diverge between CPU and GPU. Statistical gates only (§6).

#### (b) Neutron clustering ("patchy chain reactions") — preset on (a) (≈ 0.1 L)

**Pictures**: a population of neutrons in a system much larger than a neutron's migration
length, held near criticality. The population does not stay uniform: it condenses into patchy,
wandering clouds, because neutrons born in the same chain share ancestors and stay near one
another. The result is a fractal-looking, constantly reorganizing pattern.

**Status of the phenomenon**: Monte Carlo simulations of such decoupled systems reported strong
non-Poissonian spatial patterns and spontaneous clustering, and the question was whether this
was a simulation artifact. Experiments at the RPI Reactor Critical Facility in August 2017 and
their analysis (Dumonteil et al., Communications Physics 4 (2021) 151) interpreted the measured
fluctuations with branching-random-walk models.

**Implementation**: (a)'s kernel with N ≈ 10⁵–10⁶ neutrons, a global (not spatial) population
control that holds N fixed (the setting in which clustering appears in simulation), and a
density display rather than tracks. A side-by-side "Poisson" mode, in which each neutron is
replaced by an independent walker, makes the clustering visible by contrast.

**Gates**: the pair-correlation function g(r) rises above the Poisson baseline as generations
pass with control on, and stays at baseline in the Poisson mode (anti-vacuity). The literature's
quantitative growth laws are to be taken from the 2021 paper and the simulation papers it cites
when the phase starts.

#### (c) Reactor flux shape with movable control rods — on F3 + 4.4's solver (≈ 0.4 L)

**Pictures**: a 2-D core of fuel pins or assemblies, moderator, reflector and control rods,
solved as a one- or two-group diffusion eigenvalue problem
−∇·D∇φ + Σ_a φ = (1/k)·ν̄Σ_f φ by power iteration (with an optional Wielandt shift). The
fundamental-mode flux, with pin-level ripple, is the picture, and relief lighting from the
gradient lane turns it into a sculpted surface. Dragging a rod with the mouse tilts and
re-shapes the flux live, with k_eff in the status bar. The thermal group with a Cherenkov-blue
palette is the obvious default.

**Implementation**: the inner solve is a Poisson-type equation with an absorption term, the same
multigrid as the DBM's Laplace solve (4.4) with a reaction term added. Heterogeneous
coefficients (fuel vs moderator) need the coarse-grid operator built with care (harmonic
averaging of D); this is the main technical risk.

**Gates**: bare homogeneous square, one group: k = ν̄Σ_f/(Σ_a + D·B²) with
B² = 2(π/ã)² (extrapolated side ã) to discretization error, and the flux a product of cosines;
convergence of k with grid refinement at the expected order; a rod inserted symmetrically
leaves the flux symmetric; GPU vs CPU within solver tolerance.

#### (d) Xenon spatial oscillations — on (c) (≈ 0.15 L)

**Pictures**: the same core, with flux "sloshing" slowly from side to side, or top to bottom,
over many hours of simulated time compressed to seconds. A large thermal reactor at high flux is
subject to spatial power oscillations driven by periodic redistribution of xenon poison;
reported periods are 15 to 30 hours.

**Model**: per cell, I-135 (produced by fission, half-life 6.57 h) decays to Xe-135
(half-life ≈ 9.2 h), which is also removed by neutron absorption. Flux re-solved by (c) every
time step at constant total power (quasi-static). Oscillations need a large core and high flux,
where xenon burnout matters relative to decay, so presets choose a core several migration
lengths across. A strong negative temperature coefficient damps the oscillations, which gives a
natural slider: feedback on, the slosh decays; off, it persists or grows.

**Gates**: uniform equilibrium I and Xe concentrations against their closed-form values;
small-core or low-flux presets do not oscillate (anti-vacuity); the oscillation period of the
large-core preset falls in the published 15–30 h band (a plausibility check, not a
benchmark).

**Possible later extension** (not estimated): a prompt-supercritical excursion with
temperature feedback (the Nordheim–Fuchs model), drawn spatially. A burst blooms from (a)'s
kernel, deposits heat through the lava lamp's heat law (4.11), and quenches itself as the
temperature lowers k.

## 5. Ranking

Visual payoff is a judgment (1–5). Effort is the proposal's own cost and excludes the
foundations F1–F4; the "First needs" column names the foundations it waits for, whose costs
are in §3 and counted once in the totals. Every proposal waits for F1 (the simulation class, the
time panel and the random-number generator), so the column leaves F1 out. The particle engine is
built with N-body (4.5, phase S3), so a row that needs it names 4.5.

| #       | Proposal                      | Payoff         | Effort (L) | Determinism gate                      | Zoom relationship             | First needs               |
| ------- | ----------------------------- | -------------- | ---------- | ------------------------------------- | ----------------------------- | ------------------------- |
| 4.1     | Attractors, chaos-game IFS    | 5              | 0.3        | statistical                           | zoom in (IFS: exact)          | F2                        |
| 4.3     | DLA (crystal)                 | 4              | 0.5        | **exact**                             | grow / zoom out               | F4                        |
| 4.5     | N-body (direct)               | 5              | 0.6        | invariants + short horizon            | fixed frame                   | F2                        |
| 4.4     | DBM electric arc              | 5              | 0.6        | solver tolerance + exact sampling     | grow / zoom out               | F3, F4, 4.3's growth code |
| 4.9     | Physarum                      | 5              | 0.35       | **exact** (integer agents, §4.9)      | fixed frame                   | F3, 4.5                   |
| 4.8     | Reaction–diffusion            | 4              | 0.35       | tolerance                             | fixed frame                   | F3                        |
| 4.6     | Sandpile                      | 4              | 0.3        | **exact** (abelian)                   | grow / zoom out               | F3                        |
| 4.2     | Snowflakes                    | 4              | 0.3        | tolerance + symmetry                  | grow                          | F3, F4                    |
| 4.7     | Ising / Potts                 | 3              | 0.3        | **exact**                             | fixed frame (T_c: scale-free) | F3                        |
| 4.10    | Flames                        | 5              | 0.6        | statistical                           | zoom in                       | F2                        |
| 4.10    | Buddhabrot                    | 4              | 0.4        | statistical                           | shallow zoom                  | F2                        |
| 4.5+    | Barnes–Hut                    | 3 (scale only) | 1.0        | invariants                            | —                             | 4.5                       |
| 4.11 T0 | Lava lamp, metaball particles | 4              | 0.2        | invariants + statistical              | fixed frame                   | 4.5                       |
| 4.11 T1 | Lava lamp, SPH                | 4              | 0.5        | invariants + statistical              | fixed frame                   | 4.11 T0                   |
| 4.11 T2 | Lava lamp, two-phase grid     | 5              | 1.5        | solver tolerance + invariants         | fixed frame                   | F3, 4.4                   |
| 4.12a   | Fission-chain genealogies     | 4              | 0.4        | statistical + analytic benchmarks     | grow (chain)                  | F2, 4.5                   |
| 4.12b   | Neutron clustering            | 4              | 0.1        | statistical (g(r) vs Poisson)         | fixed frame                   | 4.12a                     |
| 4.12c   | Core flux with control rods   | 3              | 0.4        | solver tolerance + analytic k         | fixed frame                   | F3, 4.4                   |
| 4.12d   | Xenon oscillations            | 3              | 0.15       | closed-form equilibria + plausibility | fixed frame                   | 4.12c                     |

Totals (estimates): foundations F1–F4 ≈ 1.25 L; the core set (4.1–4.9) ≈ 3.6 L; the add-ons in
4.10 and Barnes–Hut ≈ 3.5 L more; the lava lamp ≈ 0.2 L (Tier 0) to ≈ 2.2 L (all three tiers);
neutronics ≈ 1.05 L. The full list is therefore roughly 11–12 Life-sized pieces of work; the
core set with foundations and a Tier 0 lava lamp is about 5.

### Costs the estimates leave out

None of these has an estimate yet; each lands on whichever phase first needs it.

- **Export.** §1 promises that simulations are exported the way the app's existing pictures are,
  but Life itself still can't export: its display pass isn't on the export path, and the app
  shows "Image export of a Life view is not available yet" instead. That path is built once for
  all simulations. A fixed-grid simulation also needs a rule for an export larger than its grid:
  upsample the grid, or re-run at the export size (for a chaotic engine, a different picture).
  This is probably the largest hidden cost. §8 question 2's ≈ +0.1 L per phase covers offline
  bakes, not this.
- **File formats.** The view and tour formats get version bumps for the model, parameters, seed,
  step and sidecar reference (F1).
- **The farm.** Summed histograms (§3.2) are a new job and result type, so the farm protocol
  version bumps.
- **Translations.** Every new panel string, in the 15 draft languages.
- **Thumbnails.** The browser's thumbnail of a picture that changes over time needs a rule for
  which step it shows.

## 6. Determinism and validation: the central design decision

The proposals split cleanly into two groups, and the design should say so rather than blur it.

**Integer systems (sandpile, Ising/Potts, lattice DLA with integer jumps, Physarum with integer
agent state, Eden/percolation, DBM's growth step).** These meet the Life standard: a CPU twin,
GPU = CPU bit for bit, and mutations that go red. Three things make it possible: the
counter-based hash (no RNG state), integer atomics (order-independent sums), and
claim-then-commit for contested writes. A fourth condition is easy to miss: **every quantity
that decides a branch must be integer**. One float sin/cos in a walker or agent update moves the
model into the group below. The
sandpile is a special case where mathematics (the abelian property) guarantees order independence
outright.

**Chaotic floating-point systems (N-body, attractors, reaction–diffusion, snowflakes, fluids).**
Here bit-exactness across CPU and GPU, or across NVIDIA and AMD, is not achievable: any rounding
difference, including the FMA contraction already found by `gputest`, is amplified exponentially
by the dynamics. The proposal for these:

1. **Short-horizon agreement**: GPU vs CPU within a stated tolerance for the first k steps (k
   chosen from the measured Lyapunov time), then an explicit "diverged by design" boundary.
2. **Invariant gates** that do not depend on the trajectory: conservation laws, symmetry, known
   periods, known dimensions or critical temperatures, statistical histogram agreement.
3. **Reproducibility by snapshot, not by replay**: view files and sessions carry the state sidecar
   (F1), so reopening a view shows the same picture on any machine.
4. **Tours and videos run one engine forward** for the whole render, so frames are mutually
   consistent. The render farm cannot split a chaotic float simulation's video by frame range
   (each segment would start from a different machine's trajectory) unless the controller hands
   each segment the snapshot at its first frame. Accumulation stills (§3.2), by contrast, split
   perfectly by sample range.

This is a deliberate relaxation of the house rule for one class of engine, and the user should
approve it explicitly (§8, question 1).

## 7. Phases and gates

| Phase             | Content                                                                                                                                       | Gate                                                                                                                                                                                                                                                                                                                                                                  |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **S0**            | F1: the simulation class and id block, time panel generalized from Life, `pcg4d` in Rust and WGSL, snapshot sidecars                          | goldens byte-identical; Life's self-test unchanged; RNG test vector equal on CPU, RTX 3080, RX 6800 XT                                                                                                                                                                                                                                                                |
| **S1**            | F2 + 4.1: accumulation engine, attractor and IFS library, progressive accumulation, IFS address-prefix deep zoom                              | histogram bit-identical across dispatch batchings (batch size a runtime value, §3.2); no bin overflow at the largest batch (u64 flush); chaos-game Sierpinski contained in and covering the digit-automaton triangle; Lorenz λ₁ band; farm sum = single-machine histogram; IFS address zoom: measured covering-address count per depth reported, not assumed constant |
| **S2**            | F4 + 4.3: jump flooding, growth engine, DLA with variants, attachment-index coloring, glow                                                    | GPU = CPU exactly (integer moves and jump tables); D in band; distance-jump on/off gives statistically equal clusters (lattice: within the band, since the jump is approximate there); sticking-probability crossover at fixed N                                                                                                                                      |
| **S3**            | 4.5: direct-sum N-body, leapfrog, scenarios, trails; 4.11 Tier 0 lava lamp (metaball display pass, heat and buoyancy laws, cold-start preset) | conservation and figure-eight gates; dispatch priced, no TDR at the largest preset; lava-lamp gates (4.11)                                                                                                                                                                                                                                                            |
| **S4**            | F3 + 4.4: field engine, Laplace solver, DBM, return-stroke animation                                                                          | residual bound; η sweep (η=0 → D≈2, η=1 ≈ DLA band); GPU = CPU growth sequence given φ                                                                                                                                                                                                                                                                                |
| **S5**            | 4.6, 4.7, 4.8, 4.2 on F3                                                                                                                      | per-proposal gates (§4)                                                                                                                                                                                                                                                                                                                                               |
| **S6**            | 4.9 Physarum; flames and Buddhabrot (the RGB decision made)                                                                                   | per-proposal gates                                                                                                                                                                                                                                                                                                                                                    |
| **S6n**           | 4.12 neutronics: (a) and (b) need S1's F2 and S3's particle engine, so they could move as early as after S3; (c) and (d) after S4's solver    | k∞ and analytic-benchmark gates; −3/2 chain-size slope at k = 1; g(r) above Poisson baseline; bare-core analytic k; xenon equilibria and period band                                                                                                                                                                                                                  |
| **S7** (optional) | Barnes–Hut, phase-field dendrites, fluids, Lenia; 4.11 Tier 1 (SPH, neighbor grid) and Tier 2 (two-phase grid, after S4's solver)             | per-proposal gates                                                                                                                                                                                                                                                                                                                                                    |

The order puts the cheapest high-payoff engine first (S1), then the user's three named interests
(crystal S2, gravity S3, arc S4). The arc waits for the field engine and reuses the growth engine
from DLA.

Two ordering points to settle when the phase starts:

- **F4 before F3.** Jump flooding lands in S2, before the field engine in S4, yet its distance
  field is a grid that F3's buffers would hold. Either S2 builds F3's buffer layer (storage,
  ping-pong, display hookup) together with F4 and S4 adds the stencil kernels, or F4 keeps a grid
  of its own and S4 adopts it.
- **Neutronics and the particle engine.** §4.12a runs on F2 plus the particle engine, which is
  built with N-body in S3. If (a)'s branching histories turn out to fit F2's walkers alone (a
  history is a walker that can spawn walkers), (a) and (b) could move to right after S1, as §8
  question 7 asks.

## 8. Open questions for the user

1. **Determinism**: approve §6's split, i.e. statistical and invariant gates plus snapshots for
   chaotic float engines, exactness for integer ones?
2. **Interactive vs offline**: should simulations be sized for live play only, or also support
   long offline "bakes" (a 10⁷-particle DLA, a flame at 10¹⁰ samples) through export and the
   farm? The second adds export-path work to each phase (≈ +0.1 L each).
3. **2-D only for now?** 3-D DLA and 3-D N-body projected to the screen are natural extensions of
   the same engines, at roughly +50% of each proposal's effort.
4. **Arcs**: physical DBM (§4.4, ≈ 0.6 L) or the stochastic-L-system shortcut first (≈ 0.05 L),
   or both?
5. **Flames**: RGB accumulation with a color-pass bypass, or the single-value-plus-hook approach
   that keeps the palette editor live (§4.10)?
6. **Lava lamp**: stop at Tier 0 unless it disappoints, or commit now to Tier 1 or 2 (§4.11)?
   Tier 2 also schedules the stable-fluids add-on (§4.10) as a byproduct.
7. **Neutronics**: bring (a) and (b) forward to right after S1, since they reuse its engine
   directly? (§4.12a also names the particle engine, built in S3; see the note under §7.) And
   for cross sections, synthetic round-number values, or the analytical benchmark
   set's published one- and two-group constants (which double as the gate data)?

## 9. Risks

- **TDR and pricing**: O(N²) N-body and multigrid are new cost shapes. Every dispatch is priced
  through the existing ceilings, and the largest preset is chosen from measurement on both cards.
- **Radeon compute behavior**: Life's Radeon battery was outstanding when automata.md was last
  updated (not re-checked against CHANGELOG.md for this proposal). Atomics-heavy kernels (splats, claims) are the most likely to differ in performance
  between drivers; correctness is protected by the integer design.
- **Memory**: a 4096² × 4-channel u32 histogram is 256 MiB; field engines at 8192² × 4 channels of
  f32 are 1 GiB. Presets must stay inside the device's `max_storage_buffer_binding_size`, which
  differs by adapter. The app asks the adapter for at most 1 GiB of storage binding and buffer
  size (the reference-orbit headroom in `app/src/main.rs`), so an 8192² × 4 f32 field sits
  exactly at the cap, and its ping-pong pair needs 2 GiB of device memory.
- **Cards that fail the capability check**: Life's check tests compute limits, and on a device
  that falls short (an old OpenGL laptop, for example) a Life frame says so and draws nothing new.
  Simulations need that decision stated: hide the class, list it disabled with the reason, or run
  the integer models on a CPU engine there.
- **Parallel DLA statistics** (§4.3) and **batched DBM growth** (§4.4) are approximations of the
  sequential models. Each has a gate, but the safe parameter ranges are not yet known.
- **Scope**: this list could become a simulation lab. The phases stop at what makes pictures, as
  automata.md's did.
- **Time in the pipeline**: already solved for Life (target step, `IterKey`, settle opt-out); the
  accumulation engine's converge-while-still behavior is the one new shape, and it is closer to
  the existing settle model than Life is.

## 10. Effort calibration (how L was measured)

Life phases 0–2 as built: `core/src/life/*` ≈ 75 KB, `gpu/src/life.rs` + two shaders ≈ 49 KB,
`app/src/life_view.rs` ≈ 54 KB, harness and unit tests ≈ 67 KB; ≈ 245 KB in all. Life carried
costs these proposals mostly do not (Hensel notation, four pattern formats, the tile-sparse
universe), and lacks some they add (solvers, accumulation). The per-proposal estimates are
judgments against that mix, likely accurate to a factor of about 1.5 either way.

## 11. Licensing

All models are implemented from their published papers. flam3 (fractal flames) is GPL and is not
read or ported. ⚠ Unverified: whether the `.flame` XML format has a published description
independent of flam3's source. If it is defined only by that source, importing it risks
deriving from GPL code; in that case `.flame` import is dropped or reconstructed from example
files and the Draves–Reckase paper alone, with that provenance recorded. No GPL simulation code
is consulted.

## 12. References

- T. A. Witten, L. M. Sander, "Diffusion-limited aggregation, a kinetic critical phenomenon",
  Phys. Rev. Lett. 47 (1981) 1400.
- L. Niemeyer, L. Pietronero, H. J. Wiesmann, "Fractal dimension of dielectric breakdown",
  Phys. Rev. Lett. 52 (1984) 1033.
- C. A. Reiter, "A local cellular model for snow crystal growth", Chaos, Solitons & Fractals 23
  (2005) 1111–1119.
- J. Gravner, D. Griffeath, "Modeling snow crystal growth II: A mesoscopic lattice map with
  plausible dynamics", Physica D 237(3) (2008) 385–404, doi:10.1016/j.physd.2007.09.008 (venue
  from a secondary citation that gives the DOI; the journal page itself not opened). Their 3-D
  model, not used here: "Modeling snow-crystal growth: A
  three-dimensional mesoscopic approach", Phys. Rev. E 79 (2009) 011601.
- R. Kobayashi, "Modeling and numerical simulations of dendritic crystal growth", Physica D 63
  (1993) 410–423.
- P. Bak, C. Tang, K. Wiesenfeld, "Self-organized criticality", Phys. Rev. Lett. 59 (1987) 381;
  D. Dhar, "Self-organized critical state of sandpile automaton models", Phys. Rev. Lett. 64
  (1990) 1613; W. Pegden, C. K. Smart, "Convergence of the Abelian sandpile", Duke Math. J. 162
  (2013).
- L. Onsager, "Crystal statistics. I. A two-dimensional model with an order-disorder
  transition", Phys. Rev. 65 (1944) 117–149 (T_c).
- C. N. Yang, "The spontaneous magnetization of a two-dimensional Ising model", Phys. Rev. 85
  (1952) 808–816 (M(T)).
- J. E. Pearson, "Complex patterns in a simple system", Science 261 (1993) 189–192.
- K. Sims, "Reaction-Diffusion Tutorial", karlsims.com/rd.html (preset parameter values and
  their convention).
- J. Jones, "Characteristics of pattern formation and evolution in approximations of Physarum
  transport networks", Artificial Life 16 (2010) 127–153.
- A. Chenciner, R. Montgomery, "A remarkable periodic solution of the three-body problem in the
  case of equal masses", Ann. of Math. 152 (2000) 881–901 (initial conditions by C. Simó).
- A. Toomre, J. Toomre, "Galactic bridges and tails", ApJ 178 (1972) 623.
- L. Nyland, M. Harris, J. Prins, "Fast N-body simulation with CUDA", GPU Gems 3, ch. 31 (2007).
- M. Burtscher, K. Pingali, "An efficient CUDA implementation of the tree-based Barnes Hut n-body
  algorithm", GPU Computing Gems Emerald Edition (2011).
- G. Rong, T.-S. Tan, "Jump flooding in GPU with applications to Voronoi diagram and distance
  transform", I3D 2006.
- M. Jarzynski, M. Olano, "Hash functions for GPU rendering", JCGT 9(3) (2020).
- J. K. Salmon et al., "Parallel random numbers: as easy as 1, 2, 3", SC11 (2011).
- S. Draves, E. Reckase, "The fractal flame algorithm" (2003, rev. 2008).
- M. F. Barnsley, *Fractals Everywhere* (Academic Press, 1988).
- J. Stam, "Stable fluids", SIGGRAPH 1999.
- G. Wyvill, C. McPheeters, B. Wyvill, "Data structure for soft objects", The Visual Computer 2
  (1986) 227–234 (the degree-6 soft-object field function).
- N. Akinci, G. Akinci, M. Teschner, "Versatile surface tension and adhesion for SPH fluids",
  ACM TOG 32(6) (2013).
- P. C. Hohenberg, B. I. Halperin, "Theory of dynamic critical phenomena", Rev. Mod. Phys. 49
  (1977) 435 (model H).
- A. Sood, R. A. Forster, D. K. Parsons, "Analytical benchmark test set for criticality code
  verification", Los Alamos report LA-13511 (1999); Prog. Nucl. Energy 42(1) (2003) 55–106.
- E. Dumonteil et al., "Patchy nuclear chain reactions", Communications Physics 4 (2021) 151,
  doi:10.1038/s42005-021-00654-9 (and the clustering simulation papers it cites).
- Critical branching (−3/2 progeny law): e.g. "Critical and near-critical branching processes",
  arXiv cond-mat/9903085; any standard text on Galton–Watson processes.
- Xenon spatial oscillations: the 1-D one-group modal treatment in Savannah River report DP-1239;
  I-135 and Xe-135 half-lives from standard nuclide data (6.57 h, ≈ 9.2 h).
