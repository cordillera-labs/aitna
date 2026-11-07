# Skeletal deformation integration — architecture audit and staged design

**Status:** implementation work in progress; semantic and syntax decisions **proposed, not ratified** (2026-11-02).  
**Research:** PR #46 (`research/posed-path-sweep-spike`).  
**Handoff:** skeletal skinning and pose-space correctives as engine-independent asset values.

## Joint and coordinate terminology (clarification; no grammar change)

Aitna's authored `joint` is **one degree of freedom**, not a container of multiple DOFs. Every joint has exactly one scalar **joint coordinate**, with physical kind `angle`, `distance`, or `ratio`; the optional `->` DOF label names that coordinate locally and does **not** create a second globally addressable rig entity. The joint declaration's name is the **joint identity** and is the animation target. In particular, `joint elbow = hinge ... -> flex: angle ...` identifies the joint as `elbow`, and labels its sole coordinate `flex`. Do not target `animate flex` or interpret `flex` as a separate joint.

**Stacked joints** (`joint tilt = hinge head on pan ...`) are ordered compositions of one-DOF motions on the same subject, not multiple independent constraints in parallel between the same two rigid bodies. A compound physical articulation can be *lowered* from this chain for physics/IK, but does not require multi-DOF source joints or a second skeleton. The second joint's axis/frame follows the first joint's posed transform. Solvers must preserve this order and not assume that coincident axes imply a common articulation.

In deformation and corrective APIs, prefer **resolved joint coordinate** (stable, instance-qualified joint ID + one typed physical scalar) over ambiguous phrases such as "joint+DOF identity", "joint DOFs" or "multi-DOF joint". A pose map keyed by joint ID is valid because there is exactly one coordinate per joint; its values must be resolved **after coupled parameter drivers** and expressed in physical units, not animation phase or normalized joint limits. A corrective depending on two axes names two stacked joint identities. The DOF label remains useful for authoring, diagnostics and the declared type/range, but is not a separate animation target. Preserve stable identities across instances and do not resolve by unqualified suffix.

`spin` is shorthand for a cyclic single-DOF hinge; its implicit loop targets the **joint name** when the DOF is independent and no explicit animation targets that joint. A coupled `spin` does not invent an independent loop. This clarification aligns with `spec/GRAMMAR_SPEC.md` §3.4, the cheatsheet's multi-DOF mounts, `spec/aitna_operational_semantics.md`, and `aitna/assets/lib/u_joint.aitna`. It **does not ratify** the proposed `deform`/`correct` syntax.

**Regression expectations:** test two stacked one-DOF joints on the same part, including axis-following, coupled drivers, identical local DOF labels on distinct joints, instance-qualified names, correction at equal physical pose under different animation clips/periods, and decoded off-keyframe GLB geometry. Do not conflate a passing schema test with validated solver behavior or visible render quality.

### Integration fixture: articulated organic leg (proposed acceptance test)

Build a **source-authored leg** spanning hip, knee and ankle, explicitly stacking **one-DOF** joints with `on` for each multi-axis anatomical connection. Start with hip flexion/abduction/axial rotation, knee flexion, and ankle dorsiflexion/inversion (six scalar coordinates); add knee axial rotation only as a separate bounded test variant. Keep stable joint IDs and unique source-level labels where useful; also include a deliberate repeated DOF label across joints to verify joint-local naming. A single joint must never acquire multiple coordinate slots.

The leg fixture should include continuous rest-domain weight fields across pelvis/thigh/shin/foot, nontrivial source `displace` anatomy, and at least two additive `correct` fields (e.g. knee flexion crease/bulge and hip flexion soft-tissue adjustment). A source `@` seat or attachment on the **completed displaced rest surface** should verify the seat-before-pose ordering. Test combined poses, not just one joint at a time: walking-like hip/knee/ankle motion and a larger combined hip rotation + knee flexion + ankle inversion pose. Assert that each child axis follows the full upstream stack, and that the actual resolved coordinate is used after coupled drivers. Include instance-qualified identity and shared-local-label cases.

**Acceptance:** compile the same `.aitna` through production Rust CLI to animated GLB; independently decode glTF skin/morph matrices and vertex positions at rest, keyed poses and **off-keyframe** times; compare to the core field/pose oracle, including equivalent physical poses under different clip periods and changed joint domains. Verify neutral bind/rest correctives, deterministic additive correction composition, and no double rigid carry. Run independent Blender/Cycles imports and inspect paired corrected/uncorrected images at matched poses/camera/light plus motion GIF; record actual silhouette, seam, self-intersection and knee/hip crease findings. Treat numerical checks and visual quality as separate gates. Do not claim this fixture exists or passes until source, tests, exports and images are produced. Keep PR #47 draft until required gates pass.

## Existing architecture (verified on `main`)

- `ir::JointNode` is the existing articulated identity: id, parent, kind, pivot/axis, rest DOF, coupled drivers, travel curve and source/placement metadata. `rigmath::Joint` is its pose subset; `anim::rest_node_transforms` and `GltfClip` already produce glTF-compatible joint-local rest transforms and animated node TRS. **Do not invent a second skeleton.**
- `ir::PartNode` stores symbolic `geo` and ownership. The `realize_value` mesh is **sampled realization**, not a source value. `Mesh` includes triangle provenance and per-triangle texture-space mappings; this is not an all-purpose persistent surface-parameterization API.
- `aitna-wasm/src/realize.rs` is also the native CLI GLB writer. It currently writes joint scene nodes and rigid mesh ownership, but no `skins`, `inverseBindMatrices`, `JOINTS_0` or `WEIGHTS_0`. Textured parts duplicate POSITIONs by **material-ordered triangle corners**, and untextured parts retain shared vertices. Any skinning lowering must follow the same duplication map.
- Rest-pose travel joints have a special distinction: `anim::rest_node_transforms` uses the exact authored pivot/axis, while animated travel uses canonical polyline sampling. Bind calculations must match the actual exported rest-node hierarchy, not assume sampled travel transforms equal rest.
- The wire model is `aitna_ir 6.x` with exact-coordinate support and strict Python/Rust parity; added authored data needs coordinated Python + Rust IR emission and an explicit compatibility/version decision. An optional Rust-only field is **not** a completed language feature.
- Existing tests in `rust/aitna-wasm/tests/realize_glb.rs` cover node animation and GLB containers but not decoded skinned vertex positions or an independent skinning evaluator.

## Reconcile the prior design sketches

- `agent-plans/2026-08-14-soft-tissue-envelopes.md` sketches **implicit pose-dependent iso-surfaces**, bone-radius profiles, parent-edge-local blending, comparison between exact posed envelope and exported approximate skin, and client-side raymarching. It is unratified. Its exact/reference-vs-export comparison and geometric domains are valuable for quality review, but an implicit envelope is *not equivalent* to a user-authored fixed-rest skinned surface. Neither should subsume the other.
- `agent-plans/2026-06-30-animation-carry-unification.md` specifies portable scene-node TRS, glTF skins and morphs, plus offline rebuild behavior and loss diagnostics. Preserve its named-clip and rigid attach/carry semantics. Its claim that the authored animation surface is limited to portable glTF runtime channels is superseded **for this proposal** by the newer engine-agnostic denotation/export-separation principle; this is a **design conflict for review**, not an already ratified change.
- Existing *one-word-one-meaning* warning: `skin` as a source head could mean either the authored implicit envelope or a glTF skin representation. Defer source spelling until semantic types, naming study and ratification.
- `agent-plans/2026-08-01-resolution-invariant-denotation.md` makes **authored sampling** a semantic choice but **default sampling** an exporter choice. Skin weights should be defined over a stable rest-geometry domain. A bare per-vertex array defined only after tessellation is not the abstract value.

## Proposed Phase 1 semantic boundary (needs review)

A `SkeletalBinding` is attached to an existing part's rest geometry and references **existing joint IDs**. For each continuous rest-geometry point `x` it defines a finite, ordered set of nonnegative scalar influence functions `w_j(x)`, summing to one. Zero-coverage, unknown IDs, non-finite functions, duplicate IDs and unrepresentable influence counts must be diagnosed; no silent fallback to rigid ownership. The initial generic implementation can accept a small **unratified internal** algebra of spatial fields (constant, oriented ramp, complement, product), which is evaluable at any realization density. It is not syntax and not a definitive surface-chart model.

LBS evaluated in the part's rest/global mesh space:

```
D(x, q) = Σ_j w_j(x) · [ J_j(q) · J_j(rest)⁻¹ ] · x
```

where `J_j` are consistent joint *world* frames in the same space. A bind pose may be a declared snapshot other than the authored rest pose later; do not assume `DOF=0`. The exported glTF mesh node must use the correct bind-space conventions. An existing rigid `owner` and an articulated binding must not both drive the same geometry: define explicit precedence or reject the combination.

### Phase 1 work breakdown

1. Introduce and test an engine-independent, geometry-sampling-independent influence evaluator and LBS oracle. This can land **without source syntax or wire changes**, allowing review of the value semantics and validation rules.
2. Review the binder's domain: rest-point coordinates are an immediately reproducible intermediate, but named chart coordinates and source-specific region fields are preferable where they survive composition. Evaluate how `Geo::Xf`, copies/joins and face provenance affect domain ownership.
3. Add the proposed binding to **both** Python/Rust compiled IR with source identity, decide wire minor/header and migration behavior, and test byte/parity behavior. Only then ratify a minimal source-language representation.
4. Extend the **production** GLB writer (not the research exporter): `skins`, rest inverse-bind matrices in glTF column-major order, joint indices/weights for both shared and duplicated corners, and node placement without double applying rigid ownership. Preserve existing material/UV/normals work.
5. Independently decode exported GLB buffers, reconstruct skeleton world matrices at rest and interpolated animation samples, and compare LBS vertices to the core evaluator with quantified f32 tolerance. Exercise native CLI and WASM paths and at least a human elbow/knee fixture.

## Phase 2 — correctives, only after skinning works

The target-independent corrective is an authored displacement field on the **same rest domain**, activated by explicit deterministic functions of existing DOFs:

```
D(x,q) = skin( x + Σ_k a_k(q) Δ_k(x), q )
```

The additive sum and morph-before-skin evaluation are proposed. The number/order/interpolation rules and neutral-pose behavior require review. glTF can bake animated morph weights per clip but does **not** implement arbitrary bone-pose → morph drivers on interactive poses. Report this loss; future Unreal-specific lowering may retain such drivers.

## Mandatory acceptance and quality

- Keep six fixtures from PR #46; the human elbow and knee (including deep flexion and twist) are non-negotiable geometric quality gates.
- Separate invalid rest-mesh folds from animated inversions; report local inversion, strain, section distortion, volume, and eventually global contact/silhouette.
- Never treat success of structural GLB validation alone as success of anatomical deformation. The research intentionally did not prove anatomy quality.
- No offline optimizer/training procedure is a semantic language primitive. It may produce valid `SkeletalBinding` and corrective values for the language.
- No new grammar head, forced anatomy category, self-healing voxels, or DQS mode in generic glTF v1.

## Open review questions

1. Should bindings reference source-chart domains per composed Geo leaf, named regions, or spatial rest-coordinate fields? What is the stable domain for CSG and SDF geometry?
2. Is the same binding portable across multiple instances with different placed transforms, or do source-relative/instance-relative fields require explicit coordinates?
3. What should the IR use for bind snapshot, non-joint transform nodes, and cross-asset bone references?
4. Is loss-reporting for exact implicit-envelope realization vs skinned approximate output an animation-tier review rule, a separate target report, or both?
5. How should rigid attach/carry interact with deforming hosts and corrective pose drivers in consumers that lack attachment-to-skinned-surface support?

**This document proposes implementation seams and records existing facts; it does not ratify syntax.**
