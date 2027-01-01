# Aitna subagent-authoring eval — findings

> How to run a round: see [`PROCESS.md`](PROCESS.md). This file is the LOG of what
> each round found; PROCESS.md is the procedure.

## Fix loop 2026-12-31 — `I-SEAT-TANGENT` on the `to:` side (AF-480): 2/2 fixed in one attempt

Two cold fixers got the cheatsheet, one program and the output of the checker. Neither could run a tool of the language.

| program | fixer | result | measured |
|---|---|---|---|
| `lamp_bracket`, a plate on a round post by `attach` | Haiku | the text of the message, copied. No guess | rim gap 12 mm before, 0 after |
| `tank_valve`, a hand wheel on a tank by a `spin` | Sonnet | a fixed foot, and the joint on it | the wheel stood 18 mm off the wall at its rim. The foot has gap 0, and the wheel is flat on it |

**Find (the message for a joint).** `by: <its flat face>` and "a flat face of the foot" did not say WHICH face or how to spell it. The
fixer took both selectors and the `@ center` from the cheatsheet. The message now has the two spellings.

## Round r45 — the one-seating-law + seat depth, cold: 3/4 valid, the flip and the depth law both validated blind

Four fresh briefs on the week's surface (bare-keyword mounting, kit fixing
faces, flush seats on curved hosts), four cold Sonnet authors, first round
against the post-flip cheatsheet.

| asset | valid | build+LOOK |
|---|---|---|
| `carousel_lamp` | ✅ | PASS — composed the WHOLE surface cold: bare-face kit ports at two nesting levels, `radial(count:4, radius:…, by:foot) on (cap …)`, and the mount+spin ladder (`spin head to:post_top by:foot`) |
| `turnstile` | ✅ | PASS — rotor authored at origin, `spin rotor to:post_top` bare; the ONE-SEATING-LAW mounted it exactly as the author assumed (pre-flip this was the buried-dish failure) |
| `gauge_pod` | ✅ | PASS geometrically — bare-face `back` port (no `@ center`: the r44b example fix changed cold behavior in one round), and the housing back measured sunk by EXACTLY the sagitta (0.42−√(0.42²−0.07²)=0.0059) — the depth law verified blind. Two finish warnings = the round's real find, below |
| `winch_drum` | ❌ E-DOF | a CORRECT refusal (Surface attach target with no `at:`); archived in `eval-rounds/r45/` |

**The flip's validation is the headline**: two authors relied on bare-joint
mounting unprompted and both got exactly what they expected. The r44 radar
failure class is extinct one round after the law changed.

**Finds:**
1. **(implementation) Instance finish propagation is partial at the APPLY
   layer.** The manifest carries namespaced targets correctly (probed:
   `g__body`, `g__needle` both present), but gauge_pod's build skips
   `finish housing_body` (un-namespaced name at apply time) and mispoints
   `finish needle` ("not a part") — the gap is specific to surface-handle
   finishes and jointed parts inside an instance. Fix slice queued (waits on
   render.py being free).
2. **(diagnostic) E-DOF's steer** on a Surface attach target could name the
   centre spelling (`at:(0.5, 0.5)`, or `@ center` on the target) — the winch
   author wanted the face centre and had no spelled path to it.
3. **(docs, from guessing notes)** cap-vs-planar preference on round solids;
   "a horizontal axis above a measured face centroid" has no worked idiom;
   whether the sagitta seat requires the unsampled `to:<Surface> at:` form
   (it does — `I-SEAT-TANGENT` polices the projected form) deserves one
   confirming line beside the mount example.

## Round r44 — the seating family (first round in the aitna repo): 0/5 valid from ONE reference defect; the machinery itself scores 3/5 discovered cold

First round after the harness port (the forge snapshot retired; this repo's
`spec/aitna_cheatsheet.md` is the surface, `python3 -m aitna.eval.evaluate` the
scorer). Surface under test: declared mount faces, flush seating on curved
hosts (the step-5 depth law), a reusable unit mounted by its own pad, motion
centred on a face. Five briefs, five cold Sonnet authors.

| asset | surface | valid | build+LOOK (after `--`→`#` diagnosis) |
|---|---|---|---|
| `tank_ports` | seat-by-face on a cylinder | ❌ E-PARSE | covers on the wall, but TANGENT — rim gap = the exact sagitta (0.0171); the author's `by:(… @ center)` collapsed the face to a Frame |
| `buoy_cleats` | ring of parts on a curved wall | ❌ E-PARSE | cleats placed by hand-computed radius (bare `radial`); charted mounting not discovered; orientation guessed |
| `sensor_mast` | designated pad, cross-instance mount | ❌ E-PARSE | NEAR-PERFECT: pad port + `to:(cylindrical on spar) at:(u,v) by:pad` + `roll:` quarter-turn (verified by measure: pod sections swap 0.06×0.05→0.05×0.06); tangent seat via the same `@ center` slip |
| `dive_helmet` | flush rivets on a sphere | ❌ E-PARSE | rivets DROPPED loudly at eval — `spherical on (sphere ∖ …)`: a boolean host is not charted; correct refusal, documented only under `cylindrical` |
| `radar_turret` | joint centred on a face | ❌ E-PARSE | dish assembly BURIED inside its cabinet: the author assumed `spin X to:(top @ center)` mounts X; a joint only pivots |

**Headline (F1, fixed `9762a4e`): the cheatsheet taught the PRE-freeze comment
marker.** Line ~1688 declared `-- …` "the only comment form" (~140 usages);
post-freeze only `#` lexes. 5/5 authors wrote `--`; 5/5 E-PARSEd. With comments
converted, 4/5 were immediately checker-valid. The score measured the
reference, which is the eval working as designed.

**F2 (fixed `9762a4e`): `parse_any` masked every real error.** On
double-rejection it propagated the PRE-freeze parser's message — nonsense
("unexpected 'on'") pointing at valid post-freeze code. Now: furthest-progress
message wins, legacy exception type kept.

**F3 (fixed `1f734ca`, the round's new-surface find): `by:(<face> @ center)`
silently zeroes the depth law.** 2 of 3 seat authors projected their `by:`
port; a Frame carries no face (Part B), so the seat is tangent and the measured
rim gap equals the sagitta the brief asked to remove. The behavior is ratified
and correct; the SILENCE was the defect → `I-SEAT-TANGENT` (improve tier, both
front ends). Discovered en route: `# aitna-ignore` was never scanned
(`scan_suppressions` was `--`-only) — post-freeze source had NO working
suppression spelling; fixed in the same commit.

**F4 (fixed `9762a4e`): a joint does not move its part.** `attach` mates
(origin-at-frame without `by:`); a joint's bare `to:` only sets the pivot
(`_pose_anchor`, evaluator.py). The radar author assumed otherwise and the
dish stayed inside the cabinet (measured z ≤ 0.631 vs the 0.85 top). The
asymmetry is now stated loudly in the cheatsheet's joint section; whether it
is a design oversight is filed as an open question in the seating plan.

**F5 (fixed `9762a4e`): seven one-line confirmations** from the authors'
guessing notes, each verified against source before writing: infix booleans do
not continue across a newline (`|>` does); `at:(u,v)` is chart-fraction space;
zero-arg `fn` is legal; `spherical` chart u=angle / v=polar 0→1 north→south;
bare `radial` basis +X=outward +Y=tangential +Z=axis; boolean hosts are not
chartable for ANY curved selector (was documented only under `cylindrical`);
`linear(count:N)` on a periodic chart fills 0..1 endpoint-exclusive.

**Harness adaptations (this round found them):** invalid round artifacts now
live in `eval-rounds/<rN>/` at the repo ROOT — `grammar_freeze/oracle.py`
treats every `aitna/**/*.aitna` as must-parse corpus, so tagged-invalid
programs cannot stay in `aitna/eval/programs/`. And a brief's asset name MUST
NOT collide with an existing program: r44's `sensor_mast` overwrote the
committed r30 asset of the same name (restored from HEAD; the authored file
kept as `eval-rounds/r44/sensor_mast_r44.aitna`).

**Re-run r44b (fresh cold authors, fixed cheatsheet): 0/5 → 4/5 valid; 4/4 of
the valid assets build AND look correct.** All five wrote `#` comments (F1
closed on first contact). The four passes, verified by render + measure:
`buoy_cleats` discovered the FULL stamping surface cold
(`linear(count:6, by:foot) on (cylindrical on float @ (0..1, 0.5..0.5))` — the
r44a author had hand-computed a radius); `radar_turret` mounted its dish with
`joint … to:(cab_top @ center) by:foot` (F4's statement steering: the author
knew a bare joint would not move the part); `dive_helmet` routed AROUND the
boolean-host limitation by charting the pristine `let` sphere (the generalized
F5 warning working), rivets verified banded at the crown by measure;
`sensor_boom` seated two pods at distinct (u, v) with the `roll:` quarter turn.
The one fail is a CORRECT refusal: `tank_ports` attached one `let` body three
times, `E-RESEAT` ×2 (archived in `eval-rounds/r44b/`).

**What r44b surfaced in turn (fixes follow-on):**
- **The `@ center` port reflex is systematic — and the cheatsheet taught it.**
  4/5 r44b authors projected their seating port. Root cause found: the worked
  examples at the attach idiom and BOTH kit-pattern anchors spelled
  `… @ center` (they predate the depth law, when a Surface-valued anchor did
  not exist). Fixed: the examples keep the face, and a "do not project a
  seating `by:`" rule sits beside them.
- `I-SEAT-TANGENT` precision, both measured live: the attach arm missed a
  PROJECTED target (`to:(wall @ (u,v))`, sensor_boom — tangent and silent),
  and fired as pure noise on a PLANAR target (radar_turret's correct
  joint-mount idiom). Widening + planar exclusion follow.
- `E-RESEAT`'s steer is right but stops short of the N-copies intent — it
  should point at the stamping family.

## Round r40 — sliding mounts + multi-DOF mount stacks: 4/4 discover the blocks, one real language footgun found (E-CALL)

The validation round for the creak-2 close-out: does the new cheatsheet surface
(Axis×Axis sliding-mount block + multi-DOF mount block) reach cold authors?
Four fresh briefs — coaxial slide, face-riding drawer, slide×spin stack,
spin×tilt stack — naming NO construct.

| asset | surface | valid | build+LOOK |
|---|---|---|---|
| `hydraulic_ram` | coaxial slide mount (piston class) | ✅ | ✅ rod runs true in the bore, param-derived axis rides a resize; stroke domain 0..1 over-extends past the mouth at full stroke (authoring choice, noted) |
| `parts_drawer` | face-riding slide mount (drawer class) | ✅→❌ | ❌→✅ chest carcass SILENTLY DROPPED (the E-CALL footgun, below); v2 after the fix-loop builds correct — chest + flush drawer |
| `beam_scanner` | slide mount × stacked spin (the dolly class) | ✅ | ✅ unit hangs under the beam by its clamp line, glides + aims, track derived from beam_length |
| `watch_post` | spin×tilt mount stack (pan-tilt class) | ✅ | ✅ head seated on the measured post top, swivels + nods, "almost verbatim" from the block per the author |

**Headline: both new blocks are discoverable cold — every author reached the
intended spelling and three cited the worked examples directly.** The
Axis-pair mate, the unit-owned glide line, ratio-of-track DOFs, and the
stacked `on`-joint all arrived unprompted.

**The real find (F1, generalized fix shipped): unspaced subtraction after an
identifier is a juxtaposed CALL.** `parts_drawer`'s carcass used
`height-wall`, which parses as `height (-wall)` — a call on a param. The
checker's user-binding fallthrough silently typed it (returning the binding's
type) while eval always drops such a part (`unsupported head 'height'`) — a
guaranteed-divergence branch, and the chest vanished from an otherwise-clean
build. Fix: **E-CALL** (HARD) — a non-callable binding applied to POSITIONAL
arguments errors, with the exact steer ("`height-x` reads as `height (-x)`;
space it: `height - x`"). Named-only forms stay legal (the selector-clause
idiom `faces from notch axis:(0,0,1)` nests its filter arg under the name —
found by the suite on the first, too-wide cut of the gate). NEG test added;
corpus swept: only parts_drawer flips.

**Fix-loop (the lint-guidance protocol): PASS.** A cold one-shot fixer given
the cheatsheet + flagged program + verbatim E-CALL output applied exactly the
one-token fix, correctly generalized "identifier-glued vs digit-glued `-`"
across the file, and judged the text actionable. `parts_drawer_v2` builds and
looks right (chest + flush drawer, riggable pull).

**Doc clarifications folded (from the guessing notes):**
- the sliding-mount block now states BOTH sides of the mate are Axis ports and
  that each line's MIDPOINT is its seat point (the drawer author — and the
  orchestrator — both first assumed segment-start origins).
- noted, no change: `@ axis` on boolean solids (hydraulic author chose the
  computed-segment form — fine); a vertical anchor segment's z-span being
  irrelevant to a pan pivot (true, follows from pivot=midpoint).

Corpus: hydraulic_ram, beam_scanner, watch_post, parts_drawer_v2 positive;
parts_drawer kept as the E-CALL exemplar (INVALID, tagged by its code).

## Round r39 — the kit pattern (r38 relay_mast_kit follow-up): 4/4 valid, 4/4 build+LOOK correct, the fix closes the loop

r38's one hard failure was `relay_mast_kit`: a cold author composing two units
reached for `cap on <instance>` — the right *instinct* (measure the mount off built
geometry so a resize rides) spelled at the wrong level (selectors chart raw solids;
an instance's interface is its ports). The generalized fix was the F1 error steer
plus a **worked kit example** in the cheatsheet's assembly section (`pedestal` /
`antenna_head` / `relay_mast`: measure the anchor INSIDE the unit that owns the
geometry, mate instance ports in the kit). This round tests whether that example
makes the pattern discoverable cold. Four fresh briefs, all two-plus-unit
compositions with a resize-must-ride requirement, naming NO construct.

| asset | surface | valid | build+LOOK |
|---|---|---|---|
| `water_tower_kit` | the exact r38 failure class, fresh asset | ✅ | ✅ tank flush on the deck; rebuilt at trestle_height 2.4→3.8 — the tank rides |
| `stacked_silo_kit` | THREE-unit chain (middle resize carries the top) | ✅ | ✅ flush stack; roof chains onto the bound middle instance's port |
| `crane_cab_pillar` | kit × joint-as-mount (whole unit spins on a resizable pillar) | ✅ | ✅ cab+boom+counterweight sweep as one piece about the pillar top; pillar still |
| `cabinet_lamp_unit` | side-wall seat, resize keeps the lamp on the wall | ✅ | ✅ lamp flush on the +X wall, pointing outward — via an UNSAMPLED-Surface anchor sampled at the kit site |

**Headline: the kit pattern is discoverable cold — 4/4, and every author cited it.**
All four declared measured anchors (`(cap on body at:end) @ center` and friends)
inside their units and composed by ports; nobody reached for a selector-on-instance
or a hand-computed height. Three authors named the worked example as their template.
Two went BEYOND it unprompted: the silo author chained three tiers through a bound
instance's port, and the cabinet author exposed a whole wall as an unsampled-Surface
anchor and sampled it at the composition site (`to:(cab.side_wall @ (0.5, v))`) — an
idiom the cheatsheet never showed, inferred from the type note, and it works.

**Generalized fixes from the guessing notes (all cheatsheet, no code changed):**
- **Joint-`by:` DOF disambiguated** — "pivot = the port origin, axis = its outward
  normal" never said WHICH port. Verified in the evaluator (the annotation reads
  `st.to`): pivot/axis come from the TARGET port; the text now says so (and notes
  the mated origins coincide, so the pivot is where both ports sit).
- **Bind-then-chain legitimized** — the "bind the instance when…" list now includes
  the next unit in a stack mating onto ITS port, with the three-tier spelling
  (`attach mid to:base.top by:bottom` … `attach roof to:mid.top by:underside`).
  The silo author inferred it correctly but flagged it as a guess.
- **Unsampled-Surface anchors documented** — the kit block now shows exposing a
  REGION as a port (`anchor side_wall = planar on body normal:(1,0,0)`, sampled at
  the kit site) since the cabinet author proved it works but had to infer legality.
- **Selector-on-a-seated-part guaranteed in print** — the water-tower author avoided
  charting a part that an `attach` statement had seated (the cheatsheet only promised
  re-sampling after `|>` pipes) and hand-rolled a `|> move (frame)` workaround.
  Probed: the selector DOES chart the seated geometry (marker lands on the seated
  deck's top; stepped-pylon v2 already matrix-pins this). The "just works" line now
  covers attach-seated parts too.

Corpus: all four kept as positive examples. No code, checker, or evaluator changes
this round — the surface held; only the cheatsheet grew.

## Round r38 — composition-by-ports + full mount/attach/anchor/joint regression: 8/8 discover the surface, 6/8 checker-valid on the shot, 3 generalized fixes

The big regression round after the anchor-composition work (mate law, bare `by:`,
joint-as-mount, Axis sort, anonymous instances, imports). Briefs spanned the WHOLE
ladder — static port mates, a rotating whole-unit mount, same-design-two-sizes
instances, mirrored legs, drawer slides, a measured-axis valve wheel, an inner-bore
ring, a curved travel — naming NO construct.

| asset | surface | valid | build+LOOK |
|---|---|---|---|
| `relay_mast_kit` | port mate across two units | ❌ E-SORT/E-CAP | author reached for `cap on <INSTANCE>` — selectors don't reach inside instances (F1) |
| `harbor_searchlight` | spin-mount a whole unit on a wall | ✅ | ✅ after F2 — flush on the wall face, RH about its normal (was a checker↔eval DIVERGENCE: bare shape-Name subject silently dropped) |
| `twin_pod_hauler` | one design, two sizes, two walls | ✅ | ✅ both pods flush (top + side); pod paint lost to F3 (single-part instance flattens) |
| `kneeling_walker` | mirrored legs, same-way knees | ✅ | ✅ both knees kneel the same way (pseudovector law, cold) |
| `archive_drawers` | independent slides + attached handles | ✅ | ✅ textbook cabinet; handles ride their drawers |
| `pipe_gate_valve` | spin about a measured stem axis | ✅ | ❌ wheel authored at origin, expected the joint to PLACE it — buried in the pipe (F4) |
| `bore_lamp_ring` | facing:inward wall ring | ✅ | ✅ lamps inside the bore, outer wall clean |
| `gondola_line` | travel along a sagging catmull | ✅ | ✅ cabin rides the cable at mid-sag |

**Headline: the new composition surface is discoverable COLD.** Bare `by:foot` mates,
a whole-unit `spin … by:` wall mount, `mirror of { leg(...) }` with knee coupling, and
travel-on-catmull were all reached unprompted from the cheatsheet. The kneeling_walker
author even cited the mirror-twins guarantee as the reason no hand-negation was needed.

**Generalized fixes shipped from the failures (never asset patches):**
- **F1** `cap`/selector on a sub-shape INSTANCE now errors with the ports steer
  (checker E-SORT + chart E-CAP: "an instance is mounted/measured by its PORTS —
  declare `anchor top = …` and use `to:<part>.top`"), plus a cheatsheet line.
- **F2** a bare SHAPE-NAME subject (`spin searchlight_head … by:foot` — the natural
  no-args anonymous spelling) now mints an implicit instance exactly like the Call
  form (shared identity helper takes the shape table; members still shadow shapes).
  Before: checker-clean, eval silently dropped the whole unit.
- **F3** the finish-into-instance miss now steers: "a single-part instance flattens
  to one solid — finish the instance name itself".
- **F4** new **B-SEAT** build advisory: a hinge whose UNSEATED subject pivots about
  an anchor outside its own bounds — "joints ANNOTATE placement; mount it (`by:`) or
  author the part at its pivot". Fires exactly on the valve trap, silent on cranks
  authored in place.
- (bonus, from the searchlight) **seat-lift corruption fixed**: joint-OWNED meshes
  are articulated for `apply_seat_lift` — a matrix_world write on an empty-parented
  mesh before depsgraph update resolved against the STALE parent matrix and shifted
  the mesh by exactly the pivot.

## Round r37 — enumerated `of [list]` cycle + the `with`→`of` migration: 3/3 cycle discovered cold, 0 `with {` regressions, 4/4 build-correct

Validated the two author-facing changes shipped this session: (1) the enumerated
**`of [a, b]` cycle** for layout combinators (mixed-KIND marks + seat cycling +
`place` cycling), and (2) the **`with { … }` → `of { … }`** unification (the body is
now always `of`). Briefs described the ASSET, named NO construct (no
grid/linear/of/cycle/index).

| asset | surface | valid | build+LOOK |
|---|---|---|---|
| `indicator_strip` | mixed-kind MARK cycle | ✅ | ✅ 8 lamps alternate round/square, evenly spaced, raised — `linear … on top of [disc, quad]` + `emboss` |
| `fastener_rail` | SEAT cycle (linear) | ✅ | ✅ ~10 fasteners alternate tall bolt / flat rivet on the rail — `linear … on rail of [bolt, rivet]` |
| `alternating_cog_ring` | SEAT cycle (`place` on a ring) | ✅ | ✅ 12 teeth alternate tall cone / short stub around the rim — `place (ring …) of [tall, short]` |
| `stepped_pylon` | per-index body (migration) | ✅ | ✅ clean 6-block taper — hand-unrolled tiers |

**Headline: the `of [list]` cycle is discovered COLD.** All three briefs whose natural
construction is "alternate two kinds" reached for `of [a, b]` unprompted — as a
distributed mark (`of [disc, quad]`), a linear seat bank (`of [bolt, rivet]`), and a
`place`-over-a-ring seat cycle (`of [tall, short]`). None used the retired
`with { i -> [a,b][mod i] }` escape hatch. All four build and render correct (looked
at each PNG: alternation, spacing, orientation all right).

**The `with`→`of` migration is clean.** No author reached for a `with { }` body block;
the migrated cheatsheet leads cold authors to `of { … }` (or, for `stepped_pylon`, a
hand-unroll). Zero migration regressions.

**Discoverability note (not a gap):** `stepped_pylon`'s cumulative taper (each tier's z
depends on the sum below) was hand-unrolled rather than expressed as a per-index
replicator — reasonable, since a bare index doesn't give a running sum cleanly. Left as
corpus data.

**Generalized fix (from the authors' guessing-notes):** one author hesitated over
`let r: Distance` (capitalized, §bindings) vs `param … distance` (lowercase, worked
examples). Both parse — sort names are case-insensitive — but the cheatsheet never said
so. Added a one-line note to the bindings legend. (Two softer notes — which world axis a
box top-face chart-`u` runs along, and that `linear` centers by default like `grid` —
rendered correct in practice, left as observations.)

**Bonus (pre-existing crash found + fixed):** verifying the case-insensitivity claim
surfaced an unrelated latent bug — a file whose FIRST shape has a part that calls a local
`fn` (`x = shape { part p = mk() }`) crashed the checker with `AttributeError: '_sd'`
(`_rig_interface` runs before `check_shape` sets `self._sd`, and `_lookup_local_fn`
reads it). Present in the pre-session code (`d8bf453`), not a regression. Fixed by
initializing `self._sd = None` in `Checker.__init__`; regression POS added.

## Round r36 — mounting uniformity: layout-first distributed marks (`<layout> on <face> of/with {profile}`): 2/2 discovered, one doc clarification

Targeted eval of the MOUNTING_UNIFORMITY_PLAN §4 surface: distribution written LAYOUT-first,
uniform with mounting parts. Briefs described the ASSET (a field of raised rivets; a row of
studs that GROW along the row) and named NO construct (no grid/linear/emboss/mark/distribute).
Question: do cold authors reach for `<layout> on <face> of/with { profile }` for both a uniform
field and a per-copy VARIED one?

**Result: 2/2 discovered the form cleanly, both valid, both Blender-build correct** (emboss
fused the marks into one solid; raised z confirms the field distributed).
- `rivet_field_panel` (uniform) — `grid rows:2 cols:5 spread:(…) on plate_top of { disc r }`
  → `emboss` → one `finish plate`. Verbatim from the cheatsheet's distributed-mark idiom.
- `tapered_stud_strip` (per-index) — `linear count:6 offset:0.18 on top with { i: index ->
  disc (0.022 + 0.012*i) }` → `emboss`. Discovered the `with { i: index -> … }` closure and
  the per-copy size ramp unprompted.

One doc finding (fixed): both authors were unsure of the SPACING-keyword conventions on a
layout mark — the `spread:(su,sv)` axis order (author 1) and `linear` `offset:` vs `gap:`
(author 2). Root cause: the marks section didn't restate that the spacing keywords are
identical to mounting parts. Fixed with a one-line cheatsheet clarification (`gap:`/`offset:`
= metric, `spread:` = normalized ratio; `grid` cols→u, rows→v; `linear` walks u). No
capability or discoverability gap — the form itself is discovered cold.

**r36b — completing the coverage (RING layout + auto-orientation).** The first two briefs only
exercised `grid`/`linear` on flat hosts; the `ring`-layout + θ-orientation path (§9 step 3) had
no cold-author probe, and the CYLINDER-WALL relief-conform path had no geo test. Both completed:
- `gauge_tick_dial` (a clock-face of twelve radial tick-marks): the author reached for `ring
  count:12 … on top of { quad }` + `engrave` cold and TRUSTED the marks to point outward — the
  build confirms they radiate correctly (θ from the layout orients each quad's `w`-axis radially).
  3/3 discovered across the three briefs, all valid, all render to intent.
- Doc finding (fixed): the author asked which `quad w h` axis the ring points radially — the
  cheatsheet showed the tabs example but never stated it. Added a one-line rule (`w`→radial,
  `h`→tangential on a ring/radial).
- Geo coverage: added a cylinder-wall distributed-mark case (`grid … on (cylindrical on drum)
  of { quad }` + emboss) to `test_distributed_marks` — asserts the studs conform (radial lift
  push the wall radius out around the WHOLE circumference), the path the flat cases never hit.
KNOWN GAP (not a regression): a ring of DIFFERENT per-copy IMAGES ("sponsor logos", plan §4/§12.3)
stays out of v1 — a distributed mark takes ONE finish, so per-mark images need the deferred
per-copy-material path; the buildable per-copy variation (size, kind-uniform) is covered.

## Round r37 — image reuse & inline declaration (does the cheatsheet make the patterns clear?): 3/3 discovered both, no fix needed

Targeted eval of the cheatsheet edits shipped with inline base64 images (`image:"data:…"`)
and String-`let` hoisting/reuse. Briefs described the ASSET + a sharing constraint (ONE
self-contained file / the SAME icon repeated / a SHARED asset file) and handed the author
the raw image data (a real 32×32 warning-icon PNG data URI) or a path — never naming
String/let/`data:`/`image:`. Question: do authors DISCOVER (a) the inline data URI, (b)
declaring an image ONCE and reusing it, (c) the external-path-vs-inline choice?

**Result: 3/3 discovered every target pattern, all valid, all render structurally correct —
and each author explicitly cited the cheatsheet guidance.** No fix needed; the round
confirms the edits are sufficient for cold discovery.
- `warning_placard` (inline, self-contained) — hoisted the blob into `let icon_data:
  String = "data:image/png;base64,…"` and referenced it by name on a flush decal, citing
  the cheatsheet's "keep big encoded blobs in one place." Renders the warning triangle.
- `hazard_rail` (reuse ×4) — `let hazard_icon: String` → `let … : Texture = texture
  image:hazard_icon` → the SAME texture value finished on FOUR marks (not the blob pasted
  4×). The cleanest reuse demo. Four evenly-spaced marks render (icon subtle only because
  the author chose a yellow icon on a yellow rail — a colour choice, not a defect).
- `crate_double_label` (shared path) — `let cargo_label: Texture = texture
  image:"labels/cargo.png"` referenced on both faces; correctly chose the EXTERNAL path for
  a shared asset (not inline). Structurally exact (label reads grey only because the shared
  file isn't present in the eval tree — by design).

Two findings, BOTH orthogonal to the image patterns (pre-existing, logged not fixed):
1. **No mark-distribution combinator** (hazard_rail author): marks can't be placed by a
   `linear`/`grid`-style distribution the way real parts can — the author wanted "4 evenly
   spaced icons" in one statement and had to write four explicit `surface`/`finish` pairs
   with hand-computed fractions. A genuine language gap (mark placement doesn't compose with
   the distribution combinators) — a candidate feature, not a cheatsheet fix.
2. **Arithmetic kind-flow under-documented** (`distance * ratio` stays a distance — author 1;
   a capitalized `Distance` let-annotation — author 3): the cheatsheet shows kind-flow only
   in the joint-DOF context, not generally for a plain `let`. Both authors guessed correctly
   (valid), so low-stakes — a clarity item for a future round, unrelated to images.

Corpus kept: warning_placard, hazard_rail, crate_double_label.

## Round r36 — flush painted decals (finish on an un-raised mark, plan step 4b/A): 3/3 authored valid & render-correct; 1 cheatsheet polish

Eval of the new **flush painted decal** (a `finish <mark> with:m` on an UN-RAISED charted
mark → the mark's footprint alpha-masked onto the host face, zero geometry; charted-elements
step 4b, design A). Briefs described a PAINTED marking and stressed *flush / no relief*,
never naming finish/mark/decal/emboss — the contrast with r34 (where marks were physically
raised/recessed). Three assets: `warning_roundel` (solid disc on a flat plate),
`reactor_drum_label` (a quad patch on a CYLINDER wall), `bullseye_target` (a ring + centre
dot — the STACKING case).

**Result: 3/3 discovered the flush decal from the cheatsheet alone, 3/3 render to intent.**
- `warning_roundel` — `surface roundel = disc r on (planar on plate) @ center` + a bare
  `finish` (never embossed). Rendered exactly: flush red circle on dark steel. The author
  explicitly cited the cheatsheet's "un-raised mark's finish = flush decal, no geometry" line.
- `reactor_drum_label` — a `quad w h on (cylindrical on body)` patch, `finish`ed. Rendered
  correctly: the label wraps the curved wall, flush, caps bare. Confirms the developed
  (arc-length) cylinder-wall path is discoverable AND correct.
- `bullseye_target` — TWO discs (outer ring + smaller centre dot) on the same face,
  `finish`ed in source order → the dot composites over the ring's centre, leaving an
  annulus. The author independently derived the STACK from the cheatsheet's "stacked decals
  layer in source order" line. **Renders correct** — the decals paint the ring+dot exactly;
  the author's `rotx (pi/2)` merely turned the painted face away from the default render
  camera (a standalone-framing choice, not a defect: painting the opposite cap different
  colours confirmed the finish TRACKS the rotation, per the cheatsheet's own promise, and a
  `rotx (-pi/2)` render shows the full bullseye). A useful datum that the rotation-tracking
  claim holds for finish/decals, not just mounting.

**Generalized fix (1):** authors 1 & 2 BOTH flagged that `@ center` on a mark appears only
as an inline comment (`@ (u%,v%) … @ center = the middle`), never a standalone worked line —
both guessed it (correctly) but wanted a confirming example. Added `surface tag = disc 0.12
on top @ center` to the flush-decal cheatsheet snippet. (A `distance` vs `length` param-kind
ambiguity was also noted — pre-existing, orthogonal to this round, left for a future pass.)

No engine bug. The decal feature is validated cold — the cheatsheet §3.9 flush-decal edits
shipped with the feature are sufficient for first-shot discovery on flat, cylinder-wall, and
stacked cases. Assets kept as corpus (warning_roundel, reactor_drum_label, bullseye_target).

## Round r35 — textured surfaces (uv:chart + channel-valued textures): 3/3 authored valid & render-correct; 2 generalized fixes

Eval of the new **chart-UV substrate** (`uv:chart`, plan step 3) and **channel-valued
textures** (a grayscale Texture driving roughness/metallic + a `normal:` bump + a
`range:(lo,hi)` remap, step 4a). Three blind/cold Sonnet authors, one per facet. **All three
discovered the features unaided** from the cheatsheet — every program was checker-valid on
the first shot AND rendered to the brief's intent (verified by viewing the EEVEE renders).

- **checker_pad** (flat chart wrap): `finish all with:dark_metal` base coat + `finish top
  with:(checker) uv:chart` on the named top-face surface. The checker reads as crisp square
  tiles, surface-aligned across the whole face, sides dark — exactly the brief. Author chose
  `uv:chart` because the cheatsheet cites it as the geometry-following, square-tile projection. ✅
- **galvanized_pipe** (cylinder-wall wrap, seam-correct): a whole-part base coat + `finish
  (cylindrical on pipe axis:…) with:(noise speckle) uv:chart` on the wall. The mottled zinc
  speckle wraps the curved wall with no visible seam; the flat caps stay plain. ✅
- **scuffed_deck_plate** (channel-valued, "one material not painted regions"): `roughness:
  (texture pattern:noise scale:16 range:(0.22,0.62)) normal:(texture pattern:noise scale:28)`
  — a single material whose roughness varies patch-to-patch + a bump. Matched the shipped
  `scuffed` cheatsheet example almost verbatim; renders as an unevenly-worn steel plate. ✅

### Both misses were the SAME instinct: authors expect a texture's knobs to be complete & channel-agnostic

Neither was a wrong-geometry bug — both are the authors reaching for a natural knob the
surface half-supported. Both fixed generally:

1. **`colors:` was invisible.** checker_pad's author wanted a "bold two-tone" checker but
   could find no colour channel in the cheatsheet (only `scale:`), so shipped the default
   grey/white — the render is a *grey* checker, not the bold two-tone the brief asked for.
   The `colors:` channel EXISTS and works; it was simply never shown. **Fix:** the cheatsheet
   texture line now lists every channel (`image:`/`pattern:`/`scale:`/`colors:[c1,c2]`/
   `range:`) and the `grid` example carries real `colors:`.
2. **`range:` was silently ignored on a colour channel.** galvanized_pipe's author wrote
   `base_color:(texture pattern:noise range:(0.42,0.78))` expecting a grey-banded speckle —
   a natural reading of `range:` as a property of the *texture's output*, not of the channel
   consuming it. But the impl applied it only to scalar-driving channels, so the pipe
   rendered a full-swing *coloured* noise instead of the intended grey band. The author's
   mental model is the RIGHT one. **Fix (generalized):** `range` is now **channel-agnostic**
   — applied ONCE at the texture output (a VectorMath multiply-add: `out = lo + (hi-lo)·c`),
   so every consumer (colour or scalar) sees the same remap. Re-rendered galvanized_pipe: the
   wall now bands to a grey zinc speckle, matching intent. (`_tex_scalar_socket` dropped its
   duplicate MapRange; `test_channel_texture` updated to the new wiring.)

**Verdict:** the texturing surface is discoverable and correct. Both fixes are pure
generalizations (a cheatsheet completeness edit; a semantics unification that matches author
intuition) — no asset-specific patches. Corpus: 3 new valid `.aitna` under `programs/`.

## Round r34 — charted marks & region reliefs (§3.9): 4/4 authored valid; 1 engine bug + 3 cheatsheet gaps fixed

Eval of the new **emboss / engrave / stacked-marks / region-relief** surface (§3.9). Four
blind/cold Sonnet authors, one per facet of the feature. **All four discovered the marks
system unaided** — named a `disc`/`quad` mark on a face chart, chose emboss vs engrave,
relied on the additive-height composition, and finished the relief faces. Every program was
checker-valid on the first shot.

- **stamp_seal** (nested stacking): platform → boss → dimple as three `disc` marks on the
  same puck top, `emboss … with:brass` / `emboss … with:bright` / `engrave` — heights
  compose additively, one fused piece (1 part, 1 piece). Brass platform, bright boss
  standing higher, dark dimple. ✅
- **dock_beacon** (a real part riding a relief): amber pedestal embossed out of the slab,
  then `attach lamp_post to:(base_top @ center)` — the post seats on the raised pedestal,
  fused into one contiguous piece (2 parts, 1 piece), emissive `cap` lens on top. ✅
- **cargo_drum** (curved-wall conform): a square badge and a horizontal slot as `quad` marks
  on the `cylindrical` wall (emboss + engrave), a lid boss on the flat top. Marks bend with
  the wall, one piece. ✅
- **traction_plate** (mutual straddle → stepped overlap): two equal tread pads that overlap
  at a corner + a drainage channel crossing both. **This one exposed a real engine bug** —
  see below. After the fix it builds exactly to brief (both pads, the overlap corner
  standing higher than either alone, the channel stepping through). ✅

### Headline: a coincidence false-positive dropped a straddling mark (engine bug, not a cheatsheet gap)

traction_plate's two pads are a textbook §3.9 mutual straddle. It built with `tread_pad_back`
**dropped** to an `E-CAP: the outlines … run together — coincident edges make a degenerate
step wall`. The author's Aitna was correct; the realizer was wrong.

Root cause (`evaluator._fp_relation`): the coincident-vs-straddle test fired on **any single**
`side==0` outline sample. But two rectangles that overlap transversally **cross** at isolated
points, and a crossing point lies on *both* outlines by definition — so a lone boundary
sample there is a normal straddle, not a coincident edge. With the author's "nice" fractions,
each crossing landed *exactly* on a perimeter sample of the other footprint, so the test
misread a clean straddle as a degenerate collinear edge and refused it.

**Generalized fix:** distinguish a *positive-length* collinear coincidence (a real degenerate
zero-width wall) from an *isolated transversal crossing* (a normal straddle) by **run length** —
a shared edge reads as a run of ≥2 adjacent boundary-samples; a crossing reads as a lone one.
`_fp_samples` now walks the rectangle perimeter in order (so runs are contiguous), a new
`_max_zero_run` measures the longest cyclic zero-run, and `_fp_relation` refuses only when a
run reaches 2. Lone crossing-zeros fall through to `straddle` (nesting/disjoint branches keep
their strict-sign tests, so they're untouched). Regression test `test_relief_fp_relation`
(pure, in `test_eval.py`) locks: the traction geometry verbatim → `straddle` (both orders);
a genuine shared collinear edge → still `coincident`; nesting → `a_in_b`; far-apart →
`disjoint`; and `_max_zero_run` lone/adjacent/seam-wrapping cases.

**Fuzzer coverage (why this survived to the eval).** Measured: the relief generator produces
an overlapping mark pair in 62% of multi-mark programs, so the region-composition *interior*
was well-fuzzed — but a collinear edge or a crossing-on-a-sample are measure-zero under random
floats (2/2000 near-hits, 0 exact), so the class *seams* were never reached. That's exactly
where the bug lived. Added `fuzz.relief_relation_audit` (`--relations`, wired into
`test_fuzz_audits`): it MANUFACTURES each boundary config — nested / straddle / crossing-on-
sample / collinear-coincident / disjoint, over randomized chart frames — with a known expected
class and asserts `_fp_relation`. Verified as a real guard, not a tautology: against the
pre-fix classifier it flags 258/2000 (250 `cross_on_sample`); against the fix, 0.

### Cheatsheet gaps (all authored-around correctly, but every author hedged)

The §3.9 mechanics were discoverable; three points made authors guess and defensively hedge:

1. **`engrave … with:m`** — the cheatsheet showed the paint-in-one-line `with:` form only on
   `emboss`, so stamp_seal used a safer separate `finish`. It IS valid (verified). Fixed: the
   example now shows `with:` on both verbs and states it's optional on each.
2. **A real part seating on a *composed relief*** — the cheatsheet asserted "anything you
   `attach` seats on the final composed surface" but only ever showed two *marks* stacking, no
   worked case of a genuine `part` riding a relief. dock_beacon inferred it correctly but had
   nothing to check against. Fixed: added a worked `attach lamp to:(top @ center)` example
   that stands a real part on a +0.03 embossed pedestal.
3. **`quad` on a cylinder wall — which arg is around vs along** — cargo_drum inferred u=angle /
   v=axial from the mount convention. Fixed: stated it explicitly (a `quad w h` on a
   `cylindrical` host runs `w` around the wall, `h` along the axis). Also sharpened the overlap
   note: crossing/nesting build freely; only an *exactly collinear* edge is refused.

### Confirmation (r34b): a fresh cold author with the improved cheatsheet — no hedging

One new blind author, **control_pedestal** (engraved ring + raised boss inside it + a lever
housing standing on the boss + a signal-yellow label on the curved wall). It used
`engrave … with:dark_paint` inline, `attach housing to:(column_top @ center)` (noting the
housing "rides the composed relief, not the bare top"), and a cylinder-wall `quad` sized
around×along — **all three former hedges gone**. Checks clean, builds (2 parts, 1 piece),
renders exactly to brief. ✅

### Deferred (surfaced by control_pedestal, beyond this round's scope)

- **No annular mark primitive.** The author built a ring by nesting a wide `engrave` under a
  deeper `emboss` (the additive field nets an inner boss proud, an outer annulus recessed) —
  it reads as a clean ring in the render. A first-class annulus/ring mark would be more direct.
- **Material resolution where two painted marks overlap is unspecified.** The additive *height*
  law is documented; which `with:` material wins on a shared region is not. Finish specificity
  is part < side < region with source-order tiebreak, so the rule is likely "later region
  finish wins on the overlap" — but that needs verifying before it goes in the cheatsheet.

All five assets kept as positive corpus. Suites green (checker 343, eval 553, arrange 10, geo
132, fuzz-build 195 ok / no failures).

## Round r19-edges — 4/4 discovered edge selection / selective bevel / edges-as-rail / flow

Eval of the edge-geometry + selective-bevel + travelling-trace features. Four blind/cold
authors, one per capability:
- **softened_console** (selective bevel, single edge): reached for `(∂ top) ∩ (∂ front)`
  → the one lip edge → `bevel lip radius:…`. Exactly the intended idiom. Only the
  top-front lip rounds; the rest stays square. ✅
- **chamfered_hex_nut** (selective bevel, face rim + corners): `∂ (planar on hex
  normal:(0,0,1))` → the 6 top edges → `bevel … corner:mitre`. The chamfer meets cleanly
  at all six corners; verticals stay sharp. Author reasoned mitre for the 120° hex
  corners unprompted. ✅
- **frame_handrail** (edges as sweep rail): chose `sweep (disc r) along (rect w h)` — used
  a `rect` Path directly as the outline rather than `edges` of a solid. Valid and natural
  (a rect IS the frame outline); builds a continuous cornered pipe. Didn't exercise
  `edges` per se, but the asset is correct — the brief admitted either reading. ✅
- **hologram_conduit_cube** (edges-as-rail + travelling trace): `sweep (disc) along (edges
  cube)` → 12 tubes, `material … flow:phase flow_width:0.14`, `animate phase loop`. The
  travelling trace nailed cold. Build → 12-tube wireframe; drive → `phase` classed as a
  material channel, `aitna_flow` keyframes sweep 0→0.9 (the band scrolls). ✅

All 4 check clean, build clean, and render right (geometry). The trace animation is
verified structurally — EEVEE can't run on this VM's software GL, so the glow/scroll
isn't visible in Workbench, but the shader graph + keyframes are correct and export as a
scrolling emissive.

Fix from a guessing-note (generalized): the hologram author was unsure how
`emission_strength` interacts with `flow`. Two changes — (1) the flow graph now keeps a
faint always-on wire (ambient 0.15) with the bright pulse riding it, so a trace reads as a
lit circuit rather than a band over a black tube; (2) cheatsheet states `emission_strength`
is the band PEAK with `flow` set. No checker/validity changes needed. All 4 kept as corpus.

## Round r18-fracture — 3/3 discovered `fracture` + correct dist (grid/voronoi/poisson)

Eval of the new `fracture` operator (destructive split of a whole solid into fragment
solids — the 3-D sibling of `panel`). Three blind/cold authors: shattered_boulder
(organic chunks), diced_cargo_ingot (regular block dice), cracked_concrete_slab (varied
irregular pieces). **All three reached for `fracture`** and each picked the right
distribution cold — `dist:voronoi count:12` for the boulder ("dozen or so irregular
chunks, roughly similar size"), `dist:grid nx:4 ny:2 nz:1` for the 4×2 ingot, and
`dist:poisson count:7` for the slab (author reasoned "poisson produces more size
variation than voronoi… some large pieces, some small shards"). Nobody confused it with
`panel` (raised plates) or reached for a boolean-by-hand split. The panel↔fracture
symmetry (2-D face vs 3-D solid, same `dist:` vocab) transferred with zero prompting.

All check clean, build clean (no eval drift, no skips), and render as intended: the
ingot is a clean 4×2 block array with straight kerf gaps; the boulder (a `round`ed cube
fractured) reads as angular chunks with visible cracks; the slab breaks into varied
irregular pieces. Notably both organic authors chained `fracture` after `round`/`bevel`
on the base solid — the rounded outer shell makes the shards read as genuinely broken.

Discoverability notes (cheatsheet, no code change needed): all three flagged the same
mild uncertainty — whether a single-material `finish part with:m` coats every fragment
vs. the per-element `with:[…]` cycle syntax (it does coat all; correct as written), and
one wondered whether `gap:` accepts a `let`-bound `Distance` (it does — expression
position). Neither caused an error; the single-material default-coat behaviour already
matches the panel/scatter group entries, so no edit. All three kept as corpus.

Goal: test whether a Sonnet agent, given **only the cheatsheet + the Reroute
design brief + an asset description**, can write **valid** Aitna (checked by
`python -m aitna.cli`). Targets span static props, alternate floor tiles, and
dynamic *riggable* assets (anchors + joints) so the attach/joint syntax is
exercised. Every valid program is kept as training data
(`aitna/eval/programs/*.aitna`); round-by-round tables are in `LOG.md`; raw rows
in `results.jsonl`.

## Score progression

| round | what | valid |
|---|---|---|
| `r1-blind` | 9 assets, lenient checker | 8/9 (88%) |
| `r1-strict` | same programs, after tightening the checker | **7/9 (true)** |
| `r2-refined` | 2 redos + 4 new, refined cheatsheet, *before* checker-bug fixes | 11/13 |
| `r2-fixed` | same programs, after fixing the checker bugs they exposed | **13/13 (100%)** |

The headline: agents write valid Aitna from the cheatsheet alone at a high rate,
and the **failures were as much tooling bugs as cheatsheet gaps**. Every dynamic
asset (service_bot, radar_sentry, conveyor_segment, walker_bot, loader_arm) used
anchors + joints correctly on the first attempt — the attach/joint design is
learnable from one worked example.

## Cheatsheet gaps found → fixes (improvement is real, measured)

1. **No rotation form documented.** 3/9 agents invented `rotate axis:… angle:…`.
   The original lenient checker *passed* it (masking a failure). → Added a
   **Transforms** block (`rotx/roty/rotz angle`, `rotate angle x y z`, `scale`,
   `deg`), all positional; and the checker now rejects named args on transforms.
2. **No flat-ring idiom.** An agent used `disc ∖ disc` for an annulus (booleans
   are Solid-only). → Added the "Flat rings / annuli" note (`thin cyl ∖ thin cyl`).
3. **Thin primitive signatures.** `box`, `cone r_base r_top height` (frustum) and
   explicit arg order were under-specified. → Full primitive signature table.
4. **Placement semantics.** Agents were unsure about `ring`/`place`/`at:`
   origins, `connect` pairing order, and whether `linear`/`grid` auto-centre. →
   Added a "Placement semantics" note (frame-origin placement, index-matched
   `connect`, arrays start at the closure origin).

## DSL / tooling errors found → fixes (the "errors in the DSL itself" signal)

These were **checker/parser bugs**, i.e. the agent wrote correct Aitna and the
tool was wrong:

1. **Lenient transforms.** The checker accepted invented `rotate axis:…`.
   → transforms validated as positional-only.
2. **Nested call as an argument.** `rotz deg(-35)` parsed as `rotz(deg, -35)` in
   a juxtaposition grammar. → the lexer now tracks whitespace and a `(` *glued*
   to a name (no space) is a call, cleanly separating `deg(45)` (call) from
   `move (x,y,z)` (juxta + vector). Self-contained `name(args)` now binds.
3. **`double_sided front:X back:Y` mis-resolved.** Those identifiers *introduce*
   side names; the checker tried to resolve them as references (false E-NAME).
   → double_sided treats front/back as binding occurrences.

Open language question (logged) → **RESOLVED**: should there be a planar surface
difference / an `annulus` primitive, so flat rings need not be modelled as thin
solids? **Yes — implemented.** `∪`/`∩`/`∖` are now overloaded on coplanar
`Surface{Planar}` operands (§9.5), `annulus inner outer` is a sugar primitive, and
the thin-solid ring idiom (`cyl o h ∖ cyl i h`) earns the static `I-PLANAR-CSG`
suggestion to switch to the re-profilable `extrude (annulus i o) h`. The "Flat
rings" cheatsheet note (item 2 above) was rewritten to teach planar CSG; the
thin-solid idiom is no longer the recommended path.

## Round 3 — new-syntax stress (sector/trig, fn block bodies, linked params)

5 blind agents, novel organic/deco/sleek + function-driven-animation assets
(iris_hatch, octopod_strider, deco_relay_pylon, coral_heatsink, turbine_intake).

| round | valid first try | after fix |
|---|---|---|
| `r3-blind` | 4/5 | **5/5** |

The one failure was a **parser** bug, not a cheatsheet gap: `-deg(20)` parsed as
`(-deg)(20)` because unary minus bound tighter than a glued call. Fixed — unary
minus now negates the whole postfix (`operand=parse_postfix()`); octopod_strider
then validated. New syntax landed clean cold: `sector`, inverse trig, `fn …= { …
result … }` block bodies, and `place (ring n radius 0)` rotational fans were all
used correctly without a worked example.

**Cross-agent doc-fix signals (ranked, for the transpiler pass to confirm):**
1. **Animation idiom is ambiguous.** All three animated assets (iris, octopod,
   turbine) were unsure whether a plain `param spin: angle` + `|> rotz spin`
   counts as "animated", or whether `joint`/`hinge` is required for a riggable
   asset. The cheatsheet pushes joints (kinematic, anchored) but agents reach for
   a bare driver param for whole-body / sub-assembly spin. → bless the
   `param + transform` idiom explicitly; reserve joints for anchored chains.
2. **`map` is underspecified.** Used in one joints bullet, absent from the
   combinator catalog, no index accessor documented. octopod (even/odd gait
   groups) and deco (per-tier index) both reached for an index-aware array and
   found none — octopod fell back to two offset `ring count 4`s. → document an
   index-aware array form (`map count N with { i: index -> … }`) or an idiom.
3. **Arithmetic across kinds** (`ratio*angle`, `distance*scalar`) never shown;
   several agents unsure the dimensional kind survives multiplication.
4. **Top-level `name = shape { }`** binding form is never stated explicitly
   (only shown in examples); 2 agents flagged the inside-vs-top `=` rule.
5. Minor: `revolve` axis convention unstated; final pose of a +Z element placed
   on a flat `ring`; a heterogeneous smooth-weld idiom for "blend arms into trunk".

## Round 4 — animation syntax (the `animate` keyword, joint/param channels)

Closes the loop on round 3's #1 signal ("animation idiom is ambiguous"), which we
answered by building `animate`. 4 blind agents on novel ANIMATED assets, each
stressing a distinct idiom: scanner_pylon (continuous spin / param channel),
stamp_press (bounded reciprocation / slide + pingpong), welder_arm (2-joint
kinematic chain + carry), millipede_drone (one phase → many limbs through a fn).

| round | valid first try |
|---|---|
| `r4-blind` | **4/4** |

The animation surface landed cold: `animate … loop|pingpong|over a..b`, param
channels (`rotz spin` + `animate spin`), joint channels (slide & hinge), and
`map count … with { i: index -> … }` gait were all used correctly with no example
to copy. welder_arm even **triggered `I-MOUNT` on a genuinely cold-authored flat
2-joint chain** — first validation of that lint outside a synthetic test.

**Doc-fix backlog (cross-agent, ranked):**
1. **`animate` is never shown END-TO-END** (all 4). The pieces are documented but
   never composed: `param spin: angle` → `|> rotz spin` → `animate spin loop`, and
   `joint … ; animate <joint> …`. → add two worked examples. (Top fix.)
2. **Carry/nesting has no authoring syntax, and joint CHAINS aren't riggable.**
   The cheatsheet teaches `I-CARRY`/`I-MOUNT`/`B-CARRY` *detection* but shows no
   way to nest one part inside a joint's subtree; worse, the rig model
   (`build_rig`) parents each joint target to its own empty independently, with no
   parent-child between empties — so a chain (shoulder carries elbow carries
   forearm) does NOT compose, and welder_arm's `I-MOUNT` is correct that it
   "won't move together." The shipped dynamic worked example is itself flat
   parts + flat joints (verify whether it trips I-MOUNT). Needs a real
   nested-kinematics feature + a documented idiom. (Deepest gap.)
3. **`segment` undocumented** as a Path constructor (2 agents) — FIXED (added).
4. **`animate <joint>` — reference by joint name or DOF name?** unclear; checker
   accepts both. → document.
5. **No animation RATE/period concept** (scanner): can't set spin speed; `loop`
   says nothing about turns/sec. → design question (e.g. `rate:`/`period:`).
6. **`map … with { i: index -> … }`** still underspecified (return type,
   `index * angle` arithmetic) — also flagged round 3.

All 4 kept as training data in `eval/programs/`. (welder_arm also exposed an
evaluator robustness bug: 2 parts skipped on an `IndexError` from a primitive
arg edge case — separate from the syntax result.)

## How to reproduce / extend

```bash
cd .agents/skills/asset-forge
python -m aitna.run_tests                       # 17/17 spec conformance
python -m aitna.eval.evaluate <round-label>     # re-score eval/programs/*.aitna
```
Add assets in `aitna/eval/assets.py`; dispatch a Sonnet subagent per asset with
the prompt pattern in the round-2 dispatch (cheatsheet + DESIGN.md, blind, no
checker), write to `eval/programs/<name>.aitna`, then evaluate.

## Positional-arg-order reliability measurement (cross-model)

Question: are unnamed positional args reliably ordered by agents, or should
primitives require named args? Run with a **neutral** prompt (a generic mini
geometry DSL — no Aitna/Reroute name, brand, or cheatsheet IP; primitive
signatures only) so it's IP-safe for external models AND a fair cross-model test.
Explicit labeled dimensions + the signature in context (the real authoring
condition), distinct values so swaps are ground-truth detectable. The silent-swap
risk zone is primitives with ≥2 same-typed positional slots (cyl radius/height,
box min/max, cone r_base/height/r_top).

| model | easy (8, labeled) | hard (6, scrambled prose order) |
|---|---|---|
| Claude Haiku (Claude Code) | 8/8 | 6/6 |
| Claude Sonnet (Claude Code) | 8/8 | 6/6 |
| GPT-5.4-mini (codex) | 8/8 | 6/6 |
| opencode free models (deepseek/nemotron/north-mini/mimo) | — | — |

**42 placements, 0 order-swaps** across the three testable models, including the
3-distance frustum (trailing r_top), box min/max, and prose listed in a different
order than the signature (so copying prose order would fail). opencode free models
could NOT be queried here — `opencode run` is authed but never completes in this
non-interactive sandbox (network to its API appears blocked; codex/OpenAI worked;
no local ollama). So the weak/free-model arm — where positional risk would
concentrate — is untested.

Conclusion: capable agentic models place positional args correctly when the
signature is in context (it always is — the cheatsheet ships in the prompt), even
under prose-order scrambling. This does NOT justify dropping positional. The
both-registers design (positional OR colon-named, commit bd1a904) stands; a
"require named when ≥2 same-typed slots" lint is optional insurance, not urgent.
Open: measure weak/free models (needs working opencode network or local OSS).
Harness: /tmp/argeval (prompt.txt/prompt2.txt + score.py).

## Round 5 — animation easing / timebase (the `Ease` sort + `period:`/`rate:`)

4 blind Sonnet agents (cheatsheet only, no checker), each a novel ANIMATED asset
chosen to pull a distinct easing idiom: shrine_idol (organic sine breathing),
stamp_press (mechanical bezier punch on a slide joint), pogo_scout (springy
back/elastic + `chain`/`reverse` curve algebra), sentry_radar (dwell-sweep dish,
bezier + a second spin channel).

| round | valid first try |
|---|---|
| `r5-blind` | **4/4** |

The whole easing surface landed COLD: bare-name families + `.in/.out/.inOut`
views, `bezier(...)`, `chain e1 e2`, `let x: Ease = …` bindings, `period:`/`rate:`
timebase, and imported presets were all used correctly with no worked example to
copy. The friction was discoverability, not the ops — and converged sharply.

**Cross-agent signals → ACTIONED this round:**
1. **`over` ambiguity (ALL 4).** Every agent was unsure whether `over <range>` is
   required, redundant, or conflicts with the declared domain — and added it
   defensively. ROOT CAUSE: a joint channel's DOF domain wasn't backfilled, so
   `over` was effectively required for joints but redundant for params. Fixed:
   joint DOF domains now backfill (shape_animations), so `over` is UNIFORMLY
   optional; new **I-ANIM-OVER** improve-lint flags an `over` that just repeats
   the declared domain (fires for params AND joints); cheatsheet + op-sem §9.5
   state the rule.
2. **degenerate-zero `W-RANGE` false-positive (shrine, pogo).** An animated
   `length` channel resting at 0 (`lift in 0..0.2 = 0`) tripped the zero-size
   geometry lint. Fixed: suppressed for `animate` targets — 0 is the rest
   position, not a degenerate size.

## Round `r12-assembly-blind` — assembly membership carry discoverability

This round targeted the new unified assembly-graph semantics around static
membership carry: attached static children riding moving articulated hosts,
nested authored subassemblies, and reused pods/modules whose static details must
stay with the moving head.

Model note: the canonical process wants cold blind **Sonnet** authors, but this
environment only exposed the built-in subagent models. The round was otherwise
kept canonical: cold, blind, one-shot, cheatsheet-only, no checker/tools.

Headline result: **3/3 checker-valid, but not a clean semantic pass.**

- `scan_pylon_cluster`: valid, but the author avoided top-level `attach`
  semantics by hiding the side pods inside a helper sub-shape. Blender build
  surfaced checker↔evaluator drift: the helper sub-shape used as a part value
  through `|> move` triggered `EvalError: unbound name 'sensor_head_module'`,
  and the still render raised multiple `B-ZFIGHT` findings.
- `maintenance_gantry`: valid and Blender-built, but the author again avoided
  static membership syntax by welding the whole service cage/rail/tool assembly
  into one boom-carried part, leaving only the flap as a separate jointed part.
- `sensor_mast_array`: valid, but the author reused a helper `surveillance_pod`
  sub-shape instead of expressing mounted beacon membership directly; Blender
  build surfaced evaluator drift again: both reused pod parts were dropped with
  `EvalError: unsupported head 'surveillance_pod'`.

The cross-author signal is clear: **the runtime semantics are stronger than the
authoring surface discoverability.** All three authors found ways to avoid
expressing top-level static membership directly:

1. hide mounted static detail inside a helper sub-shape,
2. weld a riding rigid assembly into one larger part,
3. reuse a rigged helper shape and trust local containment instead of authored
   `attach`.

That means the new semantics are not yet landing as a discovered *language
idiom* from the cheatsheet alone.

### Generalized findings

1. **`attach` as static assembly membership is not discoverable enough.**
   The cheatsheet still does not make the authoring payoff concrete enough:
   agents read it as an optional mounting detail, not as the primary way to say
   "these parts stay together when the rig moves." Needed fix direction:
   add an explicit worked example where a moving host carries attached static
   children, and contrast it against a coordinate-only pose that does NOT carry.

2. **Helper sub-shape reuse remains checker↔evaluator brittle.**
   Two cold authors naturally authored helper shapes and then used them as part
   values with rigid transforms. The checker accepted this; the Blender build
   dropped those parts. This is a genuine drift bug, not an author mistake.
   Needed fix direction:
   either fully support same-file helper shape values under rigid transforms in
   the evaluator, or reject the form earlier with a targeted hard error and a
   message steering authors toward the supported instancing surface.

3. **The round prompt/harness exposes a helper-shape ambiguity.**
   The prompt requires one top-level shape named after the asset, but it does
   not forbid additional helper shapes in the same file. Authors used that
   freedom naturally. If helper shapes are intended to be supported, the runtime
   must honor them robustly. If not, the prompt and/or checker should say so.

### Rerun: `r12-assembly-rerun`

After documenting helper shape values explicitly in the cheatsheet/opsem and
adding evaluator + Blender regressions for bare `S` / parameterized `S(args)`
part-value reuse, the rerun materially improved the authoring signal:

- `maintenance_gantry`: VALID
- `sensor_mast_array`: VALID
- `scan_pylon_cluster`: now VALID as well, after the generalized surface-seat
  rule was tightened so a fully pinned `attach … to:surface at:(u,v)` may omit
  `roll:` and default it to `0`

The important change is qualitative: rerun authors now intentionally used the
documented helper-shape value forms (`surveillance_pod(...) |> move`, nested
`service_cage |> move`, etc.) and called out those semantics as the relevant
surface, rather than avoiding them or stumbling into them accidentally.

The round now lands at **56/56 valid (100%)**. The generalized surface changes
helped twice: first by making helper-shape value reuse discoverable, and then by
removing unnecessary boilerplate from the fully pinned surface-attach case
without weakening the partially specified one.

However, Blender renders in the eval still exposed a narrower remaining drift:
the full `render.py` path can still emit helper-shape skip warnings on these
same authored files even though:

- the checker accepts them,
- direct evaluator tests pass, and
- the new Blender regression in `test_geo.py` passes.

That means the remaining bug is no longer "helper shape values unsupported" in
the language surface; it is a narrower inconsistency somewhere in the full render
command path (likely nested-build / skip-report plumbing) that should be fixed
separately.

Follow-up: this render-path drift is now closed. The actual bug was in the
review-only `geo_review()` pass, not the assembly build: it called
`E.eval_joints(sd, {})` without forwarding the current `PROGRAM` / `BASE_DIR`,
so helper-shape refs were re-evaluated in an under-scoped environment during the
advisory pass and emitted false `unbound name` / `unsupported head` skips after
a successful build. `geo_review()` now threads the full program context through
`eval_joints`, a Blender regression locks that in, and the canonical
`maintenance_gantry` / `sensor_mast_array` render commands no longer emit those
spurious helper-shape warnings.
3. **`stops([…])` / `chain` underspecified (sentry avoided stops; pogo guessed
   chain).** Added semantics to the cheatsheet: stops = piecewise-linear through
   evenly-spaced output values; chain = e1 on first half of progress, e2 on
   second.
4. **scale factor kind (pogo used `ratio` 0.72..1.12 → W-RANGE).** Cheatsheet now
   says use the `scale` kind for a squash/stretch factor (legitimately >1).
5. Minor (no change): `let x: Ease` binding form and `.in/.out` variants weren't
   explicitly shown though correctly guessed — cheatsheet now shows both.

All valid; stamp_press kept as training data (`eval/programs/`, animated GIF
renders the bezier punch). Harness/programs in /tmp/aitna-ease-eval.

## Round 6 — easing STRESS (curve algebra, cruise profiles, multi-period)

3 blind Sonnet agents on harder animated assets that force the least-exercised
features: freight_elevator (accel-cruise-decel via `chain`/`remap`/`stops`),
signal_lighthouse (THREE channels at different periods/feels), angler_lure
(asymmetric sway composed with `chain`/`reverse` over a `on`-nested joint chain
+ `smoothmin`).

| round | valid first try |
|---|---|
| `r6-blind` | **3/3** (7/7 across r5+r6) |

Even the deepest program (angler: chain ease + 4-deep `on` joint chain + coupled
DOFs + smoothmin neck) validated cold. The surface is robust; the friction was
two specific SEMANTIC gaps, both ACTIONED:

1. **`chain` semantics were a footgun (ALL 3 agents unsure; angler nailed it).**
   The old `chain a b = a(2t)|b(2t-1)` JUMPED 1→0 at the midpoint (discontinuous),
   and 2 agents hand-built `chain (remap e 0 0.5) (remap e 0.5 1)` trying to get a
   continuous compose. REDEFINED `chain` to the continuous half-output form they
   expected: `e1` shapes output 0→½, `e2` shapes ½→1, meeting smoothly — so
   `chain sine.in sine.out` is now the one-liner accel-decel (no manual remap).
   Docs (cheatsheet + op-sem §9.2) now state the exact curve + that a symmetric
   out-and-back is one ease under `pingpong`, not `chain`.
2. **Animating a dead param (angler's real bug): `animate sway_drive` where the
   joints referenced `lean0`, never `sway_drive` — a silent no-op.** New
   generalized lint **W-ANIM-DEAD**: an animated param that reaches NO output
   (no part/anchor/surface/joint-coupled-DOF, via refgraph ref-closure) is
   flagged with the fix. Catches a whole class of "animation does nothing" bugs.

Lints added across r5+r6 (all generalized, derived from real agent mistakes):
I-ANIM-OVER (redundant `over`), W-ANIM-DEAD (dead channel), W-EASE (bezier time),
plus the W-RANGE degenerate-zero suppression for animation displacement channels.
Programs in /tmp/aitna-ease-eval2.

## Round `r7-rigsurface` — blind eval of the value-lift surface (4/6 valid)

First cold test of everything the value-lift shipped: value-level instancing,
imports/mounting, self-animation, multi-cycle periods, easing presets, rest-pose
configured DOF.  6 briefs, cheatsheet-only Sonnet agents.

| asset | targets | result |
|---|---|---|
| hexapod | instance a jointed leg ×6, one gait param | ✅ — `drive` drives all 12 instanced joints natively. Instancing is fully learnable cold. |
| sweep_scanner | self-anim, easing dwell, multi-cycle precession | ⚠ VALID but used `rotz spin`+`rotx tilt` (transform channels), so only ONE axis rendered — tilt silently dropped. |
| sensor_tower (+lib/sensor) | import + mount a rigged module | ⚠ VALID but authored the module as a geometry `fn` (baked transforms), not a rigged `shape` — animates via rebuild, not the rig. |
| centipede_drone | nested instancing | ✗ E-PARSE: `joint` inside a `fn` body — used `fn leg` instead of `shape leg`. |
| parked_loader | configured rest pose (constant DOF) | ✗ failed on unrelated geometry (`weld group […]`, `extrude` on a Solid) — but its rest-pose model (joint default + no `animate`) was RIGHT and the baking renders it. |

**Headline gap (3/6): the rig-vs-transform / shape-vs-fn choice.** When an asset
needs a rig (joints), agents reached for the non-rig path — a transform channel
(scanner) or a geometry `fn` (sensor module, centipede leg).  Two failed SILENTLY
(scanner animates one axis; tower rebuilds), one hard-errored (joints in a fn).

Fixes (generalized):
1. **Cheatsheet "DECIDE FIRST" note** in the animation section: a transform
   channel does ONE axis of ONE part (only one renders at once); anything
   multi-axis / instanced / mountable wants `joint`s, and a reusable articulated
   module MUST be a `shape` (a `fn` can't hold joints).  Plus the instancing
   section now states the sub-shape is a `shape {…}`, not a `fn`.
2. **New lint W-ANIM-MULTI**: 2+ animated params each driving a rigid transform
   (not a joint) — only one renders per pass; steer to joints.  Catches the
   scanner's silent drop (LINT test added).
3. Confirmed: instancing, imports/mounting (rigged), multi-cycle precession, and
   rest-pose baking (incl. independent-DOF defaults) all work — the gaps were
   discoverability, not capability.  hexapod / sweep_scanner / sensor_tower kept
   as corpus.

## Round `r8-anchors` — blind eval of the anchor surface (5/6 valid)

First cold test of this session's anchor work: `frame`/`pivot` joints, the
`.normal/.up/.right` basis selectors, `@center`/`@axis` derived anchors, and `@ t`
spine sampling.  6 briefs, cheatsheet-only Sonnet agents, one-shot (no validator).

| asset | targets | result |
|---|---|---|
| work_lamp | 2-DOF shoulder (frame) + chain | ✅ — two hinges on one part via `on`-nesting, shared origin; whole linkage coupled to one `pose` param. |
| centrifuge | `@axis` spin + lid hinge | ✅ — `spin of drum to:(drum @ axis)` (derived axis, resize-robust) + a lid `hinge`. Textbook. |
| pan_tilt_camera | 2-DOF gimbal via frame selectors | ✅ — shared `mount_pivot` frame, `.up` for the tilt axis. Selectors learned cold. |
| semaphore_signal | `pin @ axis` pivot | ⚠ VALID but the pin is `cyl |> rotz π/2` — `rotz` spins a cyl about its OWN axis (stays +Z), so the pin is vertical, not horizontal. `@axis` faithfully returned +Z; the bug is the agent's rotz/roty confusion. |
| sensor_dome | `@center` mount | ⚠ VALID but hand-typed the apex (`point (0,0,r)`, then a literal `move`) instead of `dome @ center`; the `@center` anchor wasn't discovered. |
| coolant_loop | `@ 0.5` valve mount + spin | ✗ E-NAME: `part valve_body = attach … to:mid_frame` — used `attach` as an EXPRESSION. (Its `spine @ 0.5` midpoint mount + `spin` were exactly right.) |

**Headline:** the new surface is largely learnable cold — `@axis`, `@ t`, and the
2-DOF frame idiom (incl. `.up`) were all reached for correctly. The three misses
were not capability gaps:

1. **`attach` as an expression** (1 hard fail, agent flagged the ambiguity itself).
   Fixes: cheatsheet now states `attach`/`joint`/`anchor`/`surface` are STATEMENTS
   (and shows `attach valve to:(spine @ 0.5)` to seat a free Solid on a frame); the
   cryptic `E-NAME unknown function 'attach'` is now a targeted "X is a statement,
   not an expression" hint (NEG test added).
2. **cyl/cone/prism orientation** (semaphore, silent): agents think `rotz` lays a
   cylinder down. Cheatsheet primitives note now: axis is +Z, use `roty (pi/2)` for
   +X (and points out `part @ axis` then tracks the true orientation).
3. **`@center` discoverability** (sensor_dome): reached for a literal `point` instead
   of `dome @ center`. Lower priority — capability works, just less reflexive than
   `@axis`; left the cheatsheet derived-anchor block as is for now.

Kept: all 5 valid assets as corpus; coolant_loop kept tagged-invalid (records the
attach gap; its midpoint technique is the right pattern once the `attach` line is
fixed). semaphore_signal kept but is geometrically off (good "valid≠correct" datum).

### r8 rerun — cheatsheet fix confirmed + a deeper drift found

Re-ran coolant_loop with a FRESH cold author against the improved cheatsheet: it
used `attach valve to:(spine @ 0.5)` as a statement (the fix) — VALID, zero lints.
The cheatsheet fix closes the loop. But the **Blender build then exposed a real
checker↔evaluator drift**: `part 'pipe_run' skipped: unsupported head 'elbow'`. The
checker blessed `arc`/`elbow` (→ Path{Framed}) but the evaluator never implemented
them — phantom builtins (VALID source, EvalError at eval; same class as the old
`plastic` bug). With the pipe dropped, the spin anchor `spine @ 0.5` silently
defaulted to origin+Z.

Fix: implemented `_call_arc` / `_call_elbow` in the evaluator, and added a
**single-source `vocab.PATH_HEADS`** (checker keys on it; `test_vocab_single_source`
now asserts every PATH_HEAD has an evaluator `_call_` — the same guard that catches
stamp/rigid drift). coolant_loop now builds fully (pipe + housing + wheel); the spin
sits at the elbow nadir with the real pipe tangent. Round re-scores 37/37 valid.
Lesson: validity is necessary, not sufficient — only the Blender build caught it.

## Round 9 — the `travel` joint + Reroute game tiles (motion along a path)

Five briefs targeting the new `travel` joint (motion along a curve, DOF = arc-length
`ratio`, closed paths wrap): three conveyor tiles (straight / curved / **tee** —
2-in-1-out merge), a block-and-tackle (chain circulating a closed loop), and a
gear-spinner whose light ring animates independently of the gear. Blind, cold,
one-shot, Sonnet.

**Score: 3/5 valid cold; 5/5 after one generalized fix + one re-author.** The
`travel` surface (closed-loop wrap, instanced cleats on a shared loop, the
arc-fraction DOF) was discovered cold by every author — the cheatsheet's travel line
carried it. Two misses:

1. **Spin-on-spin `on` was a REAL CHECKER BUG (gear_spinner) — generalized fix.** A
   bare `spin`'s DOF defaults to the joint's own name; binding that DOF as a param
   *clobbered the joint-name binding* in the value table, so `on <that-spin-joint>`
   failed with a spurious `E-NAME` ("must name a declared joint"). This broke ANY
   "ride a spinning part" (gear+hub, a turntable carrying a load). Fix: resolve `on`
   against a dedicated joint-NAME set (`self._joint_names`), independent of the value
   bindings the DOF param shadows. POS regression test `spin_on_spin`.
2. **conveyor_curved parse slip → re-authored.** First author wrapped box named-args
   in parens (`box (min:(…) max:(…))`); a slip, not a doc gap (both `box (a) (b)` and
   `box min: max:` are documented). Fresh cold re-author against the improved
   cheatsheet: VALID.

**Cheatsheet gaps folded (convergent across authors' guessing-notes):**
- **`polyline` wasn't listed** in the Path-constructors line (authors used it from the
  travel line only). Added.
- **How to make a path CLOSED for travel-wrap** was undocumented — three authors
  guessed "coincident endpoints," which is exactly right. Now stated: a path is closed
  when its last point ≈ its first (`circle`/`rect` already closed; repeat the start
  point on a `polyline`/`catmull`); `travel` wraps a closed path, clamps an open one.
- New lint **I-TRAVEL**: a `slide` anchored to an inherently curved path (arc/catmull/
  elbow / >2-pt polyline) won't trace it — steer to `travel`. (Fixes the old silent
  degenerate-to-+Z trap from the slide side.)

**Tagged (kept, not fixed — not cleanly generalizable):**
- **block_and_tackle chain is static** (valid ≠ correct): the author animated the
  wheel JOINTS directly but left the chain's driver param `drive` un-animated, so the
  coupled `travel` joints sit at their offsets without circulating. NOT lintable
  without false-positiving legit static poses (a param driving joints but unanimated
  is also how a *parked* rig is authored). A discoverability miss: with `animate drive
  loop` (and the wheels coupled to `drive`) the whole hoist would move off one param,
  as the brief intended.
**`arc` ignored its named args — REAL BUG, generalized fix (block_and_tackle hook).**
First mis-tagged as "sweep+boolean fragility": the hook is `sweep (circle) along (arc
(0,0,0) radius:0.09 a0:0 a1:…)` and crashed realize with `IndexError`. Root cause was
NOT the sweep/boolean — `_call_arc` read radius/a0/a1 POSITIONALLY only (`n.pos[1..3]`),
so the COLON-NAMED form left `n.pos` length-1 and `n.pos[1]` IndexError'd into an empty
path, which the downstream sweep then choked on (checker accepts the named args → VALID
source, degenerate geometry — a named-arg drift, same class as `plastic`/`elbow`). Fix:
`_call_arc` reads radius/a0/a1 via `_parg` (positional OR `radius:`/`a0:`/`a1:`), like
every other primitive. block_and_tackle now builds 35/35 parts (hook included).
Regression test in `test_path_constructors`. Lesson reinforced: a Blender build that
"skips a part" can hide a real eval bug — chase the skip, don't tag it.

**Camera framing fix (orthogonal, from Alex):** renders sometimes cropped the model.
Root causes fixed in `render.py`: `bounds` used the vertex *centroid* (dense clusters
skewed the frame) → now the bbox midpoint + half-diagonal; camera distance `2.6r` was
tighter than the vertical FOV needs → now computed from the lens/sensor FOV with a
12% margin; and **animated** renders fit only frame 1 → now `animated_bounds` unions
the bbox over every frame (native rig) / the sweep extremes (geom rebuild), so a
travelling/curling part stays framed across the GIF.

Kept all 5 as corpus (block_and_tackle tagged with its two notes). Suites: checker
138, eval 183, geo 23.

---

## r10 — new/fixed sweep constructs + a polyline-syntax probe (2026-06-24)

Four blind authors (cheatsheet-only, one-shot) on assets that lean on the sweep
fixes shipped this session: **banked_curve** (open-profile cambered ribbon swept
along a curved arc), **spiral_conduit** (hollow annular pipe along a catmull
helix, then `|> move`), **draped_cable** (catmull catenary cables between posts),
**guard_rail** (W-beam `polygon` profile along a bending `polyline`). All four
were **checker-clean AND built correctly in Blender** (4/4 valid, 4/4 realize) —
direct validation of the open-profile ribbon, parallel-transport framing,
self-intersection heal, and `along … |> move` precedence fixes.

**Polyline syntax is NOT a weak point (the probe's headline).** Every author got
`polyline [(x,y,z),…]` / `catmull […]` right on the FIRST try, each citing the
cheatsheet's delimiter table (`(a,b,c)` tuple vs `[a,b,c]` list). The earlier
in-house slip (`polyline (a) (b)` space-separated) was a not-reading-the-cheatsheet
error, not a systemic gap. No syntax change needed.

**Real gaps found (all are STEERING/doc, fixed in the cheatsheet):**
- **Computed points were under-documented → an asset was degraded.** The
  spiral_conduit author hardcoded the helix knots because they doubted whether
  `cos/sin`/arithmetic are legal inside a `catmull […]` list — leaving `param
  coil_radius`/`coil_height` declared but UNUSED. They ARE legal (verified). Added
  a worked parametric-helix example to the Path line. (Motivates I-UNUSED-PARAM —
  see below.)
- **polyline (faceted) vs catmull (smooth)** wasn't characterized — every author
  inferred it from the name. Now stated.
- **Which path constructors are Framed** (i.e. valid sweep rails) was an inference
  for every author. Verified ALL are (`circle`/`rect` carry CLOSED+PLANAR+FRAMED,
  all PATH_HEADS + segment/axis carry FRAMED) and documented it.

**Minor asset weaknesses (author logic, not realizer bugs):** guard_rail posts
march in X while the rail climbs in Z, so some posts miss the beam; draped_cable
saddle clamps z-fight the posts (B-ZFIGHT). Kept as corpus data.

## r11 — latest cheatsheet: surface mounting + materials/emissive (2026-06-27)

First round run through the committed `aitna-eval` skill (cold/blind/one-shot
authors; orchestrator grades + Blender-builds + **views** each render). Three
deliberately varied assets: **banked_racetrack** (open-profile ribbon swept along
a banked arc, kerb stripes + marker lights mounted on the edges, a travelling-wave
light), **cooling_towers** (revolved hyperboloid shells, walkway rings + pipe bands
+ hazard collar, a blinking beacon), **harbor_crane** (4-DOF articulation: slew +
trolley travel + hoist + spreader).

**First pass 1/3, after fixes 3/3 (53/53 corpus).** harbor_crane was valid AND
built first try — full articulation (a slew hinge with the whole superstructure
coupled off it, a trolley `slide`, coupled hoist slides, a spreader) authored cold.
The two failures were the high-signal ones, and viewing the renders caught a third
bug the checker passed.

**Headline gap — emissive/material channels are NOT animatable, and authors reach
for it (CAPABILITY, documented).** BOTH the racetrack and the towers authors
independently tried to animate a glow — the towers author wrote
`emission_strength:sin(blink_phase)*8.0` and wired `animate blink_phase`; the
racetrack author wanted an emission pulse and (correctly) fell back to a geometric
workaround. Materials are baked ONCE at build (`apply_finishes`); the animation loop
only keyframes joints/transforms, so a param in a material channel does not pulse
(and bakes at the rest value — `sin(0)=0` → a dark beacon). The cheatsheet's
`animate` rule listed only the geometry-arg prohibition, so "a material isn't
geometry ⇒ it should animate" was a reasonable wrong inference. **Fix:** state the
material-channel exclusion explicitly in `animate`, and give the geometric idiom —
a blinking / pulsing / travelling-wave light moves a bright emissive part with a
joint (slide a lit lens in/out), driven by a phase-offset coupled DOF for a wave.
The cold re-authors both used exactly this (slide a lit sphere/lens) and validated.
(A real material-emission animation channel is a candidate FEATURE — blinking
hazard lights are pervasive in Reroute — left as a decision, not built this round.)

**Material expression precedence (DISCOVERABILITY, documented).** `material …
emission_strength:sin(x)*8.0` parses the `*8.0` OUTSIDE the call → `Material *
Scalar = Scalar`, which then fails `finish with:` as the confusing "got Scalar".
Documented: an arithmetic channel value must be parenthesised `:(sin(x)*8)`.

**Mounting on a swept SOLID (DISCOVERABILITY, documented — 2nd occurrence).** The
racetrack author swept a FILLED `quad` kerb profile (→ a Solid) and mounted the
stripes `on` it → E-SORT "got Solid". This is the same filled-profile-vs-ribbon
trap a console author hit in the surface-mounting bring-up. **Fix:** a callout in
the Mounting section — to mount along a swept strip, sweep an OPEN profile
(segment/polyline) → a ribbon, or mount on a FACE of the swept solid; a filled
profile gives a Solid. The re-author used an open-segment ribbon and validated.

**Drift bug FIXED — `revolve (open profile) |> thicken` crashed (DRIFT, code fix).**
Only surfaced by **viewing the render**: the towers were checker-valid and the build
reported success, but the chimney shells were silently dropped
(`! part … realize failed: 'NoneType' object has no attribute 'modifiers'`). Root
cause: `realize(Path)` returns None (a bare path has no face), and the `Revolve`
realize branch fed that straight into the SCREW modifier — so an open-profile lathe
(the natural "revolve a meridian into a shell, then thicken" pattern) always failed.
This was hit by TWO independent cold authors (probe in the mounting bring-up, towers
now). **Fix:** `_open_profile_obj` builds an edge-chain mesh from the profile points
for SCREW to lathe; regression test `revolve open profile thickens to a shell` in
`test_geo.py`. Towers now build all 27 parts.

**Confirmed working cold (no gaps):** full multi-DOF crane articulation with one
driver coupling many parts; surface mounting on ribbons and curved walls; material
cycling for the kerb/hazard stripes; the geometric travelling-wave / blink idiom.
The "always build AND view" discipline earned its keep — the revolve drift was
invisible to the checker and to a build-success check; only looking at the render
revealed the missing shells.

## Round `r13-r14` — animated MATERIALS + dimension-by-sort / tubular (6 assets)

Two surfaces in one pass. **r13 (animated appearance):** does a cold author reach the
new *material channel* (a `param` fed into a `finish` material's emission/colour/alpha
pulses over frames — incl. a per-element cycle wave), or fall back to the geometric
moving-part blink? **r14 (dimension-by-sort + tubular):** does an outline-vs-fill /
hollow-vs-solid brief find the right construct, and can you mount on a curved/tube wall?

| asset | round | valid (as authored) | verdict |
|---|---|---|---|
| pulse_beacon | r13 | ✅ | correct — single `emission_strength:(f(brightness))` pulse, no moving parts |
| indicator_console | r13 | ✅ | correct — 8-entry phase-offset cycle → travelling chaser wave |
| reactor_core | r13 | ✅ | correct — emission colour+strength animate the caged orb |
| duct_elbow | r14 | ✅ | correct — hollow `annulus`-swept tube + solid flanges |
| orbital_ring | r14 | ❌ E-ARG → ✅ | checker bug (see below); torus + tubular-mounted pods |
| chalice | r14 | ✅-but-WRONG → ✅ | `polygon` dropped z → flat washer; fixed via lint + cheatsheet |

**Headline: the material-channel discovery WORKS.** All three r13 authors reached the
channel unprompted from the cheatsheet alone — `emission_strength:(0.5 + k*p)` +
`animate p`, no geometric-blink fallback. reactor_core even drove emission COLOUR
(per-component arithmetic) + strength together; indicator_console independently found the
full-length **per-index phase-offset cycle list** → a real travelling wave. Verified by
driving the channels and reading the keyframed Principled inputs (beacon 0.5→8; console
slots peak at frames 5,7,9,11 — a wave marching down the row). The cold authors validated
the feature end to end.

### Generalized fixes (3)

1. **`linear … spread … on S` was wrongly E-ARG (checker↔impl drift).** The cheatsheet
   says `spread` (normalized pitch) "works on ANY charted surface" and `grid` allows it,
   but `COMBINATOR_PARAMS["linear"]` omitted it AND the evaluator's linear-on-surface
   layout read only `offset` — so orbital_ring's correct `linear count:N spread:(1/N,0) on
   (tubular …)` was rejected. Fix: add `spread` to `linear` (vocab, single source) and make
   the linear-on-surface branch read `offset|gap|spread` like `grid` (`_chart_layout`). Now
   the author's original spelling validates, builds, and seats pods around the torus wall.

2. **A finish CYCLE wrapped in a transform lost its per-element materials (bug — static AND
   animated).** indicator_console wrote the natural `linear … of {…} |> move |> rotx` — an
   array REPOSITIONED onto the panel. The cycle-detection matched a bare `Group`, but a
   transformed array is an `Xf(Group)`, so the whole merged bank collapsed to the FIRST
   material (1 slot, not 8). Fix: `realize.unwrap_group` peels `Xf` wrappers (accumulating
   the transform) to find the cycle-able Group; `_realize_group_cycled` bakes that transform
   into each item. Now 8 phase-offset materials land and keyframe. Regression:
   `test_cycle_survives_transform`. (This was MY material-animation bug, surfaced by a cold
   author — exactly the eval's job.)

3. **`polygon` silently drops z → flat revolve (valid-but-WRONG, only caught by looking).**
   chalice's cup built cleanly but rendered as a thin flat washer: `polygon` forces every
   point to z=0 (XY plane), so the author's `(radius,0,height)` cross-section flattened, and
   `revolve` lathed a disc. A cheatsheet clarification ALONE did not steer the re-run author
   (they still reached for `polygon` for a "filled" wall section). Fix = **`W-POLYGON-FLAT`
   lint** (a `polygon` point with non-zero z → "polygon drops z; use a `polyline`/`catmull`
   in the XZ plane") + a rewritten revolve cheatsheet note (NEVER `polygon`/`disc` as a
   revolve profile; a closed `polyline` loop lathes a solid wall, an open silhouette a shell).
   A THIRD cold author then produced a correct hollow cup. Regression LINT test added.
   **Bonus true-positive:** the lint retroactively flagged a latent r11 bug —
   `banked_racetrack`'s kerb cross-section was a z-bearing `polygon` (→ a degenerate flat
   kerb); fixed to a filled `quad` (the correct swept profile), kerb is now a raised 3D bar.

### Confirmed working cold (no gaps)
- The material channel (emission/colour/alpha), single-param drive, AND the per-element cycle
  wave — all discovered from the cheatsheet, no geometric fallback.
- Dimension-by-sort: `annulus`-swept **hollow** duct vs `disc`/`cone`/`cyl` **solids**; a
  `disc` swept along a `circle` for a **solid torus**; `tubular on` for curved-wall mounting.

**"Build AND look" earned its keep again:** chalice and the r11 kerb were both checker-valid
and built successfully — only viewing the render revealed the flattened geometry. The
`W-POLYGON-FLAT` lint now makes that failure visible at check time.

### r14 follow-on — periodic charts must WRAP at placement (bug, caught by viewing orbital_ring)

orbital_ring built valid and mounted its pods, but the render showed pods **piled on one
arc**, unevenly. A vertex-angle histogram confirmed ~half the pods clamped into a single
sector at the seam (one bin held ~8× the others). Root cause: a centered `linear` array
runs u∈[−x,+x] about its anchor, and on a PERIODIC tube/torus chart the negative-u frames
must wrap into [0,1) — but `Chart.sample` passed u straight to the sampler, which clamped
negatives to u=0. (The `_layout_overflow` LINT already wrapped periodic coords to test
containment; only the PLACEMENT didn't wrap the same way — a lint-vs-eval drift.) Fix:
`Chart.sample` folds a periodic axis with `u − ⌊u⌋` before sampling (both u and v, so a
doubly-periodic torus wall wraps on both). orbital_ring now shows 12/16 pods evenly around
the full ring (histogram flat: every sector one pod). Regression `test_periodic_mount_wraps`
(a centered linear array on a torus wall distributes with no seam pile-up). Another win for
"build AND look" — the checker, the build, and even the overflow lint all passed; only the
render revealed the clustering.

## Fuzzer — checker↔realize divergences (found by the structured/detail generators)

Extending the fuzzer to emit the appearance/rig/animation/mounting surface + geometry
detail ops turned up a cluster of ops the **checker accepts but the evaluator does not
realize** (part DROPS at build, not a crash) — the checker's surface is ahead of the
realizer, and none of these appear in a buildable corpus asset:

- ~~`fill (<closed path>)`~~ **RESOLVED** — `G.Fill` node + realizer (fill the profile's
  boundary loop → a planar Surface); promoted back into the fuzzer.
- `panelize` / `greeble` / `inset` (`… |> panelize on (planar normal:…) …`) →
  `EvalError: unsupported transform '<op>'` (still open — detail geometry)
- ~~`faces(<solid>)[k]`~~ **RESOLVED** — `G.Faces` node + the missing `_ev_Subscript`
  (each mesh polygon is a face-Surface; `[k]` picks one); promoted back into the fuzzer.
  Eval: generated fill/faces assets build 1/1 + 14/14 ok.

These are genuine realizer holes to close (implement the op) OR — if a construct is not
meant to be realizable yet — a checker gate. Until then the fuzzer's positive generator
deliberately does NOT emit them (see the REALIZER GAPS note in `aitna/fuzz.py`), so every
`fuzz_build` drop stays a real regression signal. Re-adding one to the generator is the
promotion signal that its realizer landed.

Also fixed while extending: `attach X to:<Solid>` type-checked but dropped at eval
(`attach to: must be a Frame or Surface`); `check_attach` let anchor-dim 3 fall through.
Now E-SORT, with a soundness-audit guard + NEG test. Buildable additions that DID land
in the generator: `slide`/`travel` joints, `elbow` rails (all build clean).

## Fuzzer — remaining "missing combinators" triaged (evidence-based)

Probing each remaining op for check+build status split them three ways:
- **Already build (no bug, just unscaffolded)** → now emitted by the fuzzer:
  `connect ringA ringB with strut …`, `place fs of { … }`. (`map` also builds — it
  wants the `count:` form, not a FrameSet.)
- **Real realizer holes (checker-accepts, evaluator-drops)** — `skin` NOW RESOLVED
  (_bm_skin: bridge consecutive profile loops → an uncapped surface; promoted). Still
  open: `panelize`/`greeble`/`inset` (`unsupported transform`, need face-selector detail
  geometry) and `edges(…)[k]` (`unsupported head 'edges'`, the Path-valued sibling of
  faces — its result is consumed as a rail/selector, so it needs sweep/bevel plumbing,
  not just an extract).
- **Unimplemented keyword** — `cinematic` (E-NAME), deferred by design.

Eval: generated assets using the promoted ops build clean — skin 4/4, place 2/2,
connect 22/22 ok, zero drops.

## panelize / inset — implemented as SUGAR (not raw detail geometry)

Reading the forge source (surface_panelize / inset_detail) confirmed these are ADDITIVE
composites on a planar face, not booleans: panelize = a rows×cols grid of raised plates
with gaps (the gaps = panel lines); inset = 4 border bars + a recessed inner plate. Both
implemented as `_xf_panelize`/`_xf_inset` that resolve the face rectangle from the
ANALYTIC AABB (like @center — no realize) and emit the base solid ∪ box parts. So they
reuse the base geometry, cost ~nothing, and closed the checker↔realize divergence for
those keywords. Promoted into the fuzzer (49/49 coverage); eval builds 7/7.
Remaining realizer gaps: `greeble` (needs a seeded scatter → a hash/rand scalar fn) and
`edges(…)[k]` (Path-valued, consumed as rail/selector).

## scatter — the real operator for structured random arrangements (greeble retired)

greeble was retired (an authorship INTENT, not a geometry op). `scatter` names what
actually happens: a structured random arrangement of a real element (or a KIT — hashed
pick per slot) on a face. Standalone combinator (STAMP_HEADS) → a Group; reuses the
on-face chart (surface_chart) + hash. Distribution = jittered grid (even, sparse —
density culls), orientation flush to the normal + yaw snapped (quarter/free), scale:(lo,hi)
band, deterministic per seed (a discrete optimization knob). Built on the hash/rand
foundation. This fixes the "too irregular / random-boxes-random-yaw" problem: the
randomness is only in the DISTRIBUTION; elements + orientation are deliberate. Eval 4/4;
poisson/voronoi remain as future dist: models.

## Round r15-scatter — 3/3 valid + build + look right (100%)

First eval of the `scatter` operator. Three blind/cold/one-shot Sonnet authors (cheatsheet
only, no tools) authored surfaces whose natural construction is a structured scatter of a
real detail kit — `hull_detail_panel`, `debris_field`, `studded_plate`.

| asset | valid | builds | render |
|---|---|---|---|
| hull_detail_panel | ✅ | ✅ 4 parts | even flush axis-aligned detail mix |
| debris_field | ✅ | ✅ 2 parts | organic rocks, free-yaw, scaled |
| studded_plate | ✅ | ✅ 4 parts | even bolts + 2 attached fittings |

**All three DISCOVERED `scatter` from the cheatsheet** and used it correctly, including
things they were unsure of but which worked: named args before `on`/`of` (order-free),
`of { single }` vs `of [kit]`, a `surface` binding as the domain, a `fn`-call inside the
kit, `attach to:(surface @ (u,v))`, `yaw:free` + `scale:(lo,hi)`, and a nice idiom —
multiple scatter passes with different `seed`s to mix detail families. This validates the
operator: the randomness is in the distribution; elements + orientation read as deliberate.

**Headline (discoverability) finding:** all three flagged the SAME uncertainty — the
argument/clause ORDER for scatter (must the named args precede `on`? must `on` sit right
before `of`?). It worked (order is free, like every combinator), but the single-line
cheatsheet example didn't say so. Generalized fix: the scatter entry now states the
clauses/args are order-free and that `of {e}`/`of [kit]` and let/inline/fn elements are
all fine. No code fix needed — 0 validity failures, 0 drift, 0 semantic misses. Minor
non-scatter notes (let-outside-shape, multi-line wrapping) were pre-existing general
cheatsheet gaps, not scatter-specific.

## Round r16-dist — 3/3 valid + build + look right; all discovered dist:poisson

Eval of scatter's distribution models (poisson/voronoi). Three blind/cold authors on
briefs calling for an EVEN, no-clumping, no-grid spread — riveted_bulkhead, cobble_tile,
sensor_freckles. **All three independently reached for `dist:poisson`** (the cheatsheet's
"most even organic blue-noise" line), quoting the exact property the brief needed. 69/69
corpus valid; all build + render evenly-spread with no rows/clumps.

Two discoverability findings (both built fine → cheatsheet clarifications, no code):
- SEATING: scatter lands the element's local ORIGIN on the face, so a centred element
  half-embeds (fine for cobbles, wrong for a box you want sitting on top). Documented:
  model base-at-z0 to sit on the surface, centred to embed.
- COUNT semantics per dist: `count` is a TARGET, not a guarantee — poisson may place
  fewer when the min-spacing can't fit them all. Documented.
No validity failures, no drift, no semantic misses; kept as corpus.

## Round r17-panel — 3/3 discovered the unified `panel` + correct dist

Eval of the unified `panel` operator (panelize retired). Three blind/cold authors:
cracked_hull_plate + foundry_flagstones (organic) and bulkhead_grid (regular). **All
three reached for `panel`** and each chose the right form — `dist:voronoi` for the two
organic briefs (quoting "irregular cells"), grid-default for the regular one. The naming
reframe holds up cold: nobody reached for `panelize` (retired) or an algorithm name. All
build + render correctly (cracked/flagstone plating organic; grid geometrically present).

Discoverability finding (cheatsheet, no code): 2/3 were unsure `depth:` applies to the
voronoi form and what its default is; bulkhead_grid omitted it, so its 0.04 default raise
read faintly on a large panel. Fixed: the `panel` entry now states `depth:` applies to
EVERY dist (default 0.04, bump for big panels). Kept as corpus.

## Round r20 — edge geometry on harder surfaces (boolean-split ∂ / closed-rail seam / curved rim)

Follow-up to r19, targeting the two ∂-resolution bugs fixed this session (boolean-split
face boundary, closed-rail seam mitre) plus curved-face ∂. Three blind/cold authors:
vented_hatch_frame (a holed plate's top rim traced), halo_ring (a seamless torus with a
travelling charge), filleted_drum (a rounded cylinder top rim).

**filleted_drum** ✅ first try — reached for `∂ (planar on body normal:(0,0,1))` then
`bevel … radius:` on the curved cylinder top rim. Builds with a clean soft lip, sharp
bottom. Curved-face ∂ + selective round confirmed from the cheatsheet alone.

**halo_ring** ✅ first try — built the torus as `sweep (disc) along (circle)` and put the
travelling charge on `tubular on torus_body` with `flow`. This is a composition I hadn't
tested: `flow` on a *solid tube wall selected by `tubular on`*, not an edge-swept tube.
It composes — the `aitna_flow` node sweeps 0→1 over the frames and the torus wall carries
the arc-length U (0..1). Renders as a seamless gold ring (closed-rail seam fix holds).

**vented_hatch_frame** — the eval's payoff. First cold author SIDESTEPPED `∂` entirely and
hand-placed a `rect` per rim (outer + hole) at the top z — which only works if you already
know the exact dimensions, and never exercises boolean-split ∂. Root cause was a misleading
cheatsheet line: *"`∂ face` → ONE closed loop"*. For a face with a punched hole that is
wrong — ∂ returns the outer rim AND each hole loop. An author who believes ∂ yields one
loop won't expect it to capture a hole, so they reach for manual rects.
- Also a validity miss: `faces from <Surface>` → E-SORT (the profile was a Surface, not a
  Solid). The error message named the fix precisely; the author's own note flagged the
  same uncertainty. Working-as-intended message.
- **Generalized fix (cheatsheet):** the M1 line now states `∂ face` returns the face's full
  boundary — one loop for a simple face, outer rim + every hole loop for a boolean-holed
  face — with the explicit steer "reach for `∂`, don't hand-place a `rect` per rim."
- **Re-run (fresh cold author) closed the loop:** the new author wrote
  `∂ (planar on hatch normal:(0,0,1))` → both loops → `sweep (disc) along` → a bead on the
  outer edge and the hole edge, nothing crossing the flat top. Valid + builds + renders
  correctly (3 parts, both rims beaded, through-hole open).

Net: 3/3 valid after the fix; two features (curved-rim ∂, tubular-wall flow) discovered
first try; one generalized cheatsheet fix (∂ of a holed face) with a fresh-author
confirmation. All kept as corpus.

## Round r21 — surface mounting (§3.8): the human-facing complement to the mount fuzzing

The mount surface was just machine-hardened (fuzzed: `surf @` seat, sub-patch, sides,
radial/ring/grid/linear `on S`, curved walls). This round asks whether an author can
*discover* those from the cheatsheet. Three design-level briefs (no construct named):
**instrument_console** (a tilted panel with a key grid + a seated gauge + one pressable
key), **vent_collar** (a ring of bolts + fins around a cylinder's curved wall),
**junction_box** (connectors filling the LOWER front + tabs on the back).

Headline: **the core mounting was discovered in every case** — `grid … on (face @ sub-patch)`,
`move (face @ (u,v))` seat, mounting on an opposite cardinal face — all reached for cold. The
misses were around the *edges* of the surface, and each became a generalized fix:

- **`spread` scalar read as a fill-fraction (junction_box, valid-but-WRONG).** The author
  wrote `spread:(0.8, 0.75)` intending "fill 80% of the region"; a scalar `spread`/`gap` is
  the per-element **pitch**, so a 5-wide grid ran 4×0.8 = 3.2 extents across and **8/10 ports
  flew off the face** (W-LAYOUT). Fixes: (1) cheatsheet — a scalar spread/gap is per-element
  PITCH; to FILL a face use a RATIO **range** `spread:(a..b,c..d)` or a bare grid; (2) the
  W-LAYOUT message now says so when a `spread`/`gap` overruns. **Fresh author (v2) closed the
  loop:** used a bare grid on a sub-patch → zero W-LAYOUT, ports on the lower front, tabs at
  the corners. (v2 also dropped the invalid `finish (cylindrical on <array>)` the first author
  tried — a whole-array finish is correct.)
- **Hand-placed world `radial` ring instead of mounting on the wall (vent_collar, valid-but-WRONG).**
  Both the first author AND a fresh re-run (v2) hand-placed `radial count:N radius:r of {…}` in
  the world XY plane and then had to *guess the frame's local axes* — both guessed wrong, so
  bolts/fins collapsed to z≈0 facing sideways instead of ringing the wall at height. Two fixes:
  (1) cheatsheet — a "fittings on a curved WALL" idiom: mount on `cylindrical on cyl` (the angle
  axis wraps, `+Z = n̂`, height = `v`), don't hand-place a world ring; (2) a real capability +
  divergence fix — `cylindrical on (annulus/disc |> extrude)` (the *natural* hollow-collar form)
  charted as a cylinder wall now instead of check-passing then build-E-CAP'ing (only a bare `cyl`
  charted before). **Fresh author (v3) closed the loop:** reached straight for
  `linear count:12 on (cylindrical on collar_band) spread:(0..1, v..v)`; with the chart extension
  the bolts + fins now seat flush + outward around the wall at height.
- **`bevel`/`round` on a `loft`/`revolve` wrongly E-CAP'd (instrument_console, incidental).** The
  console's wedge cabinet was a `loft |> bevel`; the checker rejected it ("bevel needs Edges — a
  smoothed/field solid has none") though the realizer bevels/rounds/`edges`-sweeps a loft/revolve
  fine (verified). `loft`/`revolve` solids were returning `T(SOLID, FIELD)` — missing the
  `EDGES` facet that extrude/sweep/hull carry. Fix: add `EDGES` to both (not `FACES` — a loft's
  face-mount chart isn't implemented, and `bevel`/`round`/`edges` need only `EDGES`, so
  `planar on`/`faces` stay statically gated → no new divergence). instrument_console is now valid
  and builds (grid on sub-patch + `@`-seated gauge + slide-jointed hero key all render).

Guessing-notes worth keeping (recurring cheatsheet ambiguities): does `move (surf @ (u,v))`
also *orient* to the chart normal or only translate (both authors seating a single part asked);
and the local-axis convention of a *bare* `ring`/`radial` frame (which local axis points out /
is axial) — the root of the vent_collar misplacement, now sidestepped by steering to wall mounts.

Regressions: run_tests `r21_bevel_loft_revolve` + `r21_mount_on_extruded_band` (POS),
`E-CAP planar-mount on a loft` (NEG, divergence guard); geo `test_mount_on_extruded_band`.
Corpus: v1 assets kept (instrument_console valid after the fix; junction_box/vent_collar tagged
as the valid-but-wrong data), plus junction_box_v2 / vent_collar_v2 / vent_collar_v3 re-runs.

### r21 capstone — `planar on solid` now tracks the host's ROTATION

Chasing the console's articulated key (the one composition NO author nailed) uncovered the
serious gap behind it: `chart._planar_on_solid` charted the host's WORLD AABB with the literal
`normal:` argument, so it tracked translation but IGNORED rotation — a `planar on <tilted
panel>` frame came out world-`+Z`, not the tilt. That is why the console author hand-rolled ~20
lines of `sin/cos` to seat + depress the hero key: there was no clean path (and `attach`/`joint
to:(panel @ uv)` inherited the same world-`+Z` normal). Fix: chart the face in the host's LOCAL
frame (peel the transform, `_geo_aabb` of the base) then `.transformed(mat)` — exactly what the
curved selectors already do; `normal:` now names a face in the host's own frame and the chart
carries the tilt. Axis-aligned / moved hosts are byte-identical (verified: seated n̂ world-Z for
flat/moved, and every existing planar mount + the fuzz build held). A rotated panel now charts
its real face: `attach key to:(panel @ uv)` seats on the tilt and `joint slide of key to:(panel
@ uv)` depresses along the tilted normal (measured joint axis = the panel normal exactly) — the
brief's composition with zero trig. Cheatsheet documents both (rotation tracking + the
seat-and-depress idiom); geo `test_planar_chart_tracks_rotation` guards it (68 geo).

## Round r22 — inner-wall discoverability PROBE → `facing:inward|outward`

An API-design probe: three cold Sonnet authors asked to put ribbing / a glowing coating / guide
pads on the INSIDE of a hollow tube, with NO inner-wall syntax given — to see what they reach for.
Three divergent reaches, all informative:
- **inner_rib_pipe** (geometry): reached for a hand-placed WORLD RING (`place (ring radius:inner)`),
  the fragile axis-guessing pattern — no selector exists.
- **glowing_bore_bushing** (material): reached for boolean provenance `finish (faces from bore)` —
  a real route, but only because the hollow was a boolean; useless for the sound `annulus |> extrude`.
- **inner_track_ring** (mount): reached for the right selector + a sub-patch, GUESSING `v=0.5` is the
  inner equator — and **verification showed the guess is WRONG** (pads landed on the outer equator,
  2.62 not 2.18): a silent wrong-side landmine.

Unanimous signal: all three independently wished for a `facing:inward` / `inner:true` / `side:inner`
qualifier — the concept was unanimous, nobody reached for `wall:`, and they used "inner/inward/facing"
language. Implemented **`facing:inward | outward`** (default outward) on the curved-wall selectors:
- MOUNT (chart): `cylindrical on (annulus|>extrude) facing:inward` and `tubular on (annulus-swept)
  facing:inward` chart the INNER bore wall (radius = annulus inner, normal flipped to face the axis);
  a solid host / cone / sphere → E-CAP (no chartable inner wall).
- FINISH (render): the SAME `facing:` filters realized wall faces by normal-vs-axis, so `finish
  (cylindrical on bore facing:inward) with:m` paints only the bore — on ANY hollow (boolean OR
  annulus-extrude), no `faces from` handle. Single-sourced selector ⇒ one spelling for both.
Enum plumbed through POLICY_ENUM_KEYS (checker), `_enum_word` (evaluator); bad value → E-ARG. Guards:
geo `test_facing_inner_outer_wall` (mount splits inner<0.45 / outer>0.55 + finish paints only the
bore + solid E-CAP), run_tests POS `r22_facing_inner_wall` + NEG `E-ARG facing`. Cheatsheet documents
it. NOTE: the solid-torus inner-EQUATOR case (author 3) is a v-region of one skin, NOT a distinct
wall — `facing:` doesn't address it; that still wants the `tubular` v-seam convention documented.

## Round r23 — the new mount surface (facing:inward hollow bore / align / revolve-shell interior)

Eval of this session's mounting additions. Three cold authors:
- **bore_roller_sleeve** (rollers on the INSIDE of a bore): ✅ first try — reached for
  `annulus |> extrude` (avoided the boolean, per the cheatsheet note) + `cylindrical on sleeve
  axis:(0,0,1) facing:inward`, AND the matching `finish (… facing:inward)`. Builds; rollers seat
  on the inner wall reaching inward. The r22 probe's wished-for `facing:inward` is now real AND
  discoverable from the cheatsheet's worked example.
- **parked_tool_arm** (an articulated arm RESTING in a cradle but independent of it): ✅ first try
  — reached for `arm |> align (<frame>)`, explicitly contrasting it with `attach`'s parenting.
  Builds; `attach_parent = {}` (the arm is genuinely independent — no tree edge — while keeping
  its own shoulder/elbow/wrist joints). The `align` op + its no-parenting intent landed cleanly.
- **dish_sensor_bowl** (bumps on a bowl's CONCAVE interior): ✗ — the discoverability miss. The
  author built a SOLID bowl (revolved a closed profile) and fell back to a hand-placed world
  `ring` + `roty pi` flip because — per their notes — they didn't know `facing:inward` applies to
  a revolved shape, and the cheatsheet only showed revolve-`facing:` on a vase, not a bowl. Two
  problems compounded: (1) `revolve (closed polyline) |> round` E-CAP'd (`round` of a curved
  shell); (2) they never connected "bowl interior" → "a revolve SHELL you mount on with facing:".
  - **Generalized fix (cheatsheet):** the revolve-`facing:` note now spells the bowl/dish/dome
    case out — revolve the wall's OUTLINE (a `polyline`/`catmull` Path → a SHELL Surface by SORT,
    both faces mountable), then `grid/radial … on (revolve (polyline […]) tau) facing:inward`;
    and don't `round` a curved shell (it needs none to mount). Idiom verified to build.
  - **Re-run (fresh cold author) closed the loop:** dish_sensor_bowl_v2 reached straight for
    `catmull |> revolve tau` (shell) + `radial … on (bowl_shell) facing:inward` on the concave
    interior. Valid + builds; only a residual non-fatal W-LAYOUT (its `radial radius:0.40`
    overran the doubly-curved chart — a spacing-tune, correctly flagged, not an error).

Net: 2/3 of the new constructs discovered first try (hollow-bore `facing:inward`, `align`); the
third (revolve-shell interior) fixed with one generalized cheatsheet clarification and confirmed
by a fresh author. Also a minor author note worth keeping: whether the `align`ed value should be a
`part` or a `let` (declaring both a source `part` and the `align`ed `part` risks a double mesh).
Corpus: v1 assets kept (bore/arm valid; dish_sensor_bowl tagged invalid — round-of-shell) + the
dish_sensor_bowl_v2 re-run.

## Round r24 — rig-preserving mirror (of/with), transform-law guarantee, and the two new lints

Eval of the mirror stamper rewrite + the "true mirror image" behavioral promise + W-ANIM-LCM /
W-WHERE-REST. Four cold authors, all four VALID with zero diagnostics — the interesting layer
was entirely downstream (build + look), which caught **two checker/evaluator drift bugs** in
machinery the checker had accepted for 23 rounds.

- **ornithopter_drone** (mirror-twin wings, unison beat): ✅ first try — reached for
  `mirror axis:x of { wing(flap: beat) |> move (…) }` with the wing as its own jointed
  sub-shape. GIF: both wings beat up/down in perfect reflected unison. Author's guess —
  "can a sub-shape param be BOTH a coupled-DOF driver and an instantiation binding?" — is
  yes, and their asset proves it end-to-end.
- **strider_mech** (antiphase gait, both knees same anatomical way): source ✅ first try —
  the literal target idiom `mirror axis:x with { i: index -> leg(walk_phase: stride + i*pi)
  |> move (…) }`, leaning on the cheatsheet's mirror promise for the knee direction. But the
  build was FROZEN SOLID — which exposed drift bug #1: **file-scope `fn`s were invisible to
  the evaluator inside shapes** (`_maybe_fn` never chased `Env.outer` the way `lookup()`
  does). Checker-valid `fn gait(…)` drivers hit `unsupported head` → the bare
  `except EvalError: pass` silently froze every joint at 0; the same miss silently SKIPS
  parts in geometry contexts. Never seen before only because no prior corpus asset used a
  file-scope `fn`. **Fixes (all generalized):** `_maybe_fn` falls through to the outer env
  (fn body still evaluates in its defining scope); the swallowed DOF failure now prints
  `! joint '…' dof frozen at 0: …` (a frozen rig must be loud, it reads as an animation
  bug); regression tests for both contexts (falsified: CAUGHT with the fix reverted).
  After the fix, the UNCHANGED author source walks: probe measured exact antiphase
  (thigh swings ±equal-opposite per frame) and same-sign knee fold on both sides every
  frame — the transform-law guarantee holding through a cold author's program.
- **carnival_marquee** (three rates, one clean loop): ✅ first try — and the W-ANIM-LCM
  datum came out better than a fired lint: the author PRE-EMPTIVELY chose the divisor
  chain (1.2/2.4/4.8s), citing the cheatsheet's period-blowup warning. The lint's
  guidance taught at authoring time; zero diagnostics needed. GIF shows both spins at
  distinct rates (lamp pulse is a material channel — invisible in Workbench, expected).
- **tuned_silo** (param proportion rule captured in-model): ✅ reached for `where
  body_height >= 2 * (2 * body_radius)` unprompted, defaults satisfying it (the
  W-WHERE-REST happy path). But the dome cap was skipped — drift bug #2: **`halfspace` is
  in the cheatsheet/opsem/checker vocab but the evaluator never implemented it.**
  **Fix (generalized):** `_call_halfspace` implemented (accepts `plane normal:… at:…` or a
  frame anchor; fills the side the normal points into; realized as a large bounded slab);
  regression test falsified. The unchanged author source now builds the flush dome.

Cheatsheet folds from the authors' guessing notes (all three were real gaps): the mirror
bullet now states EVERYTHING in the block reflects, transforms included (write one positive
offset, never derive a signed offset from `i`); `where` now says the rule travels with the
model into later automatic tuning; `halfspace` now shows its calling form + the cap/crop
idiom inline.

No re-author runs needed: both failures were machinery drift, not cheatsheet gaps — the
authors' one-shot sources were correct as written and build correctly after the fixes.
Score on the new surface: 4/4 valid, 4/4 semantically correct post-fix, mirror tiers and
both lint surfaces discovered/pre-empted cold. Residual corpus datum: strider's head sensor
floats slightly off the hull (placement looseness, not machinery).

## Round r25 — revolve semantics, halfspace, shared proportions (post-fold surface)

Four cold authors on the surfaces changed since r24. 4/4 VALID; the interesting layer was
again downstream, where the build-and-look step caught one silent-wrong build and the
diagnostics layer proved its worth twice.

- **turned_vase** (lathed silhouette): ✅ the intended idiom, first try — a closed-ish
  catmull generatrix in the XZ plane (`(radius, 0, height)` points, both walls + rim)
  `|> revolve tau`. Renders as a genuinely elegant vase. The author's guessing note was
  GOLD: the cheatsheet's revolve summary line contradicted its own worked example
  (open/closed → Surface vs "closed loop → solid wall"), and pulling that thread exposed
  that the OPSEM's revolve/loft rows still said `Path{Closed} → Solid` — stale remnants
  contradicting the shipped r14 dimension-by-SORT law (and its conformance test).
  **Generalized fixes:** opsem rows + cheatsheet `Closed` line rewritten to the sort law;
  checker now types a CLOSED-loop lathe as a watertight shell WITHOUT OneSided (opsem
  §3.4 only makes open-profile results OneSided), so I-DOUBLE-SIDED no longer misfires
  on torus-like lathes (falsified: reverting the branch re-fires it). The vase's own
  I-DOUBLE-SIDED stands — its profile is open (near-closed), and an open double-wall
  shell genuinely back-face culls inside.
- **landing_halo** (flat glowing ring): ✅ reached for `annulus inner outer` directly —
  the construction I-REVOLVE-BAND exists to steer toward, chosen cold with an explicit
  "deliberately did not extrude" note. Material-channel pulse for the glow. The r24
  cheatsheet folds are teaching.
- **sheared_monolith** (angled slice): the round's headline. The author found `halfspace`
  and reasoned the kept-side convention correctly — but wrote the natural spelling
  `halfspace normal:(…) at:(…)` instead of the documented `halfspace (plane …)`. The
  checker accepted it (named args uninspected), the evaluator silently fell back to the
  DEFAULT plane, and the "sheared" monolith built as a plain flat-topped block — valid,
  clean diagnostics, wrong geometry. **Generalized fixes:** the direct named form is now
  a first-class spelling (evaluator binds it; checker sort-checks normal:/at:; cheatsheet
  shows it as primary and states the (p−at)·n ≥ 0 rule the author asked for). Falsified;
  the author's unchanged source now builds the correct shear (measured Δz −0.239 vs
  −0.24 expected).
- **telescoping_mast** (shared taper + one control): ✅ valid; the single `taper_ratio`
  law drove all sizes (via chained lets — no file-scope `fn` reached for; discoverability
  datum, not a failure) and five coupled slides all ride one `extend`. The GIF shows the
  composition miss: the segment stack lifts off the base as one block — the slides were
  authored as SEPARATE subtrees instead of nested `on` each other, so strokes don't
  accumulate. The existing I-MOUNT improvement lint fired SIX times diagnosing exactly
  this ("nest the upper into the lower joint's `of` target") — machinery already steers;
  kept as corpus data. Author's slide-anchor guess (anchor at the placed position, DOF
  adds along it) was correct.

Score: 4/4 valid; 3/4 semantically correct as authored; the 4th correct after the
halfspace named-form fix, no re-author needed (the miss was machinery, not cheatsheet).
Diagnostics scoreboard this round: 1 misfire fixed (I-DOUBLE-SIDED on closed lathes),
1 confirmed working as designed (I-MOUNT × 6 on the mast), 1 steered-construction
confirmed chosen cold (annulus over off-axis revolve).

### r25 addendum — the I-MOUNT FIX-LOOP test (is the lint guidance itself well written?)

A cold one-shot FIXER (cheatsheet + the v1 mast source + the verbatim I-MOUNT output;
no tools) was asked to apply what the diagnostics call for. Result: **the lint text
passed.** The fixer went straight to the nested chain (`raise_1 … on raise_0`, …),
citing "nest the upper into the lower joint's `of` target" as directly actionable
("no guessing needed") and cross-confirming the `on` syntax from the cheatsheet's
chains section. Verified mechanically: v2 checks VALID with ZERO diagnostics (all six
I-MOUNTs gone), and the pose probe shows true accumulation — per-segment world rises
0.96 / 1.92 / 2.89 / 3.85 / 4.81 (strictly increasing, stack rides together) vs v1's
uniform 0.96-everything block-lift. The GIF telescopes.

Residual (and the real new finding): BOTH the v1 author and the fixer wrote
`-> s = extend` assuming a slide's DOF is a FRACTION of its anchor rail — it is an
absolute distance along the axis (the rail's length never scales motion), so the
extended segments open small gaps. Two independent authors making the same wrong
guess = a cheatsheet gap, not an author failure. **Generalized fix:** the slide
joint line now states the distance semantics and the proportional-stroke idiom
(`-> s = extend * stroke_len`). Corpus: telescoping_mast_v2 kept alongside v1.

## Units-by-sort for slide/travel DOFs (the r25 fix-loop finding, promoted to a language law)

Two independent cold authors assumed a slide's `s` was a fraction of its anchor rail;
it was an absolute distance. Verdict (Alex): a SYNTAX gap, not a docs gap — resolved
the same way as fractional (u,v) vs absolute surface anchors: **units by sort**.

**The law** (opsem § joints; single-sourced in `aitna/units.py`, consumed by BOTH the
checker and the evaluator so warning and behavior cannot disagree): a `ratio` DOF is a
FRACTION of its anchor rail/path (0→1 = the whole extent, resize-robust); `distance`/
`length` is ABSOLUTE units along it. Kind is read from the DOF annotation or inferred
through coupled-expression arithmetic (unitless literals coerce; ratio×distance →
distance; distance/distance → ratio; names bound by other joints' DOF declarations
resolve too). Undecidable → historic default (slide absolute, travel fraction) +
**W-DOF-UNITS** telling the author to type the driver. Scaling happens at the joint-row
source, so dof_values/rest/keyframes/export and the instancing slide-rescale (a
fraction × a rescaled rail IS the rescaled distance) inherit it with no per-site cases.

**Corpus audit** (every slide/travel across programs, lib, and the shipped game
assets): game conveyors all ratio-travel → UNCHANGED (no GLB re-export). 17 slide DOFs
across 7 assets flipped to fraction; re-rendered and inspected all 7:
- RESTORED-TO-INTENT: conveyor_segment (its `s: ratio in 0..1` carrier finally rides
  the WHOLE track), telescoping_mast v1+v2 (v2 now telescopes with proportional
  strokes — the r25 inter-segment gaps closed), stamp_press ram, instrument_console
  key press, harbor_crane spreader trims, banked_racetrack lens pop.
- CONFORMED: cooling_towers' beacon lens (`blink * 0.36`) had explicit absolute
  intent in its comments — now `blink * lens_lift` with a typed `lens_lift: distance`,
  restoring the 0.36 rise, lint-clean. NOTE (honest attribution): the collar-stripe
  repair visible in its re-render is NOT this change — the old GIF predated the
  material-cycle-survives-transform fix; the audit re-render surfaced weeks of
  accumulated fixes (this was the "poor authoring" the asset was blamed for).
- Only 2 W-DOF-UNITS corpus-wide, both genuine: block_and_tackle's untyped travel
  driver and loader_arm's made-up `grip_travel` kind.

Incidental catches: harbor_crane has a pre-existing unbound `slew` driver that the new
frozen-DOF warning now makes loud (its mast never slewed); and `param e` is silently
shadowed by Euler's constant (CONSTS resolve before params in Env.lookup) — a
name-shadowing lint is a good future candidate. Tests: 5-case units test + 4
conformance entries, all falsified against a forced pre-law decider.

## Round r26 — units-by-sort in the wild (+ constants, + the named-args drift again)

Four cold authors on the units-by-sort law, one fix-loop on W-DOF-UNITS. 4/4 VALID,
ZERO W-DOF-UNITS from cold authors — the law taught itself from the cheatsheet clause.
All three units intents verified NUMERICALLY, not just visually:
- **drawer_cabinet** (fractional full-extent): rails sized per-drawer, one ratio driver,
  cited "UNITS BY SORT" by name; measured strokes exactly each drawer's own runner
  (0.481/0.404/0.308 = peak × 0.50/0.42/0.32). Also used a shape-body `fn`.
- **boom_crane** (the r25 mast failure class): nested `on`-chained slides + rails sized
  to per-section strokes + `where` separation guards — measured compounding exact to 4
  decimals (C travel = B travel + C stroke). CAVEAT for the score: the brief said
  "rides ON the section below", which leans toward the `on` keyword; discount the
  discovery datum accordingly (the drawer/pile results are unled).
- **pile_driver** (absolute): `stroke: distance in 0..0.45`; measured lift IDENTICAL
  (0.4329 = peak × 0.45) at frame_height 2.5 AND 5.0 — absolute and resize-invariant,
  as briefed.
- **nautilus_ornament**: reached for `phi` BY NAME; deliberately worked around the
  missing power operator with exact `sqrt(sqrt(phi))` (4 chambers/turn chosen BECAUSE
  4=2²) — a conscious language-gap find (DEFERRED: `pow`/`^`). Renders as stepped
  golden-growth arcs (authorial simplification, fine).

MACHINERY FINDS (all fixed, falsified):
- **sector named-args IndexError** — `sector radius:… a0:…` was checker-valid but the
  evaluator read raw positionals and CRASHED (the same named-vs-positional drift class
  as r25's halfspace, one layer down). Generalized fix: the planar prims + closed paths
  (disc/quad/ngon/annulus/sector/circle/rect) joined vocab.PRIM_PARAMS and route
  through _pargs — ONE table now feeds checker validation and evaluator binding for
  every primitive. The unchanged author source builds.
- **constant kinds** — block_and_tackle's `phase / tau` warned W-DOF-UNITS though it's
  statically an angle/angle ratio; CONST_KINDS (circle constants = angle, proportion
  constants = unitless) + same-kind-quotient → the warning resolved as a FALSE
  POSITIVE, vindicating the original author. Precedence honors the shadowing law
  (declared names first). Corpus warnings now: loader_arm only.
- **shape-body `fn`** — TWO authors independently hedged on its legality and threaded
  every dimension explicitly. It IS legal and closures capture the shape's params/lets
  (verified end-to-end); the cheatsheet now says so.

FIX-LOOP (W-DOF-UNITS on loader_arm's made-up `grip_travel` kind): the fixer chose
`distance`, correctly inferring intent from the non-unit rail + small domain, and the
fix is byte-equivalent in behavior (units absolute, domain 0..0.08, zero diagnostics).
Verdict: the lint text is actionable; its one soft spot is that it names both options
without helping pick — acceptable (picking needs design intent) but the fixer's note
also revealed a mild misread ("motion is always s·(b−a)") worth watching in future
rounds. Datum: I-MOUNT fires ×3 on the drawers' legitimately-independent parallel
slides — hedged wording covers it, but a shared-driver + parallel-axes exemption would
cut the noise (candidate, not urgent).

## Round r27 — seating on a face (validating the construction-local chart-basis fix)

Surface under test: the construction-local planar chart basis (top/side-face `attach …
at:(u,v)` seats a part SQUARE, no hidden −90° yaw) and the bilateral-mounted-assembly
composition. Four cold authors: **4/4 VALID, 4/4 render correct.**

**Headline gap — DISCOVERABILITY, not correctness: 0/4 authors used face-mounting at
all.** Every author routed AROUND the chart machinery the fix governs, and each solve
was independently correct:
- **junction_box** — bare `box min/max` coords (coaxial stack); author saw `attach`
  but judged it "unneeded indirection here."
- **cardreader_desk** — `linear count:3 offset:… |> move`, hand-computed the right-shift
  and the Z-seat; correct row, right-shifted, resting on the top.
- **weather_station** — `place (ring count:4 radius:0) of {vane}` rotational fan (four
  side faces by 90° symmetry); explicitly sidestepped per-face `attach`, and flagged not
  knowing whether `attach to:(planar on X normal:N)` **defaults to center**.
- **camera_dolly** — `mirror axis:y of { wheel_arm |> move … }`; produced a genuine
  reflected pair (verified in render), attach-free.

So the basis fix is **correct-when-used** (pinned by `test_planar_chart_basis`) but cold
authoring rarely reaches the construct — for simple seats, bare coordinates feel lower-
ceremony. Probed the center-default question: `attach B to:(planar on A normal:N)` with
NO `at:` is `E-DOF` ("add `at:(u,v)`") — there is deliberately no bare-Surface center
default. The error is clear, but a BLIND/one-shot author never runs the checker, so the
uncertainty just becomes avoidance.

**Generalized fix (cheatsheet).** The "Seating one part" section documented `attach e
to:(surf @ (u,v))` but never showed the WHOLE host-face idiom, so authors didn't connect
`planar on host normal:N` → `attach`. Added: (1) a concrete table line
`attach cover to:(planar on plate normal:(0,0,1)) at:(0.5,0.5)` and (2) a "Seating on a
HOST'S face — the canonical idiom" note stating **center = `at:(0.5,0.5)`**, that a face
seat REQUIRES a chart coord (no bare-Surface default → `E-DOF`), and that the seat lands
SQUARE (roll:0 aligns B's +X/+Y to the face's own in-plane axes — top → +X/+Y, +X side →
+Y/+Z — **no hidden yaw**). That last clause is exactly the construction-local basis
guarantee, now surfaced in the cheatsheet.

**Fix-loop CLOSED (nameplate_box, fresh cold author, improved cheatsheet).** A single
oblong nameplate on a control box's right-hand (+X) side face. The fresh author reached
STRAIGHT for the idiom — `attach nameplate to:(planar on enclosure normal:(1,0,0))
at:(0.5,0.5)` — and cited the new "+X side → +Y/+Z" clause to reason about orientation.
Render: the plate seats centered, proud, and **square/level** (long edge horizontal, no
yaw) — the seat the old basis would have yawed 90°. So the round both (a) surfaced the
discoverability gap, (b) closed it with a generalized cheatsheet fix, and (c) validated
the chart-basis change through natural authoring, not just the unit test. No code change,
no new lint; regression coverage = `test_planar_chart_basis` (basis) + this corpus asset.

Residual (candidate, not urgent): the cheatsheet states the side-face axis mapping but has
no worked example of a non-square part on a SIDE face; nameplate_box's author derived it
correctly but noted the absence. A one-line side-face example could pre-empt it. All five
assets kept as corpus; checker 308, IR/eval/geo/rig-parity all-pass under Blender 5.1.2.

**Follow-on capability (2026-07-05): `face @ center` sugar.** `@ center` resolved for
`solid`/`group` but NOT for a face chart (`surf @ center` → `E-NAME`), even though it's
the natural spelling for "the middle of the face". Wired it: `_ev_At` routes a Surface's
`center`/`centre` to the chart `(0.5,0.5)` sample (real face normal + tangents, NOT the
flattened centroid frame), and `_inf_At` returns `T(FRAME)` for `SURFACE @ center` so the
attach reads it as a 0-DOF seat. `face @ center` is now byte-identical to `face @ (0.5,0.5)`
(verified: same seat matrix). Cheatsheet teaches it as the seat-centre sugar. Tests:
`attach_to_face_center_keyword` POS (checker) + `@ center == @ (0.5,0.5)` mesh equivalence
(test_eval). checker 309, all suites green.

## Round r28 — the `@ center` sugar and the `%` ratio literal (both DISCOVERED first-pass)

Validating two just-added spellings — `@ center` (face-chart-centre seat) and `%`
(`20%` = ratio 0.2). Three cold authors, briefs inviting a dead-centre seat, a fractional
position along a face, and a ratio DOF resting at a fraction — no construct named.
**3/3 valid, 3/3 correct, and BOTH spellings reached on the first cold pass** (unlike
r27, where the face-mount construct was avoided entirely — the cheatsheet edits closed it):
- **access_panel** — `attach hatch_cover to:(plate_front @ center)`. `@ center` used
  directly for the dead-centre hatch; renders square and flush.
- **progress_sign** — BOTH forms of `%`: a `param indicator_offset: ratio in 0..1 = 20%`
  AND the inline chart coord `at:(indicator_offset, 50%)`. Indicator lands at exactly 1/5
  along the bar (translation `(-0.48, 0.03, 0)` — verified numerically; it's occluded on
  the back-facing +Y front-face in the fixed render camera, a viewing-angle artefact, not
  a placement bug).
- **damper_valve** — `-> close: ratio in 0..1 = 25%` for the quarter-closed rest, on a
  slide whose rail length IS `duct_width` (resize-invariant). Renders with the gate
  covering the left quarter of the opening. `%` in a DOF default reads cleanly.

So both features are discoverable AND correct with no fix-loop — the loop closed on the
authoring pass itself.

**Generalized fix (recurring finding, HIGH signal): `cube` centring was undocumented.**
All three r28 authors — plus cardreader_desk/junction_box in r27 (5 authors, 2 rounds) —
independently flagged that the cheatsheet lists `cyl`/`cone`/`prism` as origin-centred but
never says so for `cube`; each inferred it by analogy and noted their whole coordinate/seat
math rides on the guess (a wrong guess silently misplaces everything). Line 69 literally
enumerated the centred prims and omitted `cube`. Fixed: the cheatsheet now states
`cube s`/`cube (w,d,h)` is CENTRED (±w/2… like cyl/sphere, UNLIKE `box`'s two corners), with
the flush-seat tip (`box (…,0)(…,t)` so the back sits at the origin). No re-run needed —
authors already inferred it correctly; the fix removes the stated uncertainty, it wasn't a
failure. Residual (r27 carry-over): the face-chart axis mapping is spelled out for +Z/+X
only; progress_sign's author extrapolated +Y correctly but noted the gap — a per-face line
would pre-empt it.

Assets kept as corpus. Tests for the features live with their commits (POS/NEG + value/sort
for `%`; POS + mesh-equivalence for `@ center`). checker 313, IR/eval/geo/rig-parity all-pass.

## Round r29 — attach distributes over a stamp (opsem §5.3); does the feature SURFACE?

Validating the just-shipped attach-distribution (a seat on a `mirror`/`ring`/… of a rigged
sub-shape distributes per copy: `Ti = Mi·S·Mi⁻¹`; `by:sub.anchor`; per-copy root-seat IR).
Three cold authors, briefs each needing ONE articulated limb repeated symmetrically and
mounted on a body: a 4-legged walker, a mirror-armed twin lamp, a 6-blade iris vent. No
construct named. **3/3 valid, 3/3 build clean (no drift), 3/3 rigs + renders correct.**

The headline result is a DISCOVERABILITY finding, not a bug: **none of the three reached for
`attach`-distribution — all three used the cheatsheet's already-endorsed stamp+baked-move
idiom instead** (`mirror axis:y of { mirror axis:x of { leg |> move } }`; `mirror axis:x of
{ arm |> move }`; `map count:6 with { i -> blade |> rotz(i·τ/6) }`). That idiom is simpler
and correct for these briefs, and the mirror pseudovector law did its job: strut_walker's
left/right legs share hinge sign (swing together), hangar_lamp's arms tilt symmetrically,
iris_vent's six blades hinge tangentially. So distribution's real niche is narrower than the
briefs assumed — it earns its keep only when the mount is a DERIVED surface frame that must
track host params (`attach … to:(face @ (u,v))`), not when a literal `move` will do. A future
round wanting to force its discovery must demand parametric mount-tracking (resize the host,
the limbs follow), which a hand-baked offset cannot satisfy.

**Generalized fix (strut_walker's explicit guess):** the cheatsheet showed only `mirror
axis:x` and one flat mirror — the author inferred both `axis:y`/`z` and mirror-NESTING (a
mirror of a mirror for 4-fold symmetry) and noted the whole four-corner layout rode on the
guess. Fixed: the mirror bullet now states `axis:` is `x|y|z` and that mirrors compose, with
a nested four-quadrant example. Authors already inferred it; the edit removes the stated
uncertainty. (hangar_lamp flagged residual uncertainty about whether attaching mirrored
copies to one target collapses them — answered by opsem §5.3 / the cheatsheet distribution
note, but they sidestepped it via the move idiom, so it stays a note not a failure.)

Assets kept as corpus. Distribution's own conformance lives with its commits (by:anchor +
ring bpy tests, root-seat IR test, opsem §5.3). checker 316, IR/eval 523/geo/rig-parity all-pass.

**Follow-up (2026-07-05, Alex's steer — reframes the "baked-move is fine" conclusion above):**
the round read the authors' baked-move preference as benign. It is NOT, under the forge
OPTIMIZER: `build.py` nudges build params, and a literal `move` to a host's surface
coordinate bakes numbers that don't co-vary — the mounted part silently drifts off the face
(floats or sinks) as the host is perturbed or resized. `attach to:(host @ (u,v))` re-samples
the host's actual geometry each build, so the seat tracks for free. So attach-over-raw-move
is the RIGHT DEFAULT for mounting one part on another, not a niche — the r29 authors reached
for the fragile idiom precisely because the cheatsheet endorsed the move without flagging its
fragility. **Generalized fix:** the cheatsheet now leads the attach section with a ⚠ steering
authors to `attach` over a hand-typed `move` for seating on a host (the move stays fine for a
symmetric ± spread / stack height in the shape's OWN frame), and the mirror baked-move note
cross-references it. Related backend follow-on filed in DEFERRED: `attach` auto z-fight offset
(a sub-mm `+n̂` lift the RELATION can add automatically — a raw move cannot — another reason to
prefer attach for flush seats).

## Round r30 — parametric mount-tracking (the retest r29 called for)

r29 ended by naming the one brief shape that would force attach-discovery: make the HOST
resizable and REQUIRE the mounts to track. r30 does exactly that — an adjustable-height rack
with a stack of shelf brackets, a variable-length mast with sensor pods, a resizable four-leg
walker. A hand-typed literal `move` cannot satisfy these (it won't follow the resize); only a
relational seat does. **3/3 valid + correct + tracking after fixes** — and the headline is the
inverse of r29: **under this pressure nobody baked a literal offset.** Two authors reached for
SURFACE-relative `on S` grid mounting (`grid rows:n cols:1 on (planar on upright …)`, `… on
(cylindrical on pole …)`) — the grid fills the face's 0..1 chart, so the stack re-spaces itself
at any host size — and the third derived its corner offsets from the body's own size params
(`move (body_len/2 - inset, …)`), a params-tracked move the cheatsheet explicitly sanctions.
Verified by building each at two sizes: rack brackets re-space over upright ±0.9→±1.5, mast
pods stay distributed, strider legs track corners ±0.48→±1.08. The mount surface is discoverable
once tracking is actually required.

Three generalized fixes (each a real gap the pressure exposed):

- **DRIFT — `cylindrical on (cyl |> bevel)` E-CAP-drops at eval though the checker passed.**
  sensor_mast beveled its pole cosmetically; the chart's host resolver peeled `Xf`/`Shell` but
  not `Bevel`, so a beveled cyl was "a derived solid with no recognized wall" and the pods
  silently vanished. Fix: `chart._peel_xf` now peels `Bevel` too (a bevel is an edge treatment,
  not a new solid — the wall/face host is intact; the evaluator already peels it for AABB/
  centroid). Generalizes to every chart kind (a beveled cube face is mountable now too). Test:
  `check_mount` on a beveled cylinder wall.

- **Animate clause order-rigid — `animate x pingpong over -0.5..0.5` was E-PARSE.** The
  cheatsheet shows `over <range>` before the mode; strider wrote the mode first, and the parser
  only consumed `over` right after the name, leaving it dangling ("unexpected 'over'"). Fix: the
  parser now accepts the mode, `over <range>`, and the colon args in ANY order (modes/keyargs
  already were free) — `animate x pingpong over 0..1` reads as naturally as the documented form.
  Test: POS `animate_mode_before_range`.

- **Misleading distribution example (the recurring by:anchor doubt, now root-caused).** The
  strider author explicitly distrusted attach-distribution: "`@ (0.5,0.5)` (body center) seems
  like it would collapse all mirrored copies onto the same point." They were RIGHT — the cheat-
  sheet's own example seated to the body-centre `@ (0.5,0.5)`, which lies ON the mirror plane, so
  its reflection is itself and the copies stack. Distribution spreads copies only to where the
  STAMP separates the seat. Fix: the example now seats to a SIDE face (off the mirror plane, so
  the twin lands on the opposite side), plus a ⚠ "aim the seat at a spot the stamp actually
  separates (a ring radius, a side face, an off-centre (u,v)); a seat on the symmetry axis maps
  to itself and the copies stack — for a corner spread a params-derived `move` is simpler."

Assets kept as corpus. Suites: checker 317, IR all-pass, geo 94, eval 529 — all green.

## Round r31 — named surfaces as a reusable face handle (`surface <name> = <selector>`)

This session made `surface <name> = <selector>` a first-class, tool-authorable named-face
handle (author it, finish it, mount on it, re-select from the tree). r31 asks the language
question underneath: can a COLD author DISCOVER and correctly reuse a named surface from the
cheatsheet alone? Three briefs each need the SAME face used TWICE — coated with a distinct
material AND the mount host for parts seated on it — across three host kinds (slab top, box
front, cylinder end). No construct named.

**3/3 valid + correct + idiom adopted.** Every author named the face once
(`surface deck_top = planar on deck …`, `surface front = planar on cabinet …`,
`surface vessel_top = planar on vessel …`) and reused it for BOTH a `finish <name>` AND a
mount (`linear … on deck_top`, `grid … on front`, `attach stem to:(vessel_top @ center)`).
A named surface resolved identically as a finish target and a mount host in every case — the
new workflow is discoverable, and appearance stayed OUT of the surface binding (finish
targets it, never declares in it). The feature passed; the round's value is four adjacent
gaps that mounting-on-a-named-surface exposed.

| asset | valid | build + look |
| --- | --- | --- |
| console_deck | ✅ | 5 amber buttons in an even row on the dark named top face |
| relay_cabinet | ✅ | 4 ports in a column on the named front (front was camera-hidden; bbox-verified: y≈+0.20, evenly spaced in z) |
| reactor_lid | ✅ (1 lint) | squat vessel, hazard-distinct top + centered valve wheel; a dead-attach `W-REL-OVERRIDE` |

Four generalized fixes (each a real gap the pressure exposed):

- **Surface-mount arg shapes were undocumented — flagged by TWO authors.** The cheatsheet only
  showed freestanding `grid/linear … of {…}` with 3-D gaps, never `… on <surface>` with the
  chart's 2-D `(u,v)` args; both authors guessed (correctly, but blind) whether `offset:` is a
  scalar or a tuple and which axis `rows`/`cols` walk. Fix: a worked `linear … on S` / `grid … on
  S` block — `linear` walks **u** (scalar `offset:` arc-length), `grid` cols→**u** / rows→**v**
  (`gap:(du,dv)` 2-tuple), `at:(u,v)` recenters — verified against `_chart_layout`.

- **The "seat + press a button" idiom authored DEAD CODE (internal contradiction).** The idiom
  said "seat with `attach`, THEN a joint to the same frame," but the relation-resolution table
  says `attach p …; joint … of p …` → the joint wins, attach is dead. reactor_lid copied the
  idiom verbatim and got the predicted `W-REL-OVERRIDE` + a `B-CARRY` tangle. Fix: the idiom now
  uses the joint ALONE (a `joint … to:<frame>` seats AND drives), with a note that a bare
  `attach` is only for a part with no joint. **Loop closed:** a fresh cold author (reactor_lid_v2)
  wrote the rig with the joint alone — VALID, no dead attach, no carry warning.

- **`/` division was never shown** (only `+ - *` appeared incidentally); relay_cabinet avoided
  `width/2` and hardcoded halves. Fix: `+ - * /` stated in the arithmetic note.

- **Path prims' plane was unstated** (only Surface prims were called flat-in-XY); reactor_lid
  guessed `circle` is XY so `sweep (disc) along (circle)` lies flat. Fix: "Path prims lie in the
  local XY plane, like the Surface prims."

Follow-on (open, r32 candidate — surfaced by the v2 re-run): the flush-seat `attach` trick is
only demonstrated for `box` (literal corner args); the v2 author distrusted it for an
origin-centered `cyl` and fell back to z-arithmetic, so it reused the named surface only for
the finish, not as a mount host. A `cyl`/`cone` flush-seat (or an `attach @ center` seat)
example would close it.

Assets kept as corpus (console_deck, relay_cabinet, reactor_lid, reactor_lid_v2).

## Round r32 — flush-seating a CENTRED solid on a round end cap

The r32 candidate from r31: the flush-seat idiom (`box (…,0)(…,t)` → back at the origin) is
only shown for `box`, so an author seating a CENTRED solid (`cyl`/`cone`/`prism`, spanning
±h/2 about the origin) on a curved end can't seat it flush via `attach` — the seat lands the
part's CENTROID on the face, half-buried. Three briefs, each needing a smaller centred solid
sitting flush + centred on the round/flat end of a cyl/cone body (a named end face also
finished). No construct named.

**3/3 valid + geometrically flush (verified by build + view).** But the gap reproduced
UNANIMOUSLY: all three cold authors independently flagged that the flush-seat trick is
`box`-only, and **2/3 abandoned the named-cap-as-mount-host binding** to hand-compute
`move (0,0, base_z + h/2)` offsets. Only `injector_boss` found the clean route — build the
seated part base-at-origin as `disc r |> extrude h`, then `attach it to:(cap @ center)` — and
it did so by explicit extrapolation ("that trick is stated only for `box`… this is the one
place I extrapolated").

| asset | valid | seat | route |
| --- | --- | --- | --- |
| injector_boss | ✅ | flush | `disc\|>extrude` + `attach to:(top_face @ center)` — the mount-host route, extrapolated |
| capstan_bollard | ✅ | flush | parametric `move`; named cap = finish only |
| hydrant_cap | ✅ | flush | parametric `move`; named cap = finish only |

**Fix (generalized):** the base-at-origin flush-seat idiom for centred solids is now in the
cheatsheet — `disc r |> extrude h` grows a cylinder up from `z=0` (the round analogue of
`box (…,0)(…,t)`), and `attach (disc r |> extrude h) to:(cap @ center)` rests its base flush,
centred, and rides the host — stated both in the primitives note and the canonical Seating
idiom, so the mount-host route a hand `move` gives up is now discoverable.

**Loop closed:** a fresh cold author (`beacon_plinth`, vs the improved cheatsheet) built both
plinth and housing as `disc r |> extrude h`, named the top surface, and used it as BOTH the
`attach` mount host AND the finish target — explicitly citing "the cheatsheet's base-at-origin
idiom." The seat is flush and centred (built + viewed).

**New adjacent bug surfaced by the re-run (r33 candidate, not a cheatsheet gap):** a
face-region `finish` on an `attach`ed part matches **no faces** (`B-FINISH-EMPTY`).
`beacon_plinth`'s housing-lens finish (`planar on housing normal:(0,0,1)`) painted nothing,
while the same selector on the un-attached plinth worked. Isolated with probes: the region
selector re-evaluates the part's DEFINITION to get reference faces — a `move` inside the
definition is included, but an external `attach` is NOT — so the reference faces sit at the
part's pre-attach origin while the realized faces are on the host, and the position-based
match misses. Confirmed both `planar normal:` and `cap at:end` miss on an attached part
(so it's not a selector-type or normal-direction issue), and statement order doesn't matter.
**Workarounds (verified):** finish the attached part by whole-part name (`finish <part>
with:…`, provenance-by-name, survives attach) or finish the HOST's named surface (the host
isn't attached — why every cap/plinth finish worked). The `B-FINISH-EMPTY` message now names
the attach cause and points at the workaround (it previously only guessed "off-axis normal,"
which is misleading when the normal is correct). The real fix — resolve face-region finishes
in the part's post-attach world frame — is an engine change (the finish subsystem needs each
part's seated world transform); deferred to r33.

Assets kept as corpus (capstan_bollard, injector_boss, hydrant_cap, beacon_plinth).

## Round r33 — face-region finish on an `attach`ed part (engine fix)

The r32 adjacent bug, fixed: a face-region `finish` (`planar on P` / `cap on P`) on an
`attach`ed part matched **no faces** (`B-FINISH-EMPTY`) — beacon_plinth's housing lamp
painted nothing. Root cause (pinned with probes): `_finish_target` charts the face via
`_planar_plane`/`_cap_plane` in P's OWN frame, then the realizer matches by PLANE
MEMBERSHIP (`_polys_on_plane`, a point-on-plane test) against the realized mesh. When P is
attached, its realized faces are SEATED on the host but the plane point stays at P's
un-seated origin, so the membership test misses. A `move` *inside* P's definition composes
(it's in the expression `env` evaluates); an external `attach` statement does not.

**Fix (`evaluator.py`, mirrors the joint path):** `eval_materials` now builds the assembly
graph (only when the shape has `attach` statements) and composes each attached part's
`world_attach_mats` seat into the finish plane — `xform_point` on the point, `xform_dir`
(covector law) on the normal — the same `world_attach_mats` `_eval_direct_joints` already
uses for joint anchors. Chained attaches compose for free (the map is already world-space).
Non-attached owners have no entry → pass through unchanged (no regression). Guarded by a new
geo test (`FINISH_ATTACHED`: a `planar on <attached part>` finish → B-FINISH-EMPTY ABSENT).

**Eval (2 cold authors vs the fixed engine):**

| asset | valid | exercises the fix? | result |
| --- | --- | --- | --- |
| signal_stalk | ✅ | YES — `attach post …` then `finish (cap on post at:end)` on the attached post | lamp paints on the post top (was dark) |
| marker_bollard | ✅ | no — sidestepped: modeled the mark as a SEPARATE attached medallion part, whole-part finished | two-level attach chain (mark→cap→post), all whole-part finishes land — no regression |

signal_stalk is the definitive validation: a cold author, unprompted, wrote the exact bug
pattern (a `cap on <attached part> at:end` finish) and — with the fix — it just paints
(built + viewed: emissive lamp on the post top). marker_bollard is a second useful datum:
authors often reach for "another part" over "finish a sub-face" (its author noted the
cheatsheet has no engraving primitive), so it exercises whole-part finishes on a chained
attach instead — confirming the fix leaves that path (which always worked) intact.

The B-FINISH-EMPTY hint added in r32 (naming the attach cause) stays as a fallback for the
remaining un-fixable shapes (a genuinely cap-less host, an off-axis normal).

Assets kept as corpus (signal_stalk, marker_bollard).

## Round r41 — the region selector (layout confined to an ASYMMETRIC sub-region of a face)

Surface under test: the sub-rect region-mount `<layout> on (<face> @ (a..b, c..d)) of {…}`
— now bound-range-aware (commit 23d8b81, a range band may be a `let`/computed expr, not
just a literal `..`). Four design-level briefs whose field of elements naturally fills only
an OFF-CENTRE patch of the host face (a corner block, a side strip, a low band, a quadrant);
no construct named. The question: do cold authors DISCOVER the region selector, and does it
build correct confinement?

**First pass (4 cold Sonnet authors, all checker-valid):**

| asset | valid | reached the region selector? | render vs intent |
| --- | --- | --- | --- |
| solar_wing | ✅ | YES — `top_face @ (cell_zone_u..1.0, cell_zone_v..1.0)`, a COMPUTED range endpoint | ✅ correct: cell grid confined to one offset quadrant |
| airlock_keypad | ✅ | YES — named sub-patch `panel_face @ (0.68..0.95, 0.08..0.92)` | ✅ correct: keypad in a narrow strip, viewport in the blank area (left/right handedness camera-dependent) |
| radiator_bank | ✅ | no — `linear … at:(0.5, 0.125) on front` (metric anchor) | ✗ fins on the WRONG band (top, not bottom) |
| control_console | ✅ | no — `grid … spread:(range,range) on desk_top` (band-fill on a non-cardinal `halfspace`-cut face) | ✗ buttons FLOAT above a flat box (desk not sheared; non-cardinal chart) |

**Headline:** the region selector WORKS and is correct end-to-end — including solar_wing's
**computed range endpoint** (`cell_zone_u..1.0`), the exact bound-range sub-rect path the
23d8b81 fix enabled; without that fix this cold-authored asset would have been rejected. 2/4
authors discovered it. The 2 misses used error-prone ALTERNATIVES (`at:`+metric anchor,
`spread`-band on a non-cardinal face) and both mis-placed — and ALL FOUR authors, in their
guessing-notes, independently flagged the SAME gap: **the surface chart's (u,v) direction
convention is undocumented.** radiator_bank's `at:(_, 0.125)` on a front face (chart `v`
runs DOWN, `t_v = N × t_u = (0,0,-1)`) landed the fins at the top; control_console guessed a
non-cardinal normal and floated.

**Generalized fix (cheatsheet):** documented the planar-face chart convention — `u` = the
first of local +X/+Y/+Z not along n̂, `v` = n̂ × u; so a top/bottom face charts u,v = +X,+Y,
but a VERTICAL face's `v` runs down or up by the normal (not "up the wall") — with the
actionable steer: to place elements in one PART of a face, confine the layout to a **sub-patch**
`S @ (a..b, c..d)` (fills that chart fraction edge-to-edge, robust to element size and to
guessing the axis sense — worst case the mirror corner, still confined), rather than a metric
`at:`+pitch that floats or lands in the wrong band. (The convention itself is already
regression-guarded by the CHART BASIS test in `run_tests.py`; the cheatsheet now matches it.)

**Loop closure (2 fresh cold authors vs the improved cheatsheet):** both now reach for the
sub-patch region-mount, explicitly citing the new guidance.
- radiator_bank → `front @ (0..1, 0..band_fraction)` then a full-width row: **✅ built +
  viewed — fins now in the bottom band, rest blank.** Loop closed.
- control_console → `desk_top @ (0%..33%, 67%..100%)` (region-selector usage now correct),
  but still blocked on a SEPARATE, orthogonal gap: building a chartable slanted top for the
  wedge. v1 `halfspace` (silent no-shear + float), v2 `loft` (`E-CAP: planar on` a lofted
  solid). The region selector is not the blocker here — charting a NON-CARDINAL / lofted
  face is. Parked as a candidate for a future round (how does a cold author get a mountable
  slanted face?).

Corpus: solar_wing, airlock_keypad, radiator_bank kept as VALID+correct positive examples
(radiator_bank = the fixed v2). control_console kept tagged-invalid (E-CAP) as the
wedge-face-charting datum.

## Round r42 — mount on a boolean-cut planar face (`faces from <halfspace>`)

Closing the r41 control_console miss (a wedge whose slanted top wouldn't mount). Root
cause was diagnosed as a SELECTION limit: `planar on <solid> normal:n` charts an
axis-aligned bbox face, so an oblique cut normal silently floated the parts (now a loud
E-CAP). The right handle for a boolean-made face is `faces from <cutter>` — which existed
but was FINISH-only (a boolean face carried no chart). For a HALFSPACE cutter the cut face
is a genuine plane, so it charts analytically; `faces from <halfspace>` is now BOTH a
finish target AND a mount surface — one `surface s = faces from cutter` used for
`finish s` and `grid … on s`.

**Feature (commit 463bef6 + follow-up):** `chart._planar_cut_chart` clips the cut plane to
the host bbox (12-edge intersection → polygon centroid + tangent extent, exact); the
evaluator stashes (outward-normal, plane point, host aabb) on `G.Faces.cut`, resolving the
plane from the cutter's AST and the host by scanning the shape body for the `∩`/`∖` it
feeds; `surface_chart` charts it (general cutter → descriptive E-CAP steer); the mount
checker gate accepts `on (faces from …)`. Scope: halfspace/plane cutters only.

**Cold-author validation (1 Sonnet author, updated cheatsheet):** the wedge brief was
DISCOVERED end-to-end — the author built `box ∩ halfspace`, wrote
`surface console_top = faces from slope_cutter`, and mounted `grid … on (console_top @
(0..0.33, 0..0.33))`, composing the cut-face mount with the r41 sub-patch region selector,
and cited the cheatsheet's "halfspace cut face charts analytically" steer over
`planar on … normal:` (which E-CAPs on an oblique face). Built + viewed: buttons flush on
the slope, confined to the front-left corner.

**Bug the render caught (fixed):** the sub-patch `@ (…)` was a NO-OP on a `faces from`
surface — `_is_surface_value`/`_surface_at` didn't recognize `G.Faces` as a mountable
surface, so the buttons filled the whole top. Fixed (a chartable `G.Faces` is a surface
value); the sub-patch now confines. Regression asserts both the flush mount and the
sub-patch confinement (test_eval `test_faces_from_cut_mount`).

Corpus: control_console now a VALID+correct positive example (the r41 tagged-invalid datum,
resolved by the feature + a fresh cold author).

## Round r43 — oriented parts (the Z-up world-frame cheatsheet block)

Surface under test: the conventions paragraph added after block_and_tackle's four
orientation bugs ("the world is Z-up, XY is the GROUND plane; flat things are born
lying down; stand upright features up with rotx/roty; travel maps +Z onto the
tangent"). Four design-level briefs whose natural construction demands upright
features in vertical planes — a grinder wheel on a horizontal spindle, a wall-plate
hook curling upward, interleaved hanging chain links, a front-facing clock dial with
a sweeping hand. No construct names, no axis letters in the briefs.

| asset | valid | orientation | notes |
|---|---|---|---|
| bench_grinder | ✅ | ✅ wheel on edge, rim to operator, spins about the shaft | derived "rotation axis = shaft axis" from first principles |
| wall_hook | ✅ | ✅ plate vertical (flush-seat idiom), curl in a vertical plane | curl closed too far (catmull-derivation quality, not frame) |
| hanging_chain | ✅ | ✅ links upright, alternating 90° weave, reads as real chain | quoted the cheatsheet's own "chain link's ring" recipe back |
| station_clock | ✅ | ✅ dial authored flat, whole RIGGED instance stood up with rotx | exposed the instanced-idle channel gap (below) |

**Headline: the world-frame block lands.** 4/4 valid, 4/4 correctly oriented — the
exact failure family that produced block_and_tackle's flat sheaves/links/hook is
absent, and two authors explicitly cited the new block ("world Z-up", "the
cheatsheet's own example for a chain link's ring"). The station_clock author used
the strongest form: author the dial assembly flat in its native +Z orientation,
then stand the whole rigged instance up and rely on rig-preserving transforms —
which worked (the hand sweeps a full turn in the vertical plane about the stood-up
axis, verified numerically).

**Capability gap found & fixed — instanced idle channels (commit this round).**
station_clock's hand `spin` lives in a helper shape; a bare spin desugars to
hinge + `animate <dof> loop` in the SUB-shape's body, and `shape_animations`
only reads the build target's body — so the channel vanished and the GIF fell
back to animating `pillar_height` (a geometry param: the pillar stretched, the
hand never moved). Generalized fix: instance harvest stamps a sub-shape's own
animate meta onto its joint rows (driven joints excluded — parent coupling owns
those), `E.assembly_animations` surfaces the stamps per copy, and
`resolve_channels` merges them as joint channels. `animating [clock_head__hand_spin]`
now drives; regression test `test_instanced_idle_channel` (test_geo). Cheatsheet
gains the positive statement: a sub-shape's own channels ride its instances.

**Author guessing notes (discoverability data, no fix yet):**
- bare `spin` has no full worked example (two authors inferred the form by analogy
  — both correctly);
- non-uniform `scale` on a bare Path (ellipse rail) — legal, worked, undocumented;
- `faces from <part>` provenance across a `weld ∪` fold — worked, undocumented;
- open asymmetric curls have no `arc`-based recipe (the wall_hook author hand-rolled
  a 9-point catmull; orientation right, curl shape loose).

**Corpus data (valid-but-loose, no generalized fix):** wall_hook's curl reads
nearly closed; station_clock's pillar radius exceeds the drum's half-depth so the
pillar tip pokes through the thin drum face.

**r43 follow-up — discoverability notes folded (all four, cheap cheatsheet lines,
each snippet dogfooded through checker + Blender before landing):** bare `spin`
line now states it is a COMPLETE spinning wheel (no `->`, no `animate` — only
hinge/slide require the clause); transforms block notes they act on ANY geometry
value with the ellipse-rail Path example (`circle r |> scale (1, 1.9, 1)`); the
provenance entry states `faces from` survives `weld`/∪ folds; the Path prims get
the open-hook recipe (swept partial `arc` stood upright — the gap is the mouth).
Dogfooding caught one thing: the first draft of the weld example named a part
`chain`, which shadows the `chain` combinator (W-SHADOW-HEAD) — renamed. Lint-clean
examples only.

## Round r46 — rotation pivots (does anybody need `about:`?)

Surface under test: `rot*`'s world-origin pivot. The corpus carries a manual
pre-centering idiom (`move` the centroid to the origin, rotate, place) and one
confirmed move-then-rotate bug (`stamp_press`'s flywheel swung 1.76 off its
crosshead; `B-FLOAT` caught it, and `console.aitna:90`'s dial knob is a second
suspect). Four design-level briefs that each force orienting a part in place
away from the origin, plus two no-cheatsheet intuition probes. Constructs
unnamed.

| asset | valid | pivot strategy | geometry |
|---|---|---|---|
| valve_stand | ✅ | joint-seats the wheel on an authored `frame` — never hand-rotates it | ✅ face-vertical wheel on the pipe |
| signal_board | ✅ | discovers PRE-CENTERING cold (`move((0,0,-t/2)) \|> rotx \|> move`) | ✅ board tilted back 20° on its arm |
| desk_fan | ✅ | all frames: `attach … by:` onto a trig-built tilted mount; `spin` for the rotor | ✅ Blender; Rust realize hits AF-21 |
| book_stand | ✅ | authors the desk with its LOCAL ORIGIN AT the pivot (back edge), rotates there, places | ✅ measured: 0.6 span, 30° drop, lip up |

**Headline: 4/4 valid, 4/4 pivot-correct, zero move-then-rotate bugs — via four
DIFFERENT correct strategies.** The intuition probes split 50/50 on what `rot*`
"should" pivot about (world origin vs local origin), but both spontaneously
wrote orient-then-place pipelines, which the origin semantics rewards. The
conclusion: the origin default matches cold authoring; the bug class lives in
the REVISION path (a late rotation added to an already-placed part), which no
default change fixes and a lint can.

**Design evidence produced** (the working proposal this round tested, for
ratification): keep the origin default; `about:` on `rot*` takes a POINT
(`origin` — explicit and lint-silencing — or `center`, the solid's own
centroid, or any point expression); `rotate(a, F)` rotates about a FRAME's
origin along its normal, identical to joint pivot semantics; a purely
SYNTACTIC lint on a `rot*` with no `about:` applied after a `move` in the same
pipeline. `about: center` retires the pre-centering idiom. The probes'
counter-signal (a newcomer may guess a verb like `spin` first) is noted; the
existing `spin` joint already owns that word.

**Generalized fixes landed with this round** (cheatsheet, both copies):
`deg(x)` now states its DIRECTION (degrees into radians, no inverse) — the
book_stand author flagged that a misread silently scales every angle by ~57;
the Surface row states `disc`/`quad`/`ngon` are centred and `polygon` is
verbatim; the `spin` entry shows the independent `->` DOF clause replacing the
cyclic default (the valve_stand author inferred it unconfirmed).

**Two field hits on open issues.** `desk_fan` cannot realize under the Rust
kernel — `frame(origin: column_top.origin, …)` dies with `cannot evaluate
Field(…, "origin")`: AF-21 hit by a cold author's natural spelling within
hours of being filed from a synthetic repro. The same file exposed a novel
RD≠RUST divergence on infix `union` vs `∪` under `same_source_equiv --strict`.
Both were dispatched as fixes out of this round. The tilt-off-normal gap the
desk_fan author reported ("no spelling for: seat here, tilted N degrees off
the face normal — I hand-built the frame from trig") is precisely what the
proposed `rotate(a, F)` frame form answers; it is the strongest capability
argument the round produced.

## Round r47 — a part that RESTS on a track and TRAVELS along it

Surface under test: the transverse-slide gap
(`agent-plans/2026-08-14-joint-seat-and-travel.md`) — a part whose seat
normal is perpendicular to its travel direction. AF-20 measured every
spelling of this as unreachable or a trap; the round asks what a cold
author reaches for. Four design-level briefs (floor carriage, hanging
trolley, drawer, mast-riding platform), constructs unnamed.

| asset | valid | spelling reached for | geometry/motion |
|---|---|---|---|
| rail_shuttle | ❌ E-PORT-MISSING | Axis×Axis `by:` mate with a shape-level anchor as the mate port | — (the AF-20 route-3 hole, verbatim) |
| crane_trolley | ✅ | hand-`move` to the s=0 pose + bare-Path slide | ✅ measured: hoist travels post-to-post exactly |
| map_drawer | ❌→⚠ E-PARSE (a REFERENCE defect) | build-at-rest + degenerate identical `to:`/`by:` anchors | ✅ geometry (flush drawer, handle, plinth) — but the joint DIES AT REALIZE: `by:` on a union-expression subject passes the CHECKER and fails as an EvalError (`! joint 'pull' mount skipped`) |
| mast_platform | ✅ | build-at-rest + stroke-vector-from-origin bare-Path slide | ✅ measured: rides the mast face full stroke |

Headline: **the composition rule for a bare-Path slide was effectively
folklore.** All four authors' notes independently flag the same
under-specified rule — does the DOF displacement ADD to the built pose or
REPLACE it, and does the rail's position place the part? The measured
truth (`s·(b−a)` added to the built pose; endpoints ignored) was guessed
right by two authors, dodged by one — and held WRONG by the corpus author
of stamp_press and by the coordinator across two successive shipped fixes
(RESEARCH, "A bare-Path slide ADDS s·(b−a) to the built pose"). A rule
that experts repeatedly get wrong while the reference doc is silent is a
language-surface defect, not an author failure.

Generalized fixes out of the round:

1. **Cheatsheet**: the ⚠ "A Path rail's ENDPOINT POSITIONS are ignored"
   block, plus the same rule restated at the slide-DOF table row. States
   the additive law and the "build the part at its s = 0 pose"
   instruction.
2. **Reference parser fix (measured divergence)**: map_drawer's E-PARSE
   is a REFERENCE defect — GRAMMAR_SPEC §1.6 cond-3 continues a line
   whose next line starts with a cond-2 binary operator, and the
   reference implements this for `+ |> .` and the clause words but NOT
   for `∪ ∩ ∖ union intersect difference` (all six measured REJECT at
   HEAD; Rust and the PEG accept). A blind author found a
   grammar-conformance divergence no corpus witness covered. Fix +
   witnesses in flight.
3. **E-PORT-MISSING, two defects**: (a) the text steers to "declare
   `anchor <name> = …` in its shape" — impossible for a raw local part,
   which has no port namespace; the message must fork and steer a
   local-part subject to the inline selector. (b) A CHECK/REALIZE
   ASYMMETRY: a raw-part subject fails at check time (rail_shuttle), but
   a union-expression subject passes `_subject_static_ports`'
   resolvability gate and dies at REALIZE as an `EvalError` with the
   joint silently skipped (map_drawer). The checker must catch both at
   check time. QUEUED.
4. **Capability confirmation for the joint-seat-and-travel design**: the
   round reproduces AF-20's hole from cold (rail_shuttle) and shows the
   two working spellings are both "build at s=0 + know the additive law"
   — exactly the hand-computed idiom the seat-with-travel clause is
   designed to retire. The invented spelling to beat is the
   Axis×Axis mate both failing authors reached for.

Validity 2/4 at round time. After the parser fix, map_drawer is
checker-VALID and its geometry is right, but its joint dies at realize
(the asymmetry in fix 3b), so it STAYS in `eval-rounds/r47/` as the
check/realize-asymmetry witness rather than joining the corpus.
rail_shuttle stays there too, as the capability-gap witness.

## Round r48 — rotation-pivot validation + the transverse-slide A/B

Two-part round, 2026-08-15. Part 1 validates the `about:`/I-PIVOT surface
(shipped the same day; DECISIONS "rot* keeps the world-origin pivot") with
three standard briefs and two fix-loop probes. Part 2 A/B-tests the two
candidate transverse-slide spellings with cheatsheet VARIANTS: (a)
documents the measured EXISTING inline-axis `by:` mate; (b) documents a
DRAFTED `along:` clause. Variant programs live in `eval-rounds/r48/`
(the (b) surface does not parse — by design).

### Part 1 — `about:` validation

| asset | valid | reached for | geometry |
|---|---|---|---|
| solar_tracker | ✅ | a real `hinge` on the panel's lower edge, `rest: deg(35)` — no `rot*` at all | ✅ measured: far edge z 1.45 ≈ 0.5 + 1.6·sin 35°; lower edge stays on the ridge |
| valve_bank | ✅ | one valve shape, three instances with a per-instance `spin` rest — no baked rotations | ⚠ valid but the valves hung UNDER the pipe: the cylindrical chart's phase origin was a guess (`u = 0.5`), and the guess was wrong |
| periscope_mirror | ❌ E-PORT-MISSING | **discovered `about: center` COLD** and used it exactly where designed (`rotx(deg(45), about: center)` on the mirror's own centerline) | the failure is unrelated to rotation: a shape-level `anchor` offered as a `by:` port |

Fix-loop probes (cold fixer + verbatim checker output, verified
mechanically): **console** — the fixer chose `about: center` on the
animated dial knob; measured at `dial_spin = 1.5`, the original knob
SWEEPS a world-origin arc (y +0.38 → −0.32) and the fixed one spins in
place — the r46 "second suspect" was a REAL animation bug, found and
fixed by the lint's steering. Rest-pose mesh hash identical; the fix is
applied to the corpus (anim golden regold rides with it).
**signal_board** — the fixer collapsed the deliberate pre-centering
idiom to `about: center` after TRACING that the centroid sat at the
origin at that pipeline point; mesh hash byte-identical before/after.
Both fixers called the text actionable; both correctly identified the
origin-vs-center choice as intent the diagnostic leaves to the author.

Headline: the surface validates. One author discovers `about:` cold;
two others route around `rot*` entirely into REAL joints — which is the
language working as designed, not a miss. I-PIVOT's wording survives
the fix-loop protocol and repaired a live corpus bug on its first
outing.

### Part 2 — the transverse-slide A/B

| brief | variant (a): existing `by:` line mate | variant (b): drafted `along:` |
|---|---|---|
| lathe_carriage (rest MID-rail) | ✅ drove the mate correctly, reproduced the midpoint law — but its natural `-0.5..0.5` range draws `W-RANGE` | ✅ drove `along:` correctly; built the carriage at its LOCAL origin and let the seat place it |
| barn_door (rest at one END) | ✗ DODGED: "the midpoint seat cannot rest at a rail end" → bare-segment fallback (used correctly) | ✗ DODGED: "the seat's orient-out rule would flip my door onto its face" → bare-segment fallback (used correctly) |

The decision datum (recorded in the joint-seat-and-travel plan): the
deciding dimension is SEAT-POSITION CONTROL (end vs middle of the
target) and seat ORIENTATION (a slide seat must not re-orient an
upright part) — travel direction alone is the solved part. Also: r47's
bare-Path ⚠ fix has closed its loop — both dodging authors used the
additive law CORRECTLY and cited it.

### Generalized fixes out of the round

1. **Cheatsheet (both copies): the curved-chart phase origin stated** —
   `u = 0` is the host's local −X, counter-clockwise about the axis
   (measured with a four-marker probe; valve_bank's miss is the
   witness). valve_bank corrected to `at:(0%, …)`; re-rendered and
   verified: three valves on top, three clockings.
2. **Cheatsheet (both copies): the bare-axis rotation sense stated** —
   positive DOF is the right-hand rule about the segment's a → b
   direction (solar_tracker's author derived it unaided and asked).
3. **E-PORT-MISSING steering** (dispatched): when the `by:` name matches
   a shape-level anchor, say so and show the inline rewrite — the third
   independent instance of this confusion (r47 rail_shuttle, r48
   periscope_mirror, and the coordinator running the phase probe).
4. **I-HOLLOW predicate/message mismatch** (dispatched): fires on an
   off-centre through-cut doorway against its own "concentric same-shape
   inset only" carve-out; two witnesses in `eval-rounds/r48/`.
5. **The transverse-slide measurements** (plan, not code): candidate 2
   already works reference-side; the Rust inline-axis `by:` realize gap
   is a dispatched kernel-divergence fix; the A/B's seat-position/
   orientation finding shapes the successor design.

Corpus: solar_tracker and valve_bank (corrected) stay; periscope_mirror
moved to `eval-rounds/r48/` with its codes; console carries the
verified I-PIVOT fix.

### r48 epilogue — the re-run probe closes the loop, and catches the renderer

A fresh cold fixer against the IMPROVED E-PORT-MISSING message
(periscope_mirror): the diagnosis steered the exact right edit — delete
the shape-level anchor, inline its selector into `by:` — and
`periscope_mirror_v2.aitna` checks clean (the one residual advisory is
AF-23, below). But the fixer had to REPAIR the message's own suggested
spelling: the renderer emitted the space-form `cap at:end on tube @
center`, which is not legal call syntax; the fixer restored the parens
from the cheatsheet. Fix landed with this round: `_render`/`render_expr`
now emit canonical call syntax (`cap(at:end)`) and parenthesize an
`on`-clause, so a rendered suggestion parses as written — byte-identical
across kernels, pinned by the Rust message test.

New issue out of the probe: **AF-23** — I-HOLLOW fires on
`shelled ∖ cut` (the outer operand ALREADY a `shell()` result) and
steers "prefer shell". The static-AABB carve-out cannot fold a shelled
operand, so it falls back to the old predicate. Filed with a proposed
fix (a shelled outer silences the lint) and the missing "open one wall
of a shelled box" cheatsheet recipe the r48 author asked for.

## Round r49 — the texture surface after IR 4.0 (PR #10)

2026-10-20, on PR #10's branch (`5a330b8`, merged with `main`). The round
measures three things from the texture-sort plan: how often a cold author
writes the pre-4.0 keys (`base_color:`, `colors:`), whether the `E-ARG`
message repairs them in one edit, and a first look at `mix` and
`pattern(…)` (§2.8). Six briefs name no construct. Six Sonnet authors read
only the cheatsheet. Each asset was built in Blender and viewed in
Workbench and in EEVEE (`AITNA_SHADED=1`), because a Workbench render shows
a texture-driven `base_colour` as grey.

| asset | valid | reached for | look |
|---|---|---|---|
| worn_tool_chest | ✅ | ONE `pattern(noise)` mask into `mix` on `base_colour:`, `roughness:` and `metallic:` — exactly the shared-mask design | ⚠ valid but wrong: the chest reads as one pink blend of red and grey, not red paint with bare patches |
| checker_tile_floor | ✅ | a `checker` `colours:` leaf plus a second `checker` leaf with `range:` for gloss | ✅ measured: 10 squares per edge, so 5 cm squares |
| rusted_oil_drum | ✅ | one noise mask into three `mix` channels | ⚠ valid but wrong: blue and rust brown blend to mauve over the whole drum |
| brushed_steel_panel | ✅ (W-SHADOW-HEAD) | a `wave` leaf at `pitch: 0.0015` with a narrow `range:` on `roughness:` | ✅ (the grain is below the resolution of a 480 px render, as expected) |
| camo_supply_crate | ✅ | a two-tone `noise` `colours:` leaf | ⚠ valid but wrong: one pale cream-khaki average, no blotches |
| hazard_bollard | ✅ (W-SHADOW-HEAD) | stripes by geometry (six stacked bands, a `[yellow, black]` finish cycle), speckle by `dots` | ✅ |

**The old keys: 0 of 6.** No author wrote `base_color:` or `colors:`;
every author wrote `base_colour:` and `colours:` from the cheatsheet.
**The fix loop:** a cold fixer got a program with three old keys and the
verbatim checker output (`1:44 E-ARG [error] \`base_color\` is spelled
\`base_colour\``, and two more). It made exactly the three edits, did not
need the cheatsheet, and called the text actionable. The re-check is clean.
The R10 rename and its message pass.

**`mix` passes discovery.** Both briefs that need one field on several
channels got one `mix` mask on all of them, cold. Nobody used `mix` where
a plain leaf does the job.

### The headline gap: no hard-edged mask (capability)

Three of six assets are valid but wrong for ONE reason. A `noise` field
stays near its middle value over most of a surface, so a two-tone `noise`,
or a `noise` mask into `mix`, renders as an AVERAGE of the two values, not
as patches. The worn chest's red `(0.75, 0.05, 0.04)` and grey at a 0.5 mask
give `(0.62, 0.28, 0.29)`, which is the pink in the render. Two authors
named the gap without being asked ("I found no way to threshold it into
hard-edged blotches"), and one guessed `range: (-1, 2)` as a contrast boost.
The language has no threshold today: `smoothstep` is step 2 of the
texture-sort plan. Wear, rust and camouflage are among the most common
material briefs there are, so this round is evidence for step 2's
priority, not a cheatsheet defect.

### Smaller findings

- **Colour space (docs).** The cheatsheet never says that a colour tuple
  is scene-linear (DECISIONS: all `Colour` arithmetic is scene-linear).
  Authors write display-like values (`(0.27, 0.31, 0.15)` for olive), which
  then render lighter and less saturated than intended.
- **Grain direction (docs).** Two authors could not tell which way a
  `wave` pattern's bands run on a face, or around a cylinder.
- **Two leaves, one phase (docs).** The checker author could not tell
  whether two `checker` leaves with the same `scale:` line up. They do; the
  cheatsheet could say so, or point to `mix(…, mask: pattern(checker, …))`
  as the spelling that makes the shared phase explicit.
- **`W-SHADOW-HEAD` on a part named `cap` (2 of 6).** The lint fired as
  designed; `cap` is a natural name for the top of a post or a button.
- **The preview tool (not the language).** `render.py` leaves Blender's
  default AgX view transform on, which desaturates further. With the
  Standard transform the plain colours come back; the averaged textures do
  not, which is how the round separated the two causes.

No fix is applied in this round. The capability gap needs step 2, and the
three docs findings are cheatsheet edits to make with that step's
cheatsheet review.

## Round r50 — the texture ring operations (texture-sort step 2, PR #20)

2026-10-21, on PR #20's branch. The round tests whether step 2 closes the
r49 headline gap: a `noise` field averages to its middle value, so wear,
rust and camouflage rendered as one blend. Four briefs name no construct:
three ask for patches with hard edges, and one asks for a partial darkening
that keeps the colour under it. Four Sonnet authors read only the
cheatsheet. Each asset was rendered in EEVEE (`AITNA_SHADED=1`) and viewed.

| asset | valid | reached for | look |
|---|---|---|---|
| chipped_fire_extinguisher | ✅ | one `smoothstep(pattern(noise, scale:20), 0.62, 0.635)` mask into `mix` on `base_colour:`, and as `roughness:` and `metallic:` | ✅ red paint with small, crisp chips; the paint dominates |
| rusty_water_tank | ✅ | `smoothstep(…, 0.54, 0.56)` into `mix` and `roughness:` | ✅ crisp rust patches over about a quarter of the surface |
| woodland_camo_jerrycan | ✅ (W-SHADOW-HEAD) | two `smoothstep` masks at two scales, nested `mix` for three colours | ✅ distinct green, tan and black blotches with hard edges |
| grimy_workbench | ✅ | a wide `smoothstep` mask, `grain * (1 - 0.6 * mask)`, `0.5 + 0.4 * mask` | ✅ the grain shows through soft darker areas (faint) |
| rusty_water_tank_v2 (re-run) | ✅ | the coverage table: edge 0.52 for "about a third" | ✅ rust over about a third, crisp edges |

**The r49 gap is closed: 3 of 3 hard-edge briefs pass, cold.** Every author
found `smoothstep` from the hard-mask recipe, drove all channels from one
mask, and wrote the field first. The grimy workbench author also used `*`,
`+` and `-` on fields without a hint. No author wrote GLSL argument order,
`/` or unary `-` on a texture.

### The finding: the edge value has no stated meaning (docs, fixed)

Two of four authors guessed which `smoothstep` edge gives a stated coverage
("a small part", "roughly a third"). The cheatsheet said only "raise the edge
(0.48..0.52 → 0.62..0.66) for less bare steel", and that example is
misleading: at 0.62..0.66 only about 2 % of the surface is steel. The noise
field is a bell curve around 0.5 with a spread of about 0.07. Measured on
`texture_equiv`'s sampler at scales 5, 6 and 20, and in Blender (EEVEE, a
black-and-white plate, the share of white pixels against an all-white
plate):

| edge | sampler | Blender |
|---|---|---|
| 0.45 | 77 % | 79 % |
| 0.50 | 49–52 % | 52 % |
| 0.55 | 21–24 % | 25 % |
| 0.58 | 11 % | 13 % |
| 0.60 | 6–8 % | 6 % |
| 0.62 | 3–4 % | 3 % |

**Fix:** the hard-mask recipe in the cheatsheet now carries this coverage
table. **Re-run:** a fresh cold author on the rust brief read the table,
interpolated to 0.52 for "about a third", and the render shows about a
third.

### Smaller findings

- **`W-SHADOW-HEAD` on a part named `cap` (3 of 10 assets over r49 and
  r50).** The lint fires as designed, but `cap` is the natural name for the
  cap of a can, a post or a button. **Triaged 2026-10-21:** the lint stays,
  and `clamp` goes back on the list. The rename hid a real defect: a
  `part cap` made every `cap … on X` in its shape `E-SORT` (RESEARCH, FIXED
  2026-10-21). **Re-triaged 2026-10-21:** the lint now fires only on a
  capture (a `fn` or `shape` named after a head), so a `part cap` gets no
  warning (DECISIONS.md).
- **No sort name for a colour (docs).** The jerrycan author wrote
  `: Colour`, then removed it, because the cheatsheet documents no sort for
  an `(r, g, b)` tuple. The `Colour` sort is step 3 of the plan.
- **Two noise scales, one seed (docs).** The jerrycan author could not tell
  whether `pattern(noise, scale:3)` and `pattern(noise, scale:7)` are
  independent. The render shows them as distinct blotches. The cheatsheet
  says that two leaves with the same pattern and `scale:` share a phase, but
  not what different scales do.
- **`scale:` on noise (docs).** One author could not tell whether `scale:`
  is a repeat count over the region or a metric size. The `pitch:` rule
  answers it, but the hard-mask recipe does not point to it.
- **Pale colours.** The tank's `(0.50, 0.72, 0.52)` renders almost white.
  The scene-linear note is in the cheatsheet now; authors still write
  display-like values. Watch in the next round.

## Round r52 — `hull` over any set of points, and `flat: true`

2026-12-28, on PR #87. The round tests whether an author finds `hull` for a flat outline
and for a solid, and whether an author writes `flat: true` where the text cannot show the
plane. The briefs name no construct. Eight Sonnet authors read only the cheatsheet and wrote
once. The first six briefs never needed `flat: true`, so two more briefs followed.

| asset | valid | reached for | look |
|---|---|---|---|
| rocker_link | ✅ | `hull([disc, disc \|> move])`, two discs cut out, `extrude` | ✅ tangent sides, two holes |
| height_adjustable_perch | ✅ | the pill in z = 0, then `extrude` and a `slide` joint | ✅ |
| raked_trail_sign | ✅ | the pill in z = 0, then `extrude`, `rotx`, `move` | ✅ the board lies on slanted post tops |
| garden_rock_pair | ✅ | `hull` of 18 and of 13 points | ✅ flat facets, two shapes |
| ridge_tent | ✅ | `hull` of six points, four heights and lengths from `param`s | ✅ |
| flight_case_soft | ✅ | `cube \|> round`, which is the better tool here | ✅ at rest; the folded handle enters the lid (`W-CLASH`) |
| link_plate_set | ✅ | `hull([s, s \|> move], flat: true)` in a `fn` with a `Surface` argument | ✅ |
| shade_sail | ✅ | `hull([a, b, c], flat: true) \|> thicken`, three heights from `param`s | ✅ the cloth meets the tops at other heights too |

**8 of 8 are valid and look right. No author misused `hull`.** Seven authors used it. All
seven wrote the list form, and none wrote `hull(a, b)`. Both authors who needed `flat: true`
wrote it on the first try. Both kernels give the same meshes for the last two assets.

### What the authors had to guess (docs, fixed)

- **`flat: true` outside a slot.** The text showed it only for a height from a `param`. The two
  authors inferred that it holds for a `Surface` argument and for a tilted triangle. The
  cheatsheet now says so.
- **The front of a flat hull.** The sail author did not know on which side `thicken` adds the
  cloth. The cheatsheet now says that the front looks up.
- **Points inside the hull.** The rock author did not know if they are an error. They have no
  effect, and the cheatsheet now says so.
- **The radius of `ngon`.** It goes to the corner. The cheatsheet now says so.

### Smaller findings, not changed

- `flight_case_soft` is in `eval-rounds/r52/` and not in the corpus. Its source is valid, but the
  handle enters the lid when it folds. That is an error of the author.
- The review warns `W-OVERLAP` where the tilted cloth cuts the rim of a pole. The warning is
  correct: a flat pole top cannot fit a tilted sheet.
- Authors asked for the length unit, for a radius limit of `round` on a solid, and for a
  telescoping fit that the review accepts. None of these is about `hull`.

## Round r53 — features that no committed model uses

2026-12-28, on `main` at c622f106. The user asked: "refer to old evals to see if they were
exercised properly and maybe build new models using those features for real". The earlier rounds
marked `fill`, `faces` and `skin` "RESOLVED" after a Blender build. The Rust kernel, which makes
every export, did not build them.

Twelve blind Sonnet authors got briefs that name no feature. Four more got a brief that names it.
Each asset was checked, built in both kernels part by part, exported, rendered in EEVEE and viewed.

| asset | feature | found alone | valid | parts in Rust | look |
|---|---|---|---|---|---|
| cross_section_exhibit | `section` | yes | ✅ | 2 of 3: no steel plate | ✅ in Blender |
| pebble_tray | `fill` | yes | ❌ E-CAP | — | a corner at the seam |
| clad_reactor_pod | `faces` | no: `hull` of 8 computed corners | ✅ | all | ✅ |
| channel_buoy | `conical` | yes | ✅ | all | ✅ |
| deep_sea_observatory | `spherical` | yes | ✅ | all | ✅ |
| ergonomic_saw_grip | `smoothmin` | yes | ✅ | all; volume 2.3 % off | ❌ lumps, not a handle |
| offset_vent_joiner | `bridge` | yes | ✅ | all | ✅ plain |
| escape_pod_hatch | `once` | yes | ✅ | all | ✅; the GLB loops (AF-174) |
| lattice_launch_tower | `connect` | yes | ✅ | all | ✅ |
| stepping_stone_path | `rand` | yes | ✅ | all | ✅ |
| river_kayak | `loft([…])`, not `skin` | yes | ✅ | all | ✅ |
| festival_banner | `double_sided` | yes | ✅ | all | ❌ the colours are on the wrong sides (AF-171) |
| armoured_cargo_crate | `faces` | named | ✅ | 2 of 6: no armour | ✅ in Blender |
| kidney_side_table | `fill` | named | ❌ E-CAP | — | a corner at the seam |
| workshop_fuel_locker | `inset`, `caps` | named | ✅ | none: `inset` stops the export | ✅ in Blender |
| asteroid_cluster | `hash` | named | ✅ | all | ✅ |

**The headline: authors find these features, and the kernels lose them.** Eleven of twelve blind
authors found the feature or its replacement. Three valid assets lose parts in Rust. Two of them
export with exit code 0 and no word on stderr; only `aitna review` says `E-DROP`.

### Defects filed

AF-171 (`.front` and `.back` swap after a turn, both kernels), AF-172 (`fill` refuses every drawn
curve), AF-173 (a corner in a closed `catmull`), AF-174 (`once` in the GLB), AF-175 (no faces on a
tapered body).

### Cheatsheet lines that were wrong (fixed)

- `rotx(pi/2)` turns `+Z` to `-Y`, and the text said `+Y`.
- `(faces(s))[k]` is refused by the checker. The text now shows the `map` form.
- `fill(∂ shell)` is `E-CAP`.
- The `rand` example passed a `hash` as the index. Two authors stopped at it.
- Four authors put the front of the model on `-Y`. The text now says that previews show `+Y`.
- `inset` gives raised bars, and its `size` is in metres.

### Where the assets are

The two invalid tops are in `eval-rounds/r53/`. So are `cross_section_exhibit`,
`armoured_cargo_crate` and `workshop_fuel_locker`: they are valid, but the Rust kernel does not
build `section`, mapped `faces` and `inset`. They move to the corpus when it does.
`ergonomic_saw_grip` is there too: it is valid, and it does not look like a handle.

One committed source is not as its author wrote it: `river_kayak` has the cockpit at -0.147 and
not at -0.15. At -0.15 the cut leaves Blender vertices that the weld of `mesh_equiv` merges, and the
gate reads an open mesh (RESEARCH, "A cutter whose mesh lines run along those of the skin").

### What the user ruled on two features (2026-12-28)

- `square` stays, as sugar for `quad`, as `cube` is for `box`. Rust did not build it in this round.
- `superfrustum` is parked and not retired. No kernel builds it. It becomes a reserved word that
  the checkers refuse with a reason.

## Round r51 — the faces that a bevel or a round makes (AF-136)

Surface under test: the new default owner of a chamfer, and the selector `made:`. The briefs name no
construct. Four cold authors, one shot each, the cheatsheet alone.

| asset | valid | render | the construct that the author found |
|---|---|---|---|
| `worn_ammo_box` | yes | correct | `faces(body, made: round)` on a part that is a boolean |
| `gilded_keepsake_box` | yes | correct | `faces(body, made: bevel)` after a `move` |
| `granite_brass_pedestal` | yes | correct | `faces from base_block(made: bevel)`, and `faces from column` with its rim |
| `anodized_valve_block` | yes | correct | `faces(block, made: bevel, normal: …)`, sixteen times |

**Headline.** 4 of 4 valid, and each render agrees with its brief. No author used the old way (a
second, larger solid under the first one). `granite_brass_pedestal` read the rule "the first one
written owns it" and predicted the pale ring at the foot of its column.

**What the authors had to guess**, now in the cheatsheet: the corner patches are in the set; the
selector works after a `move` or a boolean; `normal:` of a finish keeps the faces within 33°.

**A gap that stays open.** "The chamfers around the top face" has no short spelling. A chamfer at 45°
is outside the 33° of `normal: (0, 0, 1)`, so the author wrote one finish for each direction, 16 in
all. Filed as AF-253.

## Round r54 — a cut of n flat faces, and a cut along a part of an edge

Surface under test: `bevel(r, segments: n)` as n flat faces, and `edge @ lo..hi` as a selector. The
briefs name no construct. Four cold authors, one shot each, the cheatsheet alone.

| asset | valid | render | the construct that the author found |
|---|---|---|---|
| `glass_paperweight` | yes | correct | `bevel(cut_width, segments: 3)` |
| `porch_post` | yes | did not build, then correct | `bevel(group([e1 @ a..b, …]), radius: r)` |
| `desk_drawer_front` | yes | correct | `round(e @ (1/3)..(2/3), radius: r)` |
| `timber_trestle` | yes | did not build, then correct | a `group` of ranges, then `round` of a `group` |

**Headline.** 4 of 4 valid, and two of the four did not build. Op-sem §5 permits `Path | Group(Path)` as the
selector and the checker takes it, but both evaluators took one `Edges` value only, and read the group as a
number. The authors wrote the correct program. The fix is in the evaluators (AF-218), and no source changed.

**What the tests of the fix found.** Ranges of one edge that overlap or touch gave no cut. They are one range
now. A second cut in a chain, on an edge that meets the first one, cut nothing and said nothing. The review now
gives `W-CUT-MISS` (AF-219).

**What the authors had to guess**, now in the cheatsheet: a `group` of edges is a selector, with ranges in it;
"wide" in the stop rule is the `radius:`; two cuts of different sizes go in a chain, when their edges do not meet.
`porch_post` moved its range in by the length of the stop, so that the square end keeps its full 0.4 m.

## Round r56 — the first module of the standard library, `import std "materials"`

(In the round the module had the name `metals`. It is `materials` since 2026-12-30, and the programs
below are the ones of the round with that one word changed.)

Surface under test: finished materials by name. The briefs ask for a metal and its finish in plain words,
and name no module, no entry and no direction word. Five cold authors, one shot each, the cheatsheet alone.

| asset | valid | render | what the author found |
|---|---|---|---|
| `brass_hand_bell` | yes | correct | `materials.brushed_brass` |
| `kitchen_rail` | yes | correct | `materials.brushed_steel` and `materials.brushed_copper` |
| `door_name_plate` | yes | correct, but the door lies flat | `materials.brushed_aluminium`, long side along Y |
| `champagne_cabinet_knob` | yes | correct | `materials.brushed((0.72, 0.60, 0.41), 0.35)` for a metal with no entry |
| `lift_call_plate`, after the fix | yes | correct, upright | `materials.brushed_steel`, built flat and attached |

**Headline.** 5 of 5 valid, and each author found the module and the right name with no help. The names
`brushed_<metal>` and the two parameters of `brushed` stay as they are.

**The gap was the DIRECTION of the lines.** All four of the first authors asked about it. The author of the
name plate found no way to run the lines across an upright plate, and laid the door flat. The cheatsheet
said only that `rotz` in a part does not turn them. The full fact, measured in the GLB: a pattern reads the
finished part in its own frame, so a transform inside the `part` line leaves the lines, and `attach` or a
joint carries them. The cheatsheet now says so, with an upright plate as its example, and the fifth author
used it at once.

**Open.** No entry takes a direction, although the plan asks for one ("direction from a frame"). A turned part
such as the bell gets straight lines, where a lathe would leave rings. Both need a frame on a solid pattern.
## Round r55 — organic form, with and without `superfrustum` (2026-12-29)

Surface under test: the reserved word `superfrustum` as a real primitive (an experiment branch, both
kernels), and the new kernel of `smoothmin`. Four briefs, two groups, two cold authors for each brief
and group: 16 programs, one shot each. Authors 1 and 3 had a cheatsheet with the primitive, authors 2
and 4 had one without it. No brief names a construct. The sources are in `eval-rounds/r55/`.

| Measure | with | without |
|---|---|---|
| programs that check and build | 8 of 8 | 7 of 8 (`ram_skull`, `E-SORT`: a mixed `weld`) |
| authors who used the primitive with no hint | 2 of 8 programs, one call each (the snout of the skull) | — |
| blind judge, "a good model of the brief", mean of the programs that build | 6.6 | 6.1 |
| blind judge, "one organic surface" | 6.3 | 6.0 |
| the skull alone, where the primitive was used: model, flow | 7, 5.5 | 7, 6 (one program) |

**Headline.** The primitive is not the reason for a good form. All 16 authors built the limbs with
`loft([…])` through posed sections and merged them with `smoothmin` or `weld(…, fillet:)`. Six of the
eight programs of the first group do not use the primitive at all. One judge gave
the scores from small renders, so a difference of 1 point has no meaning.

**The defect of the round.** 12 of 16 authors wrote `field(…)` round an operand. The checkers accept
it, and no kernel built it, so each of those parts was lost. Both kernels build it now, as the same
solid. The cause is in the cheatsheet: it said that `smoothmin` needs `Field`, and it did not say
which solids have it. The entry now says that each solid is a legal operand, and what `k` measures.

**A second defect.** A cut after a blend was refused in three programs ("a directed edge is used
twice"). The new extraction shared one vertex between two sheets of a thin form. It is fixed in both
kernels (RESEARCH, ONE_VERTEX_PER_SHEET). The scores are from the fixed kernel.

**Gaps that stay open.**

- All four hands have a band across the knuckles, where the fingers start inside the palm.
- No spelling gives a closed `loft`. Four of four saw handles are an open loft plus a separate grip.
- No spelling gives a tube with a changing width along a curve. Each horn is a `loft` of discs that the
  author turned by hand. This is the "scale of a sweep as a function of the position" of the TODO.
- The end of a `loft` is flat. Each finger tip is a separate sphere.


## Round r59 — the cheatsheet against the language docs (2026-12-30)

Surface under test: `docs/language/` (15 pages of `materials/`, 2 of `together/`, an index). Six briefs that need
materials or a fracture. Three conditions: only the cheatsheet, only the docs folder, both. One cold author for each
brief, model and condition: 36 programs, one shot each, 18 Sonnet and 18 Haiku. The sources are in `eval-rounds/r59/`. The orchestrator
exported each GLB, rendered it, and scored the pictures with the labels hidden: 2 is right, 1 has one fault against the brief,
0 lost the main point.

| condition | author | builds first time | picture, of 12 | text read, mean |
|---|---|---|---|---|
| cheatsheet | Sonnet | 6 of 6 | 8 | 77 k tokens |
| docs | Sonnet | 6 of 6 | **12** | **26 k** |
| both | Sonnet | 6 of 6 | **12** | 44 k |
| cheatsheet | Haiku | 6 of 6 | 4 | 67 k |
| docs | Haiku | 6 of 6 | 7 | 25 k |
| both | Haiku | 6 of 6 | 8 | 63 k |

**Headline.** With the pages, the pictures are better and the authors read about a third as much. A clean check says nothing here: 36 of
36 build, and 16 of 36 have a fault that only the picture shows.

| brief | sheet S/H | docs S/H | both S/H | the usual fault |
|---|---|---|---|---|
| walnut side table | 2 / 1 | 2 / 1 | 2 / 1 | grain across the legs |
| rusted barrel | 0 / 0 | 2 / 0 | 2 / 0 | a decal erased the rust (AF-391); label lost |
| worn brushed plate | 2 / 1 | 2 / 2 | 2 / 2 | coarse ribs in place of brush marks |
| amber bottle | 1 / 1 | 2 / 1 | 2 / 1 | milky glass from `alpha:`; no cork to see |
| broken stone and brass | 2 / 0 | 2 / 2 | 2 / 2 | the brass painted as stone |
| night control box | 1 / 1 | 2 / 1 | 2 / 2 | the stripe above the lamps, or in huge squares |

**Why Haiku fails with the cheatsheet.** The materials start near line 1575. A single read ends at line 1365, and most Haiku authors
stopped there or used a search to go on.

**A defect of the round, AF-391.** One decal on a patterned face turns that face white in the GLB. Three of six barrels lost
their rust. The two Sonnet authors with the docs were safe only because the page warned them about another fault (AF-390).

**Generalized fixes.**

- Wood: the recipe takes the trunk as an argument, and a section says that each direction of a part has its own trunk.
- Glass: no `alpha:` (also in the example of the cheatsheet, which two authors copied), a value for amber, how far a cork stands out.
- Decals: the host needs a plain colour, and a program for a label that is a thin part.
- Finish: the first copy on the front face is at the right side of a viewer.
- Patterns: `pitch:` is one square of a checker. Colour: a hazard yellow that is not orange.
- Index: how a program is written (`#`, one statement on a line, `result`), and the basic shapes, until their pages exist.

**The loop.** Fresh Haiku authors had the repaired docs for the four briefs that failed. Table and bottle: right. Barrel and control box:
right in content, but the comments were `//`, so they did not parse. The index got the rules of writing, and two more fresh authors gave a right barrel and
a right control box.

**Limits.** One author for each cell. The orchestrator wrote the pages, the briefs and the scores. The brief of the broken
stone is close to one page. The preloaded `CLAUDE.md` of the repo was in the context of each author. The checks ran after the authors, with the Rust
kernel; the pictures come from its GLB in Blender, not from the Blender realizer.

**What stays open.** Each author without the cheatsheet asked for the pages of the shapes: the order of the arguments of `cone`,
where a solid has its middle, which way `extrude` and `thicken` grow.

## Round r63 — a sweep whose section changes along the rail: three spellings

2026-12-29. Eight blind Sonnet authors, three briefs, one cheatsheet per spelling. The three texts had the same place,
the same three examples and the same length. The programs are in `eval-rounds/r63/`.

| Spelling | Example |
|---|---|
| (a) a closure of `s` | `sweep(p, scale: { s -> 1 - 0.7 * s }, twist: { s -> pi * s }) along rail` |
| (b) an `Ease` | `sweep(p, scale: remap(linear, 1, 0.3), twist: remap(linear, 0, pi)) along rail` |
| (c) the profile as a closure | `sweep({ s -> p \|> scale(1 - 0.7 * s) \|> rotz(pi * s) }) along rail` |

| Brief | (a) | (b) | (c) |
|---|---|---|---|
| `candy_column`: a linear taper and two turns | used, correct | used, correct | used, correct |
| `ram_horn`: thick for one third, then to a point | used, a formula with `max` | used, `stops` with 10 values read off by eye | used, a block with two `let`s |
| `aircraft_propeller`: a chord with a maximum, a linear thickness, an angle | used, a pair from two `fn`s | **not used**: seven `loft` sections written by hand | not asked |

(a) and (b) were built. (c) has no build, so its two programs were read and not run. The one program that no checker accepts is
(b) `aircraft_propeller`: its `fn section` has the name of a head (`E-SHADOW-HEAD`).

**The headline.** A simple law works in each spelling. The spellings separate when X and Y have different laws, or when
the law has a maximum in the middle. The closure says both directly. The author with the `Ease` left the new
construct and went back to the hand-written sections that it must replace.

**Recommendation: (a), and an `Ease` or a constant is legal in the same place.** The three denote one function of `s`.
- (c) reads well, but it promises more than the ruling: a closure can return a `disc` for one `s` and a `quad` for another. The
  checker must then refuse most of what the form permits.
- `stops([…])` is the shortest text for a law that the author reads from a drawing. `clamp`, `remap` and `smoothstep`
  refused a number at the time of the round (they take one now), so a closure wrote `min(1, s / 0.12)` and an `Ease` wrote `smoothstep(linear, 0, 0.12)`.

**What the authors had to guess.**
1. **Where X and Y of the profile stand on the rail** (5 of the 7 authors who used the new form). (a) `aircraft_propeller` assumed
   X to X on a vertical rail. It is X to world -Y, so the program was valid and its blades stood 90° wrong. The cheatsheet
   now gives the rule. The frame then changed
   to X on X for a rail straight up (DECISIONS), so the program of this author is right as written, and the corpus holds it.
2. Whether two turns on a rail of two points are smooth (4 authors). They are: the law makes its own stations.
3. How to write a spiral rail (3 authors wrote 11 to 13 points by hand). The sweep of a point answers it.

**Two old defects that the round found.** The cheatsheet still said that `min` and `max` drop a third value (AF-100, fixed). The
reference parser refused a closure as an argument, which the grammar and the Rust parser accept.

## Round r60 — the agent of the editor, with and without the materials part of the cheatsheet (2026-12-30)

**This round is an approximation.** The authors were subagents, not the agent of the editor. Each one read the prompt of the
editor from files, and wrote one program with no check, no build and no screenshot. The real agent has all three. The real run is
`ide/tools/agent-eval.mjs`, and nobody has done it yet.

Question: does the agent lose quality if its prompt has the index of the language docs and the tools `search_docs` and `read_doc`
in place of the materials part of the cheatsheet? Six briefs, two conditions, one Sonnet and one Haiku author for each: 24
programs, in `eval-rounds/r60/`. The orchestrator scored the pictures with the labels hidden: 2 is right, 1 has one fault, 0 lost
the main point.

| prompt | size of the prompt | author | builds first time | picture, of 12 |
|---|---|---|---|---|
| cheatsheet in full | 174 k characters | Sonnet | 6 of 6 | 12 |
| pages in place of the materials part | 152 k | Sonnet | 6 of 6 | 12 |
| cheatsheet in full | 174 k | Haiku | 6 of 6 | 8 |
| pages in place of the materials part | 152 k | Haiku | 6 of 6 | 8 |

| brief | full S/H | pages S/H | the fault |
|---|---|---|---|
| marble chess board | 2 / 1 | 2 / 1 | grey patches or blobs in place of veins |
| glazed mug | 2 / 1 | 2 / 1 | speckles in columns, or in large blotches with a loose handle |
| plaque with golden repair | 2 / 2 | 2 / 2 | |
| machinist's block | 2 / 1 | 2 / 1 | coarse marks; a chamfer of 0.07 mm (AF-393) |
| desk lamp, two joints | 2 / 1 | 2 / 1 | the shade points the wrong way |
| spiral stair | 2 / 2 | 2 / 2 | |

**Headline.** The two prompts give the same score on each brief and with each model. The pages lose nothing, and they gain
nothing. The prompt is 13 % smaller, but the authors read pages in its place: the text that an author read is about equal
(84 k tokens for Sonnet in both, 92 k and 85 k for Haiku). Two of the six Haiku authors read no page, on briefs that name no material.

**What the round cannot show.**

- One author for each cell. A difference of one point is noise, and so is an equal score.
- Sonnet has 12 of 12 in both conditions, so these briefs cannot show a loss for it.
- The CLAUDE.md of this repo was in the context of each author.
- The first hidden order leaked to the orchestrator, who made a new one before the first look at a picture.
- One score is not blind. The picture of one block (pages, Haiku) did not show a chamfer. The orchestrator opened the key,
  measured the GLB, and gave a 1. With a 2, the pages would have 9 of 12.
- One author (pages, Haiku) corrected its file once after it wrote it. It ran no checker.

**Gaps that are general.**

- No page gives a recipe for marble or for veins. A search for "marble veins" finds only the page of solid patterns.
- No page shows a change of material at a height, such as a glaze line.
- `edges(…, direction:)` takes the rim of a hole too, and the cut then becomes very small: AF-393. The authors who made the chamfer
  before the hole did not have the fault.

**Decision.** None yet. The materials part stays in the prompt until a real run with `agent-eval.mjs` gives at least the same score on
each brief.

## Round r61 — authors with the language pages alone (2026-12-30)

Question: can an author who has only the list of the pages, `search_docs` and `read_doc` write a correct program? There was no
cheatsheet, no prompt of the editor and no checker. Six briefs, one Sonnet and one Haiku author for each: 12 programs, in
`eval-rounds/r61/`. The sixth brief is the repair of `music_box_broken.aitna`, with the text of the checker. The transcripts
show that each author read only the list and the two commands, and wrote its file one time.

| author | builds first time | picture, of 12 | searches | pages read, for each author |
|---|---|---|---|---|
| Sonnet | 6 of 6 | 12 | 16 | 19 to 27 |
| Haiku | 6 of 6 | 7 | 39 | 14 to 22 |

2 is right, 1 has one fault or more, 0 lost the main point. The orchestrator knew who wrote each program: the scores are not blind.

| brief | Sonnet | Haiku | the fault of Haiku |
|---|---|---|---|
| garden gate, quarter turn | 2 | 1 | the gate hangs on the right post, and the straps are on the back |
| cabinet with three named looks | 2 | 1 | one trunk, so the grain runs across the doors; the knobs are half inside the doors |
| bottle rack, rows and columns change | 2 | 2 | |
| toy with five rings | 2 | 1 | the rings hang in the air with gaps, and do not lie on each other |
| lamp with glow and milky glass | 2 | 1 | the shade has flat facets and nothing holds it |
| repair of four errors | 2 | 1 | all four errors are gone, but the lid hangs on the front edge and turns down through the box |

The cabinets build with each of the three looks and at both ends of the width. The racks build at both ends of rows and columns.

**Headline.** The pages alone are enough to write a program that builds: 12 of 12. No fault in a picture came from the syntax.
Two of the five faults of Haiku come from left and right, or front and back.

**What the authors looked for and did not find.** The number is the number of authors, of 12, from their reports and the search logs.

| gap | authors | what the docs say today |
|---|---|---|
| one joint that moves several parts | 3 | the way out (a shape in a shape, or a `weld`) is on `controls/shapes-in-shapes`, with no word such as "several parts" |
| the grain for a part with boards in two directions, or for one named look | 3 | `materials/wood` says one trunk for each direction, and not how, when one finish covers all |
| the grain on a round base or post | 2 | only blocks and a leg |
| a ring or torus as a word | 2 | the form is on `shapes/sweep`; the page of solids does not name it |
| milky glass, and a bulb seen through glass | 2 | "milky" stands only in a warning about `alpha:`, which one author found unclear |
| the plane of a `grid` in space, and which way `rows` and `cols` go | 2 | not said |
| whether `gap:` is a step or a clear space | 1 | not said: `offset:` of `linear` is "the step", `gap:` has no such line |
| holes in the front face, not through | 2 | no example; `combine/cut` has the rule in words |
| `weld` round a `map` | 1 | only round `linear`, `grid` and `radial` |
| parts that lie on each other: touch, or a gap | 2 | `errors/solids` gives the codes, and no advice for a stack |
| a shaft that turns in a hole | 1 | no page |

**Defects that the round found.**

- **The search does not find a page by its name.** `points()` in `ide/src/agent/doc-tools.js` reads the title, the `also:` words, the
  summary and the text, but not the name. For 12 of the 88 pages, a search for the words of the name does not give the page in
  the first five: `join`, `a-part-that-can-go`, `functions`, `maths`, `shapes-in-shapes`, `material`, `solid-patterns`, `animate`,
  `hinge`, `slide`, `spin`, `turrets-on-one-port`. One author searched for `spin` and did not get `motion/spin`. The list of the
  pages in the prompt hid the defect.
- **`W-SEAT` measures from the middle of the axis segment, not from the line.** A wheel on the line from `(0, 0, 0)` to `(0, 0, 1)`
  gets `W-SEAT` "0.45 away" (AF-422). The same wheel on the segment to `(0, 0, 0.05)`, which is the same line, gets none. Both music
  boxes and the straps of one gate got this false report.
- **The review does not report a part that stands inside another one at its `rest:` pose** (AF-423). The lid of the Haiku music box stands inside the
  box at rest, and the review is silent. `motion/check-the-motion` says "plays the joints", which is too much.
- Four of 12 programs got `I-LABEL-NAME`, for `width`, `depth`, `rows`, `cols`, `height`, `gap` and `inner`. Only the page of errors names the rule.

**What the round cannot show.** One author for each cell. No author with the cheatsheet wrote these briefs, so the scores say nothing
about pages against cheatsheet. The CLAUDE.md of this repo was in the context of each author. The scores of r60 are on other briefs.

**Done after the round, on the same branch.** The search counts the name of a page, with a test that each page is in the first five for its own
name. Each gap in the table has its text, and a test searches with nine of the queries that failed. New: `together/boards-with-one-look`, the table
"which way it opens" on `motion/hinge`, "one joint, several parts" on `controls/shapes-in-shapes`, "holes in the front" on `combine/cut`, and milky glass on
`materials/glass`. The two defects of the review are AF-422 and AF-423.

**Second run.** Five fresh Haiku authors got the five briefs where Haiku had a fault, with the changed pages (`eval-rounds/r61/haiku_after/`). All
five programs build. The score on these briefs is 8 of 10, and it was 5 of 10.

| brief | before | after | what is different |
|---|---|---|---|
| garden gate | 1 | 1 | the left post is right, and the straps are on the front; but the gate hangs 3 cm from its post, and no metal goes across |
| cabinet | 1 | 2 | the grain goes up the doors, and the knobs stand out |
| toy with rings | 1 | 2 | the rings lie on each other |
| lamp | 1 | 1 | a smooth shade of milky glass that looks lit; still nothing holds it |
| repair | 1 | 2 | the lid opens up, on its back edge; the shaft has its hole |

The authors named the new text as their source: the table on `motion/hinge`, "one joint, several parts", the trunk of a round base, and the milky glass. It
is one author for each cell, on the briefs that the text was written for: the pages repaired these faults, and the run does not say how other
briefs do. The lamp author also found a fault in the new glass example (its cylinder cut nothing), and the cabinet author read `◌` as a stray
character. The example is corrected, and the programs of the pages now write `90°`.

**Still open.** A part that nothing holds: the review says `W-FLOAT`, but an author with no review does not see it.

## Round r62 — the standard library of materials (2026-12-30)

Question: does an author who reads only the cheatsheet find `import std "materials"`, and does it give the right material? Part 1 came
before the library had its names: four authors knew only that a library exists, and wrote the names that they expected (DECISIONS,
"The names of the material library"). Part 2 is this table. Two briefs, one Sonnet and one Haiku author for each, one shot, no
checker. The briefs do not name the library. The programs are in `eval-rounds/r62/`.

| brief | author | checker | materials written | export | weight |
|---|---|---|---|---|---|
| walnut shelf | Sonnet | OK | `mat.walnut` `mat.brushed_steel` `mat.brass` | **2 parts lost** (AF-424) | not whole |
| walnut shelf | Haiku | OK | `mat.walnut` `mat.steel` `mat.brass` | OK | 4.2 kg |
| tablet stand | Sonnet | OK | `mat.anodized_blue` `mat.brushed_brass` `mat.oak(trunk: mat.along_z)` | OK | 2.4 kg |
| tablet stand | Haiku | OK | the same, and `inside: mat.aluminium` on the body | OK | 5.8 kg |

**Headline.** Four of four found the library with no hint, and each name was right the first time. Both authors of the stand turned
the grain of the feet with the trunk. The pictures show the right material on each part.

**What it found.**

- **AF-424**, a defect of the kernel: a `bevel` of an L of two boxes, and then a hole, loses the part at most radii. The checkers accept it.
  With a bevel of 1 mm in place of 0.8 mm the shelf exports.
- An author did not know if a coated material has a weight, and wrote an `inside:` that changes nothing. The cheatsheet says it now.
- Two authors did not know which axis the columns of a bare `grid` take. The cheatsheet says it now: columns along X, rows along Y.

**Limits.** One author for each cell. The orchestrator wrote the library, the briefs and the scores, and the `CLAUDE.md` of this repo was in
the context of each author. The pictures come from the GLB of the Rust kernel in Blender. The end grain under the feet was not seen in a picture.

## Round r63 — a turned plank and its grain (2026-12-31)

Question: inside one part, `plank |> rotz(90°)` turns the shape, and the solid pattern stands still. Do authors expect that, and what do they
write? The other rule: the plank carries its grain. 18 authors (Haiku and Sonnet, nine briefs, one shot, no checker) and 4 readers. No brief names
the question. In the briefs with boards, one model had the cheatsheet alone and the other had `docs/language/` too. The programs are in `eval-rounds/r63/`. Each one was
exported and looked at under BOTH rules: the other rule is one line in `realize.rs::place_tex`, never committed.

| test | rule today | the grain turns with the piece |
|---|---|---|
| 12 models with boards in several directions: grain along each board | **10 of 12** | 8 of 12 |
| 6 models from one block or welded: one pattern runs through | **6 of 6** | 3 of 6 |
| 4 readers: which way does the grain run on a turned piece? | 2 | 2 |

All 18 programs passed the checker at the first try.

**Headline.** The other rule repaired no program and broke two good ones. Authors draw a board in its final direction and name a trunk
(9 of 12), or draw a piece flat, stand it up and name the trunk in the directions of the finished model (`walnut_photo_frame` and `park_bench` by Sonnet).
With the other rule that named trunk turns too, and the long faces show end grain.

**What it found.**

- The failures are boards with NO named trunk, and both rules leave them wrong: the uprights of `walnut_photo_frame`, and the legs and arm rests of
  `park_bench` (both by Haiku). Nothing warns. A note in the review could find a long piece whose grain runs across it.
- With the other rule the welded bow of `barge_hull` (Haiku) has a straight edge in its rust, and the basin of both `sandstone_steps` no longer matches the block.
- The text that the readers got does not say if "along X" is the X of the part or of the piece. All four said so.
- The combinators (`ring`, `radial`, `linear`) carry the grain of each copy today. The spokes of both `cart_wheel_ash` are right.
- The case FOR the other rule is a plank turned by `rotz` with no named trunk. No author wrote it.

**Limits.** One program for each cell. The `CLAUDE.md` of this repo was in the context of each author. The rule is the choice of the user, who
has the pictures. The note is not built, so nobody counted its false alarms.

**What followed.** The user kept the rule and took a message: `W-GRAIN-ACROSS` (DECISIONS). Four cold authors (three Haiku, one Sonnet) then got a wrong program and
the text of the message: two tables of round r59, one of them shorter, and the bench. All four repaired it at the first try, and the row is gone. The
three with a wood of their own had to guess that the function needs the trunk as a param. The message says it now.

## Round r64 — what a bar does at a sharp corner (2027-01-01)

Question: does an author who reads only the cheatsheet find the form of the corner that the brief describes? Three briefs, one Sonnet author for
each, one shot, no checker. No brief names a word of the language. The programs are in `eval-rounds/r64/`.

| brief | written | checker | picture |
|---|---|---|---|
| `door_casing`: crisp corners, one width | no `corner:`, which is the miter | OK | right |
| `bumper_guard`: sharp inside, round outside | `corner: pivot` | OK | right |
| `tube_grab_rail`: bends of 60 mm in space | `corner: fillet(…)` with an `annulus` | OK | right |

**Headline.** Three of three wrote the right form at the first try, and each picture matches its brief.

**What it found.** All three programs are right, but each author had to guess at a place where the cheatsheet said nothing. It says it now:

- Two authors did not know on which side the X of the profile lies. On a flat rail, and with `up:`, it points to the left of the travel.
- One author did not know that a pivot turns about the rail, and not about the middle of the profile.
- One author did not know how long a leg must be for a fillet: `radius * tan(turn / 2)` for each corner.

**Limits.** One author for each brief. The brief of the guard describes the round outside in detail. The `CLAUDE.md` of this repo was in the
context of each author.
