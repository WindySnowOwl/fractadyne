# Mirrors and lenses: elements that turn the orbits crossing them (plan)

The user (2026-12-14): "for the next round, let's look at adding reflectors (line segments, parabolas, arcs,
etc) and lenses which interact with orbits that cross them." After a CPU prototype
(`local/research_notes/Fractal coloring methods/prototype/optics/`: `optics.py`, `sheet1.png` to `sheet3.png`,
`seams.py`, `deep.py`), "yes to all" of the three proposals in §8. For the round after 0.4.0-beta.3. The sibling of
the masses (`design/masses.md`): both are things placed on the plane that act on every orbit.

## 1. What it is

Each step takes z to w = f(z, c), with the masses' pull in it if there are any. Read that hop as a straight ray
from z to w. Where it first meets an element, at q, the rest of the hop, r = w − q, is turned, and the hop goes on
from q. It can meet several elements, or one twice, up to four meetings a hop.

| Element     | What it does to r                                                                                                      | In the prototype                                              |
| ----------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Line mirror | r' = u²·conj(r), u the mirror's unit direction; both sides reflect                                                     | a mirrored, broken-up copy of the set behind it               |
| Arc         | the same, u the arc's tangent at q                                                                                     | focuses; nearly closed, it traps the orbits: almost all black |
| Parabola    | the same, u the parabola's tangent at q                                                                                | the best of the mirrors: long bands, symmetric about its axis |
| Thin lens   | the ray's slope against the lens's axis changes by −h/f, h how far from the middle it passed; the hop keeps its length | bulbs swell or stretch behind it; striking in Julia sets      |
| Strength k  | r + k (r' − r): 0 is no element, 1 the whole                                                                           | 0.3 already shows clearly                                     |
| Softness σ  | k fades in over the first σ of the hop before the meeting, and out over σ/2 of the element's length at each end        | σ = 0.25 closes the seams and keeps the detail                |

**The shadow.** The Mandelbrot picture's first hop goes from 0 to c, so an element changes everything behind it as
seen from 0, a wedge with its point at 0. Later hops add smaller, curved copies of that wedge.

**The other reading, not taken:** look only at where a hop lands, and move what lands behind a mirror to its front.
That is a fold, as Burning Ship's absolute values are. It has no notion of crossing, so lenses have no place in it.

## 2. Softness, and why it is the default

A hard element cuts the plane twice: a hop that starts just past it and one that starts just before it end far
apart, and so do hops just inside and just outside one of its ends. Every later step spreads those cuts. The fade
closes both, because at a cut the effect is now zero on both sides.

Measured (`seams.py`: 200 random short paths of hops a case, every jump halved 36 times to tell a jump from a steep
place):

| Case                      | Hard     | σ = 0.25, up to 4 meetings | σ = 0.5, up to 4 meetings | σ = 0.25, 1 meeting |
| ------------------------- | -------- | -------------------------- | ------------------------- | ------------------- |
| Line mirror               | 27 seams | 0                          | 0                         | 0                   |
| Parabola                  | 34       | 0                          | 0                         | 1                   |
| Arc                       | 36       | 0                          | 1                         | 5                   |
| Lens                      | 28       | 0                          | 0                         | 0                   |
| Two parallel line mirrors | 60       | 0                          | 0                         | 8                   |
| Lens and line mirror      | 38       | 0                          | 1                         | 4                   |

The last column says the cap on meetings is a cut of its own: the last allowed meeting has to fade too (step 1).

## 3. Deep zoom

`deep.py` runs one reference orbit in 70-digit arithmetic and every other pixel as a double-precision difference
from it, and compares each with its own 70-digit orbit. 81 pixels a view, σ = 0.5:

| View                                             | Depth                  | Agree (count within 0.01)                                             |
| ------------------------------------------------ | ---------------------- | --------------------------------------------------------------------- |
| Line mirror, on the set's edge                   | 1e10, 1e20, 1e30, 1e45 | 77, 71, 77 and 70 of 81                                               |
| The same: the pixels that disagree               |                        | all of them change in the truth too when moved by 1e-13 of the view   |
| Lens, on the set's edge                          | 1e10, 1e20             | 81 of 81, twice                                                       |
| Lens 1e30 and 1e45, lens + mirror, the soft seam |                        | 81 of 81, but every pixel had one count: no evidence                  |
| Hard line mirror, on its seam                    | 1e10, 1e20, 1e30       | 81 of 81, with both sides smooth: no evidence about detail across one |

So the method works for line elements. The rules it needs:

1. **Nothing is worked out as a difference of two full values.** With D = d × u, the place along the hop is
   t = ((a − z) × u) / D and its difference dt = (dN − t dD) / (D + dD); the same for the place along the element,
   and the fade's difference is factored.
2. **What a pixel's ray meets is decided once a ray.** Decided again after the reference alone has moved, its
   differences are of order 1 and a near miss blurs: 43 of 81 pixels until this was fixed.
3. **When the pixel and the reference meet different elements,** the one whose meeting weighs least takes it alone.
   With softness that weight is tiny there, so the difference stays small. With a hard edge it does not: the
   difference becomes as large as the hop, and what distinguished the pixels on that side is below the last digit
   kept. So hard edges are expected to lose detail past about 1e13x where a seam crosses the view (§8).
4. **The series approximation is off,** as with the masses. **BLA:** first none, and the speed measured. If it is
   needed: a skipped run of steps is valid only while the pixel's ray meets what the reference's meets, which
   bounds its radius by the reference's clearance from every element and end.

Open, and first in §5: arcs and parabolas (their t comes from a square root, whose difference is
dx / (√(x + dx) + √x)); df32 and floatexp instead of double; and whether t and s of the reference must be stored at
every step, or can be worked out again from the rounded orbit. With softness an error e in t near a cut changes the
result by about e², so they may not have to be.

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

| Step | What                                                                                                                                                                                   |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Finish the evidence in the prototype: arcs and parabolas at depth; df32; the last meeting's fade; a hard seam with detail on both sides; ranges and defaults; which views show it best |
| 2    | Core: the elements, the f64 CPU twin, the high-precision reference step, the difference step                                                                                           |
| 3    | GPU direct and df32 under their own switch; frames without elements bit for bit; the cost measured and priced                                                                          |
| 4    | Deep: the difference step in df32 and floatexp; its speed measured; BLA only if it is needed                                                                                           |
| 5    | Plumbing: view files, tours (places, strength, softness and focal length glide), the session, the command line, keys                                                                   |
| 6    | The interface: one list with the masses, handles to drag (ends, middle, the curve's bulge), markers live and in tours, Help in 15 languages                                            |
| 7    | The orbit overlay's corners                                                                                                                                                            |
| 8    | A showcase tour; the gate (self-test, both of PLUTO's cards, the walk)                                                                                                                 |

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

1. **Speed.** Up to four meetings with every element tested each time, in every step of every pixel.
2. **Speckle.** Between 5% and 14% of the mirror views' pixels in §3 were chaotic: their exact value changes with
   a move of 1e-13 of the view. That is the picture, not an error; supersampling averages it.
3. **Trapped orbits.** Mirrors that enclose 0 turn most of the picture black and make it dear, as every pixel runs to
   the limit. The defaults stay open, and the panel can say so.

## 8. The user's answers (2026-12-14: "yes to all")

| Question                        | Answer                                                                                           |
| ------------------------------- | ------------------------------------------------------------------------------------------------ |
| Which elements first?           | the line mirror, the arc, the parabola and the thin lens; glass that bends at each surface later |
| Should hard edges be available? | soft by default, hard at softness 0, possibly limited in depth                                   |
| Together with the masses?       | yes: one list, the same dragging, tours and markers; the masses bend the hop first               |

## 9. Related work

From general knowledge, not looked up: folding the plane at lines is how Burning Ship and the Mandelbox are made,
and both look only at where a point lands (§1's other reading). No search has been made yet for maps that act on a
hop's path; one belongs in step 1, before anything is said in public about the idea's novelty.
