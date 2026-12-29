# Static-merge and scene-budget export lowering

**Status: DESIGN STAGE, UNRATIFIED (2026-08-18). Sequenced after Phase 4 of
ROADMAP.md; design may proceed earlier. Nothing here is implemented. This
file retires to `completed/` when the merge pass ships behind a target
consumer profile.**

Sibling thread: `2026-08-06-target-consumer-profiles.md` (ratified
direction: GLB export lowers per target consumer profile). This plan designs
one profile-gated lowering: the **static-merge / scene-budget pass**.

Draw counts for four assets, and the case for one palette of plain colours, are in
`2026-12-28-engine-ready-export.md` §2.3 (2026-12-28).
Q1 and Q2 below are RULED there (§6, Q5): a separate option, off by default, and
materials with equal values combine.

## The problem

A compiled Aitna asset is a kit of named parts — that structure is the
product for authoring and editing. But a real-time consumer pays per draw
call, and a part-per-mesh GLB with dozens of parts blows a scene's draw-call
budget after a handful of assets: engines choke on exactly the
representation that makes the asset editable. This is the acknowledged wall
for code-native generation generally (raised publicly against Nova3D's
part-per-mesh GLBs, conceded by its authors as an unbuilt pass), and no
system in the space ships an optimization baseline. The fix cannot be "leave
it to the gamedev": the information needed to merge safely — what moves,
what's rigid, what shares material — is authored information the exporter
has and the downstream consumer has lost.

## Why Aitna is positioned to solve it at the language level

Prior art (a production three.js consumer, ~60 lines): merge everything
static into one mesh per material, keep a hand-maintained list of live
objects whose transforms animate. It works — a full game board renders in
~25 draw calls — but the live list is maintained by convention, and every
new animated prefab is a chance to get it wrong.

An Aitna program doesn't need the hand list. Joints, animation channels, and
authored DOF are first-class: **liveness is derivable from the rig**. The
merge policy "keep the wheels and doors separate, merge everything else" is
a query over the program, not a modeling convention.

## The core design: merge by rigid-motion group, not by part

The unit of merging is NOT the part and NOT "static vs animated". It is the
**rigid-motion group**: the equivalence class of geometry that shares one
animated transform chain — i.e. everything under the same nearest animated
node whose interior transforms are static.

**The load-bearing nuance: objects that are animated TOGETHER can still be
fused.** A wheel built as `tire + spokes + hub` is three parts riding one
spin joint. The whole wheel is one rigid-motion group; within it, merging
proceeds by material exactly as in the fully-static case:

- spokes + hub share a metal material → fuse into ONE mesh under the wheel's
  animated node;
- tire (rubber material) → a second mesh under the same node;
- result: the wheel animates as authored, at 2 draw calls instead of 3+ —
  and a 12-part wheel with shared materials collapses the same way.

So the bucket key is `(nearest animated ancestor node, material,
render-state flags)`. The classic "merge static" pass is the degenerate case
where the animated ancestor is the scene root. E-ANIM is what makes this
sound: animation lowers to node-TRS + morph weights (DECISIONS), so "nearest
animated ancestor" is well-defined at export time, and geometry below it can
be world-baked into that node's space without changing any animated pose.

Correctness condition, stated once: **fusing is legal iff the fused
geometries' relative transforms are constant under every authored animation
and every exposed DOF.** A part reachable from two different joints is never
fusable across them. Morph-target-carrying geometry fuses only with
geometry sharing the same morph bindings (in practice: don't, until proven
needed).

## Process knowledge already discovered (carry in, don't rediscover)

From the production three.js merge pass and its conventions:

1. **Bucket by material INSTANCE plus render-state flags.** Cast/receive
   shadow (and any per-mesh render state that survives lowering) belong in
   the bucket key; merging across them silently changes rendering.
2. **Bake world transforms into vertices at merge time** — and the transform
   must be the one relative to the rigid group's animated node, not world,
   for non-root groups. (Related landmine from the Blender side: join()
   bakes only the ACTIVE object's transform; the general rule is "apply
   transforms explicitly before any merge", never rely on a tool's implicit
   choice.)
3. **Normalize attribute sets before merge.** Mixed present/absent UV (or
   color) attributes make mergers reject or mis-zip buffers; decide
   drop-or-synthesize per bucket, deterministically.
4. **Material-level animation survives merging and is the escape hatch.**
   Belt scroll, glow pulse, emissive flicker — anything driven through a
   shared material animates merged geometry for free. When a motion can be
   expressed as material animation instead of transform animation, the
   geometry stays fusable. This trade is an authoring-side lever the
   profile should document, not decide silently.
5. **Unwrap/atlas BEFORE merging, while part structure exists.** Unwrapping
   construction-order parts yields ~6× fewer UV islands than unwrapping the
   compiled artifact (measured externally on 54 paired items, Wilcoxon
   p≈1.6e-10; reproduced in spirit by our own tooling). The pass order is
   therefore: per-part UVs → atlas per bucket → fuse. Never unwrap a fused
   mesh.
6. **Transparent/overlay geometry does not fuse with opaque.** Explicit
   render order on transparent surfaces is part of render state (rule 1);
   the safe default is transparent geometry stays unmerged.
7. **Merged output needs a teardown story.** The three.js consumer pairs
   mergeStatic with disposeMerged (GPU buffer lifetime). For a GLB export
   this becomes: the merged artifact is a DERIVED compile product, never
   round-tripped back into source — regeneration, not editing, is how it
   updates.

## What the pass is NOT

- **Not the default.** For a single-asset GLB the named-part structure is
  the point; the merge pass is an explicit profile choice (a `game`/
  `scene-budget` profile, or a flag on existing profiles), per the ratified
  per-target-profile direction. The semantic record (`extras.aitna_*`)
  still rides the merged artifact and records what was fused into what.
- **Not only draw calls.** The same profile seam is where the wider budget
  family eventually lands — LODs, collision proxies, texture atlas limits,
  per-scene material (PSO) budgets. This plan designs ONLY the merge pass
  but must not choose a shape that blocks those (open question Q3).
- **Not a Rust port of the three.js code.** aitna-core has its own geometry
  types, GLB writer, and instance records; the pass is a fresh
  implementation of the rules above over AssetIR/scene output, normative-
  first like everything else (Python reference + spec + goldens, then the
  Rust port).

## Sketch of the pipeline position

```
evaluate ─▶ mesh/scene ─▶ [rigid-motion grouping] ─▶ [per-bucket atlas] ─▶ [fuse] ─▶ GLB emit
                              │ derives liveness from joints/DOF/anim bindings
                              └ identity lowering when the profile omits the pass
```

Gates: ε-equivalence regime (post-Phase-3): fused scene renders
golden-equal to the unfused scene in rest pose AND across a pose sweep of
every joint/DOF; draw-call count assertions per fixture; UV-island count
recorded per profile as a regression metric.

## Open questions

- **Q1 — profile surface.** A distinct profile vs an orthogonal
  `merge=none|static|rigid-groups` axis on every profile. Leaning: axis —
  merging is orthogonal to consumer feature support.
- **Q2 — material dedup before bucketing.** Identical-parameter materials
  authored separately: fuse their buckets (fewer draw calls) or respect
  authored identity (predictable editing)? Leaning: dedup by value with a
  report line, since the merged artifact is derived output.
- **Q3 — budget inputs.** Does the profile carry numeric budgets (max draw
  calls, max atlas size) that the pass optimizes toward, or is it
  rule-based only? Rule-based first; budgets need a cost model we don't
  have yet.
- **Q4 — skinned/morph geometry.** Out of scope for v1 (no fusing across
  morph bindings); revisit when soft-tissue envelopes
  (`2026-08-14-soft-tissue-envelopes.md`) land.
