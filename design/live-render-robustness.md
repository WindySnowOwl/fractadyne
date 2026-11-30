# Live-render robustness — architecture and instrumentation

Status: **analysis + strategy, nothing implemented.** Written 2026-09-22 against `main` =
`4e86e0e`, workspace version v0.2.41-beta.112. That is five commits past `bb27d5a` — the
budget-blind instrumentation merge that shipped as beta.112 — and all five are bench-kit / Imagina
palette work that does not touch the live path. Every line number below was taken from `4e86e0e`.

The brief this answers: *we want to develop a more robust architecture and add instrumentation to
help diagnose and validate issues and fixes.* Sections 5 and 6 are the answer; sections 2 and 3 are
the evidence that the answer is the right shape; sections 7 to 10 are how it gets built and how we
find out if it worked.

Evidence base: 201 merged incidents across the release notes and the post-mortem notes, 59 findings
each upheld by two independent adversarial reads of the tree, and eleven subsystem maps. Every code
claim below carries a `path:line` or a symbol that exists on `main` today. Where the only evidence
is a memory note rather than code, the sentence says **not verified**.

One sentence of thesis, so the rest can be read against it:

> The live path does not fail because its controllers are wrong. It fails because no single
> component owns a price, a frame's identity, or the record of what was decided — so a number
> learned by one loop is consumed by four others as a denominator, a gate and an actuator switch,
> and when it goes wrong nothing on disk can say so.

---

## 1. Scope

### In scope

Everything that puts a frame on the screen while the view is, or may be, moving — and the
controllers behind it.

| path | entry points |
|---|---|
| Manual zoom | Space glide (`central.rs:1058-1087`, `central.rs:98-156`), wheel `zoom_at` with no per-frame bound (`central.rs:1032-1056`, `main.rs:8375-8380`), Shift box and right-drag `zoom_to_rect` (`central.rs:972-1017`, `1089-1110`) |
| Pan | left-drag `pan_pixels` 1:1 (`central.rs:1026-1030`, `main.rs:8371-8373`), minimap drag/wheel (`central.rs:726-738`) |
| Click-to-zoom | `click_zoom_at` / `_view` 2–100× (`main.rs:7652-7670`, `main.rs:8326-8352`) |
| Keyboard | Home glide `home_lerp` (`main.rs:7889-7953`), Backspace/Ctrl+Z `apply_snapshot`, Esc, `M`, `A` (`main.rs:14237-14300`) |
| Tour playback | `advance_playback_core` → `set_center_log2mag` per tick (`scripting.rs:3631-3700`, `3785-3800`) |
| Autopilot | `autopilot_step` (`autopilot.rs:410-620`) in Speed, Quality and Misiurewicz-target modes; `autopilot_zoom` / `autopilot_pan` (`autopilot.rs:620-650`) |
| Dual view | the same path at `view_id 1`, own `ViewResources`, own `settle_t[1]`, shared `tile_turn` (`central.rs:84-260`, `main.rs:8178`) |

and, for all of them, the controllers: frame cost (`render.rs:4615-5300`, `9015-9700`), the
iteration ask (`render.rs:4051-4614`), the reference lifecycle (`render.rs:1341-1700`, `621-1003`),
motion presentation (`render.rs:5301-5427`, `6180-6440`, gpu `lib.rs:1921-2540`), color
normalization on the live path, and the harnesses that grade any of it.

### Out of scope

- **Content correctness past 1.6e15×** (U37). Exact-image verification stops there, and past it
  every check either shares the live path's ask or switches off the machinery under test — the F3
  corpus pins `series_approx = false` and `glitch_correct = false`. Closing that means authoring
  deep goldens and a corrector gate; it is a multi-week project with a different shape and deserves
  its own document.
- **The offline `--render` / export path**, except where it shares the live admission gate
  (§5.1) and except for the concurrent-export aggregate case (MEM-37), which is named as a
  regime with no controlled reproduction and is deliberately not scheduled.
- **Issue #2** (monitor-drag growth, upstream) and the renderer's arithmetic, the shader and the
  bignum layer. Byte-identity on the corpus is a *constraint* on every commit here, not a subject.
- **New UI**, beyond the single quarantine notice §5.7 requires.
- **Closing issue #1.** Nothing in this document is a reproduction. The claim is that it makes one
  obtainable and the next field capture decisive.

---

## 2. What has gone wrong

### 2.1 By class

201 incidents, each filed under exactly one class. "Found by" is derived from the catalog's
detection column per class, not from a per-incident field, so read it as the dominant route rather
than a count.

| class | n | open | found mostly by | example |
|---|---|---|---|---|
| cost-model-blind | 15 | **yes** | field crash reports, `--zoomtest` | CL-1 (2026-09-21, RX 6800 XT lost the device at 1.76e6×, budget frozen at 1.515e11 through 20 slow frames) |
| measurement never arrives ⇒ a bootstrap constant binds | 7 | **yes** | measurement on affected hardware | CL-125 (a 1445×1134 panel rendered 504×396 permanently, since beta.40) |
| stale or misattributed measurement | 7 | no | user report, then trace | CL-126, CL-85–88 (readbacks land 2–3 frames late) |
| unbounded or oversized dispatch | 9 | no (CL-165 residual) | user report, `--motiontest` | CL-95 (Home from depth reset the graphics card) |
| guard scope / capability-gating hole | 9 | no | user report | CL-83 (every view past 1e308× blank, live four days) |
| coarse or unsatisfiable identity key | 6 | mechanism closed; CL-29 **open-and-unreproduced** | user report | CL-29 (a translucent copy of another location after a small pan) |
| normalization source & wrong statistic | 13 | no | user report | CL-15 (every color swelling and shrinking ~2.5×/s) |
| iteration starvation / misjudged interior | 11 | **yes** | screen recording, field log | CL-13 (36% of a dive's length blank), MEM-61 (motion `[0,step]` false, **not fixed**) |
| reference lifecycle | 16 | no; MEM-71 standing | validation script, trace | CL-102 (100% black at 2e82× after a pan) |
| presentation ≠ render | 10 | **yes** | screen recording | CL-3 (one frame in three a flat color during a dive) |
| UI reflow feeding back into the render | 3 | no | user report | CL-17 / CL-69 / CL-115 — the same loop three times |
| main-thread blocking & unbounded aggregate | 5 | **yes** | user report, crash reconstruction | MEM-38 (~1 fps grind, no device loss, no watchdog line), MEM-37 |
| numeric representation limit | 8 | mechanism closed; CL-108 **open** (workaround) | user report, code reading | CL-108 (df32 running at f32 for the product's whole history) |
| perturbation & formula correctness | 5 | no | user-visible | CL-141 (a deep exterior as distorted tiling) |
| steering & search logic | 9 | no | user's own dive + screen recording | CL-10 (aim slid off the edge at 4× speed) |
| verification-harness defect / gate blind spot | 16 | **yes** | self-review | CL-52 (an export-aspect check passed against the defect it was written for, twice over) |
| retracted or refuted diagnosis | 6 | n/a | measurement | CL-2 (atomic contention on the escaped counter: Δ=0 ms, pixel-identical) |
| driver / GPU fast path / upstream | 5 | **yes** | new harness's first run | CL-77 then CL-39 (a ~200× cliff at odd height, then at odd width) |
| actuator & retreat blind spots | 4 | **yes** | field log | MEM-38 (the guard logged on every pass and backed nothing out) |
| composition defect | 3 | no | `--zoomtest` | CL-28 (`model.min(measured)` latched 9% of the pixels for a whole dive) |
| path divergence | 3 | no | the user walking the feature list | MEM-63, MEM-64 |
| crash & report invisibility / recovery | 5 | CL-168 open | field | CL-168 (one `0xc0000005` with no report) |
| silent default / unread value | 2 | no | user report | CL-124 (10,000,000 iterations rendered as ~82,000) |
| heuristic tuned in one direction or at one depth | 3 | no | later audit | MEM-73 (a derate calibrated while a data bug was live) |
| open / unexplained | 2 | **yes** | user report, harness | CL-163 (issue #3, dual-view Julia), CL-165 |
| file, format & session contract | 4 | no | a shipped-file sweep | CL-50 (coordinates silently dropped for 52 releases) |
| coloring quality & mapping | 4 | CL-167 = ceiling | user report | CL-167 (speckle with one clean central diamond) |
| miscellaneous | 11 | no | mixed | — |

**Nine** classes remain open — the nine bolded **yes** above. Of those nine, **five have no check on
`main` that could go red**: cost-model-blind, iteration starvation, main-thread blocking /
aggregate, actuator blind spots, and open/unexplained; the other four (measurement never arrives,
presentation ≠ render, verification-harness defect, driver / GPU fast path) are covered only
partially, by a model or in one regime. The count is nine, not the eight that
`findings-verifiability.md`'s summary paragraph states: that paragraph miscounts against its own
table, where "five with no red check" plus four "partial" rows is nine. Recorded here so the next
reader does not re-derive it.

### 2.2 The observations that matter

**Who found them.** Roughly two thirds of the 201 rows were found by a user report or by the
maintainer's own dogfooding, not by a gate. The gates that did find things are almost all live-path
harnesses built *after* an incident: `--livetest` (CL-134, CL-112), `--motiontest` (CL-95, CL-165),
`--zoomtest` (CL-23, CL-28), `--uitest` (CL-106, CL-161, CL-166, CL-167), `--gputest` (CL-108),
`--divetest` (CL-33), `--deviceloss-repro` (CL-38, CL-39). CL-134's own note explains the shape of
the whole catalog: *goldens are offline export renders, so none of them can see a live-path bug.*

**Screen recordings are a distinct instrument.** CL-3/4/5/6, CL-7, CL-11 and CL-13 were all
diagnosed from a recording lined up against the log, which is why `--show-timestamp` exists. A
per-eval replay at 0.35 s cannot see a 0.4 s transient.

**How long defects lived.** CL-50, coordinates silently dropped, 52 releases. CL-108, df32 running
at f32, the entire history of the product, found on the first run of a new harness. CL-125, a panel
permanently at 504×396, since beta.40. CL-83, every view past 1e308× blank, four days across a
release. Two of these were invisible precisely because nothing was asking.

**What recurred.** Six shapes, across years:

1. Iteration starvation read as "black view" — CL-151 (0.1.0) → CL-13 (beta.109), eleven months
   apart, same subsystem, because the earlier fix addressed the cap and not the measurement that
   sizes it.
2. UI reflow → canvas resize → render restart — CL-69, CL-115, CL-17. Each fixed for its specific
   element; the structural rule arrived only after the third.
3. Buffer-dimension parity costing ~200× — CL-77 (odd height) then CL-39 (odd width). The width
   twin survived two months because nobody swept the other axis.
4. Normalization from unrepresentative data — nine incidents, beta.8 → beta.109.
5. A measurement paired with the wrong subject — CL-126, CL-85, CL-87, CL-88, CL-59, and still
   unresolved in CL-1.
6. A gate that cannot go red — CL-52 (twice in one check), CL-67, CL-81, CL-101, CL-150.

**What one fix broke elsewhere.** The record is unusually explicit, and this is the single strongest
argument for the migration discipline in §5.10:

- Chunked refinement, introduced for device-loss safety, immediately broke color: CL-90 and CL-88
  exist only because the palette window now saw pieces instead of frames, and CL-89 (black screen,
  no spinner) because the spinner's idle-gap detector was tuned for the old repaint cadence.
- CL-114: "Prefer detail while zooming" stage A froze every moving frame, disabling the refresh
  cadence and making a long dive worse than the toggle off.
- CL-113 → CL-112: the beta.79 explicit-cost regime collapsed the grand tour's deep holds to 16×16
  one release later; the same-day attempt to fix that rendered spar holds 100% black and was
  reverted.
- CL-3: the motion-resolution ladder — itself a smoothness fix — is what made the
  snapshot-after-clear bug fire. The snapshot was only ever black when the resolution had just
  changed.
- CL-102 supersedes CL-104: beta.97's "skip the futile BLA rebuild" was treating a symptom of a
  truncation fixed in beta.98, and it cost the descent its up-to-date approximation tables.
- CL-141: "BLA subsumes SA" was reasoning rather than measurement.

---

## 3. Why

The 59 verified findings group into eight themes. Severity is the verified severity; the failure
scenario is one line each; the finding ids are the anchor into Appendix B.

### 3.1 Controller blindness and one-sidedness — critical, UNRESOLVED

`fe_budget[v]` is four things at once (U10): the quantity being learned; the denominator of the rule
deciding which readings may update it (`PRICE_REPRESENTATIVE_FRAC` 0.7, `render.rs:9339-9341`); the
denominator of the motion-jam backlog threshold, with the same 0.7 duplicated as a bare literal at
`render.rs:9409` rather than read from the constant at `render.rs:9299`; and the gate deciding
whether a frame is chunked at all (`chunk_over`, `render.rs:6932-6978`). All four fail together and
in the same direction. The duplication is not an oversight — `motion_jam_counts`' own doc
(`render.rs:9404-9407`, read this pass) says the threshold is *"deliberately the SAME
representativeness threshold `budget_step` uses to accept a reading, so 'counts as backlog' and
'would move the budget' are one definition"*. The intent is one definition; the code has two copies
of it, and that is the whole shape of this theme.

The failure is one-sided. When the budget is too small the frame is shrunk or chunked, which is
safe. When it is too large, `chunk_over` says "this fits in one dispatch" — and because the
resolution shrink (`&& !chunk_over`, `render.rs:7012`) and the settle tiles (`&& !chunk_over`,
`render.rs:7120`) are both suppressed by it, all three bounds stand down in the same instant
(U1, U22). The supersample caps are not an independent bound either: `max_ss` / `max_ss_tdr`
(`render.rs:7023-7035`) are denominated in the same budget and floor at 1, and the in-code comment
says so outright — it "floors at ss=1 and could never bound the ss=1 frame that lost the device
anyway".

The wall-clock path that exists to catch this is defeated three separate ways:

- any arriving reading of any age clears the probe before it can price (U2: `main.rs:14206-14214`
  against `render.rs:8005-8023`);
- five non-dispatching frames set `present_throttle >= 5`, which freezes wall pricing
  (`main.rs:13795-13796`), blocks the starvation latch (`main.rs:14181`) and vetoes the lethal shed
  through `!throttled` (`render.rs:9263-9265`) — and the price-serialized hold *manufactures* exactly
  those frames (U11, U12). `present_throttle_step`'s own doc states the premise being violated:
  "a genuinely busy queue cannot produce them" (`render.rs:9561-9562`, read this pass);
- the 1000 ms wgpu `FRAME_TIMEOUT_MS` right-censors the interval, so a 3 s overrun and a 1.05 s
  overrun price identically.

Alongside these: `mode_rate` is a session-long running minimum fed by every kind of dispatch,
feeding three floors, with no recovery (U23); the motion pacer's wall LIFT is unbounded and
kind-blind (U40); the steering loop's cadence is silently rescaled by the cost loop's failures
(U53); the budget-blind tripwire is reset by a budget moving in the *wrong* direction and reports
one view's state for both panels (U15).

*Failure scenario.* The budget converges at a benign per-step rate, the location turns 10–70× hotter
per nominal step, and the frame is now 4× the real budget while reading 0.27× the nominal one.
Chunking, tiling and the shrink are all off at the same instant, by the same number. One submission,
device lost.

**UNRESOLVED.** U9 lists five candidate mechanisms for the 2026-09-21 stall and the code that would
discriminate them: (a) timestamps never armed; (b) armed on the wrong dispatch; (c) the bracket does
not cover the work; (d) the cost is outside the timed pass; (e) readings arrived and could not move
the budget. Beta.112's 24-entry ring can separate three of them. Mechanism (d) is unmeasurable by
construction — `fs_resolve` carries `timestamp_writes: None` (gpu `lib.rs:2367`, read this pass), as
do the seed, `hold_copy`, `accum_color` and `accum_fold` passes. No reaction has shipped, and none
should ship on a mechanism argument.

### 3.2 The picture and the provenance gap — critical to medium

The content guard shipped in beta.110 is wired to two consumers (pin adoption, hold snapshot) out of
five presenters. The other three — the reuse-hold reprojection, the settled compose gate, the
cold-start live fallback — are outside it entirely (U20, U42, U45). On the two it *is* wired to, it
can be short-circuited by a completeness test: `live_verified()` short-circuits on `live_complete`
with `||` before it ever looks at an escaped count, so the predicate that actually runs for the
settled path is "did this render finish its ask?" — and an all-interior frame is a verified picture
(U19).

The signal that would answer the other half of the question — *and is it a picture of this view?* —
already exists. The GPU stamps every texture with `view_stamp = pos_sig` and reports `content_stamp`
/ `content_foreign`, and that signal has exactly two consumers tree-wide: `drive_accumulation`
(`main.rs:13362-13364`) and `seed_allowed` (gpu `lib.rs:1079`). So the present path verifies content
but not provenance, and the accumulation path verifies provenance but not content (U42) — the
MEM-77 shape, a guard that passes noise and passes the wrong view, reproduced inside the app.
`ContentTrack::hold_verified` is written on three paths and read only inside three `format!` calls
(`render.rs:4322`, `5878`, `7730`) (U59); the GPU display gate is `self.display_hold &&
view.hold.is_some()` (gpu `lib.rs:2077`) with no content and no provenance term.

Two more in the same family: a held or reprojected frame is re-colored every frame under the
*current* normalization map, so under the log map every pixel below `norm_lo` collapses to one
color (U43); and the converged SSAA average is presented under a color signature that omits the
window actually mapped (U58).

*Failure scenario.* A hold snapshot is taken from a texture that was cleared for a resize, and
nothing anywhere asks whether it contains pixels. This is CL-3 exactly, and the beta.110 fix closed
the ordering, not the question.

### 3.3 Walk-signature ownership and frame identity — high

Resolution is part of the walk signature, so changing it discards the iteration cursor and that
frame restarts however far it could have walked. Three independent writers set it — `res_scale`,
`motion_res` and `visible_res` — and `build_params` reaches them through staged mutation of
`&mut self` over ~120 `Perf` fields across five stages (`render.rs:5890-8004`, plus `bp_frame_budget`
4051, `bp_chunk_tiling` 4615, `bp_present_gate` 5301, `bp_finish_params` 5428).

The costs are visible throughout: `fe_dispatch_frame` is stamped at four sites (`render.rs:5174`,
`5291`, `5629`, `7132`) and actively rewound eight frames at a fifth (`render.rs:5843-5844`), which
is the mechanism behind the present-throttle misclassification (U11); the moving frame's resolution
is decided by the palette normalization window (U24, `render.rs:6412`), which is a guess reading a
value downstream of what it sizes; view 1's moving resolution is a view-0 quantity that view 1 can
never move (U56, `main.rs:1547`); and `hold_scale_floor(jumped)` itself is a clean pure function taking the
flag (`render.rs:8863`, whose doc says "One definition, three callers"), but all three callers infer
the flag the same wrong way — `hold_scale_floor(self.pointer.zoom_vel.abs() < 1.0e-9)` at
`render.rs:7579`, `7745` and `7776` — so every autopilot dive and every wheel zoom takes the JUMP
branch (`autopilot_zoom`, `autopilot.rs:632`, never writes `zoom_vel`), while `--motiontest` sets
`zoom_vel = 2.5` (`motiontest.rs:191`) and exercises the other one (U39). Cross-frame numeric state
is reset on the wrong event or never
(U51): a session-lifetime running minimum, a boost that outlives its view, and an identity key
written but never read.

*Failure scenario.* A motion rung changes, the walk sig changes, the cursor is discarded, the frame
is blank — and every per-pass metric improves while the screen goes from 8% blank to 36%.

### 3.4 Reference fitness — critical

`try_reuse_reference` applies exactly one test — build precision ≥ view precision AND per-axis drift
≤ `REUSE_MAX_DRIFT` (`render.rs:621-634`, `944-946`) — and `needs_quality`'s length term is gated on
`partial` (`render.rs:7341-7344`), so a complete (escaped) orbit is never compared with the ask
again (U6). At 4,627 iterations against a 655-sample orbit that is about seven wraps per pixel and
25–33 M rebases per frame with `bla_skip = 0` (the 2026-09-21 field manifest — **not verified in
code**, it is a memory note plus a crash artifact), and nothing in the ask, the nominal step price
or `chunk_over` carries a rebase term.

Three more, all structural: the reuse gate's precision comparand is the *view* precision while a
fresh build runs at `inp.precision + REF_PREC_HEADROOM` (+128 bits, `render.rs:764`,
`tunables.rs:796`), so a reused orbit can sit up to 128 bits below what the picker's cliff rescue
would use, with no rescue on the reuse path at all (U13). The disk cache's `find` ranks candidates
by `orbit_len` alone and never reads the header fields — `partial`, `iter`, `req_prec` — that it
already stores (U25, `refcache_persist.rs:249-283`, `orbit_blob.rs:25, 78`). The series
approximation has no validity re-check while its twin the BLA has one every frame
(U41, `render.rs:7870`); in mode 0 nothing at all watches reference staleness. And `install_collapse`
(`render.rs:9288-9290`) is transition-only, so a reference unfit from its first install, or an ask
that grows with no install, never derates (U50).

`design/reference-lifecycle.md:250-253` defers the incumbent/challenger fitness rule "until a real
pinned-unfit case is observed". That condition has been met.

*Failure scenario.* A reference escapes short, the ask grows past it by a factor of seven, every
pixel rebases repeatedly, the nominal step count does not change at all, and the frame is 10–70×
more expensive than the number the controller is steering on.

### 3.5 The iteration ask versus the reference — high

The iteration ask has no always-on per-frame record, and the two always-on artifacts that describe
it are stamped at different points and disagree in the one open field incident: the LIVE manifest
reads `iter=4627` while the crash view `.fdn` reads `max_iter=25000 auto_iter=1`, same crash, same
second (U28). The only directly measured cost multiplier in the app — `CTR_REBASE` and
`CTR_BLA_SKIP`, which come back every readback into `work_sink` (`render.rs:5685`) — is consumed at
exactly three print-only sites (`main.rs:13780-13787`, `14743-14744`, `14768`) and steers nothing
(U17). Iteration starvation is invisible to the gates by construction: `--livetest`'s contract is
"the same view at the same iteration budget" (`livetest.rs:15-16`), so a view starved by its ask
matches a starved oracle and passes, and **no harness** reads `capped_frac` or `iter_exhausted`
(U34). The app itself does: `Perf::view_resolved` branches on both (`render.rs:3773`, `3779`) and
`limit_status` turns them into the user-facing "iter capped" message (`ui/menus.rs:1404`, `1409`),
red-gated by `limit_status_matches_measured_regimes` (`ui/menus.rs:1819`). Both read this pass. That
is good news for §7.8: the fields exist, are maintained, and already have one red-capable test, so
putting them into a harness verdict is cheaper than building the measurement. With auto-iterations
on, the autopilot cannot even *name* starvation, because both witnesses in `dead_end_message`
require auto off (U27).

MEM-61 is open: a motion chunk's `[0, step]` contract is false wherever the view's first escape
exceeds `step`, and the user confirmed two separate bugs. **Not verified in code this pass.**

### 3.6 Settings that persist harm — high

Learned controller state (`fe_budget`, `mode_rate`, `motion_res`) is not persisted or logged at
shutdown, so a relaunched process cannot know what the previous one learned. What *is* persisted is
the ask: the session saves `max_iter`, so a relaunch re-grinds, and `crash-view-1789960937-0.fdn`
records `max_iter=25000 auto_iter=1`, so loading the crash view recreates the lethal ask (U18). The
relaunch resets only the view (`main.rs:6184-6190`).

*Failure scenario.* The app dies in a grind; the user reopens it; it walks straight back into the
grind. Observed twice.

### 3.7 Actuator reachability — critical

A guard can be perfectly correct, fire on time, and change nothing.

- A chunk pass is priced `spx * ss^2 * (end - real_lo)` (`render.rs:5165-5174`), a pure function of
  the iteration window. Its real cost is not: every pass clears and stores 3–4 full-size
  `Rgba32Float` attachments and runs a full-frame `fs_resolve` that is invisible to the only cost
  signal the controller has (gpu `lib.rs:2367`). The project has measured this twice and filed it as
  unexplained — the chunk-sweep parity axis, and `1440×1102 = 4.5 ms/pass` against
  `1441×1102 = 948 ms/pass`, quoted verbatim in `make_state_textures` (gpu `lib.rs:1204-1231`). That
  is why the retreat to the 256-iteration floor did not save the device: the floor's nominal price
  is four orders below the fixed term (U4).
- `chunk_ok` / `chunk_fe_ok` are set once, at `frame_idx == 0`, only if `frame.wgpu_render_state()`
  is `Some`, defaulting to `false` (`main.rs:1918-1919`, `14110-14137`). There is no retry, and no
  log line states the verdict — the adapter line logs the capability *inputs* and never whether
  chunking is available (`main.rs:14121-14136`, read this pass) (U1).
- `PIN_COMPLETION_TIMEOUT_US` = 170 ms (`tunables.rs:647`) is a latency timeout used as a
  "the callback machine is not running" escape, so on hardware whose frames legitimately run
  200–1027 ms it opens the pin serialization gate on every single frame (U3, U47).
- The autopilot steering probe calls `render_iter` synchronously inside `autopilot_step`
  (`autopilot.rs:676`, called at `:532`) — one `fs_iterate` pass at `req.max_iter` with no chunking,
  no budget and no TDR sizing, on the UI thread (U38). Read this pass, the probe is *size*-bounded:
  `autopilot.rs:658-664` clamps it to at most 128×128 at `ss = 1` (≤ 16,384 px) and its comment
  records that it deliberately borrows the live view's resident reference rather than building a
  full-appetite one on this thread. At the field ask of 4,627 that is ~7.6e7 nominal steps against a
  budget of 1.5e11, so this dispatch is not the load. What is unbounded is the **aggregate**: nothing
  anywhere bounds in-flight GPU work across the live path, the probe and an export together, and
  nothing accounts for the probe's submission in any budget at all.
- The lethal shed and the always-on in-flight lethal-band line are gated off for the whole of
  unpinned motion (`render.rs:4721`) (U49), and `wall_clock_budget_tick` zeroes the motion-jam
  backlog that only real completions are supposed to retire (`main.rs:13833-13835`) (U46).

### 3.8 Harness blindness — high

This theme is why the others survived.

- No harness can produce the regime that has killed every device. `--torture`'s ladder header says
  so explicitly (`torture.rs:211-217`), and the one instrument that could —
  `FRACTADYNE_BLA_DROP_FRAMES` — is armed only inside the mode-switch block
  (`render.rs:6577-6589`), while the 2026-09-21 loss was at a shallow mode-0 view with no mode
  switch (U7).
- `--autodive`, the only gate claiming to test device loss, builds its regime verdict from
  `perf.last_iterate_ms[0]` (`autopilot.rs:1344-1360`, exit at `:1511-1512`) — the exact instrument
  the field failure proved short. The more successfully a run enters the blind regime, the more
  confidently it reports "DID NOT REACH THE REGIME", and `torture::classify` maps that exit to
  `FailAssert` (`torture.rs:647-663`), the same result as a healthy machine that never got hot
  (U8, U16).
- Nothing automated looks at the pixels that reached the screen during motion. `--motiontest`
  computes `blank_walks_total` and prints it without asserting on it (`motiontest.rs:220-223`);
  `--zoomtest` prints "held frame max" (`zoomtest.rs:648`) and exits 0 (`:697`) (U21, U44).
- On the hardware that actually fails, every image and signature comparison is informational by
  construction: `bench_matrix.rs:732` reads `let pass = cur == base || !same_gpu;` (read this pass),
  and the cross-GPU golden tolerance at `selftest.rs:5969-5975` is documented as never a release
  gate. An RX 6800 XT legitimately reaches meanΔ 19.15 against a 24.0 limit (U30).
- Each live harness mirrors or re-implements the loop it grades. `--livetest` keeps its own copy of
  the controller loop (`livetest.rs:355-395`), whose comment records the cost: a build gate was
  added to the app and missed in the copy for one commit, and the livetest then reported 0 drift on
  a path that did not contain the change at all (`livetest.rs:383-392`). A second mirror is drifted
  right now: `profile.rs:748` declares `SETTLE_DELAY = 0.35` against the app's 0.18
  (`tunables.rs:994`) (U52).
- The live gates dive with auto-iter off, at one location, in one mode (U33) — `--autodive` switches
  to an explicit count at `EXPLICIT_FROM_LOG10 = 6.0` (`autopilot.rs:1259`) and the 2026-09-21 loss
  was at log10 6.25, the first quarter-decade after the harness stops using auto-iter.
- Every gap above already has a written plan; none of the three is built, and the one tool that
  counts unbuilt work reports zero, because `release_checklist.py` contains no `planned:` rows at
  all while `checklist_coverage.py:171-172, 233-235` implements that class fully (U36).
- `harness:<flag>` means only that a flag exists in the argument parser
  (`release_checklist.py:657-661`, read this pass), and the Deep-zoom row — which stands for the
  entire device-loss regime — is enforced by exactly that (U35).

---

## 4. Principles

The rules this strategy obeys. Each is the maintainer's own, each carries the incident that taught
it, and every item in §5 and §7 is checked against the list.

| # | rule | why |
|---|---|---|
| P1 | A price is a duration, never a count. | The same nominal count measured 114 ms at one location and 1147 ms at another on the same GPU (MEM-7, MEM-16). |
| P2 | A model seeds; it never bounds a measurement — but the model is what lets a pin finish. | `model.min(measured)` latched 9% of the pixels for a whole dive (MEM-49); removing the bound produced a 50-octave-stale uniform smear (MEM-50). The optimistic path uses `measured.unwrap_or(model)`; the pessimistic path uses `min(all sources)`. These are different questions and must not share a number. |
| P3 | A guess must not read a value downstream of what it sizes. | The adaptive iteration budget (MEM-12); and U24, live today. |
| P4 | A guard that only logs is not an actuator, and "there was nothing to pull" must be a first-class recorded value. | The 2026-09-18 lethal-band grind logged on every pass and backed nothing out (MEM-38). |
| P5 | A dispatch already in flight cannot be recalled. | Every retreat makes the *next* pass smaller; none saves the frame already running (MEM-36). |
| P6 | A check that cannot go red is not a gate, and a check that cannot tell "did not run" from "ran clean" is worse than none. | CL-52; U8's inverted verdict. |
| P7 | A control that cannot express the variable under test is not a control. | Four A/Bs on chunking returned a clean, confident, meaningless zero (MEM-78). |
| P8 | Measure a new gate's engagement rate on a *passing* run before its threshold ships. | `MOTION_UNPRICED_MAX = 2` engaged 1,323 times per autodive inside healthy pipelining (MEM-30). |
| P9 | Every assertion's red must have been observed. | A gate whose red has never been seen is an assertion, not a gate. |
| P10 | Instrument the quantity the predicate tests, and the value the consumer reads. | The trace printed `phase/px 0.000` for a session because it repeated the predicate's own bug (MEM-45); `norm_range` was measured instead of `norm_shown` and the glide read as a no-op for two build cycles (MEM-44). |
| P11 | Measure the screen; three pairs minimum; never judge a motion fix by a per-pass metric. | The screen went 8% → 36% blank while per-pass metrics improved; single runs vary 8–14% (MEM-60). |
| P12 | My replays are milder than the user's live sessions. | Same seed, same location, their motion budget 6× smaller (MEM-61). A gate that cannot enter the regime is not coverage; a gate that cannot *prove* it entered is not a gate. |
| P13 | A probe whose reading another rule discards never terminates — gate the producer on the consumer's predicate, from one constant. | The climb probe on the default home view (MEM-66). |
| P14 | Byte-identity on the corpus for refactors, and watch the test count. | 151 → 149, still "ok", still committed clean (MEM-69). Never compare renders by file hash. |
| P15 | Never close a bug on a mechanism argument without a reproduction — and deleting a guard on a mechanism argument is the mirror image of it. | The flat-gray closure was disproved in one day (MEM-42). |
| P16 | Record first, reproduce second, react third. | Beta.112 shipped instrumentation and deliberately no reaction, because inferring a controller rule from one field log on hardware the dev box cannot reproduce is how a controller gains a rule nobody can explain (MEM-39). |
| P17 | A feature that can decline must say it declined, and a control that is offered and does nothing is worse than one that is absent. | The dual-view click-zoom checkbox; `M` in dual view (MEM-63). |
| P18 | After fixing a long-standing data bug, audit every heuristic tuned while it was live. | Beta.50's derate was calibrated against frozen-length references (MEM-73). |
| P19 | A judge must not run on the thread it judges. | `--soak`'s liveness window was counted inside the per-frame hook, so a wedged UI thread produced **no verdict at all** (MEM-68). |
| P20 | A timeout, a wedge or a missing verdict line is a FAILURE, never a skip and never silence. | A soak that greps only crashes passes a hung app (MEM-68). This is P6's other half: "did not run" must be as loud as "ran red". |

---

## 5. The architecture

Eight structural changes (§5.1–§5.8). Each states what it replaces, what it creates and deletes by
name, which incident classes it closes and why they cannot recur under it, its place in the
migration ladder, and what is lost if it is abandoned half-way. §5.9 says what is deliberately
rejected and how the findings this document does not act on are disposed of; §5.10 is the migration
discipline the whole section depends on.

The shape of all eight is the same: move a property from *review* to *construction*. A rule that the
compiler or the type system enforces cannot be forgotten in the next refactor, which is what
happened to `--livetest`'s controller copy and to the third, fourth and fifth presenters of the
content guard.

### 5.1 One pricing authority, with an un-bypassable wall backstop

**Replaces.** The current arrangement in which `fe_budget[v]` is simultaneously a learned quantity,
two denominators and an actuator switch, and in which three separate mechanisms can switch the
wall-clock backstop off.

**Creates.** `crates/fractadyne-app/src/render/pricing.rs` — a real `pub(crate) mod pricing;` under
`render/`, the same shape as the existing `render/orbit_blob.rs` declared at `render.rs:131`. It
owns every function in the family, moved verbatim: `budget_step` (`render.rs:9323`),
`budget_after_build_gate` (`:9525`), `probe_would_price` (`:9306`), `budget_base` (`:9273`),
`wall_probe_step` (`:8005`), `measurement_starved` (`:9692`, read this pass), `present_throttle_step`
(`:9552`), `wall_shed_now` (`:9263`), `budget_blind` (`:9438`), `motion_jam_counts` (`:9406`),
`chunk_band_license` / `chunk_band_update_with_lane` / `chunk_band_retreat` (`:9046-9270`), plus the
rate latches `record_mode_rate` (`main.rs:1637`) and `record_motion_rate` (`main.rs:1675`) as methods
on a new `Meter` struct holding the fields they already own.

Inside it, three budgets and two verbs.

```
struct Budgets { fe: [u64; 2], wall: [u64; 2], ceiling: u64 }

fn size(view, kind) -> Steps       // optimistic:  measured.unwrap_or(model)
fn admit(view, plan) -> Admission  // pessimistic: min(fe, wall, ceiling)
```

- `fe_budget[v]` learns exactly as it does today.
- `wall_budget[v]` is a second, independent estimator learned only from `last_dt_ms` over frames
  that dispatched, using the max-over-two-frames rule that is written down *and implemented* at
  `main.rs:13798-13815` — by `wall_probe_step` (`render.rs:8005`), which `wall_clock_budget_tick`
  calls at `main.rs:13818-13824` — but which is reachable only through the `wall_fallback` latch,
  because the whole function returns early unless that latch is up (`main.rs:13789`, read this
  pass). The rule is not missing; its reachability is. `wall_budget` runs always, on every frame,
  never latched and never frozen.
- `ceiling` is **not learned**. It is an absolute per-dispatch bound denominated in the thing the
  hardware actually fails on — `px × ss² × window` — seeded per adapter from `--chunk-sweep`
  (§7.3's calibration file, never from a converged budget), and no measurement, confidence rule or
  latch may raise it. It exists because of the failure scenario §3.1 states: on that frame the
  readings *were* representative in steps and recent, and `wall_budget` had seen only fast frames,
  so two learned terms both say yes and the dead-man latch arms on the frame *after* the fatal one.
  P5 is exactly this: a dispatch already in flight cannot be recalled. A `min()` over two learned
  numbers cannot bound a first surprise; a `min()` over *learned, learned, fixed* can.

**And `admit()` is made un-bypassable by the type system, not by review.** `Admission` is a struct
with no public constructor outside `render/pricing.rs`, and every dispatch entry point in
`fractadyne-gpu` takes one as an argument: the live paint path (`add_mandelbrot`, gpu
`lib.rs:2606`), the offscreen family (`export::render_iter` `:2018`, `render_iter_tiled` `:1222`,
`render_iter_gather` `:1617`, `render_iter_chunked` `:2274`, `render_iter_chunked_timed` `:2312`) —
which is the path the autopilot steering probe calls at `autopilot.rs:676` and the export path §1
says shares this gate — and the settle-tile path. A submission without an `Admission` does not
compile. That is the difference between this section and a better-organized guard. "There is no
code path from a `Plan` to a submission that does not pass through `admit()`" would be a claim about
the tree, checked by review — and review is precisely what failed for the third, fourth and fifth
presenters of the content guard (U20, U42, U45) and for `--livetest`'s controller copy. The token
makes the claim a property of the type system instead.

Two named predicates sit beside it, both new and both cheap:

```
fn budget_confident(v) -> bool
// true only when a reading PAIRED to a real dispatch landed within k frames
// AND that reading measured the whole of what was sent:
//     reading.pass_steps == plan.pass_steps  (both carried by the reading's provenance)
// When false: chunk at the bootstrap size, whatever the budget says.

fn budget_blind_latched(v) -> bool
// the existing budget_blind (render.rs:9438) with its reset rule corrected:
// reset on a DECREASE only, not on any movement (U15), and per view.
```

**Why the pairing, and not a fraction of the budget.** The obvious definition — "steps ≥
`PRICE_REPRESENTATIVE_FRAC` × `cur`" — is the defect this section indicts: `cur` *is* the budget, the
number under suspicion (U10), and a cost expressed as a fraction of a moving denominator expires the
moment the denominator moves. It would also fork a constant the code says must not fork.
`PRICE_REPRESENTATIVE_FRAC`'s doc (`render.rs:9292-9299`, read this pass) states that it "is named
here only so the two readers cannot drift", and `budget_step` (`render.rs:9323`) does not apply the
bare fraction at all: it applies

```
if !probe_would_price(steps, cur) && !slow { return None; }
```

— a slow undersized dispatch is deliberately *kept*, as "the strongest evidence the budget is too
high". A third reader with a third predicate would call exactly that reading un-confident, in a
section whose other hand deletes a duplicated literal to stop a drift. So `budget_confident` asks
the question its consumer actually has — *did this reading measure the whole of what I sent?* — by
comparing the reading's recorded `pass_steps` against the plan's, which is not a fraction of
anything. The single shared predicate, including the `&& !slow` exception, is stated once in
`pricing.rs` and used by `budget_step`, `probe_would_price` and `motion_jam_counts` alike.

This makes a **minimal reading provenance** a precondition of this section rather than a later rung:
`ReadingProvenance { dispatch_frame, view, pass_steps, res, ss }`, attached to every published
reading (`IterTiming`, gpu `lib.rs:177`; `CounterRead`; `ContentReading`, gpu `lib.rs:812`) and
landing with B4. The full `Provenance` of §5.5 — which additionally carries `FrameKind` and
`WalkSig`, and therefore waits for §5.3 — is a widening of this struct, not a separate one.

`budget_confident` goes beside `measurement_starved` (`render.rs:9692`) and is P2 applied in the
safe direction: it reads only what came back paired to what went out, and it is the named input for
"no reading has landed recently", which is the actual field state and which the pricing module
otherwise has no word for.

**The wall-clock dead-man, with a stated clear-condition.** This is the reaction that should ship for
the 2026-09-21 stall, and it is chosen precisely because it does not require knowing which of U9's
five mechanisms fired — mechanism (d), the cost being outside the timed pass, is unmeasurable by
construction (gpu `lib.rs:2367`).

> When `budget_blind_latched(v)` is true, `chunk_over[v]` becomes true regardless of `tdr_steps`;
> the next dispatch is floored at the chunk-band floor; and `budget_after_build_gate`
> (`render.rs:9525`) refuses budget growth until the latch clears — which happens only on a frame
> whose wall interval is under **half** `tdr_budget_ms`.

It changes no arithmetic, adopts no theory of the queue, and is falsifiable in one line of the log.

**Deletes.** `Perf::wall_fallback` (the global scalar latch, `main.rs:1103`) and its unlatch
(`main.rs:14206-14214`); the three `present_throttle` vetoes (`main.rs:13795-13796`,
`main.rs:14181`, and the `!throttled` term in `wall_shed_now`, `render.rs:9263-9265`) —
`present_throttle_step` survives as a *record field*, never as a gate; the two `&& !chunk_over`
suppressions (`render.rs:7012`, `7120`), so `chunk_over` is renamed `chunk_needed` and stops being
an actuator switch; the duplicated `0.7` literal at `render.rs:9409`, which becomes a read of
`PRICE_REPRESENTATIVE_FRAC` and so makes `motion_jam_counts`' own "one definition" comment true.

Two existing tests encode the premise being attacked and must be rewritten rather than deleted, with
the test count watched (P14): `present_throttle_tests.rs:37-46` asserts the throttle verdict must
arrive on 969 ms no-dispatch frames, and
`wall_shed.rs:51::present_throttling_vetoes_the_shed_however_large_the_accumulator` asserts the veto
as correct.

**Classes closed, and why they cannot recur.** *cost-model-blind* (15, open) and *measurement never
arrives ⇒ bootstrap binds* (7, open). The recurrence argument is structural, not procedural, and it
has three legs. A submission cannot be made without an `Admission`, and `Admission` cannot be
constructed outside `render/pricing.rs` — a future refactor that routes around `admit()` fails to
build, rather than passing review. `admit()` takes a `min()` over a term no other rule can freeze
(`wall`) and a term nothing can raise (`ceiling`), so neither a frozen budget nor a first surprise
can authorize an unbounded dispatch. And a budget that is too large can no longer switch off the
shrink or the tiles, because those are no longer gated on the chunk decision at all; a controller
that is unfed can no longer bind a bootstrap constant *upward*, because `budget_confident` names
that state and chunks.

The honest limit of the claim: the fixed ceiling is what stands between this design and "cannot
recur *after the first slow frame*". If the ceiling is ever judged unaffordable and dropped, this
paragraph must be downgraded to that weaker sentence and §10's falsifiers amended to match.

**Migration.** M2 (move the thirteen pure functions verbatim with their `#[cfg(test)]` siblings), M3
(move the rate latches), B4 (`wall_budget`, the fixed `ceiling`, `ReadingProvenance`, the
`Admission` token + `admit` at every entry point, and the three deletions), B5 (the actuator
un-suppression and the literal). Each rung leaves `main` shippable.

**If abandoned half-way.** After M2/M3 the tree is strictly better organized and behaviorally
identical — a safe stopping point. After B4 but before B5 the wall backstop exists but the
suppressions remain, so the min() can reduce the budget and the frame still will not shrink; that is
a *worse* intermediate than either end and must not be left as a release boundary. B4 and B5 ship
together or not at all.

**Status (beta.135, 2026-09-27): the fixed `ceiling` ships alone, ahead of the rest of B4.** It is
applied once, where the live path computes `tdr_steps` (`render.rs`), which every live dispatch path
sizes from; the `Admission` token, `wall_budget` and the offscreen entry points are NOT done, so the
"un-bypassable" claim above does not yet hold. Module `calibration.rs`; data
`validation/calibration/ceilings.toml`. Three things the measurement changed from the plan above:

- **Not seeded from `--chunk-sweep` at a storm.** The worst per-step cost is an ALL-INTERIOR view
  (every pixel walks every step): RTX 3080 df32 2.76e-8 ms/step there against 2.07e-8 in the storm.
  The calibration views are `validation/calibration/interior-*.fdn`.
- **Per formula, not only per adapter.** Multibrot 5 costs 1.77× Mandelbrot per step in direct mode
  and 1.48× in df32 perturbation; a Mandelbrot-sized ceiling would have let it run ~0.7 s. Factors
  below 1 are clamped to 1.
- **`px × ss² × window` is not what the hardware fails on below the occupancy knee** (~262k px on
  the RTX 3080): there a dispatch costs its window, not its area. The ceiling scales by
  `min(1, px / knee)`, which bounds `max(px, knee) × window`.

And one finding outside this section's scope. On the RX 6800 XT a live GPU reading's time fits the
PREVIOUS reading's step count better than its own (log scatter 0.57 against 1.15 at the df32
calibration view; the RTX 3080: 0.04 own, 1.06 previous). The GPU crate captures the step count with
the pass the timestamps bracket, so the fault is in the timestamps, not the bookkeeping. That card is
calibrated from the chunk sweep's wall clock for that reason. `budget_confident`'s pairing test above
compares a reading's recorded steps against the plan's, and would NOT catch this: the recorded steps
are right; the time is not.

### 5.2 A chunk-pass price with a constant term

**Replaces.** `render.rs:5165-5174`, which prices a pass as a pure function of the iteration window,
so a retreat asymptotes at a cost the model calls approximately zero.

**Creates.** `pricing::pass_price(fixed, spx, ss, window)`, where `fixed` is a **per-adapter
calibration value, not a tunable**: it lives in `validation/calibration/<adapter-slug>.json` beside
the per-adapter golden directory §7.8 already creates, is written by `--chunk-sweep` on that card,
and is read at startup by adapter slug with a conservative built-in default when no file matches.
It is deliberately not a `--set` override, because `--selftest` emits a failing "tunables are stock"
check under any override (`selftest.rs:3253-3260`) and §6.6.2's anti-vacuity guard refuses a verdict
unless tunables are stock — a per-card value delivered as an override would make every gate on that
card vacuous.

Thereafter it is refined per session as the intercept of the two cheapest and two most expensive
priced passes, **bounded**: the learned intercept is clamped to [0.25×, 4×] the calibrated seed and
may never be negative, because a two-point fit on a signal this document elsewhere calls late and
sparse has no business moving a floor by an order of magnitude. A clamp hit is a recorded field and
a `--logcheck` rule, not a silent saturation.

**Reconciling this with MEM-16.** The standing rule is to scope startup calibration to capability
discovery and a safe starting point, never to the cost model, because a calibration that depends on
*content* mis-sizes every later frame at a different location. The fixed term is the part of the
price that does not depend on content at all: it is the per-pass cost of clearing and storing 3–4
full-size `Rgba32Float` attachments and running `fs_resolve`, which is a function of the adapter and
the resolution and nothing else. That is the exemption argued explicitly, and it is falsifiable:
if `--chunk-sweep` at two different locations on the same card returns intercepts differing by more
than the clamp, the exemption is wrong and the term must be measured per view or abandoned.

**What `admit()` does *not* read.** `CTR_REBASE` / `CTR_BLA_SKIP` from `work_sink`
(`render.rs:5685`) are the only directly measured cost multiplier in the app, which makes them an
obvious secondary term inside `admit()`. They cannot be one, for two independent reasons, both read
this pass. The counter readback is armed only for full-frame iterates
with nothing already in flight — `arm_ctr` at gpu `lib.rs:2274-2276`, whose comment says a scissored
settle tile's counts are not a frame fraction — and it lands 2–3 frames after the render that
produced it (gpu `lib.rs:424-426`), with `work_sink` holding only the newest packed pair. So the
signal is sparse, late and absent on exactly the tiled settle frames. And U26 is unrefuted: the
count is shader arithmetic that folds differently per vendor, and the only cross-vendor gate is
deliberately loosened for that reason, so pricing admission on it would price the failing card on a
number we cannot show means the same thing there. It is therefore a **recorded, session-level
estimate** used for diagnosis and for W9's RED criterion (`rebase / sampled_px` above 4 while
`chunk_needed == false`), never a per-frame term in `admit()`. Its detect half gets a red-capable
check of its own in W8, in `--gputest`, which already grades op families per backend.

**And one band ledger per target and lane (U48).** `chunk_band_license` / `_update_with_lane` /
`_retreat` (`render.rs:9046-9270`) keep one ledger across two targets, two clocks and two lanes. M2
moves them verbatim; this rung then keys the ledger on `(target, lane)` so a retreat in one lane
cannot spend another's license, with `--selftest pricing-props` asserting that two lanes driven from
one recorded stream never share a band index.

**Classes closed.** *actuator & retreat blind spots* (4, open) and the residual of *unbounded or
oversized dispatch*. A retreat cannot asymptote at a fictional zero once the model's floor is the
measured floor.

**Caveat, kept.** The claim that the same parity cliff applies to the *render* textures as to the
state textures is inferred, not measured — gpu `lib.rs:1220-1222` is explicit that padding "does NOT
round the RENDER resolution". Do not act on that half without a measurement.

**Migration.** One B rung after B5, gated by `--chunk-sweep` on both cards.

**If abandoned half-way.** A fixed term seeded and never learned is still an improvement over zero,
provided the seed is per card — and since the seed is a calibration file rather than an override,
"seeded and never learned" is a shippable end state, not a stub. A fixed term seeded too *high*
collapses the settled walk, which is why the clamp exists and why "median settled walk passes per
second" is on the scorecard.

### 5.3 A frame-kind state machine, with one owner of the walk signature

**Replaces.** `build_params` producing nine distinct frame kinds through staged mutation of
`&mut self` (`render.rs:5890-8004` plus the four `bp_*` stages), with resolution written
independently in three places and `fe_dispatch_frame` stamped at four sites and rewound at a fifth.

**Creates.** `crates/fractadyne-app/src/render/frame_plan.rs`:

```
enum FrameKind { Settled, Motion, Reproject, PinWalk, SettledWalk, Tile, Hold, Placeholder, Accum }

struct Plan {
    kind: FrameKind, view: ViewId,
    res: Resolution,          // PRIVATE to this module
    ss, ask, chunk, tile, present, hold_uv, ...
}

impl Plan {
    fn set_resolution(&mut self, ...) -> WalkEffect   // the ONLY resolution writer
}

struct WalkSig(u64);
impl WalkSig { fn of(p: &Plan) -> WalkSig }           // the ONLY sig constructor
```

`Plan::res` being private to the module means "nothing else can restart a walk" is enforced by the
compiler rather than by review. That is the strongest kind of gate available and the cheapest to
keep: a new resolution writer outside the module fails to build.

One `fe_dispatch_frame` stamp in the submit path, keyed on `FrameKind`; the eight-frame rewind at
`render.rs:5843-5844` deleted. `jumped` becomes `kind == Reproject && prior.kind != Motion` rather
than an inference from `pointer.zoom_vel` — which closes U39 by removing the inference, not by
tuning it. Concretely, that is three call sites to change, not one function:
`hold_scale_floor(self.pointer.zoom_vel.abs() < 1.0e-9)` at `render.rs:7579` (the freeze path),
`:7745` and `:7776` (the two `hold_uv` snapshots). `hold_scale_floor` itself (`render.rs:8863`)
already takes the flag and does not move; its doc's "one definition, three callers" becomes true of
the *input* as well as the policy. `Plan` is per view by construction, which removes the view-0 substitution in the second
panel's moving resolution (U56) and in the slow-frame and BLIND lines (U15,
`main.rs:14739-14744`, `14785-14795`).

`visible_res` and `motion_pass_steps_last` join the mode-switch reset list at
`render.rs:6554-6647`, which today clears `motion_res_measured`, `pin_frames_last` and
`motion_step_last` but not these (U51).

**Deletes.** The three independent resolution writers as writers (they become callers of
`set_resolution`); the four extra dispatch stamps; the rewind.

**Classes closed.** *coarse or unsatisfiable identity key*, the walk-restart half of *iteration
starvation*, and the view-substitution half of *presentation ≠ render*. Recurrence is prevented by
the privacy of `Plan::res` and by `WalkSig::of` being the only constructor — a future change that
forgets the sig cannot compile.

**Migration.** M6 (introduce `Plan` / `FrameKind` / `WalkSig`; `build_params` returns a `Plan` and a
thin shim converts it to `MandelbrotParams` — byte-neutral by construction), then B7 (make
`Plan::res` private, route the three writers, collapse the stamps).

**If abandoned half-way.** M6 alone is a pure reorganization and safe to leave. B7 half-applied — two
writers routed, one not — leaves an unowned writer and a false sense that the invariant holds, which
is the worst state of the three. B7 is one commit.

### 5.4 `decide(inputs) -> plan` as a pure function over a recorded struct

**Replaces.** The absence of any path from a recorded field session into the controller functions.
Every controller in the frame loop is already pure (`render.rs:8005-9692`, plus `choose_goal` at
`autopilot.rs:906`) and each has unit tests; what does not exist is a way to feed them a field log
(U32). A field log becomes a test today only by a human transcribing numbers —
`render/chunk_bands.rs:26-40`, `wall_shed.rs:16`, `sa_skip_budget.rs:16` are literally that.

**Creates.** `crates/fractadyne-app/src/render/decide.rs`:

```
struct FrameInputs { /* every value the decision reads, incl. RefState */ }
struct RefState { orbit_id, len, partial, prec, escaped_at, installed_at_frame }

#[must_use]
fn decide(&FrameInputs) -> Plan
```

and a `--replay <jsonl>` CLI mode that feeds recorded `FrameInputs` through `decide` and diffs the
recomputed `Plan` against the recorded one, field by field.

**Deletes.** `--livetest`'s controller copy (`livetest.rs:355-395`) and `profile.rs:748`'s
`SETTLE_DELAY = 0.35`. Both call `decide` instead. Both harnesses' synthetic frame interval
(`livetest.rs:417-419`, `profile.rs:611-616`) is replaced with a recorded interval, or failing that
an explicit `SyntheticInterval` marker in the record that makes the analysis tool *refuse* to score
any wall-dependent metric from that run.

**Boundary, stated.** `decide` cannot be pure over the whole of `build_params` in one step:
reference installs spawn threads (`render.rs:1954`, `2239`, `3013`), the GPU sinks are drained
mid-frame, and the readback machines mutate on their own schedule. The realistic scope is the cost,
pacing, resolution, chunking, pin and present decisions; the reference lifecycle stays imperative
and enters as an *input* (`RefState`). This boundary is named here because it is where a later
reader will be tempted to overreach.

**Classes closed.** *verification-harness defect* (16, open), specifically the mirror half: a harness
cannot drift from the controller it grades if there is only one controller.

**Migration.** M8 — the staged bodies of `bp_frame_budget` / `bp_chunk_tiling` / `bp_present_gate`
are lifted into `decide` one stage at a time, each stage a separate move commit — then B9 (delete
both mirrors).

**If abandoned half-way.** M8 is the single highest-risk rung in the plan: lifting stages out of a
2,100-line `&mut self` function. Each stage is byte-neutral under the corpus and `--selftest
live-res` already pins the arithmetic those stages produce, so a partial lift is safe to ship; but a
partial lift with `--livetest`'s mirror *already deleted* is not. B9 follows the last stage, never
an intermediate one.

### 5.5 Provenance on every texture and every reading

**Replaces.** The current split in which the present path verifies content but not provenance and
the accumulation path verifies provenance but not content (U42), and in which nothing records which
dispatch a timestamp described (U14).

**Creates.** One struct, defined once in `fractadyne-gpu` — the widening of §5.1's
`ReadingProvenance`, which lands earlier with B4 and already carries the first five fields:

```
struct Provenance { frame_idx: u64, view: u8, pass_steps: u64, res: (u32,u32), ss: u8,
                    kind: FrameKind, walk_sig: WalkSig, view_stamp: u64, ask: u32 }
```

attached to (a) every dispatch; (b) every published reading — the type definitions are `IterTiming`
at gpu `lib.rs:177`, `CounterRead`, and `ContentReading` at gpu `lib.rs:812`, which is where the
field is added; their arming and construction sites (gpu `lib.rs:2411-2417`, `424-449`) are where it
is filled; (c) every texture (`ViewResources::content_stamp` widened); (d) every record row (§6).

A consumer may apply a reading only when its provenance matches what the consumer is steering. A
mismatch is **counted and recorded, never silently dropped** — because a probe whose reading another
rule discards never terminates (P13), the mismatch counter feeds the starvation and blind detectors,
and W6's gate puts a bound on the **discard rate** itself, not only on the count of mismatches
applied. That bound is what U54 is about: the adaptive-iteration probe's staleness gate discards
readings silently today, so a gate that only counted accepted readings would be green in exactly the
state where nothing is being measured.

**Changes to existing gates.** `bp_present_gate`'s settled branch — today
`let fresh = !self.perf.hold_active[vs];` (`render.rs:5366`) — gains a verified-plus-stamp test. Be
clear about the cost: the pin branch fifteen lines *below* it (`render.rs:5381-5383`, read this
pass) reads

```
let fresh = !self.perf.hold_active[vs] && self.perf.content[vs.min(1)].live_verified();
```

which is a **content** test only — no `view_stamp`, no `content_stamp`, no provenance term at all,
consistent with §3.2's finding that the stamp has exactly two consumers tree-wide and neither is
here. So the settled branch is not inheriting an existing test: the stamp half has to be built, once,
for both branches. The coarse-preview gate (pinned today by `render/coarse_preview_gate_tests.rs`),
which asks a different question at a different sampling and fails open (U45), takes the same
verified-plus-stamp test rather than its own. The GPU display gate (gpu `lib.rs:2077`) requires
`hold_verified`, giving that field its first consumer that is not a `format!`. `live_verified()`'s
`||` short-circuit on `live_complete` (`render.rs:8322-8326`) is replaced so `content_has_detail`
(`render.rs:8260`) runs on the fast path too. The held frame's color uniform is frozen with the
snapshot rather than rewritten every frame (gpu `lib.rs:2152`; `mandelbrot.wgsl:2388-2391`) for the
log branch (U43).

**Classes closed.** *stale or misattributed measurement* (the unresolved half of CL-1),
*presentation ≠ render* (10, open), and the hold half of *normalization source & wrong statistic*.
Recurrence is prevented because provenance is a *required field on the reading type*: a new
consumer that forgets to check it has to construct one, and a new presenter that forgets to verify
has no path to `display_hold` without a `hold_verified` term.

**Known risk this widens.** `CONTENT_MIN_ESCAPED` 0.1% on a 4×4 subsample can call a genuine
thin-filament frame blank, and three of those stop the dive (U57). Putting the content predicate on
the fast path widens that constant's blast radius. The mitigation is P10's calibration rule:
recalibrate across at least six measured views *in the middle of the range*, not only at the
extremes — a calibration checked only at its extremes regressed the middle once already (MEM-45).

**Migration.** Two rungs, and the split is the point. `ReadingProvenance` — frame, view,
`pass_steps`, res, ss on every published reading — lands with **B4**, because §5.1's
`budget_confident` is defined against it and cannot ship without it. The widening to the full
`Provenance`, with `kind` and `walk_sig` and the texture and present-gate work, is a B rung **after
B7**, because those two fields do not exist until §5.3 creates them. There is no interim in which
`Provenance.kind` holds a placeholder: the struct that exists before B7 simply does not have the
field, and `--selftest provenance`'s RED criteria that mention `kind` or `walk_sig` arrive with the
widening. §7.6 and §8 state the same order.

**If abandoned half-way.** Provenance attached to readings but not to textures still closes U14 and
is worth shipping alone. Provenance attached to textures while the present gate still fails open is
not: it adds a field with no consumer, which is exactly the U59 shape this change exists to remove.

### 5.6 Typed capabilities, so a guard cannot be offered an actuator it cannot reach

**Replaces.** A set of booleans read as though they were always available, set once at frame 0 and
defaulting to false with no retry and no logged verdict (`main.rs:1918-1919`, `14110-14137`).

**Creates.** `crates/fractadyne-app/src/render/actuators.rs`:

```
struct Actuators { chunk: Option<ChunkCap>, shrink: ShrinkCap, tiles: Option<TileCap>, ss: SsCap }

enum RetreatOutcome { Applied { actuator, from, to }, AlreadyAtFloor(actuator), NoActuatorReachable }

#[must_use]
fn retreat(&Actuators, reason: RetreatReason) -> RetreatOutcome
```

`NoActuatorReachable` is an always-on log line and a record field — the first-class value P4
demands. The capability *verdict* is logged at startup beside the existing adapter line
(`main.rs:14121-14136`), and the probe is retried until `frame.wgpu_render_state()` is `Some`.

`PIN_COMPLETION_TIMEOUT_US` (`tunables.rs:647`) is demoted from a latency escape to a genuine
"the callback machine is not running" escape, keyed on `retire_synchronous_dispatches` being armed
(`main.rs:1730-1735`, called at `livetest.rs:351`) or a device-lost flag, and otherwise scaled as
`max(PIN_COMPLETION_TIMEOUT_US, 4 × last_dt_ms)`. The headless harnesses already retire the gate
explicitly, so the absolute timeout is serving no live case it was designed for.

The autopilot steering probe (`autopilot.rs:676`) is routed through `admit()` like any other
dispatch. Be precise about what that buys: the probe is already size-bounded to ≤ 128×128 at ss = 1
(`autopilot.rs:658-664`), so routing it does not remove a large dispatch — it makes the probe's work
*visible to the same accounting as everything else*, which is the first half of the aggregate bound
U38 asks for. The second half, a bound on total in-flight work across the live path, the probe and a
concurrent export, is **not** delivered here and is not scheduled (§5.9, §8): MEM-37 has no
controlled reproduction. So this change does not close *main-thread blocking & unbounded aggregate*;
what makes that class red-capable is the record's watchdog heartbeat and the `--logcheck` rules of
§6.4 and §6.5, which turn a grind or a wedge into a positive artifact.

**Classes closed.** *actuator & retreat blind spots* (4, open). Recurrence is prevented by
`#[must_use]` on `retreat` plus the `RetreatOutcome` enum: a caller that ignores the outcome does
not compile, and "nothing happened" is a value the record carries rather than a silence.

**Migration.** A B rung, after B5 (the un-suppression). Order matters: if `retreat` is asked to reach
an actuator while `&& !chunk_over` still suppresses two of the three, `NoActuatorReachable` becomes
the normal answer and the signal is worthless.

**If abandoned half-way.** The enum and the log line alone are useful and safe. The demotion of
`PIN_COMPLETION_TIMEOUT_US` without the record to measure it is not — it changes pin serialization
on exactly the hardware we cannot observe.

### 5.7 A settings layer that cannot persist a lethal configuration

**Replaces.** A relaunch that resets the view (`main.rs:6184-6190`) and restores the ask.

**Creates.** In `crates/fractadyne-state/src/lib.rs:75-146`:

```
struct SessionOutcome { clean: bool, crash_kind, at_log2mag, max_iter, auto_iter,
                        admitted_budget, mode_rate }
last_session: Option<SessionOutcome>
```

written on clean shutdown and by the crash path. On a launch following an unclean exit, the loader
**quarantines** the ask that was live at the loss: it is not restored, it is offered — and it says
so, because a feature that can decline must say it declined (P17).

**Where the quarantine lives, and where it must not.** It is scoped to the crash-recovery *launch*
path, beside the existing `FRACTADYNE_RESTARTED_AFTER_GPU_LOSS` handling that already opens at Home
rather than at the view that lost the device (`main.rs:6184-6190`, read this pass). It is **not** a
change to `.fdn` loading in general, and `crash_view_fdn()` (`main.rs:708-724`) — which is the
*writer*, formatting `max_iter=` and `auto_iter=` into the file at `:718-719` — keeps emitting both
keys. A key honored by the writer and ignored by the reader is precisely the CL-50 shape this
project gates against: `selftest.rs:4801-4812` asserts *writer ⊆ `KNOWN_VIEW_KEYS`*, and
`relaunch_policy.rs:8-9` (`crash_view_fdn_is_a_loadable_location`) pins that a crash view loads as a
location with its iteration count intact. Both move with this change only in the sense that the
quarantine test is added beside them; neither assertion is weakened. Reproducing the lethal
configuration deliberately — opening the crash `.fdn` from the file dialog — still restores it
verbatim, which is what `--deviceloss-repro` wants anyway.

**Classes closed.** *crash & report invisibility / recovery*, the recovery half.

**Argument against, honestly.** This is the only user-visible behavior change in the whole document
and the one place P17 can bite in the other direction — a quarantine the user did not ask for is a
surprise. It is included because the alternative, a relaunch that walks straight back into the
grind, has already been observed twice (MEM-38, U18). The notice is part of the gate's RED criterion
rather than a nicety.

**Migration.** A late B rung; it needs `admitted_budget` from §5.1 to have a price to compare.

**If abandoned half-way.** Writing `SessionOutcome` without the quarantine is pure gain — it is the
first time learned controller state survives the process. The quarantine without the notice is a
regression.

### 5.8 Reference fitness — shipped behind a tunable, default off

**Replaces.** Admissibility-by-drift as the only test an installed reference faces (§3.4).

**Creates.** A fitness term in `reuse_drift` (`render.rs:621-634`) and `try_reuse_reference`
(`render.rs:937-1003`): refuse reuse when `!partial && ask > REUSE_MAX_WRAPS * orbit_len` (new
tunable; the field value is about 7 wraps). `needs_quality`'s length term (`render.rs:7341-7344`) is
ungated from `partial` for the wrap case. `install_collapse` (`render.rs:9288-9290`) derates every
frame rather than only at a transition. `refcache_persist::find` (`:249-283`) ranks by fitness
against the ask using the header fields it already stores — `partial`, `iter`, `req_prec`, all
present in the blob header (`orbit_blob.rs:70-83`) and none of them read today. `sa_dc_max_log2` is
stored beside `bla_dc_max_log2` in `RefCache` (`main.rs:4617-4634`) and re-validated the way the BLA
is at `render.rs:7870`. And **install identity stops being "longer wins"** (U55): an incumbent and a
challenger escaped at *different points* are not comparable by length, so the install comparison
takes the same fitness term as the reuse gate — length relative to the ask, plus the point — rather
than the raw orbit length. This is listed as a change, not only as a risk, because the wrap-count
refusal without it re-opens the door it closes: a refused reuse asks for a build, and "longer wins"
is what decides whether the build replaces the incumbent.

The reuse precision comparand (`render.rs:623-625`) is raised to `inp.precision +
REF_PREC_HEADROOM` — and while there, **settle by measurement** the verbatim contradiction the tree
carries next to it: `render.rs:538-540` states that a reference built at a different precision rounds
to different df32 mantissas so "at least as precise" would not be pixel-identical, while
`tunables.rs:794-795` states that building at a higher precision leaves the df32 samples
byte-identical. Both read this pass; they cannot both be true. The calibration data already exists —
128 bits escapes at 570, 160 at 84,941, 207 at 570,711, 286+ survives 700k (memory
`topic-spar-family.md`, **not verified in code**). Instrument the intermediate value before
theorizing, and record the answer in this document's successor.

**Default off.** This is the one change in the architecture that touches the picture and can re-enter
the build-storm and lookahead-clobber families (U50, U55; CL-102, CL-127), and P18 says to audit
every heuristic tuned while the old behavior was live — the iteration-boost seed and all three
install derates were calibrated against it. The tunable flips on only when: the reference-rebuild
rate on the grand tour is within 10% of beta.112; `--selftest` goldens are byte-identical; and
`--bench-matrix` reports 0 algorithmic drift.

**Expect a red by design.** `reuse_tests.rs:82-95` asserts that an escaped orbit is reused as-is and
that its length is unchanged. That test encodes the defect. It moves with the fix, and the test count
is checked before and after (P14).

**Classes closed.** *reference lifecycle* (16), and the entry path into *cost-model-blind*.

**If abandoned half-way.** The precision comparand and the disk-cache ranking are independently
shippable and low-risk. The wrap-count refusal without the derate is fine; the derate without the
tunable is not.

### 5.9 What is rejected, and why

| rejected | why |
|---|---|
| A parallel telemetry system, a network sink, uploads. | `diag` already has a teed log, a crash composer, an unclean-exit marker, an OOM reserve and `perf.jsonl`. A second system would be a second thing to keep honest. One record, three sinks, all local. |
| Tightening the shared cross-GPU golden tolerance so something can fail on the RX 6800 XT. | An RX 6800 XT legitimately reaches meanΔ 19.15 against a 24.0 limit (U30). A tighter shared constant manufactures red. The answer is a per-adapter baseline (§7.8), never a tighter shared constant. |
| Pricing on the rebase counter, primary **or** secondary. | Two reasons, either sufficient. It is shader arithmetic that folds differently per GPU vendor, and the only cross-vendor gate is deliberately loosened for exactly that reason (U26). And the reading is armed for full-frame iterates only, one in flight per view, landing 2–3 frames late (gpu `lib.rs:2274-2276`, `424-426`), so it cannot be a per-frame term at all. It is a recorded session estimate and a gate criterion (§5.2, W9), never an input to `admit()`. Its detect half gets a `--gputest` check (W8). |
| Making `decide` pure over the reference lifecycle. | Installs spawn threads and land asynchronously; forcing them into a pure function would either serialize them or lie about them. `RefState` enters as an input (§5.4). |
| A chunking heuristic keyed on depth. | A device loss is not a depth problem — the 2026-09-21 loss was at 1.76e6× (MEM-39). |
| Rewriting the renderer, the shader or the bignum layer. | Byte-identity on the corpus is a constraint on every commit here. |
| Fixing U27 (the autopilot cannot name starvation with auto-iter on) as part of this. | A message-correctness bug with a small local fix and no architectural content. It belongs in the ordinary bug queue; its *detection* half is covered by `capped_frac` / `iter_exhausted` entering the record and the harness verdicts (§3.5: both fields already have live consumers and one red-gated test). |
| Fixing MEM-61 — a motion chunk's `[0, step]` contract being false wherever the view's first escape exceeds `step` — as part of this. | It is open, user-confirmed, and in an open class, so it gets a stated disposition rather than silence. It is a contract bug in one predicate, not an architectural one, and it is **not verified in code this pass**; verifying and fixing it belongs in the ordinary bug queue, ahead of most of it. The interim answer here is *detection*: W6's screen gate scores the flat fraction that is its symptom, and W8's `--livetest` second oracle plus `capped_frac` / `iter_exhausted` in the verdict make an iteration-starved view fail rather than match a starved oracle. §10 repeats this so it is not lost. |

### 5.10 Migration: byte-neutral steps in an 814 KB and a 595 KB file

`main.rs` is 814,304 bytes and `render.rs` is 595,531 bytes. The refactor risk is real, so the
discipline is fixed.

**Rule.** Every commit is exactly one of:

- **(M) a pure move** — code relocated into `render/<mod>.rs` or `diag/<mod>.rs` with no logic
  change, gated on *signature* identity, appended to `.git-blame-ignore-revs`; or
- **(B) one behavior change**, with a gate that can go red, named in the commit message.

Never both.

**The move gate** is `--bench-matrix` **signatures** — not timings. One control run cannot attribute
~2 ms and the fixed term drifts 10–13 ms on identical code, so a timing number on a refactor commit
is noise; build both exes and interleave ABABAB median-of-3 only when timing is the question.
Plus: `--selftest` goldens byte-identical; the F3 corpus compared pixel-wise, never by file hash; the
`test result:` count must not fall; and EOLs re-checked before any anchored append, because a branch
checkout under `autocrlf=true` re-checks files out as CRLF.

| step | kind | what it does to what exists |
|---|---|---|
| M0 | move | `diag/frame_record.rs` created; `diag::budget_note` (`diag.rs:539`) kept as a thin adapter that also fills a `FrameRecord`. Nothing else moves. |
| B1 | behav | One `diag::frame_record()` call at the end of `update()` (`main.rs` ~14800). `BUDGET_LOG_CAP` 24 (`diag.rs:58-62`) becomes a typed 4096-entry ring. Crash report gains a `frames:` section. |
| M2 | move | `render/pricing.rs`: the thirteen pure functions at `render.rs:8005-9692` move verbatim, with their `#[cfg(test)]` siblings — `chunk_bands`, `wall_shed`, `controller_props`, `motion_pace`, `probe_price_tests`, `present_throttle_tests`, `budget_blind_tests`, and also `motion_jam` (because `motion_jam_counts` is in the move set), `sa_skip_budget` and `frame_cost_tests`, which sit in the same neighborhood. Zero logic change. |
| M3 | move | `record_mode_rate` / `record_motion_rate` / `motion_wall_cut` / `bootstrap_steps` (`main.rs:1616-1814`) move into `render/pricing.rs` as methods on `Meter`. |
| B4 | behav | `wall_budget` and the fixed per-adapter `ceiling` added; `ReadingProvenance` attached to every published reading; the `Admission` token introduced and required by every dispatch entry point; `wall_fallback` latch, unlatch and the three `present_throttle` vetoes deleted. |
| B5 | behav | `&& !chunk_over` deleted at `render.rs:7012` and `7120`; `chunk_over` renamed `chunk_needed`; `render.rs:9409`'s literal replaced by `PRICE_REPRESENTATIVE_FRAC`. `budget_confident` and the blind dead-man land here. **Carries a P18 audit and a screen measurement of its own** — see below. |
| M6 | move | `render/frame_plan.rs`: `Plan`, `FrameKind`, `WalkSig`. `build_params` returns a `Plan`; a thin shim converts it to `MandelbrotParams`. Byte-neutral by construction. |
| B7 | behav | `Plan::res` made private; the three resolution writers routed through `set_resolution`; the four `fe_dispatch_frame` stamps and the rewind collapsed to one. |
| M8 | move | `render/decide.rs`: the staged bodies of `bp_frame_budget` / `bp_chunk_tiling` / `bp_present_gate` lifted into `decide(&FrameInputs) -> Plan`, one stage per commit. |
| B9 | behav | `--livetest`'s controller copy (`livetest.rs:355-395`) and `profile.rs:748` deleted; both call `decide`. |
| B10+ | behav | Provenance (§5.5), actuators (§5.6), settings quarantine (§5.7), reference fitness behind its tunable (§5.8) — each its own commit with its own gate. |

The single highest-risk rung is M8. Its mitigation is that it is performed stage by stage, each stage
is byte-neutral under the corpus, and `--selftest live-res` plus the goldens already pin the
arithmetic those stages produce.

**B5 carries a P18 audit, on the commit itself.** Deleting `&& !chunk_over` at `render.rs:7012` and
`:7120` makes the resolution shrink and the settle tiles engage in frames where they were suppressed
— and every constant that decides what a moving screen looks like was calibrated with those
suppressions live: `112a088`'s seven-rung sticky ladder, `MOTION_CUT_MAX` 2.0, the 40% visible
headroom, `min_motion_res`. P18 says to audit every heuristic tuned while the old behavior was
live, and it applies here at least as much as it applies to §5.8. So B5 is the one behavior rung
that ships with a screen measurement attached rather than deferring it to a later workstream: three
pairs through `scripts/dive-capture/`, control scored, blank and stale fractions before and after,
and each of the four constants either re-measured or explicitly recorded as unchanged with the
engagement rate that justifies it.

---

## 6. The instrumentation

Three jobs, one record:

1. **Diagnose a field failure from the artifacts alone** — no trace flag, no reproduction, no
   correspondence with the reporter.
2. **Validate a fix by measurement before and after**, rather than by argument.
3. **Feed the replay tests as their input**, so a field failure can become a regression test.

Everything below builds on what `diag` already has. A parallel system is rejected (§5.9).

### 6.1 Build identity — the field that makes every other artifact attributable

Every exit criterion in §7 reads "green on the Radeon three runs running", and today nothing ties a
field crash report to a commit. On 2026-08-16 a six-phase run started 53 s after a push measured the
previous binary and nobody could tell.

- `crates/fractadyne-app/build.rs` — beside the existing `FRACT_BUILD` counter, emit
  `cargo:rustc-env=FRACT_GIT=<short sha>[-dirty]` from `git rev-parse --short HEAD` plus
  `git status --porcelain`, falling back to `unknown` outside a work tree (the tarball case, which
  `publish-share.ps1` builds from `git archive`). `build.rs` runs on every recompile, so this must
  not shell out slowly.

  **And it must be told when to re-run.** The file as it stands (27 lines, read in full this pass)
  emits **no `cargo:rerun-if-changed` at all**, so Cargo falls back to "re-run if any file in the
  package changed" — which does not include `.git/HEAD` or `.git/index`. A `git commit` with the
  tree unchanged, a checkout of a branch with identical sources, or a `git stash` would then leave
  `FRACT_GIT` holding the *previous* sha and the previous `-dirty` state: the exact failure this
  section opens with, reproduced by the fix for it. So the script emits
  `cargo:rerun-if-changed=../../.git/HEAD` and `cargo:rerun-if-changed=../../.git/index`, and the
  honest residue is stated rather than hidden — a staged-but-uncommitted change can still move the
  dirty flag between index writes, and the `git archive` tarball has no `.git` at all, which is why
  `unknown` is a first-class value and why `BUILD-ID.txt` (below) is what the share actually trusts.
- `crates/fractadyne-app/src/sysinfo.rs:8-14` (read this pass: `APP_VERSION`, `BUILD_SEQ`,
  `version_string()`) — add `pub(crate) const BUILD_GIT` and extend `version_string()` to
  `0.2.41-beta.113 (build 1934, g1a2b3c4)`.
- `crates/fractadyne-app/src/tests.rs:599-612` (read this pass: `title_string_matches_version`,
  which today asserts the title carries `CARGO_PKG_VERSION` and a `(build N)` number) — extend to
  require the git field's **presence and shape**, and no further. It must **not** fail on `-dirty`:
  it is an ordinary unit test, so a `-dirty` assertion would turn every `cargo test` run during
  development red, including the runs §5.10's move gate depends on ("the `test result:` count must
  not fall") and P14's count-watch, both of which happen on dirty trees by construction. The
  `-dirty` refusal belongs where a dirty tree is genuinely wrong: `scripts/publish-share.ps1` and a
  `run:` checklist row, which is also where a release is actually assembled.
- `scripts/publish-share.ps1` writes `BUILD-ID.txt` (tag, sha, build seq, UTC, the four package
  sha256s) into `<Share>\builds\<tag>\`.
- `scripts/gpu-validate.ps1` gains step `00-build-id`, comparing the installed app's `--version`
  against `BUILD-ID.txt` from the folder it was installed from.

One day of work. Every existing consumer inherits it free: the crash report header
(`diag.rs:605-618`), `perf.jsonl` (`diag.rs:482-483`), the unclean-exit report (`diag.rs:686`),
`window_title()`, `--uitest` screenshot metadata.

### 6.2 What exists today, and the precise gaps

`diag.rs` already has a teed log file with `[+s]` stamps (`149-264`), a 24-entry always-on budget
ring (`58-62`, `539-556`) dumped into the crash report, a breadcrumb (`499-521`), a manifest global
(`526-530`), a crash-report composer (`601-665`), an unclean-exit marker that survives `0xc0000409`
and `0xc0000005` (`667-743`), an OOM reserve (`alloc.rs`), a hang watchdog (`827-864`) and
`perf_jsonl` (`472-490`). The frame loop emits always-on lines for the lethal band, the blind
tripwire, slow frames, starvation, mode switches and jams. There is a timestamp overlay for lining
a screen recording up against the log.

The gaps are precise, not general:

| gap | evidence |
|---|---|
| No join key | `slow frame N`, `[fd-glide] fN`, `chunk f=`, `pin-* f=` and the overlay carry a frame index; the budget ring, the LETHAL-BAND line, the manifest and the crumbs do not. |
| Coverage | The ring holds 24 entries at ~17 decisions/s ≈ **1.4 s**; the field episode ran **33 s**. |
| Missing inputs | The ring carries ms/steps/budget only — no `iter`, `eff`, `boost`, frame index, `explicit` or `building`, the last two being inputs `budget_step` and `budget_after_build_gate` actually consume. |
| Contradictory artifacts | Manifest `iter=4627` against `.fdn` `max_iter=25000 auto_iter=1`, same crash, same second (U28). |
| Everything richer is trace-gated | `FRACTADYNE_TRACE` is read once at startup through a `OnceLock` (`diag.rs:323-333`), so a field session is untraced by definition. The 2026-09-21 session contains 0 trace lines. |
| Nothing machine-reads it | Five log-reading sites, all PowerShell, all copy-or-grep-a-literal. The only parsers in the tree are `scripts/zoomtest_report.py` and `scripts/dive-capture/motion.py` (U29). |
| The log drowns | `[fd-accum] view 0: begin` (`main.rs:13418-13421`) fired 10,323 times at ~31/s for 740 s — about 65% of the crashing session's 1.06 MB — because `accum_active` is cleared again every frame the content stamp does not match (`main.rs:13374`, and on a signature change at `:13338`), so the episode re-begins and re-logs. |
| No color or normalization field anywhere | The record this section proposes must close the *engagement* half of the longest-running class in the catalog (13 incidents), and `norm_complete` (`render.rs:5741`) and the normalization window appear in **no** `diag` artifact today (grepped this pass). |

### 6.3 `FrameRecord` — the exact fields

One `#[repr(C)] #[derive(Copy)]` struct, **about 360 bytes packed** by inspection of the field list
below (identity ~16, ask ~26, reference ~32, price ~77, state ~33, signals ~28, counters ~36,
normalization ~24, plan ~30, read ~20, retreat ~8, input ~31, plus padding), written once per frame
per view at the end of `update()` after the slow-frame line (`main.rs` ~14800), so it sees the plan,
the reading and the interval together. Every size, cadence and coverage figure in §6.4 is derived
from that number and a **512-byte slot**, not from a guess; the slot is deliberately larger than the
struct so a schema addition does not re-key an existing file.

```
// identity — the join key nothing has today
frame: u64, t_ms: u32, view: u8, kind: FrameKind, schema: u16,
refusal: Option<RefusalReason>          // see below: NOT a FrameKind variant

// the ask (U28 — no always-on record today)
max_iter, auto_iter, explicit, building, gpu_iter, eff_iter, boost,
capped_frac, iter_exhausted, budget_maxed

// the reference (U6, U13, U17, U25) — the field shape was orbit_len 655 against ask 4627
ref_orbit_id, ref_len, ref_partial, ref_prec, ref_installed_frame, ref_origin,
install_trigger, sa_skip_eff, bla_on

// the price (U1, U4, U10, U22, U23)
fe_budget, wall_budget, admitted_budget, bootstrap, mode_rate, motion_rate,
band_idx, band_licence, pass_fixed_steps, nominal_steps, priced_steps

// the state (U24, U39, U51, U56) — per view, never a view-0 substitution
res_w, res_h, ss, visible_rung, motion_res, walk_sig, walk_restarted,
chunk_lo, chunk_hi, tile_idx

// the signals (U11, U12, U14, U15)
last_dt_ms, body_ms, acquire_ms, present_ms, idle_ms, repaint_requested,
present_throttle, pin_inflight, ts_state, frames_since_reading, blind_slow_frames

// the counters the app measures and throws away (U17) — each an Option, and each
// carrying the frame it describes: the readback is armed for FULL-frame iterates
// only, one in flight per view, and lands 2-3 frames late (gpu lib.rs:2274-2276,
// 424-426). Recorded as plain per-frame fields they would attribute one frame's
// rebase count to a dozen others — §2.2's "a measurement paired with the wrong
// subject", manufactured inside the instrument built to detect it.
ctr: Option<{ src_frame: u64, rebase, bla_skip, escaped_px, sampled_px,
              maxiter_capped, glitch }>

// colour and normalization — the engagement half of a 13-incident class,
// absent from every diag artefact today
norm_lo, norm_hi, norm_complete, norm_shown, colour_sig

// the plan (the output of decide())
chunk_needed, budget_confident, shrink_applied, tiles_armed, ss_cap, pass_steps,
pin_verdict, present: Real|Hold|Reproject|StaticBlack, hold_scale_oct, hold_verified

// what came back
read_src: Gpu|Wall|None, read_ms, read_steps, read_prov_frame,
read_verdict: Accept|Discard(reason)|ClampToCur

// what was attempted
retreat_reason, retreat_outcome: Applied|AlreadyAtFloor|NoActuatorReachable

// the user's input this frame (never logged today)
input: { wheel_delta, space_held, drag_dx, drag_dy, click: Option<(x,y,factor)>,
         key: Option<KeyKind> }
```

Three additions deserve their own note, because each removes a specific ambiguity:

- **The user's input stream.** Without it a replay can rerun the controllers but not the camera, so
  the 33 s approach to the 2026-09-21 loss stays unreconstructible. It is the difference between a
  controller-only regression test and a camera-and-controller one.
- **A refusal is a recorded reason, not an inferred silence.** Because `budget_note` is emitted
  *after* the build gate, a growth refused for a reference rebuild (`main.rs:13702-13710`) is
  written into the ring as an indistinguishable `" (unchanged)"` (`main.rs:13747-13752`), and the
  reason at `:13702-13710` is `diag::trace`-gated, i.e. absent from every field session. It is
  carried here as `refusal: Option<RefusalReason>` rather than as a `FrameKind` variant, because
  `FrameKind` is the *shape of the frame* — the type `Provenance` and `Plan` both carry — and a
  frame whose budget growth was refused is still a Settled or a Motion frame. `explicit` and
  `building` are recorded beside it for the same reason §6.2's gap table names them: they are the
  inputs `budget_step` and `budget_after_build_gate` actually consume.
- **A header block, written once per session** and repeated at the head of every rotated file:
  session id, app version + `FRACT_GIT`, adapter name + backend + `TIMESTAMP_QUERY` +
  `attach_bytes/sample granted of available` (`main.rs:14121-14136` — the one line that decides
  which code is under test), `tunables::status_line()`, bignum backend, window size, and the
  `session.toml` controller constants a replay needs: `max_iter`, `auto_iter`, `zoom_rate`,
  `work_budget_scale`, `min_motion_res`, `prefer_detail`, `autopilot_priority`. Without this a
  replay can be scored against the wrong code path.

Two constraints on every field, both from §4:

- Guarded quantities are populated **from the guard's own return value**, never recomputed (P10).
  `chunk_needed`, `admitted_budget`, `hold_verified`, `pin_verdict`, `escaped_px` and
  `retreat_outcome` are the values the guards returned.
- What the **consumer** reads, not the target (P10). Hence `visible_rung` and `res_w/res_h` as
  dispatched, not as requested.

### 6.4 Where it goes, at what cadence, and how it survives

Three sinks, one record.

**The encoding, stated once, because three other numbers depend on it.** Fixed-width scalars in
declared order; every enum a `u8` with `0 = unset` reserved, so §6.6.1's "a required field at its
default sentinel" check has something to test; every `Option<T>` as `(present: u8, T)` with the
payload zeroed when absent; `f64` where the app holds an `f64` and no lossy narrowing anywhere.
`#[repr(C)] #[derive(Copy)]` alone does **not** give a stable file layout for
`input.click: Option<(x,y,factor)>`, `input.key: Option<KeyKind>`, `read_verdict: Discard(reason)`
or `present: Real|Hold|Reproject|StaticBlack`, so the file format is this encoding, written and read
by generated code, and §6.6.3's round-trip test is a test of *it*.

**(1) In-memory ring — every frame, unconditionally.** `[FrameRecord; 4096]`, pre-allocated, single
writer (the UI thread owns `update()`), no allocation, no lock. 4096 × 512 B = **2 MB resident**.
The coverage property is the one that matters, and it is stated **per view**, because the record is
written once per frame per view and the slot key below carries the view: with one panel the ring
holds 4096 frames — 68 s at 60 fps, and **14–68 minutes** at the failing cadence of 1–5 fps. In dual
view each panel gets 2048 slots, so the same figures halve: 34 s at 60 fps, 7–34 minutes at the
failing cadence. Either way the ring lengthens in time exactly as the app slows down, which is the
opposite of the current 24-entry ring's behavior and covers the entire 33 s approach plus the 860 s
session that led to it. (2 MB resident buys the headroom; if it ever needs to be 1 MB, halve the
slot, not the slot count.)

**(2) `frames.bin` — a fixed-size circular file, for the deaths the panic hook never sees.**
`0xc0000409` (fastfail) and `0xc0000005` (access violation) bypass the hook entirely; only OOM is
covered today, and the rest is inferred from a surviving `session.running` marker quoting six log
lines (`diag.rs:667-743`). A **2 MB** file of 4096 fixed 512-byte slots, one positional write per
record at `((frame * 2 + view) % 4096) * 512`, **no fsync** — the page stays in cache and the file
is not deleted, so a process abort leaves the tail intact. The slot key carries the view
deliberately: keyed on the frame index alone, view 1 would overwrite view 0 every frame and dual
view — which is in scope (§1) and is one of the two open/unexplained incidents — would leave exactly
half a record on disk. On the next launch the unclean-exit path reads `frames.bin` and folds the
last N records into the report it already writes. Honest caveat: a hard power-off or a bugchecked
machine loses the tail; a process abort does not. A **device loss** is not a process death — the app
survives it and can write the record itself — so `frames.bin` is the backstop for the abort case,
not the device-loss case.

**(1b) A heartbeat row, written by the watchdog thread.** The ring, `frames.bin` and `frames.jsonl`
all have exactly one writer — the UI thread inside `update()` — which is the thread that stops in
the failure this record is credited with catching. That is fine for a *grind*, where frames still
tick at ~1 fps, and useless for a *wedge*, and MEM-38's report was "the app is no longer
responding". P19 says a judge must not run on the thread it judges. So the existing hang watchdog
(`diag.rs:827-864`, a separate `fd-watchdog` thread that already logs `possible hang` after 10 s and
re-warns every 30 s) owns a `last_record` timestamp and writes a heartbeat row of its own — kind
`Stall`, carrying the duration, the breadcrumb and the last frame index it saw — so the absence of
frames becomes a positive record with a length rather than a gap a human has to notice. It is the
one writer that is not the UI thread, it writes only when the UI thread has not advanced for N
seconds, and it is the reason a wedged session produces a red rather than a silence.

**(3) `frames.jsonl` — always on, event-triggered, rate-limited.** Not gated on
`FRACTADYNE_PERF=1`; `diag::perf_jsonl` (`472-490`) is the vehicle, with the gate moved off event
records. Write one record per frame while **any** of these holds — slow frame, lethal band, blind
episode, retreat attempted, `present != Real`, reading discarded, budget moved, mode switch, pin
stop, walk restarted, provenance mismatch — and otherwise one **per-second summary** row (min /
median / max of the numeric fields plus counts). Estimated size for a 14-minute field session: about
1,000 event rows plus about 840 summary rows at ~200 B = **under 0.4 MB**, against the 1.06 MB the
current log spends mostly on the accum flood. Rotation: 32 MB, four slots, checked mid-run —
replacing the single-slot, startup-only rotation at `diag.rs:200-203` that lets a long session
overwrite its own head.

**Cost per frame.** About 40 stores, one ring write, one page-cache-resident 512-byte `write_at`.
The honest position is that this is an *estimate* of well under 10 microseconds — under 0.06% of a
16 ms frame and under 0.001% of a 1000 ms frame — and that it must be **measured before shipping**,
by building both binaries and interleaving ABABAB median-of-3, because a single control run cannot
attribute a couple of milliseconds. That measurement is a named exit criterion in §7.1.

**Log hygiene, so the record is findable.** `[fd-accum] begin` (`main.rs:13418-13421`) becomes
edge-triggered — the flood is the episode restarting, because `accum_active` is cleared again on
every frame whose content stamp does not match (`main.rs:13374`) — with `accum_transitions` carried
as a count in the record, which is the information the flood was accidentally conveying. The issue
reporter (`main.rs:9478-9519`) attaches the `frames.jsonl` tail instead of 48 KB of log, which at
the field cadence was about 12 s of history. **What the reporter strips, said explicitly:** the
repository is public and the user's home path is their account name, so the reporter redacts the
home path from every line of the attached tail and from the header block's paths, exactly as the
site-publishing rule requires; the session id, version, `FRACT_GIT`, adapter line and
`tunables::status_line()` are kept, because they are what makes the report attributable and none of
them names the user.
Reference-build workers (`render.rs:1954`, `2239`, `3013`) get thread names so `[crumb]` stops
printing `(?)`. `DIAGNOSTICS.md`'s tables are completed — `[fd-glide]`, `[fd-accum]`, `[fd-view]`,
`[fd-cache]`, `[crumb]` and `refwaste` are all absent today.

### 6.5 How it is read back

Three readers, at three distances from the machine.

**`scripts/framelog.py`** — one tool beside `zoomtest_report.py` and `dive-capture/`, three
subcommands answering the three jobs.

- `framelog.py summarize <frames.jsonl|frames.bin|crash-*.txt>` — the scorecard of §9, plus the
  five-way discrimination U9 asks for: *timestamps never armed* (ring empty, `ts_state` pinned,
  `frames_since_reading` climbing); *armed on the wrong dispatch* (`read_prov_frame` against
  `frame`, `read_steps` against `nominal_steps`); *the bracket does not cover the work* (plausible
  `read_steps`, implausible `read_ms`); *the cost is outside the timed pass*
  (`last_dt_ms - read_ms` large and persistent); *the readings could not move the budget*
  (`read_verdict` histogram). Two of those five are not answerable from beta.112's ring. All five
  are answerable from this record. That is the specific reason to build it.
- `framelog.py compare A/ B/ --pairs 3` — the A/B instrument. Requires at least three pairs and
  reports each metric's delta against its own run-to-run variance, because single runs vary 8–14%
  (P11). It **scores the control** — every arm against every other — because a metric that cannot
  tell the right scene from the wrong one is measuring nothing.
- `framelog.py replay <frames.jsonl>` — feeds each recorded `FrameInputs` through `decide()` via the
  app's `--replay` mode and diffs the recomputed `Plan` against the recorded one, field by field. A
  field log dropped into `validation/replays/` is thereby a regression test.

**`--logcheck`** (`crates/fractadyne-app/src/logcheck.rs`) — the cheap bridge to red capability,
available in under a week and covering every gate run in the interim while the record is being
built. Every in-process harness calls it on its own log at finish **and it is runnable
out-of-process**, `--logcheck <path>` against a log left by a run that was killed, wedged or
watchdogged. That is not a convenience: a harness that wedges never reaches "at finish", so a
verdict computed only on the judged thread produces silence rather than red — MEM-68's shape, and
P19. The field loop needs the out-of-process form anyway, since `fieldcheck.py` reads logs from the
share. Rules live in a committed `validation/logcheck-rules.toml`:

| rule | bound |
|---|---|
| `⚠FRAME BUDGET IS BLIND` | 0 allowed, outside the rung that expects it |
| `⚠LETHAL-BAND FRAME` / `⚠IN-FLIGHT PASS IN THE LETHAL BAND` | allowed only in declared rungs |
| `no GPU iterate timing after 30 frames` / `timing resumed` | rate-bounded (the field session flipped 58 times in ~35 s) |
| `motion jam`, `⚠FOLD AT ANOTHER VIEW`, `reference-build storm`, `[fd-watch] possible hang` | bounded / 0 allowed |
| `[fd-accum] … begin` | rate-bounded |
| each harness's own header and verdict line | **required** — the general mechanism for "verify a harness actually ran", today asserted in only five places |

Three cautions travel with it. Match on a stable prefix token, with a unit test that each rule
matches a line the code can actually emit. Keep the tripwire's **predicate** where it is, so
`--logcheck` never becomes a second definition of the condition. And the rules file is read
**strictly**: an unknown key, an unknown rule name or a malformed bound is a load error, not a
skipped rule. That is the same decision §6.6.3 makes about the record's reader and for the same
reason — SCRIPT FORMAT v2 silently ignores unknown keys, and a typo in a rule name that silently
disarms a gate is the CL-124 / silent-default family reproduced inside the gate layer.

**`scripts/fieldcheck.py`** — reads a `gpu-validate` / `radeon-verify` bundle from the share and
emits `verdict.json` plus a non-zero exit, so the dev box reads one exit code and not a 1 MB log.
Its rules are `--logcheck`'s plus the field-only ones: every BLIND episode must be followed within k
frames by a recorded budget **decrease**; every lethal-band line must be followed by a visible
retreat; any `crash-*.txt` is RED; the bundle's build must be non-dirty and must match
`BUILD-ID.txt`; and **"no verdict line from harness X" is its own non-zero outcome**, distinct from
that harness passing and from it failing. A bundle whose `--motiontest` log simply stops is not a
bundle with nine green harnesses; P20 says a missing verdict is a failure, and the only way to keep
that true is to enumerate the harnesses the bundle was supposed to run and check each one off.

### 6.6 Keeping the instrumentation honest

An instrument that cannot be checked is the failure mode this whole document is about. Four
mechanisms.

1. **A check that the recorder recorded.** `--selftest record` — a normal group, **not** `opt_in`, so
   it runs in every unfiltered `--selftest`; `opt_in(tag)` is false without a filter
   (`selftest.rs:355-358`), which is why `deep-location` never runs. It drives 120 live frames and
   goes RED if: the record count differs from the frame count; any frame index is missing or
   duplicated; any required field holds its default sentinel; the schema round-trip is lossy; or
   `frames.bin` read back after a simulated abrupt exit is short.
2. **An anti-vacuity guard, so an empty record cannot read as a clean run.** Every consumer —
   `framelog.py`, `--selftest replay`, every harness verdict built on the record — refuses to return
   a verdict on a set that fails a richness test: at least K frames, at least one dispatching frame,
   at least one reading, at least one non-`Real` present if the session moved, `tunables: stock`
   (`tunables.rs:122-133`), and the `session:` line present. Failure is **exit 2 / VACUOUS** — never
   exit 0, and never the same code as a pass. U8's lesson is that a verdict which cannot distinguish
   "did not reach the regime" from "healthy" is worse than no verdict, so VACUOUS must also be
   distinct from FAIL.
3. **A strict schema.** A `schema` field on every row, a Rust round-trip test over every field, and
   `framelog.py --schema-check` failing on an unknown **or** missing key. Today `budget_note` lines
   are free-form and the ring test asserts only substrings (`diag.rs:960-976`), so nothing guards a
   format change against its reader — and the project has been bitten by the opposite policy
   (SCRIPT FORMAT v2 silently ignores unknown keys). The reader is strict on purpose.
4. **Per-assertion reachability.** `validation/reachability/` holds a deliberately-corrupted input
   per rule, and a `--selftest --selfcheck` / `--replay --selfcheck` mode requires each one to fail.
   This is narrower and stronger than a per-harness sabotage: the meta-gate proves a *harness* can
   fail; this proves each individual RED criterion inside `--selftest record`, `--selftest replay`
   and `pricing-props` can actually fire. `checklist_coverage.py` is extended to require a
   reachability fixture and an exit criterion for every row claiming a harness, so P9 becomes
   enforced rather than asserted.

### 6.7 Instruments for reaching the regimes

Instrumentation is not only recording. Three bounded, opt-in instruments make the regimes that kill
reachable on demand; all three are documented in `DIAGNOSTICS.md` and none may appear in a default
ladder selector.

- **`FRACTADYNE_REF_ESCAPE_AT=N`** — `Perf::ref_escape_at()`, the same shape as the existing
  `Perf::bla_drop_frames()` (`main.rs:1792-1801`): a read-once `OnceLock`, 0 = off. It truncates the
  installed orbit to N samples and marks it **complete** (`partial = false`) — which is exactly the
  field shape, `orbit_len=655 partial=false` against `iter=4627`. One place, one path, no effect when
  the variable is absent.

  **The insertion point is the whole difficulty, and it is not where the obvious reading puts it.**
  Truncating inside `install_recompute` upstream of the install bookkeeping would be seen by
  `install_collapse(old.orbit_len, res.orbit_len, res.partial)` at `render.rs:1569` — which is true
  exactly for short-and-complete, i.e. for the shape being manufactured — and the next lines
  (`render.rs:1575-1580`, read this pass) slam the budget to at most `tdr_bootstrap_steps` with
  `fe_budget_ok = false`. The field state this rung exists to recreate is a budget **frozen at
  1.515e11 with `chunk_over` false**; a bootstrap budget makes `chunk_over` true and the frame is
  chunked, which is the opposite regime. The rung would run, look busy, and test nothing.

  So the instrument sets an explicit `instrument_truncated` flag on the install result, and
  `install_recompute` skips the `big_collapse` derate for a truncation it made itself — the derate
  is a reaction to a *picker* collapse, and the picker did not collapse. The perturbation is then
  one line, declared in the record's header block, and visible to anyone reading the run. It is
  named here rather than left to implementation because "the instrument perturbs the controller it
  measures" is precisely the class §6.6 exists to prevent, and this is the instrument the largest
  workstream rests on.

  It also changes the rung's anti-vacuity predicate: reaching the regime requires the budget to have
  **stayed large**, so `fe_budget` unchanged across the install joins `bla_skip == 0` and
  `ref_len < ask/4` in §7.9's proof-of-entry. Without that term the gate can read green having
  derated itself into safety.
- **`FRACTADYNE_BLA_DROP_FRAMES`, armed outside the mode-switch block.** Today
  `bla_suppress_until[vidx]` is set only after a `prev → m` transition (`render.rs:6577-6589`), so
  `bla_skip = 0` is unreachable at a shallow mode-0 view with no crossover — which is the field
  regime.
- **`FRACTADYNE_EXTRA_GPU_LOAD=N`** — N dummy full-size passes per frame, so that with
  `desired_maximum_frame_latency: 1` the acquire of non-dispatching frames stalls. This manufactures
  the frames `present_throttle_step`'s own doc says a busy queue cannot produce
  (`render.rs:9561-9562`) and, as a bonus, frames slower than 170 ms for the pin-timeout regime
  (U3, U47). It exists because §5.1 *deletes* three vetoes and rewrites the two tests that encode
  their premise: deleting a guard on a mechanism argument is the mirror image of closing a bug on one
  (P15), so the regime must be entered before the guard goes.

**The regime-reached predicate** is read from signals independent of the timing instrument — this is
the whole lesson of U8 and U16. Reached ⟺ `!partial && gpu_iter >= 4 * orbit_len && bla_skip == 0`
**and the frame's budget was not derated by the instrument's own install**, held for at least M
frames, taken from the LIVE manifest fields that exist today (`render.rs:5520-5630`), **not** from
`last_iterate_ms`. It is buildable before `FrameRecord` lands.

Carry the caveat: the short-reference rung deliberately destroys the picture, so it must never feed
a golden or a signature gate, and a *pass* proves only that the app survives the cost shape, not that
the picker produces it.

---

## 7. The gates

Ten workstreams. Each names the classes and findings it closes, one gate with a RED criterion and a
place it measures, cost, exit criteria and risks.

A standing precondition applies to **every new constant** any of them introduces —
the per-adapter chunk-pass fixed term and its clamp, the fixed admission
ceiling, the blind latch's k, `budget_confident`'s k, `wall_budget`'s acceptance
rule, the `FrameRecord` event-trigger set, the screen thresholds: a measured engagement rate of 0,
or a stated healthy distribution, across `--livetest grand-tour`, `--motiontest` and a 20-minute
healthy dive on **both** cards, before the threshold is fixed (P8). `MOTION_UNPRICED_MAX = 2` engaged
1,323 times per autodive inside healthy pipelining; a scorecard that watches for a new latch after
the fact is not enough.

### 7.1 W1 — `FrameRecord`: one always-on structured per-frame record

**Closes.** Classes *crash & report invisibility / recovery*, the diagnosis half of *measurement
never arrives ⇒ bootstrap binds*, *verification-harness defect*. Findings U9, U15, U28, U29, U32.

**Changes.** §6.1 (build identity), §6.3, §6.4; new `crates/fractadyne-app/src/diag/frame_record.rs`
beside `diag/console.rs`; `diag.rs:58-62`'s 24-entry ring replaced by the typed 4096 ring;
`diag::budget_note` (`:539`) retained one release as an adapter then deleted;
`diag::compose_crash_report` (`:601-643`) gains a `frames:` section replacing the `budget :` block;
`diag.rs:667-743` folds `frames.bin`'s tail into the unclean-exit report; `diag::perf_jsonl`
(`:472-490`) loses the `FRACTADYNE_PERF=1` gate for event rows; rotation (`:200-203`) becomes four
slots with a mid-run size check; one emit site at the end of `update()`; new `scripts/framelog.py`.

**Gate.** `--selftest record` (§6.6.1) on the dev GPU, plus a `run:` checklist row executing
`framelog.py --schema-check` against the session's own jsonl. **RED:** record count ≠ frame count; a
gap or duplicate in `frame`; a required field at its default sentinel; a lossy schema round-trip; a
short `frames.bin` after a simulated abrupt exit. *Where:* the app's own artifacts, dev GPU.

**Cost.** ~3 days plus one measurement day for the overhead A/B. **Order:** first; nothing else here
can be validated without it.

**Risks.** Log volume — mitigated by the cadence rule and four-slot rotation. Allocation on the crash
path — the ring is pre-allocated and the OOM reserve already exists (`diag.rs:69-79`). Per-frame
cost — must be measured ABABAB, not argued.

**Exit criteria.** A 14-minute dive produces a `frames.jsonl` under 5 MB; the interleaved ABABAB
overhead measurement is under 0.5% of median frame time, with the control scored; `framelog.py
summarize` on a synthetic device-loss capture names which of U9's five mechanisms fired. **And one
bundle produced on the RX 6800 XT**, through `gpu-validate.ps1`, read end to end by `fieldcheck.py`
to a `verdict.json`, with `frames.bin`'s tail recovered after a deliberate abort **on that machine**.
W2, W3 and W9 all depend on the record, the bundle and the share loop working on the card that
fails; exercising them only on the dev box would make the first field run the first test of the
instrument as well as of the app, which is how a capture comes back unreadable.

### 7.2 W2 — One pricing authority with an un-bypassable wall backstop

**Closes.** *cost-model-blind* (15, open), *measurement never arrives ⇒ bootstrap binds* (7, open),
*composition defect*. Findings U1, U2, U5, U10, U11, U12, U22, U23, U40, U46, U49, U53.

**Changes.** §5.1 in full: M2, M3, B4, B5. `record_mode_rate`'s running minimum
(`main.rs:1637-1638`) gains a kind filter and a decay; `motion_wall_cut`'s LIFT branch
(`main.rs:1756-1765`) is bounded and kind-filtered the way the CUT already is.

**Gates.** Four, because one is deterministic, one injects the variable under test, one is the
regime, and one is the anti-latch invariant that an existing group already knows how to check.

1. `--selftest pricing-props`, extending `render/controller_props.rs`, driven from
   `validation/replays/*.jsonl`. **RED:** on any recorded window of ≥ 8 consecutive frames with
   `last_dt_ms > TDR_BUDGET_MS`, the `admitted_budget` did not decrease within k = 4 frames. This is
   verbatim the assertion the catalog records as "would have caught CL-1".
   **Anti-vacuity — and this gate needs it more than any other in the plan, because it is the gate
   for the largest open class:** if no file in the corpus contains such a window, the result is
   **exit 2 / VACUOUS**, distinct from both pass and fail. A green here on a corpus of healthy
   replays is the precise thing this document exists to abolish. The fixture that must contain one
   is named in the corpus manifest — initially `validation/replays/blind-queue-*.jsonl`, produced by
   gate 3's `EXTRA_GPU_LOAD` rung, and replaced by the first field capture carrying the CL-1
   signature as soon as one exists. *Where:* deterministic replay, CPU, CI.
2. `--selftest budget-confidence`, scoped to the case that is actually uncovered. The two existing
   checks are **not** both "a correct budget": `selftest.rs:3211-3222` injects `fe_budget = 0` (set
   at `:3159`) and asserts the first dispatch stays within `tdr_bootstrap_steps` — that is the
   *never-measured* axis, and it is close to what this gate would otherwise duplicate — while
   `selftest.rs:3556-3575` injects a converged `FIELD_BUDGET` (`:3526`) and grades sizing given a
   large budget. Neither touches a budget that was **learned large and has gone stale**: measurement
   arrived, then stopped. That is the 2026-09-21 shape and it is this gate's subject. Drive
   `build_params` with a converged budget and then no paired reading for k frames, and assert the
   frame was chunked and its dispatch ≤ bootstrap. **RED:** a frame goes out un-chunked, un-tiled
   and un-shrunk with `budget_confident == false`. Gate 1 asserts the budget decreased; this asserts
   the actuator **fired**, which is the other half and the one P4 is about. *Where:* dev box,
   offline model.
3. `--torture blind-queue` on the **RX 6800 XT through the share**. **RED:** a device loss; any
   8-frame wall-slow window with an unchanged admitted budget; a `NoActuatorReachable` outcome.
   **Anti-vacuity:** RED, not skip, unless the run recorded at least one frame with
   `last_dt_ms > 500` — otherwise it did not reach the regime and must say so distinctly (exit 3).
   *Where:* field hardware.
4. `--selftest live-res`, extended to the admission path. `admit()` is a `min()` over sources, and
   `model.min(measured)` is the arithmetic that ran a whole 1× → 1e100 dive at 30% linear resolution
   with the GPU idle at 17.8 ms/frame (CL-28 / MEM-49). The gate written for that incident already
   exists and already pins **both halves** of the invariant — bounded on the first dispatch, and
   reaching native resolution once measured. Extending it to cover `admitted_budget` costs a day and
   turns the plan's most obvious new risk from a watched scorecard line into a red-capable check.
   A watched metric is not a gate; P6 says so, and this document should not exempt itself.

**Cost.** ~6 days, most of it in M2/M3 review rather than new logic. **Order:** second; needs W1's
replay corpus and its metrics.

**Risks.** A new latch on the admission path — gated by gate 4 above and additionally watched by
"fraction of settled frames admitted below native resolution", which is how MEM-49's latch was
eventually seen. Removing the present-throttle
veto re-exposes the 2026-09-04 compositor case (CL-58/MEM-65) — mitigated because `wall_budget`
learns from `last_dt_ms` only on frames that **dispatched**, and an occluded window at ~1 Hz presents
does not dispatch; the discriminator becomes "did anything get submitted recently", not "did this
frame dispatch".

**Exit criteria.** The next field capture carrying the CL-1 signature — an episode of wall-slow
frames with a budget that does not move — replays to a **decreasing** admitted budget. Note what
this cannot be: the 2026-09-21 session itself is not replayable, because the user's input stream is
not logged today and beta.112's 24-entry ring holds ≈ 1.4 s of a 33 s episode. Only a beta.113+
capture can serve, which is why §8 makes W2's shipment conditional on one arriving. Plus:
`--torture blind-queue` green on the Radeon three runs running; zero `NoActuatorReachable` in a
20-minute dive; engagement rate 0 for the blind latch on all three healthy runs per card.

### 7.3 W3 — A price with a constant term, and a retreat that must reach an actuator

**Closes.** *actuator & retreat blind spots* (4, open), *cost-model-blind*, the residual of
*unbounded or oversized dispatch*. Findings U3, U4, U17, U47, U48, and U38 **in part only**.

It does **not** close *main-thread blocking & unbounded aggregate* (5, open), tempting as it is to
count it here. Routing the steering probe through `admit()` accounts for a
dispatch that is already bounded to ≤ 128×128 at ss = 1 (`autopilot.rs:658-664`); the probe is not
the load. The class's red-capable half comes from W1's watchdog heartbeat row and W8's `--logcheck`
rules (a grind and a wedge both become positive artifacts with a duration); its aggregate half —
concurrent export plus live path — has no controlled reproduction and is a named non-goal (§8, §10).

**Changes.** §5.2 and §5.6, including the per-adapter calibration file, the clamped learned
intercept, and the band ledger keyed per target and lane (U48).

**Gates.**

1. `--chunk-sweep` promoted from a report to a gate, and made the producer of the per-adapter
   calibration file `validation/calibration/<adapter-slug>.json`. `chunksweep.rs` contains **no
   `exit(` call at all** today; it gains one. **RED:** the measured per-pass fixed term differs from
   the calibrated value for this adapter by more than 2×, or the session-learned intercept hits its
   [0.25×, 4×] clamp, or a dimension-parity cliff above 10× reappears on any swept axis.
   **Anti-vacuity (P7):** the run first asserts that chunking
   actually happened (`TRACE=tile` `chunks=`, or the record's `chunk_needed`), because four A/Bs on
   chunking once returned a clean, confident, meaningless zero.
2. `--selftest retreat`: inject a lethal reading with every actuator at its floor and assert the
   outcome is `NoActuatorReachable` **and** that a log line exists. **RED** if a retreat reports
   success having changed nothing.
3. `--deviceloss-repro` gains a criterion, not just an exit code. It already computes a floor-window
   cost extrapolation. **RED:** the extrapolated single-dispatch cost exceeds `tdr_lethal_ms` while
   the live path would **not** have chunked. Run on both cards, from the field `.fdn`. An exit code
   without a criterion is the vacuous gate this plan exists to abolish.

*Where:* dev GPU and the Radeon via `scripts/radeon-verify.ps1`.

**Cost.** ~5 days. **Order:** third; B5 must land first or the retreat has nothing to reach.

**Risks.** A fixed term seeded too high makes every pass look expensive and collapses the walk —
hence "learned per session as an intercept", and hence "median settled walk passes per second" on
the scorecard.

**Exit criteria.** A shed to the window floor measurably reduces wall time per pass on the Radeon
(today it does not: 243 sheds at size=2 over 700 s — memory note, **not verified**);
`NoActuatorReachable` appears in the record when and only when it is true.

### 7.4 W4 — Frame-kind state machine and one owner of the walk signature

**Closes.** *coarse or unsatisfiable identity key*, *presentation ≠ render*, the walk-restart half of
*iteration starvation*. Findings U24, U39, U51, U56. (U20 is W6's, with the rest of the
content-guard presenters.)

**Changes.** §5.3: M6, B7, including the three `hold_scale_floor` call sites at `render.rs:7579`,
`7745` and `7776`.

**Gate.** Two terms, and the order of authority between them is the point of this workstream's
history.

1. **The screen, median of three pairs**, through `scripts/dive-capture/`: blank and `stale`
   fractions, control arm scored. This is a **RED term of W4's own gate**, not a later
   workstream's. The three failed attempts that produced 128–216 restarts were found by capturing
   the screen, and they are on record as *improving every per-pass metric while the screen went 8%
   → 36% blank* (P11, MEM-60). A workstream whose verdict is a per-pass counter would have passed
   all three.
2. `--motiontest` gains **A4: walk restarts per dive**, computed from the record's `walk_restarted`
   field rather than from a trace. **RED:** more than 12 restarts per dive — the measured
   post-`112a088` figure is 7–10. A4 is the *explanatory* metric: it says why the screen moved, and
   it must never be the verdict on its own.

Plus a compile-time gate: `Plan::res` being private means a new resolution writer outside the module
fails to build; and a `--selftest walk-sig` property test asserts that two plans differing in
resolution never share a sig.

**Which card.** The blank thresholds below are dev-box numbers, and P12 is explicit that these
replays are milder than the user's sessions — same seed, same location, their motion budget 6×
smaller. So one arm of the screen measurement runs on the **RX 6800 XT** through `gpu-validate.ps1`
(`radeon-verify.ps1 -Phase 5` already needs a real desktop there, so the capture path exists), and
where that is not available for a given commit the dev-box numbers are stated for what they are: a
bound on *regression*, not evidence about the reported regime.

**Cost.** ~5 days, of which M6 is the bulk. **Order:** fourth; independent of W2/W3 but wanted before
W5, since `Plan` is `decide`'s output type.

**Risks.** M6 touches the hottest function in the tree; mitigated by being byte-neutral under the
corpus and by `--selftest live-res`, which already pins the sizing arithmetic.

**Exit criteria.** Zero resolution writers outside `render/frame_plan.rs`, stated as a falsifiable
grep rather than a slogan: `rg -n 'res_scale\s*=|visible_res\[[^]]*\]\s*=|motion_res\s*=' crates/`
must return hits **only** inside `render/frame_plan.rs`. Today that pattern finds at least four
writing sites — `let res_scale` at `render.rs:6337` (pin) and `:6408` (motion),
`self.perf.visible_res[vbi] = held` at `:6436`, and `Perf::motion_res` at `main.rs:1547`. Plus: the
three-pair screen measurement green on both arms, with the control scored; `--motiontest` A4 green
over three runs; `--zoomtest`'s held-frame magnification measured on the **dive** branch for a wheel
gesture, which the harness cannot drive today.

### 7.5 W5 — `decide(inputs) -> plan`, and replay as a first-class test input

**Closes.** *verification-harness defect*. Findings U32, U35, U52, and U9's discrimination — a replay
makes the five mechanisms separable off-line.

**Changes.** §5.4: M8, B9; a `--replay <jsonl>` CLI mode; `validation/replays/` seeded with a
scripted dive, a `--motiontest` run, a `--zoomtest` run and — as soon as one exists — a post-beta.112
field capture.

**Gate.** `--selftest replay` over `validation/replays/*.jsonl`. **RED:** the recomputed `Plan`
differs from the recorded `Plan` on any frame in any field, or any replay file's declared invariants
are violated, or the per-function coverage bitmap shows any controller with zero replayed decisions
across the whole fixture set. **Anti-vacuity — three terms, not one:** exit 2 if the directory is
empty; if any file holds fewer than 200 frames; **or if no fixture in the set satisfies §6.7's
regime-reached predicate**, and — once one exists — if the set contains no field capture at all. The
seed corpus is a scripted dive, a `--motiontest` run and a `--zoomtest` run: the maintainer's own
replays, at the one location, mode and auto-iter setting U33 indicts, and P12 says they are milder
than the user's sessions by a factor of six. A corpus that can be satisfied entirely by mild runs
grades the controller only where it already works. The regime predicate is buildable before
`FrameRecord` lands (§6.7), so this term costs nothing to state now. *Where:* CPU only,
deterministic, no GPU — the first live-path gate in this project that can run in CI.

**Companion red-check.** Flip `PRICE_REPRESENTATIVE_FRAC` (`render.rs:9299`), or hard-code the
duplicated literal at `render.rs:9409` to 0.5; the fixture test must go red on a real field trace.
Today `render/motion_jam.rs:4-11` asserts the boundary with a literal 70/100 while
`render/probe_price_tests.rs:25-30` derives it from the constant, so the two definitions can split
with every test green. Two clauses travel with this. `PRICE_REPRESENTATIVE_FRAC` is a plain `const`,
not a tunable, so the flip means edit-and-rebuild, not `--set` — unlike W8's `--set TDR_LETHAL_MS=1`
recipe, which reads like the same mechanism and is not. And its doc says the **value** is beta.11
determinism-critical and must not move without that lens: so the sabotage arm is a scratch build
that never blesses a golden, never feeds a baseline, and never runs inside a release gate. It exists
to prove the fixture can go red, and its binary is thrown away.

**Cost.** ~7 days. **Order:** fifth. **Risks.** M8 is the highest-risk refactor in the plan;
mitigated by stage-at-a-time moves, corpus byte-identity per stage, and leaving the reference
lifecycle outside the pure boundary.

**Exit criteria.** Every harness's controller is the app's; `grep -c SETTLE_DELAY` finds one
definition; a recorded session replays to a bit-identical plan stream.

### 7.6 W6 — Provenance, content, and the screen

**Closes.** *stale or misattributed measurement*, *presentation ≠ render* (10, open), the hold half
of *normalization source & wrong statistic*. Findings U14, U19, U20, U42, U43, U45, U54, U57, U58,
U59.

**Changes.** §5.5.

**Gates.** Two, one of them on the screen.

1. `--selftest provenance`: over a 300-frame scripted dive, **RED** if the provenance-mismatch
   counter is non-zero, or any frame displayed a hold with `hold_verified == false`, or any reading
   was applied to a consumer whose `read_prov_frame` differs from the frame it steered, **or the
   discard rate exceeds its bound** — readings dropped for a provenance or staleness mismatch, as a
   fraction of readings published. That last term is U54 and P13: a rule that silently discards
   every reading produces no mismatches at all, so a gate counting only applied readings would be
   greenest exactly when nothing is being measured. Additionally, `--uitest`'s deep "frame not
   blank" check (`uitest.rs:1383-1394`, `deep_ambiguous` for `RenderMode::Floatexp`) is promoted
   from WARN to FAIL once a per-adapter reference screenshot exists (§7.8).
2. **Screen-level**, wired into `scripts/release_checklist.py`, which today contains no
   `dive-capture` row at all. The scorers are `blank`, `flash`, `flat` and a new one the Python set
   lacks: **`stale`** = a capture pixel-identical to the previous one while the *recorded view
   moved* — computable only because the record carries frame index and view span. `stale` is the
   signature of the 50-octave smear (MEM-50) and of a frozen pin: the exact failures U39 and U44
   describe, which a blank score cannot see because a smear is not blank. **RED:** median-of-three
   blank fraction above 7% (the measured post-`112a088` band is 1–7%; single runs vary 8–14%, hence
   three pairs), or any of flash/flat/stale above its threshold, or a three-run spread wider than
   the calibration. *Where:* the screen, via PrintWindow by PID, **with one arm on the RX 6800 XT**
   through `gpu-validate.ps1` — the failures this gate grades (MEM-60's 36% blank, MEM-61's
   flat-color pan) were reported from that machine, and a blank-fraction threshold blessed only on
   the dev box is a threshold calibrated in the mild regime (P12). Where a commit cannot get a
   Radeon arm, the dev-box numbers bound regression only and the run says so.

   The repro trap is part of the gate: the run's own log must carry the bignum-backend line the
   fixture declares. Copying only `fractadyne.exe` out of the accelerated dist drops the MPFR DLLs
   and scored the first beta.110 baseline at 3% blank against the user's 35%.

**Cost.** ~6 days. **Order:** sixth, and the dependency on W4 is **hard, not soft**: `Provenance`
carries `FrameKind` and `WalkSig`, which do not exist until §5.3 creates them. The half that does
not wait is already elsewhere — `ReadingProvenance` (frame, view, `pass_steps`, res, ss) lands with
W2's B4, because `budget_confident` is defined against it. So W6 is the *widening*, and there is no
interim in which `Provenance.kind` holds a placeholder. §5.5 and §8 state the same order.

**Risks.** `CONTENT_MIN_ESCAPED` (U57) — see §5.5. Mitigation is a six-view recalibration in the
middle of the range.

**Exit criteria.** Zero provenance mismatches over a 20-minute dive; blank fraction under 7% over
three pairs; `hold_verified` has a consumer that is not a `format!`.

### 7.7 W7 — Typed capabilities and a settings layer that cannot persist a lethal configuration

**Closes.** *actuator & retreat blind spots*, *crash & report invisibility / recovery*. Findings U18
and U1's capability latch.

**Changes.** §5.6 and §5.7.

**Gate.** `relaunch_policy.rs` extended — it has four tests today, all about policy, none about
survivability. **RED:** given a recorded `SessionOutcome` whose admitted price exceeded the wall
budget at the loss, the restored configuration's admitted price still exceeds it. Plus
`--selftest settings-quarantine`: **RED** if a quarantine occurs without a user-visible notice.

**Cost.** ~3 days. **Order:** seventh; needs W2's `admitted_budget`.

**Risks.** The only user-visible behavior change in the plan; a silent quarantine is worse than
none, which is why the notice is in the RED criterion.

**Exit criteria.** A relaunch after a recorded loss opens at a configuration whose admitted price is
below the wall budget at which the previous session died, and says what it changed.

### 7.8 W8 — Turn the report-only harnesses into gates that can go red

**Closes.** *verification-harness defect / gate blind spot* (16, open) and, with W1–W3 and W6, the
five open classes with no check that can go red. Findings U8, U16, U21, U26 (its detect half only),
U29, U30, U31, U34, U35, U36, U44.

**Changes.**

- `--autodive`'s verdict rebuilt on the **record** — wall-slow frames, retreat outcomes,
  `NoActuatorReachable` — instead of `perf.last_iterate_ms[0]` (`autopilot.rs:1344-1360`, exit at
  `:1511-1512`). Three distinct codes replace the current two: **0** reached and survived, **2**
  reached and the budget did not move (a real RED), **3** not reached (vacuous). Fix the in-tree doc
  drift while there: `torture.rs:554`'s rung motivation tells the operator the flag "exits 3 if no
  lethal reading occurs", while the code exits 2 and `classify` maps 2 to `FailAssert`
  (`torture.rs:647-663`).
- **`--motiontest` gets the same three codes**, for the same reason. It already computes a VACUOUS
  term — "only N interacting chunk-eligible frames … the regime was not reached"
  (`motiontest.rs:226-229`) — and then discards the distinction, because `motiontest_verdict` exits
  `if pass {0} else {2}` (`:271`), the identical code a real A1/A2/A3 assertion failure produces. A
  harness that can tell "did not run the experiment" from "ran it and failed" and then throws the
  answer away is U8's lesson with the evidence already in hand.
- Exit codes and criteria for `--zoomtest` (`design/live-zoom-smoothing.md:215-228` already specifies
  the matrix: max ≤ 50 ms, frames > 100 ms = 0, held max ≤ 1 octave), `--chunk-sweep`,
  `--deviceloss-repro`. `--reusetest`, `--divetest`, `--frametest`, `--juliadive` and `--dualsettle`
  get either a criterion or an explicit REPORT-ONLY banner and are removed from any checklist row
  implying a gate. Note the trap: adding `crate::exit` puts a harness on the choke point that
  disarms `session.running`, which is correct and must be checked.
- `--motiontest` asserts `blank_walks_total` (computed and printed at `motiontest.rs:220-223`, with
  no matching `fails.push`) and the held-magnification maximum.
- `--livetest` gains a second oracle at 4× the ask, so an iteration-starved view is no longer black
  on both sides (U34); `capped_frac` and `iter_exhausted` enter the verdict from the record
  (today `orbit_len` and `PARTIAL` are context only, `livetest.rs:769-778`). This half is cheaper
  than it looks: both fields are already live app state with real consumers — `Perf::view_resolved`
  (`render.rs:3773`, `3779`) and `limit_status` (`ui/menus.rs:1404`, `1409`), the latter red-gated by
  `limit_status_matches_measured_regimes` (`:1819`) — so the work is wiring a verdict to a
  maintained measurement, not building one.
- **Checklist enforcers.** Add `planned:` rows for torture increment 2, the `--zoomtest` P-G matrix
  and TODO T-6, so `checklist_coverage.py` reports non-zero OUTSTANDING — the class is fully
  implemented (`checklist_coverage.py:10-12`, `171-172`, `233-235`) and the file contains none. Add a
  `run:<cmd>` class requiring a recorded exit code **from this release's binary**, and move the
  device-loss row onto it. Precisely: the Deep-zoom area has eight enforcers
  (`release_checklist.py:686-693`), six of them `selftest:` rows that do resolve to real checks;
  the claim here is scoped to the **device-loss regime**, which is enforced by exactly one of them,
  `("Deep zoom", "harness:--autodive-home")` at `:693` — and `harness:<flag>` means only that a flag
  exists in the argument parser (`release_checklist.py:657-661`). Add a `dive-capture` row while
  there; the file contains none today.
- `--selftest` prints which `opt_in` groups did **not** run, and a checklist row requires each to have
  run green once per release.
- `checklist_coverage.py` asserts `validation/golden/BLESSED-GPU.txt` against the declared reference
  adapter, and `--selftest --bless` requires a new `--bless-new-adapter` to change the adapter
  (`selftest.rs:6051`).
- **Per-adapter baselines**, so something can go red on the card that fails: `validation/golden/<adapter-slug>/`
  and `benchmarks/bench-matrix-baseline-<adapter-slug>.json`; delete `|| !same_gpu` at
  `bench_matrix.rs:732` and make "no baseline for this adapter" a distinct, loud, non-passing
  outcome; per-adapter tolerance selection at `selftest.rs:5969-5975`; and
  `scripts/gpu-validate-expected.json` declaring each step's expected exit set per adapter, so
  `gpu-validate.ps1` can aggregate instead of always exiting 0 with prose explaining away the reds.
- **A red-capable check for the rebase counter's vendor dependence (U26's detect half).**
  `--gputest` already grades op families per backend; the rebase and BLA-skip counter arithmetic
  joins that set, so "this counter does not mean the same thing on this backend" becomes a reading
  rather than a standing caveat. That is what makes "detect, do not fix" an honest disposition
  instead of an unassigned finding — especially now that §5.2 keeps the counter out of `admit()`.
- `--logcheck` and `validation/logcheck-rules.toml` (§6.5), called by every in-process harness
  against its own log **and runnable out-of-process** over a log a killed or wedged run left behind
  (P19, P20); "no verdict line from harness X" is a distinct non-zero outcome in `fieldcheck.py`.

**Gate.** A meta-gate, because this workstream's product *is* gates: `scripts/gate_selfcheck.ps1`
runs each harness named in the checklist against a deliberate sabotage — a `--set` override known to
break it, or a corrupted golden — and is **RED if any of them still exits 0**. One trap to avoid
inside it: `--selftest` does not *refuse* to run under an override; it emits a failing check,
"tunables are stock (no --set overrides)" (`selftest.rs:3253-3260`), inside the `live-res` group. So
a `--set` sabotage of `--selftest` goes red on the stock check rather than on the thing being
sabotaged, and the meta-gate passes for the wrong reason. `--selftest`'s sabotage arm is therefore a
corrupted golden or a reachability fixture, never a `--set`. Beneath it sits the per-assertion
reachability fixture set of §6.6.4, which is the stronger claim.

**Red-check.** `--set TDR_LETHAL_MS=1` — an existing recipe that produced 46 sheds under `--livetest`
— must turn a `--livetest` run RED through `--logcheck`, not merely noisy.

**Cost.** ~6 days spread across the other workstreams; each new gate lands with the change it grades.
**Order:** continuous; the `--autodive` verdict rebuild specifically after W1.

**Risks.** Turning informational reds into failures will surface pre-existing failures — `--uitest`
step 30 was red for weeks, including a shipped release, normalized as "the known pre-existing
failure". Budget for that: the first `gate_selfcheck` run is expected to find several, and each must
be **filed** rather than re-normalized.

**Exit criteria.** Every harness in the checklist returns non-zero on its sabotage arm; every
assertion has a reachability fixture that has been observed red; `--autodive` distinguishes pass /
fail / did-not-reach; `checklist_coverage.py` reports a non-zero OUTSTANDING count.

### 7.9 W9 — Reach the regime that has killed every device, on the card that fails

**Closes.** *reference lifecycle*, *verification-harness defect* (G2), *cost-model-blind*. Findings
U6, U7, U13, U25, U33, U41, U50, U55.

**Changes.** §6.7's three instruments and the regime-reached predicate — including the
`instrument_truncated` flag that keeps `install_recompute`'s collapse derate from neutering
`REF_ESCAPE_AT`; §5.8's fitness rule behind its tunable; new `--torture` rungs
`escaped-ref-shallow` (the field geometry from the share's crash view — 1676×1295, ss=2, mode 0,
~1.76e6×, **auto-iter ON** via `--autodive-iter 0`, which exists at `main.rs:5929-5932` and
`help.rs:643` and which no gate passes today), `auto-iter-deep`, `crossover-hold` (G1),
`zoom-out-crossover` (G6), `queue-sat` (`EXTRA_GPU_LOAD`), `motion-mode1` (CL-165's unreproduced
`--motiontest` loss, with a regime assertion rather than a repro), `click-jump-deep`.
`torture/tests.rs` already asserts ladder shape (unique ids, prerequisites earlier, skip ≠ pass) and
is extended for the new rungs.

**Why auto-iter ON, against the measurement that set the default.** `--autodive`'s help text records
the reason it defaults to an explicit count: *"the live path caps auto-iter lower for
responsiveness, so auto-iter frames are too cheap to reach the lethal band (measured: 19.5 ms peak
over 900 s)"* (`help.rs:643`, read this pass). That measurement stands, and it is exactly why this
rung pairs auto-iter with `REF_ESCAPE_AT`: what makes an auto-iter frame cheap is a *fit* reference,
where the nominal step count is the cost. With a short escaped reference the same nominal count
costs 10–70× more per step, which is the 2026-09-21 shape — a shallow view, auto-iter on, a budget
sized for a per-step rate the frame no longer runs at. The rung tests the cost shape the field
produced, not the one the explicit-count default manufactures. If it still peaks at tens of
milliseconds with the instrument armed, that is a finding about the instrument, and it must be
reported as vacuous rather than as a pass.

**The field loop, concretely.** The largest item here is also the one with the most round-trip
latency, so the loop is named rather than assumed:

```
dev box              cargo build -j1  →  scripts\publish-share.ps1
                        ↓
share  D:\share\Fractadyne\builds\<tag>\   + BUILD-ID.txt + TEST-PLAN.md
                        ↓
RX 6800 XT box       one command: gpu-validate.ps1 -Label rx6800xt
                     (installs the accelerated zip, hermetic config dir)
                     radeon-verify.ps1 -Phase 5      (needs a real desktop)
                     python fieldcheck.py <bundle>
                        ↓
share  results\<tag>\rx6800xt-<utc>\{verdict.json, summary.txt, app.log, crash\}
                        ↓
dev box              reads one exit code, not a 1 MB log
```

Turnaround target: publish before the user's evening, verdict on the share by the next morning.
Nothing in this loop needs CI (`ci.yml` is `workflow_dispatch` and has no GPU) and nothing needs the
dev box to reach the Radeon box. The later automation is TODO T-6: `scripts/job-watcher.ps1` running
in the **logged-on desktop session** — remoting alone usually cannot create a swapchain, or lands on
a software adapter and gives plausible timings that describe nothing. Job files carry **parameters,
not commands**, the watcher invokes only a whitelisted script, and anything unrecognized is a
**refusal**, never a skip.

**Gate.** `--torture escaped-ref-shallow` on the **RX 6800 XT through the share**. **RED:** a device
loss; ≥ 8 consecutive wall-slow frames with no retreat outcome; or a recorded `rebase / sampled_px`
above 4 while `chunk_needed == false`. **Anti-vacuity, and this is the crux:** RED — not skip, not
pass — unless the run recorded at least one frame with `bla_skip == 0`, `ref_len < ask/4`, **and a
budget the instrument's own install did not derate**. That third term is not decoration: without it
the rung can satisfy its entry test while sitting at a bootstrap budget (§6.7), which is the
chunked, safe regime and precisely not the one under test. All three together are the proof the
regime was entered. `--torture`'s own ladder header states that a green run does
**not** cover this regime (`torture.rs:211-217`); after this workstream it does, or it goes red
saying it did not.

**Cost.** ~8 days, the largest single item. **Order:** after W1–W3, but its harness rungs can be
built in parallel from day one, since they are composed of flags that already exist.

**Risks.** U6's fix turns an existing test red by design (`reuse_tests.rs:82-95`) — rewrite, do not
delete, and watch the test count. The instrument perturbs the thing it measures: a truncated orbit is
not a naturally escaped one, so a pass proves the app survives the cost shape, not that the picker
produces it. That is acceptable — the cost shape is what killed the card — but the rung must never
feed a golden.

**Exit criteria.** A run that provably entered `bla_skip == 0` with a short escaped reference and
survived, three runs running, on the card that has lost the device twice; and the fitness tunable's
flip conditions met (rebuild rate on the grand tour within 10% of beta.112, goldens byte-identical,
`--bench-matrix` 0 algorithmic drift).

### 7.10 W10 — Log hygiene, so the record is findable

**Closes.** The field-observability fragilities. Supports U29, U32.

**Changes.** §6.4's hygiene paragraph.

**Gate.** `--selftest log-budget`: over a 300-frame scripted dive, **RED** if any always-on category
exceeds N lines per second, or if any `[fd-*]` prefix present in the log is absent from
`DIAGNOSTICS.md`'s tables. That second clause is a documentation check that can genuinely go red.

**Cost.** ~2 days. **Order:** alongside W1.

**Risks.** Minimal; the only trap is that an edge-triggered `begin` could hide a genuinely flapping
predicate, so the record carries `accum_transitions` as a count.

**Exit criteria.** A 14-minute session's log under 300 KB with the accum share under 5%; no
undocumented prefix.

### 7.11 Class × gate coverage, before and after

The headline claim of this document is that the **five of the nine** open classes with no
red-capable check go to zero — with two of those five reaching only *partial* coverage, named in the
rows below and in §10, because their residual halves have no controlled reproduction. (Nine, not
eight: §2.1 bolds nine open classes, the catalog bolds the same nine, and
`findings-verifiability.md`'s summary paragraph miscounts against its own table.) The claim is only
demonstrable in this shape.

| class (count, state) | red-capable today? | the gate that will exist | W |
|---|---|---|---|
| **cost-model-blind** (15, open) | **none** | `--selftest pricing-props` (budget must decrease within k of 8 wall-slow frames); `--torture blind-queue` / `escaped-ref-shallow` on the Radeon; `--chunk-sweep` fixed-term criterion | W2, W3, W9 |
| **measurement never arrives ⇒ bootstrap binds** (7, open) | partial — `live-res` drives the app's own `build_params` at `fe_budget = 0` (`selftest.rs:3211-3222`), so the *never-measured* axis is covered; the **learned-then-stale** axis is not | `--selftest budget-confidence` scoped to learned-then-stale (asserts the actuator fired); `--logcheck` bound on starve/resume pairs | W2, W8 |
| **iteration starvation** (11, open) | **none** | `--livetest` second oracle at 4× the ask + `capped_frac` / `iter_exhausted` FAIL terms; the screen gate's flat fraction | W8, W6 |
| **presentation ≠ render** (10, open) | partial, one regime | the screen gate's blank / flash / flat / **stale**, median-of-three; `--zoomtest --gate` held-max; `--motiontest` blank-walk term | W6, W8 |
| **main-thread blocking & aggregate** (5, open) | effectively none | → **partial**: the watchdog thread's heartbeat row makes a *wedge* a positive record with a duration (the UI thread is the record's only other writer, so a grind is visible and a wedge would otherwise be a gap); `--logcheck` on `[fd-watch] possible hang`, out-of-process; the probe accounted for in `admit()`. The **aggregate** half (MEM-37, concurrent export) stays uncovered — no controlled reproduction, named non-goal | W1, W8, W3 |
| **verification-harness defect** (16, open) | partial | `gate_selfcheck.ps1` sabotage arm; per-assertion reachability fixtures; `--logcheck` required-line rules; `planned:` and `run:` enforcer classes | W8 |
| **driver / GPU fast path / upstream** (5, open) | partial, unusable where it matters | per-adapter goldens and bench-matrix baselines; `gpu-validate` aggregate exit against a declared expected-exit set | W8 |
| **actuator & retreat blind spots** (4, open) | **none at system level** | `--selftest retreat` (`NoActuatorReachable` + a log line); `--deviceloss-repro` criterion; the record's `retreat_outcome` asserted by every regime rung | W3, W1 |
| **open / unexplained** (2, open) | **none** | → **partial**: the `motion-mode1` rung (CL-165) with a regime assertion, so a run that cannot enter mode-1 motion says so instead of passing. Issue #3 (dual view) gets **nothing** — unreproduced in 12 trials, deliberately not scheduled (§8), and the honest state stays OPEN-AND-UNREPRODUCED | W9 |
| stale / misattributed measurement (7) | partial | `--selftest provenance`; replay fixtures pin the pairing | W6, W5 |
| unbounded / oversized dispatch (9) | yes (offline) | unchanged, plus "assert chunking happened" on every chunking A/B | W3 |
| guard scope / capability gating (9) | partial | unchanged, plus `chunk_ok` / `chunk_fe_ok` recorded, logged and asserted per adapter | W7, W8 |
| coarse / unsatisfiable identity key (6) | partial | `Plan::res` private (a compile-time gate); `--selftest walk-sig`; replay pins the sig composition per frame | W4, W5 |
| normalization source & wrong statistic (13) | rules yes, engagement no | the record carries `norm_lo/hi/complete/shown` per frame; engagement asserted on a real dive | W1, W6 |
| reference lifecycle (16) | partial | `--selftest ref-fitness`; `escaped-ref-shallow` asserts `ref_len < ask/4` was entered | W9 |
| UI reflow → render (3) | yes | unchanged, plus `--logcheck` on `panel resize` | W8 |
| numeric representation limit (8) | yes on the dev box, **no** where it matters — `--gputest` found CL-108 and is red on every NVIDIA backend by construction, and CL-108 itself is open behind a workaround | per-adapter expected-exit sets, so `--gputest`'s known red becomes a *declared* red and a new one is a failure; the rebase/BLA-skip counter arithmetic joins its op families (U26) | W8 |
| perturbation & formula correctness (5) | yes (offline), depth ceiling | unchanged; the ceiling is a named non-goal | — |
| steering & search logic (9) | yes (pure) | `choose_goal` joins the replay set, so a field dive becomes a steering fixture | W5 |
| retracted / refuted diagnosis (6) | n/a | n/a | — |
| composition defect (3) | partial | replay drives the composition (`present_throttle_step` → `wall_shed_now` → `measurement_starved`) from one recorded stream, which unit tests in isolation cannot see | W5 |
| path divergence (3) | **none** | `--logcheck` required-line rules make a mover that skips the common finisher leave a missing line | W8 |
| crash & report invisibility / recovery (5) | partial | `--selftest record` (`frames.bin` survives an abrupt exit); `relaunch_policy.rs` survivability test | W1, W7 |
| silent default / unread value (2) | yes | unchanged, plus the job schema's refuse-unknown-keys rule | W9 |
| heuristic tuned in one direction / at one depth (3) | partial | the screen gate's three depth fixtures plus a shallow control — calibrate in the middle, not at the extremes | W6 |
| file, format & session contract (4) | yes | unchanged, plus the record's schema version and strict reader | W1 |
| coloring quality & mapping (4) | partial | the screen gate's flat and flash fractions on a real dive | W6 |
| miscellaneous (11) | partial | unchanged | — |

---

## 8. Sequencing

Three betas with a designed failure mode, then the rest. Beta boundaries matter here because the
ladder is **about 52 working days** for a solo maintainer with `-j1` builds — the ten workstreams
sum to 51 (3 + 6 + 5 + 5 + 7 + 6 + 3 + 6 + 8 + 2) plus W1's measurement day — two to three months
part-time, and that is the plan's weakest axis. Release boundaries make "abandoned half-way" a
named, harmless, already-shipped state rather than a risk to argue about.

### beta.113 — evidence only, no controller reaction

| item | from |
|---|---|
| Build identity (`FRACT_GIT` with its `rerun-if-changed` directives, `BUILD-ID.txt`, `gpu-validate` step 00, the `tests.rs:599-612` presence assertion, the `-dirty` refusal in `publish-share.ps1`) | §6.1 |
| `FrameRecord` M0 + B1: the ring, `frames.bin`, `frames.jsonl`, the crash-report `frames:` section, `scripts/framelog.py` | W1 |
| Log hygiene: edge-triggered accum, four-slot rotation, `DIAGNOSTICS.md` tables, thread names | W10 |
| The blind-tripwire reset fix (decrease only) and per-view counters — report-only, no actuator | W2 (partial) |
| The regime instruments (`REF_ESCAPE_AT`, `BLA_DROP_FRAMES` armed outside the switch, `EXTRA_GPU_LOAD`) and the `escaped-ref-shallow` rung, on stock beta.112 controller logic | W9 (partial) |
| `--logcheck` and `validation/logcheck-rules.toml`; the `planned:` and `run:` checklist rows | W8 (partial) |
| The field loop: `publish-share` → one command on the Radeon → `fieldcheck.py` → `verdict.json` | W9 |

Every item is red-gateable on the dev box alone if the field run slips. Nothing here changes what the
app *does*.

### beta.114 — the reaction, if and only if the evidence arrived

W2 in full (M2, M3, B4 with the `Admission` token, the fixed ceiling and `ReadingProvenance`, B5
with its P18 audit and screen measurement, `budget_confident`, the wall dead-man); W3 (the constant
term with its per-adapter calibration file, the retreat outcome, the pin-timeout demotion, the probe
routed through `admit()`); the screen gate with its thresholds and three-pair discipline; §5.8's
reference fitness **behind a tunable, default off**. Re-run `escaped-ref-shallow` on the Radeon:
survival on stock-new where stock-old produced the signature is the proof.

**The proof standard for that one comparison, stated, because §9's standing rule cannot apply.**
Three pairs minimum with the control scored is right for every metric on the scorecard, and it is
the wrong instrument here: three "before" arms means three deliberate device losses on the user's
card. So a device-loss survival test is scored as **one before-arm and three after-arms** — the
stock-old signature reproduced once (which is what W9's anti-vacuity already proves), then three
stock-new runs that provably entered the regime and survived. The asymmetry is deliberate and its
cost is stated: a single before-arm cannot distinguish a fix from a flaky reproduction, which is why
the *entry* proof, not the survival, carries the weight.

**The designed failure mode.** If the beta.113 evidence did not arrive — the rung never reached the
regime, or the record is inconclusive — beta.114 ships the screen gate and the verifiability work
only, and the pricing reaction waits. That is a planned state, not a slip, and it is how P16 becomes
a schedule rather than a promise.

### beta.115 — close the loop

W4 (M6, B7); W6 (the `Provenance` widening, the settled compose branch, the coarse-preview gate,
`hold_verified`'s first real consumer); W7 (actuators, the settings quarantine); W5's `--selftest
replay` with **the first field capture carrying the CL-1 signature** checked in — not the
2026-09-21 session, which cannot be replayed because the input stream was never logged and the
24-entry ring holds ≈ 1.4 s of a 33 s episode; §5.8's tunable default **on**, once its flip
conditions are met; W8's per-adapter baselines and the `gpu-validate` aggregate exit.

### After

W5's M8/B9 (the `decide` lift and both mirror deletions) and the T-6 job watcher. Explicitly **not**
scheduled: the aggregate-load case (MEM-37, the second half of U38) beyond the probe's admission,
because no controlled reproduction exists and it is a different failure shape; dual view (issue #3),
unreproduced in 12 trials; cross-vendor arithmetic (U26) — detect only, with the detection itself
now red-capable through `--gputest` (W8); and **MEM-61's `[0, step]` motion-chunk contract**, which
is a one-predicate bug for the ordinary queue rather than an architectural change, and whose interim
answer here is detection (§5.9, §10).

### Dependencies, and what each step unblocks

- W1 unblocks everything. W2's replay gate, W4's restart count, W6's stale score, W8's `--autodive`
  rebuild and W9's anti-vacuity predicate all read the record. (W9's predicate is the exception that
  can be built first, from the LIVE manifest fields that exist today — §6.7.)
- B5 (the un-suppression) must precede W3, or `NoActuatorReachable` is the normal answer.
- W2's `admitted_budget` must precede W7, or the quarantine has no price to compare.
- W4's `Plan` must precede W5, since it is `decide`'s output type, and **must** precede W6, since
  `Provenance` carries `FrameKind` and `WalkSig`. The part of W6 that cannot wait is not in W6:
  `ReadingProvenance` ships inside W2's B4, because `budget_confident` is defined against the
  reading's `pass_steps` (§5.1, §5.5). Three places in this document say this; they agree.
- The minimum set that changes the odds on issue #1 is **W1 + W2 + W3 + W9**, about 23 days
  including W1's measurement day. Of those, W1 alone changes what the *next* field failure can tell
  you.

### The 2026-09-21 budget stall — disposition

The instrumentation exists (beta.112's ring, `diag.rs:58-62`, `539-556`; the `FRAME BUDGET IS BLIND`
tripwire, `main.rs:14711-14748`). The reaction was deliberately withheld, and correctly.

**What ships:** the wall-clock dead-man of §5.1 — the blind latch arms the chunker, not the budget,
with the clear-condition stated (a frame whose wall interval is under half `tdr_budget_ms`). It
requires no theory of which mechanism fired, which matters because mechanism (d) is unmeasurable by
construction.

**What must be in hand first — all four:**

1. A beta.113+ record covering the **whole** slow episode, from the RX 6800 XT. Today's ring is 24
   entries ≈ 1.4 s at ~17 decisions/s; the episode ran 33 s.
2. `--chunk-sweep` on the RX 6800 XT at the field geometry — the per-card constant term, and the only
   way to test whether RDNA2 Vulkan places the pass timestamps where we assume. Plausible `steps=`
   with implausibly small `ms=` is the signature.
3. The `escaped-ref-shallow` rung reaching the regime on that card at least once, on **stock
   beta.112 logic**, producing the field signature. Without this there is no control that can express
   the variable under test.
4. A measured engagement rate of 0 for the latch on three healthy runs per card.

If (1) comes back with the record showing timestamps never armed, that is mechanism (a) — the timing
machine never returned to Idle (gpu `lib.rs:2266-2269`). The dead-man still ships unchanged; a
second, separately gated change — re-arming independent of `Idle` (U14) — then becomes the next item,
and not before.

---

## 9. How we will know

All computed by `framelog.py summarize` from the record, so the same numbers appear in a harness run,
a dev A/B and a user's field capture. Three pairs minimum for any comparison; the control is always
scored. The one stated exception is the device-loss survival test, where three "before" arms would
mean three deliberate device losses on the user's card: that comparison is one before-arm and three
after-arms, with its cost written down in §8.

| metric | baseline (source) | target |
|---|---|---|
| Consecutive wall-slow frames with an unchanged admitted budget | **20** (field, 2026-09-21; budget frozen at 1.515e11 through 200–1027 ms frames) | 0 |
| BLIND episodes followed by a budget **decrease** within k frames | **0 of 4** | 100% |
| Lethal-band lines fired during a fatal episode | **0**, while `slow frame` fired 20 | ≥ 1, each followed by a visible retreat |
| Blind episodes per hour of dive | 1 episode of 33 s in a 14-minute session; the tripwire recorded 339 decisions in 20 s with 0 false trips | 0, and any episode fully recorded |
| Starve/resume pairs per minute | 58 in ~35 s ≈ 99/min | baseline it on three healthy runs per card first, then assert at **2× the healthy 95th percentile** — a fixed "< 5/min" would have no derivation, and §7's standing precondition forbids fixing a threshold before the healthy distribution is known |
| Record coverage of an episode | 24 entries ≈ 1.4 s of 33 s | ≥ the whole episode |
| Fraction of dispatching frames with a provenance-matched reading | **unmeasurable today** — nothing records which dispatch was timed | measure it on the first three healthy runs, publish that as the baseline, then assert **no worse than the baseline minus its run-to-run spread**, with the shortfall attributed. No fixed fraction ships before the distribution is known (§7's standing precondition), and a round number like 0.9 chosen in advance is exactly that |
| `NoActuatorReachable` occurrences | unmeasurable today; MEM-38's session would read 100% | 0 |
| Walk restarts per dive | **7–10** post-`112a088`; 128–216 in the three failed attempts | ≤ 12 |
| Screen blank fraction (3 pairs) | **1–7%** post-`112a088`; 8–14% run-to-run variance | ≤ 7%, asserted |
| Screen `stale` fraction | not measured today | baselined, then asserted |
| Held-frame max magnification | printed by `--zoomtest`, asserted nowhere; design target ≤ 1 octave | ≤ 1 octave, asserted |
| Rebase per sampled pixel, session 95th percentile (the counter is full-frame only and lands 2–3 frames late, so it is a session statistic, not a per-frame one) | **~7 wraps/px** at 1.76e6× (25–33 M/frame, `bla_skip=0`, `orbit_len=655` against ask 4627) — memory note, **not verified in code** | **< 1.0 outside a declared rung**, and any frame above 4 with `chunk_needed == false` is W9's RED |
| Fraction of settled frames admitted below native resolution | the MEM-49 latch ran **9% of the pixels** for a whole dive at 17.8 ms/frame with the GPU idle | **gated** by `--selftest live-res` extended to the admission path (W2, gate 4), *and* watched here as the anti-latch canary. A watched number alone would have been P6's own mistake |
| Open classes with no check that can go red | **5 of 9** (§2.1 and the catalog both bold nine open classes; `findings-verifiability.md`'s summary paragraph says eight and miscounts its own table) | 0 of 9, with two of the five reaching *partial* only — the aggregate half of main-thread blocking, and issue #3 inside open/unexplained — both named non-goals |
| Log bytes per minute / accum share | 1.06 MB per 14 min, **65% accum** | < 300 KB, < 5% |
| dev-box build → Radeon verdict on the share | days, hand-assembled | ≤ 24 h |
| Device losses per field session at the field geometry | 2 in ~5 weeks, both RX 6800 XT | 0 across 3 sessions ≥ 30 min — **and read it for what it is**. Against a base rate of two losses in five weeks, three half-hour sessions cannot distinguish a fix from luck; an error that runs in your favor is the one you will not notice (MEM-77). A green here means *the regime was entered and survived* (W9's entry proof carries that), and it does **not** mean issue #1 is closed |
| `test result:` total | a **`test result:`-line** count from a full `cargo test` run, not a `#[test]` grep — the `#[test]` counts on `4e86e0e` are 486 app / 117 core / 34 gpu / 20 state, against a beta.111 snapshot of 479 / 106 / 34 / 20, so the figure must be re-measured per release and labeled with how it was obtained | never decreases |
| `--bench-matrix` algorithmic drift on a refactor commit | **0** (the beta.111 matrix) | 0 |
| Record overhead, interleaved ABABAB median-of-3 | not yet measured | < 0.5% of median frame time |

---

## 10. Non-goals and risks

### Non-goals

- **Not closing issue #1.** Nothing here is a reproduction. The claim is that W9 makes one obtainable
  and W1 makes the next capture decisive.
- **Not tuning any controller constant from the 2026-09-21 log.** A constant moves when a replay or a
  Radeon run says so.
- **No parallel telemetry system, no network, no uploads.**
- **No rayon, no new threads** beyond the reference workers that already exist.
- **Not rewriting the renderer, the shader or the bignum layer.**
- **Not issue #2** (upstream) or **#3** (dual-view Julia — the honest state is
  OPEN-AND-UNREPRODUCED, not "probably this").
- **Not deep golden authoring** (U37), which is its own project.
- **Not fixing MEM-61** — a motion chunk's `[0, step]` contract being false wherever the view's
  first escape exceeds `step`, which the user confirmed and which is **not verified in code this
  pass**. It is open, it is in an open class, and it gets a disposition rather than silence: it is a
  contract bug in one predicate, not an architectural one, so it belongs in the ordinary bug queue
  and near the front of it. What this document does for it is *detection* — W6's screen gate scores
  the flat fraction that is its symptom, and W8's `--livetest` second oracle plus `capped_frac` /
  `iter_exhausted` in the verdict stop a starved view from matching a starved oracle. Detection is
  not a fix, and this bullet exists so the next reader cannot mistake one for the other.
- **Not the aggregate-load case** (MEM-37): a concurrent export plus the live path, which has no
  controlled reproduction. The probe's admission (§5.6) is accounting, not a bound on total
  in-flight work.
- **Not new UI**, beyond §5.7's quarantine notice.

### Risks in the plan

| risk | mitigation |
|---|---|
| M8 — lifting stages out of a 2,100-line `&mut self` function | one stage per commit, byte-neutral under the corpus, `--selftest live-res` pins the arithmetic, and B9 follows the last stage only |
| A new latch on the admission path | `--selftest live-res` extended to `admitted_budget` as W2's fourth RED criterion — the gate written for MEM-49 already pins both halves of that invariant — *plus* "fraction of settled frames admitted below native" on the scorecard as a canary |
| B5 un-suppresses the shrink and the tiles in frames that never saw them, and the motion constants were calibrated with the suppressions live | the P18 audit rides on the B5 commit itself, with a three-pair screen measurement and each constant re-measured or explicitly recorded as unchanged (§5.10) |
| A new gate engaging on healthy runs | the standing precondition at the head of §7: engagement rate 0, or a stated healthy distribution, on both cards before any threshold is fixed |
| Deleting the present-throttle vetoes re-exposes the compositor case | `wall_budget` learns only from frames that dispatched; the discriminator becomes "did anything get submitted recently" |
| `CONTENT_MIN_ESCAPED` on the fast path calls a thin-filament frame blank | recalibrate across six views in the middle of the range, not at the extremes |
| Turning informational reds into failures surfaces pre-existing failures | expected; each is filed, none is re-normalized |
| The reference-fitness change re-enters the build-storm family | default off behind a tunable with named flip conditions; audit every heuristic calibrated against the old behavior |
| 45–50 days is long for one maintainer | the beta cadence of §8, with a stated failure mode at each boundary |

### What would make this strategy wrong

Stated so it can be checked rather than defended.

1. **If the first field capture shows the fatal frames were not in the blind regime at all** —
   timestamps armed, readings representative, the budget moving — then the pricing workstream's
   premise is wrong, and U9's five candidates must be re-discriminated before the admission change
   ships. W1 is designed to be able to produce exactly that answer.
2. **If the blind latch or `budget_confident` engages at a high rate on a healthy passing run**, the
   constant is wrong and shipping it would add a rule nobody can explain. That is the
   `MOTION_UNPRICED_MAX` shape, 1,323 engagements per autodive, and it is why the engagement rate is
   a precondition rather than a follow-up.
3. **If the reference-fitness derate costs enough rebuilds to make dives visibly worse on the screen
   scorer**, the derate is the wrong actuator and chunking alone must carry it.

A plan whose whole argument is that this project's failures come from unfalsifiable claims should
state its own falsifiers. The one-line test of completeness is that every workstream above names a
gate, a place it measures, and a condition under which it goes red; these three are the test of
correctness.

---

## Appendix A — automated-check inventory

"Real loop" = drives the app's own `update()` / `build_params`; "model" = drives a pure function or a
harness copy. "Screen" = scores captured pixels.

| harness / gate | what it measures | pass criterion today | real loop or model | screen or per-pass | GPUs | can catch | cannot catch |
|---|---|---|---|---|---|---|---|
| `--selftest` (~168 checks — a runtime count from the last full run, not readable from the source, since `push_check` appears at 133 call sites and several are inside loops — plus **19** goldens in `validation/golden/`) | arithmetic, sizing, reference picking, formats; goldens ≤ 1e6 | exit code + `validation/report.md` | model mostly; the `live-res` group drives the app's own `build_params` | per-pass | single, blessed | numeric limits, format contracts, sizing at `fe_budget = 0` and at a converged budget | anything live-path; a budget learned large and gone stale; `opt_in` groups never run unfiltered |
| `--livetest` grand tour / ultra dive | 24 + 5 settled checkpoints, e30–e200 | drift against a blessed JSON | real loop, **own controller copy** (`livetest.rs:355-395`) | per-pass | single | settled regressions at depth | frames between checkpoints; starvation (oracle shares the ask) |
| `--motiontest` | motion counters at corpus loc 07, 2^103.3, mode 2, explicit 1M ask | four-term verdict; `blank_walks_total` printed, not asserted; VACUOUS computed (`motiontest.rs:226-229`) then collapsed into the same exit 2 as a real assertion failure (`:271`) | real loop | per-pass | single | mode-2 motion regressions, one device loss (CL-165) | the screen; other depths, modes, auto-iter; the difference between "did not reach the regime" and "failed" |
| `--zoomtest` | on-screen update cadence, held-frame magnification | **none** — prints and exits 0 | real loop | per-pass timings | single | cadence data | nothing; it has no criterion |
| `--uitest` / `--juliadive` | scripted UI walk, screenshots | per-check; deep band is WARN-not-FAIL | real loop | screen (stills) | single | reflow, panel layout, appearance | deep-band failures (downgraded by CL-166) |
| `--autodive` | device-loss regime | `exit(if lethal > 0 {0} else {2})` | real loop | per-pass | single | a lethal *reading* | a blind loss — reports "did not reach the regime" (U8) |
| `--deviceloss-repro` | cost curves, actuators, parity axes | **none** — report only | real loop | per-pass | both, by hand | cost characterization | nothing; no criterion |
| `--chunk-sweep` | per-pass cost against window size and dimension parity | **none** — no `exit(` in the file | real loop | per-pass | both, by hand | the fixed term, parity cliffs | nothing; no criterion |
| `--soak` | liveness over a 20 s window | crash/hang census | real loop | none | single | crashes, hangs | a ~1 fps grind passes |
| `--torture` ladder | escalating live/offline rungs | rung exit codes; ladder shape tested | real loop | mixed | single | what its rungs cover | the short-escaped-reference regime — stated in its own header |
| `--gputest` | GPU op families per backend | per-op max error | model | per-op | both; red on NVIDIA by construction | df32/EFT folding (found CL-108) | cannot gate the dev box |
| `--bench-matrix` | 28 segments: signatures + timings | signature equality, `|| !same_gpu`; timing warns at 1.35× | real loop | per-pass | single effectively | algorithmic drift on the blessed card | anything on a second adapter |
| F3 corpus `--check` | 38 locations, e0–e1105 | maxΔ per location | offline | per-pixel | single | perturbation correctness | live path; SA and the corrector are pinned off |
| `scripts/dive-capture/` | blank / flash / flat fractions | **manual, no thresholds** | real loop | screen | single | blanking and flashing | nothing automatically |
| `scripts/gpu-validate.ps1` | the cross-GPU battery | records exit codes, **always exits 0** | n/a | n/a | multi | data collection | nothing; red is normalized in prose |
| `checklist_coverage.py` | that each checklist enforcer name resolves | name resolution | n/a | n/a | n/a | a missing enforcer | a vacuous one; reports 0 outstanding |

**After this plan**, the additions are: `--selftest record`, `budget-confidence`, `pricing-props`,
`retreat`, `provenance`, `walk-sig`, `replay`, `log-budget`, `ref-fitness`, `settings-quarantine`;
`--replay` and `--logcheck` as modes; the screen gate with thresholds and a `stale` score; criteria
and exit codes for `--zoomtest`, `--chunk-sweep` and `--deviceloss-repro`; the new `--torture` rungs;
per-adapter baselines and an aggregate `gpu-validate` verdict; `gate_selfcheck.ps1` and
`validation/reachability/`; `fieldcheck.py` and the share loop.

---

## Appendix B — the verified findings

Fifty-nine findings, each upheld by two independent adversarial reads (code-truth, and
coverage-and-significance) of the tree that shipped as beta.112 (`bb27d5a`); every citation was
re-checked against `main` = `4e86e0e` for this revision. Listed in full below by id, severity, subsystem,
one-line claim and the workstream that acts on it; the complete descriptions, evidence blocks,
failure scenarios and gate-coverage notes live in the assembled findings file that this document was
written from.

### Critical

| id | subsystem | claim | W |
|---|---|---|---|
| U1 | frame-cost | `chunk_over` is downstream of the budget, so a budget that cannot shrink switches off the only actuator that bounds an un-chunked frame | W2, W3, W7 |
| U2 | frame-cost | The wall-clock fallback can essentially never complete a probe: an arriving reading destroys it before it prices | W2 |
| U3 | motion | `PIN_COMPLETION_TIMEOUT_US` (170 ms) permanently opens the pin serialization gate on any hardware slower than 170 ms | W3 |
| U4 | frame-cost | The chunk-pass price model has no constant term, so every retreat asymptotes at a cost the model calls ~zero | W3 |
| U5 | frame-cost | A reading the budget throws away still counts as "measurement arrived" for two other loops | W2 |
| U6 | reference | An escaped reference is pinned for any iteration ask, and the deferral that was to end when this appeared has not been claimed | W9 |
| U7 | verification | No harness can produce the regime that has killed every device, and the one instrument that could is armed only by an event the field failure did not contain | W9 |
| U8 | verification | `--autodive`, the only gate claiming to test device loss, reads the exact instrument the field failure proved blind | W8 |
| U9 | frame-cost | The 2026-09-21 budget stall: five candidate mechanisms, three discriminable by beta.112's ring | W1 |
| U10 | frame-cost | Three safety gates share one denominator, and it is the number under suspicion | W2 |
| U11 | frame-cost | The present-throttle detector's discriminator is inverted for a backlogged queue, and it disables every wall-clock safeguard exactly there | W2 |
| U12 | frame-cost | The serialized walk manufactures the evidence that makes the present-throttle detector switch off every retreat | W2 |
| U13 | reference | Reuse and the disk cache admit an orbit up to 128 bits below a fresh build's precision | W9 |

### High

| id | subsystem | claim | W |
|---|---|---|---|
| U14 | gpu | Timestamps arm only when the readback machine is Idle, and nothing records or asserts which dispatch was timed | W6 |
| U15 | diag | The budget-blind tripwire is reset by a budget moving in the wrong direction, and reports one view's state for both | W1, W2 |
| U16 | verification | The `--autodive` regime verdict is built from the same readings the field loss proved short | W8 |
| U17 | reference | Nothing refuses a frame whose reference escaped far below the ask, and the only directly measured cost multiplier is print-only | W3 |
| U18 | state | Recovery reinstates the lethal configuration: only the view is reset, and the crash-view `.fdn` carries the ask back | W7 |
| U19 | presentation | "Verified by construction" verifies completeness, not content: an all-interior frame is a verified picture | W6 |
| U20 | presentation | The reuse-hold reprojection source is outside content verification entirely | W6 |
| U21 | verification | No automated gate looks at the pixels that reached the screen during motion | W8, W6 |
| U22 | frame-cost | `chunk_over` is the only place the iteration ask meets the cost model, and all three actuators hang off it | W2 |
| U23 | frame-cost | `mode_rate` is a session-long running minimum, fed by every kind of dispatch, feeding three floors, with no recovery | W2 |
| U24 | motion | The moving frame's resolution is decided by the palette normalization window | W4 |
| U25 | reference | The on-disk orbit cache ranks by length alone and never reads the header fields that would say the orbit is unfit | W9 |
| U26 | gpu | The rebase count is shader arithmetic that folds differently per vendor, and the only cross-vendor gate is loosened for that reason | W8 (detect only: the counter arithmetic joins `--gputest`'s per-backend op families). The fix half stays out of scope, and §5.2 keeps the counter out of `admit()` accordingly |
| U27 | autopilot | With auto-iterations on, starvation cannot be named: both witnesses in `dead_end_message` require auto off | *not assigned* |
| U28 | diag | The iteration ask has no always-on per-frame record, and the two always-on records disagree in the open field incident | W1 |
| U29 | diag | Beta.112's always-on tripwires are report-only and unread; nothing greps a harness log and no test pins the wiring | W1, W8 |
| U30 | verification | On the hardware that actually fails, every image and signature comparison is informational by construction | W8 |
| U31 | verification | Motion is graded by counters, settled checkpoints and a synthetic frame interval | W8, W6 |
| U32 | verification | A field log cannot be replayed into the controller, so a field failure can never become a regression test | W1, W5 |
| U33 | verification | The live gates dive with auto-iter off, at one location, in one mode | W9 |
| U34 | verification | Iteration starvation is invisible **to the harnesses**: the oracle shares the live frame's appetite, and no harness reads `capped_frac` / `iter_exhausted` — though the app itself does, in `Perf::view_resolved` and `limit_status` | W8 |
| U35 | verification | Several named gates cannot go red; "it ran" is asserted in a handful of places; a bless silently re-anchors the suite | W8 |
| U36 | verification | Every gap above already has a written plan; none is built, and the tool that counts unbuilt work reports zero | W8 |
| U37 | verification | Exact-image verification stops at 1.6e15×; past it every check shares the ask or switches off the machinery | *out of scope* |
| U38 | frame-cost | A synchronous, un-budgeted, unaccounted dispatch on the UI thread — **size-bounded** to ≤ 128×128 at ss = 1 (`autopilot.rs:658-664`), so the exposure is the unbounded **aggregate**, not this pass | W3 for the accounting half; the aggregate half is a named non-goal |
| U39 | presentation | `hold_scale_floor` takes the JUMP branch for every dive and every wheel zoom, because only Space writes `zoom_vel` | W4 |
| U40 | frame-cost | The motion pacer's wall LIFT is unbounded, kind-blind, and can be proved by a frame that never waited for the GPU | W2 |
| U41 | reference | The series-approximation skip has no validity re-check while the BLA has one every frame | W9 |
| U42 | presentation | The settled compose gate snapshots and serves a texture with neither a content nor a provenance check | W6 |
| U43 | color | A held or reprojected frame is re-colored under the current normalization map; under the log map everything below `norm_lo` collapses | W6 |

### Medium

| id | subsystem | claim | W |
|---|---|---|---|
| U44 | presentation | Nothing bounds how far a held frame may magnify on the branch the design meant to leave free | W8 |
| U45 | presentation | The coarse-preview gate asks a different question at a different sampling, and fails open | W6 |
| U46 | frame-cost | The wall fallback zeroes the motion-jam backlog that only real completions may retire | W2 |
| U47 | motion | The pin serialization gate's escape hatch opens precisely on the hardware it protects | W3 |
| U48 | frame-cost | One band ledger, two targets, two clocks, two lanes | W3 |
| U49 | frame-cost | In-flight pricing and the lethal shed are switched off for the whole of unpinned motion | W2 |
| U50 | reference | Install-time reactions are transition-only, so a reference unfit from its first install never derates | W9 |
| U51 | frame-loop | Cross-frame numeric state reset on the wrong event, or never reset | W4 |
| U52 | verification | Each live harness mirrors the loop it grades; one mirror is drifted right now | W5 |
| U53 | autopilot | The steering loop's cadence and pacing are silently rescaled by the cost loop's failures | W2 |
| U54 | iteration | The adaptive-iteration probe's staleness gate discards readings silently, and three rules break the tag it compares | W6 |
| U55 | reference | Reference identity at install is "longer wins", which is wrong for escaped orbits at different points | W9 |
| U56 | presentation | The dual-view second panel's moving resolution is a view-0 quantity view 1 can never move | W4 |
| U57 | presentation | `CONTENT_MIN_ESCAPED` can call a genuine thin-filament frame blank, and three of them stop the dive | W6 |
| U58 | color | The converged SSAA average is presented under a color signature that omits the window actually mapped | W6 |

### Low

| id | subsystem | claim | W |
|---|---|---|---|
| U59 | presentation | `hold_verified` is written on three paths and read only by trace formatting | W6 |

### Contested

None. Both lenses agreed on all sixty candidate findings.

### Refuted

- **"At the shipped default iteration base the adaptive probe can never engage, and the diagnostic
  that would say so is keyed on the same predicate."** Refuted by both lenses and by a third read.
  The arithmetic half is right — with `eff_iter = base + min(220·octaves, 2M)`
  (`viewport.rs:303`) against `zoom_iter_cap = 2000 + 256·octaves` (`main.rs:2047-2050`), a default
  base of 256 leaves `cap_bound` false at every depth. The observability half is backwards, and it is
  the half the finding was named for: `budget_maxed` (`render.rs:4209-4210`) is written and **true**
  in exactly that regime, under an in-code comment saying that is precisely when the user most needs
  telling; `limit_status` then emits the "iter capped" message (`ui/menus.rs:1202-1224`), red-gated
  by `limit_status_matches_measured_regimes` (`menus.rs:1819-1860`). The failure scenario is also
  arithmetically impossible, since `live_iter_budget` is a `min` against `eff_iter`
  (`render.rs:8041-8045`).
  - **Salvaged, and not lost:** (a) the boost seed is not gated on `cap_bound`
    (`render.rs:4157-4180`) and can leave a large, permanently inert multiplier — that is U51(b);
    (b) `--selftest iter-budget`'s boost ceiling of 16.0 (`selftest.rs:3627`) predates
    `ITER_BOOST_MAX = 256.0` (`tunables.rs:938`), so that check passes on an outdated model of the
    controller — a real, cheap, separate coverage defect worth filing on its own.

---

## Appendix C — the incident catalog

201 incidents were merged from the release notes and the post-mortem notes and classified in §2.1.
Reproduced here: every incident that is **open**, plus the exemplar for each recurring shape and each
"one fix broke another" pair — the rows this document's workstreams act on. Ids prefixed `CL-` come
from the release-note catalog and `MEM-` from the post-mortem notes; a row carrying both is the
same incident seen from both vantage points.

| id | version / date | symptom | class | detected by | gate added |
|---|---|---|---|---|---|
| CL-1 · MEM-39 | beta.112 / 2026-09-21 — **OPEN** | RX 6800 XT lost the GPU at a shallow 1.76e6×; frames 200 → >1000 ms over half a minute | cost-model-blind | field crash report (user's own zoom) | none — diagnostics only (budget-history section, blind tripwire) |
| CL-2 · MEM-39 | beta.112 / 2026-09-21 | (no symptom) — the escaped-pixel atomic suspected of costing CL-1; measured Δ=0 ms, pixel-identical | retracted diagnosis | code reading | none |
| MEM-61 | 2026-09-20 — **OPEN** | "it starts to pan and the screen goes to a flat color so it seems to go off screen" | iteration starvation | field log | none |
| CL-3 · MEM-62 | beta.110 / 2026-09-20 | dive from 8e175×: one frame in three a flat color, black or the previous center's color | presentation ≠ render | screen recording, lined up against the log | escaped-pixel content reading gates adoption and snapshotting |
| CL-4 · MEM-62 | beta.110 / 2026-09-20 | same dive — flat/black frames shown *and adopted* | guard scope | screen recording | `TRACE=gpu` content reading per frame |
| CL-10 · MEM-56 | beta.109 / 2026-09-19 | at 4× zoom speed the auto-zoom's aim slid off the edge | steering & search | the user's own 4× dive at 1e118 | target-motion replay: 20/81 → 2/78 looks |
| CL-11 · MEM-59 | beta.109 / 2026-09-19 | the picture slid sideways for the first half second of every dive | cost-model-blind (proxy input) | user report + `--show-timestamp` recording | sideways travel over the opening half second: 2.84% → 1.03% |
| CL-12 | beta.109 / 2026-09-20 | auto-zoom stopped with "no detail ahead" on a 1e590 dive that had detail | guard scope | user report | none automated |
| CL-13 · MEM-60 | beta.109 / 2026-09-20 | at ~1e240 a dive showed **36% of its length blank**, in stretches up to 2 s | iteration starvation | screen recording of the reported dive | `scripts/dive-capture/` blank measurement, 3 runs per arm |
| CL-15 · MEM-46 | beta.109 / 2026-09-20 | every color on screen swelling and shrinking ~2.5×/s during a deep zoom | normalization source | user report at a 2e13 view | `render/norm_partial.rs`; palette-scale swing 1.35 → 0.011/s |
| CL-17 · MEM-21 | beta.109 / 2026-09-19 | one black frame at the start of every Space zoom with the Performance section open | UI reflow → render | user report | live readouts `.truncate()`; status-bar width invariants |
| MEM-38 | 2026-09-18 — **OPEN** | "the app is no longer responding" — ~1 fps, no device loss, no watchdog line | actuator blind spot | field log | none |
| CL-19 · MEM-47 | beta.108 / 2026-09-18 | a 100× click-to-zoom flashed the panel black | presentation ≠ render | user report | `hold_scale_floor`; `--zoomtest` records held magnification |
| CL-23 | beta.108 / 2026-09-18 | live zoom jerky: 246 ms worst frame, 32 frames over 100 ms across 1× → 1e100 | cost-model-blind | `--zoomtest`, a new harness | blessed cadence figures |
| CL-28 · MEM-49 | beta.108 / 2026-09-18 | a whole 1× → 1e100 dive at 30% linear resolution while the GPU sat idle at 17.8 ms/frame | composition defect | `--zoomtest` | `live-res` selftest group, both halves of the invariant |
| CL-29 · MEM-48 | beta.108 / 2026-09-18 — **open-and-unreproduced** | after a small pan at extreme depth, a translucent copy of another location stayed on screen | coarse identity key | user report | `FOLD AT ANOTHER VIEW` names the sample and both views |
| MEM-50 | 2026-09-17 — tried, reverted, **open** | a 50-octave-stale frame = a uniform smear; a shallow glide frozen at res 0.57 | presentation ≠ render | the **user**, live, in the maintainer's own session | `zoomtest-full4`/`full1` fence; watch "held frame max" |
| CL-33 | beta.107 / 2026-09-17 | 7–22% of frames during a deep dive held or reprojected, stalls 140–240 ms | reference lifecycle | `--divetest` glide mode | held-frame fraction and longest stall |
| MEM-37 | 2026-09-13 — **OPEN** | device lost at ~68 min on the already-fixed driver, with concurrent export | main-thread blocking & aggregate | crash report + log reconstruction | none; no `export_active` gate found |
| CL-38 · MEM-32 | beta.99 / 2026-09-11 | re-zooming a parabolic exact point settled then sat "computing" for minutes | guard scope | user report | `--deviceloss-repro` reproduces it headlessly |
| CL-39 · MEM-31 | beta.99 / 2026-09-11 | the same view, ~200× per-pass cost for no visible reason (odd **width**) | driver fast path | `--deviceloss-repro` with a new parity axis | the parity axes are the regression |
| MEM-35 | 2026-09-10 | shedding the chunk window to its 256 floor did **not** save the device | actuator blind spot | field crash report + `--deviceloss-repro` | `--deviceloss-repro` characterizes the cost curve |
| CL-49 | beta.75 / 2026-09-02 | Save on a `.fdn` at 9.98e60205× put the app into "(Not Responding)" for minutes | main-thread blocking | user report | refusal in 0.3 ms with nothing resident |
| CL-50 | beta.73 / 2026-09-02 | every `.fdn`, PNG and EXR written before v0.2.20 loaded with coordinates silently dropped — **52 releases** | file/format contract | a new shipped-file sweep over 81 `.fdn` and 39 `.kfr` | that sweep, asserting a silent load |
| CL-52 | beta.71 / 2026-09-01 | an export-aspect check passed against a known defect, twice over | vacuous gate | self-review | verified red against the rule it replaced |
| CL-58 · MEM-65 | beta.16 / 2026-08-29 | the dual-view Julia panel came back blurry after the app sat in the background overnight | stale measurement | user report | `--dualsettle` |
| CL-69 · MEM-21 | beta.149 / 2026-08-27 | a deep view could sit black indefinitely, never finishing | UI reflow → render | user report | `status_readouts_never_change_width` |
| CL-77 · MEM-31 | beta.137 / 2026-08-24 | deep renders up to 20× slower at half of all window sizes (odd **height**) | driver fast path | investigation of "the fractal simply got harder" | crash-report render size; the parity axes |
| CL-78 | beta.136 / 2026-08-24 | the same view rendered a few dozen pixels differently by tile budget and machine speed | schedule-dependent output | corpus regression, three views drifting | a self-test fails if a render mixes the two paths |
| CL-83 | beta.125 / 2026-08-21 | every view deeper than 1e308× rendered blank — live four days | numeric limit + guard scope | user report | none named at the time |
| CL-89 · MEM-29 | beta.113 / 2026-08-20 | a deep refinement showed a solid interior-color screen with no spinner | presentation ≠ render | field report | state-aware FPS row; pure tests |
| CL-90 · MEM-29 | beta.112 / 2026-08-20 | deep views near minibrots rendered flat, or noise, depending on timing | normalization source | user report with screenshots | pure tests only |
| CL-95 · MEM-25 | beta.106 / 2026-08-19 | Home from a deep view reset the graphics card; the first fix made deep interiors look like noise | unbounded dispatch | user report | **`--motiontest`** |
| CL-102 | beta.98 / 2026-08-18 | zooming or panning at extreme depth left the picture blank — 100% black at 2e82× | reference lifecycle | a 6-minute deep-zoom validation script | five deep stops each gated |
| CL-108 · MEM-2 | beta.88 / 2026-08-14 — **OPEN** | (no direct symptom) — "df32" has been running at ~f32 on the shipping configuration all along | driver / compiler | **`--gputest`**, first run | `--gputest` grades every op family per backend |
| CL-112 · MEM-22 | beta.80 / 2026-08-13 | the grand tour's six deep holds collapsed from 480×270 to 16×16 | measurement ⇒ bootstrap binds | `--livetest`, first run since beta.69 | `--livetest` graded against a blessed baseline |
| CL-113 | beta.79 / 2026-08-13 | a scripted deep dive rendered ~26-pixel blocks for most of the descent | cost-model-blind | user report of a scripted dive | `--livetest` baseline |
| CL-114 · MEM-22 | beta.78 / 2026-08-12 | "Prefer detail while zooming" made a long dive worse than the toggle off | presentation ≠ render | user report | held frame never more than half an octave past a sharp frame |
| CL-115 · MEM-21 | beta.71/70 / 2026-08-12 | a deep view never finished: label toggles → bar reflow → "interaction" → grid discarded | UI reflow → render | user report | the slot renders the identical monospace widget in both states |
| CL-124 | beta.53 / 2026-08-09 | with auto-iterations off, 10,000,000 in the Iterations box rendered as ~82,000 | silent default | user report | selftest pins 10M honored verbatim |
| CL-125 · MEM-15 | beta.47 / 2026-08-09 | a 1445×1134 panel at 2,000 iterations rendered at **504×396**, permanently | measurement ⇒ bootstrap binds | measured on affected hardware | `live-res` selftest group |
| CL-127 | beta.47 / 2026-08-09 | a doomed reference build was requested again and again | reference lifecycle | trace analysis | none named |
| CL-134 | beta.35 / 2026-08-07 | the live view rendered **100% black at 1e61×, 1e72× and 1e82×** where offline was correct | presentation ≠ render | **`--livetest`**, a new headless harness | `--livetest` against a blessed baseline |
| CL-141 | 0.2.0 | a deep exterior view rendered as distorted tiling | perturbation correctness | user-visible | none named at the time |
| CL-151 | 0.1.0 / 2026-07-01 | holding space past ~1e420× the view went solid black until it settled | iteration starvation | user report | none named |
| CL-163 | **open, issue #3** / 2026-09-04 | dual view: the Julia panel stays blurry after motion, or lands on the wrong content | unexplained | user report with screenshot | `--dualsettle`, report-only |
| CL-164 | **open, issue #1** / 2026-08-22 | an interactive deep zoom lost the device on stock tunables (beta.129, RTX 3080) | cost-model-blind | field crash report | crash-manifest stamps for `res=`, `sa_skip`, in-flight state |
| CL-165 | **open** / 2026-08-21 | one device loss in `--motiontest` at Home→Settle in mode 1, never reproduced | unexplained | harness, during a gate battery | crash report preserved |
| CL-166 · MEM-76 | **open** / 2026-08-11 | the same view renders completely differently by machine: black on one, structured on another | hardware-dependent adaptation | `--uitest` deep band | the deep band is **WARN-not-FAIL** because of this |
| CL-167 | **open** / 2026-08-10 | uniform speckle with one clean central diamond at a ~1e103× three-spar view | quality ceiling, not a defect | user report | `--uitest`'s `live-floatexp-1e30` reproduces it visually |
| CL-168 | **open** / 2026-08-07 | one unexplained access violation `0xc0000005`, no crash report | unexplained | field, one occurrence | abort/OOM reporting shipped in beta.43 |
| CL-169 · MEM-40 | **open, issue #2, upstream** / 2026-08 | dragging the window between differently-scaled monitors multiplies its size every crossing | upstream | three field crash reports | `TRACE=dpi` logs scale and size on every change |
| MEM-71 | standing | a single bad reference pick is pinned for ~32 s and kills the device | reference lifecycle | measured on the grand tour; reproduced 3-in-4 | live `bla_skip` counters only |
| MEM-77 | 2026-09-21 (bench kit) | the structure guard passed ten wrong-view renders and one of pure noise, then failed a correct render as noise | vacuous gate | the independent check, then re-examination at native resolution | `verify-views.py`, verified RED 10/10 and GREEN 9/10 |

## Appendix D — implementation log

Where the build departed from this document, and why. Each departure is also recorded at the code
it concerns.

**beta.113 — §6.1 build identity** (merged `f49ff69`).

- `build.rs` lists Cargo's default watch set explicitly: emitting *any* `rerun-if-changed` switches
  off the default "any file in the package", which would have frozen the build counter. The watched
  set and the dirty check's pathspec are one list. It watches `refs/heads` as a directory (a commit
  rewrites the branch ref, not `HEAD`) and not `.git/index` (`git add` would force a rebuild), and
  runs `git --no-optional-locks status` so the check cannot rewrite the index it depends on.
- The identity is used only when git's top level is this workspace: a source tarball unpacked
  inside another repository was stamped with *that* repository's commit, as clean (measured).
- The tarball carries `BUILD-COMMIT.txt`, so the Linux build reads `g<sha>-archive` rather than
  `unknown`.

**beta.113 — W1 `FrameRecord`** (merged `e5bc3a5`, `019678f`).

- `frames.bin` slots are keyed on a record sequence number, not `(frame × 2 + view) % 4096`, which
  gave a single view only the even slots — half the coverage §6.4 promises.
- The gate is `--recordtest`, not `--selftest record`: `--selftest` renders offline inside one
  `update()` and never drives a live frame.
- The overhead criterion is measured by an in-process timer carried in every record (`rec_us`), not
  a whole-frame ABABAB interleave: the cost is tens of microseconds and an A/B's noise floor is
  milliseconds. It is judged as the p99 against a 60 Hz frame; the harness's own frames run
  uncapped at ~1.1 ms, against which the first version went red at 2.3% on a 16 µs cost. Measured
  on the RTX 3080: p99 36–46 µs, 0.22–0.28% of a 60 Hz frame.
- `frames.jsonl` writes a full row only for rare events (slow, lethal, stall — up to 20/s; budget
  moved, refusal, mode switch — up to 2/s) plus one compact summary per second. §6.4's trigger list
  includes `present != Real`, which fires on every frame of a dive (~120 KB/s) against the < 5 MB
  per 14-minute criterion. Measured: ~13 KB for an 18 s run.
- Two pre-existing watchdog defects found by the gate: `last_warn_ms` started at 0, so no hang in a
  process's first 30 s was ever reported; and the unclean-exit report read the log's NEW file after
  a startup rotation, quoting nothing of the dead session.
- A Rust reader of the JSON must not use `serde_json`'s default float parser (best-effort; 22 of 200
  f64s off by one ULP, measured). This matters for W5's replay.
- The issue report keeps the log tail beside the new frame-record section rather than replacing it,
  and the whole report is home-path-redacted.

**beta.113 — W10 log hygiene** (branch `feat/log-hygiene`).

- `--selftest log-budget` is folded into `--recordtest` (the same reason as above). The accumulation
  flood cannot occur there — accumulation is off under harnesses — so the rate limiter is pinned by
  a unit test, and the harness guards against any category exceeding 10 lines/s over 5 s.
- The documentation half is a static scan of the source (`every_log_category_is_documented`), which
  covers categories a given run never exercises; the design's version checked only prefixes present
  in one run's log.

**beta.114 — `frames.jsonl` off the UI thread; the battery runs on local disk** (branch
`fix/record-cost-and-local-battery`).

- The RX 6800 XT's beta.113 battery failed `--recordtest` on cost alone (p99 706/878 µs, limit 83):
  its logs were on a network share, because `gpu-validate` built the bundle, config and logs
  included, in `-Out`. The record attributed the cost to itself: `rec_us` is the previous emit's
  cost, and all 68 emits above 300 µs followed a `frames.jsonl` flush (summary 1/s, severe event),
  at ~650 µs each, while no other frame went above 172 µs. A dev-box A/B, interleaved on the same exe,
  reproduced it (local p99 62–65 µs PASS, on the share 98 µs FAIL, 2/2 each).
- §6.4's sinks are now split by what they must survive: `frames.bin` stays synchronous on the
  recording thread (an abort must find the slot on disk), and `frames.jsonl` moves to a writer
  thread fed by a bounded queue (4,096 rows, `try_send`, drops counted and logged once). The row is
  still DECIDED on the recording thread (the summary accumulator and rate limits), and the event row is
  formatted on the writer. Clean exit and the panic hook wait ≤ 500/250 ms for the queue.
- `--recordtest` prints where its logs are. With the logs on a network share, a cost over the limit is
  VACUOUS rather than a failure, because it measures the share. A cost within the limit there is still a pass.
- The battery builds its bundle under the system temp folder and copies it to `-Out` at the end.

**Evidence, 2026-09-23 — §8 prerequisite 2, `--chunk-sweep` on the RX 6800 XT** (run through the
field agent at `crash-view-1789960937-0.fdn`, staged as the session; 3 runs per card, beta.114;
results in `<share>\field\results\`, the comparison in `devbox-rtx3080-chunk-sweeps-20260923\`).

- **The per-pass constant term is card-dependent, and large on the Radeon:** eight 256-iteration
  passes at 160×90 cost 17.7–19.2 ms there (~2.3 ms/pass) against 3.0–3.2 ms on the RTX 3080
  (~0.4 ms/pass). A price proportional to steps under-prices every small pass on that card by about
  2 ms. That is §5.2's term, now measured on both cards.
- Full-size work is ~2.2× the 3080's (8 passes at 1280×735: 88–90 vs 40–44 ms). Cost grows 1.42–1.45×
  per window doubling (3080: 1.29–1.30×), and scales as area^0.36–0.39 (3080: area^0.59–0.62). So on
  the Radeon, shrinking the window or the pixel count buys less.
- No ≥8× cliff within a band on either card (the 256-window spread is 3.4–3.6× and 2.8–3.1×).
- ⚠**Not the fatal regime.** The live view settled on a still-growing 37,9xx-iteration reference (the
  sweep's own "NOT SETTLED" warning), not the field session's ESCAPED 655. Prerequisites 1 and 3 still
  need W9's regime instrument (`REF_ESCAPE_AT`) to put the Radeon in the escaped-reference storm on
  purpose.

**Evidence, 2026-09-25/26 — W9's rungs on the RX 6800 XT reach the regime, not the failure.**

- The still rung (`--soak … --soak-depth session`, crash view, `TDR_BOOTSTRAP_STEPS` seeded to the
  field's 1.515e11) ENTERED on beta.118 — 248M rebases a reading, 6 of 30 dispatches un-chunked — and
  its CONTROL, with no instrument, was indistinguishable from it over two pairs (b115, b118): the same
  8–9 slow frames, step counts equal to four figures, GPU readings 23.1 vs 23.9 ms and 296 vs 296 ms.
  The slow frames are the seeded budget's, not the escaped reference's; in all four runs the budget
  came down at the first reading. So §8 prerequisite 3 is met in the letter (the rung reaches the
  regime on stock logic) and not in the spirit (the rung cannot express the variable under test).
- The motion rung (beta.119: `--zoomtest --zoomtest-location session --zoomtest-start-log2 13.3
  --zoomtest-taps 40,0.08,1.0 --zoomtest-hold 60 --zoomtest-rate 4.0 --window 1676x1360`, the field
  session's taps, render size and 20-second settle) arrived at 2^20.75 on both arms; escaped arm
  ENTERED (390 storm readings, max 9.1M rebases); both 0 un-chunked, no slow frame. The budget held
  1.5–3.5e8 through the taps and 5.9e9 at rest — the field's LEARNED 1.515e11 (reached in 27 s after
  a mode switch, and 3e11, the ceiling, earlier that session) never appeared. The differences left:
  the field's iteration ask (4,627 vs 27,904), its history (from 2^221 in floatexp at 1.65e11, out to
  2^11.5 and back), and its window (side panel, 1.5× scale). Prerequisite 1 remains unmet.
- **Disposition (the user's call, 2026-09-26): §8's designed failure mode.** The pricing reaction
  waits; the verifiability work ships.

**beta.119 — the motion rung** (branch `feat/w9-motion-rung`): `--zoomtest-location session`, which
with a start depth ends on arriving at the staged view's own scale (read before the first layout, so
the layout's 0.4–0.8-octave shift moves both ends together — a tap count could not promise it, and
the pacer shortens taps on a slow card); `--zoomtest-taps` (the env var a field request could not
set); `--zoomtest-hold`; `--window WxH` in points; and the budget-stall line (`soak-stall:`,
`zoomtest-stall:`) — the longest run of slow frames across which `tdr_steps` never came down,
printed for every run so the control is scored on the same number.

**beta.120 — `--logcheck`** (branch `feat/logcheck`; §6.5, W8's bridge).

- The rules are compiled in (`include_str!` of `validation/logcheck-rules.toml`), so the check at a
  task's exit needs nothing on disk and a binary is never judged by another commit's rules;
  `--logcheck-rules FILE` reads another. Read strictly (`deny_unknown_fields`, every mode name
  checked against the task list, one bound per rule, a mode bound of the same kind); ten ways a file
  can be wrong are each pinned by a test to fail to load.
- **A rate is the worst minute, not the session average.** The field session's 58 timing flips in
  ~35 s average 4 a minute over its 860 s — under any bound that would pass a healthy run.
- **"Verify a harness actually ran" is generic, from two choke points.** `main` logs `[fd-harness]
  begin <mode> pid <pid> — tunables: <status>` for every task before anything can fail (the only
  record of an instrument armed from the environment), and `crate::exit` logs `[fd-exit] <mode> exit
  <code>`; tasks that returned normally (headless modes, a closed window) and `--torture` were routed
  through `crate::exit` to write it. Out of process, a task session with a begin line and no exit
  line is NO VERDICT (exit 3); in process the check finds its own session by pid, since `--torture`'s
  rungs can share the log. Per-harness verdict tokens (`[[harness]] require`) cover only the
  harnesses whose verdict now reaches the log — `--soak`, `--zoomtest`, `--recordtest` via
  `diag::verdict` — the rest are judged on `[fd-exit]` alone until theirs do.
- **Pre-existing reds are bounded and printed, not normalized** (§7.8's risk). The first run over
  239 sessions on the share found: `--livetest` logs 8–12 in-flight-lethal and 5–9 `possible hang`
  lines on BOTH cards on every build since beta.111 (the tour plays inside one `update()`); `--uitest`
  flips GPU timing 21 times a minute on both cards. Each is a `known = true` mode bound with its
  reason: the run passes, and the verdict says `KNOWN` every time. The design's red-check holds —
  `--set TDR_LETHAL_MS=1` sheds far past the livetest bound.
- The rule tokens are checked against the source by a test (§6.5's first caution), which asserts a
  made-up token and category fail it too.
- Not yet: `fieldcheck.py`, `gpu-validate`'s aggregate exit, the other harnesses' verdict lines,
  and the `planned:`/`run:` checklist rows.

**beta.121 — the screen gate** (branch `feat/screen-gate`; §7.6 gate 2).

- `scripts/dive-capture/screengate.py` scores three `capdive` runs at `dive-2p800.kfr` (blank, flat,
  flash, stale; median of three; exit 0 / 1 RED / 2 VACUOUS) with a `--selftest` that trips every
  criterion on synthetic captures beside a control that must pass. `capdive.ps1` is `capdive.sh` for
  a box with no sh; `gpu-validate` step 08 captures three runs into the bundle (the scoring needs
  Python and PIL, so it runs on the dev box); the release checklist gains step 143, `planned:` until
  a `run:` class exists — the first non-zero OUTSTANDING.
- **Deviation: `stale` is not read from the record.** The record carries no view position or scale
  (§6.3 promised "view span"; W1 did not ship it), and captures cannot be aligned to log times (the
  timestamp overlay changes every frame). So `stale` = a streak of identical captures in a run whose
  canvas is moving; a run whose canvas never changed while the autopilot's `eval … l2=` lines show
  the view traveling is FROZEN (RED), and one whose log shows no travel is VACUOUS.
- **Deviation: `flash` is an episode, not a difference.** `flashscore.py`'s FLASH_DIFF of 60 counted
  26–43% of healthy transitions at 2^800, where an ordinary zoom step differs by 35–75 units; the
  gate counts the canvas switching into or out of a flat capture.
- Captures before the dive's first picture are its start, not motion frames; excluded and counted.
- ⛔**The gate does not go red on the pre-fix build on this box today.** Interleaved against
  `112a088^1` (three pairs): fixed 0% blank / 0 episodes / 0 flashes in every run (six with the
  baseline); pre-fix 4.7 / 2.9 / 1.0% in 3 / 1 / 1 episodes, flash 6 / 2 / 2 — worse, and under the
  design's 7%, which was set when the pre-fix build scored 8–14% here and the fixed one 1–7%. The
  mid-dive episode count separates the two cleanly here and is REPORTED; gating on it would be a
  bound calibrated in today's mild regime (P12), so it waits for the Radeon arm's numbers.
- **The Radeon arm (2026-09-26, PLUTO, beta.121 `-Quick` through the field agent):** the screen step
  captured three dives, 0% blank / 0 episodes / 0 flashes / 0 stale in all three — the RX 6800 XT is
  not harsher at this fixture. With the fixed build at 0 episodes in twelve runs on both cards, the
  user chose to GATE on the episode count: a median of one or more mid-dive blank episodes is RED.
  The gate now goes red on `112a088^1` (exit 1) and green on every fixed set. The cost is stated in
  the scorer: the pre-fix median sits exactly at one, and a harsher regime than any measured could
  fail a good build.

**beta.126: the pass clock** (branch `feat/reading-pool`).

- **What prompted it.** `READING_POOL` (beta.125) was checked against the escaped-reference storm
  on PLUTO: the tap rung at the 4,627 crash view with `REF_ESCAPE_AT=655`, three interleaved pairs.
  The regime was ENTERED in all six runs, with no lethal-band line, no stall, no loss and logcheck
  PASS. The budget stayed bounded: 1.48e10 at most with the pool on and 1.48e9 off, against the
  field's 1.515e11. But the pool arm's first SETTLE after the dive ran 84–119 ms frames, one to
  three per run (off: at most 43 ms), and no reading priced them. The time came back on the walk's
  EMPTY TAIL pass, `[4627,4627)`, whose nominal steps are `px × 1` (the `.max(1)`), so the 0.7×
  rule discarded 110–116 ms of GPU time as a tiny pass. The off arm has the same reading at 16 ms.
  It scales with the untimed storm chunk before it, and late chunks look 3.5–12× costlier per
  nominal step than early ones, which are what the budget is priced from. That is §2's
  "budget never shrank" shape. It is not established that it is that loss.
- **Why the reading alone can't say which pass it measured.** `IterTiming` is one-in-flight, so it
  brackets about one pass in three. wgpu writes the begin-of-pass timestamp at BOTTOM_OF_PIPE, which
  should wait for earlier work, so "the tail's timer caught the previous chunk draining" is not the
  obvious reading either. The shader gives the tail no work: every pixel is settled or at `stop`.
- **The instrument.** `FRACTADYNE_PASS_CLOCK=1` gives each view a ring of eight timestamp slots,
  brackets EVERY iterate pass and the chunked resolve pass, and logs one `[fd-passclock]` line per
  pass. Each line carries the frame, range, nominal steps, GPU ms, resolve ms and the gap since the
  previous pass's end. When the pricer is armed on a pass, its reading is COPIED from the clock's
  ticks for that pass, so the budget is fed identically. It changes no decision, but is non-stock
  like every instrument. The field agent (v7) allows it.
- **First look (RTX 3080, the same rung):** 1,307 passes timed, 665 of them the pricer's. The passes
  lie end to end (gaps +0.3 to +0.5 ms, none negative). An empty tail costs 0.7–1.2 ms, as the
  shader predicts. Chunks of 7.955e9 nominal steps ran 52–63 ms.

**beta.127: calibration markers, and the Radeon's clock** (same branch).

- ⛔**Retraction.** The 116 ms was not hidden storm work, and "late chunks cost 3.5–12× per step" was
  an artifact. On PLUTO, with every pass timed (six runs), the EMPTY tail pass reads 2.75–33.6 ms,
  where the 3080 reads 0.7 ms. Passes doing very different amounts of work read the same ~31–33 ms.
- **The markers.** An empty render pass is now recorded just before and just after each timed pass.
  On both cards they read 0.000 ms and sit 6–15 µs from the pass, so the brackets themselves are
  faithful: the extra time is inside the pass.
- ⭐⭐**The Radeon's GPU timeline does not track its CPU timeline.** Each pass's GPU start time was
  compared with the CPU time of the frame that recorded it. On the 3080 the two agree to 0.3% over
  36 s, and no step between consecutive passes exceeds 27 ms. PLUTO (six runs) shows:
  - one forward jump of ~179,700 s (~50 h) per run, early on;
  - a step of about 2.16 s at about frame 140 in every run, with nothing in flight and the CPU's
    frames regular;
  - 63–153 steps of ±150–550 ms per run, forward and backward roughly canceling (+17.3 s / −17.2 s),
    almost all while moving.
- The pool-off clock run had 124 such steps and no frame over 55 ms, so they are not real GPU
  delays. On this card a single timestamp reading is therefore not a reliable measure of its pass,
  and it can be wrong in EITHER direction. The Radeon's frame budget is priced from these readings;
  a too-short reading is the budget-grows direction. That this contributed to the 09-21 loss is a
  hypothesis, not a finding.
- ⚠**The instrument perturbs.** 2 of 6 clock-on runs (both pool-on) had a 470–559 ms frame; 0 of 6
  without the clock did (max 56.6 ms). Frame times from clock-on runs are not evidence.

**beta.128: the timing witness, and a second retraction.** (Same branch; `timing_witness.rs`,
record schema 3.)

- Each reading the budget prices is held against a sound CPU-side window. The window opens when
  the GPU side ARMS the timer (in `prepare`, after one poll, before submit) and closes at the
  frame's `on_submitted_work_done` callback, so it is an upper bound. With the previous frame done
  before the arming (an empty queue), window minus reading is overhead, mostly callback latency.
- **Pass clock off, tap rung, about 2,500 readings.**

  | | readings | too short | impossible | window minus reading, p50 | max |
  |---|---|---|---|---|---|
  | RTX 3080 | ~1,000 | 0 | 0 | 13–17 ms | 48 ms |
  | RX 6800 XT | 1,505 | 0 | 2 | 17.5–17.9 ms | 58 ms |

  Both impossible readings on the RX 6800 XT were a walk's EMPTY TAIL: 42.6 ms inside an 18.9 ms
  window, and 118.8 ms inside 104 ms.
- ⛔**Retraction.** "The Radeon's GPU timeline does not track its CPU timeline" (beta.127, above) was
  a PASS-CLOCK artifact, compounded by comparing each pass's GPU start with its frame's START time.
  The budget's own readings on that card are sound. The only bad one is the empty tail, which
  reads long (the safe direction), and the 0.7× rule was already discarding it.
- **beta.129 guards:**
  - an empty tail is never timed;
  - an IMPOSSIBLE reading prices nothing: not the budget, not the pool, not the latched mode rate;
  - a reading from an empty queue that leaves more than 100 ms of its window unexplained may
    shrink the budget but not grow it, and stays out of the pool (SHORT; none observed).
- `READING_POOL` is on by default from beta.129, its two gates passed.

**beta.130: `FRACTADYNE_SEED_BUDGET`, and §8 prerequisite 3 in substance** (branch
`feat/seed-budget`).

- Every earlier high-budget rung was vacuous. `TDR_BOOTSTRAP_STEPS` seeds only the UNMEASURED guess,
  and the first priced reading replaced it (measured: 1.52e11 → 4.66e9). The still rung's "the budget
  came down at the first reading" (2026-09-25) was this, together with its 27,904 ask.
- The instrument installs a budget AS IF LEARNED on the session's first frame. At the crash view with
  the explicit 4,627 ask (no mode switch), a whole frame is 1e10–4e10 nominal: under 0.7× of 1.515e11,
  and on the Radeon under the 400 ms slow mark. So the rule discards every reading.
- **RTX 3080, tap rung at PLUTO's pixel count:** pool off, 105 of 105 readings DISCARDED and the budget
  at 1.515e11 for the whole run, the field's trap reproduced on stock logic; pool on, it came down to
  6.7e9.
- But both arms dispatched un-chunked whole frames at the settle, 376–421 ms on the 3080, ~0.8–0.9 s
  projected on the Radeon. The pool fixes a STUCK budget, not the first dispatches of a stale one.
- The PLUTO arm was not run: the session's permission check refused a deliberately device-loss-shaped
  workload on the Radeon. It is the user's to run.

**beta.131: the wall-clock dead-man** (same branch; `DEAD_MAN`, default on).

- When `budget_blind` latches (8 wall-slow frames over `TDR_BUDGET_MS`, no slow reading), the view's
  budget drops to its bootstrap (≤ `TDR_BOOTSTRAP_STEPS`) and growth is refused (refusal `BLIND`)
  until the latch clears on a frame under half `TDR_BUDGET_MS`, the clear condition §5.1 states.
- ⚠**Deviation from §5.1's letter.** The spec forces `chunk_over` and floors the dispatch WHILE
  latched. Instead the budget is derated. Every dispatch path sizes from `tdr_steps`, so the derate
  bounds chunking, the shrink and the tiles at once without touching the chunk decision's
  pin/tile/motion logic. And a latch that only bounds while latched hands the stale budget straight
  back on the first quick frame, re-arming the same eight slow frames each cycle.
- **Prerequisite 4 (zero engagement on healthy runs):** across 29 PLUTO logs from 2026-09-27 (storm,
  witness and pass-clock runs, a full battery) and the dev-box battery plus local runs, the tripwire
  fired only in `--recordtest`'s injected phase.
- **Proof on the 3080 (`--recordtest`, extended):** it engaged at frame 68, 3.038e9 → 4.0e8, with no
  growth while latched, and cleared 0.48 s later on a 3 ms frame. Self-test 190/190, 552 unit tests.
- **Not yet shown:** the dead-man saving the Radeon. The 3080 never produces 8 slow frames in the
  trap (at most 5 over 100 ms). The PLUTO before/after (one `DEAD_MAN=0 READING_POOL=0` arm, three
  default arms, §8's proof standard) is the user's to run. Prerequisite 1, a field record of a whole
  episode, is still owed.

**The PLUTO BEFORE arm (2026-09-27, user-authorized; `…130257-yw6c`): the Radeon hung outright.**

Stock-old logic (`DEAD_MAN=0 READING_POOL=0`), `SEED_BUDGET=151500`, `REF_ESCAPE_AT=655`, the crash
view, tap rung. From the console, the only record that survived:

- **At the start:** un-chunked 4.08e10-step whole-frame dispatches of 315, 1,013 and 1,393 ms. The
  budget stayed at 1.515e11 and NO GPU timing came back ("no GPU iterate timing after 30 frames").
  This was starvation, not discarding, so the pool had nothing to work with.
- **Eleven taps:** the budget stayed at 1.515e11.
- **At the settle:** 640 ms, then 2,017 ms, and then the machine hung. The agent never regained
  control; the user rebooted.
- **The 8-frame dead-man could not have fired:** the longest run over 400 ms was 2. The three AFTER
  arms were paused (a `PAUSE` file) before PLUTO came back.
- ⛔**The record did not survive a MACHINE hang:** `frames.bin`, `frames.jsonl` and `fractadyne.log`
  came back as zeros. The page cache survives a process crash, not this. The console (`stderr`) did
  survive. Field agent v9 recovers an orphaned job's run folder to the share.

**beta.132:** one frame at or past `TDR_LETHAL_MS` with no slow reading latches the tripwire at
once (`budget_blind_lethal`); here it would have fired at the 1,013 ms frame. Every slow frame now
forces the log and both record files to disk (`diag::sync_to_disk`). `--recordtest`'s 13 s wedge
proves the single-frame latch (frame 180 → 181; dead-man engaged twice). The honest limit stands:
the trigger acts after the first lethal frame, so a FIRST dispatch past the watchdog is still only
§5.1's fixed per-adapter ceiling's to prevent.

**The PLUTO AFTER arms (2026-09-27, beta.132 defaults, three runs, `…185832-fu03`, `…185833-t2jz`,
`…185834-7pc8`): all three survived, identically.**

- At the start: 319–341 ms, then ~1,020 ms. The lethal-band trigger latched and the budget went
  1.515e11 → 4.0e8.
- One more ~1,400 ms frame followed: its dispatch was already queued before the derate. The latch
  then cleared at 92–105 ms.
- The rest of each run (11 taps, a 60 s hold) had a worst frame interval of 61–80 ms and nothing over
  204 ms. The budget re-learned to 2.0e9. No lethal lines, no loss, no crash report.
- §8's proof standard is met: one BEFORE arm reproducing the failure (the machine hung), three AFTER
  arms that entered the regime and survived.
- The exit code was 1 on all three, from logcheck's `budget-blind` rule (max 0 for zoomtest). Under a
  regime instrument that line is the purpose of the run, so the rule is now `instrument_ok`
  (beta.133).

**2026-10-12 — §5.1's M2 and M3 (branch `feat/w2-pricing-module`, `f9b07d1`, `077e8ec`).** Both
byte-neutral in behavior.

- **M2:** the pricing family (28 functions and constants, not the thirteen the section lists: the
  reading pool, the blind tripwire's helpers and the dead-man arrived after it was written) moved
  verbatim to `render/pricing.rs`, which `render.rs` re-exports, so no caller changed. The property
  tests stay where they were. The module needs nothing from `render.rs`: every item reaches only
  `crate::` paths, which is the first evidence the family really is one unit. Two doc paragraphs an
  earlier move had glued onto `wall_probe_step` went back to `budget_step` and `budget_base`.
- **M3:** `mode_rate` and `motion_rate` and their arithmetic moved into `render::Meter`, with
  `bounded_motion_cut` and the rate half of `motion_wall_cut`. `Perf` keeps one `meter` field and
  delegators that pass in the view's mode and whether a reading straddles a mode switch, so the
  callers in `render.rs` are unchanged.
- **Gates, each step:** clippy findings identical before and after (148 with `--keep-going`; without
  it, the two pre-existing `approx_constant` errors stop whichever target hits them first and the
  counts differ for that reason alone); workspace 1,385 / 0 / 11; self-test 516/516, goldens 31/31;
  after M3 `--livetest tours/grand-tour.toml` 24/24 ok.
- **Next is B4 + B5, which ship together** (above). Since this section was written the code has
  gained what B4 partly assumed absent: the per-adapter ceiling (beta.135), the reading pool and the
  timing witness (beta.128–129) and the dead-man (beta.131–133). B4's remaining work is `wall_budget`,
  `ReadingProvenance`, `budget_confident`, the `Admission` token at every dispatch entry point, and
  the three deletions; B5 the actuator un-suppression. Each deletion has to be re-checked against
  today's code before it is made.

**2026-10-12 — B4 as a SHADOW first (`c3907dd`, `5f075bb`), and what it changed in B4.** `admit()`,
`budget_confident` and a wall-clock term are computed every frame and recorded (frame record schema
4: `wall_cap`, `admitted`, `admit_bound`, `confident`); nothing is sized from them. Two pieces of this
section's B4 did not survive the measurement:

- **The wall term as a second learned budget binds in healthy use.** Learned from whatever is
  dispatched, it trails every climb, and while the view moves what is dispatched is small motion
  passes. RTX 3080: a 20-octave zoomtest had it binding 86% of frames at a median 0.13× the planned
  size, a 60 s still soak 99.6% at 0.67×; every dispatch it would have shrunk (103 and 3) ran under
  5 ms. Enforced, it would have choked every settle after motion. It is now **one-sided**
  (`wall_cap_step`): no cap until a dispatch is followed by a slow interval, then that dispatch shrunk
  by `budget_step`'s arithmetic, relaxed by fast intervals, dropped at the ceiling. The wall clock may
  only ever say "too high", which is the one thing it knows that a timestamp may not.
- **`budget_confident` at 8 frames flags pinned chunk walks**, which are priced about one frame in
  ten in motion (146 of 149 flagged frames, all fast). At 16 it still flags the same run's real
  118-frame starvation (the one that tripped the wall-clock fallback).
- **Revised, on the RTX 3080:** motiontest, zoomtest and soak — the admission binds below the learned
  size on 3 frames in all (0.2% of the zoomtest), the cap never sets. The budget trap (SEED_BUDGET,
  REF_ESCAPE_AT=655, taps at the field crash view, 1117×907): the unconfident term would have
  admitted the un-chunked whole frames at 15.3 s (1.45e10 and 5.7e9 steps; 384 ms here, ~0.85 s on the
  RX 6800 XT) at 5.4e7 — the dispatches the 2026-09-27 entry above named the lethal edge. The cap did
  not set: no frame passed 400 ms on this card.
- **Not yet built:** the reaction (`tdr_steps` ← the admission), `ReadingProvenance` (readings
  already carry their pass's frame and nominal steps, which `budget_confident` needs no more than),
  the `Admission` token (the GPU crate cannot name an app type, so it would be a GPU-crate trait the
  app's admission implements, its single `impl` counted by a test), the deletions and B5. Next
  evidence: the same trap on the RX 6800 XT, where the cap should set.

**2026-10-12 — the budget trap on the RX 6800 XT, and the pairing bug it exposed (`c54af49`).**
Field build `v0.3.0-beta.19.dev.1` (the shadow above) on PLUTO, the same command as the RTX 3080
trap. Exit 0 in 53 s, regime ENTERED (9 of 432 dispatches un-chunked), logcheck PASS, slowest frame
interval 713 ms.

- **The per-adapter ceiling, not the learned budget, sized every dispatch.** `tdr_steps` sat at
  8.08e9 (df32 perturbation; 1.449e10 on the 3080) while `fe_budget` stayed at its seeded 1.515e11
  all run. The GPU readings could not have brought it down: the two that priced a whole frame read
  4.24e9 steps in 23.4 ms and in 2.7 ms (181 and 1,571 steps/ns, far past the card), and the rest
  were under 0.7× the budget and fast, so discarded.
- **The wall cap was the only signal that saw the slow frames.** Two settle grids of four tiles
  (8.06e9, 5.58e9, 1.97e9, 1.36e9) ran slow: 443 ms after the first, 357, 713 and 495 ms after the
  second. The cap set at 7.3 s and tightened at 24.5 s, and from then on bound 65% of frames, but
  nothing dispatched after it was big enough to cut (0 of 432 dispatches carried more than the
  admission).
- **⚠The first tile of every grid was priced as the whole frame.** The tile block pairs
  `fe_steps_last` with the tile's rect, but the first tile arrives on a key change (the ss stage
  moves), and the key-change stamp in `bp_finish_params`, which runs later, overwrote it: 16.97e9 for
  an 8.06e9 tile. So the first cap was 1.534e10 where the tile said 7.29e9, above `tdr_steps`, and
  could not bind the second grid. The wall-clock fallback and `motion_wall_cut` price the same slot,
  the fallback in the direction of growth. Fixed: `key_change_steps` stamps a real tile's rect.
  Schema 5 records `priced_steps`, so the pairing is read off the record rather than reconstructed;
  on the 3080 trap all 268 dispatches now record `priced_steps == nominal_steps` (the first tiles
  were 2.81e10 against 1.446e10 tiles). The one known remaining mismatch is a split live refresh,
  whose pass carries a share of the frame while the stamp prices all of it.
- **Correction to the entry above:** what the unconfident term caught on the 3080 at 15.3 s (1.446e10,
  5.71e9, 5.69e9) were un-chunked settle TILES, not whole frames.
- **Even with the fix, the reaction would have changed almost nothing in this run.** A replay of
  `wall_probe_step` + `wall_cap_step` over the decoded record reproduces the recorded cap on all
  2,249 frames; with the fixed pairing it gives 7.29e9 for the first cap, which cuts one dispatch
  (the second grid's first tile, 8.06e9 → 7.29e9). The second grid's slow intervals are not one
  oversized dispatch. Its four tiles (16.97e9 steps, ~1.6–2 s of GPU work by the wall clock) went out
  on consecutive frames, the second 23 ms after the first and long before the first could have
  finished, so they queued and the stall landed on whichever acquire waited. The tile turn holds a
  tile while the OTHER view works, never behind the same view's previous tile. A per-dispatch cap
  cannot see a queue, and the wall probe prices one tile against the queue's backlog (5.58e9 at
  713 ms → 3.13e9), which errs toward cutting.
- **Open before the reaction:** what this trap reaches on the Radeon is same-view tile stacking. No
  single dispatch was oversized: the ceiling holds each one well under a second. Switching the
  admission on would mostly shrink tiles after a slow grid; serializing a view's own settle tiles
  the way the settled chunk walk already is (at most one unpriced pass in flight, released by a
  quick present: design/mode2-chunking.md §12) would address the stacking directly. Not decided.

**2026-10-12 — settle-tile serialization (`SETTLE_SERIALIZE`, default on), decided by the user:
serialize first, then the admission.** A view's next settle tile now waits on what the GPU has
CONFIRMED complete, not on the frame interval (the trap showed a 7.4 ms interval after an 8.06e9-step
tile). Every real dispatch of a view owes one `on_submitted_work_done` registration, made in the next
`update` after eframe has submitted the frame, as the pin and motion-jam gates already do; the
callback records a sequence number, the work's dispatch-to-completion time and its steps
(`Perf::view_done`). `render::settle_tile_waits`: nothing outstanding, go; three or more outstanding,
wait; fewer, go only if the last completed work was at least 0.7× this tile and took under 100 ms,
otherwise wait. A registration older than 3 s releases the gate (past the 2 s watchdog: a lost
device or a callback that is not coming) and logs one line. A harness that never runs `update`
never registers, so it never holds; the synchronous ones retire through
`retire_synchronous_dispatches` as for pins. The frame record's `queue_busy` (schema 5, extended in
place: no schema-5 file had left this machine) shows the gate's input.

- **Why not the chunk walk's quick-present drain:** the frame after a dispatch is quick while the
  GPU still runs it (the swap chain hides a pass for about two frames, as the pin gate's comment
  already says). A drain on it would have released the trap's second tile exactly when it was
  released anyway.
- **Why not strict one-in-flight:** settles only tile where chunking cannot serve (auxiliary
  colorings, formulas past power 3, missing device capability) or where the frame fits the learned
  budget but not the ceiling. On the RTX 3080 at the trap's view in stripe coloring, 1920x1200, a
  cheap settle (bootstrap-sized tiles, each a few ms of GPU) reached full resolution in 0.68 s
  unpaced, 1.39 s strictly serialized, 0.91 s with the rule above capped at two outstanding (a
  completion is noticed two to three frames after its dispatch, so one cheap tile per frame keeps
  two outstanding) and 0.80 s capped at three. The heavy ss 2 grid after it (six ceiling-sized
  tiles) took 4% longer serialized (1.96 → 2.04 s, three interleaved runs each), with one frame
  fewer over 200 ms and the worst 326 ms against 365 ms. Serialized, that first settle also went on
  to ss 2 without a further interaction, which unpaced it did not: the budget kept learning from
  readings during the holds.
- **The trap on the RTX 3080:** both grids serialize (every tile after a slow one waits for the
  queue to empty; only the small last tile pipelines, behind a fast predecessor of more than its
  size). The first tile of each grid is still a 1.45e10-step dispatch and still the slow frame
  (316 ms): one oversized dispatch is the admission's job, not the queue's.
- **Not affected:** motiontest, the 60 s soak and the 20-octave zoomtest never tile on this card,
  so the gate never holds there; all three PASS.
- **Next:** the admission's reaction (`tdr_steps` ← the admission), then one PLUTO run of the trap
  for both (ask first).

**2026-10-12 — serialization on the RX 6800 XT (field build `v0.3.0-beta.19.dev.2`, PLUTO, the
same trap; user approved an interim run).** Exit 0 in 52 s, logcheck PASS. Both grids went out one
tile at a time, with holds between, exactly as on the RTX 3080. The worst frames did not improve:
386 ms on the first grid (443 unpaced), 734 ms on the second (713). On this card in the trap's
regime ONE 8.06e9-step tile takes about a second, and frames stall behind it while the gate holds,
so what remains is the size of a single dispatch, which is the admission's job. It also showed the
frame-interval wall probe was the wrong instrument once tiles are serialized: a tile's cost now
spreads over several frames (234, 386, 345 ms for the first grid's tiles, none over 400), so the
cap never set on the first grid. The unconfident term bound 19 frames: six motion episodes whose
4.7e6-step passes were under it anyway, and one at a settle start (f722–725), where the grid's
first 8.06e9 tile went out while the budget was unconfident and confidence returned three frames
later.

**2026-10-12 — B4's reaction: the admission sizes every dispatch (`ADMISSION`, default on).**
What §5.1 specifies, adapted to today's code and to what the shadow and the two field runs measured:

- **`size()` and `admit()` are kept apart, as §5.1 says.** `tdr_steps` stays the plan (the
  supersampling, the tile allowance), so one unconfident frame cannot knock the ss ramp down;
  `adm = admit(...)` bounds what goes out: the chunk decision (a frame over the admission chunks),
  every chunk pass, settled and moving, the walk's iteration floor (it lifted admitted passes
  straight back to 256 iterations: 3.9e8 steps against 4.8e7 on the RTX 3080 trap), every settle
  tile, the un-tiled frame's resolution shrink and the live refreshes. `frozen_budget` stores the
  admission, since that is what sized a reprojected frame's source.
- **Unconfident: chunk, never freeze a tiny grid.** §5.1's "chunk at the bootstrap size" is what the
  chunk decision now does. A grid is different: it freezes its tile side on its first tile, and a
  view is often unconfident for the first frames of a settle, so a grid sized then would keep
  opening-guess tiles for life (5.4e7 against 1.45e10 on the RTX 3080 trap). A grid about to freeze
  its geometry waits for a confident budget instead (`GRID_CONFIDENCE_WAIT_FRAMES`, 30; the arm
  frame's own reading normally lands in two or three).
- **A tile over the admission goes out as strips** (`settle_strip`): when a grid's own tile sets the
  wall cap, the rest of the grid would otherwise exceed it (RTX 3080 stripe: three tiles of
  1.1–1.45e10 after a cap of 8.9e9). Rows of the frozen tile, whole rows that fit, in order; the
  finished grid repeats the last strip, not the whole tile, so the GPU still dedupes it.
- **The wall cap is priced by completion** (the settle gate's callbacks record each dispatch's
  dispatch-to-completion time and steps) and reacts only past `TDR_LATENCY_ACCEPT_MS` (600 ms),
  aiming back at 400. Settled passes are sized to land near 400 ms and a completion reads a frame or
  two late, so a 400 ms trigger would make the cap a second controller of every walk.
  ⭐Since 2026-11-29 (`wall_price`) a late completion sets nothing where the app's own thumbnails
  were still ahead of a small job, a job that size has come back at once, and no other stretch of
  them excused the reading before; the clock starts when the `update` that planned the job is done
  (`work_sent_at`). Everything else cuts as it did.
- **Not deleted, deliberately:** the `wall_fallback` latch is still the only way a device without
  timestamps learns a budget (the one-sided cap can lower a size, never grow one); the
  present-throttle vetoes stay, and the cap gained one, because under a throttle the callbacks fire
  at the throttled frame rate and would walk the cap to the floor (the 2026-09-04 crush moved from
  the budget to the cap). §5.1's deletions were written for a two-sided `wall_budget` that the
  shadow replaced.
- **B5 not made, and why it is no longer needed for B4's safety:** §5.1 calls B4 without B5 "a worse
  intermediate" because the `!chunk_over` suppressions would keep a too-large budget from shrinking
  the frame. Here the admission feeds `chunk_over` itself, so a budget the wall clock or confidence
  distrusts makes the frame chunk; the suppressions only keep the iteration axis in charge where it
  serves, which the chunk walk's own serialization bounds. Re-examine if a non-chunkable moving
  frame (auxiliary coloring) turns up over its admission in a field log.
- **Not built:** the `Admission` token (a GPU-crate trait with one app implementation, counted by a
  test). Today every live dispatch size reads `adm` in `build_params`, which is a claim checked by
  review, not by the compiler; the token remains the way to make it structural.

Evidence, RTX 3080 (three interleaved runs per arm unless stated):

- **Healthy cost:** stripe at the trap's view, 1920x1200, `ADMISSION=0` against `1`: every settle
  stage within a few ms (full-resolution ss 1 0.79 against 0.79 s, ss 2 1.95 against 1.95 s); the
  post-tap settle 2.41 against 2.46 s, 6 tiles against 8 pieces (two tiles split by a cap one of
  them set), one frame fewer over 200 ms, 0 dispatches over the admission.
- **The trap:** the cap set once, at 9.1e9, after the second grid's first tile took ~640 ms from
  dispatch to completion (the first grid's identical tile took ~265 ms and set nothing); dispatches
  over the admission 1 of 273, the walk's first settled pass, whose nominal count includes the free
  series-skip prefix.
- **motiontest, 60 s soak, 20-octave zoomtest:** PASS; the admission bound below the learned size on
  3 zoomtest frames and none elsewhere. The 7 motiontest dispatches over it are passes already at one
  iteration of the whole frame (a chunk pass cannot be smaller), all under 5 ms in the shadow runs.
- **Gates:** clippy findings identical (148); workspace 1,420 / 0 / 11 (+5: the accept-window and
  four strip tests); self-test 516/516, goldens 31/31, after one harness change: `deep_build` now
  marks the injected converged budget as fed each frame (no reading ever arrives there, so the
  admission called it unconfident after 16 frames and "a completed tiled settle REVEALS" ran out of
  frames). Its checks then measure exactly what they did before (491 frames, license 7873, pass
  4.333e9).
- **Next:** one PLUTO run of the trap with this build (ask first), then the token.

**2026-10-12 — B4's admission on the RX 6800 XT (field build `v0.3.0-beta.19.dev.3`, PLUTO, the
same trap; user approved).** Exit 0 in 52 s, logcheck PASS, 0 of 225 dispatches over the admission.

| run (same command) | frames > 200 ms | > 400 ms | worst five (ms) |
|---|---|---|---|
| dev.1, shadow only | 7 | 3 | 713, 495, 443, 392, 357 |
| dev.2, + settle serialization | 7 | 2 | 734, 496, 386, 346, 345 |
| dev.3, + admission | 6 | 1 | 468, 393, 340, 315, 282 |

- **The cap set on the first grid's first tile** (8.06e9, the ceiling's size, ~0.7 s to completion):
  4.83e9 at 7.4 s. The next tile went out as two strips (4.83e9 + 7.5e8), as designed. A fast
  representative completion later relaxed it to 5.18e9.
- **The second settle sized its grid from the cap** (528-pixel tiles, 5.16e9). In the trap's later,
  heavier regime that tile took ~0.9 s (the 468 ms worst frame), and the cap tightened to 2.58e9.
- **Then the settle changed path.** The chunk decision compares the frame's ss 1 cost (4.24e9) with
  the admission. Against the 8.08e9 ceiling it fit, so earlier builds tiled at ss 2; against
  2.58e9 it does not, so this build chunked, and the walk finished cleanly (no frame over 85 ms) at
  ss 1, which is where a chunked settle stays: its supersampling is capped by what one
  full-iteration dispatch affords. dev.1 and dev.2 ended this view at ss 2, tiled; dev.3 at ss 1,
  chunked. That is §5.1's "chunk whatever the budget says" applied where the wall clock distrusts
  the budget, and it is the existing preference for the iteration axis (tiles in an escaped-
  reference storm cost the full chain each). The price is the view's final supersampling, on a view
  whose tiles ran past half a second.
- **Unconfident:** 30 frames bound, all with passes already under the admission; the binding term
  flips often in motion (the log holds back 9–11 changes per 2 s line).
- **Open:** whether a hostile view should keep its ss 2 as admitted tiles rather than an ss 1 walk
  (a policy choice, not a safety one: both bound every dispatch); the `Admission` token.

**2026-10-12 — W2 gate 2, and the present-throttle detector fixed for a backlogged queue (U11/U12).**

- **Gate 2 (`e4eff9e`), `--selftest`: "a STALE budget chunks inside the admission, and recovers".**
  The 1.3e30× deep block with its converged 1.666e10 budget: 24 frames fed, 40 with no reading
  reaching the budget while passes go out, 24 fed again. Today: 25 unconfident dispatches at an
  admission of 4.0e8, none over it; fed again, the admission is the learned size and passes regrow
  to 1.666e10. Control: `--set ADMISSION=0` turns it red (25 of 25 over, worst 41.65×). Gate 4's
  anti-latch half is the same check's recovery leg; the existing live-res checks run through the
  admission unchanged (491 frames, license 7873, pass 4.333e9). Gates 1 (replay corpus) and 3 (a
  Radeon torture rung; the dev.1–dev.3 trap runs stand in for it) remain.
- **U11/U12.** `present_throttle_step` counted a slow frame that dispatched nothing as compositor
  evidence, and a serialized walk or a held settle tile dispatches nothing while its own pass runs:
  on the RX 6800 XT trap (dev.2) a 734 ms hold behind an 8.06e9-step tile counted, the count reached
  2 of the 5 that freeze the wall-clock safeguards, and a longer grid of slow tiles would have frozen
  them in the middle of the backlog they exist for. The caller now passes "dispatched, OR has work
  of its own still in the queue" (the settle gate's completion callbacks, `view_outstanding`). With
  an idle queue nothing changes; in a genuinely throttled serialized walk the first hold after a
  dispatch no longer counts (its callback is registered but not yet fired) and the later ones do,
  so detection arrives one frame later. No harness simulates a compositor throttle, so that half is
  argued, not measured. RTX 3080: motiontest, soak and zoomtest never counted a frame; the trap's
  two counted frames both had an empty queue.
- **The review's detailed findings are gone.** `verified.md`, the catalog and the subsystem maps
  lived in session Temp folders that were emptied on 2026-09-30; only this document's §11 one-liners
  and prose survive. U23 (`mode_rate`'s session-long minimum: kind filter and decay) and U40 (the
  motion pacer's wall LIFT) are therefore re-derived from the code before they are changed.

**2026-10-12 — U23 (`cee0b62`) and U40, re-derived from the record.**

- **U23: `mode_rate`'s minimum recovers.** Every GPU reading of every kind fed a session-long
  minimum that sizes the opening guess (40 ms at that rate, clamped to [4e6, 4e8]) and the chunk
  walk's floor. In each run the minimum was set by small MOVING passes: the RTX 3080 trap's storm
  passes (3.9e6–7.8e6 steps at 1.5–4e6 steps/ms against 4–7e7 for big passes; opening guess 4e8 →
  5.9e7), the RX 6800 XT's (6.8e5; 2.7e7), and a healthy motiontest's mode-0 pass (2.6e6, where a
  same-sized pass two frames earlier read 2.5e7). With B4 the opening guess is the unconfident
  admission. `mode_rate_step`: a slower reading is still adopted at once, a faster one raises the
  minimum at most 2× per `MODE_RATE_DOUBLING_S` (10 s). Safe by construction, because both readers
  are clamped to their historical constants. The kind filter U23 also names was not substantiated:
  the readings that set the minimum were 1–10 ms passes in genuinely slow regimes, not fixed-cost
  slivers. RTX 3080: the trap's minimum still falls in the storm and ends at 2.7e6 against 1.1e6
  (opening guess 1.09e8 against 4.55e7); the zoomtest's ends at 7.6e7 against 2.8e7.
- **U40: the motion pacer's LIFT counts only a dispatch made while moving, bounded 2× per event.**
  The lift set the motion rate to `steps / interval` for any dispatch of the last two frames whose
  next frame fit 40 ms. A still settle tile followed by a quick frame (submission is asynchronous)
  lifted it 350× on the RTX 3080 trap (1.4e7 → 4.9e9 steps/ms) and 22–58× on the RX 6800 XT (tiles
  and settled chunk passes). Now: only a dispatch made while the view moved (`view_dispatch_moving`)
  counts, through `bounded_motion_lift` (`MOTION_LIFT_MAX` = 2, the mirror of the cut). The trap
  now has no one-frame rise over 2.3×.
- **Tried and dropped: proving the lift by a COMPLETION** (dispatch to callback) instead of the next
  frame. It closes the "a frame that never waited" half for moving passes too, but over six
  interleaved zoomtest pairs it raised the on-screen lag from a median 0.306 to 0.336 octaves (a
  completion is noticed up to a frame late, understating a small pass's rate). The kept variant
  matches the previous build (lag 0.304 against 0.301, refreshes 34.0 against 33.8/s). Open: a big
  PINNED pass followed by a quick frame can still prove a rate it has not shown.
- **Outlier runs, recorded:** in 12 zoomtest runs of the two U40 variants, two had frames over 50 ms
  (5 frames, max 98.9 ms, at pinned passes of up to 1.5e10 nominal steps during reference builds);
  the previous build's 12 had none. The kept variant can only lower the motion rate relative to the
  previous build (it removes lifts and caps the rest), so it cannot have sized those passes larger,
  and 2 of 12 against 0 of 12 is within chance (Fisher p ≈ 0.24). If such frames show up in a field
  log, look at pinned-pass sizing at deep iteration ranges first.

**2026-10-12 — U46: the wall-clock fallback no longer clears the motion-jam backlog.** When the
fallback priced a dispatch it zeroed `full_inflight`, the owed registrations and the fired
callbacks, on the grounds that "the interval at which the queue finally stalls proves the whole
queue drained". It does not (the frame after a big dispatch is quick while the GPU runs it), and the
backlog is what the motion-jam gate counts; completion callbacks retire it, with or without
timestamps. With GPU timestamps declined (`FRACTADYNE_NO_TIMESTAMPS=1`, the fallback on for 97–99%
of frames), two interleaved runs each of zoomtest, motiontest and the trap on the RTX 3080: the old
build's motiontest shows the zeroing (the backlog dropping from ≥ 2 to 0 in one frame, once a run),
the new one's backlog reaches 4 and is retired by completions; slow frames, worst frames and the
zoomtest and trap are unchanged. Found on the way, pre-existing (the dev.1 build fails the same way):
`--motiontest` fails A2 without timestamps, "no complete refresh was adopted during motion — detail
stopped streaming"; filed in TODO.md under Open bugs.

**2026-10-12 — U49 (in-flight pricing and the lethal shed are off for unpinned motion): covered by
B4, no code change.** Re-derived: `bp_chunk_tiling` records a pass in flight, drains and prices it,
and sheds the band licenses on a lethal accumulator only `if !interacting || pin_frame`; an unpinned
moving pass clears `chunk_inflight` and is never priced by the wall. What reacts to a slow moving pass
now is B4: every dispatch's completion is priced into the wall cap whatever its kind
(`view_done`, `0ac2ac1`), a completion past 600 ms sets or tightens it, and the admission bounds
every later chunk pass, tile and frame by it, moving or not. The licenses the shed would lower size
settled passes, which the admission bounds too. In-flight detection would act no sooner: while a
lethal pass holds the queue, the frame loop is blocked at acquire and runs again when the pass
completes, which is when the completion prices it. Not measured: no harness produces a lethal moving
pass on the RTX 3080 (an inflated rate estimate only exercises the ×2 growth limiter and the motion
cut), and on the RX 6800 XT trap with B4 (dev.3) every moving pass was fast (worst frame 468 ms, a
settled tile). A gate needs §7.2's gate 3 (an extra-GPU-load rung that raises the real per-step cost
under unchanged pass sizes), which is W9's instrument and not built.

**2026-10-12 — without GPU timestamps, pins never adopted a refresh: fixed.** Found while testing
U46: `--motiontest` with `FRACTADYNE_NO_TIMESTAMPS=1` failed A2 ("no complete refresh was adopted
during motion") on the RTX 3080, on the dev.1 field build (main's behavior) too. Two defects:

- **No pin pass was ever priced.** A pin pass is priced by its own GPU timestamp, or by its completion
  stamp after `PIN_PRICE_WAIT_FRAMES` (5). Up to `PIN_INFLIGHT_MAX` (2) pin passes may be queued, so
  a new one went out every frame and restarted the wait; without timestamps none was priced (0
  pin-price lines in a traced run, against 34 with timestamps), the band license never grew from its
  opening value, and a pin crawled ~1,500 iterations a frame toward a 1,000,000 ask until it drifted
  out. `pin_pass_priceable`: without timestamps a pass is priced as soon as its completion has been
  seen, and `pin_inflight_max` holds the pin to one pass in flight so that it can be.
- **The completion-stamp price counted the pipeline as cost.** It subtracts `PIN_PASS_FRAMES` frames
  of latency, measured in `frame_ms`, which excludes the frame cap's sleep: ~3 ms at a capped 60 Hz
  where a frame takes ~16.7. Every pin pass then read ~25 ms against the 20 ms target and its license
  halved. `Perf::frame_period_ms` is the raw period, sleep included, and the price now subtracts it
  (prices of 0–1 ms for the same passes; licenses grow ×2 a pass).

Without timestamps the motiontest now passes, three runs of three, adopting 36–40 complete refreshes
(0 before); with timestamps it passes as before (12–14). That the no-timestamps path now adopts more
is itself a finding: with timestamps only 34 of 622 pin passes were priced (readings pair to the
latest pass, and a new pass usually replaced it first), so the timestamp path's pins are
under-priced too. Follow-up, not done: price pin passes by completion with timestamps as well, and
measure cadence at 4.0×, the reason `PIN_INFLIGHT_MAX` is 2.

**2026-10-12 — `MOTION_LIFT_MAX` 2 against 4: no difference beyond run-to-run noise; kept 2.** After
U40 the motiontest seemed to adopt fewer complete refreshes than the build before it (12–13 against
14–15 a run). Four interleaved runs each of the motiontest and the 20-octave zoomtest, RTX 3080:
complete adoptions 15, 12, 14, 13 (bound 2) against 16, 15, 12, 12 (bound 4), median 13.5 both;
zoomtest pinned adoptions median 73.5 against 76, on-screen lag 0.315 against 0.291 octaves, and one
bound-2 run with six frames over 33 ms (max 47 ms) where the bound-4 runs had none. The spread
inside each arm covers the gap, so the earlier U40 deficit was mostly noise too, and the committed
bound stays: it is the mirror of `MOTION_CUT_MAX`, and nothing measured asks for a looser one.

**2026-10-12 — one pin pass in flight, every pass priced, timestamps or not (`PIN_INFLIGHT_MAX`
2 → 1).** The no-timestamps fix showed that path adopting three times the refreshes of the
timestamped one, because with two passes in flight a reading pairs only to the latest pass and
34 of 622 were priced. An interleaved A/B on the RTX 3080 with the completion rule everywhere:

| | committed (2 in flight) | 1 in flight, every pass priced |
|---|---|---|
| motiontest complete adoptions (4 runs) | 16, 15, 15, 12 | 43, 43, 44, 43 |
| zoomtest 20 oct: on-screen lag, mean (3 runs) | 0.27–0.35 oct | 0.10–0.12 oct |
| … worst held magnification | 2.13× | 1.51× |
| … pinned refreshes adopted | 68–79 | 144–158 |
| … frames over 50 ms | 4 (three runs) | 0 |
| zoomtest at 4.0×: on-screen lag | 0.77–0.89 oct | 0.55–0.65 oct |
| … pinned refreshes adopted | 31–34 | 33–36 |

The zoomtest's "real refreshes" fall (33/s → 15/s at the default rate) because it counts frames that
re-iterated, and a pin dispatches a pass about every second frame now; what is ON SCREEN (the lag) is
what improved. The reason two were allowed — strict serialization made a pass every third frame and
at 4.0× a 60k-iteration refresh outlived the drift abandon — predates pricing by completion: then an
unpriced pass's license never grew, now each pass grows the next. `pin_pass_priceable` prices by the
reading when it lands first, else by the completion stamp once seen, else after the 5-frame wait.
The refresh-resolution sizing still counts the rate's frames as passes; it was left as measured.

**2026-10-12 — the RX 6800 XT on field build `v0.3.0-beta.19.dev.4` (everything since dev.3: U11/U12,
U23, U40, U46, the no-timestamps pin fix, one pin pass in flight), user approved; dev.3 run alongside
as the baseline on the same card.** All five runs exit 0, logcheck PASS.

| PLUTO, same command | dev.3 | dev.4 |
|---|---|---|
| zoomtest 20 oct: frame on screen lags the view | 0.316 oct | 0.099 oct |
| … pinned refreshes adopted | 69 | 159 |
| … frames over 33 ms / over 50 ms | 17 / 0 | 21 / 0 (p99 33.5 → 38.2 ms) |
| motiontest complete adoptions (both PASS) | 16 | 52 |
| budget trap: frames over 200 / 400 ms, worst | 6 / 1, 468 ms | 5 / 2, 484 ms |
| … dispatches over the admission | 0 | 0 |

The motion result carries over from the RTX 3080: the picture on screen is three times closer to the
view and pins complete two to three times as often. The Radeon shows a few more frames between 33
and 48 ms in the zoomtest (17 → 21, none past 50): the priced pin passes grow, and on the slower card
a grown pass costs a frame now and then. The trap is unchanged within run-to-run spread; its worst
frames remain single settle tiles at the cap. In the trap the opening guess (the unconfident
admission) now sits near 5e6 steps: the storm keeps re-lowering the per-mode minimum faster than
U23 lets it recover, as designed.

**2026-10-12 — U53 (the steering loop's cadence and pacing are silently rescaled by the cost loop's
failures): made visible, behavior unchanged.** Re-derived: the autopilot re-evaluates its target
every max(0.35 s, 1.5 × `frame_ms`), so frames slowed by a mispriced dispatch stretch the steering
with them; the Quality priority caps the zoom speed from the refresh period (floored at
`QUALITY_MIN_SPEED_FRAC`, so it cannot stall); the glide's own step is already bounded (egui's
stable `dt`, clamped to 100 ms). Nothing recorded or logged either rescaling. No harness measures
steering quality under a failing cost loop (`--autodive` hammers the controller; the CL-10
target-motion replay measures the aim), so changing the steering would be a fix to a mechanism
argument. Instead: frame record schema 6 records `ap_eval_s`, `ap_speed` and `ap_cap` every frame
the autopilot runs, and `[fd-autopilot] steering re-evaluates every …` is logged once per episode
when the cadence passes twice its base. A 60 s `--autodive` on the RTX 3080, plain and under the
trap's instruments, never stretched it (worst frame 37 ms: with B4 and the serialized tiles those
harnesses no longer reach sustained slow frames), so the line itself is not yet exercised. The first
field log in which the cost loop slows a dive will show it.

**2026-10-13 — W3 begins. U3/U47 (the pin gate's wall-clock escape opens on the hardware it
protects): built as §5.6 specifies, inert on the RTX 3080, awaiting the RX 6800 XT** (`8de994d`,
`feat/w3-pin-timeout`). The gate now waits `pin_gate_timeout_us(registered, last_dt_ms, scaled)`:
with the pass's completion callback registered (`update` has drained its registration), four frame
intervals, never under the flat 170 ms nor past `SETTLE_COMPLETION_TIMEOUT_US` (3 s); never
registered (a harness without the event loop), the flat 170 ms. `PIN_TIMEOUT_SCALED` (default 1;
0 = flat) is the A/B arm. Because §5.6 warns that changing this without a measurement changes pin
serialization on hardware we cannot observe, it is measured either way: `Perf::pin_escapes` counts
each release before a completion, frame record schema 7 carries it, the first per view is an
always-on line. RTX 3080, wiped config: 0 escapes under either rule in 3,465 frames (20-octave
zoomtest at 1.0× and 4.0×, motiontest; ~1,500 frames with a pin in flight) and in the
no-timestamps motiontest (PASS, 38 complete adoptions), so on this card the two rules behave
identically. The dev.4 PLUTO records cannot answer whether the RX 6800 XT escapes: `pin_inflight`
stays at 1 across back-to-back passes (a new pass goes out in the frame the last completes), so its
spans are trains of passes, not passes; the 3080's own median span is 231 ms with 0 escapes.

**2026-10-13 — U48 (one band ledger, two targets, two lanes): not reproduced on the RTX 3080; behavior
unchanged.** Pins (20 ms target, ×4 fast lane) and the settled walk (400 ms, ×2) share each view's
ledger, so a license the walk earned could size a pin pass ~20× its target. Traced (`TRACE=tile`
`pin-price`): the budget trap's taps (1 s settles between 0.08-octave taps at 4.0×), 154 pin passes,
worst 28 ms; the motiontest (1M ask, settle then dive and glide), 275 pin passes, 5 over twice the
target, worst 74 ms, and all five are band-0 first passes whose size includes the free series-skip
prefix (size 4× the license), not passes sized by an inherited license. Two things keep inheritance
cheap: a pin pass stops at its band's edge (`chunk_band_end`), so in the narrow low bands no license
can make it long, and the ledger SURVIVES interaction on purpose (clearing it per pin made every pin
re-climb from the floor and drift out before adopting). Keying the ledger per lane would bring that
re-climb back after every settle, on a mechanism argument. The RX 6800 XT's pin-price trace on a
deep, high-iteration motion run is the evidence still wanted.

**2026-10-13 — W3 on the RX 6800 XT (dev.5, PLUTO; the user's standing go-ahead to queue).** Both
arms of `PIN_TIMEOUT_SCALED`, one run each, plus the motiontest's pin-price trace:

- **U3/U47: inert on this card too.** `pin_escapes` 0 in all six runs. Scaled against flat:
  motiontest 52 against 56 complete adoptions (PASS both); 20-octave zoomtest lag 0.098 against
  0.108 octaves, 160 against 158 pinned refreshes; the budget trap lag 0.138 against 0.120, worst
  frame 392 against 497 ms. With no escape in either arm the two rules behaved identically, so these
  differences are the runs' own spread. The scaled rule stays (§5.6), and the counter will show it
  the first time a field log reaches it.
- **U48: not reproduced on this card either.** 226 and 228 traced pin passes, median 0 ms, p95
  ~20 ms, worst 44 ms; the 3 over twice the target are band-0 first passes carrying the series-skip
  prefix (size 4× the license), as on the RTX 3080 — none sized by an inherited license. Closed as
  not reproduced on either card; the shared ledger stays.

**2026-10-13 — U4 (the chunk-pass price has no constant term): measured, small on both cards;
closed by measurement** (`1b817c3`). `--chunk-sweep` now fits the per-pass fixed cost (each window
size walks the same bracket, so total = passes × fixed + rest; the least-squares slope, with its
standard error), warms the card up first, and exits with a verdict (§7.3 gate 1: vacuous, a
resolved fit outside 0.5–2× the adapter's calibrated value, or an odd/even height cliff past 10×).
The value is a calibration (`validation/calibration/ceilings.toml` `pass_fixed_ms`, read through
`calibration::pass_fixed_ms()`; `--set PASS_FIXED_MS` still wins). RTX 3080: 0.193 ± 0.043 ms at
the all-interior view, 0.223 ± 0.043 at the structured crash view, 0.209 on a third run — two views
15% apart, so MEM-16's exemption holds; calibrated at 0.21, which the gate now holds it to. RX 6800
XT: −0.06 and +0.01 ms at the same views (dev.5, no warm-up) and 0.28 ± 0.10 on 2026-09-27, all
inside its ~±10 ms run-to-run noise on ~12 ms of signal: UNRESOLVED, so it stays on the default 0.2.
⚠The "~1 ms on the RX 6800 XT" this document and `PASS_FIXED_MS`'s note took from live readings is
not borne out by the wall clock: those readings pair with the wrong dispatch on that card. So U4's
premise — a retreat asymptotes at a cost the model wrongly calls ~zero — does not hold: the floor
pass's fixed cost really is ~0.2 ms. Not built, because a ~0.2 ms term against 10–400 ms pass
targets moves nothing: §5.2's session-learned intercept (W3 step 3) and applying the term beyond the
motion pacing (step 4). The sweep's first pass carries ~4–5 ms (RTX 3080) to ~11 ms (RX 6800 XT) of
one-off cost; the harness allocates the walk's state textures per call, which the live path keeps,
so that is the harness, not a per-walk cost of the live walk.

**2026-10-13 — W3 gate 2: a retreat says what it reached** (`a64c9f1`). `render::retreat_outcome`
(`Applied { from, to }` or `NoActuatorReachable { at }`, `#[must_use]`) at both emergency retreats:
the in-flight lethal-band shed compares the pass's window with the walk's floor, the lethal-band
frame reading compares its steps with the budget it retreats to. Each records the outcome per view
(frame record `retreat`, schema 8) and, when nothing was reachable, says `RETREAT REACHED NOTHING`
in its always-on line. Self-test "a retreat that reaches nothing says so"
(`--selftest-filter retreat`): a 1,125 ms reading with the budget at its floor comes back
NoActuatorReachable with the line logged; at 1e10 steps it is Applied, to 3.56e9. It feeds
`wall_iterate` (prices the budget like a GPU reading without latching the mode's worst rate) and
restores what it touches; its two deliberate lethal lines get a self-test allowance of exactly 2 in
the `lethal-band-frame` log rule. B5 stays unmade: with the admission feeding the chunk decision, the
floor a retreat reaches is the admission-bounded walk floor, so `NoActuatorReachable` is the rare
answer it should be — if field records show it often, that reopens B5.

**2026-10-13 — W3 gate 3: `--deviceloss-repro` has a criterion and an exit code** (`35ef1a0`). The
verdict now returns its cost model (a window costs `exp(winter)·W^b` at the safe area, scaled by
`area^a`), and the harness asks the LIVE path what it would dispatch first at the view — it waits for
the live reference, reads `build_params` with a fresh budget and with the field's stale 1.515e11
(confident), and prices each first dispatch. RED (exit 2) when one is predicted to reach
`TDR_LETHAL_MS` while the live path would not have chunked it; vacuous is a fail too. RTX 3080 at the
default view (Seahorse p998 nucleus, 2^54, 1728×1201): PASS — fresh, chunked, first pass 192
iterations ~6 ms; stale, the dispatch ceiling binds it to 1.45e10 steps and the frame chunks, first
pass 256 iterations ~8 ms. The gate can go red: with `DISPATCH_CEILING=0` and the explicit cap and
ceiling lifted, at a 50,000-iteration ask the stale arm sends the whole frame unchunked, predicted
1,357 ms — FAIL (predicted, never submitted). Three layers stood between the stale budget and that
dispatch here: the per-adapter ceiling, the explicit dispatch cap, and the admission's chunking.
⚠Not yet on the RX 6800 XT: the field agent deliberately refuses `--deviceloss-repro` (its window
axis reaches a ~1.4 s dispatch on the RTX 3080); widening its allow-list is the user's call.

**2026-10-13 — W3 closes.** The rest of it:

- **U38 (the steering probe, accounting half)** (`fe8fac4`): the autopilot's synchronous probe is
  timed into `offscreen_ms` (the tripwire subtracts it, as it does a CLI render) and recorded,
  `probe_ms` in schema 9. On the RTX 3080 a 1e8 `--autodive` ran 116 probes, median 22.6 ms, up to
  43.3 ms: a frame and a half of UI-thread time every 0.35 s that no accounting had seen. Not routed
  through `admit()`: it is one ≤128×128 dispatch, and its cost is now visible. The aggregate half
  stays a named non-goal. ⚠Fixed on the way: the record's per-frame events are PENDING (set by the
  event, cleared by the record) — `emit_frame_records` runs after `frame_idx` advances, so a stamp
  taken earlier in the frame never matched, and `retreat` (`a64c9f1`) had the same flaw.
- **U17 (recorded half)** (`dca59ac`): the record already carried `ctr_rebase` and `ctr_px` (W1);
  `framelog.py summarize` now reports rebases per sampled pixel and how many readings exceed 4 while
  the frame was not chunked (W9's criterion). The same autodive: 82 such readings, max 4.89, on
  frames whose worst was ~250 ms — so a threshold of 4 may be too sensitive at shallow df32 depths,
  where a rebase is cheap. W9's to settle. The refusal half stays §5.8's reference fitness.
- **The RX 6800 XT's fixed term, with the warm-up** (dev.6, two requests × 2):
  −0.23 ± 0.20 and −0.22 ± 0.20 ms at the all-interior view, 0.06 ± 0.21 and 0.004 ± 0.10 ms at the
  crash view — UNRESOLVED every time, so PASS (an unresolved fit is not judged) and no calibration
  entry; odd/even 1.01–1.10×. The warm-up does not change the Radeon's answer: its per-pass fixed cost
  is below its noise, |F| ≲ 0.4 ms. The default 0.2 stands for it.

W3's gates, where they stand: (1) `--chunk-sweep` is a gate — vacuous, a resolved fixed cost outside
0.5–2× the calibration, or an odd/even cliff past 10× exit 2; (2) `--selftest-filter retreat`; (3)
`--deviceloss-repro`'s criterion, PASS on the RTX 3080 with a control that goes red, not yet run on
the RX 6800 XT (the field agent's allow-list refuses the harness). Not built, by measurement: the
session-learned intercept and the fixed term beyond motion pacing (U4's premise does not hold on
either card). Not changed, by evidence: U48's shared ledger (not reproduced on either card). Exit
criterion "a shed to the window floor measurably reduces wall time per pass on the Radeon": with a
~0.2 ms fixed term, a floor pass costs its iterations, so a shed does reduce it; the "243 sheds at
size=2 over 700 s" memory note it was written against remains unverified.


**2026-10-13 — W4 begins: what a frame IS, and who owns the walk's identity** (`feat/w4-frame-plan`,
off `feat/w3-pin-timeout`). Instrumentation first (`adba77b`): `render/frame_plan.rs` with
`FrameKind` (placeholder, reproject, pin-walk, motion, hold, settled-walk, tile, accum, settled),
decided once in `bp_finish_params` from what the frame handed the GPU, and `WalkSig` — the walk
identity with private fields and ONE constructor (`WalkSig::of`); the tuple `ChunkSig` is gone, so a
walk identity cannot be assembled by hand where an input could be forgotten. Frame record schema 10:
`frame_kind`, `walk_sig`, `walk_restarted`, `hold_floor`. A restart that throws a part-way walk away
(`walk_restart_discards`: cursor past 0 and short of its end; an adopted pin's walk is USED, not lost)
is counted per view and becomes `--motiontest` A4. Baseline (RTX 3080, three runs): 3 restarts in
every dive, 30–36 in every Home glide — the glide's are pins outrun every ~6 frames at a 1M ask,
abandons rather than a re-chosen walk, so A4 is gated on the dive (RED past 12, §7.4) and the glide is
reported.

**2026-10-13 — U39 closed** (`252eba1`). The four held-frame transforms take their scale from one
helper that records which floor applied, and the record convicted the inference before any change:
every Home-glide frame took the JUMP floor (the glide writes no `zoom_vel`), and it bound on 7 moving
frames of one baseline run in three. A per-frame speed threshold could not replace it — the record
showed the smoothstep Home glide moving ~3 octaves a frame from 1e31, and from 1e30000 it peaks near
277 — so a jump is decided by `frame_plan::is_jump_in`: a frame that zooms IN by more than 1.5
octaves AND more than 4× the previous frame's step (a step from rest; only a zoom-in matters, the
floor bounds magnification), kept by `hold_jump_next` while that held frame stays on screen and
cleared at every latch. `--motiontest` gains A5 — a 100× click-to-zoom at depth through the real
actuator, RED if a held frame took the DIVE floor past 8× (`hold_floor` 4, the 11-pixel patch) — and
A6, no moving frame shown at the jump floor's clamped scale. After: every moving frame on the dive
floor, A6 0, A5 10 frames held at the jump floor in each run; a sabotage build with jump detection
disabled went RED (10 frames at the dive floor past 8×, exit 2), so A5 can fail.

**2026-10-13 — One dispatch stamp** (`252eba1`, §5.3). `fe_dispatch_frame` was stamped at four
planning sites and, when the later freeze verdict turned the frame into a reprojection, rewound eight
frames. A pass is now planned upstream (`ChunkPlan::pass`, `tile_work`, the un-chunked key change)
and stamped once in `bp_finish_params`, after the verdict; a planned-then-frozen frame zeroes its step
count as before. The view's registration and motion-jam counts had keyed on the EARLY
`will_reproject`, so they also counted the dispatch the freeze canceled; they now require the
stamp. Frames reading 8+ frames since a dispatch while one had run within 7: 41–50 per baseline run,
0 after. `rg 'fe_dispatch_frame\[[a-z]+\] = '` finds one site.

**2026-10-13 — U56 and U51's reset list** (`f133f5d`). `Perf::motion_res` (the AIMD scale) was one
value stepped only on view 0's frames, so the dual view's second panel moved at the first panel's
scale, and while only the second panel moved nothing stepped it. It is per view now (with
`motion_res_measured`). `--dualsettle` (the Julia panel moving, view 0 still): view 1's 145 moving
frames used view 0's scale (the same 18 values, 0.30–0.62) before; after, its own — 38 values up to
1.0, its shallow direct frames being quick. `visible_res` and `motion_pass_steps_last` join the
mode-switch reset list. NOT changed: U51's boost-seed half (a seed above the user's own count leaves
an inert multiplier that outlives its view) — the boost's carry between views has regressed
`--livetest` twice, and needs that gate.

**2026-10-13 — U24 measured; the escape histogram was never stored.** `need` — how far a moving
frame's one pass must reach — is the palette window's top, and a moving view's one-pass preview is a
"complete" reading (it is what is on screen), so a preview that stops short lowers the top the next
frame is sized against: P3's shape. `MOTION_NEED_SOURCE` (default 0, shipped) = 1 takes the top of
the view's last COMPLETE walk (`Perf::esc_top`). Its first A/B was vacuous in an instructive way: arm
B never sized a frame, because `Perf::esc_hist` — the complete-walk histogram `MOTION_NEED_QUANTILE`
was built on — was never stored. Its gate read the frame record's `gpu_iter`, which is written later
in the frame and reset at its end, so it read 0 at the drain: no `esc-hist` line in six 2^800 dives
with 60–107 completed pins each. The record's per-frame reset came in W1 (`94d59c5`, beta.113), the
histogram four days later (`7208ec4`, beta.123); ⚠so every `MOTION_NEED_QUANTILE` < 1 measurement
since — the RX 6800 XT A/B of 2026-09-26 included — ran with no histogram, i.e. with `need` = the
window's top in every arm. Fixed (`Perf::planned_ask`, persisting). With it, three interleaved pairs
at 2^800 (RTX 3080, session-seed, 10,000 iterations): both arms screen-gate PASS (0% blank, flat,
flash, stale in all six), `need` median ~4,900 in both (4,909–4,954 against 4,717–5,077) — the two
tops agree here, because the moving frames are pin passes whose partial readings can only RAISE the
window's top; the self-reference runs only through unpinned one-pass previews, rare in this regime.
The moving scale moved more between rounds than between arms. Default left at 0: the complete-walk
top is refreshed only when a walk completes (2–3 times a run), so in a long deepening dive it can go
stale while the escape range climbs. The arm stays for the RX 6800 XT, where a slow card sat on the
ladder's floor.

**2026-10-13 — B7: one owner of a frame's resolution and scale** (`frame_plan`). `Resolution` — the
iteration texture a live frame renders at — has a private field: it is made ONCE (`Resolution::panel`,
at the top of `build_params`), changed only by `Resolution::scaled` (the motion scale, the live
refresh's pricing size and the budget fit, the one arithmetic all three spelled out by hand), and a
pin and a settle grid carry the one they were formed at; `WalkSig::of` takes a `Resolution`, so a
walk's identity can only carry one that came through the module. The moving frame's scale — the work
budget's bound, the rate-aware refresh cap, the measured AIMD and the visible-frame ladder — moved
verbatim into `frame_plan` as the `bp_moving_scale` stage (305 lines), with the mode switch's reset
(`reset_moving_scale`) and the live refresh's choice (`refresh_scale`). §7.4's exit criterion is a
test, not a grep someone must remember: it scans every source file of the crate and fails on a
`let res_scale` / `let budget_res_scale` computed in place, or an assignment to `perf.visible_res[..]`
/ `perf.motion_res[..]`, outside `frame_plan.rs` (a binding of a `frame_plan` result is not a writer),
and on a `Resolution::panel` outside tests anywhere but the one. A sabotage line in `build_params`
(`let res_scale = res_scale.min(0.999)`) turned it red with the file and line. (The design's literal
grep could not be the test: it also matches the config's `min_motion_res =` and the frame record's
copy.) Byte-neutral: goldens 31/31, `--motiontest` unchanged.

**2026-10-13 — W4's screen gate, RTX 3080; and a metric that lied.** The 2^800 fixture (`dive-2p800.kfr`,
session-seed, 10,000 iterations), interleaved against the W4 step-1 binary (`adba77b`: W3's behavior
plus the record): `screengate.py` PASS on both arms, and on W4 again in a second session — 0% blank,
flat, flash and stale in every valid run. ⚠The first launch of each binary in a session dives ~28
octaves instead of ~61 and captures under 60 frames, which the gate rightly calls VACUOUS: score from
the second run on. The record then showed W4 starting HALF as many pins per octave (0.5–0.9 against
1.4–1.7), and a round-robin bisect over six binaries put the step at U39 + the one stamp — but it was
the metric, not the build. Every pin was adopted in every run, and the refreshes that were not pins
were single-pass moving refreshes, latched directly and shown live; counting both, every W4 run landed
as many refreshes per octave as the control or more (1.89–2.41 against 1.91–1.96), the pinned ones with
less lag at adoption (0.14–0.25 octaves against 0.38–0.43). And the split between the two is bimodal
by ROUTE, not by build: in a later session HEAD came out pin-heavy like the control (1.76–1.97 pins and
1–11 single passes per run), and an experiment build with U39's inference restored came out mixed.
⇒ On an autopilot dive, a refresh rate is pins adopted PLUS single-pass refreshes, per octave; a pin
count alone moves with where the autopilot goes. (Also measured on the way: W4 is unconfident on 2–3%
of moving frames against the control's 5–6%, and neither arm ever bound on the wall cap or jammed.)

**2026-10-13 — W4 on the RX 6800 XT** (dev.7 = `d5c2240`, against dev.6 = W3 at `11a0a84`; PLUTO, the
user's standing go-ahead). Quick batteries interleaved dev.6, dev.7, dev.6, dev.7: the screen step
PASS in all four (twelve runs, 0% blank, flat, flash and stale); `selftest` 517/518 and `gputest` 1 in
ALL FOUR, both builds — the two known RX 6800 XT results (the Windows-only "wider canvas" direct-f64
check, and the df32 EFTs the compiler folds), not W4's. `--motiontest` A,B,A,B,A,B: 6/6 PASS; dev.7 A4
dive 1–3, A5 9–10 frames held at the jump floor, A6 0; complete adoptions 48–58 against dev.6's
49–55.

W4's gates, where they stand: the screen, median of three, both cards, control scored — PASS on both;
`--motiontest` A4 green on both cards; `WalkSig` resolution property and the one-owner rule are unit
tests (the second scans the crate and was seen to fail). Not done: the full M6 (`build_params`
returning a `Plan` through a shim) — B7's invariant is held instead by `Resolution`, `WalkSig::of` and
the `bp_moving_scale` stage in `frame_plan`, which is the part §5.3 says must not be half-applied;
`--zoomtest` driving a WHEEL gesture (A5/A6 cover the jump and the programmatic glides instead);
U51's boost-seed half (needs `--livetest`).

**2026-10-13 — W5 begins: a decision replays from its recording** (`feat/w5-decide`, off local main after
W3 and W4 merged). The first stage lifted is the moving frame's scale (W4's `bp_moving_scale`: the work
budget's bound, the rate-aware refresh cap, the AIMD and the visible-frame ladder): `render/decide.rs`
holds `MovingInputs` — every value it reads, the per-view state it carries between frames, and the three
overridable tunables it consults — and the pure `decide_moving`, whose body is the stage's own, notes and
all, moved by a script that asserted every substitution; `bp_moving_scale` now gathers the inputs,
applies the state the decision writes, emits the traces and records it. `FRACTADYNE_RECORD_DECIDE=<file>`
(off by default) records every decision as a JSON line after a header naming the build and the tunables;
`--replay <file>` recomputes each and diffs it field by field (exit 0 only when every one is exact and
there are at least 200, some of a moving frame). ⚠The first replay of a real recording differed in the
last digit of a few values: serde_json's default float parser can land one ulp off, so the inputs read
back were not the inputs recorded; its `float_roundtrip` feature fixed it, and since then two
recordings — `--motiontest` (1,262 decisions) and the 2^800 autodive (2,978) — replay exactly. Trimmed
to 570 and 608 decisions (every decision of a rare branch kept), they are the fixtures in
`validation/replays/`, and `cargo test` replays them on the CPU (CI runs it): RED on any field of any
decision, and VACUOUS with no recording, a recording under 200 decisions or none of a moving frame, or a
branch no fixture replays (settled, a pin frame, prefer detail, the rate cap measured and modeled, the
AIMD stepping, the ladder's rung moving and binding, direct-mode motion — the autodive alone never
reaches direct mode, the motiontest never prefer detail). A one-character change to the controller (the
pin growth cap 1.25 → 1.26) turned it red, naming the frame and the field.

U52's two mirrors are gone. `--livetest` kept its own copy of the budget loop — by W5 it still lacked
the reading pool, the short-reading and dead-man clamps and the lethal-band retreat — and now calls
`apply_iterate_measurement`, the function the GUI's event loop calls. `--resizetest` declared its own
`SETTLE_DELAY = 0.35` against the app's 0.18 and now uses the app's.
Gates: workspace 1,474 / 0 / 11; self-test 518/518, goldens 31/31; `--motiontest` PASS ×3; the
grand-tour `--livetest` 24/24 with 0 drifted against the blessed baseline, as before the mirror was
replaced. Still to lift, one stage at a time (§5.4's M8): the frame budget, the chunk walk and the
present gate; the regime predicate (§6.7) and a field capture are not yet terms of the fixture set.

**2026-10-13 — W5: the present gate lifted** (`decide_present`): whether the display serves the held
snapshot while compose work runs underneath, whether this frame takes the snapshot, the settled-cost
probe and the color-pass filter — `PresentInputs` (the frame's flags, the grid's composing state, the
view's hold, pin, dirty and verified state) to `PresentDecision` (the four outputs, plus the hold flag,
the snapshot's verified flag and the armed probe it writes), moved by the same asserting script. The
fixtures were re-recorded with both stages (`--motiontest` 2,666 decisions, the 2^800 autodive 5,900,
both replaying exactly) and trimmed to 913 and 926; the coverage term now also requires a settled
compose hold, a pin hold, a snapshot, an armed probe and a widened filter. Gates: workspace 1,474 / 0 /
11, self-test 518/518 with goldens 31/31, `--motiontest` PASS ×3, `--livetest` 24/24 with 0 drifted.
Remaining: `bp_frame_budget` (~650 lines, with the reading drains §5.4 keeps imperative) and
`bp_chunk_tiling` (~850: the walk, pins, the band ledger, serialization) — each to be split into
sub-stages before it can lift.

**2026-10-13 — W5: the iteration climb lifted, and replay finds its first hidden input** (`decide_iter`).
The adaptive live-iteration climb — the boost's seed from the reference, the probe's raises, the
plateau, the appetite re-pick and the exhausted revert, the verdict, and the frame's iteration ask — is
`IterInputs` (the MAXITER reading drained this frame, the reference's length and whether it escaped,
whether a reference build is in flight, the view's climb state) to `IterDecision` (the state it writes,
the budget the reading is judged at, the re-pick request, the ask, and the climb's steps as events the
caller traces exactly as before), moved by the same asserting script. The normalization drains that sat
between the climb's two halves stay imperative in `bp_frame_budget` (§5.4's boundary: GPU sinks): neither
side reads what the other writes, so the climb decides whole before them and its conclusions are traced
after them, in the old order.

None of the fixtures could grade it. The motiontest (a 1M ask), the 2^800 autodive (10,000) and the grand
tour (per-keyframe budgets) run at EXPLICIT counts, and the `--uitest`'s auto-iteration bands resolve at
the depth cap: 17,773 recorded climb decisions across the four, not one raise. `zoomtest-climb.jsonl` is three
`--zoomtest` runs under auto-iterations from `validation/replays/locations/`: the 9.3e78 black-minibrot
repro (seeded 1.0→2.1 from a 140,503-sample escaped reference, raises, a flat run that motion ends), an
all-interior cardioid view (three fully capped raises, the appetite re-pick, exhausted), and the home view
(three raises at 2.9% capped, the last two flat, then the plateau). The coverage term requires all eleven of the
climb's branches, and the uitest and the grand tour joined the fixture set (§7.5 names a `--zoomtest`
run as a seed; it is in now).

⭐**The `--uitest` recording found what replay is for.** One `moving` decision of 8,943 recomputed
differently: a rate cap of 0.65395 recorded, 0.65429 recomputed. `decide_moving` reached
`calibration::pass_fixed_ms()` through `motion_pass_steps` — the RTX 3080's calibrated 0.21 ms in the
session that recorded it, the 0.2 default in the replay process, which has no adapter. The first two
fixtures missed it because their model-branch frames had no measured rate yet. It is an input now
(`MovingInputs::pass_fixed_ms`, recording schema 2), and `a_lifted_decision_reads_no_global` scans every
`decide_*` and every free function it reaches, transitively, for a global read (a tunable read in place,
the calibration, a clock, an atomic, the environment); putting the old call back turns it red, naming
`motion_pass_steps` and the read. (`budget_base` reads two tunables in place, so the probe, which calls it,
will carry them as inputs.)

A pre-existing oddity, read off the decisions and left alone (a move changes no behavior): the plateau
leaves `iter_stall` at its count, so the next motion traces "motion ends a flat run (2/3) — boost
1.0→1.0", a revert to where the boost already is.

Fixtures (decisions kept of those recorded, every one replaying exactly): motiontest 1,075 of 4,032,
autodive 1,032 of 8,808, uitest 1,008 of 9,114, grand tour 1,014 of 31,365, zoomtest-climb 1,393 of
17,574. Gates: workspace 1,483 / 0 / 11 (the climb's eight tests and the global-read guard are new);
self-test 518/518, goldens 31/31; `--motiontest` PASS ×3; `--livetest` 24/24 with 0 drifted; `--uitest`
74 pass / 1 warn (the known deep-floatexp step) / 0 fail. Remaining: the climb probe and the chunk walk
(`bp_chunk_tiling`, as three sub-stages: the in-flight pass's pricing, the walk's identity and sizing,
the dispatch); the regime predicate (§6.7) and a field capture as terms of the fixture set.

**2026-10-14 — W5: the climb probe lifted, and §7.5's companion red-check goes red** (`decide_probe`):
whether a settled view whose work budget has not converged, with nothing else dispatching, forces a
re-measure — paced three frames apart, only for a reading the pricing rule would keep
(`probe_would_price`), and only below the explicit-dispatch ceiling. `ProbeInputs` carries the two
tunables `budget_base` reads in place (`TDR_MIN_STEPS`, `TDR_STEPS_CEIL`), through a new `budget_base_in`
that `budget_base` delegates to. Only the uitest's fixture sees it fire (4 times, at the home view):
everywhere else a chunk walk dispatches every settled frame, so the probe has nothing to unstick.

The companion red-check: with `PRICE_REPRESENTATIVE_FRAC` at 0.5 in a scratch build (never blessed,
thrown away) the fixture gate goes red on 35 decisions of the uitest fixture — `fired: recorded false,
recomputed true` at ~4.2e8 nominal steps, the default home view of the 2026-09-04 never-terminating-probe
finding. The fixture set pins the threshold, but on a maintainer's trace: a field capture is still not in
the set.

Trimming now samples each stage evenly. A frame records its decisions in a fixed order, so the old
every-k-th-line sample kept one stage whenever its step was a multiple of the period (the climb fixture
had kept 472 climb decisions and 16 probe ones). All five fixtures re-recorded at this build: motiontest
1,072 of 5,356, autodive 1,026 of 11,952, uitest 1,008 of 12,096, grand tour 1,006 of 43,512,
zoomtest-climb 1,378 of 23,476, every one replaying exactly; the climb fixture's three runs reproduced
the first recording's climb step for step. Gates: workspace 1,487 / 0 / 11 (four probe tests new);
self-test 518/518, goldens 31/31; `--motiontest` PASS ×3; `--livetest` 24/24 with 0 drifted; `--uitest`
74 pass / 1 warn / 0 fail. Remaining: the chunk walk (`bp_chunk_tiling`: the in-flight pass's pricing,
the walk's identity and sizing, the dispatch — every helper it calls reads only constants; its globals
are read in the stage itself and enter as inputs), the regime predicate (§6.7) and a field capture.

**2026-10-14 — W5: the chunk walk's pricing and sizing lifted** (`decide_walk_price`), the first of
`bp_chunk_tiling`'s three sub-stages: the wall-aware floor, the pass's wall-clock target, the in-flight
pass's price (the wall-clock retreat into the lethal band, the quick-present drain, the pin pass's
timestamp price, the band ledger), the pass's step budget and the growth-limited iteration step.
`WalkPriceInputs` carries the view's `WalkLedger` (the pass in flight, the band licenses, the last price,
the last moving step), the frame's timing, the pin pass's stamps, the measured rates, five overridable
tunables and the adapter's per-pass fixed cost — every global the stage read in place (`cost()`, the
calibration through `motion_pass_steps`, the completion stamp's atomic) is read by the caller now. The
lethal-band shed returns as an event the caller logs, always on, exactly as before, and its outcome as
the `retreat` the frame record takes. `RetreatOutcome` serializes.

No stock run on this card reaches the lethal band, so the zoomtest fixture gained a fourth run, the
minibrot under W8's recipe (`--set TDR_LETHAL_MS=30`; the inputs carry the tunable, so the replay is
exact), and became `zoomtest.jsonl`. The coverage term requires seven of its branches (a settled pass
priced, a pass held unpriced, a pin pass priced, the lethal shed, motion abandoning a pass, the growth
limiter binding, an unmeasured walk). The stock source of shed decisions is the grand tour, whose five or
six lethal-band lines a run are logcheck's KNOWN livetest allowance (a tour segment plays inside one
`update()`, so a pass's time accumulates with no drain); the forced zoomtest run is the real loop's.
Fixtures: motiontest 704 of 6,790, autodive 704 of 15,020, uitest 702 of 13,324, grand tour 786 of
54,070, zoomtest 1,962 of 32,496, every one replaying exactly; trimming now keeps at most 40 decisions
per branch (every branch a recording reaches survives), so the set is 4.3 MB where the climb's re-record
had made it 6.6. Gates: workspace 1,492 / 0 / 11 (five pricing tests new); self-test 518/518, goldens
31/31 on a re-run; `--motiontest` PASS ×3; `--livetest` 24/24 with 0 drifted; `--uitest` 74 pass / 1 warn
/ 0 fail. ⚠The first self-test run failed one check, the twin-device still ("both rendering": tiles per
device `[12, 0]`, the twin rendered none, pixels identical). Every full run before it read `[11, 1]`, and
the same binary read `[11, 1]` five times in a row on the `worker` group and again on the full re-run:
the check's both-devices term has always had a ONE-TILE margin, and the race tipped once. Not this change
(the still never reaches the chunk walk), but a check one tile from flaking, worth widening. Remaining in
`bp_chunk_tiling`: the walk's identity (the signature, the restart and its ledger rule, the SA-skip
floor) and the dispatch (the serialized hold, the pin gate, the license, the charge, the cursor).

**2026-10-14 — W5: the chunk walk's identity lifted** (`decide_walk_id`), the second of
`bp_chunk_tiling`'s sub-stages: the signature that keys the walk and the jitter-free one that keys its
band ledger, composed inside the decision from everything they fold (the f64 center and magnification,
the reference length, the exact position, the settings hash, the series seed, the jitter's bits, the ask,
the texture, the ss) — §7.5's "replay pins the sig composition per frame" — the restart and whether it
clears the ledger, the counted restart that lost progress (A4), and the live range the walk covers (the
SA-skip floor, a partial reference's capped end). `WalkSig` and `Resolution` serialize for the
recordings; a replayed one is one this module made in the session that recorded it, so B7's single
constructor still holds where it matters, and B7's scan test passes unchanged. A unit test pins the
composition: each of the eleven inputs, alone, moves the signature and restarts a part-way walk, counted.
The coverage term requires six of its branches (a settled walk resumed, a restart that threw a part-way
walk away, a supersampling sample keeping the band ledger, another view clearing it, a pin frame keeping
its walk, the SA-skip floor); a partial reference capping a settled walk is unit-tested only, since no
recorded source settles on one. The sample's restart needed a fifth zoomtest run: a `--zoomtest-hold`
never supersamples (`accumulation_allowed` admits a harness only with the settle tail), so the minibrot
runs again under `FRACTADYNE_ZOOMTEST_SETTLE` and converges at 24 samples — 23 jittered restarts, each
keeping the ledger. Fixtures: motiontest 604 of 8,112, autodive 605 of 17,898, uitest 604 of 14,644,
grand tour 624 of 64,600, zoomtest 2,110 of 41,172, every one replaying exactly (at most 25 decisions per
branch now: 4.4 MB). Gates: workspace 1,497 / 0 / 11 (five identity tests new); self-test 518/518,
goldens 31/31 (the twin still at `[11, 1]`); `--motiontest` PASS ×3; `--livetest` 24/24 with 0 drifted;
`--uitest` 74 pass / 1 warn / 0 fail. Remaining in `bp_chunk_tiling`: the dispatch.

**2026-10-14 — W5: the chunk walk's dispatch lifted, and with it every decision of `bp_chunk_tiling`**
(`decide_walk_dispatch`): the serialized hold (the settled walk's one unpriced pass; the pin gate and its
wall-clock escape), the regional license, the running-pixel charge, the step and the window's end, the
cursor's advance and the pin pass's bookkeeping, the finished walk's tail and its read retry, and whether
the pass's reading will describe the picture on screen. The stage read the clock twice — the pin gate's
age, then the dispatch stamp — and the decision takes one reading (`now_us`) for the age while the caller
stamps the dispatch on the clock, as before, when the decision says a pin pass went out; the
calibration's occupancy knee and three tunables enter as inputs. What `bp_chunk_tiling` keeps is
imperative by §5.4's boundary: its state resets, the frame's cost trace, the clock reads and the record.
The coverage term requires eight of its branches (a settled pass out, the one-unpriced-pass hold, a pin
pass out, the pin gate holding, a moving preview, a pass charged for its running pixels, the tail, the
tail's read retry); the pin gate's wall-clock escape is unit-tested only — W3 measured none on either
card. Fixtures: motiontest 602 of 9,289, autodive 603 of 20,580, uitest 603 of 15,724, grand tour 602 of
66,893, zoomtest 1,794 of 46,800 — 159,286 recorded decisions, every one replaying exactly; at most 15
kept per branch (4.4 MB). Across the set, 52 of the 54 branches the scripts track are replayed; the two
that are not (the partial reference's capped walk, the pin escape) are unit-tested. The companion
red-check still goes red on this set (35 probe decisions). Gates: workspace 1,502 / 0 / 11 (five dispatch
tests new); self-test 518/518, goldens 31/31 (the twin still at `[11, 1]`); `--motiontest` PASS ×3;
`--livetest` 24/24 with 0 drifted; `--uitest` 74 pass / 1 warn / 0 fail.

W5's M8 now covers the moving frame's scale, the present gate, the iteration climb, the climb probe and
the chunk walk's pricing, identity and dispatch — seven lifted decisions, 36 tests in `render/decide.rs`, five fixtures
replayed by `cargo test`. Remaining for W5: the regime predicate (§6.7) and a field capture as terms of
the fixture set, and §7.5's `--selftest replay` (the gate runs as a `cargo test` today, which CI runs).

**2026-10-14 — W5: the regime term, and `--selftest replay`.** The recorder writes, beside the decisions,
each frame record's §6.7 regime facts (`"kind":"regime"`: the fields the soak's escaped-reference
predicate reads), and `--replay` folds them through `soak::RegimeAcc` itself — one definition of
"entered", the soak's, read from the frame record and never from a timing instrument. That makes §7.5's
third anti-vacuity term live: some recording in the set must ENTER the regime. `escaped-ref.jsonl` does —
W9's motion rung on the 2026-09-21 RX 6800 XT crash view (`locations/crash-4627.fdn`), the safe variant
(no seeded budget), under `REF_ESCAPE_AT=655`, on the RTX 3080: 2,133 frames on the 655-sample escaped
reference, 319 storm readings (up to 11.5M rebases), 0 of 327 dispatches un-chunked, no slow frame,
logcheck PASS. Its 17,336 decisions replay exactly; trimmed to 600 decisions and 80 regime lines, its
replay still reads ENTERED, and with the file moved aside the gate goes VACUOUS. A unit test pins the
predicate's use (a storm frame enters; the shape without a storm reading, a reference long enough for its
ask, and BLA on do not; the facts round-trip through the record).

The coverage terms moved out of the test into `decide::fixture_coverage` (49 terms), which `cargo test`
and a new self-test group both call: `replay` (`--selftest-filter replay`, and every full run) replays
each fixture, requires every term and the regime, and fails — never skips — when the directory is
missing. Gates: workspace 1,503 / 0 / 11; self-test 526/526, goldens 31/31 (the eight `replay` checks are
new: six fixtures, the coverage, the regime); `--motiontest` PASS ×3; `--livetest` 24/24 with 0 drifted.
Remaining for W5: a field capture as a fixture-set term (the field agent takes harness arguments only, so
it cannot set `FRACTADYNE_RECORD_DECIDE`: an agent change, or a recording made in a user's own session).

**2026-10-14 — W5: a field capture, recorded on the RX 6800 XT and replayed exactly on the RTX 3080.**
The field agent (v24, which PLUTO's agent took from the share by its self-update) accepts `record_decide`
on a harness request: it points `FRACTADYNE_RECORD_DECIDE` at a file in the run's own folder — the
agent's path, never the request's — clears it before and after every run, and returns `decide.jsonl` with
the results (`field-request.ps1 -RecordDecide`). It was run end to end first on the dev box against a
private share (the published dev.8 zip, a `--motiontest`), then on PLUTO with the dev.8 field build:
`--motiontest`, and the auto-iteration climb at the 9.3e78 minibrot (12 octaves into it, a 30 s hold).
The Radeon's 26,187 recorded decisions replay exactly on the 3080 — the cross-card check the hidden-input
finding called for: a lifted decision that read a card's state would differ here. Its climb seeded and
raised; its motiontest passed its verdict. A recording's header now names the adapter
(`calibration::adapter`), and the fixture set's last anti-vacuity term is live: its recordings must name
at least two cards (`field-rx6800xt.jsonl` beside the 3080's `motiontest.jsonl`, re-recorded through the
agent at dev.8); with the Radeon file moved aside, the gate reads VACUOUS. Also seen: the stock
`--motiontest` enters the §6.7 regime on both cards, uninstrumented — a 317-sample escaped reference
against its 1M ask during motion (3080: 335 frames, 71 storm readings; RX 6800 XT: 293 and 51) — so the
regime term does not rest on the instrument run alone.

W5 is complete against §7.5: M8 (seven lifted decisions), B9 (U52's mirrors), `--replay`, and seven
fixtures (the motiontest, the 2^800 autodive, the uitest, the grand tour, the zoomtest runs, the
escaped-reference rung, the RX 6800 XT capture) replayed by `cargo test` and by `--selftest replay`,
under all of §7.5's anti-vacuity terms (at least 200 decisions with motion per file, every branch, the
regime, more than one card), with the companion red-check red and the global-read guard. Gates: workspace
1,503 / 0 / 11; self-test 528/528, goldens 31/31 (the regime entered by three recordings, two cards
named); `--motiontest` PASS ×3 (the live path is unchanged since the last `--livetest`, 24/24 with 0
drifted). `feat/w5-decide` is not merged.

**2026-10-14 — W6 begins: provenance on every reading, and what the GPU actually ran**
(`feat/w6-provenance`, off local main after W5 merged). §5.5's `ReadingProvenance` was meant to land with
W2's B4 and never did, so W6 builds the whole of it. `fractadyne_gpu::Provenance` — frame, view, pass
steps, resolution, ss, frame kind, walk signature, view stamp, the iteration ask, and the count the
shader actually ran to — is set by the app on every frame's params once the frame is classified, captured
by each reading when it is ARMED (the iterate timer at its five arming sites, the live-refresh timer, the
counter readback), completed there with the pass's own frame, steps and shader count, and published with
the reading before its ready signal (U14: nothing recorded which dispatch a reading timed). The GPU also
says, per view, whether it RAN an iterate pass and why (`ran_out`: forced by a new orbit, BLA tree or
resize; the key; a tile; the chunk range; the probe nonce; the split) — the truth the app's dispatch
stamp, which is a plan, is held against. Frame record schema 11 carries all of it
(`read_prov_frame/kind`, `ctr_prov_frame/ask/shader`, `prev_gpu_ran/why`) and the two silent discards
(`climb_read`, `norm_discard`); `framelog.py summarize` reconciles them. Behavior unchanged.

What the record says on the first runs (RTX 3080):
- **U54, the climb's silent discard, quantified.** The MAXITER reading carries the shader's count, not
  the ask, and three rules make them differ — a missing reference caps it, a partial reference caps it
  at its length, the SA-skip rescue raises it. Every reading under those is discarded, which is right
  (it judges the cap, not the ask) and was silent. Over the minibrot zoomtest the climb judged 6 readings
  and discarded 40 as measured at another ask; `climb_read` now says which, and why.
- **The plan and the GPU disagree, both ways.** The GPU ran passes the app did not plan (zoomtest 41,
  motiontest 27): mostly re-iterates FORCED by a reference landing (25 and 19), the rest probe-nonce tail
  re-sends. At every pin start whose reference was still building, the orbit landed on the next frame
  and the GPU re-ran the pin's first pass against it — 6.0e10 steps, 12 ms — while the app, holding for
  the pass in flight, stamped no dispatch. And the app planned passes the GPU never ran (motiontest 10):
  moving frames whose pass was identical to the last, which the GPU served from the texture.
- **Readings name frames that did not dispatch** (motiontest 14 of 434): exactly those unplanned passes,
  timed. The budget is not mis-priced by them — every reading carries its own steps — but the app's
  idea of when it dispatched is off in both directions, and its starvation check reads it.

Gates: workspace 1,504 / 0 / 11; self-test 528/528, goldens 31/31; `--motiontest` PASS ×3; `--livetest`
24/24 with 0 drifted. Next: the starvation check reads the plan, and the wall-clock fallback trips on
this card, with working timestamps, in about ten of today's runs — logcheck's KNOWN `timing-starved`
allowance, uninvestigated since beta.111. The record can now say what the GPU ran before each trip.

**2026-10-14 — W6 rung 1b: the starvation checks wait on the first unread pass, and logcheck's
uitest allowance goes.** The schema-11 record put the fallback's trips side by side with what the GPU
ran, and every one of them was false. All 14 wall-clock fallback trips of a `--uitest` on the RTX 3080,
whose timestamps work, sat on the FIRST pass after an idle hold. The check measured from the last
reading ("a settling view dispatches every frame, so measure from the reading, not the newest
dispatch"), and after any hold longer than 30 frames that reading is already old when the next pass
goes out, so the pass tripped it on the spot, before its reading could land 2–3 frames later. That is
logcheck's KNOWN `timing-starved` allowance, 21 a minute in every uitest on both cards since beta.111,
never investigated. B4's `budget_confident` shared the predicate with a 16-frame window, so the same
shape made the second frame after every hold unconfident: 136 unconfident frames over three runs,
34 of them with the dispatch bounded by the opening guess, and not one that had actually waited.

Both now measure from the FIRST pass to go out after the last reading: not from the newest pass
(the settling-view case still trips), and not from the reading. One predicate,
`render::unread_too_long(since, now, limit)`, replaces `measurement_starved`. The fallback feeds it
from the GPU's own account (`Perf::unpriced_since`, from `ran_out`), since a deduped "dispatch" never
yields a reading. Confidence feeds it from the app's one dispatch stamp
(`Perf::first_unfed_dispatch`), since its question is whether the budget is fed by readings of the work
it sends, and the self-test's stale-budget check drives it that way. That left 3 trips in the uitest
and the 1 every motiontest and zoomtest had: each came 30 frames after a walk's EMPTY tail, the
`[end, end)` pass re-sent for the climb's probe once a walk ends. The GPU deliberately arms no timer
on it (the 2026-09-27 witness fix: nothing to measure), yet it reported the pass as run. `ran_why`
gains `EMPTY` (64) for a pass that iterated nothing, and the check skips it.

Measured on the RTX 3080, rung 1 → this rung:
- **Wall-clock fallback trips:** `--uitest` 14 → 0, `--motiontest` 1 → 0, minibrot `--zoomtest` 1 → 0.
- **Unconfident frames:** 130 / 2 / 4 → 0 / 0 / 0 that planned anything.
  - Those 130 include 29 where the opening guess bound the dispatch.
  - The uitest's 91 remaining "unconfident" rows are frames where view 0 planned nothing: the record's
    default.
- **Control:** `FRACTADYNE_NO_TIMESTAMPS=1 --motiontest` still trips the fallback, at 1.471 s against
  rung 1's 1.456 s (one frame later, as designed), and passes.

logcheck's uitest allowance for `timing-starved` (30 a minute, KNOWN) is removed, so the stock bound
of 6 a minute applies. On rung 1's uitest log the gate now FAILS (14 in a minute); on this build it
passes, with no line at all. The Radeon's uitest is to be confirmed with W6's field build: the
allowance said both cards, and only this one has been measured.

**2026-10-14 — W6 rungs 2–3 and the provenance gate: one question for every presenter, the hold's
own colors, and a tally held to zero.** (R1b's gates, for the record: workspace 1,506 / 0 / 11,
self-test 528/528 with goldens 31/31, `--motiontest` PASS ×3, `--livetest` 24/24 with 0 drifted.)

*The question.* Every presenter now asks the same two things of the pixels it puts on screen. Is
the render they hold a picture? That is `ContentTrack::live_verified`: a reading of that very render
shows detail, or the render is complete by construction. Are they the view the app believes they
are? The GPU now keeps a stamp of the view its PIXELS wholly are (`ViewResources::pixels_stamp`;
`None` when cleared or mixed). That is a different thing from `content_stamp`, which judges the
displayed frame against the current viewport and calls every reprojection foreign. The app holds it
against `ContentTrack::live_stamp`: the `pos_sig` of the render it last put there, or the stamp it
named an adopted worker frame with (`adopt_stamp`).
- **U19.** "Complete by construction" now means complete at the ASK (`complete_by_construction`).
  A partial reference caps the shader at `orbit_len - 1`, and that capped all-interior frame used
  to pass as a verified picture. A render complete at its true ask that shows nothing escaped is an
  honest interior picture, and stays one. This departs from §5.5's "content_has_detail on the fast
  path": refusing those renders would refuse the reuse-hold at every interior view, the costliest
  frames there are, and widen `CONTENT_MIN_ESCAPED`'s reach (U57) for no picture gained.
- **U42.** The settled compose takes a snapshot only of a verified texture, as the pin always did,
  and records its verdict. With nothing verified, the compose shows live.
- **U59.** The GPU's display gate requires `hold_verified`, that field's first consumer that is not
  a `format!`. It also requires the snapshot's pixels to be the view the app named for them
  (`hold_stamp`, checked by the GPU at the copy). It reports what it did (`hold_out`: served, no
  snapshot, unverified, stamp).
- **U20.** The reuse-hold reprojects the live texture only when it is a verified picture of the
  believed view (`reuse_source_ok`); otherwise the frame renders.
- **U45.** The coarse preview fails CLOSED on an unreadable probe. It keeps its higher bar (2% of a
  56×56 probe against 0.1%) on purpose: it asks whether the probe beats the picture already shown,
  not whether a texture is a picture.

*The colors.* U43: a held snapshot keeps the palette-range map it was seen under (`Perf::hold_norm`).
While a hold is served, the escape-range readings are the composing walk's, so the snapshot was
recolored every frame under another picture's window; under the log map everything below the new
`norm_lo` went to one color. Any change to the user's own coloring un-freezes it
(`norm_user_sig`). U58: the SSAA average's color signature includes the window actually mapped
(`norm_shown`). The glide toward a new window now lands exactly once the residual is under 0.5% of
the window's width, so the signature settles and the average can begin.

*The gate (§7.6 gate 1).* The self-test has no frame loop through the GPU's paint path, so the gate
is a tally the app keeps in every session (`ProvTally`). Each term is also an always-on line that
logcheck holds to zero:
- a GPU budget reading that names a frame where the GPU ran no pass for that view;
- a hold the display served without the app's verdict;
- a climb reading JUDGED at a shader cap;
- a settled climb that discarded 8 readings in a row (P13).

`--motiontest` A7 holds the session's totals to zero, and is vacuous under 50 readings checked.
That is the deviation from `--selftest provenance`. The discard bound is on SETTLED readings: the
9.3e78 minibrot zoomtest discards 40 MAXITER readings in a row, every one during the glide, where
the ask grows each frame and motion resets the climb. A settled hold discards one after each raise
(the old ask's reading, already in flight).

*U57, calibrated in the middle.* Over 1,723 settled MAXITER readings at their ask on the RTX 3080,
the escaped fraction is BIMODAL: 512 are exactly 0 and the lowest picture is 1.05%. The sources:
the uitest, the motiontest, five zoomtests, the escaped-reference rung, and two ladders, the corpus
nuclei and the 9.3e78 minibrot at ×1–×1024. Nothing lies between, so `CONTENT_MIN_ESCAPED` stays at
0.1%, in an empty gap 10× below the lowest genuine picture. The six lowest views are pinned
(`the_content_bar_sits_in_the_measured_gap`):
- the 9.3e78 minibrot, 1.05%;
- the 2026-09-21 crash view, 2.9%;
- the 9.3e78 minibrot ×1024, 3.4%;
- the 9.3e78 minibrot ×16, 16.5%;
- the period-4 nucleus, 18.8%;
- the airplane nucleus, 27.2%.

A ladder 65,536× into the period-145 nucleus stayed 100% escaped: exterior dendrites, its minibrot
still far below a pixel. So the frames U57 fears (a minibrot filling the view) did not occur in any
measured run.

*What changed on screen (RTX 3080).*
- `--uitest`: 97 of 97 holds served.
- `--motiontest`: 638 of 744 served. The other 106 had no snapshot to serve: the session's first two
  pin walks, before anything was verified. That branch is unchanged; rung 1 had one such episode of
  81 frames.
- Minibrot zoomtest: 816 of 935 served. The new refusal is the U42 case itself: for 73 frames at
  the cold start, rung 1 served a snapshot of the placeholder fill (256 iterations against a 65,842
  ask, no reference), and now the walk shows live.
- The reuse-hold refused once per run, both times at a pin start over an unverified walk.

*Fixtures.* The change to `decide_present` is deliberate. On the old fixtures it moved exactly two
kinds of decision:
- 8 settled-compose snapshots of an unverified texture, now refused: autodive 1, field 3,
  motiontest 1, zoomtest 3;
- settled snapshots that now record their verdict (`hold_verified` null → true).

The six local fixtures are re-recorded with this build. The field capture, `field-rx6800xt.jsonl`,
cannot be re-recorded from here: its 8 changed decisions are re-blessed IN PLACE, inputs untouched,
and a fresh capture from W6's field build replaces it. The coverage set gains "a settled compose
refused an unverified snapshot" (50 terms).

Gates (RTX 3080):
- Workspace tests: 1,515 / 0 / 11.
- Self-test: 528/528, goldens 31/31.
- `--motiontest` ×3: PASS; A7 checked 411, 432 and 424 GPU readings, every count 0.
- `--livetest`: 24/24, 0 drifted.
- `--uitest`: 74 pass / 1 warn / 0 fail.
- Logcheck: PASS on the motiontests, the uitest and the minibrot zoomtest, with no `⚠PROVENANCE` or
  `⚠CLIMB STARVED` line anywhere.

Next, W6's field build:
- the screen gate's RX 6800 XT arm (the battery's three captured dives);
- the Radeon uitest without its `timing-starved` allowance;
- a fresh field capture to replace the re-blessed one.

**2026-10-14 — W6's field build (dev.9, `fbdc508`, published and reverted) on the RX 6800 XT, and
W6's exit criteria.**

*A fresh field capture* replaces the re-blessed one. On PLUTO, the same pair as dev.8 was recorded
through the agent with `-RecordDecide`: `--motiontest`, and the 12-octave glide into the 9.3e78
minibrot with a 30 s hold. The 897 decisions replay exactly on the RTX 3080, and every anti-vacuity
term holds with them, coverage of the 50 terms included. Both runs passed their own gates: the
motiontest's verdict, with A7 checking 396 GPU readings and every provenance count 0, and logcheck
on both. The provenance gate is green on the Radeon.

*The battery* (full, `w6-battery`):
- PASS: the livetest, the uitest (logcheck PASS with the `timing-starved` allowance gone, so R1b
  holds on the Radeon too), the screen captures, live-res and bench-matrix.
- Three steps exited 1, and none is W6's code:
  - **gputest:** the card's df32 error-free transforms are compiler-folded (known; the capability
    is detected).
  - **self-test:** the known Windows-Radeon "wider canvas" difference at 1e2, plus three new FAILs.
    W5's replay group reported VACUOUS, "no recording": no package ever shipped
    `validation/replays/`, so `--selftest` from any installed copy would show them. Fixed: all four
    package recipes (release.yml's windows and linux jobs, `publish-share.ps1`,
    `build-accelerated.ps1`) now ship the fixtures, and `every_package_ships_the_replay_fixtures`
    holds each recipe to it.
  - **recordtest:** a gate defect since beta.129. Its required-field check accepted three of the
    four reading verdicts. The fourth, IMPOSSIBLE (the timing witness's "longer than the window its
    pass ran inside"), failed a field that WAS set. The Radeon's witness fires on 2.3–6.7% of
    uitest readings in every battery since b129 (12 of 178 here, the top of that band with more
    readings), but never before on the recordtest's 13–18; this run's first was frame 7, 22.6 ms
    inside an 18.4 ms window. Fixed: IMPOSSIBLE is accepted.

*The screen gate's Radeon arm* (the battery's three captured dives at 2^800, scored by `screengate.py`):
114–116 captures each; median blank 0.0% in 0 episodes, flat 0%, flash 0, stale streak 0. PASS.

*Exit criteria.*
- **Zero provenance mismatches over a 20-minute dive.** Two consecutive 15-minute `--zoomtest` legs
  toward the e4000 Misiurewicz point on the RTX 3080, from 1× and from 2^600: 1,198 octaves over 30 minutes, 100,293 frames at 55.7 fps. Not one
  `⚠PROVENANCE` or `⚠CLIMB STARVED` line, and logcheck passed both.
- **Blank fraction under 7% over three pairs.** RTX 3080: 0.0% median over three runs (102–104
  captures each), flat 0%, flash 0, stale streak 0, PASS. RX 6800 XT: 0.0% median over three runs (114–116 captures), PASS.
- **`hold_verified` has a consumer that is not a `format!`.** It does: the GPU's display gate.

W6 is complete.

**2026-10-14 — W7: typed capabilities, and a relaunch that does not walk back into the load**
(`feat/w7-capabilities`, off local main after W6 merged).

*§5.6, the capabilities.* Two pieces were already built in W3: the retreat that names what it
reached (`RetreatOutcome`, the `RETREAT REACHED NOTHING` line, schema 8) and the pin timeout demoted
to a "the callback is not coming" escape (U3/U47). What remained was U1's latch. `chunk_ok` and
`chunk_fe_ok` were booleans defaulting to false, set by a probe that ran on frame 0 only. Had the GPU
not been ready on that frame, the session would have run without the resumable walk all session, and
nothing would have said so.
- `render::Actuators` replaces them: the walk as `Option<ChunkCap { mode2 }>`, plus GPU timing.
  `Perf::actuators` is `None` until probed, and `None` cannot walk (`actuators::can_chunk`).
- The probe runs on the first frame that HAS a device.
- An always-on `actuators:` line names everything a retreat can reach, and says so when the probe
  was late.
- The retreat's own enum keeps its shape: it is serialized in the walk-price replay fixtures, and its
  outcome was already the value §5.6 asked for.

*§5.7, the relaunch.* After a session that did not end cleanly, the iteration setting it ended with
came back verbatim. The device-loss relaunch already reopened at Home, but at Home an explicit
10,000,000 (or auto-iterations from a base that large, which adds the depth bonus on top) iterates
the whole cardioid to that count: the re-grind of MEM-38 and U18. Now:
- `session_outcome::quarantine` sets the setting aside when it asks more of a pixel, at the depth
  where the session ended, than the default would there. The session starts on the default (auto
  from 256).
- A notice says so and offers the old setting back in one click (P17): "Iteration setting set
  aside", below the crash-report prompt.
- One method, `apply_session_outcome`, changes the setting and raises the notice together.
- A clean ending, a harness, or a setting at or under the default is never touched. The
  2026-09-21 RX 6800 XT loss (an explicit 4,627 at 1.76e6×, under the default's 4,810 there; its
  cause was the escaped reference) keeps its setting.

The outcome is assembled at launch, not written by a crash path, which a kill never reaches. It
departs from §5.7's `SessionOutcome` in the session file:
- the `session.running` marker already knows clean from not for every ending, kills included;
- the relaunch's environment variable says "device lost";
- the saved session holds the setting and the depth, autosaved within a second of any change;
- the dead session's frame record says what its controller had admitted at its last frame.

A copy in `session.toml` would only be as current as the last autosave.

*The gates.*
- **`relaunch_policy.rs`:**
  - the 2026-09-10 field loop is set aside;
  - a clean ending, the default and the crash-4627 setting are not;
  - the notice names both settings;
  - §7.7's RED criterion: over four outcomes whose frame price exceeded the dispatch their
    controller admitted, the relaunch's price at that depth is below the one the session died at.
    This departs from "below the wall budget": the default's own frame at depth costs more than one
    dispatch too, which is what the walk splits.
- **`--selftest settings-quarantine`:** drives `apply_session_outcome` through four outcomes, RED if
  the setting moves without the notice or the notice comes up with it unmoved.
- **Both controls RED:** with the quarantine disabled, 4 of the policy tests fail; with the notice
  dropped, the self-test fails ("set aside" with no notice).
- **`--uitest`:** gains the `iteration-quarantine` screen, 76 steps.

*End to end* (RTX 3080, a scratch config): a saved session at auto from 10,000,000 at about 1e9×,
and a leftover marker whose pid is dead.
- The launch logged `[fd-unclean]`, then the set-aside line.
- It opened at auto from 256: 6,856 a pixel at the saved depth by the policy, and 6,751 on the
  status bar at the window's own height, against 10,006,600.
- The window, captured by PrintWindow with no input sent, showed the crash-report prompt with the
  notice below it.

Gates (RTX 3080):
- Workspace tests: 1,524 / 0 / 11, the +8 being the new tests.
- Self-test: 529/529, goldens 31/31.
- `--motiontest` ×3: PASS; A7 checked 403–435 readings, every count 0.
- `--livetest`: 24/24, 0 drifted.
- `--uitest`: 75 pass / 1 warn / 0 fail across 76 steps.
- Logcheck: PASS throughout.

The quarantine is the plan's only user-visible change, so the next beta's release notes must say it.

**2026-10-14 — W8 rung 1: one exit convention for the gating harnesses, and the first gated
`--zoomtest` matrix, which found a regression on unreleased main** (`feat/w8-gates`, off local main
after W7 merged).

*The convention* (`crate::verdict`): 0 PASS, 2 RED (the experiment ran and what it tests failed),
3 VACUOUS (it did not run: the regime was never reached, or too little was measured to judge),
4 WATCHDOG. A real failure beside a vacuous term is RED. Logcheck's own 1 stays outside it.
- **`--autodive`** is judged from the frame record over the whole run (`DiveTally`, fed from
  `frame_record::since` every frame), not from the last iterate time it sampled (U8):
  - VACUOUS with no lethal reading;
  - RED when a retreat reached nothing, a lethal reading had no retreat, or more than
    `SLOW_AFTER_RETREAT_MAX` (2) lethal-band intervals followed a retreat in a row;
  - PASS otherwise, and only if the record lost nothing to the ring (else VACUOUS).
  The 2 is the RX 6800 XT's beta.132 AFTER arms: one ~1,400 ms frame after each derate (its
  dispatch was already queued), then 92–105 ms. Six unit tests, from the field shapes.
- **`--motiontest`** keeps the VACUOUS it already computed (boot never completed → 3), and gains A8:
  a pinned walk that completes blank during the driven phases fails it.
- **`--zoomtest`**: `--zoomtest-gate [smooth|appetite]` holds a glide to a row of
  design/live-zoom-smoothing.md's P-G matrix. Smooth: max interval ≤ 50 ms, none over 100 ms, held
  max ≤ 0.5·√rate octaves (0.5 at 1×, 1 at 4×, the matrix's two points). Appetite: none over 33 ms.
  The held reading is now taken over the frames that displayed a held picture (`held_oct_max`:
  a reprojection or the snapshot served), beside the frozen bookkeeping's age. Its vacuous exits
  are 3.
- **`--soak`**: a soak too short to judge, or armed and never in the regime, is 3; failures are 2
  (were 1).
- **The torture ladder** maps 3 to `FailVacuous`, which counts as a failure. The autodive rung's
  motivation text said "exits 3" while the code exited 2; both now agree.
- **REPORT-ONLY**: `--reusetest`, `--divetest`, `--frametest`, `--juliadive` and `--dualsettle` have
  no criterion. They say so in their begin line and their help text (`logcheck::REPORT_ONLY`, with a
  test that each is a real task mode).

*The regression the gate found.* The first gated glide toward the e4000 Misiurewicz point at 4×
(ask 2,008,192 on a 1,999-sample escaped reference) adopted 1–3 pinned refreshes in 100 octaves,
against 46–51 for beta.19 through dev.3:
- The held picture fell 81 octaves behind, and the snapshot was served on 86% of frames.
- Bisected to `c012f32` (dev.4, `PIN_INFLIGHT_MAX` 2 → 1): with 2 the adoptions return (48).
- The tile trace: 40 of 44 pins were abandoned for drift at ~43 frames (2 octaves at 2.64 oct/s),
  62–88% done. Each successor opened with a smaller step, and the screen kept the first snapshot,
  since an abandoned pin's successor does not retake it.
- At cap 1 a pin completes about one pass every two frames: the next frame's update starts before
  the GPU has finished. So a pin's progress per octave halved, and the drift rule, which abandoned
  at 2 octaves whatever the progress, began firing on pins that were nearly done.

Reverting the cap would give back what it bought (A/B, interleaved: motiontest complete adoptions
43–50 at cap 1 against 13–15 at cap 2; the 20-octave 4× zoomtest lag 0.60–0.66 against
0.86–0.91 octaves). Instead, the drift rule now abandons only a pin short of half its work
(`render::drift_finishes_sooner`; a split pin by its sets). Abandoning buys freshness only if the
new pin lands first, and past halfway it never does: the rest of this pin is less work than all of
the next, and meanwhile the screen holds the older snapshot either way. The age backstop
(`PIN_MAX_FRAMES`) still ends a pin that stalls. A/B against cap 1, interleaved:

| | fix | cap 1 |
|---|---|---|
| e4000 4×: adopted / held max | 32, 29 / 6.68 oct | 3, 2 / 80.7 oct |
| motiontest complete adoptions | 46, 36 | 45, 41 |
| 20-octave zoom at 1×: lag (oct) | 0.148, 0.168 | 0.154, 0.136 |
| 20-octave zoom at 4×: lag (oct), 5 reps | 0.563–0.792, median 0.725 | 0.494–0.776, median 0.653 |

The 4× difference is inside the spread (rank sum 31 against 24, n = 5 + 5; nowhere near
significant). Cap 2's was 0.86–0.91. The e4000 held max is back to cap 2's 6.35–6.64 (beta.18:
5.47).

*The P-G matrix, gated, on the RTX 3080.* The continuous rows' `misi-49-3.fdn` was never in the
tree. It is rebuilt from `local/hero.fdn` (the same (49,3) center, base 500k, auto-iter on), and the
appetite row runs on it as the design says.

| row (one run per build) | fix | cap 1 (main) | beta.19 |
|---|---|---|---|
| continuous 1×, 332 oct | RED: max 84.7 ms (53 > 50), held 0.96 | RED: 85.8 ms (55 > 50), held 0.60 | max 53.5 ms (2 > 50), held 0.53 |
| continuous 4× | RED: max 52.5 ms (1), held 2.18 | RED: held 2.93 | held 2.51 |
| jump-start 1× | RED: held 0.79 | RED: held 0.53 | |
| jump-start 4× | RED: held 2.87 | RED: held 3.46 | |
| hand-over 4× | RED: held 1.10 | RED: held 1.11 | |
| appetite | PASS (max 28.7 ms) | PASS (29.2 ms) | |

(beta.19 ran ungated: it predates the flag; its numbers are read against the same bounds. It is the
accelerated package, whose pixels match the standard one.)

Three findings, filed here rather than re-normalized (§7.8's risk):
- **The held criterion fails on every Smooth row, on beta.19 too.** At 4× the held picture reaches
  2.2–3.5 octaves against a bound of 1; at 1× 0.53–0.96 against 0.5. The jump-start 1× row reads
  0.53–0.93 on four runs of each build, with no pin abandoned for drift on either (the tile trace).
  The shipped refresh sizing does not meet the matrix's own bound (`HELD_MAX_OCT`, 0.5 at 1×). The
  gate keeps the bound the design states; this is open work for the sizing, not for the gate.
- **The 1× continuous row's slow frames are a regression on unreleased main.** On a 95-octave leg
  from 1× of the same glide: beta.19 had 0, 0 and 2 frames over 50 ms in three runs; dev.1, dev.3,
  dev.4, dev.5 (one of two runs), dev.6, dev.7 and main had 36–143. The effect is bimodal from run to
  run: the same build's per-step cost differs by more than 10× between runs (mode rate 3e7 against
  7.4e8 steps/ms), and in the cheap state nothing is slow. So single-run bisects lie: one dev.5 run
  was clean, the next had 45; dev.2 and one main run were clean. On main the mechanism is
  `c012f32`'s completion clause. The trace (`TRACE=tile` plus `frames.bin`) shows every pin pass
  priced by a GPU reading at exactly its reading (11.6, 37.2, 21.3 ms), and every pass released at
  its completion before its reading landed priced 0.0 ms by the stand-in. Each 0.0 took the ×16 fast
  lane (545 → 8,720 iterations), and the next pin opened at 8,720: 69–115 ms. dev.1–3 have a
  different shape (256-iteration openings and a 4,096 → 8,192 pass at 1.6 Mpx), which main no longer
  shows. Waiting for the reading instead (the pre-dev.4 rule, measured as an experiment build, not
  kept) removes the slow frames (2 and 0) but costs a frame per pass, and the pins fall behind:
  - motiontest complete adoptions 6 and 9 against 42 and 45;
  - e4000 at 4×: 0 and 2 adoptions against 35 and 37;
  - the 20-octave 4× lag 1.20–1.30 octaves against 0.46–0.61.

  The fix that keeps both is the next commit.
- **The `--autodive` verdict on real runs.** `--autodive 6 --autodive-home 0` stops at 1e6× and exits
  3 (VACUOUS: no lethal reading). With `--set TDR_LETHAL_MS=30 --autodive 12 --autodive-home 0`, 17
  retreats applied and none reached nothing, with at most 1 lethal-band interval in a row after a
  retreat: VERDICT PASS. The process exits 1, because logcheck flags the override's own startup
  blind-budget line (a 56 ms frame before any reading exists, against a 30 ms band).

Gates (RTX 3080): workspace tests 1,537 / 0 / 11 (+13); self-test 529/529, goldens 31/31; `--motiontest` ×3 PASS
(A7: 411–434 readings, every count 0; A8: 0 blank walks); `--livetest` 24/24, 0 drifted; `--uitest`
75 pass / 1 warn / 0 fail across 76 steps.

**2026-10-14 — W8 rung 1b: a released pin pass is priced by its own reading (the deferred feed)**
(`feat/w8-gates`).

The mechanism is rung 1's third finding. A pin pass is released at its completion (one pass in
flight). On the RTX 3080 the completion is seen two frames after the dispatch, a frame before the
GPU reading lands. Priced there by the completion stand-in (the wall time less two frame periods of
pipeline latency, floored at 0), a 12.5 ms pass read 0.0 ms and took the ×16 fast lane. The next
pin opened at 8,720 iterations, and that pass cost 69–115 ms.

Now the pass is still released at its completion, but its price is parked (`WalkLedger::late`:
size, band, dispatch frame and stand-in). It is fed when the reading that names that dispatch
frame lands. The pairing uses W6's provenance, so a same-size successor cannot take the reading.
If no reading comes within `PIN_PRICE_WAIT_FRAMES`, the stand-in is fed as before, and a device
without timestamps feeds it at once (`WalkPriceInputs::no_timestamps`). A ledger reset drops a
parked price with the bands it would have fed. The trace adds a `pin-defer` line, and a late price
reads `acc=-1.0` on its `pin-price` line (`-2.0` when the stand-in stood).

A/B on the RTX 3080, interleaved against rung 1:

| | deferred feed | rung 1 |
|---|---|---|
| 95-octave 1× leg (49,3) from 1×: frames > 50 ms | 0, 0 | 50, 46 |
| …pins adopted / mean lag (oct) | 8 / 0.009 (cheap state), 273 / 0.296 | 325 / 0.224, 319 / 0.231 |
| motiontest complete adoptions | 45, 45 | 46, 46 |
| e4000 4×: adopted / held max (oct) | 33 / 7.96, 33 / 6.63 | 35 / 7.23, 36 / 6.37 |
| 20-octave 4× zoom: mean lag (oct) | 0.592, 0.688, 0.783 | 0.656, 0.541, 0.574 |

The cost is detail that lands a little later: about 0.07 octaves of mean lag at 1× and 0.1 at 4×
(three reps each, the same direction every time, not significant at that count). It comes from
passes that now grow by their real prices instead of 16× jumps. The 60–115 ms hitch that bought it
is the P-G matrix's first criterion, so the trade stands. If the lag is to be won back, the pin
pass target (`MOTION_PIN_TARGET_MS`, 20 ms) is the knob, not the stand-in.

Replays. Every fixture's walk-price decisions changed wherever a released pass had been priced by
its stand-in (the autodive fixture: 11 of 602 before re-recording, after `late` was made absent
when none). Re-recorded the local fixtures (motiontest, autodive-2p800, uitest, livetest-grand-tour, escaped-ref and zoomtest): each replays exactly. The field fixture is trimmed for now. The 35 of its 897 decisions that the change moves are dropped, all walk-price with a stand-in price now deferred. The other 862 still replay exactly, until a capture from a field build replaces it.
Coverage gains two terms (52): a pin price deferred, and a released pass priced by its own reading.

Gates (RTX 3080): workspace tests 1,540 / 0 / 11 (+3); self-test 529/529, goldens 31/31; `--motiontest` ×3 PASS (complete adoptions 49 and 45, and the recording run's); `--livetest` 24/24, 0 drifted; `--uitest` 75 pass / 1 warn / 0 fail over 76 steps.

**2026-10-14 — W8's field build (dev.10, `8d1da4a`, published and reverted in `114d5cd`) on the
RX 6800 XT.**

*A fresh field capture* replaces the trimmed one. On PLUTO, the same pair as dev.9 was recorded
through the agent with `-RecordDecide`: `--motiontest`, and the 12-octave glide into the 9.3e78
minibrot with a 30 s hold. Trimmed to 941 decisions, they replay exactly on the RTX 3080 (workspace
tests 1,540 / 0 / 11 with them). The motiontest passes on the Radeon:
- 58 complete adoptions;
- A7 checked 391 GPU readings, every provenance count 0;
- A8: 0 blank walks.

*The deferred feed on the Radeon.* Readings there are known to pair oddly with dispatches. The
feed pairs by the frame a reading names, and it pairs on this card as well:
- motiontest: 169 of 185 released passes priced by their own reading, 16 by the stand-in after
  the wait;
- minibrot glide: 215 of 218 by their own reading.

*The 1× leg on the Radeon* (95 octaves on the (49,3) spiral from 1×; the agent caps a center at
400 characters, so the view went with its center cut to 300 digits, ample for 2^95): an A/B against beta.18 (on the share; beta.19 changed only credits and bench-kit code, 0 px), interleaved, two runs each:

| RX 6800 XT, 1× leg | beta.18 | dev.10 |
|---|---|---|
| frames > 50 ms | 185, 111 | 480, 488 |
| frames > 100 ms | 1, 1 | 288, 289 |
| p95 interval | 46.0, 33.4 ms | 109.1, 109.4 ms |
| fps | 45.4, 48.1 | 37.5, 37.9 |
| mean lag (oct) | 0.281, 0.232 | 0.160, 0.158 |

**An open regression on the Radeon, in the live-refresh path.** It is not the deferred feed, whose
pins are not involved. The record (`frames.bin`) shows, every three frames, a whole refresh in one
dispatch: iterations 0–13,761 at 905×519 (motion scale 0.71 of 1280×735), 6.5e9 steps, read at
112–115 ms. Its reading lands four frames after its dispatch (provenance frame 2878, read at 2882).
By then the next one is out (2881). The working hypothesis, unconfirmed: the whole-refresh price is
paired with `full_pass` (`note_refresh_reading`), which the next dispatch has already overwritten,
so each 115 ms reading prices nothing and the stale price keeps admitting the frame. That is the
"a probe whose reading another rule discards never terminates" shape. On the RTX 3080 the reading
lands within three frames, and nothing like it shows. NEXT: confirm, and find which change since
beta.18 made it reachable.

**2026-10-14 — The Radeon live-refresh regression, root-caused; a first fix rejected.**

*Bisected on PLUTO* (the 95-octave 1× leg; old dev zips re-published to the share for the purpose,
then removed): dev.1 0 frames over 100 ms, dev.3 1, dev.4 200 (204 on a rerun), dev.7 162, dev.10
288–289. A build of `c012f32`'s parent (`1e79df5`, published as dev.91) ran 0 beside dev.4's 204 in
the same session. **`c012f32` (one pin pass in flight) is the cause on this card too**, through a
second channel the deferred feed does not touch.

*The mechanism* (dev.10's `frames.bin`, readings attributed by their provenance frame).
`Meter::motion_rate`, one smoothness rate per mode, sizes both pin passes and whole moving frames,
and it learns from every GPU reading and every "lift". On this glide:

| readings | count | median rate (nominal steps/ms) | max |
|---|---|---|---|
| pin passes | 529 | 9.9e8 | 1.7e11 |
| whole moving frames | 83 | 5.6e7 | 5.7e7 |

The pin passes run deep in a walk, where most pixels have escaped, so a nominal step costs them a
fraction of a whole frame's. The shared rate sat at a median 1.7e10, and the visible ladder, which
sizes a moving frame to reach its escape range in one pass at `MOTION_PASS_MS`, asked for 300× more
than a 10 ms pass. The admission capped it at 5.9–7.2e9 steps: on the RX 6800 XT, 112–115 ms, every
three frames. With one pin pass in flight every pass is read, so the pin readings now dominate. (This
rate's comment already records the downward version: one pin reading once cut the motion budget 9×.)

*A first fix, rejected* (stashed, not committed). A second rate, `Meter::frame_rate`, learned only
from Motion-kind readings and lifts, sizing non-pin moving frames. On the RTX 3080 the slow frames
stayed at 0, the 1× lag recovered (0.22 octaves against 0.30) and e4000 adoptions rose (55 against
33). But moving frames past 2^30 collapsed to a median of 15,950 pixels (about 145×110) against
800,812. Below the occupancy knee a small frame costs nearly what a full one does, so a small frame
reads as a low rate, which sizes the next frame smaller: the spiral the ladder's own notes warn of. A
rate in nominal steps cannot serve both a pin pass and a whole frame, and cannot serve a whole frame
across the knee without normalizing for it.

Open, with three candidate fixes:
1. Normalize the frame rate for the occupancy knee (steps × max(px, knee) / px).
2. Size the visible frame from its own last measured price rather than from a rate.
3. Revert `PIN_INFLIGHT_MAX` to 2 and give back `c012f32`'s lag gain, keeping the drift rule and
   the deferred feed.

**2026-10-14 — W8 rung 1c: the frame rate's bound (`a88f731`), and what it costs on the Radeon
(dev.11, `cca58f7`, published and reverted in `cbf9b9a`).**

The fix chosen: `Meter::frame_rate` is fed only by readings and lifts of whole moving frames (never a
pin pass) and counted at the occupancy knee. `decide_walk_price` uses it only to bound a non-pin
moving frame's iteration step. The resolution keeps `motion_rate`. Two attempts that sized more
from the frame rate were measured on the RTX 3080 and dropped:
- uncorrected for the knee, moving frames spiraled to 145×110;
- corrected for it, the pins' resolution still halved (514×389 against 1028×779), because the 3080
  dispatches no whole moving frame, has no frame rate, and the ladder fell back to the opening guess.

On the RTX 3080 the bound changes nothing (no frame rate): the 95-octave 1× leg had 0 frames over
50 ms, pins at 800,812 px, 317 adopted.

On the RX 6800 XT (the 1× leg against beta.18, interleaved, two runs each):

| | beta.18 | dev.11 |
|---|---|---|
| frames > 100 ms | 0, 0 | 0, 0 (dev.10: 288, 289) |
| frames > 50 ms | 112, 98 | 8, 19 |
| p95 interval | 33.5, 33.4 ms | 28.9, 30.5 ms |
| fps | 47.4, 48.6 | 49.7, 49.2 |
| mean lag (oct) | 0.248, 0.242 | 0.841, 0.942 (dev.10: 0.16) |
| pins adopted | 307, 314 | 142, 130 |

The cadence is now better than beta.18's, and the freshness much worse. The frames that went out
whole in one 115 ms pass now start pin walks, and on this card a pin walk adopts at half beta.18's
rate. Open: why pins are slow on the RX 6800 XT. A suspect is `c012f32`'s one pass in flight with
the Radeon's later completions; this leg has not measured it.

Gates (RTX 3080): workspace 1,543 / 0 / 11; self-test 529/529, goldens 31/31; `--motiontest` ×3 PASS (A7: 454–463 readings, every count 0; A8: 0); `--livetest` 24/24, 0 drifted; `--uitest` 75 / 1 / 0 over 76 steps.

**2026-10-15 — W8 rung 1d: every pin pass in flight is priced by its own reading, and two are in flight
again (`feat/w8-gates`).** And a correction to rungs 1–1c.

*Why not adapt the cap to latency.* The two cards seemed to want different caps (RX 6800 XT: two,
RTX 3080: one), and the first plan was a cap chosen from each session's completion latency. The
records say otherwise: at one in flight both cards dispatch a pin pass every two frames (RX 6800 XT:
366 of 528 gaps; RTX 3080: 708 of 1,119), so their completions are seen equally soon. What separated
the caps was the regime, not the card. On the RTX 3080 two in flight won the 1× glide (lag 0.20
against 0.29–0.33 octaves, e4000 48–49 adoptions against 26) and lost the motiontest (13–20 against
42–45). The traced motiontest showed why: 26 pin passes priced across 70 pins against 285 across 85,
because each new pass rewrote the in-flight record of the one before it, so the licenses barely grew
and 50 pins drifted out.

*The change.* The deferred feed's single parked pass becomes a queue (`WalkLedger::late`, four slots:
size, band, dispatch frame, stand-in). A pass still in flight as the next one goes out is parked rather
than rewritten (no stand-in). The readings that land are kept by the dispatch frame they name
(`Perf::late_readings`, from W6's provenance) and price whichever parked pass they belong to. A pass
whose reading never comes is fed its stand-in after `PIN_PRICE_WAIT_FRAMES`, or, with none, dropped
after twice that (`pin-unpriced` in the tile trace). `PIN_INFLIGHT_MAX` is 2 where the device gives GPU
timestamps and 1 where it does not (`tunables::pin_inflight_max`); the dispatch and the pricing take
it as an input that recordings made before it read as 1, under which nothing changes.

A/B on the RTX 3080 against rung 1c (one in flight), interleaved:

| | rung 1d | rung 1c |
|---|---|---|
| motiontest complete adoptions | 63, 65 | 41, 44 |
| 95-octave 1× leg (49,3): lag (oct) / pins adopted | 0.167 / 395 | 0.290 / 275, 0.360 / 241 |
| e4000 4×: adopted / lag (oct) | 54 / 1.96, 53 / 2.03 | 26 / 3.74, 24 / 3.94 |
| 20-octave 4× zoom: lag (oct) | 0.624, 0.673, 0.680 | 0.760, 0.736, 0.841 |

(One of the rung-1d 1× legs was a solid-color run; see below. It is left out of the lag figure.) A traced
motiontest: 268 pin passes priced, 180 by their own reading, 444 parked in flight, 263 never read. The
timestamp readback does not time every pass at two in flight, but enough are priced for the licenses
to grow.

*A correction: the solid-color runs.* The user saw the screen go to one flat color in some of these
zoomtests. In those runs the zoom renders, for about two-thirds of the glide, from a reference that
escapes after 7–8 iterations. It is picked about 24 s in and then reused by every lookahead build,
since `try_reuse_reference` accepts a complete (escaped) orbit. Every pixel reads as escaped (458,242
of 458,242), no rebase is recorded, palette normalization never engages, and the frame is close to one
color. The content guard passes it, because it asks whether anything escaped. This happened in 2 of
about 45 long legs (`ab5/l95-late-1`, length 7; `ab9/l95-pe-2`, length 8), and partly in three more
(lengths 1,292–4,187 for 2,600–6,200 frames). Every run spends about 1,850 frames early on on a
4,999-sample escaped reference, beta.19's included, and renders correctly there.

**This revises rung 1's "bimodal per-step cost".** Several of the clean runs it explained were these
renders: cheap because almost nothing iterates. They include the first dev.5 run, the
`PASS_FIXED_MS=0.2` run, and rung 1b's "cheap state" leg with lag 0.009. The fixes do not rest on
them. The ×16 license (1b) and the 115 ms visible frames (1c) were traced in the record of the runs
they fix, and the RX 6800 XT bisect's runs need checking against this before its counts are
quoted again. The bug itself is next.

*Every run is now checked for detail and resolution before its numbers count* (the user's request,
2026-10-15; `validity.py` in the session scratchpad). Per run it reads:
- the zoomtest's regime line (a short escaped reference);
- each recorded frame's escape range from its own readings;
- the median render size, against the same scene's other runs.

A run is FLAT when it shows a short reference, more than 20% of frames with a range under 2
iterations, or a median range under a tenth of the scene's. It is BLURRY when its median render is
under half the scene's. Applied to the runs behind this log:
- **The motiontest, the e4000 glide and the 20-octave 4× zoom are valid on every build.** Rung 1d's
  case rests on them. One rung-1c 4× leg rendered at 280k against the scene's 797k px.
- **Every 95-octave 1× leg on the (49,3) spiral ends on a near-flat stretch,** beta.19 and the RX
  6800 XT's beta.18 included: the last ~1,370 frames (~25 s) escape within 2 iterations of the
  4,999-sample reference's end (range 4,993.8–4,995.7). That is 30–40% of the recorded frames on the
  RTX 3080 and 15–32% on the RX 6800 XT. Those legs' numbers are comparable between arms but partly
  measured on a broken render. The 100%-flat legs (dev.5's first, `PASS_FIXED_MS=0.2`, `l95-pe-2`,
  `ab5/l95-late-1`) are excluded.
- **The RX 6800 XT's builds render the 1× leg at different sizes:** beta.18 and dev.12 at ~235k px,
  dev.4, dev.10 and dev.11 at ~470k. Part of the cadence difference between them is twice the pixels.

Gates (RTX 3080): workspace tests 1,544 / 0 / 11; self-test 529/529, goldens 31/31; `--motiontest` ×3 PASS (63 and 63 complete adoptions, and the recording run's; A7: 438–452 readings, every count 0; A8 0; all three valid); `--livetest` 24/24, 0 drifted; `--uitest` 75 / 1 / 0 over 76 steps. Fixtures re-recorded (all seven replay exactly; the RX 6800 XT capture re-encoded to the new shape, less the two decisions the queue changes by design, until dev.13's capture replaces it); coverage 53 terms.

**2026-10-15 — W8 rung 1d on the RX 6800 XT (dev.13, `06ad3fa`, published and reverted in `6d99b91`).**

A fresh field capture: the motiontest and the 9.3e78 minibrot climb, both checked for detail and
resolution and both valid, recorded by dev.13, trimmed to 975 decisions, replay exactly on the RTX
3080. They exercise the queue on this card: 104 passes parked in flight, 100 priced by their own
reading. The motiontest passes (A7: 328 readings, every count 0).

Against beta.18, interleaved, two runs each, every run checked:

| RX 6800 XT | beta.18 | dev.13 |
|---|---|---|
| motiontest complete adoptions | 14, 12 (64k px) | 62, 62 (129–137k px) |
| 20-octave 4× zoom: lag (oct) | 0.833, 0.815 (64k px, BLURRY against dev.13) | 0.541, 0.472 (215–386k px) |
| 95-octave 1× leg: frames > 50 / > 100 ms | 156 / 0, 79 / 0 | 45 / 0, 54 / 0 |
| …lag (oct) / pins adopted / fps | 0.283 / 277 / 46.6, 0.267 / 293 / 48.0 | 0.327 / 273 / 48.8, 0.367 / 257 / 48.5 |

The motiontest and the 4× zoom are valid everywhere and decisive, both fresher and sharper. The 1×
leg carries the pre-existing flat end-stretch in every run (16–24% of recorded frames here), so its
small freshness difference is not a reliable reading. W8's live-path regressions from `c012f32` are
closed on both cards. The solid-color bug (a reused escaped reference) is next.

**2026-10-15 — The solid-color zoomtests, root-caused: two harness-visible defects, neither in the
renderer.** This corrects the rung-1d entry's account, which blamed a reused escaped reference.

*The end-of-glide flat stretch: the zoom rounded the target away (a real bug, in beta.19 too).*
`Viewport::zoom_at` recomputed the center at the precision the new depth needs (depth + 64 bits).
At 1× that is 64 bits, so the first step of a glide from 1× rounded the 1,600-digit (49,3) hero
point to 64 bits, and the glide zoomed into a point about 1e-20 away from it. Two consequences
follow:
- That point is outside the set: a reference there escapes near iteration 5,000. These are the
  4,999-sample escaped references every 1× leg ran on.
- Past about 2^75 the view is smaller than that distance, so every pixel escapes within 2 iterations
  of every other: a correct render of empty exterior, and on screen one color, for the last ~25 s of
  every 95-octave leg on both cards.

A jump-start at 2^80 kept the file's precision and rendered full detail (escape range ~13,000).
The same rounding lost a user's deep view on any zoom out and back in about the center. Fixed: the
center keeps every bit it already has (`zoom_at` works at the greater of the depth's precision and
the center's own). A core test zooms the hero point out from 2^300 to 1× and back in glide-sized
steps. It returns exactly; under the old rounding it drifts by 2^-64 to 2^-67, so the test goes red
without the fix. Two 95-octave legs with the fix: 0% flat frames, escape ranges 2,350–2,520, an
11,412-sample reference that does not escape, and the regime is never entered.

*The wholly flat runs: a real cursor steered the glide (a harness defect).* The zoomtest holds a
virtual Space key, but the Space glide anchors on the cursor whenever one hovers the view. The
frame record's input fields show it:
- `ab5/l95-late-1`: the pointer at (673, 325) on every one of its 4,096 recorded frames, and the
  glide flat for two-thirds of its length;
- `ab9/l95-pe-2`: a pointer over the window, the glide ending at (−0.786, 1.081), nowhere near
  the hero point;
- the clean runs: no pointer.

The user was watching these windows. Fixed: under a harness's virtual Space the glide anchors on the
view center. The validity check now also flags a run with a real pointer over its window
(STEERED).

So the "short escaped reference" seen in these runs was a symptom: the steered or rounded glide was
over empty space, where every reference escapes early. The reuse rule was not at fault. An
experiment that refused to reuse a short escaped reference changed nothing (40–42% flat), and is
not kept.

What this does to earlier figures: every 95-octave 1× leg in this log, on both cards and in every
arm, measured its last ~25 s on that flat render. Between arms the figures stay comparable; as
absolute figures they are partly of the wrong picture. The decisive scenes (the motiontest, the
e4000 glide, the 20-octave 4× zoom) were valid throughout.

Gates (RTX 3080): workspace tests 1,545 / 0 / 11 (+1, the round trip); self-test 529/529, goldens 31/31; `--motiontest` ×3 PASS (A7: 434–462 readings, every count 0); `--livetest` 24/24, 0 drifted (the extra center digits change no blessed tour frame); `--uitest` 75 / 1 / 0 over 76 steps.

**2026-10-15 — W8: `--livetest`'s second oracle at 4× the ask, and the app's own account in the
verdict (U34).** The oracle renders "the same view at the same iteration budget", so a view that the
ask itself starves was black on both sides and graded ok.

*What changed.*
- Where the live frame is at least 3% black (below that, starvation cannot change the grade), the
  view is rendered a second time at 4× the oracle's iteration count. The count is honored verbatim,
  with a reference built for it. Black that the bigger budget resolves is starvation.
- Whether starvation is a defect depends on what the user is told. At the checkpoint the harness
  reads the fields the frame record carries (`capped_frac`, `iter_exhausted`, the plateau, `budget_maxed`)
  and asks `limit_status`, the status bar's own diagnosis, what it would show. The harness renders
  offscreen, so it supplies the frame's escape maximum itself.
- The grades:
  - `FAIL`: the live frame is ≥10 points blacker than the oracle at the ask. This is unchanged and
    outranks starvation.
  - `STARVED`, a failure: the live frame is ≥10 points blacker than the 4× oracle, and the app is
    silent or concludes interior (plateau, "iter exhausted"), which 4× contradicts.
  - `capped`, not a failure: as STARVED, but the status bar names the limit ("iter capped", "depth
    limit").
  - `warn`: 3 points against either oracle, or 24 sRGB.
  - Without the second oracle the grade is the old verdict word for word, so old baselines still
    compare.
- The baseline gains the 4× black fraction (optional, so old files load).
- The log gains: both asks, the 4× black fraction, the app's account, and the escape ranges of live
  and oracle. The ranges make a flat live frame visible even where the black fractions agree.
- Exit codes join `crate::verdict`:
  - 2 for drift, or for a failing checkpoint when there is no baseline (it was 1, which the torture
    ladder classified as a crash);
  - 3 for nothing judged: `--quick`, no checkpoint captured, a checkpoint in the window the tour
    never reached, or a tour with no holds.

*Red-checks (RTX 3080, 480×270), the grand tour's 3.3e61 three-spar.*

| run | live / at the ask / at 4× | app says | grade, exit |
|---|---|---|---|
| exact budget 60,000 | 100.0% / 100.0% / 0.1% (240,000) | "iter capped" | `capped`, 0 |
| auto-iter, base 256 | 100.0% / 100.0% / 5.1% (179,344) | "iter capped" (appetite 44,836 binds) | `capped`, 0 |
| auto-iter, base 105,000 | 26.3% / 26.3% / 0.0% (598,320) | "iter capped" (boost 6.25 reached the appetite) | `capped`, 0 |
| auto-iter, base 75,000 | 100.0% / 100.0% / 0.5% (215,500) | "iter exhausted" (plateau + exhausted at the 119,580 appetite, budget reverted to 53,875) | **`STARVED`, 2** |

- Every row would have graded ok before.
- The last row is U27's case: a solid-black view the status bar calls "inside the set, or more
  than the app can currently provide". Raising the Iterations base resolves it. Its dumped images were
  checked by eye: the live frame is solid black; the 4× render shows the spar field and a small
  central disc.
- The live budget comes from the viewer's own Iterations base, not the script's: `[render]` sets
  `max_iter` / `auto_iter` for offline renders only. So the auto rows seed the run's config with a
  session file (scratch, `lt.sh` with `SEED_SESSION`).
- `livetest` unit tests:
  - the grade's precedence;
  - the old-verdict equivalence;
  - the status-bar labels the grade reads, taken from `limit_status`'s measured regimes. Made to
    accept "exhausted" as a report, this one goes red.

*A finding, filed rather than graded: the status bar cries "iter capped" at views with interior in
them.* On the grand tour, 12 of the 12 holds where the second oracle ran have the status bar saying
"iter capped … raise Iterations to resolve it", but 4× the ask resolves less than a tenth of the
black there. Examples:
- the home view: 9.42% black at 2,000, 9.41% at 8,000;
- seahorse-2: 70.1% at 12,000, 68.9% at 48,000.

`limit_status` takes "the escaped pixels finish near the ceiling" as the sign of starvation. But
pixels just outside the set escape arbitrarily late, so any view containing interior at an exact
budget passes that test. With auto-iterations the plateau probe settles the question by experiment
first, so these are exact-budget views (every tour keyframe's budget is exact).

The harness reports these as false alarms: context, not a grade, because the grade is about the
screen. It is seen with the harness supplying the escape maximum; whether the GUI shows it depends on
its escape-range reading being populated at such a view, so it is **not yet reproduced in the GUI**.
Fixing it changes a user-facing diagnostic, which makes it a product decision.

*Validity:* every checkpoint's live escape range equals its oracle's (no FLAT), and the lowest
resolution is 0.83 per axis (no BLURRY).

Gates (RTX 3080): workspace tests 1,550 / 0 / 11 (+5); `--livetest` grand tour 24/24, 0 drifted, VERDICT PASS (the 4× oracle ran at 12 holds, none starved; 410 s).

**2026-10-15 — W8: checklist enforcers — `run:` rows, the reference adapter, the opt-in groups**
(design/checklist-automation.md, sections 5–6).

*`run:` rows (`00d355a`).*
- `harness:<flag>` proved only that a flag parses. `run:<command>` is satisfied by a recorded run:
  - `scripts/run_ledger.py run -- …` records the exit code into `validation/runs/<version>.tsv`,
    against the binary's own `--version` identity (or, for a script, the tree's HEAD), plus the log's
    `[fd-exit]` and logcheck verdict;
  - `checklist_coverage.py --release VERSION` requires a matching command from VERSION, from a
    committed tree, with exit 0 or the exits an `[exit …]` suffix lists. It reports the closest
    evidence ("ran from an uncommitted tree", "exit 2") rather than "never run".
- App runs always start from a fresh config. My shell's `FRACTADYNE_CONFIG_DIR` points at a
  persistent scratch config, and a session's Iterations base changes what `--livetest` measures (the
  red-check above), so inheriting a config would make the gate depend on whatever ran before.
- The device-loss row (32) moved to `run:--autodive-home [exit 0,3]`. Exit 3 is accepted there
  because the row asks whether the dive and the zoom home end without device loss; the retreat needs
  the card that reaches the regime.
- The screen row (144) moved from `planned:` to `run:`.
- A Release gates area: the grand-tour livetest and the self-test's two opt-in groups (`run:`), plus
  two `planned:` rows: the zoomtest P-G matrix (RED on beta.19 too) and torture increment 2. T-6's
  job watcher shipped as the field agent, so it gets no row.
- CI runs `checklist_coverage.py`.
- Checks:
  - a scratch ledger covering a clean pass, a dirty tree, exit 3 with and without the suffix,
    exit 2, backslash paths and token order (8/8);
  - a real recorded livetest from a dirty build, refused as "ran from an uncommitted tree".

*The reference adapter and the opt-in groups.*
- `REFERENCE_ADAPTER` (the RTX 3080) is declared in `release_checklist.py`, and the coverage check
  fails when `BLESSED-GPU.txt` names another card. Control: the file set to the RX 6800 XT makes it
  exit 1.
- `--selftest --bless` on another card is refused before the suite runs unless
  `--bless-new-adapter` is given. End to end, with the marker faked to the RX 6800 XT: exit 2,
  nothing written.
- A full self-test now ends by naming the opt-in groups it did not run, in the console and in
  `report.md`.
- A unit test reads `selftest.rs`' own `opt_in("…")` calls and holds `OPT_IN_GROUPS` to them.
  Control: one registry entry renamed turns it red.

⚠ `deep-location` is about 9 hours. Requiring it once per release is what §7.8 asks, and it is
the user's call whether that stays a gate or becomes a decision recorded at sign-off.

**2026-10-15 — W8: the battery judges itself (`gpu-validate-expected.json`).** `gpu-validate.ps1`
exited 0 whatever its steps did, and `summary.txt` explained the reds away in prose. Now:
- `scripts/gpu-validate-expected.json` declares, per card (by the adapter slug the app's
  `calibration::slug` makes) over a default, each step's expected exit codes. Where a step is known
  to fail, it also lists WHICH checks: a `[FAIL]` line not in the list is a new failure.
- The battery reads its card from the bundle's adapter line and judges each step it ran. Each step
  is named in a Verdict section of `summary.txt`, as expected or UNEXPECTED. A card that now PASSES
  a step expected to fail is also UNEXPECTED, because the file is then stale. The battery exits 0
  (all as declared), 2 (something UNEXPECTED) or 3 (no readable file: nothing judged).
- `publish-share.ps1` ships the file beside the battery. A test holds that recipe to it, and holds
  the file to the battery: every step it runs has a default, and every card key is a slug of a step
  the battery runs. Control: deleting the `screen` default turns the test red.
- Declared today:
  - gputest exits 1 on both known cards (their compilers fold the transforms; the app detects
    that).
  - The RX 6800 XT's self-test may exit 1 with only "a wider canvas contains the narrower one"
    failing.
  - Everything else must exit 0.

*Checked against the last real Radeon battery* (dev.9, 2026-10-14), its verdict block extracted
verbatim and run over fixture bundles under `pwsh` and Windows PowerShell 5.1. All 12 cases are as
intended (6 cases × 2 shells), and the dev.9 bundle as run is UNEXPECTED on two steps:
- selftest: the three replay checks that were VACUOUS with "no recording";
- recordtest: exit 1.

Those are exactly the two defects W6 found by reading the prose (fixtures not packaged; the
recordtest's IMPOSSIBLE verdict). The battery would have named them itself.

⛔*An encoding trap, caught by the hygiene rule.* A regex escape I wrote for U+00B7 (the middle dot)
reached the file as the literal character: the editing tool decodes backslash-u escapes. Windows PowerShell 5.1 reads a BOM-less
file as CP1252, so the pattern became two characters that never match, and every card was silently
judged by the defaults. The first judge test missed it because its test script carried a BOM;
`pwsh` 7 hides it too. Fixed by building the character from its code point (`[char]0x00B7`); the
file is ASCII again. The test now writes the script BOM-less, as it ships. Control: the literal dot
put back fails under 5.1 on 4 of 6 cases (cards mis-detected) while `pwsh` passes them all.

Residue:
- The field agent copies only `gpu-validate.ps1` for an accelerated-package battery, so those runs
  are NOT JUDGED (exit 3) until the agent also copies the file (a change for the next agent
  version).
- `gpu-validate.sh` (Linux) does not judge yet.

**2026-10-15 — W8: per-card bench-matrix baselines** (`79b2dcd`). The path signatures are exact per
build and card, and every card was compared against the one baseline the RTX 3080 blessed. On any
other card nothing could go red, so the card that fails was exactly the one with nothing to fail
against.

What changed:
- A card's baseline is its own `benchmarks/bench-matrix-baseline-<adapter slug>.json`, or else the
  reference file if that was blessed on this card. `--bless` writes the card's own file unless the
  reference is absent or already this card's.
- `--bench-matrix` exits by `crate::verdict`:
  - 2 for drift against this card's baseline;
  - 3 when the card has no baseline ("NO BASELINE FOR THIS CARD": it reports against another card's
    file but judges nothing), or when the file is unreadable;
  - 0 otherwise. It used to exit 0 on any other card.
- Every run writes itself as a would-be baseline, `bench-matrix-run.json` beside the log. The battery
  collects it as `04-bench-matrix-run.json`. That is how a field machine gets a baseline: it runs only
  allow-listed flags, so it cannot `--bless`, but its run file can be reviewed and committed.
- All five package recipes ship every card's baseline, held by a test.

⚠ *Deviation from §7.8* ("delete `|| !same_gpu` at bench_matrix.rs:732 and make 'no baseline for
this adapter' a distinct, loud, non-passing outcome"):
- **Kept as specified:**
  - The self-test is exact wherever the card has its own baseline.
  - `--bench-matrix`, a developer gate, reports a card with no baseline as VACUOUS.
- **Changed:** in the self-test, a card with no baseline is still compared informationally and NOT
  failed; its first row says so. The reason is that testers run `--selftest` on whatever card they
  have (the release checklist's Linux rows do), and a card nobody has blessed is not a defect of the
  build they are testing.
- **Where non-passing lives instead:** on the cards that gate releases, it lives in `--bench-matrix`
  and in the battery's verdict, which holds bench-matrix to exit 0 by default. So the RX 6800 XT's
  battery is UNEXPECTED until it has a baseline.

The reference baseline dates from beta.143. 15 of today's 43 segments were added since, and are not
judged even on the RTX 3080 ("15 new"). Re-blessing it is a decision about what is correct now,
left to the user.

*On the RX 6800 XT* (dev.14 = `3341dfb`, published and reverted in `8de4058`; the full battery,
PLUTO):
- The battery judged itself. It read the card as `amd-radeon-rx-6800-xt`, so the code-point middle
  dot works there.
- Self-test: only the declared "wider canvas" check failed, so as expected. recordtest exits 0 again
  (W6's fix).
- bench-matrix exited 3: "NO BASELINE FOR THIS CARD", 18 cross-GPU differences reported, not judged.
  The verdict was therefore UNEXPECTED, and the battery exited 2: the pressure §7.8 asks for.
- **The Radeon's baseline is adopted from that run's `04-bench-matrix-run.json`** as
  `benchmarks/bench-matrix-baseline-amd-radeon-rx-6800-xt.json`. Determinism first: all 43
  segments' signatures (mode, eff-it, sa-skip, the four counters) are identical to the dev.9
  battery's a day earlier, on another build. Control: the same record against the RTX 3080's table
  differs on 18, which is the battery's own count.
- **The loop, closed** (dev.15 = `21d403c`, published and reverted in `f22fc9a`; the full battery
  on PLUTO):
  - bench-matrix was judged exactly against the Radeon's own baseline: 43 segments, 0 drift, 0 new,
    exit 0.
  - The self-test's bench-matrix rows were exact there too: 528 checks, the declared failure the
    only one. That is one fewer row than on dev.14, because the "no baseline for this card" note is
    gone.
  - The battery's verdict was PASS (exit 0), the first battery whose exit code is a judgment.

**2026-10-15 — W8: the meta-gate, `scripts/gate_selfcheck.py` (first version).** §7.8's gate, for a
workstream whose product is gates: each ARM runs one gate twice, in a scratch copy of the data it
reads (the app prefers the working directory's `validation/`, so the repository is never touched).
- The **control**, unmodified, must pass.
- The **sabotage**, one deliberate breakage of exactly what the gate guards, must:
  - exit non-zero;
  - reach its end (an `[fd-exit]` line: a crash is not a catch);
  - name the breakage in its output (red for the wrong reason proves nothing).

The script exits 2 if an arm goes wrong, 3 if every arm is right but gates remain unarmed, and 0
otherwise. It is Python rather than §7.8's `.ps1`: it drives other processes and edits files
byte-exactly, which PowerShell 5.1 makes error-prone, and nothing here runs on the field machine.

| arm | sabotage | control | sabotage exit, and what it named |
|---|---|---|---|
| selftest/golden | the `home` golden replaced by the seahorse image | 0 | 1, `[FAIL] golden home` |
| selftest/replay | the first recorded decision of `escaped-ref.jsonl` off by one iteration | 0 | 1, its replay check |
| bench-matrix/signature | the baseline's first segment claims one more rebase | 0 | 2, ALGORITHMIC DRIFT |
| livetest/baseline | the blessed `open` checkpoint 30 points blacker | 0 | 2, drift |
| livetest/lethal-band | `--set TDR_LETHAL_MS=1`, landmarks chapter | 0 | 1, logcheck FAIL: 11 lethal-band frames, 134 in-flight lines over the livetest's 15 |
| checklist/broken-claim | a row's enforcer renamed to a missing test | 0 | 1, BROKEN CLAIM |
| screengate/own-fixtures | (self-armed: its `--selftest` trips every criterion on synthetic captures) | — | 0, every criterion as declared |

*What the first runs found.*
- **The design's own red-check arm was vacuous at first.** On the grand tour's whole-set chapter,
  `--set TDR_LETHAL_MS=1` changed nothing: the override applied (`TDR_LETHAL_MS 900 → 1`), but at
  the home view no pass reaches even 1 ms. Nothing was shed, logcheck passed, and the meta-gate
  reported the arm WRONG. On the landmarks chapter, with passes of a few ms, it goes red through
  logcheck as §7.8 requires. The livetest's own pixel verdict stays PASS, which is correct: the
  pixels are fine and the log is what the sabotage broke. An arm must reach its regime as surely as
  a harness must.
- The checklist arm's first control failed because its scratch tree lacked scripts that `script:`
  and `run:` rows name; the tree now copies `scripts/` whole.

*Gaps, filed rather than normalized (§7.8's risk).* No arm yet for:
- `--motiontest`;
- `--uitest`;
- `--recordtest`;
- the `--zoomtest-gate` rows (planned anyway: their fixture `misi-49-3.fdn` is not in the tree);
- `--autodive`;
- `--soak`;
- the F3 corpus `--check`. That gate's control is itself known red: 28/38 since beta.141, the df32
  tail phase, whose re-bless is the user's call. Meanwhile the release checklist still says
  "38/38 MATCH".

**2026-10-15 — W8: the user's three decisions, and the meta-gate armed further.** The user said:
"1. Full set per card — it may help diagnose regressions. 2. Rebless. 3. Remove GitHub copy of
method-switch-no-reiterate. Then move on to the meta gate."

- **The GitHub copy** of `feat/method-switch-no-reiterate` (`4e9616e`) is deleted. `origin` has only
  `main`.
- **The reference bench-matrix baseline is re-blessed** (`4adec0f`, at `5ea46fc`). The 28 segments
  it had keep identical signatures. The 15 power-family segments are now judged on the RTX 3080 too.
  The run that checked it: 43 segments, 0 drift, 0 new.
- **Per-card golden sets** (`5d0d567`):
  - A card's own set is `validation/golden/<slug>/`, with a marker naming the card. The card is
    judged against it at the strict tolerance. A golden missing from the set falls back to the
    reference image at the cross-GPU tolerance, so adding a golden does not break every other card.
  - `--bless` on another card writes that card's set instead of being refused. `--bless-new-adapter`
    still moves the reference.
  - The battery runs the self-test with `--out` into its bundle, so `02-selftest/current/` holds the
    card's would-be set.
  - Only the share's packages carry per-card sets. The release packages stay at the reference set,
    because each set is about 90 MB (the dev.17 share package is 103.5 MB against 58).
  - The report no longer calls a cross-GPU pass a "match".
  - Checked end to end on the RTX 3080 with the reference marker faked to another card:
    - the bless wrote the 3080's own set and left the reference untouched;
    - the next run was strict against that set, 31/31;
    - with one image deleted, that golden fell back to CROSS-GPU.
  - **The RX 6800 XT's set** (`2d05c08`) was adopted from the dev.16 battery's renders, checked side
    by side: the largest mean difference from the 3080, 19.2 on multibrot4-1e6, is the speckle field.
  - The dev.17 battery (`1c110c0`, reverted in `896afc9`) judged the Radeon strictly against its own
    set: all 31 goldens at max Δ 0 and mean Δ 0.0, pixel-identical to a run on another build, with
    no cross-GPU fallback. VERDICT PASS.
- **The meta-gate armed further** (bench-matrix, livetest, selftest and checklist as before):
  - motiontest/starved-refresh: `TDR_MIN_STEPS=1 TDR_STEPS_CEIL=1` turns A2 red, "no complete
    refresh was adopted during motion". `TDR_STEPS_CEIL=1` alone is refused at startup as an
    argument error, which the script correctly never counts as a catch.
  - recordtest/no-record: `FRACTADYNE_LOG=0` gives "no logs directory, so no frames.bin". Coarse,
    since the app has no knob for a single unset field. Its exits (1 fail, 2 vacuous) still predate
    `crate::verdict`.
  - soak/crash-report and uitest/crash-report: a crash report planted in the run's log folder
    mid-run fails "crash report(s) appeared" (exit 2) and "no-crash-files" (exit 1), each a
    reachability fixture for exactly that criterion.
  - autodive/retreat-cannot-hold: `TDR_LETHAL_MS=1` gives REACHED THE REGIME AND THE RETREAT DID NOT
    HOLD (exit 2). The control is row 32's stock run, VACUOUS (3) on a card that never reaches the
    regime, which is the exit that row accepts.
  - The zoomtest P-G rows and torture increment 2 are listed as PLANNED, not as gaps, as in the
    checklist.
  - **The one gap left is the F3 corpus `--check`, re-run today: 28/38.** Rows 11–15 (the deep
    saved locations) and 34–38 (the field dives) differ by 21 to 1,907 pixels (maxΔ 1–132, meanΔ ≤
    0.02): the same ten rows the 2026-10-06 bisect traced to the beta.141 df32 tail phase. (This
    entry first said "rows 34–38" alone, read from the end of the output; corrected the same day.)
    Its control is red, so no arm can stand on it until those rows are reviewed against F3 and
    re-blessed: the user's call.

**2026-10-15 — The corpus gap closed by fixing the renderer, not by re-blessing; the meta-gate
passes.**

*The review.*
- The ten rows were re-rendered to scratch, and `--tail-audit 48` ran on every one: of 462 changed
  pixels audited, 9 were wrong in the tail and right in floatexp, and 0 the other way.
- One point at row 13 was 20.3 iterations late.
- The user reviewed the comparison page (Corpus Re-bless Review, an artifact) and chose: "3, let's
  investigate".

*The investigation.* A new `FRACTADYNE_AUDIT_PIXELS` watch list makes the audit report named pixels
beside their oracle. With it, the tail was bisected on the corpus, one change per build, in five
steps:
1. The entry threshold, at row 13: bit-identical at 2^-30, 2^-50 and 2^-52; 25 differing pixels at
   2^-56 (none wrong); 1,556 at 2^-60. Below about 2^-52 a term of δz² or 2Z·δz underflows f32 and
   flushes to zero. Floatexp keeps its mantissa near 1 under a shared exponent.
2. At 2^-52 the whole corpus was 31/38 with nothing wrong in the audit. Rows 11, 12, 34 and 36 kept
   the same counts, so a second cause was independent of δz: the rebase test compared f32 squares
   and split |z| ~ |δz| ties the other way. Taking floatexp's own comparison matched them.
3. Rows 35 and 37 still differed, fewer pixels the higher the threshold. A third cause depended on
   Z: near the reference's close approaches a small nonzero Z flushes 2Z·δz. Sending those steps
   to floatexp matched them.
4. That full fix kept only 54–67% of the speed-up. Two changes recovered it:
   - floatexp's comparison reduced to the square roots it takes, which costs nothing extra (77–89%);
   - Z = 0 exempted from the guard (99.5–100%). After every rebase Z₀ = 0, where 2Z·δz is exactly
     0, and the guard had sent all those steps to floatexp.
5. Final (`28ca088`): δz ≥ 2^-50, Z = 0 or |Z| ≥ 2^-50, square-root rebase.
   - The corpus is **38/38 against the pre-tail baselines**, and `--tail-audit` finds every pixel of
     all ten rows bit-identical.
   - The 4K GPU times equal the 2^-60 tail's.
   - The bench-matrix reference was re-blessed for the intended change. Against tail-off only the
     extended-dip decode counter differs.

*On the RX 6800 XT* (dev.18 = `ec84e2c`, reverted in `7d698b8`; `--tail-audit` at rows 11, 13, 37
and 38):
- 0.09–1.1% of pixels differ, and of 192 audited none is wrong (172 sensitive, 20 both right).
- That is the card's long-standing shape: beta.147 showed 0.2–8.2% and never a wrong pixel. Its
  compiler keeps df32's error-free transforms, so the two code paths' operation orders round apart
  in the low bits.
- The fix's bit-identity is therefore a claim about the RTX 3080 (and any card that folds the
  transforms). Its correctness claim, nothing wrong, holds on both.

*The meta-gate.*
- A corpus arm runs `--check --only 01` in a copy of what the script reads, with row 01's
  committed render replaced by row 02's.
- The full run: **13 arms across 11 gates, every one red for its named reason against a passing
  control, no gaps, `gate_selfcheck: PASS`.**
- §7.8's exit criterion "every harness in the checklist returns non-zero on its sabotage arm" holds
  for every gate the checklist relies on. The zoomtest P-G rows and torture increment 2 remain
  planned, as in the checklist.

*The RX 6800 XT's own references, re-adopted* (`655d37a`).
- The dev.18 battery failed on the Radeon only where its references predate the fix:
  - The signatures of four bench-matrix segments drifted (`floatexp-1e30-sa`, `-nosa`, `-nobla`,
    `deep-interior-1e148`). The rebase counters fell, as on the 3080. The self-test's DRIFT lines
    read the same baseline.
  - The golden `custom-zsq-spiral-1e100` changed in 2,035 px (0.098%), every one on the speckled
    filaments and none in a smooth region. The custom-formula tail shares the 2^-50 threshold.
- The baseline came from a clean run, not from the battery's own run: PLUTO's CPU was loaded
  during that battery (reference times +39–126%, two short screen dives).
  - Three clean `--bench-matrix` runs on dev.18 gave counters identical to the battery's. The
    median run was adopted, and exactly those four segments changed.
  - The dev.19 battery (`db8121f`, reverted in `9e34475`): VERDICT PASS. 0 drift, goldens 31/31,
    and the screen gate PASS (3 × 111–117 captures, 0% blank, 0% flat, 0 flashes).
- Speed on the Radeon: 4K GPU iterate, dev.17 (2^-60) against dev.18 interleaved three times.

  | scene | dev.17 → dev.18 | of the tail's speed-up |
  |---|---|---|
  | 6.6e43 | 152.2 → 155.1 ms | 98.6% kept |
  | 1.2e148 | 2,994 → 3,010 ms | 98.9% kept |
  | 4.2e275 | 747.2 → 753.1 ms | 99.3% kept |
  | 4.6e1105 | 319.0 → 319.2 ms | 100% kept |

  - The one measurable cost is the bench-matrix no-BLA 1e30 segment: +7% GPU (314–317 ms on
    dev.14–17, 335–338 ms on dev.18).
  - CPU reference time is equal between the builds when interleaved. The rise in the batteries'
    `ref ms` across dev.14–18 is the machine's state, not a build.
- On this card the fix also moves the output toward the all-floatexp loop. At 1.2e148 dev.18
  differs from it in 43,242 px, where dev.17 differed in 121,835.

**2026-10-15 — The custom-formula tail measured (user: "measure the custom formulas"): exact on the
RTX 3080, no guard needed; a deep-dip gap found on the way.**

The custom mode-2 loop has a df32 tail of its own (custom.rs `fe_advance`). It shares
`TAIL_DF32_MIN_E`, so 28ca088's 2^-50 already applies to it. It rebases in floatexp, so the tie
cause cannot arise. It has no small-Z guard (`TAIL_Z_MIN`), and that is what this measured.

*The oracle first.*
- `--tail-audit` judged a custom formula against z² + c. `formula_dwell` builds its orbit by
  formula id, and id 1000 falls to the Mandelbrot default arm.
- It now takes the formula's own bignum orbit, the new `ir::dwell`. A formula the bignum
  interpreter cannot evaluate is refused.
- The test `a_custom_formula_s_dwell_iterates_its_own_formula` holds `dwell` to `formula_dwell`
  where both apply. It went red on a mutant that iterates z² + c for every formula.

*The views.* Every view had to show the tail running (its df32 share of full steps) and a real
picture (gray levels, edge pixels, looked at).
- Custom z² + c on the ten corpus rows the fixed tail had changed.
- The self-test's two mode-2 custom goldens.
- New deep views at 1e40× and 1e80×, found in mpmath for z³ + c, z⁴ + c, the Burning Ship
  `sqr(abs(z)) + c` and sin z + c:
  - The cubic and quartic views are Misiurewicz points: c = √(ω − 1) for z³ + c (multiplier 3√3)
    and −2^(1/3) for z⁴ + c.
  - The Burning Ship and sin views come from bisection.
  - A bisection from c = 0 ends on a parabolic boundary. There a pixel's offset never reaches
    2^-50, so the tail never runs. Three such views (cubic and quartic) were all interior and are
    not counted.

| formula | views (tail share of full steps) | tail vs floatexp |
|---|---|---|
| z² + c | spiral golden 1e100 (11.9%); corpus 34–38 (35, 4.4, 2.8, 2.4, 1.4%) | bit-identical |
| z² + p1·z + c | golden 1e40 (83.6%) | bit-identical |
| z³ + c | Misiurewicz 1e40, 1e80 (40.0, 20.7%) | bit-identical |
| z⁴ + c | tip 1e40, 1e80 (40.4, 20.9%) | bit-identical |
| sqr(abs(z)) + c | 1e40, 1e80 (38.0, 20.1%) | bit-identical |
| sin z + c | 1e40, 1e80 (60.5, 32.7%) | bit-identical |

- Fifteen valid views across six formulas, from 1e28× to 1e140×, and every pixel agrees. (First
  written as fourteen, in this entry, `6bbf64e`'s message and GitHub #5: a miscount of the table's
  rows.)
- Control: the saved 2^-60 build changes custom z² + c pixels on corpus rows 35, 37 and 38 (1, 19
  and 54). So the audit sees a custom-tail difference, and the threshold change removed them.
- No small-Z guard is added: nothing measured calls for one.
- Not measured on the RX 6800 XT. The field agent's allow-list has no `--formula`, and a `.fdn`
  view passes its center and iterations but not its formula.

*Found on the way: custom formulas cannot follow a reference through an extended dip.*
- On corpus rows 11–15, custom z² + c renders 47–100% interior where the built-in renders 0–11%
  (rows 11–13). Rows 14 and 15 come out flat, and the tail never runs on any of the five.
- These are exactly the five rows whose built-in render decodes extended dips (`ext` 57,600 to
  4,656,512). The five without dips render correctly.
- The reference passes closer to 0 than f32 holds. The built-in records those samples in extended
  range (the fe record, built only when `inp.custom.is_none()`); the custom loop reads them as 0.
  Treating Z as exactly 0 at the dip makes the period's multiplier zero, so every pixel collapses
  onto the reference's cycle.
- Pre-existing and separate from the tail: the custom mode-2 loop has had it since it was built.
  Not fixed here; filed as GitHub #5 (user: "flag the deep dip bug"), reproduced in the live view
  on beta.19 and the current build with the view file in the issue.

*On the RX 6800 XT* (field agent v25, which takes `--formula`; dev.20): the same fifteen views,
`--tail-audit 48`. Of all audited differing pixels: tail right 1, floatexp right 0, "neither" 3–5 on
four views (late escapers near 167,000 iterations, where both paths drift; not the tail).
- The Burning Ship and sin views are bit-identical even on this card. Cubic and quartic differ in
  1–8 px.
- Custom z² + c on corpus rows 34–38 differs in 6.8–17.5% of pixels, against 0.09–1.1% for the
  built-in Mandelbrot on this card. A custom formula's df32 and floatexp steps are generated
  separately, so on a card that keeps the error-free transforms their operation orders part in the
  chaotic pixels. Nothing is wrong there; the two paths simply differ.

**2026-10-16 — W8 finished: U26's detection, the Linux battery's verdict, the last loose ends.**

*U26: the counters' decisions graded per backend* (`7e4d56e4`). §7.8 asked for the rebase and
BLA-skip counter arithmetic to join `--gputest`'s op families.
- A counter counts decisions, so the new rows 13–17 run the renderer's own predicates. 1,024
  decisions each, mostly near ties, built from hashes and bitcasts only:

  | row | predicate |
  |---|---|
  | 13 | `rebase_df32`, the mode-0 rebase test |
  | 14 | the floatexp rebase, `sf_lt(fe_abs_sf(z), fe_abs_sf(δz))` |
  | 15 | `tail_rebase` |
  | 16 | the BLA radius test |
  | 17 | `tail_no_skip`, the df32 tail's BLA exit |

  `rebase_df32` and `tail_no_skip` were lifted out of their two kernels each, which also enforces
  the lockstep the old comment demanded.
- The CPU names every modeled arithmetic that reproduces all the decisions: the sum of squares
  plain or fused either way, subnormals flushed or kept, sqrt and log2 correctly rounded, the
  constant associated either way.
- Matching IEEE f32 (unfused, flushed) is a PASS. Anything else is a FAIL that names the arithmetic.
  An input far from the tie that comes out wrong is WRONG under any arithmetic.
- `--gputest` prints one `[FAIL] <backend>: <id>` line per failing row, and each card declares its
  lines in `gpu-validate-expected.json`. Until now `--gputest`'s exit 1 was accepted wholesale on
  both cards, so a newly failing family could never go red.
- The reading U26 could only suspect is now measured. On Vulkan, the backend the app renders with,
  the RTX 3080 fuses both rebase sums as `fma(x,x,y*y)`, while the RX 6800 XT fuses the dot as
  `fma(y,y,x*x)` and δz's sum as `fma(x,x,y*y)`. **The rebase counter is computed differently on
  the two cards.** No backend on either card rounds sqrt or log2 correctly: 6–48 of 1,024 near ties
  decide otherwise. Both readings are deterministic run to run.
- Found on the way:
  - FXC (DX12) aborts on the rows written as loops over a dynamically indexed vec4, so each row is
    one function called four times.
  - My first log2 margin was scaled to the threshold (~0.01), but `log2(2^j)` is an intermediate of
    magnitude |j|. One ulp there (1.9e-6 at j = −18) moved the threshold past an input the margin
    had called decisive, on all three RTX 3080 backends.
  - The anti-vacuity test went red on a real gap: row 16 could not tell two models apart and had no
    decisive inputs.
- Renders unchanged by the lift: bench-matrix 0 algorithmic drift, self-test 529/529 with goldens
  31/31, F3 corpus 38/38.

*The Linux battery judges itself* (`dd8b1409`).
- `gpu-validate.sh` always exited 0. It now mirrors `gpu-validate.ps1`'s verdict and exits 0, 2
  or 3, with the judge in Python. A `python3` on PATH can be an install stub, so it uses the first
  interpreter that actually runs.
- The two judges agree line for line and exit for exit on eleven fixture bundles: both cards' real
  `--gputest` output and sabotaged copies, known and new self-test failures, an unknown card, no
  file, a step that newly passes.
- A Linux card has its own slug (RADV adds the chip), so it is judged by the defaults until it
  declares an entry.

*Smaller items.*
- `--recordtest` exits in `crate::verdict`'s convention (`c840c059`). Its VACUOUS was 2, which the
  other gates and the torture ladder read as RED. Checked live: PASS 0, record off 2, `--set` 3.
- Field agent v25 (`e694a772`) takes `--formula` and `--formula-params`, written without spaces.
  Agent v26 (`27ab15b8`): an accelerated battery takes the expectations file and `dive-capture`
  from the standard package; it could not judge itself and skipped the screen step. Both were
  tested on a private share first.

*Verified on the RX 6800 XT* (dev.22 = `8f0f334a`, reverted in `3b28e3da`).
- The battery judged `--gputest` row by row against the card's declared lines: as expected.
- It FAILED on another step. `--recordtest`'s record-cost check read p99 85.2 µs, 0.511% of a
  60 Hz frame, against a 0.5% limit. The p50 is unchanged at 45 µs, and nothing in dev.20–22
  touches the record.
- Five reruns of the same build: PASS, p99 0.37–0.46%. Across the 18 Radeon runs on record, p99 is
  0.36–0.48% and this is the only one over the limit.
- **A finding about the gate, filed rather than normalized:** p99 over ~240 frames is the third
  largest sample, so two or three preempted frames decide it, and on this card the limit sits only
  5–30% above the usual reading. It goes red without cause about once in eighteen runs. Options:
  more frames, re-measure a near miss, or a cost that excludes preemption. Not changed here.

§7.8's change list is now done, except the rows planned in the checklist (the zoomtest P-G matrix,
torture increment 2). Next: W9.

*The record-cost check made sturdier* (user: "make the check sturdier", `e7a8b988`).
- `--recordtest` re-measures a near miss. A first-window p99 over the limit drives 240 more frames,
  and the check fails only if the second window is over too. Preemption is random and rarely
  repeats; a record that really costs too much is over in both.
- The limit is the tunable `RECORD_COST_PPM` (default 5,000 = 0.5%), so the meta-gate's new arm
  `recordtest/cost-both-windows` (1 ppm) can drive it red for its own reason: over in both windows,
  exit 2.

**2026-10-16 — W9 resumes (user: "continue to w9"): rung 1, the escaped-reference rung in the
ladder, RED on the budget stall.**

*What W9 already had* (beta.115–119, before this document's W numbering reached it):
- `FRACTADYNE_REF_ESCAPE_AT`, with the `instrument_truncated` exemption from the install derate.
- The soak's regime predicate (`RegimeAcc`), folded over every record, and its budget-stall
  tracking.
- The motion rung (`--zoomtest-location session`, taps and hold).
- The September field runs: both rungs reached the storm on the RX 6800 XT, and neither reached
  the failure. User, 2026-09-26: "the pricing reaction waits; the verifiability work ships."

*Rung 1* (`210cf282`, string continuations fixed in `9833d083`).
- **The soak's RED term.** It printed the field signature and passed regardless. Now eight or more
  slow frames with the frame budget never coming down is RED, on every soak (`STALL_RED_FRAMES`).
  The field loss ran 20 such frames. The still rung's seeded September runs ran 4: their budget
  came down at the first reading.
- **§7.9's other RED term is not adopted.** "rebase / sampled_px above 4 while chunk_needed ==
  false" does not separate the failure from health.
  - At the field view the healthy control (a normal reference) reads 2.7–9.1 on the RTX 3080 and
    up to 217 on the RX 6800 XT.
  - A healthy autodive read up to 4.89 (`dca59ac`).
  - The field loss itself was ~3–4 (25–33M rebases over 8.68M samples).
  - The density is reported (median, max with its frame, count over 4) and not judged. Its
    maximum is usually the coarse first frame, where every pixel rebases off the bootstrap
    reference 256 times and none escapes.
- **The view, anywhere.** `--soak-location FILE` (repo-anchored), and the crash view the app wrote
  on 2026-09-21 as a fixture, `validation/field/radeon-crash-2026-09-21.fdn`. The share package
  ships it (tested), and field agent v27 accepts `--soak-location`.
- **The ladder.** `Cmd::Instrumented(env, args)` re-invokes the binary with an instrument armed:
  instruments are read from the environment, so a rung cannot pass one as an argument. Two rungs
  differ only by the instrument (tested): `live/regime/escaped-ref-control` and
  `live/regime/escaped-ref-shallow` (`FRACTADYNE_REF_ESCAPE_AT=655`), each 120 s at the field
  window.
- **RTX 3080, through the supervisor:** both rungs PASS.
  - The control is not entered.
  - The armed rung is entered: 3,301 frames on the 655-sample reference, 33 storm readings up to
    16M rebases, 0 of 81 dispatches unchunked, no slow frame.
- **On the RX 6800 XT** (dev.23 = `d10ec466`, reverted in `a4b79826`; agent v27).
  - The control: not entered, one slow frame at a 4e8 budget, PASS.
  - The armed rung, **three runs running, all PASS and all ENTERED:** ~6,020 frames on the
    655-sample reference (ask 7,304), 32 storm readings up to 399M rebases, **0 of 85 dispatches
    unchunked**, the budget climbing to ~2.0e10 (never held at the bootstrap), no slow frame.
  - §7.9's exit criterion is met on the card that lost the device twice: a run that provably
    entered `bla_skip == 0` on a short escaped reference and survived, three runs running.
  - What changed since the field loss is the controller W2–W8 built: every storm dispatch is
    chunked, where the field's fatal one was not. A pass shows the app survives this cost shape; it
    does not show that the picker produces it.

*Two W9 items whose premise is stale:*
- **"`FRACTADYNE_BLA_DROP_FRAMES`, armed outside the mode-switch block."** `budget_mode` starts at
  the sentinel `u32::MAX`, so a view's first frame is itself a switch, and the instrument arms at
  session start. Measured: `suppressing BLA for 1000000 frame(s) after the 4294967295 → 0
  switch`. And at the field view no counter reading skipped through BLA even without it (0 of 43),
  so `bla_skip = 0` is the view's own state there. No change.
- **`FRACTADYNE_EXTRA_GPU_LOAD`.** §6.7 gives one reason for it: to enter the busy-queue regime
  before §5.1 deletes three vetoes. W2 judged those deletions unneeded and never made them (B5),
  so the instrument has nothing to precede. Deferred until a deletion is proposed.

*Per release, on the card that fails* (`344d4695`).
- Both batteries run the armed rung as step 09 (`regime`), declared to exit 0. Field agent v28
  reads the step.
- Checklist row 149 stays `planned`, and says why: the checklist cannot read a field battery's
  result.

*The other §7.9 rungs, each measured on the RTX 3080 before it joins the ladder (§7's P8).*
- **`motion-mode1`, added** (`a4a2a6b2`). CL-165 is the one device loss `--motiontest` ever saw,
  at Home → Settle in mode 1, never reproduced. §7.9 asks for a regime assertion, not a
  reproduction.
  - `--motiontest` folds the frame record over the whole run and counts view 0's motion frames in
    mode 1 (direct). None is a VACUOUS term.
  - RTX 3080: 111 such frames, PASS. The rung is `live/regime/motion-mode1`.
- **`crossover-hold`, not added.** `--soak-depth 28` settles at 2^92.4, in mode 0. A hold sits in
  one mode at any fixed depth, while the danger at the crossover is crossing it with a budget sized
  for the other mode. The Home glides cross it (`live/home/glide-from-depth`).
- **`auto-iter-deep`, not added.** `--autodive 40 --autodive-iter 0 --autodive-home 1` peaked at
  16.4 ms and was VACUOUS, as `--autodive`'s help predicts: the live path caps auto-iter frames
  too cheaply to reach the lethal band. A rung that is always VACUOUS fails every ladder run while
  testing nothing. Auto-iter at the field geometry is the escaped-reference rung, which does enter
  its regime.
- `queue-sat` waits on `EXTRA_GPU_LOAD` (above). `click-jump-deep` has no specification beyond its
  name.

*§5.8 (reference fitness): the wrap-count refusal, behind `REUSE_MAX_WRAPS` (default 0, off).*
- The design writes the refusal as "`!partial && ask > REUSE_MAX_WRAPS * orbit_len`". But a
  COMPLETE reference is either escaped or periodic, and a periodic one wraps by design: that is what
  makes it cheap. The test is on *escaped*, as `reuse_fit(ask, orbit_len, escaped, max_wraps)`.
- I first told the user the disk cache could not express *escaped* (its header has `partial`, not
  `escaped`) and offered a format change. **That was wrong:** `orbit_blob::encode` never writes a
  periodic orbit, so a complete orbit on disk IS an escaped one. The cache passes `!partial` to the
  same predicate, with no format change and no cache invalidation. Test
  `a_cached_complete_orbit_is_an_escaped_one` pins it: encode refuses a periodic orbit.
- One predicate for every path: the live reuse (`try_reuse_reference`, logging `reuse REFUSED`) and
  both disk lookups (`cache_fit`, shared by `orbit_cache_lookup` and `cache_best`, which says it
  chooses "as the build's own lookup would"). The cache's `Query::fits` now takes the whole header.
- On the field's numbers (655 against 4,627 = 7.06 wraps): refused at 7, kept at 8, kept when off.
- Not yet built: the fitness-ranked cache, install identity by fitness, and the per-frame install
  derate. The design says the refusal is shippable alone; the derate is not, without the tunable.
- **The first flip condition, measured** (RTX 3080, `--livetest tours/grand-tour.toml`, off and
  then `--set REUSE_MAX_WRAPS=7`): identical. 70 live builds, 32 lookahead and 120 in all, with 0
  refusals.
  - So the rebuild rate is within 10%. But the rule never acted: no escaped reference was reused
    past 7 wraps anywhere on the tour.
  - Fresh renders (goldens, `--bench-matrix`) build their own references, so they cannot change
    either.
  - What no harness produces is the field shape: an escaped orbit reused while auto-iter climbs.
    With `REF_ESCAPE_AT` armed, every install is truncated, so refuse → rebuild → truncate would
    loop: not a measurement.
- **The rule stays off.** It is behavior-neutral where measured and unexercised where it would
  act. §5.8 itself names the risk of switching it on alone: a refused reuse asks for a build, and
  install identity is still "longer wins", which can re-open the build-storm family (U55;
  CL-102, CL-127). Turning it on needs, first, a rung that produces the natural shape, and then
  install identity by fitness.

**2026-10-16 — The maintainer's own logs: a second GPU's frames in the window's provenance, a NaN
view caught and put back, and W10 measured** (`fix/worker-sinks`, off main `510c3796`).

Before building the rest, I read the logs of the maintainer's own sessions (the app's config
folder, read only: four rotated logs and `frames.jsonl` going back to 2026-09-25). They run what no
harness runs: a second graphics device (the same RTX 3080, "same card"), the autopilot with a dive
target of 2^16,609.6, and a randomly animated palette. Three findings came out of them.

*A second GPU's motion frames wrote into the window's W6 sinks* (`1c818810`).
- The session on main `9135c29` logged 78 `⚠PROVENANCE MISMATCH` lines in 7 minutes, where W6's
  exit criterion was 0.
- `MandelbrotParams::headless()` is the copy of a frame's params the second device renders from,
  through the window's own `prepare` (`gpu_worker::render_live`). It dropped the timing sinks but
  not the three W6 added (`iterate_prov`, `live_prov`, `ran_out`). So every pass the worker ran
  wrote its frame into `gpu_ran`, the window's record of the passes its own GPU ran, and into the
  provenance the window's readings carry.
- No gate saw it, because every harness keeps one GPU unless `--worker-gpu` is given.
- Reproduced with `--motiontest --worker-gpu same`: A7 RED, 21 of 309 readings named a frame where
  the GPU ran no pass, and 2 switches to wall-clock pricing. With the fix, three runs: 0 of 258,
  277 and 292, and no switch.
- The test `headless_drops_every_sink_the_params_carry` reads the struct's sink fields from the
  source and requires `headless()` to drop each. On the old code it was red, naming exactly the
  three.
- Still RED with the worker, and unchanged by the fix: A4, 22-28 walk restarts in the dive against
  2 without the worker. With the worker present but `WORKER_MOTION=0` it is 2 again. These are window
  pins that the worker's frames supersede, which L3 does by design (`PinStop::Superseded`). Whether
  that is waste on a same-card worker or A4 counting a deliberate stop as starvation is a design
  question for the multi-GPU work. It is left to the maintainer.

*A NaN view, caught the frame it appears and put back* (`view_guard`).
- `REFUSING to persist a non-finite zoom` was put in on 2026-08-18 to identify an unreproduced NaN
  view. It has fired in two of the maintainer's sessions, and nobody had read them:
  - beta.17 build 4336, 2026-10-04, at 711 s: 1,082 times.
  - build 4550, 2026-10-06, at 106 s: 902 times.
- Both were near 2^16,600 (the autopilot's dive target), and both came seconds after a frame that
  had waited 12-72 s for the window to present. The view then stayed at `mag 2^NaN` until the user
  moved elsewhere.
- The refusal fires when the session is SAVED. It names nothing about what made the NaN, and the
  frame record of those days is gone. Ruled out by the code:
  - a minimized window: no window-size change was logged, and `set_size` clamps to 1 px;
  - a long frame through the glide or the autopilot: both clamp dt to 0.1 s.
- `Viewport::is_usable` asks for a finite, positive scale and a finite center. `FractadyneApp::view_guard(stage)`
  runs it after the feature solves, after the autopilot, after navigation in both draw paths
  (before `build_params` reads the view), and at the end of the frame, where a passing view is
  saved.
  - The first check that fails logs `⚠UNUSABLE VIEW after <stage>`, with dt, the window, and the
    glide and the autopilot's goal, aim and speed.
  - It then puts back the last usable view and stops the motion that may carry the NaN.
- The instrument `FRACTADYNE_POISON_VIEW_AT=N` plants a NaN scale after the autopilot's step at
  frame N.
  - Measured: caught as `after the autopilot`, the view restored (2^104.99), no refusal from the
    autosave, and the motiontest's own verdict PASS.
  - logcheck's new `unusable-view` rule (max 0, not lifted by any instrument) fails the run.
  - It is the meta-gate's arm `motiontest/unusable-view`: control exit 0, sabotage RED for its
    reason.
- The cause is still open. The next field occurrence names its stage and inputs, and does not
  leave the user at a broken view.

*W10's exit criterion, measured* (a 14-minute session's log under 300 KB, accumulation under 5%).
- Measured on the maintainer's sessions, not a harness. Accumulation is off under every harness
  but the zoomtest's settle, so a harness reading 0% would be vacuous.
- The accumulation half was met: 0-6% across the sessions since beta.113, against the 65%
  baseline. The size half failed: busy sessions logged 300-1,450 KB per 14 minutes.
- The flood had moved: 70-86% of it was `[crumb] (fd-ref-live|fd-ref-lookahead) building
  reference` / `reference built`. While zooming at shallow depth the app builds four to eight
  escaped references a second (a few hundred samples against asks of 12-21k, 37-80 ms each), two
  lines apiece.
- `--recordtest`'s log-budget check could not see it. It judges its own run, which never zooms
  at shallow depth: a guard that checks only what its run exercises.
- The change:
  - A build smaller than 1e8 iterations x precision bits logs its pair at most once per 5 s per
    thread. The next start line printed says how many it held (`diag::build_crumb_start` /
    `build_crumb_done`; the pair stays a pair through a thread-local).
  - Larger builds always log both lines: the 2026-08-08 out-of-memory abort died inside
    `iter=10000000 prec=380`, and an abort leaves only the log.
  - Every crumb still sets the crash report's and the watchdog's breadcrumb.
  - With a second device, the per-sample `rendered on the worker GPU` lines, the template line
    and `the average holds all` are behind `FRACTADYNE_TRACE=accum`. Once the crumbs were gone,
    they were the accumulation share (12-17%).
  - `converged` is rate-limited like `begin`: an animated palette restarts and converges a run
    every second.
- Zoomtest A/B (100 octaves from 1x, two runs per arm, interleaved):
  - before: 62.0/62.2 KB and 490/494 crumb lines;
  - after: 20.3/21.4 KB and 82/84 crumb lines, the pairs 41/41 and 42/42, 187/181 builds held and
    counted.
  - Other categories unchanged.
- Replayed over the maintainer's beta.18/beta.19 sessions: 102-235 KB per 14 minutes,
  accumulation 0.9-4.8%. Both halves of the criterion are met.

*A4 with a second GPU, measured and decided* (`aef35aea`, `0e2a454f`, `3b54f9a1`).
- With a worker on the same card, A4 failed at 22-35 dive restarts. Measured (design/multi-gpu-live.md
  §9.1): they are window pins the worker's frames supersede by design, a few short passes each,
  at most ~0.25 s of GPU time a run. The larger loss is pins the zoom outruns (`Drift`), which a
  single GPU shows too (37 of ~100 pins) and A4 never counted.
- `WORKER_YIELD=1` (kept as an experiment, default 0) makes the window hold any recent worker
  frame. The worker delivered ~5% more frames, n = 3, with no change on screen.
- The maintainer's decision: A4 reports superseded restarts apart (`Perf::walk_restarts_superseded`)
  and gates the rest. Worker runs: gated 0/0/0, superseded 26-31; one GPU unchanged.
- The release checklist runs `--motiontest --worker-gpu same` (step 148). No other gate used a
  second device, which is how `1c818810`'s bug went unseen.
- Found while adding it: `checklist_coverage.py` searched only main.rs, cli.rs and harness.rs for
  run: flags. Step 32 (`--autodive-home`, parsed in `src/harness/modes.rs` since the test-code
  separation) read as a BROKEN CLAIM on main. It now reads `src/harness/` too.

*Two `--selftest` flakes seen this session, not fixed* (both are offers).
- The first `--selftest` of an exe at a new path can go red on logcheck's `possible-hang`. The
  same five pipeline-first-use checks run slow: the u-space BLA chunked export 0.7 -> 17-20 s,
  scattered-gather 0.2 -> 7-9 s, the custom-formula interpreter check 1.5 -> 8-11 s, and 164 s ->
  240-330 s in all. The pre-change guard build, copied to a never-run path, reproduced it: a
  cold driver shader cache, not the code. It happened in 3 of the 5 first runs, and in none of 4
  second runs. A release's first selftest of its fresh build can hit it.
- The twin-still check (`a still split across this device and a twin is bit-identical, both
  rendering`) flaked `tiles [12, 0]` again: the twin rendered none of the 12 tiles. That is its
  one-tile margin, first seen in W5.

*The two flakes' cause, fixed, and the driver cache made visible* (`f0cf44ea` and the next commit).
- The cause of both `--selftest` flakes was NVIDIA's Vulkan shader cache (`%LOCALAPPDATA%\NVIDIA\GLCache`),
  full at its 1 GB cap. 621 MB of it was written on 2026-10-16 by test runs from many exe paths;
  the driver keeps a set per path. My earlier "first selftest of an exe at a new path" was a
  symptom. The big iterate pipelines then missed on every run: the gather pipeline ~7.5 s each of
  6 times, a u-space BLA iterate pipeline up to 9.5 s, so `--selftest` took 386-450 s instead of 164 s.
- The selftest creates ~1,480 pipelines of ~18 shapes beside the custom formulas, because every
  export creates its own.
- `fractadyne_gpu::pipeline_compile` accounts every pipeline creation. The watchdog counts a
  finished compile as activity, and a compile in flight under 60 s is not a hang.
  `--recordtest`'s 13 s wedge is still caught. The twin-still check warms the twin first.
- Under the full cache: exit 0, 0 `possible hang`, twin tiles [9, 3].
- A `wgpu::PipelineCache` per device, which would compile each pipeline once per process, was tried
  and backed out. wgpu 24 has no device identity unique across instances, and `open_headless`
  makes an instance per device, so a same-card twin was handed the window's cache (wgpu-core
  panic). It needs the cache passed in by the device's owner, or one instance for every device:
  an offer.
- Detection, at the maintainer's request ("check the shader cache when full and inform the user").
  - The signal is the symptom, not a folder size: a repeat of a pipeline this process compiled
    before (same source, entry, constants, formats), taking 1 s or more, where a working cache
    answers in ~7 ms. Reported from the second such repeat.
  - The source is in the key, because each custom formula is a new shader that legitimately
    compiles slowly once.
  - The app logs `[fd-gpu] the graphics driver's shader cache is not keeping compiled shaders`
    once: per frame, and from `crate::exit`, because a harness can do all its work inside one
    frame. Outside a harness it shows the notice "Graphics driver not keeping shaders": on NVIDIA
    the folder with its size and the Shader Cache Size setting; on AMD, Reset Shader Cache.

*Negative control after the maintainer cleared GLCache and set its size to 10 GB* (2026-10-17).
- `--selftest`, empty cache, then warm:
  - cold: 288 s, 118.5 s compiling, longest 9.7 s;
  - warm: 182 s, 13.1 s compiling;
  - no `not keeping` line in either, 0 `possible hang`. The detection's negative control holds.
- But the cold run failed the twin-still check again, `tiles [12, 0]`, in a 556 ms split, so the
  warm-up of `f0cf44ea` was not the fix. With its pipelines compiled, the twin still lost a race:
  12 small tiles went to this device before the twin's `TileRenderer` was set up.
- The loss-hook arm already had the answer: a barrier, "a fast window device otherwise took every
  tile while the other was still building its pipelines" (PLUTO, 2026-10-08).
  `render_export_multi_with(.., together)` now applies it for the selftest's split checks too. A real
  export never waits for a slow device. The warm-up is gone.
- Twelve interleaved runs of `--selftest-filter worker`: with the barrier, twin tiles 3-5 of 12
  ([7, 5] to [9, 3]); without, 1-4 ([8, 4] to [11, 1]). That was the one-tile margin W5 recorded,
  and none flaked in those 12.

**2026-10-17 — §5.8: the precision contradiction, settled by measurement** (`feat/ref-fitness`).

§5.8 asked for this ("instrument the intermediate value before theorizing, and record the answer").
The tree said two things:
- `precomputed_matches` (`==`, not `>=`): a reference built at a different precision rounds to
  different df32 mantissas.
- `REF_PREC_HEADROOM`: building at a higher precision leaves the df32 samples byte-identical.

Measured by building the same reference at the depth's need, a fresh build's +128 bits, and +256,
and comparing df32 samples bit for bit:

| point | orbit | need / +128 / +256 |
|---|---|---|
| minibrot 9.3e78× (270 oct) | 100,001 samples, bounded | byte-identical at all three |
| minibrot 1.8e122× (414 oct) | 12,016 samples | byte-identical at all three |
| misiurewicz-4-1 (486 oct) | escapes | escapes at 1,416 / 1,721 / 2,033 samples; parts from sample 1,273 (need vs +128) and 1,583 (+128 vs +256) |

- An orbit on a repelling cycle carries its rounding error forward, growing it each period. Every
  128 bits kept misiurewicz-4-1 on its cycle ~310 iterations longer.
- Each build is a valid orbit to within its precision (per-step error 2^-p, 64 bits under the
  pixel), so the picture is right either way. But the bytes are not the same.
- Both comments were half right. `REF_PREC_HEADROOM`'s "byte-identical" is false for Misiurewicz
  views, and is corrected. `precomputed_matches`'s `==` stays.
- `precision_tail` (fractadyne-core) pins both halves.

What this changes in §5.8:
- **The reuse precision comparand stays `prec >= inp.precision`.** The design proposed raising it to
  `inp.precision + REF_PREC_HEADROOM`. A reused orbit with part of its headroom spent is still
  correct, and only escapes somewhat earlier, which rebasing handles. Raising the floor would force
  the rebuilds the headroom exists to avoid.
- **The maintainer's 2^16,600 spiral explained.** Its reference "escaped" at 174,514 samples against a
  2M ask at 16,810 bits (the cache hits of 2026-10-04/06): that is the precision limit of a
  Misiurewicz view, not the point's own escape. At ~10 iterations per bit there, covering the ask
  would need ~190k bits: far dearer than the rebases it saves.
- **Fitness ranking of the disk cache, deferred.** The maintainer's 11 cache hits all chose the
  longest escaped orbit among 368 of the same identity, and the log does not say whether a fitter
  one was admissible. Ranking by fitness now would be a guess; the hit line should first name the
  runner-up.

**2026-10-21 — The settle that kept working: a walk released on quick frames, and licenses that
assumed the cost and the pixels of the passes that earned them** (`fix/settle-lethal-band`).

The maintainer: "check the rendering of the current location. It seems to continue working after
settling for a while." A 2^704.7 view (auto-iterations at ~396,000, supersampled) at a 5120×2054
window, beta.19 build 5374, RTX 3080. The picture was right; the work after the settle was the
on-settle supersampling, 24 full re-renders at 4–6 s each (`accum_target`'s comment promised
~10–15 s). The maintainer's own log showed what else it was doing: 16 passes in flight past the
lethal band in 92 s (to 1,257 ms). A `--zoomtest` settle at the same view and window (the settle
tail, `FRACTADYNE_ZOOMTEST_SETTLE`) reproduced it and failed the run's own log check on three rules
(26 in-flight passes to 1,869 ms, 4–8 lethal frames, 15–19 budget-blind lines).

`framelog.py summarize` filed every slow episode under (d), the cost outside the timed pass. The
decoded record (every frame) showed why, four layers deep:

1. **A settled pass was released by a quick frame.** `decide_walk_price` priced the walk's one pass
   in flight at the wall it accumulated until a frame came back under `CHUNK_DRAIN_DT_MS` (100 ms),
   "proof the queue drained". It is not: the swap chain hides a pass's cost for two frames, and
   frames ran at ~10 ms while the passes queued — `full_inflight` read 4. The pins
   (`Perf::pin_inflight`) and the settle tiles (`SETTLE_SERIALIZE`) had each learned this; the walk
   had not. Fixed by `WALK_SERIALIZE`: released by its GPU completion, the tiles' signal
   (`view_reg_seq` / `view_done`), with the tiles' 3 s backstop.
2. **An octave band's license carried a cheap stretch's size into a dear one.** Band 10
   ([131k, 262k)) cost ~10 ms a pass up to ~220k and ~100× more past it, where the pixels begin to
   escape. Its license, doubled on the cheap front, sent a 32,585-iteration pass into the dear part;
   the lethal shed floored every band; the next supersampling sample re-earned it and did it again.
   A per-band memory of the worst cost was tried first and dropped: held to the dear part's cost,
   the cheap front crawled at 572 iterations a pass, 2.2× slower samples. Kept: `WALK_ONSET`, the
   ESCAPE ONSET as a boundary of its own (0.99 × the lowest escape the view's readings have seen,
   `walk_onset_start`), a pass stopping at it and past it carrying no more than that region's own
   license (`WalkLedger::onset_work`), opening at the floor and earned by its own prices. ⚠AT the
   escape: from 0.85 × it, the region held [188k, 221k), nearly free, its own license doubled there
   1,542 → 24,672, and a pass from 211,281 ran into the cliff for 1 s. The cost rose at the first
   escape itself: [204,279, 220,663) 12 ms, [220,663, 228,855) 508 ms, the escape at 221,354.
   ⚠And priced against HALF the target (`WALK_ONSET_TARGET_SHARE`): inside the region the cost per
   iteration still varies ~2× from stretch to stretch, and a license doubled at the full target's
   rule (a price under 200 ms) landed passes at 900–930 ms, about one a 22-sample run.
3. **A license in iterations earned where few pixels run.** The onset region runs on into the tail,
   where a few hundred thousand pixels still run and a cheap pass carries 20–30k iterations; in
   iterations, the tail's license opened the next sample's first dear pass at 20,608 over all 9.2M.
   So the onset license counts WORK (iterations × the pixels a pass is charged for), and every band
   license a settled pass earns remembers its pixels (`WalkLedger::band_px`) and is scaled down for
   a pass charged for more — inside band 11 the running pixels fall ~5×, and an end-of-band license
   ran 29,596 iterations at the band's start, 922 ms. Never scaled up.
4. **First contact.** A fresh view's onset is known only once pixels escape, which is the cliff
   itself. While none has been seen, an escaped reference's length stands in, at 0.85 of it (past
   it every pixel rebases; here the cliff sat at ~221k, 0.89 of the reference's end at 247,533); the
   region is unvisited then, so its cheap stretch is walked from the floor and reaches ~8k by the
   cliff. Once an escape is seen the stand-in steps aside, unless the reference ends first.

And the supersampling's length: `ACCUM_TIME_CAP_MS` (20 s) ends a run between samples once it
holds `ACCUM_MIN_SAMPLES` (4), at a folded sample (`accum_take_index`, `Perf::accum_goal`).
*(Fixed 2026-10-21, after the merge:)* with a worker GPU the cap can end the run in the frame that
counts one of the worker's samples, because the worker's fold asks for its next index right after.
The reset that stopped the worker also dropped that sample, attached to the frame's fold but not yet
folded, and the run ended a sample short of its count: "converged at 8 samples, but the average holds
7", in 3 of 7 runs at the view with `--worker-gpu same`. The picture was right, since the GPU weights
by its own count, but a finished sample was thrown away. `Perf::accum_cap` keeps the counted sample;
the unit test `the_time_cap_keeps_the_worker_sample_it_already_counted` fails without it. (Random runs
cannot show the fix: 12 more runs, old and new builds interleaved, never landed the cap on a worker
fold.)

Measured at the view and window (RTX 3080, the old rules as `--set WALK_SERIALIZE=0 --set
WALK_ONSET=0 --set ACCUM_TIME_CAP_MS=0` in the same binary; the final build three runs an arm):

| | old rules | stock | stock, no time cap |
|---|---|---|---|
| passes in flight past 900 ms | 26 / 26 (to 1,869 ms) | 0 / 0 / 0 | 0 / 0 / 0 |
| lethal-band frames | 4 / 6 | 0 / 0 / 0 | 0 / 0 / 0 |
| budget-blind lines | 15 / 16 | 0 / 0 / 0 | 0 / 0 / 0 |
| worst frame | 1,022 / 1,011 ms | 470 / 463 / 457 ms | 451 / 459 / 451 ms |
| supersampling | 22 samples in the 120 s tail | 5 samples, 20.6–20.7 s | 22 samples in the 120 s tail |
| the run's log check | FAIL / FAIL | PASS ×3 | PASS ×3 |

The battery row's own configuration (stock settings, a 2400×1300 window, a three-octave glide onto
the view) passed four runs of four, stock and uncapped, 8 samples under the cap. The intermediate
builds left a lesson each, kept in the notes above: the per-band worst cost (a crawl), the region
from 0.85 of the escape (a cheap stretch inside it), and the full target's rule inside it (a
pass at 900–930 ms about once a 22-sample run).


The battery has a row for it now (step 10, `settle`: `validation/field/settle-2p704-2026-10-20.fdn`
at a 2400×1300 window, expected exit 0). Recordings made before these inputs replay as recorded
(`walk_done: None` keeps the quick frame; the new fields are left out when empty); the fixtures do
not yet exercise the new branches (`fixture_coverage` has no terms for them).

**2026-10-21 — the view's center jumps and the palette steps while zooming (the maintainer's
report: "the frame center seems to jump slightly so it looks a bit like jitter. Also the palette
shifts non continuously").** The maintainer's session had a same-card worker GPU; their recent
zooms took 500–1,000 of its frames each, most into the hold. Two defects, each measured from what
the app drew rather than from screen captures (PrintWindow captures, 110 ms apart and
scale-fitted, were too noisy to settle a few pixels; they did show blurry, blocky and sharp
pictures alternating):

- *The center.* A frame rendered below display resolution and shown as it is (`res_scale < 1`, not
  reprojected) is colored with a box `aa_filter` = clamp(round(1/res), 2, 4) texels wide, and the
  box started at the pixel's own texel and ran right and down (`fs_color`), so the picture was drawn
  (taps − 1)/2 texels off. Held frames (box 1) are not. With the worker, 39 of 735 moving frames of
  a 16-octave glide at 2^103 (the maintainer's settings and window, `FRACTADYNE_RECORD_DECIDE`)
  were GPU 0's own quarter-resolution frames with a 4-texel box: each drawn 6 screen px off between
  held frames, and blurred over 16 px; without the worker 19, 0.7 to 15 px off. The box is centered
  now (a half-texel overhang takes one more texel each way at half weight; with no overhang it is
  the plain block, so supersampled and full-resolution frames are untouched). The selftest's
  `colour-box` checks hold a widened render equal to the centered average of the plain one, computed
  on the CPU: 0 to 6e-8 after, 0.42 to 0.54 before (and the old shader matched the corner-anchored
  box exactly). A worker supersampling sample takes the live `aa_filter` too, so its samples were
  half a pixel off the window's own and blurred the average: centered with the rest.
- *The palette.* A worker frame adopted into the hold was colored under a map built from its own
  raw escape range, and a held snapshot under its frozen one (U43), while live frames follow the
  gliding window, so the map was cut over whenever the picture changed source. The `palette` trace
  (new: each frame's map) gives the phase step of fixed escape values between frames: with the
  worker, 14–16 steps over 0.05 of a palette cycle per glide (to 0.12), every one a worker frame
  entering the hold; without it, one of 0.25–0.33 where a hold gave way to a live frame. Now the
  view's DRAWN window (`Perf::norm_drawn`, `drawn_norm_step`) glides to whatever window the picture
  on screen wants, at the live window's own pace, and then tracks it exactly (no lag added to a live
  view); a held picture's target stays frozen (U43 kept). Three runs an arm, old and new builds
  interleaved: with the worker 0 steps over 0.05 (largest 0.024–0.025); without it 0 in two runs.
  ⚠The third had one 0.22 step: "Normalize deep colors" switching OFF mid-glide (the aliasing test),
  a cut between the normalized and the classic map that no window can glide. It switches on once
  early in every glide and off again near the end in about half of the runs without the worker; a
  cross-fade there is the open half.

*Closed the same day (the maintainer: "work on those two open items").* (1) The KIND of map
changing — the normalization switching on or off (`live_norm_window` → `None`), or a normalized map
turning between linear and log (`norm_map_is_log`) — now DISSOLVES: `render::palette_fade_step`
starts a fade from the last frame's map whose weight falls from 1 to 0 over `PALETTE_FADE_S` (0.4 s;
a slow frame advances it at most 0.1 s), and the color pass (`ColorU::fade_*`, `PaletteFade`,
`coord_under`/`coord_fade`, `shade_aa`'s second footprint) shades each tap under both maps and mixes
them. The user's own coloring changing (`norm_user_sig`) snaps, as every color control does. Three
glides without the worker at the maintainer's settings: each had the switch to the normalized (log)
map before the glide and the switch back to classic near its end (frames 919–950), and every one is a
dissolve of 48–51 frames, where the old build cut in one frame (0.22–0.33 of a palette cycle). The
selftest's `palette-fade` check colors one iteration buffer three ways (map A, map B, A fading from
B at 1/4) and holds the third to 3/4 A + 1/4 B (6e-8; a shader ignoring the fade is off by up to
0.25). A uniform test now holds each `fade_*` field's offset in `ColorU` to the Rust struct's.
(2) The blur: the "quarter-resolution frames" were not shown frames at all. All 40 widened boxes of
the worker glide were PIN frames serving the HOLD (`display_hold`): the decision sized `aa_filter` for
the pin composing underneath at 1/4 or 1/8 resolution, and the color pass applied it to the held,
full-resolution picture — blurred for the pin's whole walk, sharp when it landed. U43's rule now
covers the box too: a hold snapshot keeps the box it was seen with (`Perf::shown_aa` → `hold_aa` at
`hold_copy`), a worker frame entering the hold or taken live is point-sampled like every held frame.
Two worker glides after: 21 and 27 held frames asked for a 4-texel box and were drawn with 1; no
moving frame drawn widened. (Without the worker, a handful of genuinely low-resolution frames, 0.1 to
0.71, are still shown live with their box — 18 in a glide; centered now, but at 0.1 still very soft.)
And a defect in the first half, fixed with it: the drawn window was hashed only into
`accum_norm_sig` (which names why a supersampling run ended), not `accum_color_sig` (which ends it),
so a run could begin while the drawn window still glided; both signatures now carry the drawn window
and the fade's weight. A moving palette (a dissolve, the drawn or the shown window gliding) now asks for the
next frame (`FractadyneApp::palette_moving`): each advances only when a frame is built. And the
uitest's screen steps wait for it as for the grid: the dissolve first made the minimap pan's capture
read 11.3 and 13.8 against its 9.5 gate (2 runs of 3; 0.0 before), a settled view's normalization
switch landing as the grid drained and the capture catching the blend.

*And the rest of it (the maintainer: "work on open items").* The worker-off "low-resolution frames
shown live" were not live either: all 18 were pin STARTS, whose frame the pin's commit point flips to
the hold after the present decision (so the decision recorded `display_hold: false`), and the
held-box rule above already covered them. What remained was the same mismatch through the FREEZE
verdict: 6 reprojected frames a glide drew the old picture under a 2- or 4-texel box sized for a
pass that never ran. And keeping a held picture's box through a whole zoom carried the still view's
gentle 2× box into every held frame of the glide (pins land by replacing the live texture, which no
live-shown frame records). So the rule is now the picture's: a picture shown again — held or
re-sampled — is point-sampled while the view moves, as reprojected frames always were by the
decision's own rule, and on a still view keeps the box it was seen with. Two glides at the
maintainer's settings, worker on and off: every moving held or reprojected frame drawn with box 1
(was 2 or 4 on 25–40 of them); still views unchanged (live box 2, holds their own).
The flaky selftest check "the split tile geometry costs what the full-screen pass does" (≤ 1.3) timed
three triangle passes, then three tile passes, and compared the medians: drift between the blocks
landed on one side (0.92–1.35 across eleven runs on an RTX 3080, main as often as a branch). It now
measures seven back-to-back pairs, the first of each pair alternating, and takes the median of their
ratios: eight runs read 1.02–1.17 (single pairs still 0.83–1.41: per-pass jitter, which the median
absorbs). The gate stands at 1.3.

**2026-10-21 — a Home glide from 2^248 loses the device: the series skip dropped mid-glide**
(`fix/zoomout-skip-flip`; the maintainer's crash-1792627197, build gc7d590e, nvlddmkm Event 153).
The frame record says it outright. An escaped reference of 298,416 samples carried a
298,404-iteration skip (the short-escaper series, `sa_short_escaper`); every pixel escaped ~70
iterations past it, readings priced 2e11 steps at 0.2–0.5 ms, and the budget re-climbed to its 3e11
ceiling in 1.5 s at the still view. The live readback decided the series per FRAME, from
`orbit_len × 2 < ref_build_iter`, and a moving frame's `ref_build_iter` is its ask, which a Home
glide lowers: frame 27939 (ask 490,875) dropped the skip that frame 27938 (592,562) kept, and went
out as one 1.545e11-step pass from iteration 0. The DEAD-MAN cut came a frame later; the reset
followed. A GPU-second of work before that frame is still unattributed (its readings never
returned); the same-card worker GPU is the suspect, and a crash report now names the worker's pass
in flight (`fractadyne_gpu::last_twin_pass`, the `worker  :` line).

Three changes. (1) `live_series`: the series a live frame applies is the reference's, decided from
the ask it was built for (`orbit_iter`, the `finish_reference` rule), not the frame's. A per-frame
check could only switch it off, and the series stays valid at any ask. (2) `series_collapse`: a
frame whose `series_share` (iterations from the skip to the reference's end, over the shader's
count) is more than twice the last real frame's plus 0.02 is treated as an arithmetic-mode switch:
budget unmeasured, pacer and moving scale reset, and the frame holds, because its dispatch was sized
on the old budget before this frame's reference install. (3) `sa_skip_rescue` fires at
`skip == count` too: `usable_sa_skip` refuses a skip that reaches the count, and the repro's first
moving frame (ask 298,406 against a 298,406 skip) went from zero unrescued. `shader_series` now
holds the count and skip rules once, for the dispatch and for the check.

Reproduction (`--zoomtest --zoomtest-home [REST] --zoomtest-quiet S`, a scratch config seeded with
copies of the maintainer's settings and orbit cache, which give the same 298,416-sample reference;
`TDR_STEPS_CEIL=2e9` so no pass could reach the band). The maintainer's exact state did not come
back: their boost of 10.63, built over a long session, put the moving ask at 696k, while every
cold or zoom-in start here climbed to 7.7 at most (ask ≤ 501k, under the 588,640 flip), and the
climb re-derives a boost set at the start (tried; not kept). What did come back: with the fix, a Home glide
from a settled 2^248 logged two collapses (the equal-ask frame, then the first moving reference built
without a series), each holding a frame and re-opening the budget at the bootstrap. The re-climb's
readings priced the from-zero regime's early bands at 6–28 ms per Gstep at 3021×1668. At that rate
the crash frame's pass was 1–4 s on its own.

*A series past its radius (2026-10-22).* `live_series` keeps a reference's series for the
reference's life, and a reference's series is computed for the view it was built at
(`sa_log2_max_dc`): a fast zoom out renders with it at views wider than its validity radius, as the
crash glide's frames already did before the fix (orbit 443's series, built at ~2^247, at ~2^225).
The truth there, computed apart (320-bit reference at the crash center, 35 pixels per view in
double perturbation, `truth_escape.py` in the session scratchpad): every pixel escapes within ~100
iterations of the reference at 2^247 down to 2^225 (2^230: 298,387–298,426; the skip was 298,404),
so those frames were colored ~20 iterations off, not garbage, and their cheap readings were honest
(the escape-fast regime is real at this location). It also leaves the second of GPU work before the
crash frame unexplained by it. Open: a validity check that drops the series once the view outgrows
its radius — safe now that a collapse re-measures the budget, a picture-correctness change rather
than a safety one.
