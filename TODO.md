# Aitna — TODO / Deferred Improvements

Small, deliberately-deferred improvements that aren't bugs. Each is safe to skip;
none blocks the port. Larger design threads live in `spec/` (see the `DEFERRED`
sections); surprising *current* behavior lives in `RESEARCH.md`.

**Start with "STATE OF PLAY" below** — it carries the current work order, what is
in flight, and what waits on a ruling. The rest of this file is the deferred
backlog, oldest entries last.

---

## STATE OF PLAY — 2026-12-30 (read this first)

Release 0.3.0 closes IR 8. IR 9 is open: a finish region holds the direction of each copy (AF-235), and a
`Sweep` its law and its `up`. An incompatible change joins it until a release closes it.

**In work, in the order of the landings:**

1. The editor: instant sliders of materials and joints, live versions side by side, several ideas from
   the chat, the layout. Then an exact build during the drag of a size.
2. The breakables: `density:`, `inside:`, `break … with: fracture(…)`, the second file of an export, the
   crate, and the slider that pulls the pieces apart.
3. The language: default values of `fn` params, the three errors of a call with no effect, the glued
   minus, `weld` as one solid, the rules of `# aitna-ignore`, the field sort.
4. The materials of the standard library, and the pages `errors/`, `export/` and `start/` of the docs.
5. The X-ray view, the strike craft and the inlaid table: the user approved the look of each.

**The user looks first:** a body that bends, and the spelling of a cut view in the command line.

**Rules of the landings.** CI starts only on a PR to `main` that has no conflict. Merge main into a
stacked branch after each landing. A golden or a baseline moves only with a reason in the PR.

## 2027-01-01 — the corners of a sweep (branch `feat/sweep-corner`)

BUILT: the true miter, `corner: pivot` and `corner: fillet(r)`, and `I-SWEEP-MERGE` (DECISIONS, "A sharp corner of a `sweep` is a miter").
It stands on `main` and `feat/bounds-of-a-shape`. Open, and each one waits on a ruling: a round tube that is wider
than its bend, and a planar rail that folds (`agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md` §10.4).
`bounds` of a sweep with `corner: pivot` has no exact box.

## 2026-12-31 — the poses that move all joints together (branch `fix/clash-sampling`)

BUILT: independent steps, the end rows, and 64 samples (RESEARCH, "Steps that are multiples of one number do not fill a box"). The
strong form is BUILT too (branch `feat/pair-poses`): a search for each PAIR of parts, over the joints that move that pair (`clash/seek.rs`). It adds
13 % to the review of all programs with joints. It finds `hook` in `cab_shell` of `tower_crane`, and the bottom bolt of `escape_pod_hatch` in its
keeper; both programs had rows of the same kind before.

REPAIRS in our own examples, each one a true contact that the new poses show: the spreader of `harbor_crane` rises through the machine room
with the trolley at the tower (0.5); the hook block of `tower_crane` rises into the jib (0.011); the front and rear thighs of `walker_bot`
touch when both lean inward (0.0025); the tool of `parked_tool_arm` folds into the latch (0.015); the clapper of `brass_hand_bell` goes
through the wall when it swings in both directions together (0.004); three cleats of `conveyor_curved` pass through the lips (0.008); lights 0
and 1 of `banked_racetrack` stand on one spot, because `gap:` on a swept ribbon does not give its distance (AF-499). `escape_pod_hatch` turns the hatch with the bolts
out (0.017): the machine never does that, so it needs an interlock and no other shape.

## 2026-12-31 — conformance in three speeds (branch `ci/daily-conformance`)

BUILT: the fixed set of a pull request, `conformance-daily.yml`, `models.yml` and the block of a release (DECISIONS, "Conformance tests
the kernels and not the models"). A full run with an empty store takes 2 h 50. The recorded times in
`grammar_freeze/corpus_seconds.json` are those of our kernel; `corpus.py --record` writes new ones.

**The focused set (branches `test/focused-set` and `test/small-language-programs`).** BUILT (DECISIONS, "The fixed set is small
programs"). A repaired defect brings its small program with it. Four past differences still have none (DECISIONS, the list).

## 2026-12-31 — the detail of an export (MERGED)

[agent-plans/2026-12-31-export-quality.md](agent-plans/2026-12-31-export-quality.md) has the design. The kernel, the CLI, the
Blender names and the export panel of the editor are built.

**Small and separate:** five parts of `orbital_dock` stand 8 mm off its hull at the rim: the four pylons and the horn. They sit on
a frame, and `by:` is a hand-built frame or absent, so `I-SEAT-TANGENT` says nothing. Repair them the next time that somebody opens
the file: `anchor root = planar(normal: (0, 0, -1)) on boom`, and `to: skin_chart at: (u, v)`. Check the turn of each pylon.

NEXT, all RULED by the user on 2026-12-31, each a small branch: `--texture-size N` as an exact size, also for one material (`walnut=4096`) and up to 8192, with
`--max-texture-size N` for the old meaning (`feat/texture-sizes`); `--texture-memory 64MB` as the budget of the whole model; the same options in the
export panel of the editor.

## 2026-12-31 — the merge of an export (branch `feat/export-merge`)

BUILT: `--merge parts|all|none`, on by default (DECISIONS, "An export merges the copies inside a named part"). Open: a ruling on
the limit of 32 KiB for a copy; the triangles and the draws in the export panel BEFORE a download; one palette for all plain colours of a moving
group (the engine-ready plan, Part 3, rule 2), which is the large gain for a machine.

## 2026-12-31 — decals as meshes (branch `feat/decal-layers`)

BUILT: `--decals baked|layers`, `baked` by default (DECISIONS, "`--decals layers` gives each mark its own mesh and material"). Open: an
option for the view distance; a choice in the export panel of the editor, beside **Merge**; a look at the
files in Unity and in Unreal; a mark on a round wall whose size moves keeps its size too, as one on a flat face does.

The steps on the triangle of `warning_placard` are in its artwork: a PNG of 32 × 32 pixels with an alpha of 0 or 255, so one pixel
is 5.25 mm. The raster already has 8 texels for each pixel, so a larger one shows the same steps. Give the program a larger
picture, or write the triangle as a `polygon`: its edge is then sharp in both modes, and `layers` cuts it with no transparency.

## 2026-12-29 — the history of a design in the IDE (MERGED as #155)

`ide/README.md`, "The history", has the table of the actions. Named checkpoints hold the small edits
between them (DECISIONS, "Checkpoints are the map"). PROPOSED, waits for a ruling: what Ctrl-S does
(today it downloads the `.aitna` file).
Next: agents on
branches of their own (`agent-plans/2026-12-30-parallel-agents.md`): slices 1 and 2 are BUILT, and the user
looks at them before slice 3. The live models side by side, with their sliders
and one clock (slice 4), are BUILT. Open: the instant sliders in the models side by side. The models share equal
Next: agents on
branches of their own (`agent-plans/2026-12-30-parallel-agents.md`): all four slices are BUILT, the start of several ideas from
the chat (slice 3) on `local/chat-ideas`, and the live models side by side, with their sliders and one clock
(slice 4). Open: the instant sliders in the models side by side. The models share equal
materials on the graphics processor, and the program of an instant slider writes into a material. So each
model first needs its own copy of the materials that move, and a search for its program (two compiles) in a worker
of the pool.

## 2026-12-30 — default values for the params of a `fn` (branch `feat/fn-defaults`)

BUILT in both kernels, the three parsers, the generator, the naming law and the docs (semantics §4.3).

## 2026-12-30 — a param picks a named thing (branch `feat/named-choices`)

BUILT in both kernels, the review, the editor and the docs: `param x: Shape in <a, b> = a`. One AST pass
puts the option in the place of the pick (`aitna/picks.py`, `picks.rs`; semantics §4.2). The example is
`eval/programs/hall_cabinet.aitna`, and `night_runner` picks its wheels and lamps. Open: the instance
records leave out the pick (TECH_DEBT); how one GLB carries all the options (the plan, §4); the portal
crane, the hexapod and the iris hatch still number their options with `when_is`; a row of the review
of an option names no line.

## 2026-12-31 — named clips (branch `feat/named-clips`)

BUILT: `clip NAME = { animate … }`, and on `feat/sequence`, `sequence NAME = [ … ]` (`DECISIONS.md`). Open: the selector in
the viewer and the editor; two steps that overlap.

BUILT on `feat/rangeset`: `rangeset NAME = [ … ]`, the joints that move together, and `I-REACH`. BUILT on `feat/instance-joints`: `left.swing`, a joint of an
instance, in `animate` and in a `rangeset`. Open: the sets and the clips that an instance brings (`left.reach` in a set, `left.grab` as a step); `--only=NAME`, a review of one clip or one set; the sets in the `extras` of the GLB; a
group of sliders for each set; a click on a group of `I-REACH` that shows its pose in the editor, with the selector of the clips.

## 2026-12-29 — a clip moves, turns and scales a part with no joint (branch `fix/anim-scale-channel`)

BUILT: AF-303, with AF-272 and AF-302. `rust/aitna-core/src/part_motion.rs` holds the method, and `DECISIONS.md`,
"Animation lowers to node-TRS + morph weights", holds the rule. AF-304 (`animate` with the name of a DOF) is BUILT too. Open:
the three limits in `TECH_DEBT.md`.

## 2026-12-29 — a size that moves (branch `feat/moving-sizes`)

BUILT, step 1 of `agent-plans/2026-12-29-moving-sizes.md`: a size of a primitive, a flat region, an `extrude` or a
`loft` moves in a GLB clip as morph targets, with a measured error. Next, in this order: a tube with joints for a
large bend, the live view, a boolean over a moving size, and the target that renders frame by frame (its plan:
`agent-plans/2026-12-29-frame-target.md`).

## 2026-12-29 — the direct viewport (MERGED as #52)

BUILT, and the default of the IDE by a ruling of the user: `agent-plans/2026-11-10-direct-threejs-target.md`, §9.
Patterns run in the fragment shader, and only a changed part is sent. Open: the frame time on a phone and
on a real graphics card is not measured.

**Instant sliders** (branch `feat/instant-sliders`, §10 of the same plan) are BUILT: a slider of a material or
of a joint shows its value in the next frame, with no compile. 28 of the 98 sliders of the corpus are instant.
**The live build** (branch `feat/live-exact`, §11) is BUILT: a drag of any other slider builds again and
again, one build at a time, and each picture is an exact build of the newest value.
**The exact clock** (same branch, §12) is BUILT: each joint is a function of the time of the frame, and no line
between samples. A part that moves with no joint has denser poses.
Waiting for a ruling: the vertices of a part as functions of the params, and the mean of a pattern
(TECH_DEBT, "The mean of a pattern under a `smoothstep` depends on the pitch").

## 2026-12-29 — `speedway`, a whole racetrack (branch `feat/racetrack-showcase`)

`aitna/environments/speedway.aitna` is the first environment, in its second form: textured road, wire
fence, the stand as a building with 5,400 people, pits with crews, 46 race cars, woods and hills.
The user is content with the look for now. It has no goldens and no copy in the IDE examples:
TECH_DEBT and `aitna/environments/README.md` say why. `rust/aitna-cli/tests/models/speedway.rs`
measures each wheel against the road. The first form, for timing comparisons, is the file at commit
59f26045.

Measured on a shared 4-core machine with the CLI of the tree of `perf/joint-only-compile`: 3.07 million
triangles, 176 MB. The export takes 23 s with the clip and 21 s without it. Before that change the
clip took 104 s, with the same bytes. AF-260 to AF-282 file what the asset exposed. **AF-263** decides the road: step 1
after 0.2.0 and step 2 in 0.3 let patterns replace the embedded pictures. **AF-113** decides the size.

With the bundle of 00f1333, the first frame in the browser editor came after 28.5 to 28.9 s and full quality after 47 s, with
software graphics. The worker timeout is 30 s, so a slower computer can fail to open the asset. Each
of the 14 sections has its own crowd: 5,328 of the 5,400 people are different, and no section has two
equal ones. That costs 3.4 s of export time against three kinds of section, and it rules out a shared
mesh for a section. A shared body or head stays possible. Shared meshes come first; the timeout stays.

## 2026-12-29 — the generative tester builds in Rust (branch `feat/generative-rust-lane`)

BUILT. CONTRIBUTING, "The `generative` baseline", says how to use it.

- `grammar_freeze/generative.py` exports 2,000 programs with fixed seeds with the CLI and
  compares the IR of the two kernels. The workflow `generative.yml` runs it on each pull
  request, and `generative-nightly.yml` runs new seeds. When it started, 734 programs had a
  gap. The pins can only get fewer.
- `grammar_freeze/generative_laws.py` holds the laws that need no second kernel: a motion of
  the operand is a motion of the result, the full range changes nothing, and pieces compose.
- `aitna/fuzz_sorts.py` writes the current spelling. `aitna/fuzz_coverage.py` reads each word,
  option, clause and named choice from `vocab.py` and the parser, and one that no program uses is red.
  `aitna/fuzz_forms.py` is the table of forms, and a new statement goes there.
- A red nightly run opens one issue on `main`, and a green one closes it.
- A correction of the first measurement: `chain` of jointed links did build in Rust. The gaps
  were a chain of a plain solid, and a pipe after a layout of a shape (AF-232).

OPEN: a patch or a selected face as
geometry (AF-228, the smooth-loft plan), an instance as a value (AF-230), a moved Point, plane
or edge selection (AF-221). The language has no `if`, so no program has one.

## 2026-12-28 — `solar_concentrator` as a showcase (branch `feat/solar-concentrator-showcase`)

The mirror field keeps its idea and its `drive`, and it is now a solar plant at 1:10 with 12
params. `rust/aitna-cli/tests/models/solar_concentrator.rs` reflects the sun on each facet of the exported
GLB and asks that the ray enters the receiver. AF-100 to AF-109 and AF-190 file what the asset exposed.
With #83 the first frame in the browser takes 0.7 s, and the asset moves after 0.9 s (AF-101 and
AF-190, both fixed). AF-108 is fixed. Open, for a ruling: AF-106. **AF-100** is the cheap one to fix
first: `max(a, b, c)` drops `c` with no message.

## 2026-12-28 — `iris_hatch` as a showcase asset (branch `feat/iris-hatch-showcase`)

A powered iris on the mechanism library. `rust/aitna-cli/tests/models/iris_hatch.rs` measures the
seal, the free hole, the pins in their slots and the blade clearance, and reviews random
settings (`AITNA_IRIS_SETTINGS=200` for the long run). Open: AF-120, AF-122 to AF-129 and AF-180 to AF-183. **AF-123**
decides the first frame of each asset that stamps a rigged unit: 1.0 s without the
animation compiles, several seconds with them. Next: make the glass cover (`cover: 2`)
the default. AF-121 kept it out, and that defect is fixed.

## 2026-12-28 — the hexapod as a showcase (branch `feat/hexapod-showcase`)

`aitna/eval/programs/hexapod.aitna` is rebuilt: solved leg kinematics, two library rams per
leg, a moving track. `rust/aitna-cli/tests/models/hexapod.rs` measures the gait on the meshes. It
exposed AF-110 to AF-118. #83 fixed AF-111, the slow first frame. AF-118 is half fixed. One
open entry limits the asset: **AF-112**, an exported clip runs the track backwards in the last
1/24 of the loop.

## 2026-12-28 — `hull` over any set of points (`feat/hull`)

`hull` is in the Rust kernel, and it takes solids, flat regions, paths and points (AF-170,
op-sem §3.6). The rule that decides between a flat region and a solid is ratified, and
`flat: true` states a flat hull where the text does not show it (DECISIONS, "`hull` takes any
set of points"). `hull(a, b)` and `hull([a, b])` are one form (ruled).

## 2026-12-28 — QUEUED: wood grain, then furniture (composed-surface plan, steps 6, 9, 10)

A solid pattern already runs through a cut (cheatsheet, "CUTS"). Wood needs three more
things from the RATIFIED plan
[2026-10-21-composed-surface-appearance.md](agent-plans/2026-10-21-composed-surface-appearance.md):
- **Step 6, `frame:` on a leaf.** The frame puts the axis of the trunk in the part, so a cut
  across it shows rings and a cut along it shows long grain.
- **A grain with two lengths**, fine across the rings and long along the trunk (plan §5.3).
- **A `wood` material** (step 10). The plan writes it with the pointful block (step 9), and
  the spelling of that block waits on a ruling.

Then a furniture showcase: curved and bevelled parts, whose grain follows from the cut.

**Chamfer stops** belong to that showcase: the shape in which a chamfer ends before the end
of its edge. A plain stop, a rounded stop and a lamb's tongue can be cut today, each from an
outline of the cut depth along the edge. Queued by Alex: `bevel(edge @ a..b, radius: r,
stop: S)`, where `S` is such an outline. Plain is the default, and the library holds the
others. It needs a partial edge that builds, and an eval round for the spelling.

### The target: French furniture of the 18th century style

The user gave three reference pictures. Original designs only. The order goes from the piece
that the language can build first to the piece that needs organic form.

1. **A chest with curved drawers.** The body is one block that bulges, and the drawer fronts
   are cuts of that same block, so the grain runs across all three fronts. The sides of the
   drawers are a pale wood with end grain in the dovetails. The drawers slide. Sliders: the
   bulge, the round of the edges, the drawers. It needs the wood material and `loft([...])`.
2. **A round table with veneer.** The top is wedges of thin wood around a centre, and each
   wedge turns the grain with it. The legs are curved lofts, a brass band follows the edge,
   and the top is glass. It needs a frame of the grain for each piece of veneer.
   **Direction from the user (2026-12-29):** black walnut is the main wood, and purpleheart is
   the accent: inlaid floral spirals as a border of the top, and a few places on the legs. The
   inlays are real solid wood in pockets, and the border uses the composable symmetry work.
3. **A carved and gilded leg.** Scrolls, leaves and flutes flow into one another. The gold is
   worn on the high places and dark in the hollows. It needs the organic form steps below, and
   wear and grime that read the shape (composed-surface plan).

**The test.** Judge the exported GLB in an engine and not the Blender render: the grain
continues over each edge between two faces, an end cut shows rings, no seam of the bake is
visible, and the grain is sharp at a near camera.

## 2026-12-29 — QUEUED: pattern textures that repeat on a curved surface

Ruled by the user on 2026-12-29. AF-213 (branch `feat/racetrack-showcase`) holds the
measurements. The tile stays behind `uv:chart`, and the default does not change.

1. Directly after release 0.2.0: `uv:chart` on a loft, a sweep or a revolve uses the
   projection in metres that an image gets there. The bake of one tile exists.
2. In 0.3, with the symmetry work: a composed texture keeps its pitch and bakes one tile
   when its leaves have a common tile.

## 2026-12-29 — an unknown name points to the library (AF-241; the hints and the import root are MERGED as #110 and #113)

Alex asked that a name which the standard library has gives a hint with its `import` line. First
the hints that need no library, in Rust too: today only Python has them. Then the import root (S6 in
DECISIONS), then the index of the library exports. Do it before `helix`, `pinwheel` and `flower` ship.

## 2026-12-29 — QUEUED for after 0.2.0: finished materials in the standard library

Ruled by Alex (DECISIONS, "The standard library ships finished materials"). It joins step 6 of
[the appearance plan](agent-plans/2026-10-21-composed-surface-appearance.md) and the wood grain.

1. **One material to the bar first: brushed steel.** Then concrete, then wood. Render each on a
   sphere, a flat plate and a real model, near and far, in an engine and beside a photograph.
   Alex looks at the sheet before the next one starts.
2. **The bake size.** `--texture-size` stops at 2048. A 4K grade needs 4096, and its time and file
   size must be measured. State the grade as texels for each metre too: 4096 px over 2 m is 0.5 mm
   for each texel, and over 20 m it is 5 mm.
3. **The form.** PROPOSED: the source of a material is small and ships in the binary. A baked set of
   images is made from that source and ships as a separate download, for a user who wants the
   material in an engine without Aitna. The two cannot differ, because one makes the other.
4. **An image from outside** needs a licence that permits a copy under `MIT OR Apache-2.0`, for
   example CC0, with its source recorded. It also repeats and has no inside for a cut to show.
5. **The format.** Core glTF reads PNG and JPEG. Check from the documents of Unity, Godot and
   three.js how each reads KTX2 and WebP, before a choice.

### Why a procedural material looks low in resolution, measured on 2026-12-29

Alex reports this from other tools too. `Texels per metre` is the root of (texels × UV area / world
area) over a primitive of the GLB, with the default options:

| Model and channel | Raster | Area | Texel |
|---|---|---|---|
| `hazard_bollard`, colour | 1024 | 1.95 m² | 2.1 mm |
| `hazard_bollard`, roughness | 1024 | 0.64 m² | 1.3 mm |
| `planetary_gearbox`, normal | 1024 | 0.91 m² | 1.9 mm |
| `stewart_platform`, normal | 1024 | 1.27 m² | 2.1 mm |
| `planetary_gearbox`, roughness (one repeated tile) | 128 | 1.65 m² | 0.03 mm |

- **A bake on a unique unwrap spreads one raster over the whole part.** The cap is
  `AUTO_MAX_PX = 1024`, and `auto_resolution` reads the frequency of the pattern and never the size
  of the part. So a scratch thinner than 2 mm cannot exist in the first three models.
- **A repeated tile loses its supersampling at 1024 and more** (`bake_with`, `ss = 1`), so fine
  detail aliases there. A raster on a unique unwrap has 2 × 2 samples at each size.
- **A repeated tile has detail but shows its repeat,** and it cannot carry wear at an edge.

**Proposed.** (1) Let the author state the detail as a length, and choose the raster from the size of
the part. (2) Split a material by scale: a fine repeated tile for the normal and the roughness, and a
unique raster for the slow changes of colour and wear. Core glTF gives each texture its own UV set,
so this needs no extension. One channel cannot hold both layers, and that is the hard part of the
design. (3) Give a library material detail at each scale, from the shape of a stain to the grain.
(4) Filter the pattern itself to the size of the texel, and do not only add samples.
(5) Report the texel size of each part in the export, and warn when a pattern is finer than it.

## 2026-12-29 — QUEUED for after release 0.2.0: organic form, in four steps

The user ruled the order. The heads are `smoothmin(a, b, k:)`, `weld(…, fillet:)` and
`offset` of a solid. One committed asset uses them for a real model, `coral_heatsink`;
the others are probes.

### First of all: the scale and the twist of a sweep as functions of the position

Alex chose the direction on 2026-12-29: `k(s)`, a number or a pair, scales any profile along its
rail, and `φ(s)` turns it. The design, its
limits and its open points are in the last section of
[agent-plans/2026-12-29-field-sort.md](agent-plans/2026-12-29-field-sort.md). The spelling is ruled and both kernels have it, on `feat/sweep-scale-twist`.
The start frame, `up:` and `W-FRAME-JUMP` are ruled and built there. The three new wire fields
open IR 9.0. Next: the library function `helix`, a chart for a wall whose section changes, and the carved leg as the test.

### BUILT: the review sees a load that leans the wrong way (AF-240, #121)

`W-LEAN` (DECISIONS). Open: the design of a `travel` on a surface, which carries the normal of the road.

### BUILT: step 1, one field for one blend, and step 2, the eval of `superfrustum`

DECISIONS, "A tree of soft operators is one function". `coral_heatsink` exports in 1.7 s, and it took
34.5 s. `superfrustum` stays reserved (DEFERRED). Open: the ring that a blend makes on a straight limb, in
[agent-plans/2026-12-29-soft-form-one-field.md](agent-plans/2026-12-29-soft-form-one-field.md) §4.5.

### Step 3 — posed form as one exact function

The plan is [agent-plans/2026-12-29-posed-form-denotation.md](agent-plans/2026-12-29-posed-form-denotation.md).
The user's requirement: a pure and exact denotation, a function of space, pose and time.
GLB is one target, and a shader is a later one. So `deform … weights(…)` and authored
morphs from PR #47 do not come to main as syntax; they describe a GLB.

1. The experiment of §7: a tail, a stalk and an elbow, written by hand, with no change to
   the language. Measure the GLB against the exact form.
2. The user rules on the open questions of §8. A blind eval finds the words.
3. Build it. Reuse the skin and morph writer of `feat/skinned-deformation-phase1`
   (`rust/aitna-core/src/skinning.rs`, `rust/aitna-wasm/src/realize.rs`) as the GLB
   lowering. `trajectory:` comes over almost as it is.

Displacement, colour, roughness and the response to a pose are ONE field sort, read through
maps between spaces (§3 of the plan). Do not add a second scalar algebra for them.
The sort and its laws: [agent-plans/2026-12-29-field-sort.md](agent-plans/2026-12-29-field-sort.md).
What each present feature denotes, and what does not fit:
[agent-plans/2026-12-29-core-enumeration.md](agent-plans/2026-12-29-core-enumeration.md).

Step 1 must obey §4 of the plan: a symmetric blend of `n` pieces, and a true distance for
each primitive. Do not build a fast version of the present order-dependent blend.

### Step 4 — showcases

An anglerfish with a glowing lure on a jointed stalk that sways (round r6 had one,
`angler_lure`, but the source is not in the repo), and a new `coral_heatsink` with
materials. The user judges the renders, and sees an early version of the fish before the
detail work.

The fish has parameters for the opening of the jaw, the number of teeth, the length of the
stalk, the colour of the glow and the brow. The result includes a sheet of about 12
different fish from the one file, as for the hypercar. Step 1 comes first, because a
slider needs a fast rebuild.

## 2026-12-28 — QUEUED: bring the generative tester up to date, and build in Rust

`aitna/fuzz.py` generates random programs that the checker accepts, and
`aitna/bpy/fuzz_build.py` builds them in Blender. Three gaps, measured 2026-12-28:

- **No Rust build.** A throwaway script exported 2,000 generated programs with the CLI
  (37 s). Rust did not build 580 of the 1,782 programs that its checker accepts. About 65 of the 580
  are refusals of the geometry, with a reason: a sweep that folds, an open operand. The
  rest are constructs that the export does not have. The largest groups are two forms of `chain` (290: a chain of a plain solid, and a pipe after a chain; a chain of jointed links builds),
  `f.origin` of a lambda frame (104), a layout or a seat on `surface.back` (54), `inset`
  (20) and `map` of a collection (17). `hull` (3) lands with #87.
- **The generator is old.** `--coverage` reports 76 of 76, but that list is written by
  hand. In 3,000 programs there is no `edge @ a..b`, `loft([…])`, `hull([…])`,
  `pattern`, `mix`, `if`, `fillet:`, `faces from`, selective `bevel`, `count` choice, `°`,
  port or import, and no mathematical function except those of the rigs.
- **It runs nowhere by itself.** No workflow and no gate calls it.
- **The two kernels are compared on hand-written files only.** `ir_equiv` compares the
  IR of Python and Rust and needs no Blender for most programs, but it reads the corpus. A
  throwaway run on the same 2,000 seeds gave 1,228 equal shapes, 497 that Rust does not
  compile, and 279 different ones. The two large groups, one program of each opened:
  a part that Rust drops (123; `skin`, and `aitna export glb` prints no warning and
  returns 0), and a `connect` over a moved ring (112; AF-61, which needs a ruling).

The work, in this order:

1. A Rust build lane and an IR comparison of the two kernels, in CI with fixed seeds, and a longer run with new seeds each night.
2. Close the groups above, or make the CHECKER refuse them with a reason.
3. Derive the coverage list from `vocab.py`, so a new word that no program uses is red.
4. Generate the newer constructs, and `@` with a point and with a range on every value that
   has a chart or a length, in every consumer that its sort permits.

The laws that each program must hold:

1. **Accepted means built**, in each kernel. A refusal of the geometry states its reason.
2. **A piece is the same kind of thing.** `S @ (a..b, c..d)` keeps the sort of `S`.
3. **The full range changes nothing.** `x @ 0..1` gives the result of `x`.
4. **Pieces compose.** `(p @ a..b) @ t` is the frame of `p @ (a + (b − a)·t)`.

`edge @ 0.3..0.7` is the case that started this: it is in the cheatsheet, both checkers
accept it, and the Rust export stops.

## 2026-12-28 — the naming law (branch `fix/naming-law`)

`aitna.test_naming_law` rewrites the corpus: `f(e)` and `let v = e` with `f(v)` must
give one result, in each kernel. It found sixteen sites that broke the law (AF-40 to
AF-55). Fourteen are fixed: each kernel has one resolver from a name to its expression
and scope (`Env::follow`, `Scope.follow`). What is left waits on a ruling: AF-49 (the
default of a `param` that reads a `let`), AF-54 (the sort of a named `frame.normal` or
port) and AF-25 (a named list). AF-36 (a driver in a `fn` body) is fixed.
AF-56 to AF-60 came from the same session. AF-56 to AF-59 are fixed, with AF-38 (branch
`fix/rust-kernel-defects`); AF-60, `at:center`, is open. AF-61 (`connect` of a
moved FrameSet) came from the fix; it is ruled and fixed.

## 2026-12-28 — `loft([a, b, c])` (`feat/smooth-loft`, on top of the shading normals)

Step 3 of the smooth-loft plan: one smooth surface through N sections, `ruled: true`,
IR 7.0 (#74). On `feat/loft-sections`: rounded regions and any polygon are sections, and
closed sections line up automatically (both ruled 2026-12-28; plan §11). `round(r)`
of a flat region is one exact outline for every reader (`feat/region-round`, AF-90). AF-92,
AF-99, AF-151 and AF-152 wait for triage. Next: regions as geometry (step 2), the end of `skin` (step 4), an eval round
(step 6), the car (step 7).

## 2026-12-28 — shading normals from the denoted surface (`feat/smooth-normals`)

The GLB carries `NORMAL` (and `TANGENT` for a normal map), and Blender shows the same
normals. The rule waits for a ruling (DECISIONS, "The shading normal is the normal of
the denoted surface"). Next: the tolerance-based resolution settings, a separate PR.

## 2026-12-28 — the mechanism library (branch `feat/mechanism-library`)

`aitna/assets/lib` holds eleven parameterized mechanisms with the ports `foot` and
`pad`, and a chain of three. DECISIONS, "The mechanism library". Two suites guard
it: `aitna.test_mechanisms` and `aitna/bpy/test_mechanisms.py`. Open, for a ruling:
- **AF-38, the open half**: an `arc` or `polyline` port does not ride the pose of its
  instance, in both kernels.
- **AF-32**, a slider does not follow a domain that reads a size. (AF-31 is fixed: a caller must hold a
  domain and a `where`.)
- **AF-34**, the mechanism tier misses a jointed pair that overlaps at rest. Read it
  before you trust `W-CLASH` (Rust has it since #61).

## 2026-10-24 — the animation keys bind the sliders (MERGED as #42)

PR #41 found that each animation key compiled with every slider at its default.
#42 fixes it for the tracks, the GLB clip and the material clip of an IDE
export (RESEARCH, "The animation keys ignored the sliders"). The CLI output is
unchanged. The wasm `channel_tracks` takes a `params_json` argument after
`path`. Open: nothing. The live-edit pipeline plan's step 6 and step 3 must bind
the sliders in the same way when they replace the per-key compile.

## 2026-10-21 — what landed since 2026-10-19 (read this first)

This section updates the two thread sections below. It does not re-survey the
older work: the 2026-08-18 state of play is not re-verified.

**Merged into `main`:**
- **#19, `W-ZFIGHT` Part 1, the exact number type.** The algebraic tier, the
  constructive engine (iterative, with no recursion), and EQUAL / APART /
  UNDECIDED / INEXACT in both kernels. `NODE_CAP` is 256 (ruled by Alex).
  Part 2 (#36) builds the value layer on its number field.
- **#20, texture-sort step 2 (IR 5.0)** and round r50 (3 of 3 hard-edge briefs
  pass; `aitna/eval/FINDINGS.md`). With it: FIELD FIRST (DECISIONS
  2026-10-21: a number or a colour first in `smoothstep`/`clamp`/`remap` is
  `E-SORT`), and the fix for a `part cap` that made every `cap … on X` in its
  shape `E-SORT` (RESEARCH).
- **#21:** `clamp` and `smoothstep` on an Ease. No IR change: every consumer
  samples the curve before the wire.
- **#22:** a survey of every path where a head word can resolve to a user
  binding (RESEARCH), and two checker fixes toward the evaluators.
- **#23:** a CALLABLE binding named after a head is `E-SHADOW-HEAD`
  (`W-SHADOW-HEAD` is removed); easing words are symbol-blind in `ease:`
  (`W-EASE-WORD`); the `ease: v |> f(…)` E-PARSE names the two spellings
  that work. DECISIONS 2026-10-21 supersedes the callable part of #22.

**Also merged into `main`:**
- **#25:** docs and the render-parity tools.
- **#26:** the lathe winding now follows the spec front, and the new
  `W-FINISH-DROPPED` warning reports a dropped finish. The corpus assets
  `revolve_seat_probe`, `facing_probe` and `dish_sensor_bowl_v2` pass a
  negative `thicken`/`offset` value.
- **#31:** the live-edit pipeline plan (RATIFIED 2026-10-22).
- **#36, IR 6.0** (the `W-ZFIGHT` Part 2 exact value layer, on top of #28
  and #32). The wire goldens are IR 6.0.
- **#27, #29 and #30, composed surface appearance, steps 1–5** and their
  follow-ups (plan §14.1, §14.2).
- **#33:** the survey and the design of `W-ZFIGHT` Part 3.
- **#38, plan §J.7.1 rows 16 and 24.** The
  Rust 2-D boolean drops noise edges, so `iris_hatch` no longer clamps the
  bevel of one leaf (`csg::drop_noise_vertices`; its relative ε is TECH_DEBT).
  A `weld` that is a boolean operand reaches the EXACT solver with `use_self`,
  so `tower_crane` and `conveyor_curved` build their full solids. The
  `iris_hatch` and `tower_crane` `W-ZFIGHT` pins, the `conveyor_curved` cleat
  pins and the `tower_crane` `W-FLOAT` and `I-HIDDEN` pins are gone.
  `bevel_leaf_ring` and `welded_slab_stack` pass in `zfight_probes`.

**Next work (Alex picks the order):**
0. **Composed surface appearance, step 6.** The measurement
   (`tools/render_parity_REPORT.md`) showed that 12 of 14 textured assets
   rendered visibly different in Blender and in the GLB. The causes were the
   projection and the pattern function; bake size was not visible. The plan
   `agent-plans/2026-10-21-composed-surface-appearance.md` covers the fix
   and the whole layered-material feature (solid patterns with a frame, a
   pattern library, geometry fields, material `mix`/`layer`). S1–S11 are
   RATIFIED (2026-10-21). Steps 1–5 (MERGED: #27, #29, #30)
   close the parity gap with no new syntax: both realizers bake one
   Aitna-owned field per texel, and `aitna/bpy/test_render_parity.py` holds
   the slice under ΔE00 mean ≤ 1, p95 ≤ 2. Alex has not ruled on
   the build decisions (plan §14.1 and §14.2, OPEN-A to OPEN-D; each has a
   built default). Step 6 (frames, `uv:` on a leaf) is
   next. IR 6.0 is released without the composed-appearance wire
   constructs, so those take a later release.
1. ~~**`W-ZFIGHT` Part 2, the exact value layer (IR 6.0).**~~ SHIPPED
   2026-10-22 (#36). Its open defects are Part 3's (plan §J.7, the probes hold them).
2. **Texture-sort step 3, the `Colour` sort.** An r50 author wanted a sort
   name for an `(r, g, b)` tuple. Needs its spelling ratified first.
3. **Smaller items:** the false `W-ANIM-MATERIAL` on an Ease map with an
   animated bound (TECH_DEBT); `aitna realize --json` must carry its
   skips; the colour cycle in `hazard_bollard`, which `aitna export glb`
   also drops without a message (TECH_DEBT); the GLB ships an inward
   `revolve` single-sided, so viewers cull it (TECH_DEBT); Q11 / Part 0.2
   and the Part 3 redesign of `W-ZFIGHT`.

**The live-edit pipeline (2026-10-24):** step 0, "Instrument", is MERGED
(#40; plan `agent-plans/2026-10-22-live-edit-pipeline.md`,
status line and §2.1). Each stage reports its time (`aitna_core::timings`,
`--timings`, the wasm `timings` field, the IDE's P1 record), and
`ide/tools/pipeline-timings.mjs` is the corpus report and ratchet. Open:
the `phobos` baseline and the CI job (TECH_DEBT). **Step 2, the cheap wins,
is MERGED** (#41; plan §2.2): one compile for each
edit (`aitna_wasm::BuildSession`), the cancel of a stale build with the P3
stale mark, and the progressive render (the mesh first, a 256 px preview
bake, the full bake when the author is idle). On `kalliope` the P1 p95 is
0.878 s (before: 1.913 s); the full-quality frame is unchanged (p95 1.945 s).
The full bake is now staged, one stage for each material
(`bake_begin`, `bake_step`, `bake_finish`; plan §2.3, MERGED as #43): an edit during the full bake of
`solar_concentrator` draws its first frame 5 s later, not 20 to 25 s.
The first frame no longer waits for the motion, and one compile serves all the
keys of a clock (2026-12-28, plan §2.3.1).
Next is plan step 3, the stage caches. Its first targets are the mesh of an
unchanged part (`sensor_tower`: 2.5 s of meshes before its first frame) and the
full bake. Open from step 2 (TECH_DEBT): an edit
waits for ONE stage of the full bake (the largest is a tile bake of 2.6 s
native), the staged bake repeats the unmemoised decal, flow and image work,
and the 256 px preview size is chosen, not measured.

**Next on the live-edit pipeline (2026-10-25):** main holds steps 0 and 2, the
per-material bake, the `wasm-release` profile and the size ratchet (#40 to #45).
The work order is:
1. **Phobos access.** The self-hosted CI runner and the `phobos/native` and
   `phobos/browser` timing baselines wait on it. Until then the timing gate is
   inactive and the `kalliope` numbers are a record only.
2. **CI job.** It must rebuild the wasm before `npm run wasm-size`
   (TECH_DEBT, "The wasm bundle is large").
3. **Plan step 3, the stage caches.** Then step 4 (the worker pool, which
   removes the wait for one bake stage), then step 5 (the heavy kernels).
4. **Small:** the `W-ANIM-MATERIAL` text (TECH_DEBT, 2026-10-25).

**Operating notes:**
- `diag_surface.py` defaults to the DEBUG binary, which is often stale. Run
  it with `AITNA_RUST_BIN=rust/target/release/aitna`.
- CI rustfmt-checks only three files (`texbake.rs`, `aitna-wasm/src/realize.rs`,
  `export_glb_cmd.rs`). Do not run `cargo fmt --all`: it rewrites about 70
  unrelated files.
- GitHub runs no PR workflow while the PR has a merge conflict.
- The IDE doc copies under `ide/src/docs/` sync with
  `node ide/tools/sync-docs.mjs`.

---

## 2026-10-19 — the texture-sort thread (a partial update; read for this thread)

This section covers ONE thread. It does not re-survey the rest of the work: the
2026-08-18 state of play below is not re-verified, so check its claims against
the tree before you act on them.

**Thread:** [agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md)
— `Texture` as a sort, the design that PR #8 asked for. Its §0 lists every
ruling; DECISIONS holds each one with its reason. Plan §2.0 is the sort in one
table.

**Where it stands (2026-10-19):**
- PR #9 holds the plan and the ruling records. Its design review PASSED after
  two rounds (plan §14, §15), and it MERGED on 2026-10-19.
- PR #8 is CLOSED with a pointer to #9. Its plan is retired to
  `agent-plans/superseded/`.
- PR #7 (texture bake and PBR export) MERGED on 2026-10-19, with three fixes
  added before merge: normal slopes no longer depend on the bake resolution
  (`texbake::BUMP_GAIN`, `normal_rgb`), every Rust scalar read uses
  `texbake::luminance` (R3), and the generic-GLB byte pins moved for the new
  trilinear samplers. Its two gaps (the per-UV-unit bump amplitude, the
  green-channel sign) are CLOSED.
- Ratified: R1–R3, R5, R6, R8, R10, R11, R13–R16, R18. Open, and none of
  them blocks step 1: R4 (image alpha), R7 (full material `mix`), R17 (a
  must-understand header).

**Next work, in order:**
1. **Step 0 — DONE in code 2026-10-19** on branch `ccr-b066933e-ni95f4`
   (commits a1577ba, 86779c9, 37cd001; MERGED 2026-10-20 as #10). Both checkers: arithmetic
   on a Texture/Material is `E-SORT`, `Texture`/`Material` annotations are
   checked, an animated param in a texture leaf is `W-ANIM-MATERIAL`. Rust
   reads a bound `colors:` list. R14 `range:` fix in all three
   implementations (six corpus leaves in three files; RESEARCH). Blender
   image datablocks keyed by (content, decode) with `sRGB`/`Non-Color`.
   Python gate and `texture_equiv --gate` green.
   - ~~**Still open:** the Blender run and the R14 re-gold.~~ DONE 2026-10-20
     (`16f2101`; see step 1 below).
2. **Step 1 survey — DONE 2026-10-19** (plan §12.1). Both realizers bake
   instances, seats and stamp copies before the mapping; the IR cannot tell
   placement from modelling; `E` exists (`surface_chart`) but the finish path
   does not call it. R18 RATIFIED 2026-10-19: a `"place"` mark on `Xf` and a
   texture-space position per vertex.
   - **Also DONE 2026-10-19 (commit cc01482):** metric `pitch:` in the GLB
     (seamless tiles, `TEXCOORD_k` sets), and `uv:generated`/`uv:triplanar`
     for image materials in both realizers. TECH_DEBT has the closed entries
     and what remains (the triplanar bake, DEFERRED).
3. **Step 1 and step R10 — BUILT 2026-10-19 (overnight), and IR 4.0 is
   RELEASED (MERGED 2026-10-20 as #10).** Plan §12.2 has
   the item table, the diagnostic codes chosen and the judgement calls a
   reviewer should check. In code, both frontends:
   - `pattern(<kind>, scale:/pitch:)` (the raw field); `mix(a, b, mask: m)`
     with the payload facets and the slot law; `E-TEX-CHANNEL` for a tree on
     `normal:`/`emission:`; `E-TEX-METRIC` for `pitch:` under `uv:chart` on a
     conical or spherical surface; the tree size bound (evaluator only).
   - `decode:`/`filter:` on an image leaf and the R15 elaboration
     (`texdecode.py`, `texdecode.rs`, `E-DECODE`, the cross-file guard).
   - `∅` material channels and `complete`.
   - R18: `Xf.place` in both evaluators; `p_tex` in the Rust realizer (a
     per-triangle map layer through every mesh op and the kernel boolean)
     and the GLB UV sources.
   - The tree sampler (`texbake::TexNode`, a PNG decoder; JPEG via the wasm
     crate's decoder) and `mix` in the GLB writer (`W-TEX-UNITS`,
     `W-TEX-TREE`, the `extras` record with content digests).
   - R10: the corpus and docs write `base_colour:`/`colours:`; an old key is
     `E-ARG` naming the new key.
   - IR 4.0: the development switch is deleted; the wire goldens re-golded
     once; `ir.migrate_wire` / `AssetIR::migrate` (then `migrate_from_3`)
     upgrade a 3.x wire.
   **Still open on this thread:**
   - ~~**Blender (needs a machine with Blender 5.x)**~~ DONE 2026-10-20 on the
     merge with `main` (`166f072`): `test_geo.py` 190 passed, 1 failed (the
     degenerate-instancing fixture, red on `main` too: the `W-ZFIGHT` plan's
     Part 0.2 is BLOCKED); the four new tests pass; `test_rig_parity` passes.
     The re-bake found one defect, fixed in `fa218db` (`finish.rs::tex_info`
     did not follow R14; RESEARCH). The regold is `16f2101`.
   - ~~**The authoring eval (needs the user):**~~ DONE as round r49
     (`aitna/eval/FINDINGS.md`). The original item: run the `aitna-eval` skill to
     measure how often a cold agent writes the old key and whether the
     `E-ARG` message repairs it in one edit (plan §2.8); also a first look at
     `mix` and `pattern(...)` in the cheatsheet.
   - The Rust evaluator cannot evaluate an imported texture value
     (`lib.tex`), so its cross-file decode guard is checker-only.
   - The `material_equiv` PBR record and the GLB `extras.aitna_texture` keys
     keep the `base_color` spelling (they name glTF/Blender slots; a rename
     needs a Blender re-bake). RESEARCH has the entry.
   - TECH_DEBT: the static tree-size bound; `pitch:` inside a tree bakes per
     region in the GLB; the chart fit and decals read placed positions, not
     `p_tex`; JPEG in the Python reference and the CLI tree path.
4. **Step 2 — BUILT 2026-10-20** (plan §12.3 has the item table, the
   spellings and the judgement calls). The lifted `*`, `+`, `-` and
   `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)`, `remap(t, lo, hi)` in both
   checkers, both evaluators, both tree samplers, the GLB writer and the
   Blender graph; IR 5.0 (six new `TexOp` operations take a major, by the
   asset IR spec's rule); the cheatsheet's hard-mask recipe and the three r49
   docs fixes; the corpus probe `tex_ring_probe`.
   MERGED 2026-10-21 as #20.
   **Next on this thread:**
   - ~~**The authoring eval:**~~ DONE as round r50: 3 of 3 hard-edge briefs
     pass with a `smoothstep` mask (`aitna/eval/FINDINGS.md`).
   - The `wave` direction differs between Blender and the GLB on a face that
     faces ±X under `uv:box` (TECH_DEBT, found in step 2).
   - Step 3 (the `Colour` sort, the closure block) needs its own spelling
     ratification; step 4 (time) waits on step 3.

**Tracked, deferred:** milestone L (sparse `layer`, entry criteria in
`DEFERRED.md`); solid textures (roadmap; declare a block of wood once, carve
it, and every face shows consistent grain).

## 2026-10-19 — the `W-ZFIGHT` thread (a partial update; read for this thread)

This section covers ONE thread, like the texture-sort section above. It does
not re-survey the rest of the work.

**Thread:** [agent-plans/2026-10-19-zfight-visibility-precision.md](agent-plans/2026-10-19-zfight-visibility-precision.md)
(PR #11, merged; direction agreed, not filed; revised after review round 1).

- **One red `test_geo.py` fixture, the radial seeds; two before #13. Both are
  bisected to `ef12bf4`.** Cause of the decal: the reference's float32 transform ARITHMETIC (RESEARCH, "`W-ZFIGHT`
  reads a MESH…", item 5). Cause of the radial seeds: the exact doubled-face
  identity test.
- **SHIPPED 2026-10-19:** Part 0.1, one float32 rounding per vertex (#13), and
  the `W-OVERLAP` contact-band fix it exposed (#14). `test_geo.py` is at 185
  passed, 1 failed: the radial seeds 11, 23, 35 and 39.
- **Done the same day:** review round 2 (PR #15); the direction is RATIFIED
  in DECISIONS; the three measurements are in the plan's §J.
- **Part 0.2 is BLOCKED** (Alex): the within-part rule changes only once it is
  designed as a useful authoring lint (plan Q11). The four radial seeds are
  known until then (`KNOWN_DEGENERATE` in `test_geo.py`; the suite is red for a new one, and for one that is right again).
- **FIXED:** the `coincident_region` contradiction on `tower_crane/yellow_super`
  (plan §J.1) was a kernel bug in both kernels; #16. No shipped advisory
  changed.
- **SHIPPED 2026-10-22 as IR 6.0 (#36):** Part 2, the exact value layer, in
  both kernels (plan §E Part 2, §J.6; spec §7.1). Measured behind the
  development switch, which is now deleted:
  432 / 432 shapes are byte-exact between the kernels and no corpus tie
  changes an output; Python costs 1.12×, Rust 1.24×. Q13, Q14 and Q15 RULED
  and BUILT 2026-10-22, with the pre-release items (rational-string params at
  every entry point, the wasm switch, the exact `where` fold, Rust `hash` /
  `rand`). Exact joint pivots, axes and rests BUILT 2026-10-22 (Q16 RULED
  (b), beside). **RELEASED as IR 6.0 2026-10-22** (branch
  `zfight/ir6-release`; plan §J.8), and the wire goldens are regolded.
- **Ruled 2026-10-20:** Q10. The value layer is EXACT and a float is a lowering
  (DECISIONS). Measured (plan §J.4): no language-level tie in the corpus;
  rationals cost about 9.4× in Python, almost all in the relief arrangement;
  number-field arithmetic at degree 320 is the real cost risk.
- **RULED 2026-10-20** (DECISIONS, "Rulings on the exact value layer and the
  `W-ZFIGHT` inputs"): Q7, Q12, Q2, Q4, and parts of Q3 and Q9. An export now
  records its settings as metadata: the export writers must implement it.
- **Second round, RULED the same day:** the rest of Q3 (named built-in
  targets: Unreal, Unity, Blender, Maya, the web), Q8, the rest of Q9, Q6
  (`turns(q)` only). Directions only: Q11 and Part 3. Parked: Q5. Deferred to
  Part 2: the uniform f32 quantization ruling and the Rust comparison gap.
- **The angle units `°`, `◌` and `turns(q)` are BUILT** (Q6, ratified
  2026-10-20; built 2026-12-27; plan §G). To do: a blind-author round with the
  `aitna-eval` skill, from the full cheatsheet (§G.2).
  Open: the IDE ships no font, so `◌` renders from the author's system fonts.
  §G says the IDE ships a font that carries `◌` if its own fonts do not.
- **Waits on a ruling:** nothing in this thread.
- **Caveat on a queued ruling.** "Uniform f32 quantization", queued in the
  sections below, rests partly on the f32 mechanism that item 5 corrects.
  Re-measure the `mixed-precision` class now that Part 0.1 has shipped,
  before that ruling is taken. Quantizing Rust's final mesh would NOT make Rust miss the decal.
- **CI:** #12 (merged) stops the Debian package build on ordinary PRs into
  `main` and skips the workflow on docs-only PRs.
- **Part 1, the number type, MERGED 2026-10-21 as #19:** the algebraic tier, the
  constructive engine and the EQUAL/APART/UNDECIDED API in both kernels
  (`aitna/exact*.py`, `rust/aitna-core/src/exact*.rs`), the parity fixture
  `grammar_freeze/exact_cases.json` (in the Python gate as `aitna.test_exact`,
  and `tests/exact_parity.rs`), and `tools/measure_exact.py`. Plan §E Part 1
  lists the judgement calls; §J.5 the measurements. The engine is iterative and
  `NODE_CAP` is 256. Part 2 followed (#36). **Next:** Part 3 (plan §K, designed
  in #33, its rulings ratified). Part 0.2 is still BLOCKED.

---

## STATE OF PLAY — 2026-08-18 (night; SUPERSEDED by the section of 2026-12-29)

### THE ANIMATION RUNG IS GATED — the first `animation` baseline is written

`geo_review_equiv --tier animation` reads **278 pass, 16 known assets, 41 known
advisories, 0 fail, 0 skip, 0 ref-fail, 0 stale_known**, and `--gate` exits 0 on
`GATE: on baseline`. `cargo test -p aitna-cli --release --test
geo_review_equiv_gate` now runs BOTH rungs and both PASS (224 s); the animation
test is no longer a skip. The `standard` rung is unmoved: its goldens re-baked
BYTE-IDENTICAL (`new 0, changed 0`), 281 pass, 0 fail, `GATE: on baseline`.

Three changes got it there, each graded on its own re-bake.

| step | rung |
|---|---|
| the exact order-free `W-OVERLAP` DEPTH measure (verdict stays `depth > eps`) | 18 FAIL → 12 FAIL |
| the relation exemption — `W-OVERLAP` asks UNRELATED pairs only | 12 FAIL → 7 FAIL |
| the interior test's BOX guard (a theorem both kernels' rays needed) | 7 FAIL → 5 FAIL |
| the five named class joins pinned | 5 FAIL → **0 FAIL** |

**The probe-resolution class is retired: not one `W-OVERLAP` row diverges.** The
depth is now an exact function of the two welded meshes — the vertices of one
strictly inside the other, plus the midpoint of each edge's interior
sub-segments, measured to the other's surface. DECISIONS, "The `W-OVERLAP` depth
is an EXACT, ORDER-FREE measure" and "`W-OVERLAP` asks UNRELATED pairs only",
carry the definition, the four properties with their witnesses, and the isolated
row movement. RESEARCH's two refusal entries are closed with pointers.

**The ten pinned rows are the named joins**, each on a measurement already in
RESEARCH: `realizer` (`conveyor_curved`'s three `I-HIDDEN`, `tower_crane`'s
`beacon_housing`), `near-tie` (`carousel_lamp`'s four `I-HIDDEN` at 8.33e-09,
`cargo_crane`'s `I-LOOSE`) and `f64-exactness` (`spaceship_patrol`'s `I-CARRY`).
`near-tie` is a NEW class in `geo_review_equiv.py`; `tangency` keeps its own
meaning (two candidate filters disagreeing), which these rows are not.

**`I-OVERSEAT` stays in DEFERRED, and its trigger has now fired**: the exemption
it waited on has landed, so a related pair's contact discipline has no rule at
all until `I-OVERSEAT` is built.

### Next work

0. ~~**The code rename**~~ **BUILT 2026-12-28.** `B-` is deleted. Each geometry-review
   code has its severity prefix, and the `stage` is metadata (DECISIONS, "The severity
   of each `B-` code"). Older entries of this file show the new names.
1. ~~**`W-CLASH`**~~ **BUILT 2026-12-28** (`review/clash.rs`; DECISIONS,
   "`W-CLASH` in the Rust core"). The CLI, the wasm
   module and the IDE run it at both motion tiers, and `Review::not_run` announces
   what a review did not measure. The Python rule follows the same contract.
   The design notes and the rulings, for the record: it inherits the measure per swept sample. The measure is
   best-first and band-scoped, so a pair costs about what its contact region
   costs; a sweep multiplies that by the sample count. Read `review.rs`'s
   `W-OVERLAP` section note before designing it. Alex ruled on the three open
   items (2026-08-19):
   - **The sample count is a PARAMETER of the contract, not a constant.** The
     reference's 12 has no principled basis. The two kernels must agree at ANY
     count; the differential grades them at the same count. A change to the
     default is then a tuning choice, never a semantic change.
   - **The refusal ceiling attaches to the intensity tier system**
     (`GEO_TIERS`: `off`/`standard`/`animation`/`mechanism`). When the budget
     forces a skip, the skip is ANNOUNCED twice: a human-facing line on the
     command line, and a structured field in the JSON return, so an automation
     never mistakes "not measured" for "clean".
   - **A correct model reaches zero errors and warnings.** `W-CLASH` must not
     fire on a correctly seated travelling carriage. The delta-over-rest
     baseline serves this: only motion that CREATES penetration fires; the
     constant seat-inset depth belongs to `I-OVERSEAT`. The governing
     principle is now a DECISIONS entry ("Zero errors and warnings is an
     achievable state").
2. ~~**`W-DETACH`.**~~ **BUILT 2026-12-28** in both kernels (`review/detach.rs`), with
   `W-DECAL-DIST-CYL`. Every code of the reference is now in the Rust core.
3. The B-code ports' round-5 note below is now stale in one respect: `W-CLASH`
   no longer reuses "`W-OVERLAP`'s probe depth" — there is no probe depth. It
   reuses `overlap_depth`.

---

## STATE OF PLAY — 2026-08-18 (evening; SUPERSEDED by the section above)

### The revised ruling B was built, measured, and the corpus refused it

The approved package had three pieces. **One landed, one is refused, one never
got its own measurement.**

| piece | outcome |
|---|---|
| `I-HIDDEN` reads the OPEN interior — every vertex STRICTLY in | **LANDED**, both kernels, animation goldens re-baked |
| `W-OVERLAP`'s verdict is the exact interior predicate, depth demoted to evidence | **REFUSED by the corpus** — 19 FAIL to 34 FAIL |
| the relation exemption (`W-OVERLAP` asks UNRELATED pairs only) | rode with the predicate, never graded alone |

**Why the interior predicate fails, and it is a PORTER-LEVEL law.** A verdict
that turns on a knife-edge geometric predicate cannot be reproduced by a second
kernel, however exact both kernels are. Exactness is a property of a predicate
over ONE set of coordinates. The reference holds f32 world coordinates through
`mathutils`; the port holds f64 from its own realizer, and `mesh_equiv` already
grades the two solids against an ε envelope. So the two kernels ask the same
exact question of two DIFFERENT solids a few ULP apart.

**61 of the 62 divergent rows measure a penetration depth of ZERO on the side
that fires.** The parts only touch. `banked_racetrack`'s marker lights are the
witness: `post` ends at `z = 0.14` and `end_cap` starts at `z = 0.14`, flush by
construction, and the pair is stamped along a banked ribbon. The reference
reports 14 such pairs at depth `1.1921050198739937e-07` — exactly `2⁻²³`, the
f32 mantissa step. The port reports none of them. The class runs both ways.

The rule also broke its own docstring: "flush contact is depth 0 and does NOT
count". Under the interior predicate the reference reported 99 contact-only
pairs of 497 corpus-wide and the port 75 of 476.

`depth > eps` was never a tolerance covering for a weak predicate. It was the
term that made the verdict CONTINUOUS in the geometry, and continuity is what
makes a verdict portable. RESEARCH, "An EXACT interior predicate cannot converge
across two kernels", carries the full measurement. The patch is saved and NOT
committed.

**What `W-OVERLAP` needs next (a ruling, not an implementation).** An exact and
order-free MEASURE with a scale — a penetration number that is a function of the
two surfaces alone rather than of a sampled probe set — compared against `eps`
as today. Two candidates are written up in that RESEARCH entry: the vertex-set
depth (cheap, blind to a bar through a plate with no vertex inside) and the
intersection polyhedron's deepest vertex (right, and `W-CLASH` inherits its
cost). Until such a ruling lands, `overlap_pairs` keeps its ruling-A behavior on
both kernels and the probe-resolution rows stay open.

**`I-OVERSEAT` is filed in DEFERRED** with its trigger restated: it waits on a
ruling that makes `W-OVERLAP` ignore related pairs, which has not happened.

### The `I-HIDDEN` piece LANDED, and it closed one asset

`I-HIDDEN` now means every vertex STRICTLY in, on both kernels, through the
exact three-valued `IN`/`ON`/`OUT` classification (`review.rs::classify`,
`realize.py::tri_carries`). DECISIONS, "`I-HIDDEN` reads the OPEN interior".

The animation re-bake moved `new 0, changed 2`: `boom_crane` lost its two
`I-HIDDEN` rows, and `raw_stamp_probe` moved only in `W-OVERLAP`'s UNGRADED
depth evidence, by one part in 1e9, with its row set and pair set identical.
`W-ZFIGHT` still names all three `boom_crane` pairs. **Animation: 19 FAIL to 18
FAIL.** The `standard` tree is BYTE-IDENTICAL — `bake-check` reports
`new 0, changed 0`, and the gate reads 281 pass, 0 fail, `GATE: on baseline`.

### Still no animation baseline

The rung is at 18 FAIL. A baseline needs `fail 0`, and the 57 surviving unpinned
rows are the probe-resolution `W-OVERLAP` class the ruling above owns, plus the
named joins: realizer (`conveyor_curved`, `tower_crane`), near-tie
(`carousel_lamp`'s 4 `I-HIDDEN` at 8.33e-09, `cargo_crane`'s `I-LOOSE`) and
f64-exactness (`spaceship_patrol`'s `I-CARRY`). No pin was added and no baseline
was written.

### Next work

1. The `W-OVERLAP` measure ruling above — it gates the animation baseline, and
   `W-CLASH` inherits whatever it decides (cost is `W-CLASH`'s open item).
2. `W-DETACH`.

---

## STATE OF PLAY — 2026-08-18 (morning; SUPERSEDED by the section above)

### Ruling C did NOT land — the corpus refused it, and the tree is at baseline

Ruling C ("a point exactly on a solid's surface reads as inside, and `I-HIDDEN`
counts it hidden") was approved to close `boom_crane`'s two `I-HIDDEN` rows. It
was built and graded on 2026-08-18. **It closes those two rows and opens 28 new
ones across 14 assets: the animation rung goes 19 FAIL to 31 FAIL.** Nothing is
committed — `rust/aitna-core/src/review.rs` is untouched, both rungs are back on
their measured numbers (`standard` byte-identical, `GATE: on baseline`, 281 pass
/ 0 fail; `animation` 19 FAIL), no baseline was written and no pin was added.

The measurement is in RESEARCH, under "An axis-aligned parity ray needs an EXACT
tie-break", in the paragraph headed "THE CLOSED READING IS MEASURED". Its two
findings:

1. **No per-vertex rule can reproduce the reference.** `boom_crane`'s
   `boom_section_b` (4 vertices IN, 4 ON) and `tilted_mount`'s `face` (4 IN,
   4 ON) are the same shape — a box sunk flush into a bigger box. The reference
   fires `I-HIDDEN` on the first and not on the second. What separates them is
   the SHARED FACE'S ORIENTATION against the local `+Z` parity ray, which is not
   a contract.
2. **The reference contradicts itself on `boom_crane`.** It emits `I-HIDDEN` on
   `boom_section_b` AND `W-ZFIGHT` on `[boom_section_a, boom_section_b]`, and
   `W-ZFIGHT` fires only when the shared region's outward side is AIR. The part
   cannot be both invisible and shimmering. `tilted_mount` and `map_probe` show
   the consistent answer for this shape: `W-ZFIGHT` alone.

`carousel_lamp` was re-measured at the same time and is NOT a boundary case: all
482 vertices of each of the four bulbs are STRICTLY inside the housing
(`in=482 on=0 out=0`). Those rows stay in the near-tie class at `8.33e-09`.

**THE RULING THIS NOW NEEDS (Alex's).** The port's open reading agrees with the
reference on every asset of this shape except `boom_crane`, so `boom_crane`'s
two rows read as a REFERENCE defect rather than a port gap. The choice is which
of its two answers the reference gives up. The recommendation is to KEEP the
open reading, fix the reference's `_all_inside` so a vertex on the host's
surface is not counted inside, and let `W-ZFIGHT` describe the pair — it already
does, on all three assets. That is a reference change, so it needs a re-bake of
the animation goldens and it must be measured before it is believed.

### The revised ruling B, still queued

The revised ruling B replaces ruling A's vertex-containment admission
(`review.rs::islands_inside`) with an INTERIOR-INTERSECTION predicate: a pair is
admitted when the two solids share INTERIOR volume, not when a vertex of one
lands on or inside the other's boundary. Ruling C was its prerequisite, because
the admission's boundary law is exactly what ruling C was to have fixed. With
ruling C refused, the revised ruling B must state its own boundary law rather
than inherit one.

**The 2026-08-18 guard measurement** (from the coordinator's session; the
instrumentation was reverted after the run): under verdict-as-surface-predicate,
**391 pairs across 118 assets** newly fire — candidate filter true, BOTH
kernels sub-eps. **260 of the 391 measure depth EXACTLY 0.0 on both sides.**
388 of 391 are admitted by the crossing clause, 3 by containment. Candidate
pairs corpus-wide: reference 1285 (458 sub-eps), port 1330 (511 sub-eps).
Worst assets: solar_concentrator 39, panel_probe 26, harbor_crane 25,
banked_racetrack 17, orbital_dock 17, sphere_grid_probe 17. The zero-depth
sample reads as authored seats and studs (`ground`+`foundation`,
`pipe`+`stem`, `dome_shell`+`faceplate`, `pivot_housing`+`boom_section_a`) —
the composition primitive doing its job, which is why the surface predicate
was withdrawn: surface intersection is true for mere contact, and `depth >
eps` was the rule's only interior term.

**Two additions queued WITH the revised ruling B (coordinator + Alex,
2026-08-18, direction discussed, not yet ruled):**
1. **The relation exemption**: W-OVERLAP asks UNRELATED pairs only (the
   attach/joint map I-SEAM and I-LOOSE already read). The seat-inset law
   (opsem §5) PRESCRIBES cross-part penetration — a flat bottom on a
   cylinder wall sinks by the sagitta, ~0.0101 on seat_inset_probe's own
   numbers, 20× eps — so an interior predicate with no relation filter
   fires on lawful seating. A related pair's contact discipline belongs to
   the seating law (a future I-OVERSEAT can compare measured penetration to
   the PRESCRIBED inset, which the IR knows exactly). Consequence: ruling
   A's related-pair containment rows (a dial seated in its panel) move out
   of W-OVERLAP; the unrelated-embedding rows stay.
2. **I-HIDDEN's law inverts from ruling C** (see the refusal above): every
   vertex strictly IN; fix the reference's `_all_inside` so an on-surface
   vertex does not count; boom_crane's two golden rows were reference
   defects (its own W-ZFIGHT on the same pair is the witness) and leave at
   the re-bake.

Until the ruling lands, `islands_inside` keeps the parity-only behavior its
own measurement was taken against.

## STATE OF PLAY — 2026-08-17

### Branch `kind-and-sort-rulings` — landed, every gate green

Seven commits — four behaviour, three documentation. Each behaviour change swept
the corpus (634 `.aitna` files under `aitna/eval`, `aitna/assets`,
`aitna/gallery`, `rust/aitna-core/tests/corpus`) at ZERO diagnostic movement, in
both kernels.

1. **Four rulings on the kind and sort layer** (`3e82b1b`; DECISIONS carries one
   entry each, 2026-08-17): an `Index` under arithmetic ERASES its kind — an
   ordinal is not a measure; the circle constants `pi` and `tau` carry `Angle`;
   `Index / Count = Ratio`; and `Shape` is the CHECKED union of the geometric
   sorts, not a name that resolved to `Any`.
2. **`Shape` recurses into a `Group`'s element, and a `param` kind name is
   CASE-INSENSITIVE** (`2660f99`, AF-28). `param r: Distance` and
   `param r: distance` are the same kind, per `GRAMMAR_SPEC.md:429`.
3. **A seat subject must name a PART** (`e710134`, AF-29), in both `attach` and
   `joint`. Both sites tested the AST node kind, so a bare name passed whatever
   it was bound to.
4. **The `W-ANIM-DEAD` reachability walk descends into a `fn` body**
   (`dfe43e2`, AF-24). A call head is not a reference node in either kernel, so
   an animated `param` that reached its transform through a `fn` was reported as
   driving nothing — the lint punished the factoring the cheatsheet asks for.
5. Three documentation commits ride with them: four authoring findings plus the
   first draft of the value-map plan (`662492c`), that plan rewritten across
   three reviews (`e173086`), and AF-25 re-scoped (`a8492c0`).

### Branch `shadow-battery-file-scope` — landed 2026-08-17, every gate green

Three commits, opened by asking whether an import alias can shadow a primitive.
It can — and the gap was not imports.

4. **Every FILE-SCOPE binder now runs the shadow battery** (`b4cdfa2`,
   AUTHORING_ISSUES AF-30). No file-scope binder ran it: `let cube = 0.2`,
   `fn cube(…)`, `cube = shape { … }` and the import alias were silent while the
   same name inside a shape body warned `W-SHADOW-HEAD`. TWO documents already
   claimed the invariant (`RESEARCH.md`'s "Binding-shadow lints run at EVERY
   binding site", `checker.py`'s comment above `_shadow_head`) and a Rust test
   pinned the real behaviour as an "exemption" whose own comment gave the reason
   as "matching the reference". Both kernels now route every binder through the
   one helper; the test is reversed and renamed.
5. **`chain_tentacle`'s sub-shape is `tentacle_segment`** (`7794bd0`) — it was
   `segment`, shadowing the `segment(a, b)` primitive, and the call site read
   exactly like the primitive. The one real corpus hit of rule 4.
6. **`test_ir_wire_postfreeze` joined the standard gate** (`617d51a`). It guarded
   91 assets and was hand-run only; the rename above passed
   `python3 -m aitna.tests` and failed it, because its goldens carry `source_ref`
   line numbers and editing an asset's COMMENTS moves them. 3 s of a ~58 s run,
   and verified wired in by corrupting a golden and confirming exit 1.

Also recorded: `RESEARCH.md`, "Do NOT hand-roll a corpus diagnostic sweep" — the
movement question is already answered by `sem_parity`'s three `*_EXPECT`
manifests and `diag_surface.py`, both already in the gates, and a hand-rolled
sweep fails SILENTLY (`check_text` returns a `CheckResult`, not a list).

### Next work, in order

0. **TWO OPEN RULINGS BLOCK THE BUILD — read them before writing any code.**
   Both are in `agent-plans/2026-08-16-value-returning-map.md` §4 step 1, marked
   `OPEN RULING`, and both are Alex's to make. (a) What a binder ANNOTATION means
   on the element path — the earlier "take the ordinal path's law" ruling is
   WITHDRAWN, because it would refuse `map(base) of { r: distance -> r * 2 }`,
   which is valid today and the only way to give a literal list a numeric kind.
   (b) What `CLOSED` means for a closure parameter whose domain supplies no
   element — wiring `ann_type` into Rust's `infer_closure` would otherwise ship a
   NEW false `E-CAP` in Rust. Neither is a big decision; both change what step 1
   writes.

1. **`agent-plans/2026-08-16-value-returning-map.md` build step 1 — the
   `TECH_DEBT.md` closure-binding change, in full, plus the generalization.**
   The recommended next piece of real work once the rulings land. It is the
   keystone: it unblocks that plan's steps 2 to 6, it discharges `TECH_DEBT.md`'s
   closure-binding entry, and `agent-plans/2026-07-11-collections-and-zip.md`
   names the same step as its own foundation. The plan is DESIGN, not started,
   and has been reviewed THREE times — two plan red-teams and a grammar red-team
   — plus a third plan review (2026-08-18) that asked only "could an implementer
   build step 1 from this without rediscovering anything the hard way".

   Its answers, worth knowing before you start: the plan does NOT define step 1's
   scope — `TECH_DEBT.md` owns it and wins any disagreement. **Step 1 has no
   automatic gate** (`same_source_equiv` is a parser differ; the diagnostic gates
   are corpus-scoped and this step is unreachable from the corpus), so probes
   pinned in BOTH kernels in the same commit are the only protection. And the
   plan's §4 carries a "what an implementer would most likely get wrong" list
   from that review — read it, not just the build steps.
2. **§3.4 of that plan proposes `Group<τ>` — UNRATIFIED, and it changes a FROZEN
   grammar.** The grammar review asks for an `aitna-eval` blind-author probe on
   the cheatsheet edit before it lands. Do not implement it from the plan.
3. **AF-25 must NOT ship early.** It waits on that plan's evaluator steps (3 to
   5). Landing the `catmull`/`polyline` half first converts a clean `E-ARG` into
   a second silent build crash — the entry states why.

### Two residual kernel divergences, filed and not fixed

- The Rust checker has no unknown-kind gate for a `param`: `param r: blorp` is
  `E-SORT: unknown kind 'blorp'` in Python and SILENT in Rust (AUTHORING_ISSUES
  AF-28, the residual under its FIXED half).
- `emit` naming a `let` is `E-BIND` in Python and silent in Rust. `E-BIND` is
  not one of the four `SEM_CODES`, so the parity filter never sees it
  (`TECH_DEBT.md`, the E-tier parity filter entry).

The 2026-08-15 material below is HISTORY. It holds the B-code port rounds, the
animation-rung rulings and the queued-for-Alex list, which are still live.

---

## STATE OF PLAY — 2026-08-15 (superseded detail below)

### Overnight 2026-08-15: the autonomous run — landed, gates green

Landed this run, newest first (each with its gates):

1. **Eval round r48** (FINDINGS §r48): the `about:`/I-PIVOT surface
   VALIDATES — one cold author discovers `about: center`; the I-PIVOT
   fix-loop probes pass, and the console fixer's edit repaired a REAL
   corpus animation bug (the dial knob swept a 0.7-unit world-origin
   arc; measured, fixed, corpus updated). The transverse-slide A/B:
   both candidates drive a MID-rest carriage; both get dodged on an
   END-rest door — the deciding dimension is seat-position control and
   seat orientation (the joint-seat-and-travel plan holds the datum).
   Corpus keepers: solar_tracker, valve_bank (chart-phase corrected).
2. **Candidate 2 is REAL**: the inline-axis `by:` mate seats today
   (measured; opsem §5 co-align, origin = segment midpoint). The Rust
   realizer's `unsupported head 'axis'` refusal was a dispatch-table
   gap (inline by: reached a different evaluator than named anchors) —
   fixed, differential-measured, no goldens moved.
3. **Checker fixes from r48**: E-PORT-MISSING now names a same-named
   shape-level anchor and prints the inline rewrite (three measured
   confusions); I-HOLLOW honors its own concentric carve-out via
   static AABB containment (5 explained corpus retirements). Two
   cheatsheet laws written from measurement: the curved-chart phase
   origin (u = 0 → local −X, CCW) and the bare-axis rotation sense
   (right-hand rule about a → b).
4. **Gate hygiene**: a stale KNOWN_DIVERGENCES pin fails EVERY mode of
   all three differential graders (the 31daaad asymmetry closed);
   gen_regressions refuses a stale binary.
5. **Revolve finish-area investigation CLOSED as two defects, neither
   revolve**: (a) the port dropped `faces from … normal:` narrowing —
   fixed in finish.rs, gauge_pod passes; (b) the four remaining fails
   were a WIRE-CONTRACT gap: a relief-sugar finish target carried no
   identity on the IR wire. **LANDED 2026-08-15** — the relief
   identity now rides the existing `spans` field on both kernels
   (wire 3.1 → 3.2), the law is in `spec/aitna_asset_ir.md`
   § "Relief identity", and the four fails CLOSE: tread_plate::plate,
   stamp_seal::puck, cargo_drum::drum_body, control_pedestal::column.
   See DECISIONS, "The relief identity rides the wire in `spans`" —
   which also states the general wire law (the wire is ANALYTIC and
   BACKEND-AGNOSTIC; identity is a serialized field, never a Python
   attribute side channel).
6. **Launch plan Part B SHIPPED**: the in-page agent loop
   (`ide/src/agent/`) — Anthropic + OpenAI-compatible connectors,
   keys-in-browser-only, schema-enforced check-after-edit, guardrails,
   dormant WebMCP registration. Remaining on that thread: the Codex
   OAuth CORS spike; the relay stays post-launch. Also: the B-code
   triage says ALL 12 unported review codes are portable (plan holds
   the per-code table + recommended order), and the serverless build
   now disables the two ungradable tiers.
7. **B-code port round 1 SHIPPED (2026-08-15)**: the five S-size codes
   — `E-DROP`, `W-SEAT`, `I-LOOSE`, `I-SEAM`, `I-HIDDEN` — are in
   `rust/aitna-core/src/review.rs` at the reference's own tiers.
   `geo_review_equiv` grades `W-SEAT` and `E-DROP` corpus-wide (281
   pass, 0 fail, no new pins); the other three run at the `animation`
   rung, which the committed goldens (baked at `standard`) hold no row
   for — the harness now names them in `UNGRADED_CODES` with what a
   bake would need.
   **Round 2 (2026-08-15)**: `W-FINISH-EMPTY` and `W-FINISH-AMBIGUOUS`
   are in as well, at the reference's own rung (every tier, from
   `render.py::apply_finishes`'s miss list). The harness now carries a
   per-region COMPONENT-COUNT column, and the reference records the
   count on the advisory as evidence. That column found ONE divergence
   and **Alex ruled: fix the reference, no pin.** The reference's
   `W-FINISH-AMBIGUOUS` on `solar_concentrator` (all 36 reflector
   copies, the whole of that code's corpus evidence) rested on 8
   ZERO-AREA bevel quads to which Blender gives a unit `(0, 0, 1)`
   normal. `render.py::_polys_on_plane` now guards on `_has_normal` —
   one predicate both kernels compute alike, `2·A > 1e-9` (DECISIONS,
   "A zero-area polygon is invisible to plane selection"; RESEARCH
   carries the measurement). The geo_review goldens were re-baked and
   the baseline re-pinned in the same change.
   **Round 3 (2026-08-15)**: `W-OVERLAP` is in, at the reference's own
   rung, with its message bytes and its `eps`. It mints `Bvh::nearest`
   (the nearest surface point plus the winding normal of its triangle),
   which `W-CLASH` reuses. The differential grew a SECOND golden tree,
   `aitna/golden/geo_review_animation/` (298 assets, `--tier animation`,
   its own index and baseline path), so the ANIMATION RUNG IS NOW BAKED
   and all four of its codes are graded for the first time.
   **That first grading is 257 pass / 31 FAIL, and NOTHING IS PINNED** —
   five divergence classes, each with its measurement (the plan's
   "ROUND 3 SHIPPED" note holds the evidence; RESEARCH carries three new
   entries): `W-OVERLAP`'s pair set rides a 220-point vertex-order
   SUBSAMPLE in the reference (proven by re-running it at `sub=20000`);
   the tangency candidate filter; a phantom depth at a rim, where the
   reference calls flush contact an overlap; `geo_review` reading DIRECT
   joints only, which moves `W-SEAT` and `I-SEAM` in opposite
   directions; and ONE port defect, **FIXED in the same change** — an
   attach on a GROUP leaves only per-part rows in the IR, so
   `logical_relations` lost the group node the reference's assembly graph
   keeps, and `I-LOOSE` split what the reference joined
   (`review.rs::group_attaches`; 4 of its 5 rows closed, the fifth is a
   contact-graph tangency). The animation tree carries NO baseline and is
   NOT in the Rust gate: classes 1 to 4 need rulings first. The `standard`
   tree stays green on its own baseline.
   **Round 4 (2026-08-15)**: `I-CARRY` is in — the triage's heaviest code
   and the last geometry hole in the DEFAULT rung. The port is the
   reference's whole predicate chain, exemption for exemption, on
   `hull.rs::contained_fraction` for `_lies_inside` and the existing
   `Bvh::near` for `_axisymmetric`. The standard tree grades it green:
   281 pass / 0 fail, the four `I-CARRY` goldens (`hanging_chain`,
   `gondola_line`, `radar_sentry`, `stamp_press`) agree row for row, and
   no asset gains a spurious row. The BASELINE was re-pinned for the one
   reason `--gate` demands it: the graded code set grew by `I-CARRY`.
   Every count is unchanged. On the ungated `animation` rung the port
   reproduces every `I-CARRY` row except `spaceship_patrol`
   `gun::traverse`, which turns on an f32 TIE the two realizers do not
   share (RESEARCH, "`I-CARRY`'s host exemption turns on an f32 TIE") —
   a precision class, not a rule class. Remaining unported:
   `W-CLASH`,
   `W-DETACH`.

8. **The four ruled reference fixes LANDED 2026-08-15** (Alex ruled the
   REFERENCE moves on all four; the port is the measured-correct side in
   each). DECISIONS carries one entry per fix, RESEARCH marks each
   measurement FIXED:
   (1) the W-OVERLAP probe set is a function of the SURFACE — neither
   kernel decimates the vertex list; (2) a probe measures penetration
   only from INSIDE the other solid, and both kernels measure in WORLD
   space so the parity ray is the same ray (`hazard_pad_tile`'s four
   phantom pairs go to zero); (3) `geo_review` grades the FULL joint
   set (`_full_assembly_graph(...).assembly_joints`, the list
   `AssetIR.joints` publishes); (4) the hull answers a HALFSPACE test,
   not a parity ray (`_hull_planes` + `_in_hull` = `hull.rs::contains`).
   **Both golden trees re-baked whole-corpus.** The `standard` tree did
   not move at all (`new 0 changed 0`, `GATE: on baseline`, 281 pass /
   0 fail) — the standard rung filters the joint list to the ANIMATED
   channels, `W-OVERLAP` does not run there, and no corpus part is thin
   enough to reach the hull defect. The `animation` tree moved 116
   assets and EVERY moved row traces to one of the four fixes (the
   plan's round-3 table lists them).
   **The animation grading went 31 FAIL to 20 FAIL** — `W-SEAT` (9 rows)
   and `I-SEAM` (8 rows) are CLOSED corpus-wide, `W-OVERLAP` fell from 74
   divergent rows to 54, `I-HIDDEN` (8) and `I-LOOSE` (1) did not move.
   **NO ANIMATION BASELINE IS WRITTEN, and the reason changed**: the
   survivors are THREE classes, and only one is `tangency`. See
   RESEARCH, "What SURVIVES on the animation rung after the four fixes".
   **Item 9 supersedes both bullets below**: the first is FIXED, and the
   second is measured to be much larger than it reads here.
   The two that are NOT tangency:
   * **the candidate filter misses FULL CONTAINMENT** — a part wholly
     inside another has no surface crossing, so step 1 of the rule
     refuses a pair whose depth the reference itself measures
     (`softened_console`: `BVHTree.overlap` false, depth 0.0278, eps
     0.0008). A defect in the REFERENCE RULE, not a port question.
   * **a shallow crossing is invisible to a probe** — two bars that clip
     at a corner cross surfaces with no probe of either solid inside the
     other, so the depth reads EXACTLY 0 on the side whose probes miss
     (`pile_driver`, `harbor_crane`, `truss_probe`; the port measures
     0.005 to 0.053). A RESOLUTION limit of the probe measure; the probe
     sets cannot be made identical across kernels.

9. **Ruling A LANDED 2026-08-15 — the `W-OVERLAP` candidate filter has
   TWO clauses.** A pair is a candidate when the surfaces cross OR when an
   island of one part lies inside the other's solid, on BOTH kernels, with
   the depth measure and `eps` unchanged (DECISIONS, "The `W-OVERLAP`
   candidate filter has two clauses"). The reference gained **46 pair rows
   across 19 assets** and lost none; `softened_console` (0.027836) and
   `nested_finish_probe` `arm__rib`+`wings__1__rib` (0.019737) now fire on
   both sides. The `standard` tree did not move (`new 0 changed 0`,
   `GATE: on baseline`, 281 pass / 0 fail). The animation grading went
   **20 FAIL to 19 FAIL**. One correction the measurement forced: the
   clause SCANS an island's vertices instead of trusting its first, because
   a vertex on the other's surface has no defined parity and the pairs this
   clause catches are exactly the surface-sharing ones (`softened_console`:
   the deciding vertex of `cabinet` is index 6 of 8).

   **Ruling B IS NOT EXECUTED, and the measurement is why — the animation
   baseline is STILL NOT WRITTEN.** Ruling B assumed the survivors split
   into `tangency` plus a narrow "shallow corner" class. With BOTH kernels
   instrumented (the port's own filter and depth traced per pair, which no
   earlier round did) the split is not that:
   * `tangency` covers **ZERO** `W-OVERLAP` rows. Both candidate filters
     agree on all 43 — `orbital_dock`'s boom-and-collar and
     `carousel_lamp`'s bulb-in-housing included, which ruling B assigned to
     `tangency`.
   * the probe-resolution class covers **all 43**, in BOTH directions and
     at depths to 0.0867 (`orbital_dock` 0.086693 against 0.000000,
     `gondola_line` 0.077725 against 0.000000). It is not a corner effect.
   * `cooling_towers`'s two `I-HIDDEN` rows were a **FOURTH mechanism** no
     named class described. **CLOSED 2026-08-16** — `review.rs::inside` now
     decides a crossing under an exact symbolic perturbation of the `+Z`
     ray (a half-open top-left tie-break on a Shewchuk `orient2d`), so a
     seam-plane vertex counts its crossings exactly. RESEARCH, "An
     axis-aligned parity ray needs an EXACT tie-break". `standard` did not
     move (281 pass, 0 fail, `GATE: on baseline`).
   * that fix opened a **FIFTH mechanism** in its place, and the animation
     rung stayed at **19 FAIL**: with the tie-break exact, a ray origin
     lying EXACTLY on the host's surface has a definite answer, and it is
     "outside" on the minimum side of the solid. `boom_crane` went PASS to
     FAIL — its telescoping sections all start at `x = 0.0`, so four
     vertices of each inner section sit on `boom_section_a`'s own face.
     The ruling it needs is what `inside` means for a point on the
     surface; the closed reading restores `boom_crane` and costs an exact
     `orient3d`. `carousel_lamp` also moved, in the port's favour (all
     four rotated copies of one solid now answer alike).
   The rung stays out of the gate. See RESEARCH, "Every surviving
   `W-OVERLAP` row is ONE class". The `geo_review_equiv_gate.rs` animation
   test IS wired (`gate_at("animation")`) and SKIPS on the missing
   baseline, so the day a revised ruling lands the rung is gated by writing
   one file.

**Rulings queued for Alex:** a REVISED ruling B, against the measured
evidence above — the probe-resolution class as it really is (43 rows, both
directions, not corners). The grazing-parity-ray mechanism no longer needs
a name: it is fixed. What it needs instead is the ORIGIN-ON-SURFACE ruling
above — does a point exactly on a solid's surface read inside? **That ruling
was made, built and REFUSED by the corpus on 2026-08-18 — read the state of
play at the top of this file before you re-open it.**
`tangency` still covers `carousel_lamp`'s four `I-HIDDEN` rows (a vertex
8.33e-09 from the host's surface) and `cargo_crane`'s `I-LOOSE` row; the
`realizer` class already covers `conveyor_curved` (6 rows) and
`tower_crane` (3 rows, on a mesh divergence `mesh_equiv` pins); and
`spaceship_patrol`'s `I-CARRY` row is the `f64-exactness` class.
Also queued: uniform f32
quantization (re-measure first: the 2026-10-19 `W-ZFIGHT` section at the top); the
W-ZFIGHT mesh-hygiene tier split; AF-22 triage; the joint-spelling
decision now has its A/B evidence (seat-position control is the gap
both candidates share).

**Next work:** the B-code ports, round 5 — `W-CLASH`, which reuses
`W-OVERLAP`'s depth over posed transforms (as of 2026-08-18 that is
`overlap_depth`, the exact order-free measure, NOT a probe depth — the state of
play at the top of this file has the ruling), then `W-DETACH`;
the REVISED ruling B that gates
the animation baseline (the evidence is measured and filed);
the joint-seat spelling design revision against the r48 datum;
the Codex OAuth spike; Part F staged preview; the r48 re-run probes
(a fresh periscope-class author against the improved E-PORT steering);
housekeeping: `texture_equiv --gate` is red on a stale baseline
(pinned 2026-08-06 at pass 50; HEAD is PASS 201 / FAIL 0) — a
deliberate ratchet by whoever next touches the texture path;
housekeeping: the 2026-08-18 ordering audit ran CLEAN — 7 suite
permutations + 2 isolated runs + 10 case-seeds in each of `run_tests`
(700 cases) and `test_eval` (1004), + 952 Rust tests one-per-process
(`cargo nextest`): no shared-state defect in the tree. Both shuffles
are ON BY DEFAULT since the same day (suite order + case order; every
header prints its seed, `--order=shuffle:SEED` /
`AITNA_TEST_SHUFFLE=SEED` replay a red run); `--isolate` is the
periodic check, run it after changes to imports/globals/cwd and per
release. Gate-time note: `test_arrange` is 35 s of the 58 s gate on 10
cases — the place any gate-speed work goes;
housekeeping: two `test_geo.py` W-ZFIGHT fixtures fail
(`degenerate instancing … no-zfight`, `zfight fires on flush
exposed coincidence [standard]`). **DIAGNOSED 2026-10-19:** the failures are
deterministic on a GPU host too; the GPU-less-sandbox and nondeterminism
hypothesis was wrong. Bisected to `ef12bf4` (the exact plane key and the exact
doubled-face identity). The diagnosis and the design are in
`agent-plans/2026-10-19-zfight-visibility-precision.md`.

### End-of-day 2026-08-14: everything is LANDED and PUSHED

The day closed at `31daaad`, tree clean, EVERY gate green — the final
release mesh gate passed (1703 parts, fail 0) after one epilogue fix:
the mast_platform `genus` pin was dead (the comparator skips a null
field) and the Rust gate's stale-pin enforcement caught it; the Python
gate tolerated it, a small enforcement asymmetry noted for alignment.
Landed today, newest first:

1. **Bake-side incrementality** (`0cea8ee`): a one-asset regold costs
   ~15 s per harness (`--bake-goldens --changed`, `--seed-cache`, the
   input_hash realize stamp). The reconciliation rode with it: six
   stale buoy_cleats pins deleted, mast_platform pinned as
   `_OPEN_SWEEP_CAPS` (a REFERENCE defect — opsem §sweep demands end
   caps), the five material `cand=0` fails visible in the material
   baseline with their investigation filed below (now diagnosed: one
   was port-side and is fixed, four need a wire ruling).
2. **The r47 corpus keepers + stamp_press re-fix** (`5b3be10`): the ram
   is built at its s=0 pose per the MEASURED slide law; buoy_cleats'
   W-FLOAT advisories retired by the seat-edge host recording.
3. **The IDE parity SHIP items** (`5e303f9`): style-lint toggle,
   screenshot + GIF capture, five-doc bundle. The launch plan's "full
   parity" rows 1/3/4 are met; row 2's tier-selector disable remains.
4. **Eval round r47** (`94546c3` + fixes `9ba1bda`, `2212868`): the
   transverse-slide round; both failures were OUR defects (the cond-3
   lexer family, the E-PORT check/realize asymmetry), both fixed with
   witnesses. The bare-Path slide law is now stated in the cheatsheet.
5. **The IR seat-edge slice** (`b47ec31`), the AF-20 ruling + successor
   plan, the union dead arms, the flywheel fix — earlier today.
6. **Design threads opened** (plans, all sketched/unsurveyed unless
   noted): joint-seat-and-travel (spelling waits on an eval round),
   filament connectors (conic disc DIRECTION CHOSEN, endpoints = the
   anchor system), soft-tissue envelopes (tree-scoped blending, shader
   + mesher tracks), the agent-connected IDE (launch gate; Part F
   staged preview), incremental bake (SHIPPED).

**Next work, in rough order:** a corpus regold for the `_clean_coincident`
tolerance fix (mast_platform's `platform` — below); the relief span-target
WIRE ruling (four material fails, below); the joint-spelling eval round (blocks the
AF-20 successor); Part B of the launch plan (the agent loop); the
B-code portability triage. **Rulings queued for Alex:** uniform f32
quantization (re-measure first: the 2026-10-19 `W-ZFIGHT` section at the top); the W-ZFIGHT mesh-hygiene tier split; AF-22 triage.
**Ratified 2026-08-15:** the rotation-pivot package (see DECISIONS:
origin default kept; `about:` point opt-in; `rotate(a, F)` frame form;
`I-PIVOT` lint) — IMPLEMENTED in both kernels 2026-08-15, in tree for
review (spec: opsem §3.2 "Rotation pivot" + cheatsheet, both copies;
`I_EXPECT`/`REGRESSIONS_EXPECT` regenerated for the new advisory — 12
I-PIVOT sites on 8 corpus assets, both kernels agree; no mesh golden
changed). The queued `stamp_press` corpus fix can now be spelled
`about:`-style.

### DONE 2026-08-15: the mast_platform `_OPEN_SWEEP_CAPS` pin was a
### misdiagnosis — the real fix is a predicate-gated repair in
### `_clean_coincident`, not a wider global weld tolerance

The pin blamed a missing sweep end cap; the reference already caps an
open-path Surface-profile sweep correctly (verified in isolation, on the
unmodified sweep code: `closed=True euler=2`, matching opsem §sweep). The
`platform` part's `closed=False euler=4` came from a DIFFERENT defect one
step later: the EXACT boolean union of the capped rail tube against a
post it genuinely intersects at a shallow angle leaves a few
near-duplicate boundary verts (a few `1e-5` apart) that `1e-6` does not
catch — and that Blender's own `e.is_boundary`/non-manifold check cannot
see either (measured zero on `platform`'s bmesh, before AND after
cleanup): the two overlapping patches are each a clean local 2-manifold
that just don't share a vertex. A first attempt widened
`_clean_coincident`'s global `remove_doubles` to `3e-5`; RESEARCH records
why that was rejected (bisected one step under `5e-5`, a distance the
relief-fuzz seed-3 corpus case proved unsafe unconditionally) in favour
of a predicate-gated repair: `_valence_anomalies` (a read-only coarser
re-weld that counts genuine edge-multiplicity anomalies) gates a coarse
repair pass that only ever fires — at any distance — on a mesh already
proven defective at that scale, so a sound mesh never enters it.
`platform` now reads `closed=True euler=-10`, matching the Rust port;
`test_geo.py` reproduces the exact pre-change 183/2 pass/fail set. The
`_OPEN_SWEEP_CAPS` pin is retired from `grammar_freeze/mesh_equiv.py`;
RESEARCH holds the corrected mechanism. A corpus regold (`--changed`)
picks up mast_platform's now-stale mesh golden — not run in this change
per the standing incremental-bake workflow.

### Investigate: the five material `cand=0` fails — DIAGNOSED (2026-08-14)

The entry's original title, "revolve finish-area divergence", is a
MISATTRIBUTION. The Revolve fan-dissolve fix did not cause these five
fails. The material baseline carried `fail: 5` from `9e2d5bc` (the
material-identity commit, which names the residue "the relief
span-target class"), long before the fan-dissolve rebake; the rebake
moved the five reference goldens only in the 8th significant figure.

The five parts are TWO defect classes, not one.

**Class A — the provenance `normal:` narrow (1 part). FIXED
2026-08-15.** `faces from X normal:N` compiles to a provenance target
carrying an extra `normal` key. The reference intersects the provenance
set with the normal family (`render.py::_select_polys`, the
`provenance` arm). The port's `finish.rs::resolve` never read the key,
so the region claimed every face `X` contributed.
gauge_pod::gauge__housing_body: the dial finish took 97.4% of the
housing instead of 3.75%. `resolve` now applies the narrow, and the
part PASSes. Material grader 1687 → 1688 PASS, 5 → 4 FAIL, nothing
else moved.

**Class B — the relief span-target (4 parts). OPEN; it needs a WIRE
field, so it is NOT port-side.** cargo_drum::drum_body,
control_pedestal::column, stamp_seal::puck, tread_plate::plate. See
RESEARCH, "A `finish` on a raised mark carries no identity on the IR
wire". The next step is a ruling on the wire change: the finish target
stub must carry the relief statement's span. That touches both
kernels, the `ir_wire` goldens and `spec/aitna_asset_ir.md`, so it is a
reviewed contract change, not a port repair.

### Workflow: bake-side incrementality for the golden batteries (2026-08-14)

SHIPPED 2026-08-14: `grammar_freeze/bake_cache.py` + `--bake-goldens
--changed` / `--seed-cache` on the three Blender harnesses
(`geo_review_equiv.py`, `mesh_equiv.py`, `material_equiv.py`;
`anim_equiv.py` is cheap and stays full-bake). Each golden index now
carries `input_hash` per asset — sha256 over the asset source, its
transitive imports, and the realize version stamp (all non-test
`aitna/**.py`, the harness, `bake_cache.py`, the Blender version).
`--changed` bakes only moved assets, writes each golden as it lands
(a killed run resumes from the last baked asset), then rebuilds the
index from the current enumeration — membership changes are handled,
dropped assets lose their rows and goldens with a printed report.
`--seed-cache` records hashes against existing goldens without baking
(a loud trust operation). The default invocation still only verifies.
A one-asset regold now costs one hash sweep + one Blender launch.
Operational rule stays: FREEZE the corpus set while a bake runs —
`--changed`'s final rebuild is the membership commit point.

### The filament-connector thread has a plan (2026-08-14)

`agent-plans/2026-08-14-filament-connectors.md` — a rig-aware cable as
an authored CONSTRAINT (two frames + rest length), solved per pose,
linted across the DOF domain, exported per consumer profile as a
physics-ready bone chain. Direction sketched, unsurveyed; the sweep-
sugar and thinness-class readings were considered and dropped.

## STATE OF PLAY — 2026-08-13 day session (superseded detail below)

### What landed 2026-08-13 daytime

Seven commits, `746de8f..c836a49`, coordinator-plus-subagents. Five threads.

1. **The reference-review defects, adjudicated.** Independent verification
   CONFIRMED `artic-blind` and `fan-phantom` as reference defects the Rust
   port does not share. Four rule redesigns RATIFIED in DECISIONS: exact
   coplanarity (rounded key demoted to filter), exact coincident region for
   exposure, contact = strict interpenetration ∪ IR-recorded attachment
   (pending the IR seat-edge work), flush-by-coordinates = advisory + corpus
   fix. `conveyor_segment` and `stamp_press` re-authored to seats
   (`8adf341`, bit-identical geometry). AF-20 filed: a non-seating joint
   kills an `attach` — RESOLVER RULING WAITED ON.
2. **`E-DOF-DRIVER`** (`2112f98`): the checker refuses an unbound DOF-name
   driver in both kernels; harbor_crane and tower_crane repaired (animated
   pose broken → correct); `dof_frozen_probe` retired into a negative
   boundary case. The tangency-pin story: the `partial` pin was actually
   these broken rigs, not a contact question.
3. **Eval round r46 (rotation pivots)** (`c836a49`): 4/4 cold authors
   pivot-correct, zero move-then-rotate bugs; design evidence for the
   `about:`/`rotate(a, F)`/syntactic-lint package in `aitna/eval/FINDINGS.md`
   — RATIFICATION WAITED ON. Cheatsheet: `deg` direction, quad centring,
   spin DOF clause.
4. **Three defects the round flushed out, fixed same-day:** AF-21
   (`62d7cc2`, frame-basis Field access evaluates anywhere; residual: only
   `.origin`/`.pos`), the `union`/`∪` alias divergence (`014f328`, PEG and
   Rust both folded now), and `gen_sem.py`'s wipe-before-verify (`2933627`,
   the generator family contract is now ratified and enforced).
5. **Corpus registration caught up**: `solar_concentrator` + the four r46
   assets are corpus twins; `gen_sem` verify exits 0 on a clean tree.

### The 2026-08-14 reconciliation LANDED

The gate battery came back green on all six gates (geo, mesh_equiv,
material_equiv, the Python gate, cargo, the release mesh gate). The
differential closed at **pass 276, fail 0, stale 0** — the predicted
close held exactly. The three slices landed in order:

1. **Dome slice** — `aitna/bpy/realize.py` Revolve arm: dissolve the filled
   profile's fan to its boundary n-gon before SCREW, strip the zero-area
   on-axis wire after. sensor_dome watertight (577 non-manifold edges → 0,
   volume unchanged); 10 of 11 revolve assets byte-identical; sensor_dome
   goldens re-baked on all three surfaces. Commit with its goldens.
2. **Bevel slice** — `rust/aitna-core/src/bevel.rs`: the flat-interior fix
   is ONE exact rule (an axis-normal region writes each corner point's own
   normal coordinate back; `AXIS_COS` decides only applicability, never
   moves a point). bench_grinder's cap keys like the unbeveled cylinder;
   corpus movement 6 parts, all ULP-level. NOT SDF — Q-b rejected SDF for
   bevel; the earlier TECH_DEBT framing was wrong and is corrected.
3. **Reconciliation** — `geo_review_equiv.py`: bench_grinder +
   sensor_dome pins DELETED, booster_tile re-reasoned to the NEW
   `mixed-precision` class (kernel-touched parts are f32-quantized,
   kernel-free parts stay f64 — TECH_DEBT holds the exit: uniform f32
   quantization, a RULING with a corpus-wide regold), truss_probe's four
   re-classed `realizer` → `f64-exactness` (the shape-dependent-miter
   diagnosis was FALSIFIED: `_align_z` is bit-identical across shapes; the
   noise is witness-triple sensitivity in fitted plane keys — RESEARCH
   corrected). `mesh_equiv.py`: the sensor_dome `closed` pin deleted (the
   `probe_dist` pin stays — the release mesh gate holds its baseline with
   it in place). Baselines recorded by the battery.

**Rulings queued for Alex:** uniform f32 quantization (re-measure first: the 2026-10-19 `W-ZFIGHT` section at the top) (mixed-precision
exit); rotation-pivot package (r46 FINDINGS); AF-20 resolver narrowing;
mesh-hygiene tier split; AF-22 triage. **Rider 7 (symbolic planes) now has
THREE named consumers** — evaluated plane keys, constructed strut caps,
oblique bevel regions — and owns 18 of the remaining pins.

### The bake LANDED (2026-08-13, end of day)

**The one Blender bake ran, and the differential closed green**: pass 274,
fail 0, stale 0, no_golden 0 over the standard tier; mesh_equiv PASS
1525 → 1696 (partial 5 → 3), material_equiv PASS 1509 → 1680, all baselines
recorded. The predicted 49 pin retirements held, plus the seated-corpus and
converged mesh-not-solid pins — 55 retired in all. The 12 fail assets the
new exact rules exposed were each classified by measurement into three NEW
pin classes (`f64-exactness` 14, `bevel-no-flat` 2, `region-boundary` 1,
plus `sensor_dome` under `mesh-not-solid` and `truss_probe` ×4 under
`realizer`) — `geo_review_equiv.py` holds the measured reasons; NO parity
bug exists between `coplanar.py` and `exact2d.rs`. Two follow-ups minted:
the SDF bevel keeps no flat interior (TECH_DEBT, with its exit) and the
reference's strut miter cut is shape-dependent (RESEARCH; the port is the
faithful reading). Operating note that stays true: run `geo_review_equiv`
against the RELEASE binary — debug builds time out on the exact predicates.

**Open investigations:** none carried from `desk_fan` — `head__rotor` is
FIXED (2026-08-13): a weld/union group of same-slab extrusions now composes
as an exact 2-D union and extrudes once, upstream of the 3-D kernel
(DECISIONS, "A same-slab extrusion group composes in 2-D"). **Waiting on
Alex:** rotation-pivot
ratification; AF-20 resolver narrowing; mesh-hygiene tier split for
W-ZFIGHT; push. **Next implementation:** the IR seat-edge slice
(distribution-site hosts → `attach_parent` + `InstanceRecord.host`, both
kernels, wire regold), then the W-ZFIGHT wave (exact coplanarity + exact
region + the two confirmed render.py fixes) ending in the ONE Blender bake
that refreshes crane goldens, conveyor_segment's stale roller pins, and the
review-rule goldens. Small queued: strip the dead `union` word arms in Rust
eval/sem/checker; a corpus fix for `stamp_press`'s misplaced flywheel
(`move` then `roty` about the origin — the r46 bug class in the wild).

## STATE OF PLAY — 2026-08-13 overnight (superseded detail below)

### What landed overnight 2026-08-12 → 13

Nine commits, `eec2041..82d1949`, coordinator-plus-subagents. Four threads.

1. **I-CARRY.** The measurement instrument gained solid columns (`5d34b58`),
   and the measured winner shipped (`d2fb1fe`): the rotor's solid against the
   candidate's convex hull, threshold read off a 10.2× population window.
   Five of seven false positives are silent; two residuals stay in
   `TECH_DEBT.md`, one waiting on a RULING for the exact travel clause.
2. **AF-14, end to end.** Instance-context records in the reference
   (`201a4f7`), the Rust port with a 1390-record differential gate
   (`fbc76b6`), and the IDE selected-instance inspector (`4a74b35`).
   AF-14 narrows to derived-DOF provenance, AF-15/AF-17's thread. The port
   caught an infix SPAN-LAW divergence in the Rust parser, fixed and graded.
3. **The review-tier port opened.** The Blender-free differential harness plus
   `W-EMPTY`/`W-FLOAT` (`8b58436`), then `W-ZFIGHT`/`I-SEAT-APPROX`
   (`82d1949`). The standard tier is complete EXCEPT `I-CARRY`. The
   differential found reference-rule defects — `artic`-blind `eval_joints`
   (42 false `W-FLOAT`s), a fan-triangulation phantom, f32/f64 tangency and
   plane-key ties. NOT fixed on purpose: each changes reference advisory
   semantics and waits on review. `RESEARCH.md` has the measurements,
   `TECH_DEBT.md` the exits.
4. **`rail_carrier`** (`eec2041`): an instanced sub-rig's root joint rides the
   host owner; `ir_equiv` holds 408/408.

**Waiting on Alex:** review of `d2fb1fe` (then `I-CARRY`'s port unblocks); the
travel-clause ruling; the `W-ZFIGHT` mesh-vs-solid ruling; the three
reference-rule defect fixes. **Next implementation work:** the `animation`
tier ladder row (`I-HIDDEN`, `W-OVERLAP`, `I-SEAM`, `I-LOOSE`, swept
`W-CLASH`) — the harness, BVH and goldens it needs all exist now.

## STATE OF PLAY — 2026-08-09 (superseded detail below)

A running state for whoever picks the work up next, human or agent. Everything
below is a pointer into a doc that owns the detail; this section owns only the
ORDER and what is in flight.

`HANDOFF-2026-08-08.md` in the repo root says the same thing at more length,
for a session that is starting cold: the working contract, the commands, and
the traps that cost this session time. That file decays; this section does not.

### What landed on 2026-08-08

Thirteen commits, `20bcdf2..2f37961`. Three threads.

1. **The port and the corpus.** `20bcdf2` a stamper contributes its element type
   (a `weld` of stamped Surfaces used to fall to the Solid default);
   `cca6b44` `gear_spinner_beacon` re-authored so every channel moves something a
   sampled frame sees.
2. **The gates.** `fb40589` per-asset timing, a shared realize dump, opt-in
   incremental gating, a gate lock (all opt-in — a plain `--gate` run is still a
   full sweep); `a9c241c` a skip is reported explicitly on nine surfaces that
   used to read as a pass; `e2502c3` + `779ffe2` `I-CARRY` stops reading a
   bearing as an unbound seat, reads contact exactly at zero DOF, and knows a
   host from a rider (5 true positives against 23 false ones, now 5 against 7).
3. **The static IDE**, `agent-plans/2026-08-08-static-serverless-ide.md`, Parts 1
   to 10: the compile, realize and pose loop runs in the browser; designs live in
   browser storage; examples, export, share-by-URL and the reference documents
   ship in the bundle; `outline` and `probe` are span-driven endpoints in Rust.

### Next, in this order

**Part 10 shipped on 2026-08-09.** Rust now computes the numeric hover probe.
The compile worker calls it with no service. `ide_envelope_equiv` compares every
parsed numeric literal with `rewrite.probe_literal` across the corpus.

**The library IR gate shipped on 2026-08-09.** `ir_equiv` now grades all nine
library assets. The ratchet records 404 passes and two `rail_carrier` failures.
`TECH_DEBT.md` owns the Rust edge-parent fix.

**Part 11 shipped on 2026-08-10.** Rust now owns all 18 span-exact rewrite
routes. `rewrite_equiv` compares corpus refusal paths and a positive case per
route with Python; the static IDE calls the WASM worker directly.

**Part 12 shipped on 2026-08-10.** Rust now owns all five checker-gated
structured edits: finish upsert, statement replacement, operand naming, surface
naming, and statement deletion. `edit_equiv` compares every successful source
splice and response field with Python and checks paired refusals; the static
IDE calls the WASM compile worker directly.

**Part 13 shipped.** Rust now owns face-paint synthesis. It returns
generate-and-forward-tested selector candidates, world-space highlight triangles,
and one source-positional inline operand for the naming path; face paint therefore
works in the static IDE without Blender.

**The body rides `of` — RATIFIED and ENFORCED (2026-08-12).** A replicator's
positional slot is its DOMAIN; `of` carries the BODY. Both front ends refuse a
positional body (`E-ARG`) and the retired `with { … }` block (`E-PARSE`); zero
corpus diagnostics over 300 files. `mirror … of [a, b]` now cycles the list, so the
two sides can be different PARTS. DECISIONS.md owns the law, AF-18/AF-19 are
discharged, and the fix uncovered a port bug: `sem.rs::count_of_expr` read the head
off a `Clause` and so lost the count on the canonical `of` spelling, which killed
`N-MATERIAL-COUNT` there.

**No subscripting — RATIFIED (2026-08-12).** `x[k]` is refused in both front ends;
the geometric selector vocabulary names the same features by MEANING, and an
ordinal's failure is silent where a selector's is loud. `Index` keeps its real job,
the ordinal you compute with. The cheatsheet answers "Why there is no indexing"
where an author will look for it.

### Live, in this order

**The ordinal law — RATIFIED and IMPLEMENTED 2026-08-13** (`2cabcd5` the record,
`8898ecd` the code). `DECISIONS.md`, "The closure binder names what the PROVIDER
supplies": a count/frame distribution supplies the ORDINAL (`Index`), a value
collection the ELEMENT. `{ i -> }` mints `Index`; one binder receives the ordinal
and a second is `E-ARG`; an annotation CHECKS rather than selects. Zero corpus
diagnostics. What it does NOT cover, and the collections plan owns: a `Frame`
binder still SELECTS the placement frame.

**`floor` / `ceil` shipped; `round`'s default segment count is filed** as a sampling
defect in `agent-plans/2026-08-01-resolution-invariant-denotation.md` §A.1 —
radius-blind, and it rides the wire.

1. **`I-CARRY` — DONE 2026-08-13.** The solid host test shipped: `DECISIONS.md`
   "I-CARRY reads the rotor's solid, not its box". Five of the seven false
   positives are silent; `TECH_DEBT.md` carries the two residuals (one waits on
   a ruling for the exact travel clause, one has no separating measure).
2. **`ir_equiv`'s `rail_carrier` failures — DONE 2026-08-13.** The port now
   substitutes the host owner for an instanced sub-rig's root joint; the ratchet
   holds 408/408.
3. **The `animation` and `intensive` review tiers in RUST, so the IDE stops needing
   Blender.** The geometry review (`B-*`) started Blender-only: 16 codes in
   `aitna/bpy/render.py` + `realize.py` and none in Rust (measured 2026-08-13).
   Four are ported now — see the progress notes below. A static IDE still keeps
   its WASM model for the rest, and says
   plainly that strict review needs the analysis service (AF-11) — the one capability
   the browser cannot reach.

   The ladder to port, from `render.py`'s `GEO_TIERS` (`off` 0, `standard` 1,
   `animation`/`intensive` 2, `mechanism` 3):

   | tier | adds | needs |
   |---|---|---|
   | standard | `W-EMPTY`, `I-CARRY` on animated joints, `W-ZFIGHT`, `I-SEAT-APPROX`, `W-FLOAT` | world triangles; coplanar-coincidence; the relation graph (already Rust) |
   | animation | `I-CARRY` on every joint, `I-HIDDEN`, `W-OVERLAP` (named depths), `I-SEAM`, `I-LOOSE`, `W-CLASH` swept along the DECLARED path | point-in-solid, pair volume interpenetration WITH depth, pose sampling (`anim.rs` has the sampler) |
   | mechanism | `W-CLASH` over the whole reachable DOF box at surface tolerance | the above, plus low-discrepancy DOF-box sampling |

   What Rust already has: a realizer that emits world triangles with per-triangle
   provenance (`realize::Mesh`), CSG (`csg.rs`), the animation sampler (`anim.rs`),
   mesh-level selection (`select.rs`), and a nearest-triangle search
   (`synthesize.rs::nearest`, written for the paint tool). What it lacks is the
   spatial structure the advisories lean on — Blender's `BVHTree` backs
   `hidden_advisories`, `overlap_pairs` and `clash_advisories` — plus a volume
   interpenetration depth. `synthesize.rs::nearest` is a linear scan, fine for one
   click and not for pairwise sweeps.

   Sequencing note: `I-CARRY` is item 1 above, and its seven false positives should
   settle BEFORE it is ported, or the port reproduces a rule we are about to change.

   The differential is the same rule as every other port: grade the Rust advisories
   against the Blender ones over the corpus, code for code and part-set for part-set.
   `mesh_equiv`'s metric-vector approach is the precedent for comparing across two
   geometry kernels — an advisory is a CLAIM about a solid, so it should survive a
   different triangulation, and any that does not is a finding about the rule.

   **PROGRESS 2026-08-13 — the harness plus the two cheapest codes.**

   SHIPPED: the differential, and `W-EMPTY` + `W-FLOAT` in `aitna-core::review`.
   `aitna review --json [--tier=T]` is the port's endpoint;
   `tools/dump_review.py` is the Blender side, calling the SHIPPED
   `render.geo_review` so a rule cannot drift into a second copy;
   `grammar_freeze/geo_review_equiv.py` bakes that into
   `aitna/golden/geo_review/` and grades the port against it, code for code and
   part set for part set; `rust/aitna-cli/tests/geo_review_equiv_gate.rs` is the
   ratchet twin of `mesh_equiv_gate`. RUN IT IN RELEASE — the debug binary needs
   over ten minutes for the corpus sweep.

   THE DATA FLOW IS `mesh_equiv`'s, not `ir_equiv`'s: the Blender side is BAKED
   ONCE into committed goldens, and the gate then runs with NO Blender. `ir_equiv`
   can run both sides on demand because both are pure and cheap; a review bake
   needs Blender 5.x and about 25 minutes of whole-corpus build, so an on-demand
   gate would be unrunnable in CI and unrunnable for a contributor with no
   Blender. Only `--bake-goldens` needs one. The golden is the RAW rule
   (suppression is recorded per advisory, not applied). The port sends the rows that an
   `# aitna-ignore` directive covers in its own field, `silenced`, and the gate grades them too.

   THE GRADE: 291 corpus assets, 271 PASS, 0 FAIL, 4 no-shape, 16 assets carrying
   63 pinned divergences. Every divergence is enumerated in
   `KNOWN_DIVERGENCES` with the measurement behind it, and a pin that stops
   firing fails the gate. THREE of the four reasons are defects in the REFERENCE
   rule, not in the port (`RESEARCH.md`, "The geometry review's contact analysis
   reads a mesh the renderer does not"):
   * `artic-blind` (42) — `_logical_relations` reads `eval_joints` on the
     TOP-LEVEL shape, which returns NOTHING for an instanced sub-shape, so a
     hinge-driven rotor of an instanced rig reads as floating.
   * `tangency` (10) — a zero-clearance contact decided only by the exact
     triangle-triangle test, which Blender computes in f32 and the port in f64.
   * `fan-phantom` (2) — `_mesh_islands` fan-triangulates a non-convex face, so
     a part passing through a bore reads as interpenetrating.
   * `realizer` (8) + `partial` (1) — the two realizers build the part
     differently, or the reference dropped parts at eval. Not this
     instrument's question.

   **PROGRESS 2026-08-13 (second slice) — `W-ZFIGHT` + `I-SEAT-APPROX`.** The
   standard tier is now complete in Rust except `I-CARRY`. The grade over 291
   assets: 268 PASS, 0 FAIL, 19 assets carrying 72 pinned divergences, 0 stale
   pins. `W-ZFIGHT` reproduces 211 of 220 corpus advisories across two kernels;
   the nine that differ are three NEW divergence classes, and all three say the
   rule reads a MESH where it claims to read a solid (`mesh-not-solid` 4,
   `plane-key-tie` 4, `probe-per-face` 1 — `RESEARCH.md`, `TECH_DEBT.md`). The
   differential also caught one port defect: the reference's `1e-4` centroid
   grid for "the same spot" is safe on a polygon and not on a triangle, so the
   port tests exact coincidence instead and dropped 10 false advisories.
   `I-SEAT-APPROX` is not a geometry rule at all — it rides a compile-time side
   channel (`aitna-core::seat_declines`), which the CLI opens around the compile.

   NEXT: fix the three reference defects (`TECH_DEBT.md` owns them) and re-bake.
   `I-CARRY` waits on the two residuals in `TECH_DEBT.md`. The animation tier
   needs point-in-solid and pair interpenetration DEPTH, which the port does not
   have yet.

   **Animation-tier lint TO BUILD — shrinking kinematic contact** (ratified
   2026-08-14, from the AF-20 ruling; design rider in
   `agent-plans/2026-08-14-joint-seat-and-travel.md`). For each joint edge,
   compute the intersection region between the part and its KINEMATIC parent
   at sampled DOF values across the declared range. If the region's area
   DECREASES from its rest value — a corner swings out of the host — the
   authoring is suspect: fire an advisory naming the joint, the parent, and
   the DOF value where contact is smallest. The W-ZFIGHT exact coincident
   region machinery already computes the per-pose region; the lint adds the
   sweep over the DOF domain. REQUIRED OUTPUT once the code ships: an
   interactive explainer page in the mold of `spec/seating_depth_law.html`,
   built AFTER implementation so it matches the shipped formula exactly
   (the plan file owns the page's design notes).

4. **AF-14 / AF-15 / AF-17**, the solar-concentrator observability thread: the
   selected-instance inspector, the generic driver trace, and named `derive`
   bindings.

   **SHIPPED (2026-08-13, Python reference): instance-context records.** AF-14's
   no-keyword half. `ir.compile_ir(..., instance_records=True)` emits one
   `InstanceRecord` per realized copy of a distribution — the bound binder values
   under the ordinal law, the generated placement frame, the pose applied, the
   sub-shape argument bindings, and the three source spans (combinator, frame
   generator, call). Copies are addressed by a path that composes through nesting
   (`heliostat_field::1__5`, `tiles::1__studs::2`). The overlay is OPT-IN and
   takes no wire minor: `asset_to_json` writes the key only when records exist,
   so `test_ir_wire` and `ir_equiv --gate` are untouched. Design + schema:
   `agent-plans/2026-08-11-closure-context-and-derived-bindings.md` §15; contract:
   `spec/aitna_asset_ir.md` § "Instance-context records"; tests: `aitna/test_ir.py`
   (`test_instance_records_*`).

   **SHIPPED (2026-08-13, IDE inspector).** The Rust port (item 4a below) and
   the selected-instance inspector are both done: `ide/src/main.js` shows the
   provider chain, bound binders, generated frame, and sub-shape call args for
   a selected generated part. AF-14 stays OPEN only for the fourth ask —
   derived DOF provenance, AF-15's trace and AF-17's `derive`. The ordinal
   law's own implementation is still to do, and does not change the record
   shape.

4a. **Port the instance-context records to `aitna-core`.** DONE. The Rust core
   collects the records through `instance_records.rs`, the opt-in entry is
   `compile::compile_static_recorded`, and `aitna-wasm` serves them on their own
   `instance_records` endpoint. The differential gate
   (`rust/aitna-core/tests/instance_records_equiv.rs` +
   `grammar_freeze/instance_records_ref.py`) grades 408 corpus shapes and 1390
   records BYTE-exact against the reference. The IDE selected-instance
   inspector now reads this endpoint (`ide/src/main.js`); AF-14 stays OPEN only
   for derived DOF provenance, which is AF-15/AF-17's thread.

Parked with triggers in `DEFERRED.md`: the selector stability sweep, piped
replicators, distribution-closure binder sorts, `let x: index` integrality.

### Waiting on Alex

- The static-IDE plan's LIVE OPEN QUESTIONS: **Q4** the example set (a one-table
  edit at `ide/tools/sync-examples.mjs`), **Q5** thumbnails, **Q6** which view
  settings travel in a share link, **Q9** the tighter first-build timeout on a
  shared design. Q6 and Q9 are IMPLEMENTED as documented judgement calls.
- From the GLB-parity run: the self-crossing sweep and text-path direction
  (`agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md`), the flow
  morph-tier trigger and profiles Parts 3 and 4
  (`agent-plans/2026-08-06-target-consumer-profiles.md`), the Blender
  `export_optimize_animation_size` gap (`TECH_DEBT.md`), and the `W-RANGE`
  signed-DOF spelling that keeps `airlock_keypad` and `keypad_grid_probe` off
  zero-lint.

### Operating notes a fresh agent needs

- **After a pull or a merge, run `npm run build` in `ide/` before the IDE tests.** It builds
  the wasm core and then the page. `ide/src/wasm/` is gitignored, so git does not update
  it, and `npm run test:unit` and `npm run test:browser` use the copy that is there.
- **Take the gate lock for a whole-corpus sweep**
  (`PYTHONPATH=. python3 -m grammar_freeze.gate_lock -- <command>`). Two sweeps
  on one checkout starve each other.
- **`aitna materials --json` over the corpus takes about 28 minutes on a loaded
  box**, which exceeds the gate's own 1800 s subprocess timeout. When
  `material_equiv` reports every asset as SKIP, that is the timeout, not a
  regression — re-run through the `AITNA_MATERIAL_EQUIV_RUST_JSON` hook.
- **Exit 2 means "the check did not run to completion"**, distinct from 0 (ran,
  clean) and 1 (ran, found a real divergence). See `CONTRIBUTING.md`.
- **A port is not finished without a differential gate.**
  `rust/aitna-core/tests/ide_envelope_equiv.rs` against
  `grammar_freeze/ide_envelope_ref.py` is the pattern: `check` and `ir` agree on
  288 assets, `outline` on 306, byte for byte.

---

## bug: post-freeze's juxtaposition-reject message misdiagnoses the most common author mistake — DONE (2026-07-31)

**Fixed 2026-07-31.** `parser_postfreeze.Parser._reject_juxtaposition` fired only
on `NUM`/`SORT`/a spaced `(`/`[` after a complete operand, so the most common
paren-less mistakes — a bare word (`rotate pi/2 (0,0,1)`) or a `name:` colon-arg
glued straight onto a head with no parens at all (`material
base_color:(0.2,0.8,0.7) roughness:0.78`, `radial count:4 radius:0.49 of
{…}`) — fell through untouched and surfaced the unrelated `_end_stmt` "one
statement per line" message instead of steering to the call grammar.

Widened the trigger to any `IDENT`/`KEYARG` token (plus the existing
`NUM`/`SORT`/spaced-`(`/`[`) following a complete operand, and collapsed every
case onto ONE head-agnostic message — "arguments go in parentheses — write
`head(a, b)` or `head(k: v)`." — keyed on the absence of the `(`, never on
which head was written. Retired the per-head `_ARG_SPLIT_HINT`/
`_lookback_head`/`_compound_arg_error` machinery this replaced. The exclusion
set that keeps the widened trigger from misfiring on legal grammar (clause
words, statement keywords, the DOF `rest:` clause)
was derived by tracing every live call site that lands a token there, not
guessed, and is pinned by a corpus sweep plus adversarial probes (see
DECISIONS.md and this slice's session report for the full derivation).

Ported to the Rust core too (`parser.rs::juxtaposed_token`) — same trigger,
same exclusions (plus one Rust-only exclusion: an identifier immediately
followed by `=`, since this grammar's `toplevel() ** nl1()` / `shape_stmt() **
nl1()` repetitions stop silently on a missing-newline run-on where the RD
reference's logical-line rule structurally can't reach this check at all).
Byte-identical on both front ends, gated by the new
`grammar_freeze/juxtaposition_parity.py` (also run it manually: `PYTHONPATH=.
AITNA_RUST_BIN=rust/target/debug/aitna python3 -m
grammar_freeze.juxtaposition_parity`).

**Addendum (2026-07-31, same day, same function):** the deleted
`_compound_arg_error` had a SECOND branch the widening above dropped — a
non-callable value (a parenthesised arithmetic expr, a vector/list literal, a
bare number) followed by a GLUED `(`/`[`, e.g. `scale((0.5/2)(1,2,3))` or
`cube((1,2,3)(4))`. Restored as its OWN rule and message (kept separate from
the widened rule above on purpose — "give it its own branch, do not merge
into one string"): "a value can't take an argument list — arguments belong in
the head's own parentheses, `head(a, b)`." Head-agnostic in the SAME sense as
the main rule, just keyed on a different fact — the CALLABILITY of what
precedes (`_CALLABLE_NODE = (Name, Call, FieldAcc, At)`), not on the absence
of a `(`; no per-head table, no lookback, either way.

Measured before touching Rust: this grammar's `call_op()` fires after ANY
atom (not gated by shape the way the RD reference's `parse_postfix`
restricts its glued-call continuation to `Name`/`FieldAcc`/`Subscript`), so
`(0.5/2)(1,2,3)` was a SUCCESSFUL Rust parse — `Call{head: Bin("/",...), ...}`
— an AST the reference's `A.Call` (a plain name string) cannot even
represent, with the checker emitting zero diagnostics for it either. Fixed
with a post-parse AST walk (`find_applied_value`) that rejects any `Call`
whose head isn't callable-shaped, since the grammar can't gate this at
parse time without threading the head's semantic shape through the rule
(no `&{ bool }` semantic-predicate primitive in this `peg` version). The
sibling glued-BRACKET case (`cube((0.5/2)[1,2])`) IS a genuine grammar
failure on both sides already (a top-level comma inside `[...]` never
matches `subscript_op()`'s single `expr()`), so it is caught the same way as
the main rule (`applied_value_bracket_token`), scanning backward from the
failing comma for the bracket it belongs to. One documented, narrow
Rust-only divergence: `cube(1)[1,2]` (a `Call` head, not a bare value) also
gets this message in Rust, where the reference's `_CALLABLE_NODE` exclusion
leaves it for the pre-existing `_end_stmt` message instead — the token stream
alone can't distinguish a Call's closing `)` from a grouped expression's, and
no corpus/fuzzer/negative exercises this combination.

Also measured, reported rather than fixed (pre-existing on BOTH front ends,
predates this slice): a CHAINED glued call on an already-built call/subscript
(`cube(1)(2)`, `x[0](1)`) is accepted SILENTLY by Rust (`parsed: true`, zero
diagnostics) and by the reference's own `_CALLABLE_NODE`/`parse_postfix`
restriction differently — `x[0](1)` parses in both (Subscript is in the
reference's glued-call-continuation allow-list); `cube(1)(2)` parses
silently in Rust but is REJECTED by the reference (with its own unrelated
`_end_stmt` message, since a `Call` cannot itself continue a glued call
there). The formal EBNF's `postfix_op*` doesn't forbid a repeated
`call_args`, so per the grammar text chained calls are legal; neither
implementation actually supports them uniformly. Out of scope here — a
parser-architecture question, not a message-wording one.

All four addendum rows verified byte-identical against the reference via
direct `parser_postfreeze.parse` probes (not `check_text`), plus the legal
constructs that must keep working: `cube(1)`, `(cube(1))` (grouping is
transparent — `(f)(x)` really is just `f(x)`), `mod.steel(1)` (field-access
head), `x[0](1)` (subscript-then-call), `(1,2,3)[0]` (single-index subscript
on a vector literal), and `(cap(at: end) on body) @ center`. Gated alongside
the main rule in `grammar_freeze/juxtaposition_parity.py`
(`APPLIED_VALUE`/`EXCLUSIONS`). Full battery re-run clean: 290/290 corpus,
9/9 negatives, `cargo test -p aitna-core` (617 tests), `cargo clippy
--workspace --all-targets -- -D warnings` (clean), `fuzz_sem 8000` (0
violations).

**Left open, tracked in TECH_DEBT.md's pre/post-freeze-split entry:**
`check_text` (via `parse_any`) still falls back to the pre-freeze parser, so
the reference front end never actually shows an author this message for
either of the two rows above — it accepts them both, `parsed=True, valid=True,
0 diagnostics`, via the pre-freeze grammar's juxtaposition. That gap closes at
S7 (`parse_any`/`parser.py` retirement), not this slice.

## bug: non-finite chart coordinates are silently clamped — with an ORDER-DEPENDENT NaN fate — DONE (2026-07-31)

**Fixed 2026-07-31** (DECISIONS.md "Non-finite chart coordinates refuse loudly at
their MINT point, both front ends"). Measured first, per the TODO's own table: the
bound-first sweep/revolve clamps (`chart.py`'s `at_u`/`rail_at`/`sec_at`/`mer_at`)
DO send NaN to 1.0 (the rail end) and ARE reachable — a 400+-digit literal
silently overflows Python's `float()` to `inf` at parse time (NOT `1e999`; the
lexer has no exponent grammar at all, so that spelling is a parse error, not an
overflow), and `check_text` gives 0 diagnostics for it either way. The
value-first `_clamp01`/`clamp01` propagation is real in isolation but turned out
NOT reachable via any current call path in EITHER language — every call site
feeds it a `hash01`-derived value, and a non-finite seed/count/density never
survives to reach it (`_hash01`'s `int(round(...))` raises first in Python;
Rust's `as i64` cast SATURATES it instead — an unrelated, pre-existing
Python/Rust divergence in float→int conversion, recorded in RESEARCH.md, out of
this fix's scope).

The fix refuses loudly at every MINT point — where a `(u,v)` is first computed
from a user expression, before it ever reaches a chart — rather than inside
`Chart.sample`/`Chart::sample` itself (Rust's `Chart::sample` is infallible, and
threading a `Result` through it would ripple into ~20 call sites, several of which
only ever pass a hard-coded finite `(0.5, 0.5)`). Both languages share one guard
(`_require_finite_uv`/`require_finite_uv`) wired into the same 5 mint points:
`surf @ (u,v)`, `attach … at:(u,v)`, a mark's `@ (u,v)` anchor, the shared
`<grid/linear/ring/radial> on S` / distributed-mark coordinate generator, and the
scatter coordinate generator (also covers `panel`/`fracture`'s chart-free
`dist:voronoi`/`dist:poisson`). Message is byte-identical on both front ends
(confirmed via `ir.compile_ir` vs `aitna compile --json` on live probes). Once
non-finite values cannot reach them, `chart.rs`'s four arc-length clamps became
plain `.clamp(0.0, 1.0)` and the `#[allow(clippy::manual_clamp)]`s came off.

A pre-existing, unrelated gap surfaced (not introduced) by this slice's testing:
`compile_static`'s `attach`/`finish` statement passes are NOT gated by
`ref_eval_skip` the way the per-`part` loop is, so ANY error from them (this
fix's message, or e.g. the pre-existing "not ported" attach-distribution message)
is fatal for the whole shape there, where the Python reference always grants a
graceful per-statement skip — flagged in DECISIONS.md, not fixed (a
`compile_static` architecture question, not a chart-coordinate one).

## bug: `map (faces s)`'s element type inherits `Closed` from the parent shell — DONE (2026-07-28)

**Fixed 2026-07-28.** The minting site was narrower than the title suggested: the
closure element type came from `checker.py`'s `_inf_Closure`, which typed an
ANNOTATED param (`f: Surface`) purely via `ann_type` — the OPTIMISTIC full
capability row an annotation erases to (meant so a capability-*requiring* check,
like `faces`'s need for `Faces`, doesn't false-positive on an erased row). `Closed`
rode along in that row for every `: Surface` annotation, everywhere — but `Closed`
gates the OTHER way (its *presence* is itself the refusal), so the same optimism
that protects other checks became a false E-CAP here. The fix does **not** touch
`ann_type` (that would leak the drop to every `: Surface`/`: Path` annotation in
the language — fn params, other combinators' closures — a real blast-radius risk
flagged before editing). Instead, `checker.py` gained `_map_faces_edges_elem`:
when a `map`'s source positional resolves (through one let/surface hop, `_check_
mount`'s convention) to a bare `faces X`/`edges X` call — the provenance form
`faces … from X` excluded, it already types Closed-free — the closure's param 0
is bound to the REAL per-element type those builtins already compute (no
`Closed`, `Planar`/`Incident` as warranted), via a small id-keyed override dict
(`_closure_elem_override`) consulted only inside `_inf_Closure`. Confirms the
runtime was correct as suspected: `_map_elements`/`_faces_count` (evaluator.py)
already mint one single-face node per face; this was checker-only.

**Rust needed no change.** `sem.rs`'s `infer_closure` never consulted a closure
param's annotation at all (bound every param to `Any` unconditionally) — so it
never inherited `Closed` and already agreed with the fixed Python behavior on
both sides (confirmed directly: before this fix, Python and Rust *disagreed* on
the badges repro — Python E-CAP, Rust clean — a live `diag_surface` gap the fix
closes). Rust unit tests were still added (`sem.rs` `map_faces_closure_element_
is_not_closed`) to pin the agreement so a future annotation-aware `infer_closure`
can't silently regress it.

**Surprising-but-correct finding** (see RESEARCH.md): the same optimistic-`Closed`
annotation row meant `fill` on a single `map (edges s)` edge — genuinely open,
never Closed — used to silently (wrongly) validate; it now correctly E-CAPs. No
corpus asset or repo test exercised this path, so nothing changed verdict.

**Still open, unrelated:** `emboss`/`engrave`/`finish` accepting a Group of marks
— the other half of `map … of { … mark … }` — is the `PATH_LAYOUT_AND_FRIEZE_
PLAN.md` F-e design question, untouched by this slice.

## bug: `mirror normal:(…)` is NOT a reflection off the cardinal axes — DONE (2026-07-28)

**Householder fix LANDED 2026-07-28.** `mirror normal:(v)` now builds the true
reflection `I − 2n̂n̂ᵀ` for any plane orientation (det −1 — the §3.2.1
pseudovector hinge law fires; the old diagonal-scale spelling emitted a det +1
rotation for oblique normals), and the new `mirror at:(p)` (a POINT on the
mirror plane, valid with `axis:` and `normal:`) conjugates it: `T(p)·H·T(−p)`.
Both front ends share one implementation per side (`_mirror_mat` /
`Env::mirror_mat`; the Rust instance tier `compile::mirror_stamps` delegates —
it also gained `normal:` in the same change). The interim guards are removed; a
ZERO normal still refuses loudly. The CARDINAL fast path (axis / single
non-zero component → the exact diagonal matrices) is kept as a wire-byte
contract — a naive Householder on a cardinal n̂ writes −0.0 off-diagonals,
which is observable in the IR wire (see DECISIONS.md). Both planted tests
promoted (`test_mirror_oblique_householder` to plain ok();
`mirror_oblique_normal_is_a_true_reflection` un-ignored), rig-correctness +
`at:` tests added on both sides, and the `oblique_mirror_probe` corpus fixture
pins the oblique + offset stamps byte-exact (ir_equiv 351→353, additive).

Still open (deliberately): the plane-VALUE spelling (`mirror (plane …)`) —
`agent-plans/2026-07-26-path-layout-and-frieze.md` B-4/B-b owns that design question.

## bug: bare `grid` SILENTLY DROPS the z of `gap:` — and the corpus never tests a 3-tuple gap

**Decision 1 DONE (2026-07-28).** A bare `grid`'s literal 3+-tuple `gap:` is now
refused with `E-ARG` ("a bare `grid` is a 2-D lattice — a 3-tuple `gap:` has no
third axis to price; give `gap:(gx, gy)`") — checker (`checker.py` `_inf_Call`,
gated on `h == "grid"` with no `on` host) + evaluator runtime backstop for a
non-literal gap (`evaluator.py::_frames_for` grid branch) + the Rust port
(`sem.rs::infer_call`, `compile.rs::grid_gap`). Contract is ARITY, not VALUE — a
3-tuple is refused even when z is `0` (the cheatsheet's own advertised example).
A 2-tuple stays valid; a **scalar gap is honoured** (broadcasts to `(g, g, 0)` in
`_frames_for` already, explicitly, NOT via the general `_v3` scalar-broadcast —
so it was never actually truncating; no evaluator change needed there). A
non-literal (variable) gap is checker-silent by design; the evaluator backstop
carries the same arity-not-value contract at runtime. Scope fence held: only
`grid` changed; `ring`/`radial`/`linear` (`offset:` is legitimately 3-D) are
untouched, and the CHARTED `grid … on S` mode (`_chart_layout`/`chart_layout_grid`,
which ALSO silently slices a 3-tuple via `_split2`/`(su, sv)`) was deliberately
NOT touched by this slice — same defect, but out of scope; folds into decision 2.
FORWARD-COMPAT is recorded as a comment at both refusal sites and in
`agent-plans/2026-07-26-path-layout-and-frieze.md` C.3: once `layers:` lands, this becomes
CONDITIONAL (2-tuple without `layers:`, 3-tuple with) — never delete outright.

Corpus sweep (2026-07-28): no `*.aitna` corpus asset uses a 3-tuple grid gap
(confirmed by grep — matches the original finding). But TWO of the repo's own
Python test fixtures DID, and both were silently wrong the same way: the checker
suite's `POS["uniform_group_distributes"]` used `grid rows:3 cols:3 gap:(1,1,0)`
(fixed to the 2-tuple `(1,1)` — the test is about Uniform-group distribution, not
gap shape, so the 3-tuple was incidental) and `fuzz.py`'s
`gen_degenerate_instancing` emitted `grid … gap:(0,0,0)` for its W-ZFIGHT
adversarial case (fixed to `(0,0)` — z was never meaningful there either). Neither
is a corpus asset (so the original "not one corpus asset" claim still holds
narrowly), but both are further evidence for decision 2: the arg-shape hole was
wide enough to hide inside the test suite itself, not just authored assets.

Decision 2 (below) is DONE for the cells surveyed (2026-07-28) — general
arg-shape coverage sweep, with two cells escalated, BOTH now DONE (2026-07-29,
see the escalated bullets below and DECISIONS.md): bare grid/linear `at:`/
`spread:` being total no-ops, and the general `_v3` n>3-tuple truncation
(closed by the "Strict vector arity" slice, which also covers `scatter
scale:`'s identical truncation).

`grid rows:2 cols:2 gap:(0.3, 0.3, 0.9) of { cube 0.05 }` checks **VALID with no
diagnostics** and builds a FLAT 2×2 at z=0. Measured 2026-07-26 (IR translations:
`(±0.15, ±0.15, 0.0)` — the `0.9` vanishes).

Mechanism: `_frames_for` coerces the gap with `_v3` (`evaluator.py:2673`) and then
`_frames_grid` slices it to two components (`evaluator.py:2367-2368`,
`gx, gy = (…)[:2]`). `COMBINATOR_PARAMS["grid"]` (`vocab.py:246`) validates the
NAME `gap`, never the value's arity, and `PRIM_PARAMS`-style arity checking doesn't
reach combinator tuple args.

**`gap:` is load-bearing, so this is not a cosmetic dropped arg.** `gap:` IS the
metric-pitch mechanism: a chart-free `grid rows:2 cols:2 of { cube 0.05 }` does not
say where the row and column lines *are*. A grid gets its metric exactly two ways —
from a **charted host** (or a sub-patch, which supplies the extent the layout
divides) or from an **explicit `gap:`** between frame positions. So the defect is in
the pitch mechanism on its own terms. It is NOT the same question as a third grid
axis: a `rows`×`cols` lattice has no third axis for a z pitch to price, so a
3-tuple should be **refused loudly** today. (If a `layers:` axis later lands — see
`agent-plans/2026-07-26-path-layout-and-frieze.md` Part C.3 — the z slot acquires a meaning it does
not have now. That is a separate feature and must not be a prerequisite for fixing
this.)

**How it got missed — a corpus arg-combination hole, and it is systemic.** The
cheatsheet's own combinator table advertised the 3-tuple form
(`aitna_cheatsheet.md:345`: `grid rows:4 cols:3 gap:(2,2,0) of { tile }` — FIXED
2026-07-28 to the 2-tuple form as part of decision 1) and **not one corpus asset
passes a 3-tuple `gap`** — every use is a 2-tuple (swept `eval/programs/*.aitna` +
`assets/`, 2026-07-26). Even the advertised example would not have caught it: its
z is `0`. So the gate battery covers the arg *names* thoroughly and the arg
*shapes* thinly.

Two decisions, then the work:
1. **DONE (2026-07-28) — refuse the 3-tuple** with `E-ARG` ("a bare `grid` is a
   2-D lattice — a 3-tuple `gap` has no third axis to price"). Cheap, correct
   now, and forecloses nothing. See the status paragraph above.
2. **Widen the arg-shape coverage generally — DONE for the cells surveyed
   (2026-07-28), two cells ESCALATED (below).** This class — a named arg
   accepted with the wrong arity and silently truncated — is the same family
   as the `panel 0.2` positional drop and the `sector`/`halfspace`
   named-vs-positional drift recorded in `vocab.py:145-152`/`251-260` —
   already fixed (checker `PIPE_OP_PARAMS`/named `PRIM_PARAMS` validation);
   confirmed still fixed, no new action there.

   **Surveyed:** every `COMBINATOR_PARAMS`/`PIPE_OP_PARAMS` arg (`vocab.py`),
   bare AND charted mode, through both `checker.check_text` and the evaluator.
   `PRIM_PARAMS` vector args (`cube size:`, `box min:/max:`) and `scatter`'s
   `scale:` were probed too but are OUT OF the declared table-driven scope
   (not in `COMBINATOR_PARAMS`/`PIPE_OP_PARAMS`) — see ESCALATED below.

   **Fixed (checker E-ARG literal + evaluator runtime backstop + Rust
   `sem.rs`/`compile.rs` port, mirroring the bare-grid pattern):**
   - Charted `at:` (grid/linear/ring/radial `… on S`) — a chart is
     INTRINSICALLY 2-D (χ:[0,1]²→Frame), so this refusal is UNCONDITIONAL
     (not the bare-grid gap's `layers:` forward-compat carve-out). A literal
     3+-tuple used to be silently sliced to `(u,v)` by `_chart_layout`.
   - Charted `grid`'s `gap:`/`spread:` — the CHARTED sibling of decision 1's
     bare-grid fix, deliberately left out of that slice (RESEARCH.md). Same
     UNCONDITIONAL 2-D-domain reasoning; `_split2` used to read only the
     first two of any-length input.
   - Charted `linear`'s `offset:`/`gap:`/`spread:` — TWO invalid shapes
     refused: a 3+-tuple (no axis for the extra component), and a nested
     `(u_spec, v_spec)` (grid's dual-axis spelling — `linear` has no second
     axis; `at:(u, v)` is the documented way to anchor the row off-centre on
     v instead). (AF-499 REVERSED the next sentence: a flat vector is `E-ARG`.)
     A flat 2-tuple `(lo, hi)` is HONOURED, newly correctly — it
     IS the range spelling (`lo..hi` evaluates to the identical plain
     2-tuple), and `_split2(o)[0]` previously kept only `lo`, silently
     dropping `hi` (a genuine behavior FIX, not just a new refusal).
   - `inset`'s `size:` — frames a 2-D rect `(w, h)` on the mounted face; a
     3-tuple has no third axis either. (Checker-only: `inset`'s own geometry
     build is UNPORTED to Rust entirely — a pre-existing, unrelated gap — so
     there is no Rust runtime backstop site to port yet.)

   **Corpus fallout, both fixed in the same slice:**
   - `aitna/eval/programs/gauges.aitna` — `linear … offset:(0.3, 0, 0)` on a
     charted mount (3-tuple, y/z always 0) → rewritten to the scalar
     `offset:0.3`. Geometry-neutral (the old truncation already used only the
     `0.3`).
   - `aitna/eval/programs/vent_collar_v3.aitna` (`bolt_ring`/`fin_ring`) and
     `inner_track_ring.aitna` (`guide_pads`) used the INVALID nested
     `spread:(u_range, v_range)` spelling this fix now refuses — and their own
     comments state the INTENDED behavior ("v = 0.3 places bolts…", "v = 0.72
     places fins…") that the old code never actually delivered: `v_spec` was
     silently discarded every time, so both rings in `vent_collar_v3` landed
     at the same default `v=0.5`, not their documented heights. Rewritten to
     the documented `at:(u, v)` mechanism (`at:(0.5, 0.3)` / `at:(0.5, 0.72)`
     with bare `linear` for the already-full `0..1` u-fill) — a GEOMETRY
     change for `vent_collar_v3` (bolts/fins now actually separate in height,
     matching the file's own comments), a no-op for `inner_track_ring` (its
     intended v=0.5 already equalled the accidental default). Flagged
     prominently for review: this is more than a cosmetic fixture tweak, it
     changes rendered output of two shipped corpus assets — but it corrects a
     silent bug to its own documented intent using already-valid syntax, not
     a new design call.

   **ESCALATED — left unfixed, real arguments both ways:**
   - **Bare `grid`/`linear`'s `at:`/`spread:` are TOTAL no-ops, not a shape
     problem — DONE (2026-07-29), see DECISIONS.md "Bare `grid`/`linear`'s
     `at:`/`spread:` no-op".** `COMBINATOR_PARAMS` lists `at`/`spread` as
     legal names for `grid`/`linear` (true only for CHARTED mode —
     `_chart_layout` reads them), but the BARE-mode `_frames_for` branches for
     `grid`/`linear` never consumed them at all, regardless of what shape was
     written. Ratified (Alex): `at:` is HONOURED as a full 3-axis world-space
     recentre translate (matching bare `ring`/`radial`'s pre-existing `at:`);
     `spread:` is REFUSED loudly (E-ARG — free space has no bounded [0,1]
     domain to normalize against). Charted `at:`/`spread:` also gained a
     coordinate-space SORT gate both directions (a `Distance`-sorted component
     charted, or a `Ratio`-sorted component bare, is E-SORT) and a new
     improvement-tier lint (I-RATIO) nudging a plain-scalar charted literal
     toward the ratio spelling. Ported to Rust (`sem.rs`, `compile.rs`); en
     route the port also surfaced and fixed a general, pre-existing gap where
     Rust bound every `param`/independent-DOF name to a bare `Scalar`
     regardless of its declared `kind:` (see DECISIONS.md for detail).
   - **The general `_v3` scalar/vector coercion silently truncates ANY
     n>3-component tuple — DONE (2026-07-29), see DECISIONS.md "Strict vector
     arity".** `_v3` (Python) / `Val::v3` (Rust) are now STRICT: a scalar
     broadcasts, an exact 3-tuple passes, any OTHER arity raises a loud
     error. The two call sites the measured corpus basis found legitimately
     receiving a documented 2-tuple (`_chart_layout`'s charted `at:`,
     `_frames_for`'s bare-grid `gap:`) now pad LOCALLY instead of delegating
     — byte-identical, no golden/wire movement. Bare `at:` (grid/linear/
     ring/radial)'s 2-tuple pad-with-0 (the 2026-07-28 slice's own choice,
     immediately above) is SUPERSEDED — now refused, since that padding was
     only ever justified by the fill law this slice removes. A new checker
     literal gate covers `box min:`/`max:`/`cube size:` at the existing
     `_check_prim_arg_sorts` chokepoint (no new gates invented elsewhere —
     the runtime guard covers every other site). The `(x,)` vs scalar wart
     (a 1-tuple silently padding while a bare scalar broadcasts differently)
     dies automatically with strict arity — no separate entry needed. Zero
     corpus assets needed rewriting (measured, both the coordinator's
     281-asset sweep and this slice's own 263-file re-verification post-fix).
   - **`scatter`'s `scale:(lo,hi,…)` has the identical 3+-tuple truncation —
     DONE (2026-07-29), same DECISIONS.md entry.** `scale:` is capped at 2
     components (its documented arity) at all three tiers (evaluator runtime
     backstop, checker literal gate, Rust port) — a 3rd+ component is now a
     loud `E-ARG` instead of a silent drop. Zero corpus usage of a 3+-tuple
     `scale:` (grep-confirmed).

   `fuzz_sem`'s combinator/pipe-op arg-family lever (`_inject_combinator_probe`)
   was widened with four new cases (charted `at:`, charted grid gap/spread,
   charted linear bad-shape, `inset` size) — verified ≥3000×2 style modes,
   0 superset violations, each case measured with real fire counts (~110-130
   per 6000 draws) so the lever has teeth, not just structural presence.

## language: `let` annotations are sort-transparent — declared sorts don't propagate — DONE (2026-07-29)

**BINDING half CLOSED (2026-07-29).** `let x: <numeric-kind> = …` now MINTS the
declared sort onto the bound name in inference, exactly as `param x: <kind>`
does — both front ends (`checker.py::_mint_let_sort`, `sem.rs::mint_let_sort`),
at every real binding site (file-scope, shape-body, closure/fn-body
block-local). The exact repro above now fires: `let d: distance = 0.4` then
`at:(d, 0.5) on s` raises the SAME E-SORT a `param d: distance` raises. TWO
spellings mint — this file's own repro used lowercase `distance` (the
`PARAM_KIND_SORT` keyword, mirroring `param x: distance`), which is a DIFFERENT
table from `ANN_SORT`'s capitalized `Distance`; a capitalized-only reading of
"the same mechanism as param" would have under-shipped the fix, since `param`
has no capitalized spelling to begin with. Measured: ~90% of the corpus's
numeric `let` annotations (784 of 862 lines; 111 of the 120 files that use
either spelling) use the
lowercase spelling — see `agent-plans/2026-07-29-numeric-sorts.md` for the full count. Corpus
verdicts are unmoved (zero E-/W-/I- movement across `oracle`/`diag_surface`/
`gen_sem`/`check_regressions`/`ir_equiv --gate`/`same_source_equiv --strict`) —
no shipped asset currently pipes a numeric `let` into the one gate that reads a
specific kind.

**Enforcement half CLOSED (2026-07-29)**, per the survey `agent-plans/2026-07-29-numeric-sorts.md`
promised. Ratified (DECISIONS.md "Numeric-sort enforcement — kind arithmetic
single-sourced, two new §3.8 slot gates, fn-param lowercase mint", 2026-07-29):
where opsem §3.8 fixes a slot's kind outright, a contradicting kind is E-SORT
(the pre-existing charted `at:`/`spread:` gate, plus two NEW ones this slice —
`gap:` refuses Ratio, the rotation-arg refuses Distance/Length/Ratio); ordinary
binary arithmetic now PROPAGATES a numeric kind (single-sourced through a new
`aitna.units.kind_join`/`units.rs::kind_join`) instead of always collapsing to
`Scalar`, per the opsem "DOF units by sort" algebra; unitless `Scalar` always
coerces silently and an undecidable/opaque kind erases with NO diagnostic of
its own (never guesses). This is a BOUNDED enforcement — the two new gates are
the only slots the spec text fixes a kind for; most of `agent-plans/2026-07-29-numeric-sorts.md`
Part 4's option space (trig fns, prim args, comparisons, `move`'s vector
components, `offset:`, cross-numeric-kind `let`/`fn` conformance) is
DELIBERATELY left unratified/open — see `agent-plans/2026-07-29-numeric-sorts.md`'s own retired
scope for what's still open. (NOT `agent-plans/2026-07-23-sorts-and-recovery.md` — that thread is
PATH sorts, a different topic entirely, despite the name overlap.)

## bug: Rust's DOF-units decider ignores a `let`'s annotation entirely — a real Python/Rust divergence — DONE (2026-07-29)

**Fixed 2026-07-29** (numeric-sort enforcement slice, Phase A1). Found surveying
the let-binding fix above (unrelated to it — this path never touches the
checker's `infer`/scope system). `units.py::dof_expr_kind` (`aitna/units.py:40`)
is a SEPARATE, standalone numeric-kind decider (used only by the slide/travel
W-DOF-UNITS lint and the matching evaluator behavior) that walks a coupled-DOF
expression's AST directly; for a `let`-bound name it reads the let's OWN
annotation first (`m.ann if m.ann in ("ratio", "distance", "length", "angle")
else …`) before falling back to recursing into the RHS. The Rust port turned
out to have TWO copies, not one: `rust/aitna-core/src/units.rs` already ported
`units.py:40` correctly (annotation-first), but `sem.rs` carried its OWN
independent, divergent `dof_expr_kind`/`decide_units`/`const_kind` that never
called into `units.rs` at all — its `Let` arm recursed straight into the RHS,
never inspecting `ann`. Confirmed divergent on the exact repro (`let d:
distance = 0.3` driving a `slide … -> t = d`): Python (and the Rust
EVALUATOR, `compile.rs`, via the correct `units.rs` copy) resolved `d`'s kind
from its annotation cleanly; the Rust CHECKER (`sem.rs`'s stale duplicate)
fell through to `unitless` and raised a bogus W-DOF-UNITS — checker and
evaluator disagreeing on the Rust side despite "single-sourced" being the
whole point.

Fix: deleted `sem.rs`'s duplicate `dof_expr_kind`/`decide_units`/`const_kind`
entirely and routed `check_dof_units` through `crate::units::dof_expr_kind` /
`crate::units::decide_units` directly, mirroring `checker.py`'s own
`_units.dof_expr_kind`/`_units.decide_units` calls. Differential probe
confirmed the fix (pre-fix: Rust W-DOF-UNITS on the repro; post-fix: 0 diags,
matching Python). See DECISIONS.md "Numeric-sort enforcement…" (2026-07-29).

## eval: the anchor-ports/mating blind-eval round was never run

`agent-plans/completed/2026-07-11-anchor-composition.md` shipped build steps 1–6
plus the Phase B spike (creaks 1–3), and its **step 7 — a blind eval round — was
never run**. It is the one item that plan left open, and filing the plan in
`completed/` on 2026-07-31 would have buried it, so it is lifted here.

The brief, as the plan specifies it: a task that naturally decomposes into "bolt
part A onto part B and tune params." The question it answers is whether a cold
author reaches for **define-ports-then-mate** at all, or routes around it — log
discoverability and the names they reach for.

Load-bearing because anchor ports are a *surface* design (`by:`/`to:` spellings,
`E-PORT-DEFAULT`'s steer, the named-instance requirement), and
`DECISIONS.md` "Naming decisions on the language surface are eval-validated
before shipping" makes a cold blind-author probe the ratified validation for
exactly this class — it shipped without one.

Run it per that decision's terms: a weaker model on purpose, reading only the
cheatsheet. The `aitna-eval` skill itself lives outside this repo (private
tooling), so the harness is not runnable from a clean checkout — the brief and
its findings belong here regardless.

## language: first-class `plane` syntax for mirror and friends

Every op that consumes a cut/mirror plane should accept one `plane` spelling —
today the vocabulary is fragmented (surveyed 2026-07-28):

| op | spelling today |
|---|---|
| `halfspace` | BOTH: loose `normal:(n) at:(p)` args AND `halfspace (plane normal:… at:…)` |
| `section` | `plane`/`halfspace` head only: `section solid (plane normal:… at:…)` |
| `mirror` | loose `normal:(n) at:(p)` only (at: landed 2026-07-28 with the Householder fix) |

And the existing "plane value" is a spelling, not a value: `halfspace`/`section`
pattern-match `A.Call head == "plane"` **syntactically at each consumer**
(`evaluator.py:675`, `_call_section` 2340) — you cannot `let p = plane normal:… at:…`
and pass `p`, and a bare `plane s` is something else entirely (a PRIM alias for
`quad`, `vocab.py:186` / `_call_plane`). So the work is two-layered:

1. **Uniform spelling (cheap):** `mirror (plane normal:… at:…)` accepted alongside
   the loose args, same consumer-side pattern-match `halfspace` uses. Closes
   PATH_LAYOUT B-b's mirror half without any new value machinery.
2. **A real Plane value (the design call):** checker sort + evaluator value so a
   plane can be named (`let cutplane = plane …`), reused across `mirror`/`section`/
   `halfspace`, and — the genuinely new power — TRANSPORTED (`|> move`/`rot`
   composes the plane like any frame; a plane is a covector+point pair under
   §3.2.1 laws). Design questions: does the `quad`-alias `plane` collide (bare
   `plane 1` vs `plane normal:…` — disambiguate by named args, or rename one);
   which selector contexts join (`planar on s normal:` and `faces/edges normal:`
   are direction predicates, arguably NOT planes — decide the boundary); and the
   future frieze/glide generators (PATH_LAYOUT Part B) will want the same value.

Layer 1 is safe standalone; layer 2 should be one deliberate slice (spec + checker
+ both evaluators + corpus probe) and coordinates with PATH_LAYOUT B-b — update
that entry when either layer lands.

## language: the 1-D placement domain + frieze symmetry — see agent-plans/2026-07-26-path-layout-and-frieze.md

A path as a placement domain (`linear count:12 along seam of { rivet }`), symmetry
generators on the layout (`glide:`/`mirror:`/`turn:` → the frieze groups), and
`S @ <chart-path>` to reach the 2-D texturing case. Design SKETCH with live open
questions, sequenced in `agent-plans/2026-07-26-path-layout-and-frieze.md`; nothing ratified. Part A
discharges an existing spec promise (`aitna_language_brief_v2_3.md:1514` specifies
`place (along p count:n)`, unimplemented). Not a blocker for anything.

## Q1 flat vector args, general fix — see TECH_DEBT

`point(x, y, z)` now coerces (2026-07-24); `move`/`scale`/`cube`/… still require the
tuple. The general fix is SEQUENCED in TECH_DEBT "Q1 flat vector args are only
half-implemented": (1) helper extraction (table-driven arity/sort, post-S3), (2) the
accept-flat-everywhere capability (own PR, corpus-neutral so no S4 dependency),
(3) optional corpus reflow (fold into S4 or skip + amend spec). No forcing function.

## fuzz_sem ledger burndown — DONE (2026-07-21)

RESOLVED per Alex's call: `fuzz_sem` is now a strict-SUPERSET gate
(`python_codes ⊆ rust_codes`, styles OFF and ON), the `UNPORTED_CODES` /
`UNPORTED_HARD` ledger is DELETED, and the audit fixed every genuine port gap
(relief charted-mark E-SORT, joint `on`-clause E-NAME, fn-param annotated-sort
binding, joint/DOF binding order) so Rust is a true superset with zero
Python-only codes. The style tier is opt-in through `sem::check_styled` /
`check_in_with_styles`, `aitna check --styles`, and wasm `check(src, styles)`.
`rust-more-exhaustive` is ratified (DECISIONS.md); the two parser-precedence
emitter fixes are in `RESEARCH.md`. Nothing left to burn down.

## checker: statically-constant domain error → a loud diagnostic (not a silent skip)

**Today.** The rest-environment scalar folder (`_scalar_folder`, checker.py 2352;
Rust `scalar_fold` + `math1_eval`/`math2_eval` in `rust/aitna-core/src/sem.rs`)
maps a math-fn domain error to `None`: `sqrt(-1)`, `asin(2)`, `acos(2)`, `mod(x, 0)`,
`x / 0`. In Python it's a caught `ValueError`/`ZeroDivisionError`; in Rust the native
op yields `NaN`/we guard the divisor, both mapped to `None`. `None` means "the
folder can't reduce this to a real literal → skip." That is CORRECT and must stay:
the folder is best-effort and silent by contract, so no lint fires on a value it
can't compute.

**The gap.** When the arguments are **statically constant** — a literal `sqrt(-1)`
or `mod(2, 0)` written directly in source — the program provably evaluates a
real-valued math fn outside its domain. That's an authoring error the checker could
flag LOUDLY (a new `E-DOMAIN`-style diagnostic) instead of silently folding to
`None`. It is NOT a request for complex numbers — Aitna is real-valued geometry;
the point is to catch the mistake at check time rather than let it surface as a
build-time `NaN`/crash.

**Why deferred, not now.** It's a *new* diagnostic (its own row + corpus footprint +
boundary/unit fixtures + the Python↔Rust oracle regen), orthogonal to the folder
port. Keep the current `NaN → None` fold behavior; add the diagnostic as a separate
slice.

**Design notes when picking it up.**
- Fire only when every argument folds to a constant (reuse the folder), so a
  runtime-varying `sqrt(param)` stays silent — the checker can't know the param's
  value, and clamping/handling is the backend's job.
- Cover: `sqrt`/`asin`/`acos` domain, `mod(_, 0)`, `_ / 0` in a constant context.
- Decide placement: a dedicated pass, or fold the check into wherever constant
  math expressions are already validated. It must NOT live inside `_scalar_folder`
  itself — that stays silent/best-effort.
- Then the folder's `None`-on-domain-error becomes unreachable for constant args
  (they error first) and remains the right answer for non-constant ones.

## language: eval `deg`-as-constant and/or a degree literal for angle ergonomics (LOW)

**Today.** `deg` is a MATH1 function = `math.radians` (`deg(90)` → radians). It
reads as a unit tag ("90 degrees") and the corpus/naming-evals confirm agents use
it correctly, so this is NOT a bug and NOT urgent. Do NOT rename to `rad()` — the
internal unit is already radians, so `rad(90)` would mean "90 radians" = identity =
useless.

**Idea to test later.** Two additive ergonomics options, worth a small eval to see
which reads best to authoring agents before committing:
- **`deg` as a CONSTANT** `π/180`, so `90 * deg` reads as "90 degree-units,"
  composes with any arithmetic, and has no function-direction ambiguity. Could
  coexist with the `deg(...)` call form during a transition.
- **a degree literal** — `90°` (unicode-forward, fits the √/ϖ/ℯ house style) and/or
  an ASCII twin (`90deg`), lexed like the `20%` ratio literal.

**How to evaluate.** Run a naming/discoverability eval (weaker model, per the eval
convention) authoring angle-heavy assets under each spelling; pick by which one
agents reach for and get right cold. Keep whichever wins additive — don't remove
`deg(...)` without a corpus migration.

**Why low priority.** Pure ergonomics; the current `deg()` is correct and
understood. No correctness or port impact.

## rust: port the top-level / `run` rows (outside `check_shape`) — DONE (audited 2026-07-21)

Audit outcome: the top-level `run` dispatch was **already ported** — order-independence
pre-bind, `_reserved_bind`, `_walk_range_chains`, import resolution + recursion +
export-surface/rig-manifest recording, and the ShapeDef/FnStmt/LetStmt/ImportStmt
arms all had parity. Two reference rows in `run`'s dispatch were NOT genuine gaps:

- **Bare top-level `ExprStmt` (`check_bare` + `infer`)** — a deliberate frozen-grammar
  REJECT, not a port gap. `grammar_peg.py`'s `p_toplevel` accepts only
  import/fn/let/shape/`NAME=expr`; a naked top-level expression parses to a located
  `E-PARSE`, matching the Rust parser. The pre-freeze Python reference parser still
  accepts it as an `ExprStmt` (an outlier the freeze dropped). Do NOT port it. Pinned
  by an oracle NEGATIVE (`bare top-level expr`) and documented in `RESEARCH.md`.

- **fn bound-as-value carried `Any` instead of `ann_type(ret)`** — the one real gap
  (reachable but corpus-invisible: a fn referenced by NAME, not called). Fixed at all
  three bind sites in `sem.rs` (top-level `run` pre-bind, shape `prebind_member`, and
  the `walk_member` fn re-bind) via a faithful `ann_type` port, so `fn mk(): Solid = …`
  then `let s: Path = mk` is `E-SORT` at both scopes, exactly as the reference reports.
  Pinned by `sem_cases/fn_value_ret_sort_{toplevel,inshape}`.

The reject-path top-level finding (unclassified parse reject) was already closed —
parse rejects emit a located `E-PARSE`; re-verified during this audit.

## test: add a Python↔Rust IMPORT differential to the gate battery — DONE (2026-07-21)

Built `grammar_freeze/import_equiv.py` + the Rust-side subprocess gate
`rust/aitna-cli/tests/import_equiv_gate.rs` (clones `same_source_gate.rs`, skips
when python3/grammar_freeze is unavailable). For EVERY corpus file it compares the
importer-facing SURFACE the Python reference computes against the new
`aitna module-info --json` emit: the TYPED export map (`export_types`, member →
canonical Type) and the drivable authoring signatures (`shape_sigs` = params +
INDEPENDENT joint DOFs of SURVIVING joints). The reference reads the original tree;
the Rust CLI reads a post-freeze twin the harness MATERIALIZES ON THE FLY into a
tempdir (real subdirs preserved so `import "lib/x"` resolves) — it does NOT depend
on `corpus_postfreeze/`. Whole-corpus, one batch subprocess, ~3 s, always-on. An
empty allow-list ledger (à la `fuzz_sem.UNPORTED_CODES`) means a real divergence
turns it red.

It caught THREE real pre-existing divergences on first run, all now fixed in
`sem.rs` (faithful to the reference): (1) `shape_drivable` included COUPLED DOFs
(`-> a = rock`) and non-surviving joints — so an imported/local instance could
drive a coupled DOF where the reference reports E-NAME; (2) member-access easing
presets (`sine.inOut`, `quad.out`) inferred `Any` not `Ease` (`infer_field`
missing the §9 variant view); (3) a non-uniform `scale` did not drop the `Field`
facet. See `RESEARCH.md` (module-info envelope is load-bearing; flattened corpus
twin can't resolve imports) and `DEFERRED.md` (rig-manifest comparison).

~~Housekeeping (NOT part of this task): `corpus_postfreeze/` is stale…~~ **DONE
2026-07-23.** Regenerated (257/257 faithful) — every "AST MISMATCH" row was a
stale twin, not a codemod bug. But regeneration alone did NOT turn the gates
green: `import_check` and `migrate_check` graded the 28 unmigratable
`#`-commented probes as `missing corpus_postfreeze counterpart (run
apply_codemod.py)`, which no amount of regenerating could fix — the codemod
deliberately writes nothing for them. Both now ask
`apply_codemod.out_of_scope()` (the single source of truth) and report those as
out-of-scope rather than missing: **257/257, EXIT 0 for both.** A genuinely
absent counterpart for a migratable file is still fatal.
(`import_equiv` was unaffected throughout — it materializes its own twin.)

## geometry (charted markings §9): topology and cone-development layers

Two of the not-yet-built charted-markings sub-features are plain implementation
work (no external blocker):
- **topology layer** — `closed` / `stroke` / nonzero `fill` (needs a 2-D offsetter).
- **cone sector-development** and doubly-curved decals.
(The third, `text`, is BLOCKED on a font backend — see DEFERRED.md.)

## visual: GPU/EEVEE confirmation pass for the travelling-trace glow

The edge-swept travelling-emissive trace (`flow:`/`flow_width:`) is verified
STRUCTURALLY only (node graph + keyframes). EEVEE hangs on this box's software GL,
so the actual glow/scroll needs a GPU/EEVEE pass to visually confirm. Same
constraint applies to any emission-strength visual check.

## example: rewrite the telescoping mast with `fn` — DONE (2026-07-22)

Both files rewritten (`telescoping_mast.aitna` and `_v2`), corpus + AST fixtures
regenerated for those two slugs only. `fn tube(outer_radius, thickness, length,
base_z)` states the segment body once; `fn stroke(length)` and `fn rail_from(base_z,
length)` remove the five `inner_radius_*` and five `stroke_*` lets. The five explicit
`joint … on …` rows STAY — joint chaining is that example's lesson.

Verified a pure refactor: evaluated parts + joints are structurally identical
before/after at extend = 0 / 0.5 / 1 (canonical geo dump with Mat4 expanded and
`_prov` spans dropped). `_v2` goes from 1 I-FN to zero diagnostics; v1 keeps its 10
I-CARRY + 10 I-MOUNT (it is the deliberately-naive wiring — those lints are the point)
and loses only I-FN. The two files still differ ONLY in the joint block.

Follow-up left open: **`fn` param names collide with conventional argument labels.**
`fn tube(outer: …)` trips `I-LABEL-NAME`, so the param is `outer_radius`. Fine here,
but the rule was written for `let` bindings and may be over-eager on `fn` params,
where a label-like name is often exactly right.

**`chain` does NOT fit this asset** — checked, because it looks like it should. It
gets two of the three things right: copies stack along +Z, and copy *i*'s root joint
auto-rides copy *i−1*'s leaf, which is exactly the five hand-written
`joint raise_i on raise_{i-1}` rows. It fails on the other two:
- **the bind pose is inverted.** `chain` seats each copy's base on the previous
  copy's measured TOP (`acc_z += (zmax - zmin) + gap`, evaluator ~3214). A telescope
  at rest is NESTED, not stacked. A negative `gap:` would overlap them, but `gap` is
  one constant while this mast's overlap is `segment_length_i * (1 - reveal_fraction)`
  — proportional to each segment's own tapering length. A single gap cannot say that.
- **the taper is inexpressible from the index.** `chain`'s closure binds only `i`, so
  a geometric taper needs `taper_ratio^i` — and there is no power operator and no
  `pow` in `MATH1`/`MATH2` (`sqrt` is the only relative). A linear taper
  (`r0 - i*step`) would work, but the example's stated lesson is "every segment is
  this FRACTION of the one below", so switching to linear to fit the tool is the
  tail wagging the dog.

So: `fn` for the segment body, and keep the explicit joint rows. If `chain` should
one day cover telescopes, the two asks it implies are a per-copy `gap` (an expression
in `i`, not a constant) and a power operator.

**Motivation, for the record.** The longhand version read as *the idiom* — it is the
reference an author is pointed at for a multi-stage mechanism, and Reroute's
wall-pusher got five hand-copied stage bodies because of it.

**Regen mechanics — do NOT just run `gen_conformance.py`.** It clears the whole
corpus directory before writing, which deletes the `*_EXPECT` files it does not
produce, and sweeps in every unrelated fixture that has drifted since the last regen
(65 files when this was done). See RESEARCH.md § Build & Environment for the
single-fixture recipe used here.

## checker: `I-FN` — structural duplication (I-LET only sees TEXTUAL duplication)

**Today.** `I-LET` (`_collect_dups`, checker.py ~1324/1740) hashes each sub-expression
to an EXACT rendered signature (`_exact_sig`) and reports a signature that recurs
≥2× with `len(sig) >= 16`. Because the signature includes every numeric literal, two
stage bodies that differ in one constant never collide — and because the floor is on
the SIGNATURE STRING, whether a repeat is reported depends on how long it renders,
not on how much repeating it. Measured on a probe of five telescope stages plus two
unrelated parts sharing one transform:

```
5x  len= 14  below floor  extrude(0.15|)
5x  len= 15  below floor  rotx((pi/2.0)|)
2x  len= 22  FIRES        move((0.0,0.0,0.038)|)
```

So the 5× repeats are silent (one of them by a single character) while a 2×
coincidence between unrelated assemblies fires. That is backwards on both axes.

**The gap.** Nothing sees a repeated part BODY that varies in a few constants.

**Built on `I-ARRAY`, not on `I-LET` — PROTOTYPE LANDED IN PYTHON, NOT YET PORTED.**
`suggest_structure` (checker.py ~1283) already groups PARTS by
`_exact_sig(_strip_move(st.expr))` — part-level iteration with the outer placement
transform normalized away, firing `I-ARRAY` at ≥3 members and `I-MIRROR` at 2. `I-FN`
re-groups the same stripped bodies through `_sig(expr, lits)`, the HOLE signature:
numeric literals *and leaf names* render as `#`, values collected in render order.
Both erasures are needed — the pusher writes its stage constants inline, the mast
binds them to per-stage `let`s, and only holing names catches the latter. `on`/`from`
clause hosts stay exact (`planar on base` ≠ `planar on rotor`).

**The gates, and the evidence for each.** A first cut (literals only, "body has ≥2
pipe stages") fired 8× across the corpus with **1** true positive: `box`/`cube`
assemblies dominate, and a loader arm's boom/forearm/palm/finger are not one law
written four times. Three gates fixed it:

- **an indexed series** — the part names share a prefix and all remainders are digits
  (`segment_0..4`, `pusher_ram_s2..4`). This is the author declaring "these are one
  thing, numbered", and it is what separates a telescope from an arm. Removing this
  gate alone takes the corpus from 3 firings to 18.
- **≥2 call nodes in the body** — `fn tier(w,d,h) = cube (w,d,h)` factors nothing,
  so `stepped_pylon`'s six differently-sized cubes are correctly silent. (Counting
  *calls*, not parens: `cube ((#,#,#))` has two parens but one call.)
- **the body must not already call one of this shape's `fn`s** — `nautilus_ornament`
  calls `fn chamber(...)` eight times, which IS the advice; nagging there is wrong.

Plus the inherited ones: ≥3 members, at least one hole varying, and skip when ≥3
members are authored identically (that is `I-ARRAY`'s case, not this one).

**Measured result: 502 corpus files scanned → 3 firings, all true positives** —
`telescoping_mast`, `telescoping_mast_v2`, and Reroute's `pusher`. Nothing else in
the corpus trips it.

**Ported to Rust (2026-07-23).** `hole_sig` / `call_heads_of` / `common_prefix` +
the rule in `sem::suggest_structure`, with six unit tests covering the positive and
each gate, plus a byte-for-byte message-parity assertion. Verified differentially:
every gate fixture and all 248 parseable corpus files agree between the two front
ends on I-FN presence and message.

**Known limits, carried deliberately.**
- Only shape-scope `fn`s are consulted for the "already factored" gate; a FILE-scope
  `fn` called from a part body would not suppress it.
- An fn candidate whose parts are NOT named as a series is invisible. That is the
  loosening axis if it proves too tight in practice.
- Nothing in the ASSET corpus fires I-FN (the two masts were the only files that
  tripped it, and they have been rewritten), and I-rows sit outside the frozen
  `gen_sem.py` sets. Parity is therefore held by `grammar_freeze/regressions/`:
  `i_fn.aitna` (fires) and `i_fn_already_fn.aitna` (the strongest gate — a body that
  already calls a `fn` — must stay clean), whose golden records BOTH sides and whose
  gate asserts `py == rust` per fixture. That is the net the port gap fell through
  the first time; it would have caught it on the first run.

**Also worth doing at the same time:** `I-LET`'s `len(sig) >= 16` floor is a proxy for
"substantial" and misfires both ways. Either raise it for matches that span two
different `part`s, or require a short signature to recur WITHIN one part before
reporting.

**Why this matters beyond tidiness.** Every false positive costs disproportionately:
zero-diagnostics is an achievable target authors drive toward, and a rule that nags
about an accident while staying silent on the real duplication teaches them to
scroll past the improve tier.

## tests: a fixture for EVERY diagnostic code, and gate every code Python↔Rust

**Trigger for writing this down (2026-07-23):** `I-FN` shipped Python-only and
nothing caught it. The net for exactly that class of bug — `grammar_freeze/
regressions/`, whose gate asserts `py == rust` per fixture — existed the whole time;
the code simply had no fixture in it. Coverage is currently a matter of whoever
remembered, not a gate, so it will decay again.

### Where coverage actually stands (measured 2026-07-23)

Codes counted by scanning `self.err("X-…")` in `checker.py` plus `"code": "X-…"` in
`bpy/realize.py` + `bpy/render.py`; fixtures by scanning `run_tests.py`, the Blender
suites (`bpy/test_geo.py`, `fuzz_build.py`, `test_eval.py`), and
`regressions/REGRESSIONS_EXPECT`.

| tier | codes | has a fixture | py↔rust gated |
|---|---|---|---|
| `E-` error | 26 | 26 | 4 |
| `W-` warn | 19 | 19 | 0 |
| `I-` improve | 20 | 20 | 13 |
| `N-` notice | 4 | 4 | 3 |
| `S-` style | 8 | 8 | 0 |
| `B-` build/geometry | 14 | 11 | 0 |

Four separate gaps hide behind those columns:

1. **Convergence, not existence.** 88/91 codes have *a* fixture, but only 20 of the
   77 non-`B-` codes are gated Python↔Rust. The other 57 are exercised on ONE front
   end. Corpus-scale parity covers a little of the rest (`SEM_EXPECT` for the four
   E-codes, `W_EXPECT` for W-codes) — but `sem_parity.rs` filters W to the codes Rust
   has ALREADY ported, so a W-code the port lacks is excluded rather than flagged.
   That is the same shape of hole `I-FN` fell through.
2. **The style tier is switched off in the harness.** Eight `s_*.aitna` fixtures
   already exist in `regressions/`, and every one records ZERO S-codes
   (`s_bevel | py= | rust=`): `check_text` defaults styles off and the Rust CLI is
   invoked without `--styles`, so the tier the fixtures were written for never runs.
   They currently pin only incidental codes.
3. **Positives without negatives.** 77 codes have a fires-case; only 18 have a
   must-NOT-fire case. A rule with no negative case is one refactor away from
   becoming unconditional without any test noticing.
4. **Per-CODE coverage is not per-SITE coverage — the finer, harder gap.** The
   plan above ("a fixture for every diagnostic *code*") is necessary but NOT
   sufficient. A single code is emitted from MANY distinct call sites: `E-SORT`
   fires from ~20 `self.err("E-SORT")` sites in `checker.py` (arg-sort, let
   annotation, boolean/arith operands, mount host, fn-value return, …). Once ANY
   one has a fixture, the per-code gate is green — so a port gap at a DIFFERENT
   site sails through. **Concrete instance (2026-07-24):** the mount-host E-SORT
   (`<layout> on <non-Surface>`, `_check_mount`) was entirely unported to
   `sem.rs`; `E-SORT` already had 10 `sem_cases` fixtures, so no per-code check
   would ever have flagged it. Found only by isolating `grid on cube` by hand.
   The immediate patch (a `mount_grid_on_solid` boundary fixture) landed with the
   fix, but the general lesson is: enumerate by **emission site**, not by code.
   Two ways to make site coverage real, in increasing power:
   - **Static:** a check that every `self.err("CODE")` / `"code": "CODE"` SITE
     (keyed by code + a site tag, not code alone) has at least one fixture —
     stronger than step 5's per-code gate, but needs a site inventory to enforce.
   - **Generative (the durable answer):** make `fuzz_sem` synthesize mis-sorted
     constructs — a mis-typed mount host, a wrong-sort operand, etc. Because it
     asserts `python_codes ⊆ rust_codes`, a Rust-MISSING code at any site is a
     violation the moment the generator reaches that site — no per-site
     enumeration needed. The only approach that catches the NEXT unported site
     automatically.

     **Recon outcome (2026-07-24).** A fuzz recon settled WHERE the lever goes.
     Relaxing the `_sanitize` common-subset rules is NOT enough: the obsolete
     ones (1/4/7) were retired (they widen structural coverage, validated clean
     at N=8000×2) — DONE — but the base generator `fuzz_equiv.gen_program` only
     ever emits call heads from a fixed set (`h0…gen`) and NEVER the mount/layout
     keywords (`grid`/`ring`/`radial`/…), so `<layout> on <non-Surface>` is
     structurally ungeneratable no matter how the sanitizer is relaxed. Proven:
     with `sem.rs` reverted to pre-mount-fix, the stock fuzzer stays green at
     N=2000×2, while a prototype lever surfaces 148 `missing E-SORT`.

     **Lever SHIPPED + mount family CLOSED (2026-07-24).**
     `fuzz_sem._inject_mount_probe` appends one deliberately mis-sorted mount
     `part` to each program's shape body POST-`_sanitize` (so rule 5 keeps the `on`
     clause), rotating through all four `_check_mount` rejection branches: a scalar
     / solid host (host-sort **E-SORT**), and three **E-CAP** hosts — a `∂ solid`
     closed shell, an `annulus`/`sector` holed-flat, and a metric `gap:` on a
     conical/spherical/tubular curved selector. Each branch it reached was unported
     and it caught them in turn (`missing E-CAP`); all four are now in
     `check_mount_host` (E-SORT + closed-shell + holed-flat + metric-curvature,
     checker.py 442/447/460/465), with `sem_cases` fixtures + unit tests, verified
     `diag_surface` 250/0 and the lever GREEN at N=8000×2. The mount-host family is
     now fully differential-covered — the exemplar for the generative approach: a
     construct the base generator can't reach, injected by a targeted lever, closing
     every gap it exposes. Apply the same shape (generate → catch missing → port)
     to the next unfuzzable family.

### Structural exclusions — decide these FIRST, they bound "full"

- **`B-` codes cannot go in `regressions/` at all.** They are build-time geometry
  review; `sem.rs` emits zero `B-` codes by design. Their home is the Blender suites,
  and their py↔rust column is permanently N/A.
- **Parse-level codes may be inexpressible there.** `gen_regressions` aborts unless a
  fixture parses CLEANLY under both front ends, so `E-PARSE`, `E-DELIM`, and possibly
  `E-RANGE-CHAIN` cannot have a fixture by construction. Confirm each, and record the
  exclusion with its reason rather than leaving a silent hole.

### The work, in order

1. **Triage expressibility.** Walk the 57 ungated codes, mark each
   fixture-able / excluded-with-reason. Output is a checklist, not code.
2. **Turn the style tier on in the harness.** Python side already folds `r.styles`
   into the multiset; the Rust CLI needs `--styles`. Decide whether the golden gains
   a styles column or the harness runs a second pass, then confirm the eight existing
   `s_*` fixtures light up.
3. **Add the missing `regressions/` fixtures**, one per code, comment-free
   common-subset syntax per the dual-parse invariant. Worklist by tier:
   - `E-` (25): E-ANIM, E-BIND, E-CALL, E-CAP, E-DELIM, E-DOF, E-FINISH-NOWITH,
     E-IMPORT, E-INSTANCE, E-POLYGON-FLAT, E-PORT-DEFAULT, E-PORT-MISSING,
     E-PORT-PLACED, E-PORT-SUBJECT, E-PORT-VARIANT, E-RANGE-CHAIN, E-REL-AMBIG,
     E-REL-CSG, E-REL-CYCLE, E-REL-OVERRIDE, E-REL-SUBJECT, E-RELIEF-NODEPTH,
     E-RESEAT, E-SHADOW-HEAD, E-UNIT-DIV
   - `W-` (18): W-ANIM-DEAD, W-ANIM-LCM, W-ANIM-MULTI, W-CONST, W-DETACH,
     W-DOF-UNITS, W-EASE, W-FRAMESET-PART, W-NAME-CONST, W-PATH-PART,
     W-RANGE, W-REL-OPAQUE, W-REL-OVERRIDE, W-REL-STAMP,
     W-RESULT-NAME, W-REVOLVE-FLAT, W-EASE-WORD, W-WHERE-REST
   - `I-` (7): I-ANIM-OVER, I-CARRY, I-INERT, I-REVOLVE-BAND, I-RIG, I-TRAVEL-SEG,
     I-UNIFORM
   - `N-` (1): N-RAIL-SURFACE
   - `S-` (8): S-ANNOTATE, S-BEVEL, S-CONSTS, S-MAGIC, S-NAMEDARGS, S-NAMING,
     S-SMOOTH, S-SQRT — blocked on (2).
   Expect this to FIND port gaps; each one is the point of the exercise, not a
   setback. Port what it finds to `sem.rs` as it comes up.
4. **Complete the inline suite.** Add the three codes with no fixture anywhere
   (`W-DETACH`, `W-SEAT` — Blender suites, not `run_tests`), then
   pair every code with a must-not-fire case, closing the 59 fires-only gap.
5. **Make it a gate, or it decays.** A small script that enumerates emitted codes and
   fails when one lacks an inline case, or lacks a `regressions/` fixture and is not
   on the recorded exclusion list. Without this, step 3 is a snapshot; with it, a new
   code cannot land untested.

### A related hole: corpus parity FILTERS to ported codes — W/I tiers CLOSED 2026-07-23

`sem_parity.rs` used to compare the whole corpus against `W_EXPECT` with BOTH sides
projected through `IMPLEMENTED_W`, a hand-maintained list of the 9 W-codes Rust had
ported, and to gate the 20-code I tier with two single-code count files. So a code
outside those lists was not a failure in EITHER direction — the same shape of hole
`I-FN` fell through: green because the code is invisible to the gate, not because the
two front ends agree.

**Done for the W and I tiers.** (`IMPLEMENTED_W` was doubly misleading by the end: all
19 W-codes have live `self.err` sites in `sem.rs`, so the 10 it excluded were not
unported — the list had simply stopped tracking the port it was named for.)
`IMPLEMENTED_W` is deleted and `corpus_matches_w_expect`
compares every `W-` code unfiltered; a new `I_EXPECT` (per-slug `CODE:count`, generated
by `gen_sem.py`) replaced `IMOUNT_EXPECT`/`IUNUSED_EXPECT` and gates the whole I tier
the same way. Cost of the widening was exactly one real divergence — `I-LABEL-NAME`,
where Rust's `ARG_LABELS` had transcribed 28 of the reference's 30 label words, so
`segments`/`cuts` never fired (`cracked_hull_plate`, `millipede_drone`). Measured
before and after with `grammar_freeze/diag_surface.py`, which compares EVERY code,
counted, over every asset with a registered twin and exits non-zero on divergence —
the `import_equiv.py` pattern applied to diagnostics, and now the standing audit.

**Still open — the E tier.** `corpus_matches_sem_expect` compares only the four
`SEM_CODES`, so an over-emission of any other E-code is caught (if at all) by the
hand-written CORPUS-ABSENT cleanliness guards, one per code family. Flip that filter
the same way — `SEM_EXPECT` carrying every `E-` code — and most of those guards
collapse into it. `diag_surface.py` says it is currently green over the whole surface,
so the widening should be a pure test-side change.

**Sequencing note.** (1) and (2) are cheap and unblock the rest. (3) is the bulk and
is parallelisable per tier. (5) should land BEFORE (3) finishes, so the fixtures added
in (3) are what turns the gate green rather than something to be retrofitted.

---

# Harvested from `agent-plans/completed/` (2026-07-31)

Seven design plans moved into `agent-plans/completed/` on 2026-07-31. A full read
of each found open items that no document tracked. Filing a plan as complete had
hidden them. The entries below are those items. Each names the plan it came from,
so the reasoning stays reachable.

## eval: mounting onto a composed solid drops the seat — checker-valid, eval-refused

`attach x to:(planar on <a ∪ b>)` type-checks clean. Eval then raises
`E-CAP: planar host has no measurable extent` and drops the seat. The checker and
the evaluator disagree about the same program.

The fuzzer knows and steps around it. `aitna/fuzz.py:770-773` mounts onto a
DEDICATED box "so its top chart is always measurable", and its comment records
why: "mounting onto random composed solids surfaced the chart-time E-CAP
divergence (checker-valid, eval-dropped seat)". No fuzz run can report this,
because the generator avoids the shape that triggers it.

Fix per the anchor-composition plan's Phase B note: refuse loudly and steer the
author to bind the composed host to a named `part` first. That is the shape the
shipped `E-REL-CSG` steer already uses. A silent build-time drop is the wrong
answer for the same reason boolean annihilation is.

From `agent-plans/completed/2026-07-11-anchor-composition.md`.

## bug: `place` and `map` rigid-pose a 2-D profile — the guard excludes them

`_distributed_mark_type` (`aitna/checker.py:521`) classifies a legible 2-D
`disc`/`quad` body so the form never types as a `Group`. Its docstring states the
purpose: the classification exists so the form does not "mis-evaluate to rigid-posed
flat discs".

The guard returns `None` unless the head is `grid`, `linear`, `ring`, or `radial`.
`place` and `map` are outside that list, so the failure the guard was built to stop
is still reachable through them. `place`'s eval path calls `_stamp`/`_apply_mat`
directly with no profile check.

This is the silent-wrong-geometry class §13.B was written to close. Extend the
guard to `place` and `map`, or state why those two heads are exempt.

From `agent-plans/completed/2026-07-10-mounting-uniformity.md`.

## eval: the charted-markings blind-eval round was never run

`DECISIONS.md` requires a cold blind-author probe before a language-surface naming
decision ships. The charted-markings plan records "Eval round pending" at step 2
and shipped without it.

The evidence that it matters is in the corpus. `marker_bollard.aitna` is the asset
that motivated the feature, and it still uses the old separate-part workaround
instead of `emboss`. The feature shipped and its own motivating case did not adopt
it.

This is the second skipped round found in one audit. See the anchor-ports entry
above. Run it on the ratified terms: a weaker model on purpose, reading only the
cheatsheet.

From `agent-plans/completed/2026-07-09-charted-elements-and-markings.md`.

## language: wire the designed-but-unbuilt charted-mark arguments (`spin:`, `size:`)

Two mark arguments were designed and never built.

`spin:<angle>` gives in-chart rotation. `_inf_charted_embed`
(`aitna/checker.py:485-518`) rejects any clause beyond `on <face>`, so the argument
cannot be written today.

`size:` was to dispatch on sort: a `ratio` sizes the mark as a fraction of the
chart, a `distance` sizes it in world units. §11 calls that law SETTLED. `disc` and
`quad` still take only literal `radius` / `w,h`, so corpus assets hand-compute the
fraction instead.

From `agent-plans/completed/2026-07-09-charted-elements-and-markings.md`.

## test: three regression tests the plans asked for and nobody wrote

Each pins behaviour that already shipped. None exists.

1. **The charted-mark mirror law.** The law shipped (`aitna/chart.py:107`). No test
   exercises a mirrored mark.
2. **Glyph handedness under a mirror or a doubled rotation.** The fact is written
   down (`RESEARCH.md:812-816`) and nothing pins it.
3. **A selective bevel composed with a later global bevel.** Step S5 of the
   selective-edge-ops plan asked for this confirmation. No test chains the two ops.
   The risk is low, because the selective pass bakes into mesh data before the
   global modifier stacks on top. The plan still asked, and nothing answers.

## test: no negative fixture crosses an `import` boundary

Every `E-REL-*` / `W-REL-*` negative fixture in `aitna/run_tests.py` is
single-file. `aitna/library_compat.py`'s importer fixtures are positive only. So
the malformed-relation codes are proven on local code and unproven across a module
boundary, which is where membership resolution is hardest.

Add a negative variant per code where the malformed relation spans an import. This
belongs beside the per-code coverage sweep above, not instead of it.

From `agent-plans/completed/2026-06-28-attach-membership-rewrite.md`.

## render: three finish-miss paths print instead of reporting

`aitna/bpy/render.py` routes a missed region or side target through `FINISH_MISS`.
The `part` and `subpart` miss paths call `print()` only, at three sites. A dead
target such as `bank.cap` is therefore invisible to the IDE, which reads
`FINISH_MISS`.

Route all three through the miss channel. The mechanism already exists.

Do this as part of the `W-SELECT-EMPTY` work (ratified 2026-07-31, see
`DECISIONS.md`), not before it. All three sites are selector misses, so they emit
the general code rather than a renamed `W-FINISH-EMPTY`. The channel itself wants a
new name at the same time: `FINISH_MISS` already carried `W-DECAL-DIST-CYL`, which
is not a selector miss.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## language: a spelling for targeting one copy of an array

The face-paint plan calls this "the real gap". A combinator produces many copies
and an author cannot address one of them: neither `buttons @ (row, col)` nor
`buttons[i]` has grammar or evaluator support.

Today the workaround is `finish … with:[…]`, which cycles a Group by item order.
That works and it does not let an author name the copy they mean.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## language: `.skin` / `.cut` handles for faces a destructive op made

A boolean or a shell creates faces that no positive selector can name. The plan
judges the work "worth doing — high-frequency" and lists three plumbing needs. None
exists in `evaluator.py` or `render.py`. This is real plumbing, not a small
addition. Scope it before starting.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## test: telemetry for the family-fallback rate

The face-paint plan defines a decision rule for building the chart-anchor operator,
and the rule reads a counter that does not exist. No counters, no operator. The
rule can never fire, so the build decision cannot become evidence-driven. Add the
instrumentation first, then let it answer the question.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## bug: face-hit resolution has no tie-break near a seam

`aitna/bpy/synth.py` resolves a picked point with a bare `closest_point_on_mesh`.
There is no tolerance and no tie-break, so a pick on a seam or an edge can resolve
to either neighbour. No test covers a boundary pick. The gap is small and it makes
the synthesised selector non-deterministic exactly where an author is most likely
to click.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## ide: the material and texture authoring UI (face-paint Phase 4) never shipped

Phase 4 carries no shipped note anywhere in its plan. The IDE offers a free-text
material datalist and nothing else (`ide/src/main.js:1484-1530`). The phase covers
creating and renaming a material, image upload, and a procedural-pattern editor.

This is a whole undelivered phase, not a gap in a delivered one. Treat it as a
project, and confirm it is still wanted before starting.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## test: the browser and warm-Blender click-to-paint smoke pass

The face-paint plan deferred this at ship time, to "run when the box is free". It
was never run. `ide/test/interactive-smoke.mjs` contains no paint content. The
feature therefore has no end-to-end coverage through the path an author uses.

From `agent-plans/completed/2026-07-07-face-selection-and-paint.md`.

## perf: no cap or log on a pathological distributed-mark decal

The mounting-uniformity plan asked for a cap or a log once a distributed mark
carries roughly 64 or more decals. Neither exists. Add one when a real asset is slow
enough to justify the number, and log what is dropped rather than truncating
silently.

From `agent-plans/completed/2026-07-10-mounting-uniformity.md`.

## bug: a surface sub-rect keeps `Closed`, so mounting on it is wrongly refused — DONE (2026-08-01)

Fixed in both front ends (`checker.py` `_inf_At`, `sem.rs` `infer_at`): a
restriction drops `Closed` unconditionally and keeps every other facet, for
`Surface` and `Path` both. Tests: `run_tests` POS
`mount_on_a_sub_rect_of_a_closed_shell` + the `sem.rs` unit twin. The corpus
diagnostics did not move (`sem_parity`'s pinned W/I expectations stayed green).

`_inf_At` (`aitna/checker.py`) types a range coordinate as the parent verbatim:

```python
if is_range:
    return base if base.sort in (PATH, SURFACE) else ANY
```

`base` carries the parent's facets, so `Closed` survives a restriction. It must
not: a proper sub-rect of a closed shell has a boundary, and is exactly the patch
an author wants to mount on. Measured:

```
surface shell = ∂ ball                                -- Surface + Closed
surface patch = shell @ (0.2..0.8, 0.2..0.8)          -- keeps Closed — WRONG
surface marks = ring(count: 4, radius: 0.05) on patch of { disc(0.01) }
→ E-CAP: a closed shell (`∂ solid`) has no single chart — select one face to mount on
```

The program is legitimate and the refusal is false.

**Fix:** restriction preserves every facet except `Closed`, which it drops.
`Type.drop` already exists. Drop it unconditionally, including for a full-domain
range such as `@ (0..1, 0..1)` — the range may be computed, and claiming `Closed`
when it may not hold is the unsound direction.

Keep `Charted` (a sub-domain of a chart is still charted), `Planar`, the
sidedness facets, and `Incident`.

This is load-bearing beyond the immediate refusal: W1 in
`agent-plans/2026-07-31-seating-and-frame-consumers.md` uses `Closed` to decide
whether a seating face's boundary is empty, so it inherits this false refusal
until the propagation is fixed.

## lint: shrink `I-SEAT-APPROX`'s fire set with new analytic inset branches

`I-SEAT-APPROX` fires exactly where the depth law declines (DECISIONS, "§F.1
closed", 2026-08-02). Every new analytic inset branch converts a fire into a
computed depth, so the lint's scope reduces branch by branch. Known candidates,
in rough order of value:

1. **The swept-tube descriptor.** `_sweep_tube_chart` can mint the same
   `("revolve", …)`-class descriptor from its section — the open rider on
   step 8 (seating plan §G). This retires reason 1 (untiered host kind) for
   tubes, the one reason expected to fire often.
2. **Non-similarity transforms.** A sheared host declines today; an inset in
   the host's own metric may be statable. Unsurveyed.
3. **Relaxing the convex-monotone gate.** The gate declines windows where an
   EDGE of `F` could beat the four corners. Exact edge maximization (the same
   derivative-chain machinery, one dimension up) could compute those instead
   of declining. Survey before believing it — the four-corner rule is what
   keeps the evaluation count fixed.

Each branch is a normative spec change (opsem §5.4) landing in both front
ends; the lint itself is Blender-tier and needs no port work when a branch
lands — its fire set narrows for free.

One KNOWN GAP in the other direction (a false negative, never a false
positive): recording is wired at the two top-level seat sites only, so a seat
decline inside an instanced sub-shape's own internal `attach` does not surface
a lint. Thread the record through the instance harvest (`_namespace_rig`, the
same namespacing the finishes take) if an author report ever hits it.

## checker: `Vec + Vec` infers Scalar — `_inf_Bin` has no vector arithmetic arm — DONE (2026-08-02)

Found 2026-08-02 while verifying a doc one-liner (the r45 fix round). The
evaluator adds vectors component-wise, correctly. The checker's `_inf_Bin`
falls through to Scalar for `Vec + Vec`, so a vector sum TYPES as a number.
Nothing in the corpus trips over it because a vector sum flows into sites
(`move`, tuple slots) that accept either sort, and an explicit `let s: Vec =
v + w` also checks clean today. The cost is downstream: a sort-gated arg fed
a mistyped vector sum gets a wrong or missing E-SORT. Fix: give `_inf_Bin` a
Vec arm (`Vec ± Vec → Vec`, `Vec */ Scalar → Vec`), mirror in the Rust
checker, and add a NEG fixture per arm.

**Fixed 2026-08-02, and the survey found MORE than the entry assumed**: the
runtime's op-blind broadcaster also computed `Vec × Vec` (Hadamard),
`Vec ÷ Vec`, `Vec ± Scalar` and `Scalar ÷ Vec` — all undocumented, all with
zero corpus uses (293-file census at default params). Ratified as four legal
forms + five refusals (DECISIONS, "Vector arithmetic: the documented table is
the language"); checker arm + narrowed evaluator in both front ends, 10 new
fixtures (5 POS / 5 NEG) plus the Rust mirror set.

## test cleanup: fold `test_face_named_port_mount` into `test_mount_source_refs`

The port-mount case landed in its own fixture (`_INLINE_PORT_MOUNT`) because
`test_mount_source_refs` was dead code at the time (RESEARCH, "test_ir.py's
`_INLINE_MOUNT` … is PRE-freeze source"). The host suite is alive again, so
fold the port cases into it and delete the standalone fixture. While in the
file: `test_ir.py`'s rewrite/edit/outline cluster (~15 functions) is IDE
editing machinery living in an "IR" module — consider a `test_edit.py` split,
registered in `aitna/tests.py`, or leave with a header comment. Cosmetic; no
coverage change either way.

## port: close the `ir_equiv` SKIP tail — the Rust evaluator's last measured gap

**DONE 2026-08-03.** PASS 388 / SKIP 0 / FAIL 0 — full structural parity over
the corpus; baseline re-pinned in the same commit. The close also fixed two
latent reference-parity bugs the new coverage exposed (namespacing of a
harvested member's `placement_target`; the `-0.0`-to-`+0.0` rest law from
`ir.py:1122`'s `or 0.0`) — see RESEARCH for both. Entry kept for the measured
breakdown below.

Measured 2026-08-02 (`PYTHONPATH=. python3 -m grammar_freeze.ir_equiv --verbose`):
PASS 374 / SKIP 14 / FAIL 0. The 14 skips are 12 constructs in ONE dominant
cluster plus two stragglers:

1. **Instanced/stamped attach subjects** (7 files — the bulk): "a stamped /
   instanced subject distributes its seat" (`gauge_pod`, `mirror_scan_rig`,
   `relay_mast_kit`, `sensor_boom`) and "an anonymous instance subject mints
   its own part" (`cabinet_lamp_unit`, `frigate`, `mining_crawler`). This is
   the §F.0-era instance-seat machinery (`442f081` + seating steps) the Python
   evaluator has and `rust/aitna-core/src/eval.rs` never received.
2. **`Field(…)` call heads** (3 files: `mounted_bracket`, `sensor_tower`,
   `spaceship_patrol`) — instance member calls as call heads.
3. **`unbound name 'nav_beacon'`** (1 file: `orbital_dock`) — a cross-shape
   reference form.

Definition of done: SKIP 14 → 0 with FAIL still 0 (the ratchet gate scores it
automatically); `gauge_pod` and the other showcase assets compile byte-identical
IR from Rust. The Python reference and the seating-plan spec text are the
porting sources.

**After the tail: the realizer thread.** DONE (the survey step): the dated
plan exists —
[agent-plans/2026-08-03-realizer-port.md](agent-plans/2026-08-03-realizer-port.md)
(surveyed, unratified). Steps 1–4 of its build order are DONE, and step 5's
SOLIDIFY half with them: the `mesh_equiv` instrument + goldens, the vendored
transcendental layer, the pure-math realizer (`rust/aitna-core/src/
realize.rs` + `aitna realize --json`), the `manifold-rust` booleans
(`csg.rs`), and `Extrude`/`Shell`/surface `Offset` (`solidify.rs`).
`mesh_equiv` stands at **1175 of 1527 parts PASS, 352 SKIP, 0 FAIL** (from
0 PASS / 1527 SKIP). Next action: the rest of step 5 — coplanar-region
merge, then bevel, which is 279 SKIPping parts, the largest single item
left. The merge also unblocks 12 bucket-1 parts (`Sweep{Edges}` + `Bridge`,
RESEARCH has the reason). Smaller parallel item:
the arg-shape checker slice (this file, above) retires the last known
checker asymmetry.

## fmath residue: `hypot` call sites, and the JS front end

Two residues from the 2026-08-03 transcendental switch (DECISIONS, "One
transcendental algorithm"):

- **DONE 2026-08-03.** The raw `f64::hypot` sites (11 on recount:
  `relief.rs` ×8, `sem.rs`, `seat.rs`, `chart.rs`) now route through
  `vecnorm::hypot2` (CPython's correctly-rounded `vector_norm`). Zero
  goldens moved — the latent ≤1-ULP divergence closed before any corpus
  input hit it.
- **`ide/shared/pose.mjs` still computes trig on V8's `Math`** — passes
  `rigmath_golden` at its 1e-9 tolerance (worst 5.0e-10), so nothing is
  red, but the JS port is not byte-exact with the other two front ends. A
  JS port of `fmath` closes it if the IDE ever needs bit-parity; the wasm
  core replacing `pose.mjs` entirely is the likelier exit.

## triage: two evaluator gaps the mesh_equiv bake surfaced — DONE (2026-08-05)

The 2026-08-03 golden bake realized 286 of 290 corpus assets; 7 were
PARTIAL. Five are known `W-LAYOUT`/frozen-DOF advisories. The two suspect
ones are triaged:

- `parts_drawer` — NOT a gap. Line 17's `height(-wall)` is the deliberate
  pre-fix fixture of the `E-CALL` juxtaposed-call diagnostic
  (`parts_drawer_v2.aitna` is the corrected twin; the r40 record in
  `aitna/eval/FINDINGS.md` owns the pair). The bake bypasses the checker,
  so the fixture surfaces as an eval PARTIAL — expected, every bake.
  RESEARCH.md records this.
- `relay_mast_kit` — legitimate refusal (`cap` cannot chart a sub-shape
  INSTANCE; RESEARCH.md already named this asset). Fixed in the asset with
  the corpus idiom: `pedestal_base` exposes `anchor top` off its own raw
  solid; the kit attaches `to:pedestal.top`. Golden rebaked (partial 7→6);
  mesh_equiv totals held 1461/66/0.

## realize: `conveyor_curved` cleats — DONE (2026-10-22): the reference builds them

Fixed with the `welded_slab_stack` defect: a weld that is a boolean operand now
reaches the EXACT solver with `use_self` (RESEARCH, "A `weld` that is a boolean
operand needs `use_self` ..."). The cleat goldens were re-baked, the `_SDF_S5` pins
are deleted, and the port and the reference agree. Original entry follows for the
record.

## realize (record): `conveyor_curved` cleats — the reference realizes them to NOTHING

Found by the P6 SDF wave (2026-08-05). The reference's `∖` with a
self-intersecting concatenated cutter (the welded notch arms) kills each
cleat: the golden pins volume 0, components 0. The port produces a closed
euler-2 prism at the exact profile volume 7.1087e-05 per cleat. Pinned in
`mesh_equiv.py`'s `_SDF_S5` as an OPEN defect; the stale-pin detection
flags the pins the moment a reference fix lands — delete them in that
commit. The fix direction: the reference should regularize (or refuse
loudly) a self-intersecting cutter, not emit an empty mesh silently.

## realize: `scan_pylon_cluster::dish` — DONE (2026-08-05): both sides fixed

The diagnosis showed BOTH kernels destroyed the shelled cone's cavity —
the reference by island-blind `recalc_face_normals`, the port by its own
`recalc_normals` after the kernel call. Fixed reference-side in d068968
(`_recalc_preserve_cavities`) and port-side in `csg.rs`
(`recalc_preserve_cavities` + two cavity unit tests). The rebaked golden
reads 3 components / volume 0.014863 with the cavity negative; the same
fix repaired `beacon_tower::lamp_cage` (0.373 → 0.148, the enclosed
cavity now counts negative) and `block_and_tackle::upper_block`. The
`_BEV_R5` pins went stale and are deleted. Original entry follows for
the record.

## realize (record): `scan_pylon_cluster::dish` — the pre-bevel shell∪spine union diverges

Found by the P5b bevel wave (2026-08-03), measured PRE-bevel: the port's
union of the shelled cone with the spine and trunnion reads 3 components /
volume 0.0329343 where the reference reads 2 / 0.0238971 — the shelled
cone's INNER skin stays standing in the port's union. Owned by the
shell/boolean stack (P4/P5a), not bevel. Pinned in `mesh_equiv.py`'s
`_BEV_R5` as an OPEN defect so the ratchet's FAIL 0 keeps meaning "no new
divergence"; the pin's stale-detection flags it the moment the fix lands —
delete the pin in that commit. Diagnose which side is right first: an exact
union that leaves an enclosed inner skin is suspect, but the reference's
2-component answer needs its own justification.

## HAND-OFF 2026-08-04: session paused on usage limits; P5b COMMITTED

The full gate battery (Python + Rust sides) went green just before the
pause, so the P5b wave landed as the final commit. State of record:

**Committed + pushed (all green, reviewed):** `96c75b9` SKIP-tail port
(ir_equiv 388/0/0) · `48d9ef3`/`54cc897` realizer plan + Q-a..Q-f rulings +
spike record · `c032551` fmath/libm (both front ends, one algorithm) ·
`7785baa` hypot→vecnorm · `1691e69` mesh_equiv instrument + goldens ·
`5d604f5` P3 bucket-1 realizer (926 PASS) · `74047fc` P4 booleans via
manifold-rust (1011 PASS) · `2397c15` reference planar-winding fix ·
`9573052` P5a solidify (1175 PASS) · `9bad702` doc closeout.

**The P5b bevel/merge wave (the final commit of the run):** new
`rust/aitna-core/src/{region,bevel,edges,bridge}.rs` + `realize.rs`/`lib.rs`
arms; `grammar_freeze/mesh_equiv.py` gains 89 KNOWN_DIVERGENCES entries in
`_BEVEL_WAVE` (5 reviewed classes R1–R5, all evidence-cited); baseline
re-pinned **1461 PASS / 66 SKIP / 0 FAIL**; RESEARCH/TECH_DEBT/plan entries;
this file's `scan_pylon_cluster::dish` OPEN-defect entry above.

**Verified before committing:** mesh_equiv --update-baseline/--gate/
--selftest, the Python aggregate, cargo test --workspace, clippy -D
warnings, the wasm32 build and ir_equiv --gate (388/0/0) — all exit 0.

**After that, the remaining plan (agent-plans/2026-08-03-realizer-port.md):**
P6 = the SDF trio (`Weld fillet` 46, `Smin` 6, closed `Offset` 4 — own grid +
fast-surface-nets per ruling Q-c; the mesh_equiv docstring already reserves
their KNOWN_DIVERGENCES treatment) · the 9 refused voronoi/poisson Fracture
cells + 2 singleton SKIPs · P8 IDE cutover (wasm bundle + gltf-json replacing
POST /api/glb) · triage entries above (parts_drawer `height`, relay_mast_kit
E-CAP, scan_pylon dish). Box note: disk ~95% full; delete
`rust/target/debug/incremental` freely when the linker dies.

## wasm realizer: imports do not resolve client-side — DONE 2026-08-06

Closed by the GLB-parity run. `realize_glb_with_overlays` resolves
imports from the IDE's overlay map (`Resolver::confined`), the guard is
gone, and realize runs in a Web Worker (c643a6a). Per-finish materials
ship (029d1cc, fdc995f). Still parked from the original review: the
`pieces`/islands stat pill hides on wasm builds.

## realize: the 8 non-Fracture SKIPs are three leaf-defect classes, not concatenations

Root-caused 2026-08-05 (each verified with an independent Python
re-implementation of the kernel's crossing-triangle gate):

- `buoy_cleats::cleats__*__hardware` (6): FIXED 2026-08-06 by the loud
  refusal. The swept `cleat_horn` tube genuinely self-crossed — 86
  triangle-crossing pairs on the raw sweep, tube radius 0.007 against a
  minimum radius of curvature of 0.0022, so the tube was 3.2x fatter than
  the bend it followed. A framing cannot fix that: the fold is set by the
  ratio of profile width to turn radius, and a frame only rolls the section
  about the tangent. Both backends now refuse a self-crossing sweep on the
  kernel's exact proper-crossing predicate (`DECISIONS.md`), the Blender
  reference's voxel "heal" is gone (`RESEARCH.md`, "A voxel heal hides a
  resolution-dependent DENOTATION"), and the asset is re-authored to a 0.005
  tube on a wider arc. Reviewer action: re-bake the `buoy_cleats` metric
  golden and re-pin the mesh ratchet — the OLD golden is a voxel artifact
  (not closed, Euler 5/8/10/11 across six identical cleats).
- `mounted_bracket::column`: FIXED 2026-08-06 in `bevel.rs`. The cause is
  NOT the corner clamp — the reference does not clamp this bolt at all
  (the golden AABB is `y = ±0.098`, the full `w = 0.004`), and a clamp
  that avoids the overlap moves that AABB seven times the gate's own
  tolerance. The cause is the face SUBSTITUTION over a HOLE: the bolt's
  underside is a hexagon with the shank's rim as a hole, the outer
  boundary moves in while the hole moves out, and the kernel's annulus
  ear then covers part of the enlarged hole. `bevel.rs` now checks each
  multi-loop region for an interior edge that crosses its own offset
  boundary and re-triangulates that region where one does. The volume is
  unchanged bit-for-bit — see RESEARCH, "A bevel's face substitution
  breaks over a HOLE, and a signed area cannot see it". Reviewer action:
  re-pin the mesh ratchet (`--update-baseline`), SKIP falls by one.
- `tower_crane::yellow_super`: FIXED 2026-08-06. The 2026-08-05 reading
  ("f32 quantization at magnitude") was wrong: the operand weld merged
  two BIT-IDENTICAL f64 positions at a PINCH and made a doubled directed
  edge out of a closed surface. `csg::gated` now sends the quantized
  mesh with its OWN indices when that already clears the closed-surface
  gate, and welds only as a fallback. See RESEARCH, "A position weld
  destroys a PINCH".

  The part now realizes, so the mesh gate moves SKIP 8 → 7. It moves
  FAIL 0 → 1 in the same step, against a GOLDEN THAT IS WRONG BY
  CONSTRUCTION — the same coincident-face-contact collapse already
  pinned for `tower_crane::base_static`. `apex_frame` touches the mast
  top on an exactly coincident face at z = 12, and Blender's EXACT
  union dropped its whole enclosed volume. Measured 2026-08-06:

  * the port's `yellow_solid` WITHOUT `apex_frame` is 1.96367229; the
    golden's whole-part volume is 1.96367114 — 1.1e-6 apart, inside the
    1e-4 gate;
  * `apex_frame` alone is 0.263316, and the port's whole part is
    2.226988 = 1.963672 + 0.263316;
  * the golden's `aabb max.z` is 15.6065817, the tip of the apex
    STRUTS. The apex cube's top at 15.72 is absent from the golden and
    present in the port.

  Two REVIEWER actions, both deliberate and both left undone here:
  pin the five `yellow_super` metrics in `KNOWN_DIVERGENCES` with the
  `base_static` wording (5th instance of the class), then re-bake or
  re-pin and record the SKIP 8 → 7 win with `--update-baseline`. The
  `closed` metric is one of the five: the part's own indexed surface
  has ZERO boundary edges, but 7 vertex pairs share a position (a
  pinch), so `mesh_equiv`'s position weld reads 34 doubled directed
  edges and reports `closed: False`.

- **DONE (2026-08-06) — glTF named clips (`--clip`) in the wasm writer.**
  `anim::bake_named_clips` + `realize_glb`'s optional `clips_json` +
  `emit_glb --clip NAME=chan,chan`. Animation names and member joint sets
  match the Blender export path, verified GLB against GLB. What remains is
  the curve-level differential — see TECH_DEBT, "A named clip's KEY LAYOUT is
  not graded against the Blender export".
- **A glTF-LAYOUT tier for `anim_equiv`.** Today's tier grades the CURVES
  (`aitna anim --json`) against the Python reference. It cannot see a bug in
  keyframe COUNT, time SPACING or the loop-seam convention, because it never
  parses a serialized document. `ide/test/wasm-smoke.mjs` checks those four
  properties on two assets; a corpus-wide tier would read the emitted GLB's
  `animations[].samplers[].input/output` accessors and diff them against this
  tier's own reference curves. Survey S2 §6 items (5) and (6).

## lint design: an animated channel nobody can see (W-ANIM-INVISIBLE / I-ANIM-ALIAS)

Raised 2026-08-06 (the gear_spinner_beacon finding): an author who animates
a rotationally symmetric body about its own symmetry axis probably made a
mistake. Two DISTINCT findings hide here:

- CONTINUOUS invariance (a cyl/disc/revolve/sphere spinning about its own
  axis): the motion is invisible at any frame rate. Candidate W-ANIM-
  INVISIBLE. Silence: animate something visible, remove the channel, or
  break the symmetry (geometry or texture).
- N-FOLD invariance (a ring/radial of n IDENTICAL copies): the motion is
  visible live but ALIASES at sampled export when the frame step divides
  the symmetry step (the A6 GIF hit exactly this: 24 frames/turn on a
  12-fold ring). Candidate I-ANIM-ALIAS — legitimate as authored, worth a
  measured report naming the visible period (period/n) and the aliasing
  frame counts.

Detection must NOT sample meshes (tessellation adds accidental asymmetry;
sampled vertices DO move on an invariant shape). The right substrate is the
VALUE LAYER: structural symmetry analysis on the animated joint's subtree —
prims declare their continuous symmetry axis (cyl/disc/revolve/sphere/
capsule), `ring`/`radial`(count:n) of one body declares n-fold, unions of
invariant parts about the same axis stay invariant, any transform that
moves the axis or any asymmetric member kills the property. Conservative:
claim invariance only when PROVEN structurally; silence otherwise. The
finish/texture field modulates the verdict: an image texture, chart-mapped
pattern, per-copy `with:[...]` cycle, or any face-selected finish on the
subtree breaks symmetry and suppresses the lint (a geometrically symmetric
body with an asymmetric texture is a fine thing to animate). Scope: the
lint fires only when the ENTIRE riding subtree (the joint's part and every
joint/part mounted on it) is invariant — an invisible axle legitimately
drives visible children.

Status: design sketch; detection semantics unratified. The beacon
re-author removes the corpus's only instance; implement when ratified.
