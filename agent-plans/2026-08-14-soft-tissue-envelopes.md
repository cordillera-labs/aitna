# Soft-tissue envelopes — organic form as a field over bones

**Status: DIRECTION SKETCHED (2026-08-14, Alex), UNSURVEYED.** Nothing
ratified. The intent: organic ANIMATED forms denoted as bones + animated
DOF + a flexible soft-tissue envelope. Sibling thread:
[2026-08-14-filament-connectors.md](2026-08-14-filament-connectors.md)
— both are POSE-DEPENDENT geometry, the first tier past rigid parts.

## The denotation

The envelope is the level set of a FIELD summed over bone segments
(skeleton-based implicit modeling / convolution surfaces). Each bone
carries a radius profile along its length; each contributes a smooth
kernel; the soft tissue IS the iso-surface of the sum. Deformation
falls out of the semantics: pose the skeleton, the sources move, the
envelope re-evaluates, and flesh blends across a bending joint with no
weight painting — there are no weights, there is a function.

This is the first construct where the SDF reading of the denotation
(README/CLAUDE.md: "mesh / scene graph / SDF") is the PRIMARY
semantics. The exact field lives in the value layer; the realizer
samples — the resolution-invariance plan
([2026-08-01-resolution-invariant-denotation.md](2026-08-01-resolution-invariant-denotation.md))
owns that split.

## Export: derive the skin from the same field

Engines want glTF skins: mesh + joints + weights. Lowering: realize
the envelope at REST pose into a mesh; derive each vertex's per-bone
weight as that bone's normalized field contribution at the vertex
(implicit skinning, Vaillant et al.). The wire form is a standard
skinned mesh over the SAME bone-chain node representation the filament
lowering needs — one skeleton export story serves both threads, per
consumer profile
([2026-08-06-target-consumer-profiles.md](2026-08-06-target-consumer-profiles.md)).

## The lint no engine-side tool can offer

The realizer can evaluate the EXACT posed iso-surface; the exported
LBS mesh is an approximation with known failure modes (elbow collapse,
candy-wrapper twist). "The divergence between the exact envelope and
the skinned approximation exceeds ε at DOF value x" is an
animation-tier rule in the shrinking-contact family — checkable only
because the exact denotation exists. The lintable-animation claim
compounds.

## Client-side realization (2026-08-14; two tracks, no Blender dependency)

Blender's armatures/metaballs could implement the reference backend —
but then Blender's code defines the behavior. Instead the PINNED math
lives in both kernels (a small stdlib mesher in the Python reference;
Blender is a consumer), and the wasm bundle splits by job:

- **Track 1, the viewport: compile the denotation to a SHADER.** The
  field is closed-form over posed bones, so the wasm core emits GLSL
  (skeleton + pinned kernels + blend tree; bone transforms as
  uniforms) and the IDE raymarches it. Live posing costs uniform
  updates only: exact, per-pixel, any zoom, no meshing, no per-pose
  CPU. Resolution-invariance made literal.

  **How it composes with three.js (2026-08-14):** the shader never
  bypasses the renderer — it is a `ShaderMaterial` on a PROXY MESH
  (the envelope's per-pose bounding box, exact from bones + radii +
  kernel support), a normal scene-graph citizen rendered in the same
  pass as the GLB parts. The fragment shader marches inside the proxy,
  projects its hit point to clip space and writes `gl_FragDepth`
  (misses discard); the ordinary depth test then composites — a rigid
  part piercing the flesh resolves per pixel, no sorting, no special
  passes. Animation: ONE pose source, two consumers — the same
  per-frame channel evaluation that writes rigid parts' node matrices
  fills the shader's bone-transform uniform array, so the two cannot
  desynchronize. Caveats on the record: the emitted shader implements
  the viewport's lighting itself (match the simple preview rig, not
  PBR); raymarched objects neither cast nor receive shadow maps
  (unused in the preview today); `gl_FragDepth` disables early-z for
  the proxy's fragments; WebGPU (compute meshing per pose) is the
  growth path, not a v1 need.
- **Track 2, triangles: ONE pinned mesher in both kernels.** Export
  (glTF skin + field-derived weights), the review ladder, and goldens
  need deterministic meshes. Lean: naive surface nets (small,
  quad-dominant, wants the analytic gradients the pinned kernels give
  for free); marching cubes is the fallback. Sparse evaluation seeded
  from the bone segments; octree/SIMD only if profiling demands.
  Rest-pose meshing is one-shot (export); per-pose re-meshing serves
  only the review ladder's DOF sweeps (batch cost, acceptable).

Cheap wins: taut filaments and the conic disc are closed-form
surfaces — direct triangulation, no field machinery. Three.js plays
glTF skinned meshes natively, so the browser shows the raymarched
EXACT envelope and the LBS export approximation side by side — the
two comparands of the exact-vs-LBS lint, and the natural explainer
artifact for the tier. Wasm size: no new dependencies (mesher tables
and the GLSL emitter are hand-rolled small).

## Hard problems (survey these; do not spell anything first)

- **Blend control — PROPOSED RESOLUTION (2026-08-14, Alex): the tree.**
  Blend ONLY along skeleton parent edges — the same parenting graph the
  language already carries (the one-placement law, `instance-parent`
  edges, the seat-host scheme) applied to a skeleton. Adjacent bones
  (parent-child) compose by the smooth kernel sum; non-adjacent bones
  compose by plain union. Fingers blend into the palm through their
  edges; finger-to-finger has no edge, so no blend. The tree's
  "failure case" — spatially near but tree-far bones (thighs in a
  crouch) — is CORRECT skin behavior: the surfaces meet as contact,
  they do not fuse; pressed fingers stay two fingers. The deliberate
  exception (webbing, a dewlap) is an explicit declared blend
  relation. The diagnosable condition stands: "two bone fields
  interact above threshold with no edge and no declared relation" is a
  checkable advisory, not a modeling wart. UNRATIFIED — the survey
  tests this on real briefs.
- **What a bone is in the language.** Joints articulate parts today; a
  skeleton with no rigid parts is a new rig subject. Likely: bones are
  the segment/frame chain the joint system already poses; the envelope
  is a statement referencing a bone set with radius profiles. A radius
  spline along a bone is the domain language for organic form, not
  sugar.
- **Volume behavior** under pose (fields do not conserve volume),
  muscle/skin layering, self-contact — all explicitly v2+.
- **The unifying question, keep LIVE**: are filament and envelope two
  instances of ONE concept — pose-dependent geometry over the rig — or
  two constructs sharing a lowering? The abstraction choice decides
  whether this is a feature pair or a tier of the language.
- **The `web`/`webbing` override head (2026-08-14, Alex) — a semantics
  FORK to decide.** Two readable meanings: (a) PERMISSION — `web`
  declares an extra blend-graph edge so two tree-far bones may sum
  fields; cheap, but it produces a BULGE, not a membrane. (b) MEMBRANE
  — `web` introduces its own field source: a thin spanning surface
  between the bones, thickened, blending into each bone's field at its
  borders; matches the anatomy, generalizes to a bat wing (a membrane
  over MANY bones), and scales down to the filament anchor disc (the
  sibling plan). Lean: membrane — permission is a tuning knob wearing
  a statement's clothes. The survey tests both on real briefs.
- **Candidate syntax heads** (2026-08-14, Alex): `skeleton` (the bone
  tree), `envelope` (the field statement over a bone set), `bone`,
  `web`/`webbing` (the blend override, fork above), possibly others. One-word-one-meaning LANDMINE: `skin` as a head
  collides with the export vocabulary — "skin weights"/"skinning" is
  the glTF term of art this design necessarily uses, so `skin` would
  name both the authored envelope and the derived export artifact.
  `skeleton` + `envelope` keeps the vocabularies disjoint. The heads
  get MEASURED, not chosen: the eval round's naming probes see what
  cold authors call these things unprimed.
- Eval round before any spelling, as always: what do cold authors
  reach for when a brief demands a creature limb that bends smoothly?

## 2026-11-02 research result: posed path sweeps (NOT RATIFIED)

The [posed-path sweep experiment](attachments/2026-11-02-posed-path-sweep-spike.md)
compares an alternative organic denotation reusing Aitna's existing
`Path{Framed}`, `sweep`, and loft-like section profiles. A stdlib-only
mathematical probe based on the dinosaur-earth raptor tail finds a workable
continuous surface with persistent section coordinates in ordinary poses,
but also shows why centerline-only deformation loses axial twist and why
strong bends can locally invert a thick swept surface. The experimental
surface and conventional rest-mesh linear skinning disagree even when driven
by the same bone transforms. This **does not replace** the bone-field
approach or ratify new syntax. Next evaluate both against shared anatomical
briefs and declared animation-domain validity tests.

## 2026-11-02 follow-up: conventional skinning and target-specific export (unratified)

See [engine-agnostic skinning and target lowerings](attachments/2026-11-02-engine-agnostic-skinning-and-target-lowerings.md). A new GLB-producing experiment tests fixed procedurally-derived weights and LBS against DQS on the same six anatomical fixtures. It separates engine-neutral authored deformation from consumer-specific lowerings: GLB remains a priority target, but an eventual Unreal-native backend may reproduce higher-level corrective behavior without restricting the Aitna denotation. Projection-guided corrective fitting is explicitly future research, not v1. **No new syntax or anatomical DOF constraints are ratified.**
