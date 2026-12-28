# Animation & Carry Unification Plan

**Date:** 2026-06-30
**Status:** keyword decided (`cinematic`); implementation deferred until a concrete CGI use case exists.

Two principles, one export contract.

**Membership-frame carry.** Attach seats AND joint anchors are frames on the host's
*current* geometry. Members ride those frames **rigidly** — placement follows, the
member's own geometry is never deformed by the host's animation.

**Export-defined animation surface.** The canonical animation representation is the
one a game engine runs: **scene-graph node-TRS channels (translation / rotation /
scale) + skinning + morph-target weights.** Per-frame procedural rebuild is an
authoring/preview (and offline-render) mechanism with **no realtime representation**.
The DSL's animation surface is therefore restricted to what compiles to that target;
everything else is static (an optimization/authoring knob) or offline-only.

These resolve a cluster found while hardening attach membership: a
transform-channel host that silently fails to carry its child; the `W-ANIM-MULTI`
silent multi-axis drop; the realization that scale/morph must move a child's
*placement* without deforming it; and the question of how any of this survives GLB /
three export to a game engine.

## Corrected diagnosis (what's actually broken)

The first draft of this plan diagnosed the gap backwards. Ground truth from the code:

- **Carry already works in the per-frame REBUILD path.** The geom-rebuild realizer
  re-evaluates the whole assembly from source each frame (`render.py` geom branch),
  which re-charts the host and re-bakes attach seats from the analytic primitive
  (`evaluator.py:2018`, `chart.py`). A gauge on a `cyl r h` with `h` animated already
  tracks the growing top in that path (verified: seat z = h/2 across param values).
- **The native RIG path is the exportable one.** It keyframes Blender empties' TRS
  and parents meshes to them (`render.py:947`, `realize.py:986`) — empties → glTF
  nodes, keyframes → node channels, parenting → hierarchy. But geometry is built
  ONCE, so it can't morph.
- These are two mutually-exclusive branches. The real gap is **carry / composition
  across the compose-vs-rebuild boundary**, and — more fundamentally — that the
  rebuild path is **not exportable to a runtime engine at all.**

So the work is not "make morph hosts carry" (rebuild does). It is: **make all
animation that should reach a game engine compile to node-TRS + morph weights, and
make carry on an AFFINE host a baked node relationship — not a per-frame rebuild.**
(Carry on a *morphing* host stays in the rebuild/`cinematic` regime — Pillar 1.)

## The export contract (the spine)

At runtime an engine evaluates only: node-TRS interpolation, parent transforms,
skinning, morph-weight blends. So every realtime animation kind must lower to those.
Procedural geometry generation runs **once, at authoring/export time, never per
frame in the game.**

| DSL animation | Realtime representation | Notes |
|---|---|---|
| joint hinge/slide/travel | node rotation/translation channel | native rig already emits this |
| transform channel (`rotz spin`, `move`) | node rotation/translation channel | desugar → joint/node (Pillar 2) |
| scale channel (`\|> scale (… sin φ …)`) | **node `scale` channel** | glTF-native; NOT a morph/rebuild |
| stable-topology vertex morph | **morph-target weights** | baked at export; topology must be fixed across the range |
| carry on an AFFINE host (joint / transform / scale) | **node parenting** (seat node) | node-TRS interpolation reproduces affine frame motion exactly |
| carry on a MORPHING surface | **none (realtime)** | a morph blends vertices, emits no node to parent to → `cinematic` |
| topology-changing morph / discrete jump (n-gon sides, combinator count) | **none (realtime)** | not realtime-animatable → `cinematic` offline regime |

## Build state & fidelity (read before sequencing)

This plan is mostly greenfield; be precise about built vs. proposed.

- **Exists today:** carry through the rig tree for a **joint host only** (member nested
  under the joint empty via `part_owner`, `realize.py:1050-1063`); the per-frame rebuild
  path that re-seats any host (preview/offline). Nothing else.
- **Net-new (not "a fast path kept"):** the keyframed **seat node** for scale and
  desugared-transform hosts — the rig keyframes only `location` + `rotation_quaternion`
  (`render.py:949-956`), never `scale`, and never re-evaluates an attach seat across
  frames (the seat is baked once into the child's verts, `evaluator.py:2018-2024`). A
  **scale node channel** reverses a deliberate current decision (scale is excluded from
  `RIGID_HEADS` as a geom channel, `checker.py:48-51`) and needs new rig
  scale-keyframing. The realtime/offline **classifier** is new dataflow (today's
  ref-closure tracks only `{move,rot}` + topology labels, no upstream-constancy analysis,
  `checker.py:1718-1789`). The **exporter** and **stable node ids** do not exist.
- **"Exact" means affine + LINEAR only.** node-TRS interpolation reproduces an affine
  frame exactly when the driver is linear in time. It is **approximate between
  keyframes** for nonlinear coupled DOF (`gait(phase)` sampled at N keys), `travel`
  (orientation via `to_track_quat`, NOT parallel-transported — roll is heuristic and can
  flip at a closed-path seam, `render.py:944-950`), and any eased channel. Keyframe
  density + glTF interpolation mode (linear/cubicspline/step) is a **shared** fidelity
  concern, not a morph-only one — give travel and nonlinear drivers the same error-bound
  treatment the plan reserves for morph.
- **Non-uniform scale is a chart bug, not just an orientation question.**
  `Chart.transformed` collapses scale to a single X-axis scalar and scales BOTH surface
  extents by it (`chart.py:69,78` — comment: "~uniform scale factor"), so a `@ (u,v)`
  seat on a non-uniformly scaled host is already mis-positioned upstream. The
  "affine-exact" claim holds for **uniform** scale only; fix the chart (carry a real
  per-axis 3×3) before non-uniform-scale carry.
- **`animate` is statically export-clean only for the node-TRS subset.** Stable-topology
  morph eligibility is NOT static (export-time sample+compare), so a morphing-part
  channel is **provisionally** accepted under `animate` and demoted to `cinematic` if the
  export check fails. The blanket "export-clean by construction" holds for
  transform/scale params, not morph.
- **Validation reality.** I-CARRY / render-parity validate the Blender realizer — which
  this plan deprecates as non-canonical. Nothing validates the EXPORT contract until the
  exporter exists; the only meaningful Pillar-1 test is an interpolate-BETWEEN-keyframes
  check (unbuilt). **Stable node ids are a prerequisite** (a node-TRS channel needs an
  addressable target; subassemblies currently flatten to namespaced strings) and move to
  the front of sequencing.

## The three pillars

### Pillar 1 — Membership carry = a baked seat node (AFFINE hosts only)

Carry is realtime-representable **only when the host's animation is an affine node
transform** — a joint, a desugared transform channel, or a scale. Those move the
attachment frame by a Mat4 the engine carries as a node, and node-TRS interpolation
between keyframes reproduces the frame's motion exactly for a **linear** driver
(approximate between keys for nonlinear/eased/travel — see Build state & fidelity).
Each surviving `attach` /
`joint` gets a **seat node** carrying the rigid part (translation + rotation, NOT
scale) of χ_host(u,v); the member (and its subtree, transitively) parents to it.
Runtime is pure node-TRS playback. Per keyframe, the seat TRS is obtained by:

- **joint host** → the seat node coincides with the joint node; no extra bake (today's
  rig parenting, kept as the fast path).
- **scale host** → χ_host(u,v) at scale `s` is a closed-form Mat4 on the analytic
  primitive, so the seat keyframes are **analytic and exact, no rebuild**. The seat
  carries no scale (`_norm`-alized bases), so the child rides the moved surface point
  without stretching.
- **static host** → constant seat node.

**A morphing surface has NO seat node — carry-on-morph is not realtime.** A morph
target blends vertices in the shader and emits no node transform; node parenting
tracks a node, not a morph-blended vertex. A baked seat node would interpolate
independently of the morph weight and desync between keyframes (denser keyframes only
shrink the gap — it's a vertex trajectory glTF can't natively track). So a child
mounted on a morphing surface is **not realtime-representable**: it belongs to
`cinematic` (per-frame rebuild re-seats it exactly, as today), or is approximate-only
with a stated keyframe-density error bound. The headline "carry = a baked node
relationship, not a rebuild" holds for affine hosts; it does **not** extend to morph.

Two affine-host cases to lock (raised in review):
- **`travel` seats** use an identity parent-inverse and a closed-path tangent seam
  (`realize.py:1057`); a rigidly-riding member must not counter-rotate at the wrap.
- **Non-uniform-scale orientation**: position stays affine-exact, but the true surface
  normal of a stretched wall shears vs the `_norm` basis — decide and test
  translate-only vs reoriented.

### Pillar 2 — Isometric transform channels desugar to node channels

`part h = cube \|> rotz spin` + `animate spin` ≡ `spin of h about:(local-origin, +Z)`
— a node rotation channel. Lower it into the native rig so it (a) exports, (b)
carries via Pillar 1, and (c) stops sharing the single-channel rebuild path — which
**retires `W-ANIM-MULTI` for the linted subset**: two channels become two stacked
nodes, so both axes render (the r7 `sweep_scanner` silent tilt drop). Multi-axis
channels with a param-dependent upstream stay outside the subset and keep the lint.

Scope tightly (review found the general case unrecoverable):
- **Ship:** single cardinal `rot{xyz} θ`, arbitrary-axis `rotate θ (x,y,z)`, and `move`
  linear in the param, with a **constant upstream pipe**. Anchor = local origin at
  that point in the pipe.
- **Lint, don't promise:** param-dependent upstream ops (anchor becomes time-varying),
  channels feeding derived/orbit expressions (`move (cos θ, sin θ)` — a path, not a
  hinge), and animated `scale` (it's a node scale channel, Pillar 3, not a joint).

### Pillar 3 — Scale is a node channel; restrict the rest of the `animate` surface

- **Scale animation → a node `scale` channel.** Reclassify out of the rebuild path
  entirely; glTF nodes animate scale natively. This **reverses** scale's current status
  as a deliberate geom channel (`checker.py:48-51`) and needs **new rig
  scale-keyframing** (the rig keyframes only location+rotation today) — see Build state.
  A child on a scaling host rides the Pillar-1 seat (translation) without inheriting the
  scale.
- **Stable-topology vertex morph → morph targets**, baked at export, only when the
  build keeps vertex count/topology fixed across the param range. This animates a
  part's OWN shape; you cannot rigidly carry a child on that morphing surface in
  realtime (Pillar 1) — mount-on-a-morph is `cinematic`.
- **`animate` rejects non-realtime properties.** Animating a topology-changing /
  discrete-geometry param (n-gon side count, combinator copy count, any param that
  changes the vertex set) is a hard error naming why — *these are optimization targets
  and authoring decisions, not realtime-animatable properties* — and pointing to
  `cinematic` (see Two regimes). This protects a generator's own structural params from
  accidental animation by default.

## Two regimes: realtime `animate`, offline `cinematic`

The restricted surface above is the **realtime / game-engine** target (the project's
primary goal), authored with `animate`. But the per-frame rebuild capability — kept
for preview/scoring — is genuinely useful for one other thing: **offline / async
render (film-style CGI)**, where there is no realtime playback budget, so arbitrary
mesh-modifying animation can render at high quality however long it takes. Per-frame
rebuild has a real home; it just isn't exportable to an engine.

So the language has two parallel, per-channel animation statements:

- **`animate <param> …` — realtime.** Hard-errors if the param doesn't reduce to the
  export contract (node-TRS or stable-topology morph). The error names why and points
  to `cinematic`: *topology / count / discrete-geometry params are optimization and
  authoring decisions, not realtime-animatable; use `cinematic` for an offline mesh
  animation.* So everything under `animate` is **export-clean for the node-TRS subset**;
  a stable-topology morph channel is provisionally accepted and verified at export (see
  Build state). Either way a generator's structural params are protected from
  accidental animation.
- **`cinematic <param> …` — offline.** Explicitly opts a mesh-modifying animation into
  the per-frame rebuild regime: topology change (n-gon side count, subdivision),
  discrete count jumps (combinator copies 4→6), arbitrary non-isometric geometry
  transforms, and mount-on-a-morph carry — anything with no node-TRS/morph
  representation. It reuses `animate`'s driver surface (ease / period / rate /
  loop·pingpong·once / coupled-DOF — `sweep_values` already supports these); the
  only additions it owns are how a discrete/int param **steps** over the timeline
  (at integer crossings) and the per-frame sampling rate. `cinematic` is a new
  top-level statement parallel to `animate`, not a modifier.

The classifier that gates `animate` is **conservative and reach-based** — new dataflow
building on `W-ANIM-DEAD`'s ref-closure (which today tracks only `{move,rot}`; the scale
bucket, the geom/topology bucket, and upstream-constancy are all new analysis): if the
param reaches only transform-reducible heads
(`RIGID_HEADS`) with a constant upstream, or a scale → realtime-eligible; if it
reaches **any** geometry/count/topology-generating arg → `cinematic` (you cannot run
half a param on the rig and half on rebuild — they don't compose). Note this means a
param feeding both a clean transform and a topology arg is `cinematic` as a whole.

**Stable-topology eligibility is NOT statically decidable** and is explicitly *not*
the static classifier's job: whether `build(param=v)` keeps vertex count fixed across
a range depends on arbitrary user code. It is a **separate export-time check** that
samples the range and compares meshes (count + correspondence) before offering a
morph-target channel; failing it routes the param to `cinematic`.

Export behavior (taint is **per-channel**, not whole-asset):
- **realtime / GLB / three** export the asset's `animate` (realtime) channels and
  **drop each `cinematic` channel with a notice** — a clean `animate spin` still ships
  even if the asset also has a `cinematic sides`. The static geometry at the rest
  value exports; the cinematic animation doesn't.
- **offline pipeline** honors `cinematic` via per-frame rebuild → an image sequence or
  a baked **geometry cache** (Alembic / USD / per-frame mesh — the offline analogue of
  glTF runtime animation).

Status: the keyword is **decided (`cinematic`)**; the implementation is **deferred**
until a concrete CGI use case exists. Keep the rebuild path (don't delete it) — it is
`cinematic`'s substrate.

## Sequencing

0. **Stable node ids** (prerequisite) — a node-TRS channel needs an addressable target;
   subassemblies currently flatten to namespaced strings with no stable identity. This
   blocks any real export and is tracked in the backend IR/IDE work (private, not tracked in this repo).
1. **Pillar 1 (affine seat nodes)** — joint-host case first (parity with today's
   parenting, proves the node path), then analytic seat keyframes for scale hosts. Lock
   with Blender carry regressions (I-CARRY) + the travel/non-uniform-scale cases. Note
   the validation boundary: until the exporter exists, the only proxy is keyframed
   Blender empties, and an I-CARRY test must interpolate *between* keyframes to be
   meaningful (current I-CARRY exercises the rebuild path, which always re-seats). Morph
   carry is NOT in this pillar — it's `cinematic`.
2. **Pillar 3 scale channel + the `animate`-rejects-non-realtime classifier** + the
   separate export-time topology-stability check that gates morph-target channels.
3. **Pillar 2 desugar** — last; the linted subset only. Hard compatibility gate: a
   **before/after manifest + rig-interface + DOF-domain diff** across the animated
   corpus (desugaring changes the rig interface of every transform-channel asset),
   plus render parity. "Still valid" is insufficient.
4. **GLB export** of the node-TRS + morph-weight representation (BUILT 2026-07-03: `aitna/bpy/export.py` — bakes all rig channels to one scene clip, prefab-named root, named material slots; morph weights still future);
   then the three/threlte backend consumes the same canonical animation IR. Most of
   the contract above can only be end-to-end validated once this exists.

## Open risks

- **Affine seat bake** (Pillar 1) — analytic and cheap for scale/joint hosts; the cost
  is bookkeeping (cache static seats, fast-path joint seats), not compute. The hard line
  is that *morph* carry is excluded, not optimized.
- **Pipe-splitting** (Pillar 2) — the linted subset is safe; the general case is not
  recoverable and must stay linted, not promised.
- **Corpus churn** (Pillar 2) — a hard manifest-diff gate, not a risk bullet.
- **Topology-stability is undecidable statically** — the morph-target eligibility check
  must sample+compare meshes at export, separate from the static `animate` classifier;
  don't conflate the two.
- **Validation lag** — Pillars are defined against an unbuilt IR/exporter; until step 4,
  claims are only checkable through the Blender realizer proxy. Sequence accordingly.
- **Non-uniform-scale assembly stretch** — out of scope; a meaningful "stretch a whole
  animated assembly" combinator is separate closure-level work.

## Relationship to other plans

- Builds on `agent-plans/completed/2026-06-28-attach-membership-rewrite.md` (explicit relations; frames carry).
- Pins animation node types for the backend IR/IDE work (private, not tracked in this repo): the canonical IR's
  animation is **node-TRS channels + skins + morph-target weights + parent edges**
  (a seat node is an IR node, not a Blender empty), and a **runtime animation
  contract** both backends (Blender→GLB, three/threlte) lower to. Per-frame rebuild is
  an offline-render adapter, never the canonical realtime form.
