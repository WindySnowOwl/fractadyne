# Mirrors and lenses: elements that turn the orbits crossing them (plan)

The user (2026-12-14): "for the next round, let's look at adding reflectors (line segments, parabolas, arcs,
etc) and lenses which interact with orbits that cross them." After a CPU prototype
(`local/research_notes/Fractal coloring methods/prototype/optics/`: `optics.py`, `sheet1.png` to `sheet3.png`,
`seams.py`, `deep.py`), "yes to all" of the three proposals in §8. For the round after 0.4.0-beta.3. The sibling of
the masses (`design/masses.md`): both are things placed on the plane that act on every orbit. Step 1 (the evidence,
§10) done 2026-12-14 in the same folder: `elements.py` (the settled rules in doubles: seams, cost, `sheet4.png`),
`deep2.py` (every element at depth, three arithmetics), `stage.py` (one hop's difference against the truth).

## 1. What it is

Each step takes z to w = f(z, c), with the masses' pull in it if there are any. Read that hop as a straight ray
from z to w. Where it first meets an element, at q, the rest of the hop, r = w − q, is turned, and the hop goes on
from q. It can meet several elements, or one twice. A hop has a budget of four meetings, spent by how much each
counted (§2), and stops after eight in any case.

| Element     | What it does to r                                                                                                      | In the prototype                                              |
| ----------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Line mirror | r' = u²·conj(r), u the mirror's unit direction; both sides reflect                                                     | a mirrored, broken-up copy of the set behind it               |
| Arc         | the same, u the arc's tangent at q                                                                                     | focuses; nearly closed, it traps the orbits: almost all black |
| Parabola    | the same, u the parabola's tangent at q                                                                                | the best of the mirrors: long bands, symmetric about its axis |
| Thin lens   | the ray's slope against the lens's axis changes by −h/f, h how far from the middle it passed; the hop keeps its length | bulbs swell or stretch behind it; striking in Julia sets      |
| Strength k  | r + k (r' − r): 0 is no element, 1 the whole                                                                           | 0.3 already shows clearly                                     |
| Softness σ  | k fades in over the first σ of the way flown before the meeting, and out over σ/2 of the element's length at each end  | σ = 0.25 closes the seams and keeps the detail                |

**The shadow.** The Mandelbrot picture's first hop goes from 0 to c, so an element changes everything behind it as
seen from 0, a wedge with its point at 0. Later hops add smaller, curved copies of that wedge.

**The other reading, not taken:** look only at where a hop lands, and move what lands behind a mirror to its front.
That is a fold, as Burning Ship's absolute values are. It has no notion of crossing, so lenses have no place in it.

## 2. Softness, and why it is the default

A hard element cuts the plane twice: a hop that starts just past it and one that starts just before it end far
apart, and so do hops just inside and just outside one of its ends. Every later step spreads those cuts. The fade
closes both, because at a cut the effect is now zero on both sides. Two more rules keep them closed:

1. **The way flown.** The fade reads F / (F + R): F how far the orbit has flown since a meeting counted, R what is
   left of the hop. A meeting resets F only as far as it counted, F → F (1 − fade). Measured from the last meeting
   of any weight, a meeting at an element's very end (no effect) still moved the next one's fade: seams at σ = 0.5.
2. **The budget.** A hop may spend four meetings, each costing its fade: the last meeting takes what is left. A
   count of meetings cut where a weightless meeting took the last place.

Measured (`elements.py seams`: 200 random short paths of hops a case, every jump halved 40 times to tell a jump from
a steep place), with both rules:

| Case                      | Hard     | σ = 0.1, 0.25 and 0.5, budget 1, 2 and 4 |
| ------------------------- | -------- | ---------------------------------------- |
| Line mirror               | 27 seams | 0 in all nine                            |
| Parabola                  | 34       | 0                                        |
| Arc                       | 36       | 0                                        |
| Lens                      | 28       | 0                                        |
| Two parallel line mirrors | 60       | 0                                        |
| Lens and line mirror      | 38       | 0                                        |
| A cup (an arc of 280°)    | 49       | 0                                        |

Before the two rules, σ = 0.5 left 1 to 3 seams in three cases and a count of one meeting 4 to 8.

## 3. Deep zoom

`deep2.py` runs one reference orbit in 70-digit arithmetic and every other pixel as a difference from it, and
compares each with its own 70-digit orbit. 81 pixels a view on the set's edge, σ = 0.25, chosen so their counts
spread (a view with one count for all proves nothing). Three arithmetics for the differences: double; df32's 48
bits; and 24 bits with an unlimited exponent, floatexp's. A pixel is STEADY when its 70-digit count stays put with
the pixel moved by that arithmetic's last digit three ways; a steady pixel the method gets wrong is the method's
fault:

| Element                     | 1e8x            | 1e15x            | 1e25x            | 1e40x            |
| --------------------------- | --------------- | ---------------- | ---------------- | ---------------- |
| Line mirror                 | 0 / 0 / 9 of 60 | 0 / 0 / 5 of 74  | 0 / 0 / 4 of 57  | 0 / 0 / 16 of 61 |
| Arc (a bowl of 80°)         | 0 / 0 / 4 of 80 | 0 / 0 / 7 of 64  | 0 / 0 / 13 of 60 | 0 / 0 / 9 of 63  |
| Parabola                    | 0 / 0 / 7 of 68 | 0 / 0 / 7 of 76  | 0 / 0 / 5 of 70  | 0 / 0 / 4 of 77  |
| Lens                        | 0 / 0 / 7 of 69 | 0 / 0 / 2 of 79  | 0 / 0 / 1 of 81  | (no view found)  |
| Lens and parabola           | 0 / 0 / 2 of 81 | 0 / 0 / 11 of 72 | 0 / 0 / 15 of 70 | 0 / 0 / 4 of 76  |
| No element near (a control) | 0 / 0 / 2 of 76 | 0 / 0 / 5 of 72  | 0 / 0 / 0 of 80  | (no view found)  |

Steady pixels wrong in double / df32 / floatexp's 24 bits, with the reference's t and s stored at each meeting.
Worked out again from the rounded orbit instead, df32 got 2 wrong (line, 1e40x) and 1 (parabola, 1e8x), and the
24-bit counts rose a little: **store them**. An arc of 120° round 0 traps most orbits and only 9 to 51 of its 81
pixels were steady; of those, double got 2 wrong over four depths and df32 1.

So in double and df32 the method is right. With 24 bits it is wrong about twice as often as the plain set is
(5 to 20% of the steady pixels against 0 to 7%): where floatexp draws a view with elements, it will speckle more
than the same view without them. Step 4 measures it on the cards and decides between living with it and a wider
mantissa for frames with elements.

**Hard edges** (`deep2.py`'s shadow test: a view across the edge of a line mirror's shadow, the reference on the
side that meets the mirror): at 1e6x to 1e13x both sides are right; at 1e20x and 1e30x the far side is wrong in
16 of its 28 pixels. With σ = 0.25 the same views are right on both sides at every depth (one pixel in 81 off once).
So a hard edge loses the far side's detail past about 1e15x, as expected: the slider should say so there.

The rules the method needs:

1. **Nothing is worked out as a difference of two full values.** With D = d × u, the place along the hop is
   t = ((a − z) × u) / D and its difference dt = (dN − t dD) / (D + dD); the same for the place along the element,
   and the fade's difference is factored.
2. **What a pixel's ray meets is decided once a ray**, not again after the reference alone has moved.
3. **When the pixel and the reference meet different elements,** the one whose meeting weighs least takes it alone,
   and the other's ray is moved beside it without a jump. The pixel's bent ray is replaced by the straight one with
   the same end that passes the same meeting: its start moves by t/(1 − t) of the bend, and only meetings past t
   count. A pixel the reference alone leaves behind moves its start up its own ray by the reference's t. The
   differences then stay of the order of the bend, which softness makes small wherever the two disagree. (Moving
   the starts to the meetings themselves made differences of order 1, and the curves' tests failed.)
4. **A curve's two meetings** come from a square root: t = (±√disc − B)/A or G/(−B ∓ √disc), whichever adds two
   numbers of one sign, and that choice is the PIXEL's (the reference's is 0/0 for a pixel whose B has the other
   sign). The root's difference is ddisc / (√(disc + ddisc) + √disc). An arc's place along it is an angle: past a
   turn of one radian from the reference's, the pixel's own (an added difference would not wrap).
5. **One hop by itself** (`stage.py`, 1,600 hops an element and size, half of them aimed at an element's end so
   that pixel and reference disagree): every element, every size of difference from 8 to 1e-50, worst error 1e-12
   relative, with 34 to 98% of the hops meeting other elements than the reference.
6. **The series approximation is off,** as with the masses. **BLA:** first none, and the speed measured. If it is
   needed: a skipped run of steps is valid only while the pixel's ray meets what the reference's meets, which
   bounds its radius by the reference's clearance from every element and end.

## 4. Rules shared with the masses

1. **The map is not holomorphic** (a mirror conjugates). What reads the complex derivative is off with its reason
   given, exactly as with masses (`design/masses.md` §3 rule 1).
2. **The repeat check stays valid:** a hop depends only on z and c.
3. **Keys, caches, view files, tours, the session:** an element is part of the formula, its numbers are f64 and are
   written so they read back to the same bits (§3 rules 3 and 6 there).
4. **Pipelines.** A frame without elements keeps its pipelines and its pictures bit for bit. The elements' code goes
   only into pipelines that have them: any change to the shared shader text costs a cold compile of 30 to 45 s on
   an RTX 3070.
5. **Pricing from a measurement.** A hop tests every element, and again after each meeting: the cost per element
   and per meeting on the RTX 3080 comes before any live frame.
6. **With masses:** the masses bend the hop first (f with their pull, and momentum if it is on), then the elements
   act on the hop that results.
7. **Fractals:** those the masses take: the Mandelbrot set, the Multibrot sets, their Julia sets, Burning Ship.
8. **The orbit overlay** draws the hop with its corners at the meetings, live and in tours.

## 5. The order

| Step | What                                                                                                                                                                                 |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1    | ✅ The evidence in the prototype (2026-12-14, §2, §3, §10): arcs and parabolas at depth; df32 and 24 bits; the budget and the way flown; hard edges at depth; defaults; related work |
| 2    | ✅ Core (2026-12-14, §11): the elements, the f64 CPU twin, the high-precision hop and its stages, the difference step; joining the reference orbit's build is step 4's               |
| 3    | ✅ GPU direct mode (2026-12-14, §12): the hop in df32 in the masses' pipelines; frames without elements, and with masses only, bit for bit; the cost measured and priced             |
| 4    | ✅ Deep (2026-12-15, §13): the difference step in df32 and floatexp from the reference's record; right to the card's arithmetic's reach at 1e10x to 1e60x; priced; no BLA            |
| 5    | ✅ Plumbing (2026-12-15, §14): view files, tours (places, strength, softness and a lens's power glide), the session, the command line, keys; and ONE-WAY elements (the user)         |
| 6    | ✅ The interface (2026-12-15, §16): one list with the masses, handles to drag (ends, middle, the curve's bulge), markers live and in tours, Help in 15 languages                     |
| 7    | ✅ The orbit overlay's corners (2026-12-15, §17)                                                                                                                                     |
| 8    | ✅ A showcase tour; the gate (2026-12-15, §19): the self-test `optics`, both of PLUTO's cards, the walk                                                                              |

Each step is merged on the user's word, as the masses' were.

## 6. Tests

1. **Unit:** a ray against each element by hand (hit, miss, an end, the tangent, a start on the element); a mirror
   twice gives the hop back; the parabola sends rays parallel to its axis through its focus, and the lens does so
   for rays near its axis; strength 0 is bit for bit no element; the difference step against the high-precision one
   from 1e-3 down to 1e-300; `seams.py`'s count as a test.
2. **Self-test:** GPU against the CPU twin for every element; deep pixels against the high-precision orbit at 1e10x
   and 1e30x, at views whose counts spread (⛔a view with one count for all its pixels proves nothing).
3. **UI walk:** add, drag each handle, remove, with a mass beside it; English, en-XA and a long language.

## 7. Risks

1. **Speed.** Every element is tested at every step of every pixel, and again after each meeting. On the
   processor (`elements.py cost`, the overview, 2,000 iterations): a step with one line mirror costs 17 times a
   plain one, a lens or parabola 23, an arc 39 (it takes an angle), four line mirrors 42; a mirror no orbit
   reaches still costs 18. Whether a graphics card fares better is step 3's first measurement; a cheap test that
   rules an element out before the exact one (a bounding box against the hop's) is the first thing to try.
2. **Speckle.** Between 5% and 14% of the mirror views' pixels were chaotic: their exact value changes with a move
   of 1e-13 of the view. That is the picture, not an error; supersampling averages it. Floatexp adds more (§3).
3. **Trapped orbits.** Mirrors that enclose 0 turn most of the picture black and make it dear, as every pixel runs to
   the limit. The defaults stay open, and the panel can say so.

## 8. The user's answers (2026-12-14: "yes to all")

| Question                        | Answer                                                                                           |
| ------------------------------- | ------------------------------------------------------------------------------------------------ |
| Which elements first?           | the line mirror, the arc, the parabola and the thin lens; glass that bends at each surface later |
| Should hard edges be available? | soft by default, hard at softness 0, possibly limited in depth                                   |
| Together with the masses?       | yes: one list, the same dragging, tours and markers; the masses bend the hop first               |

## 9. Related work

Searched 2026-12-14 (a handful of web searches, not a literature review): nothing found that turns an escape-time
orbit along the path of a hop. The nearest:

1. **Folds,** which look only at where a point lands (§1's other reading): Burning Ship's absolute values, and the
   Mandelbox's box fold, which reflects each coordinate outside [−1, 1] across the nearest face (Tom Lowe, 2010).
2. **Twisted tent maps,** piecewise linear maps of the plane that scale and then fold about a line; their filled
   Julia sets can be polygons, fractals or Cantor sets (arXiv 1204.6311).
3. **Schwarz reflections:** anti-holomorphic maps from reflecting in a domain's boundary, whose connectedness locus
   relates to the Tricorn (Lee, Lyubich, Makarov, Mukherjee).
4. **Billiards,** where an orbit is a ray reflected at walls, without a fractal's step between reflections.

So it may be new, but a few searches do not show that: nothing public should call it new or first.

## 10. Step 1's results in short (2026-12-14)

1. **Softness closes every seam** with the way flown and the budget (§2): 0 seams in 63 soft cases, 27 to 60 hard.
2. **Deep zoom works** for every element in double and df32, at 1e8x to 1e40x (§3), with the reference's t and s
   stored at each meeting. Floatexp's 24 bits are wrong about twice as often as the plain set's.
3. **Hard edges** lose the far side's detail past about 1e15x where a seam crosses the view.
4. **Speed** is the open question (§7 item 1).
5. **The pictures** (`sheet4.png`, σ = 0.25): a parabola's bands thicken with strength from 0.25 to 1; a lens's
   focal length from 0.25 to 2 goes from a swallowed set to a light touch, and a diverging one thins the set
   behind it; the strongest pictures are Julia sets with a parabola or a lens. Defaults to start from: strength 1,
   softness 0.25, a lens's focal length 0.5, a parabola's 0.4 to 0.5, and a new element placed off the set's edge,
   not round 0 (an arc round 0 traps most orbits and the picture goes black).

## 11. Step 2: the core (2026-12-14, `feat/optics-core`)

`crates/fractadyne-core/src/optics.rs`, unit tests in `tests/unit/optics/tests.rs`. Not yet called by anything:
the reference orbit's build takes the elements in step 4, with the GPU's difference step.

1. **Settings** ([`Shape`], [`Element`], [`Optics`]): a line mirror and a lens by their ends (the lens with a
   focal length, negative to spread); an arc by its ends and a BULGE, tan(θ/4) of the angle θ it spans (positive
   to the left of the way from one end to the other; 1 a half circle), so its handles are its ends and its middle;
   a parabola by its vertex, its focus and its half-width. Up to four, one softness for all (default 0.25). Every
   derived value (`Geom`: a center, a radius, unit vectors) comes from + − × ÷ and √ only, the same on every
   machine, and enters arbitrary precision exactly. An arc's place along it is tan(φ/2) of the angle from its
   middle, cross(m, v) / (ρ + m·v): no angle function anywhere.
2. **One hop, written once** over the arithmetic (`Arith`: `f64` for the CPU twin, `Hp` for the reference),
   with the way flown, the budget and the eight-meeting stop; the reference's hop records each stage (`Stage`:
   the ray, every element's roots and what the difference step needs, the meeting taken, F, R and the budget).
3. **The difference step** (`Optics::delta_hop`), `f64`, ported from the prototype with its rules (§3).
4. **Tests** (12): a hard mirror by hand; strength 0 bit for bit; settings held; the key; an arc from its ends and
   bulge; a mirror twice gives the hop back; an arc sends a ray along its axis straight back; a parabola's axis
   rays through its focus; a thin lens's through its focal point; the hop at 512 bits against `f64`; the
   difference step against the 512-bit hop for six arrangements and differences 2 to 1e-40, half the hops aimed
   at an element's end (more than 20 in each case meeting other elements than the reference); no seam at
   softness 0.1, 0.25 and 0.5 for five arrangements, and seams when hard. ⛔The aimed hops aim at the ends as the
   arithmetic has them, solved at 512 bits: its unit vectors are `f64`, so the ends lie 1e-16 from the places
   the element was set with, and a hop aimed at those never disagrees with the reference at 1e-40.
5. **Sabotaged, each caught:** the pixel jumping to its meeting instead of keeping a straight ray beside the
   reference; the way flown reset by every meeting (two tests); the reference's root form used for the pixel;
   the fade's difference left out; no budget; an arc that turns the wrong way (the difference test, and the
   axis test added for it).

## 12. Step 3: direct mode on the card (2026-12-14, `feat/optics-gpu`)

1. **Carried with the masses.** `Masses` holds the elements (`with_optics`, `optics`): every path that carries
   the masses carries them (requests, keys, the live renderer, motion, later view files and tours), and
   `Masses::active` is a mass that pulls OR an active element (`Masses::pulls` the first alone). The key is
   unchanged for masses without an element (the self-test pins one): the elements' key is mixed in only while
   one is active. The orbit overlay's CPU orbit (`Masses::orbit_points`) takes the hop.
2. **The shader.** No pipeline constant of its own: a frame with elements takes the masses' pipelines
   (`MASSES`), which already leave out every shortcut that assumes the fractal's own step and write no
   distance estimate, as the hop needs. `optics_hop` (core `optics::hop` in df32) runs after the masses'
   pull in the direct loop and its chunk twin, behind a uniform branch on `optic_head.x`, so a frame with
   masses only runs as before. Settings in df32 (`optic_rows`: five rows an element, a header and the
   softness's reciprocals, after the masses' rows). The resolve pass drops the distance estimate when
   `optic_head.x` is set, as for masses.
3. **Direct mode only.** An export past direct arithmetic's reach is refused (`GpuError::OpticsTooDeep`, in
   `masses_whole_guard`, which every export path calls); the window's deeper frames run without the
   elements (the perturbation loops have no hop yet). Step 4 brings both.
4. **The command line.** `--element line,AX,AY,BX,BY | lens,...,FOCAL | arc,...,BULGE | parabola,VX,VY,FX,FY,HALF`
   with an optional STRENGTH (up to four), `--element-softness S` (0 to 1); a value `held` would repair is
   refused, and so is a family the masses do not take.
5. **Bit for bit.** Against main's build (8514 `g8b36d8c`, the same code as main): the 21 shallow and 11 deep
   gate renders without masses, and 10 renders WITH masses and no element (direct, df32 1e10x and floatexp
   1e30x, both falloffs, momentum, a Julia set, a motion preset, a trap, Burning Ship): all identical. `--gputest`: its 131 verdict
   lines word for word main's. Masses only, the frame time against main's (three interleaved rounds, the
   user's app open): one mass 27.0 against 25.7 ms, four 44.1 against 48.0, within the noise.
6. **Against the float64 twin** (`twin_optics.py`, core `optics::hop` ported line by line, every pixel of
   400x300 direct renders): 0.07 to 1% of pixels off by more than 1.5 counts on the overview with each element,
   4.5% with all four and with the parabola at 12x, 24% inside/outside at a line through the set at 1e4x. Not
   the hop: the direct loop's df32 additions keep no error term (`EFT_ADD_RESIDUALS` off outside
   `--gputest`), so it adds at about f32's precision, and the twin given a relative error of 1e-7 at every step
   disagrees with itself as much: 0.93 against 1.02% (line), 4.8 against 4.6% (all four), 4.76 against 4.46%
   (parabola 12x), 0.07 against 0.06% (no element); the 1e4x view moves 22% for a move of 1e-14. ⛔A single
   move of c (or noise of 1e-14) read 13 to 20 times under: chaotic regions feel per-step error far more than
   a moved c. At 48 bits every operation, 22 of 24 mismatched pixels came out as the twin's count, none as
   the app's: so it is the card's f32 additions, not 48 bits.
7. **The price** (RTX 3080, `price_optics.sh`: the all-inside view, 800x500 at 4,000 iterations, the
   exact-repeat check off; plain 13.9 ms): an element no orbit reaches costs its tests, 1.2 to 1.4 plain steps
   a step (line, arc, lens) and 2.6 (parabola); four 5.5; a line met nearly every step (through the point the
   orbits spiral into) 2.7, four met 12.1. Priced 4, 7, 10 and 13 extra direct steps for 1 to 4 (`optics_steps`).
   One chain (16x16 at 200,000 iterations): 1.0 to 1.06 us a step for one element, 7.0 for four met, priced at
   four times (`masses_serial_ms`). The perturbation modes' prices leave elements out until step 4.
8. **Looked at:** the overview with a parabola, a Julia set with a lens, a mass with a lens (renders), and the
   live window with a parabola (`--shot`, both panes). The Masses panel does not know the elements yet (step 6).
9. **Open:** an element no orbit reaches costs as much as one met now and then: a test of the hop's bounding
   box against the element's would make it nearly free. Not on PLUTO's cards yet.

## 13. Step 4: deep zoom (2026-12-14, `feat/optics-deep`; the user: "continue with the mirror and lens work")

### Part a: the reference and the record (core)

1. **The reference.** `run_orbit_gen` takes the hop after the masses' pull at the build's bits
   (`Optics::hop_hp` on the carrier), and `reference_orbit_masses_ovt` returns what each step met
   (`OpticsTrace`). A frame with elements takes the masses' reference path (no schedule, series, BLA or
   periodic stop), as their step is not the fractal's own.
2. **The record is small.** Per step, each meeting's root (exact) with its element and root, and FIXES: the
   exact root of any element whose root lies within `FIX_MARGIN` (1e-4) of a boundary (t or s near 0 or 1),
   and a curve's discriminant where the ray only just grazes it (with its roots). Everything else the
   difference step works out again from Z_n and the step's end before the hop (`Optics::stages_of`). Without
   the fixes a hop aimed at an arc's end at 1e-40 came out 1.8e-30 off: a rounded place decides the end,
   and the soft fade turns an error e there into e². That is exactly what a deep view across the EDGE of a
   shadow is: the reference's first hop passes within the view's size of the element's end.
3. **Every root carries 1 − t and 1 − s** (`Root`): a root a hair short of an end, or a hop that ends a hair
   short of an element, keeps its digits (1 − 1e-30 is 1.0 in f64). The decisions (t ≤ 1, s ≤ 1), the fade's
   nearer end and the way left (R (1 − t)) read them.
4. **Two faults the tests found** (hops ENDING exactly on a line or lens, t = 1): the pixel's own root was
   dropped where the reference's ray had none (a zero-length ray after such a meeting), and the rest of the
   reference's hop was taken as W − Q, rounding noise of 1e-16 against a pixel's rest of 1e-12; now its own
   root, and D (1 − T).
5. **Tests** (15 in all now): the reference follows the hop iterated by hand at 256 bits and records each
   step's meetings, and strength 0 builds the plain orbit bit for bit; the difference step from the record
   alone against the 512-bit hop for five arrangements at 2 to 1e-40, a third of the hops aimed at an
   element's end, a third ending exactly on a line or lens; and a whole deep orbit: 25 pixels at 1e20x on the
   edge of a parabola's shadow, each an f64 difference from one reference, all 25 the count of its own
   orbit at 256 bits (15 different counts; with the hop's difference left out, 0 of 25). Sabotaged and caught:
   no fixes, the pixel's line root dropped, the rest as W − Q. Not caught: 1 − t carried wrongly across a
   step the reference takes alone (it needs both near the end of their hops in one stage).

### Part b: the card (2026-12-15)

1. **The record** (`fractadyne_gpu::optics_record`): row 0 the steps; a table, two steps a row, each step's entry
   or, for a step that met nothing and came near no boundary, its CLEARANCE; then the entries: `(meetings, fixes)`,
   the step's end before the hop where it met something, three rows a meeting (element and root; t, s; 1 − t,
   1 − s, each df32), three a fix. Every whole number is an f32's exact value, split in 65536s where it may be
   large: a u32's bits could be flushed as a denormal (the shader's own lesson, `info_iter`).
2. **Where it goes:** after the orbit and the momentum's V samples, which `masses_after_orbit` makes exactly as
   many as the orbit's samples; `optic_head.z` says where it starts. A frame with elements takes no BLA tree.
   ⛔The reference build cut what follows the orbit to the orbit's length, a line written for the V samples:
   it cut the record, and the card read zeros past its end, so every pixel lost its meetings from the step
   the record outgrew the orbit (the lens views, whose records are long, failed at once; the line's, short,
   did not). The record now goes on after the trim, and an export refuses one that is not whole
   (`optics_record_whole`, `GpuError::OpticsRecordShort`).
3. **⛔The fixes were stored one step early** (4a: the reference loop pushed the meetings' first start before
   `push_step` could push both): harmless in f64, where the core's tests ran, fatal on the card, whose sums keep
   one f32. The reference test now checks every step's fixes against its own stages.
4. **⛔A ray of no length counted as grazing.** An orbit settled on its point at the build's bits has a hop of
   no length: A = B = disc = 0 passed `|disc| <= 1e-4 B²`, so every settled step kept two fixes for each curve
   and lost the card's skip (four elements far off cost six times one). Grazing now needs a ray (A > 0, B² in
   f64's range); tested on hops of no length.
5. **The shader** (`optics_delta`, `optics_delta_fe`): core `delta_hop_from` in df32, the reference's stages
   rebuilt from Z_n, its end before the hop and the record; one pass over the elements a stage (one copy of the
   roots' code), the reference's turn shared by the steps that need it, a loop bound the compiler cannot see.
   Floatexp passes the differences scaled by their shared exponent: `op_up` and `op_down` keep every ldexp's
   own exponent within ±120 (WGSL leaves more undefined) and saturate at 2^100; a step whose differences part
   past that (a meeting only one has, mid-hop) stops there: such a pixel is a glitch at any precision. The
   clearance skip: a pixel nearer the reference's segment than its clearance meets nothing (its segment lies
   that near the reference's).
6. **Its own module.** Behind a pipeline constant alone (`OPTICS`) the driver still inlined the deep step into
   every frame's pipelines before dropping it: frames with no masses compiled 10% longer (11.0 to 12.2 s,
   RTX 3080, cold). As the period's walk's: its calls (marked `@@OPTICS`) and its whole block of functions are
   blanked in every module but `renderer_wgsl_optics`, built for a frame with an active element (`MassTerm`:
   none, masses, masses with elements, in the pipeline slots and caches). Cold compiles of frames without
   elements, with and without masses, now as main's within noise.
7. **The cold compile with elements:** 155 s and 5.6 GB at first (the 17-trip loop unrolled, the roots twice,
   the turn four times); 63 s (df32's chunk pipeline) and 17 s (floatexp's) on the RTX 3080 now. DX12's compiler
   did not finish in 15 minutes; the app uses DX12 only when asked (`WGPU_BACKEND`). ⛔OPEN: the live window
   compiles on the UI thread: a minute's wait the first time a frame with elements goes deep.
8. **Checks** (`optruth`, scratch: every pixel's own orbit by core `hop_hp`; a pixel is STEADY when its count
   stays put with the pixel moved 0.001 px four ways; 9x9 pixels a view): steady pixels right on the card —
   1e10x: line 14/14, all four 11/11, parabola 30/30, lens 49/49; 1e20x: 15/17, 25/25, 49/50; 1e30x
   (floatexp): 23/24, 9/9; 1e45x: 31/31, 45/45; 1e60x: all four 25/26 (the other views' grids there have two
   counts and prove nothing). The misses are long inside orbits the card lets escape: an f32 copy of the
   shader misses the same pixels (15/17, 49/50), the f64 method none (17/17, 50/50, 26/26; one at 1e30x even
   f64 misses). So the card is right to its sums' reach, as direct mode was (§12 item 6). Two CPU models found
   the faults above: the method in f64 (core `delta_hop_from` per pixel) and the shader ported line by line
   (f64 and pure f32, reading the packed record); per-step comparison showed the port equal to the core, and
   coded escapes in a diagnostic shader showed which branch the card took first.
9. **Bit for bit:** frames without elements (21 shallow, 11 deep, 10 with masses) as main's build draws them;
   direct frames with elements as step 3's; `--gputest`'s 131 verdict lines as main's.
10. **The price** (RTX 3080): per executed step, elements no orbit nears 0.25 ns in df32 and 0.46 in floatexp
    (plain 0.044 and 0.10: carrying the step's code costs most of it, the skip little); a line met nearly every
    step 9.2 and 6.3 times that, four met 15.4 and 13.2: priced 55 to 92 plain steps (df32) and 30 to 62
    (floatexp); one chain 22.6 to 55.5 us a step, priced four times; direct steps 500 to 1300.
11. **Open:** the live window's first deep compile (item 7); elements far off still cost five times a plain
    step (item 10); PLUTO's cards. Looked at after the commit: the live window with a lens at about 1e10x
    (`--shot`) draws as the export does, after a 62 s compile on the UI thread (the watchdog's "possible hang").

## 14. Step 5: one-way elements and the plumbing (2026-12-15; the user: "yes. also, for mirrors and lenses have it so that you can set it so one side is reflective and the other side is transparent, like a 1 way mirror.")

### One-way elements

1. **The setting** (`Side`: both, front, back; `Element::side`, in the key, the card's fifth row's w). The front
   of a line mirror or a lens is the left of the way from its first end to its second; of an arc or a
   parabola, its hollow (the side of the circle's center, of the focus). For a lens "transparent" reads as
   "does not bend": it bends rays from its acting side only.
2. **Which side a ray comes from:** a line's or lens's d × u > 0 is the front; a curve's root 1 (its quadratic,
   negative in the hollow, rises through 0 there) leaves the hollow. So for a curve the side is the root's
   index, which pixel and reference share whenever they meet the same root; for a line or lens the two differ
   only where the reference's ray nearly runs along it.
3. **⛔A ray let through still spends its meeting** (the budget and the way flown, as one that turns). Where a
   ray grazes the element its side flips and the turn there is nothing on either side, so the hop stays
   continuous; if only a turning meeting spent, the meetings after it in the hop would jump there. Tested: a
   ray turned about a point on a one-way mirror through running along it, with a second mirror met just
   after, at softness 0.1, 0.25 and 0.5: no seam; with a pass that spends nothing, the sweep finds seams
   (random paths alone did not).
4. **The difference step:** where pixel and reference meet the same root, the one whose ray turns adds its
   whole turn (the reference's raw turn plus the difference), a line mirror's as −2i·u·(u × r) (no difference
   of two full values where r nearly runs along it); where each meets alone, each turns only from its acting
   side. Core `delta_hop` and the shader (`op_acts`, `op_line_rest`) alike.
5. **Checks.** Core (20 optics tests): one-way rays by hand for each element (turned, or let through with a
   meeting spent); seams; the difference step from full stages and from the record against 512-bit hops for
   eight arrangements, sizes 2 to 1e-40, with hops aimed at ends and, to 1e-6, hops that graze a line or lens
   (pixel and reference crossing from different sides) or a curve. Sabotaged and caught: a pass that spends
   nothing; the pixel's side taken as the reference's; either side check left out of the lone meetings; the
   rebuilt stages turning a ray that passed. ⚠Measured, not fixed: a lens's difference where a ray nearly runs
   along it loses digits (1.1e-8 relative at 1e-6, the both-sides lens the same): its slope against the axis is
   large there. Card (RTX 3080): every steady pixel right in five views found on their own boundaries (a line
   front only, a line back only, a lens, a parabola, four mixed) at 1e10x, 1e20x and 1e30x; elements of both
   sides draw as step 4b's build did, channel for channel (direct, df32 at 1e10x, floatexp at 1e30x).
6. **What it looks like** (the overview): an element turns mostly the first hop, from 0, so the side 0 is on
   decides: the line mirror's back and the parabola's hollow draw almost what both sides do, their other
   sides almost the plain set.

### The plumbing

7. **One text form** (`masses_text::element_text`, `parse_element`): the command line's,
   `KIND,N1,N2,N3,N4[,N5],STRENGTH[,front|back]`, every number exact (`{:?}`). `--element` reads through it.
8. **View files (format 12):** `element1=` .. `element4=` and `elements_softness=`, written by a view with
   elements, after the masses' lines; read as the masses are (repaired by `Element::held`, said as "mirrors and
   lenses"; a line that does not read left out and said). Elements without masses ride on masses of an empty
   list. Bookmarks, Share, `.fdn` and the images' embedded views carry them with the masses' text.
9. **The session** keeps the same lines (`SessionState.masses`).
10. **Tours (format 11):** a keyframe's `elements = ["line,...", ...]` and `elements_softness`, inherited
    forward, refused rather than repaired; they glide where the next keyframe has as many of the same kinds
    and sides (places, bulges, half-widths and strengths straight; a lens's POWER, 1/focal length, so a lens
    can glide through none into a spreading one), else step at the keyframe; masses and elements glide each
    on its own. A tour leaves you on its elements, as on its masses. "Tour from current view" writes them.
11. **`Optics::default()`** is none at the default softness, as every reader builds it, so masses read back
    equal to those written.
12. **Checks:** unit (tours 4, the text 4; sabotaged and caught: the side not written, sides not compared in
    a glide, the elements not put back on masses a keyframe changed); the self-test `round-trip`'s masses
    drawing carries a one-way line and a lens (at strength 0, so its picture keeps the masses' pipelines).

## 15. The first compile with elements (2026-12-15; the user: "fix")

1. **What step 4b did.** On a fresh exe path (an empty driver cache), the first frame with one line mirror,
   at the overview, compiled for 75 s on the RTX 3080 (step 3's build: 8.4 s). The iterate pipeline holds
   every precision mode, so a shallow frame compiled the deep step with the rest, and the live window does
   that on its UI thread.
2. **The hop's module** (`renderer_wgsl_hop`, `MassTerm::HOP`): the mirrors' module with the deep step's
   four calls (`@@OPTICS_DEEP`) and its functions (`==OPTICS_DEEP_BEGIN` to `==OPTICS_DEEP_END`) blanked,
   as the rest is outside the mirrors' modules. A frame with an active element in direct mode (1) builds
   from it; a deep one from the whole mirrors' module. Its perturbation loops leave the elements out, so
   only `MassTerm::of(.., mode)` chooses it. Its own pipeline slots, chunk slots and constants (four terms).
3. **The deep pipelines on a worker** (`warm_optics`): once a shallow frame with elements is drawn, a
   worker builds the deep iterate pair for its trap tier, walk and shape and the live walk's chunk passes
   in df32 and floatexp; a deep frame that needs them sooner waits for it. Not on OpenGL.
   **Replaced 2026-12-25.** It ran once a session, for the first coloring only, and the wait was the UI
   thread's: a view zoomed past ~15,000x with a mirror, after a change of coloring, froze the window for 56 s.
   Now a frame's shaders are asked for before it is planned, whatever they are for (a trap, an orbit's shape,
   the masses, the mirrors); the view keeps its last picture, placed for where it is, while workers build
   them (`fractadyne-gpu/src/shader_builds.rs`, `render/shader_wait.rs`), and a view with elements has those
   of the other depths built ahead for the coloring it has now.
4. **Measured** (RTX 3080, fresh exe paths): the first shallow frame with a line 8.9 s and 9.2 s (75 s and
   78 s before); then df32 at 1e10x 64.0 s and floatexp at 1e30x 17.9 s, as before. Frames with elements
   channel for channel as the build before drew them (shallow with one-way elements, df32 at 1e10x with
   four, floatexp at 1e30x); frames without, as main's (the gates: 41 renders, all identical; the gate's
   Burning Ship render is refused by main's build too, its family name). The live window (`--zoomtest`,
   a line mirror, three minutes at 1x, then 40 octaves): the hop's pipelines 4.6 s and 1.3 s on the UI
   thread, the deep ones 54 s, 7.0 s and 15.5 s on the worker, and the zoom to 1e12x built nothing on the
   UI thread: frames 17.7 ms mean, 28.8 ms the longest, none over 33 ms; the log check passes. The same run on
   the build before: 62.1 s and 7.8 s on the UI thread at the start (the watchdog's possible hang: the log
   check fails), and the zoom 19.3 ms mean, 46.0 ms the longest, 136 frames over 33 ms (its shallow frames
   carried the deep step's pipeline too; one run each).
5. **⛔Caught by reading, before a run:** the log line of `build_trap_shapes` named the terms from an
   array of three; the fourth panicked the live window at start-up (index out of bounds). The build made
   while it was being fixed carried it: its run crashed, as expected, and was set aside.
6. **Unit:** the hop's module is the mirrors' with the deep block and calls blanked byte for byte and the
   hop kept; only a direct frame takes it; four terms, each with its own slots and constants. Sabotaged and
   caught: the hop's module as the whole mirrors' module; a direct frame given the whole module.

## 16. Step 6: the interface (2026-12-15; the user: "Y")

1. **One list with the masses** (§8): the Controls section is now "Masses, mirrors and lenses"; the mirrors
   and lenses follow the masses' rows (`ui/optics_panel.rs`, `optics_rows`). Each element: its kind and
   letter (A to D; the masses are numbered), the side it acts from, a remove button; its two points (a
   parabola's vertex and focus), its bulge, focal length or half-width, its strength, each a slider and
   the exact field as the masses' are. A menu adds one of each kind (`new_element`: the prototype's places
   off the set's edge, the next of a kind shifted 0.3); Edge softness, one for all. A change replaces them
   whole; one the arithmetic would drop (its points together) keeps its old place.
2. **⛔The masses dropped the elements.** Every path that rebuilt the masses from scratch (the panel's rows,
   a marker's drag, a motion preset) made masses without elements: since step 3 a panel edit to a mass
   threw away the elements the command line, a view or the session had given. They keep them now
   (`masses_text::with_elements`, shared with the tours).
3. **On the view** (`draw_element_markers`, under the masses' markers): each element's line on a dark edge,
   fainter when weaker; a one-way one hatched on the side it lets through (a mirror's back), a lens with
   arrowheads (out to focus, in to spread); a ring at each of its two points, a filled handle for its shape
   (an arc's middle, a lens's focal point, a parabola's end) and its letter; the one under the pointer or
   dragged in the accent color. Dragged by its body it moves, by a ring that point moves, by the filled
   handle it bends, focuses (a focal length behind the lens spreads) or widens; past direct arithmetic the
   marker follows and the release puts it there, as a mass's does. Shown shallower than the masses'
   markers (2^43).
4. **⛔At depth an element's ends lie far off the pane** (1e11 points at 1e9x, past an f32's reach to the
   pixel), and a one-way one's hatching along its whole length would have been billions of ticks: the
   curve is followed in f64 screen points, clipped to the pane (`clip`, Liang and Barsky), a curve cut finer
   only where it nears the pane (`screen_curve`), every drawn piece at most 6 points long.
5. **In tours:** with `mass_markers` the elements show too, live and in rendered frames, the same lines
   (`marker_lines`, `stamp_element_markers`), sized by the pane, without handles.
6. **Help** (Fractals, under the masses) and every new string in all 15 languages (40 strings; drafts
   beside English, as the others are).
7. **Checked.** Unit (8: placing, curves, handles read back, drags, hatching side, the front, clipping,
   depth; sabotaged and caught: no refinement at depth, a lens's handle on the wrong side). The UI walk's
   `element-*` steps (FRACTADYNE_UITEST_ONLY=element): the panel for the eye; a mirror dragged by its body,
   by an end, a lens by its focal handle, and a mirror at 1e9x, each 0.00 px from where the release puts
   it, the view still. English 5/5 and German 5/5; en-XA 5 warnings, two labels shortened to fit (Edge
   softness, Focal length). ⛔The deep step needs the mirrors' deep pipelines: on a cold driver cache the
   frame waits for the worker that builds them (its cap is 150 s); a first 1-unit mirror through the
   seahorse valley trapped every orbit there (the truth agrees: all inside), so the step's mirror is a
   thousandth long. Looked at: the walk's panel and markers, and a tour frame rendered with its markers.

## 17. Step 7: the orbit overlay's corners (2026-12-15; the user: "Yes")

1. **The path.** `Optics::hop_path` gives a hop's end and its corners, each place a meeting turned it, in
   order (a one-way element that let it through is no corner: the path runs straight on there);
   `Masses::orbit_path` the orbit with each step's corners. The orbit under the pointer
   (`draw_orbit`, normalized too) and a tour's orbits (`orbit_marks`, live and in rendered frames) draw
   each step through its corners, every piece as wide and colored as its step, the dots only where the
   steps land; a part of a step (a tour's gliding count) is that part of its path's length, a step
   without a corner cut as it always was. The racing dot runs along the path. A deep orbit under the
   pointer (past 1e12x, from the arbitrary-precision reference) is drawn without corners.
2. **Checked.** Core (2: a hard mirror's corner on it, two parallel mirrors' in order, a let-through none;
   the orbit's corners step by step against `hop_path`). Unit (the tour's path through its corner, half
   a step past it; sabotaged and caught: the corners left out). The UI walk's `element-orbit-cursor`
   (a short hard mirror across the first step of the pointer's orbit): lit at 65 of 65 places along the
   path through the corner and at 0 of 27 along the straight line it replaced; with the window's
   overlay drawing straight lines again (sabotage), 27 of 27 straight places lit: caught. ⛔A long mirror
   kept the orbit bouncing under it, a fan too thick to tell one path from the other; and a walk step run
   first is set up before the window has its size (the pointer lands elsewhere), so the step runs after
   the others.

## 18. A mirror's bounce (2026-12-15; the user: "Add a parameter for the mirror that can adjust how much the point bounces positive makes the point travel farther, negative less, neutral behaves as it does now")

1. **What it is** (`Element::bounce`, −1 to 3, 0 by default): how hard the rest of a hop leaves a mirror.
   The part of the reflected rest across the mirror comes back 1 + bounce times as fast; the part along
   it is kept. So 1 leaves twice as fast, −1 slides along the mirror, 0 is the mirror as before. A lens
   has none (a lens bends, it does not bounce).
2. **The arithmetic.** With u the mirror's way at the meeting and r the rest, the plain reflection is
   u²·conj(r), whose turn is r' − r = −2i·u·(u × r); the bounce gives u²·conj(r) − i·b·(u × r)·u, which
   is the turn times 1 + b/2. A meeting's turn is already scaled by its share (fade × strength), so the
   bounce folds into the strength the hop reads (`Geom::strength` = strength × (1 + b/2) for a mirror):
   the hop, its stages, the difference step and both shaders carry it with no change, and a bounce of 0
   leaves the strength untouched, bit for bit.
3. **⛔Why only the part across.** Where a ray grazes a mirror, the part across is nothing, so the bounce
   changes nothing there and the hop stays continuous where a curve's meeting comes and goes or a one-way
   mirror's side flips. Scaling the whole reflected rest instead (the first idea: "travel farther") jumps
   there: sabotaged, the seam sweep finds 3 seams on the arc at softness 0.1.
4. **The text form:** `KIND,N1..N4[,N5],STRENGTH[,BOUNCE][,front|back]`, the bounce written only when it is
   not 0, so a view, tour or session without one reads and writes as before (view format 12, tour format
   11, neither released yet). A lens's line takes no bounce. `--element` says the range; a tour refuses one
   out of it; a view's is held to it. Tours glide it with the strength.
5. **The interface:** a Bounce row under each mirror's Strength (none under a lens), and the help.
6. **Checks.** Core (3): a line mirror's rest by hand at bounce 0, 1, −0.5, −1 and 3, bounce 0 bit for bit
   as before, a ray along the bowl's axis back twice as far at 1, held values, the key; no seams for four
   arrangements at softness 0.1, 0.25 and 0.5, nor for a one-way mirror with bounce 2 swept through
   grazing; the difference step from stages and from the record against 512-bit hops for three
   arrangements, sizes 2 to 1e-40, hops aimed at ends. Unit: the text form both ways (a lens's has none),
   a tour gliding it. Card (RTX 3080, `--optruth`): a parabola at bounce 1, every steady pixel right at 1e10x
   (59 of 59) and 1e20x (43 of 43); a line at bounce 2, 12 of 12 and 52 of 52; their 1e30x grids came out
   uniform, so they say nothing. The UI walk's `element-*` steps 6 of 6. Looked at: a parabola at bounce
   −1, 0, 1 and 3 (the picture changes smoothly with it) and the panel's rows.

## 19. Step 8: the self-test, a fix it found, and the showcase tour (2026-12-15; the user: "yes")

1. **The self-test `optics`** (`harness/selftest/optics.rs`, 13 checks, in every full run):
   - **Deep pixels are their own orbits:** views on the boundary of the set with their elements (§14's G
     and H, §18's K), drawn by the export's path in df32 at 1e10x and floatexp at 1e30x; a 10×10 grid of
     pixels against each pixel's own orbit at 193 or 259 bits (`Optics::escape_hp`, core, the deep
     reference's own step). Only steady pixels count (the count stays put moved 0.001 px four ways), the
     counts must spread (8 or more distinct), the mode is named and no BLA tree walked; the frame drawn
     without the elements misses some truths. RTX 3080: 38 of 38, 67 of 67, 62 of 62, 25 of 25.
   - **A live chunked walk with mirrors and lenses is its one pass, bit for bit:** the live view's own
     params on the reference it built (df32 1e10x, four one-way elements; floatexp 1e30x, a line back
     only), cut in iteration windows at the one pass's count quintiles and walked by the worker's
     step-bounded passes; and the live one pass against its pixels' own orbits as above (33 of 33, 63
     of 63).
   - **Direct mode is the f64 twin:** each kind, one-way front and back, and a parabola bouncing at 1, at
     0.9x (the hop's own module, §15): every second pixel each way against `Optics::hop` in f64, steady
     pixels only; 99.8% must agree (the RTX 3080: all, 3754 to 3972 a kind), and the element must change
     10 or more.
2. **⛔Found: the live view drew deep frames with elements WRONG past the df32 band.** In floatexp the live
   reference took the masses' BLA tree (`bla_tree_masses_gpu`), whose skips pass straight through every
   element they cross: at 1e30x 7 of 63 steady pixels right, the frame nearly one count. The export's
   frames of the same views were right before the fix too (62 of 62; whether they carried a tree then
   was not recorded), so step 5's card checks (`--render-iter`) could not see it. Fixed where
   every path builds the tree: `build_bla_masses` (core) builds none while an element acts (a unit test:
   a tree for the masses alone, none with a mirror, one again with the mirror at strength 0; sabotaged
   and caught). The live frame then 63 of 63. The series approximation and the renormalized step were
   already off (none with masses).
3. **⛔A trap in the walk check itself:** windows cut from the live params carried the live dispatch's
   step cap (from this frame's price: up to 93 plain steps a step with the elements, caps of 91 and
   186), so floatexp pixels paused short of a window's end and the next window, starting past them,
   left them as stale: every pixel then read as inside. The live view's floatexp walk is step-bounded
   and never cut in windows as well; the check clears the cap for its windows (the worker's walk keeps
   its own). The masses' walk check does not clear it: its view's cap is 0 today.
4. **⛔`parse_bf` reads a short decimal at 64 bits:** "-0.1" is 1e-20 off the decimal at that precision,
   another place at 1e30x (the masses' check says so too). Every center here reads at 320 bits.
5. **The showcase tour** (`tours/optics-showcase.toml`, format 11, 166 s, six chapters): a line mirror
   turned up from nothing and swung into a wall; an arc bending; a parabola, its focus drawn in; a lens
   whose power glides through none into a spreading one; the wall from both sides, its back, its front;
   the parabola's bounce from 0 to 3 to −1; four one-way elements softened, then hard; one orbit drawn
   step by step bouncing along a short mirror (the plain orbit in gray), the mirror then weakened to
   nothing; a Julia set through a lens; a dive to 1e20x on the boundary the parabola makes from its back
   (§14's view J, right against the truth at 1e10x and 1e20x). Markers throughout. Looked at in two
   previews (480×270, 2 frames a second). ⛔Found by looking: a dive into §14's view H was streaks and
   noise (most of its pixels are chaos: 23 to 38 of 100 steady), and a dive that panned from the overview
   while zooming crossed the set's black inside for 12 s; the dive is centered on its target from the
   start. The full-size render waits for the user.
6. **The gate** (at `1902ae23`): the full self-test 923 of 923 (the 13 new among them) and the goldens
   37 of 37 on the RTX 3080; the full UI walk 299 steps, 294 pass, the 5 standing warnings, 0 fail, on the
   RTX 3080 and on the RTX 3070; the 41 gate renders without elements as main draws them; `--gputest`
   exactly the 3080's 52 declared lines (main's beta.3 shows the 3 drifted `rebase_df32` lines on
   record); unit tests 2970. PLUTO (dev.82): the RTX 3070 the group 13 of 13 four times and the walk's
   `element` steps 6 of 6 twice; the RX 6800 XT 13 of 13 twice (the same counts: its floatexp frame
   escapes a few pixels differently, 22554 against 22540, and still walks bit for bit) and 6 of 6.
   ⛔Cold first runs: the self-test's first run here flagged one possible hang (a 63 s compile on the
   frame loop's thread) and the 3070's first walk failed the `method-sheet` pair (no cell calculated
   during a 60 s compile: the flake on record for a first walk on new shader text,
   `local/uitest-flakes/2026-11-24-method-sheet-first-walk-on-new-shader`); both reruns warm passed, log
   checks too. PLUTO's 3070 likewise (an 83 s compile) on its first run only.
