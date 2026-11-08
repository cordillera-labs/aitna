# Shared compilation quality targets and optimization policy

Status: **UNRATIFIED DESIGN SKETCH** (2026-11-08). Discussion only; no source syntax, CLI interface, defaults, or optimization strategy ratified.
Scope: Aitna source -> geometry/material/animation lowering -> exported assets and optional rendering.
Motivation: Agent-native authoring requires a short, measurable source-to-visible-result loop without sacrificing exact analytical source semantics.

## Principle

**Analytical source meaning is invariant under quality settings.** A quality configuration controls approximation, evaluation, baking, representation and rendering budgets. It must not redefine shapes, poses, materials, rest-chart identities, seating, corrective response semantics, or topology rules. Canonical authored fields and trajectories remain continuous expressions, not vertex arrays or Fourier coefficients. Sampled arrays are permitted as output artifacts and intermediate caches.

The same quality configuration is used by the compiler, CLI and IDE. Every option has a built-in, documented, sane default. A source with no quality declarations or flags must compile and render normally.

## Configuration model and precedence

A single typed resolved configuration is built from:
1. Compiler-provided defaults, versioned and documented.
2. An optional named `quality` definition in the Aitna source (or a selected definition when multiple are present).
3. Explicit CLI or IDE overrides, using the same keys, units, types and validation rules.

Only explicit overrides win; absent options inherit. The CLI and IDE must not maintain independent sets of defaults or normalization logic. CLI/IDE may select a named source definition and override individual fields. The effective configuration, including provenance of overrides, is recorded in diagnostics and build metadata. Export reproducibility also records compiler version, optimization implementation and relevant platform/backend versions.

Illustrative, **not accepted grammar or defaults**:

```aitna
quality preview {
  geometry_error: 0.002
  animation_angle_error: 0.005
  animation_position_error: 0.003
  texture_resolution: 512
  render_samples: 16
}
```

An illustrative CLI shape is `aitna export scene.aitna --quality preview --quality.animation-angle-error 0.002`; actual naming, dimensional units, and spelling require grammar/API review. IDE should present the same options and the fully resolved values.

## Hard accuracy limits versus soft performance preferences

**Hard constraints**: explicitly specified maximum geometric deviation, animation angle/position error, topology validity, texture fidelity, and other correctness guarantees. If an implementation cannot prove or adequately validate a requested hard bound, emit an explicit diagnostic (or fail when strict verification is requested); never silently relax the bound to meet a deadline.

**Soft targets**: preferred build time, output size, memory use, render samples, and preview responsiveness. The optimizer may choose among algorithms while respecting hard constraints. An optional optimization objective may prioritize latency, fidelity, file size or a balanced policy; all choices must be observable and overridable.

Avoid prematurely inventing universal numerical defaults: tolerances require physical units and model scale; some visual metrics have no reliable proof method yet. Define per-option units, domains, default rationale and verification level before ratification.

## Shared optimization pipeline

- **Geometry**: adaptive tessellation of continuous rest-domain fields; preserve watertightness, chart identity, material alignment and rest-seat ordering. Geometry deviation and normal/silhouette metrics are distinct.
- **Skinning/correctives**: sample authored continuous masks and additive pose-dependent corrections only during lowering; preserve correction dependence on resolved physical joint coordinates, not time. Record sampling and deformation error separately.
- **Animation**: author exact typed `ease:` or `trajectory:` functions; select direct evaluation, expression simplification, periodic Fourier approximation, adaptive keyframe sampling or other lowerings based on target and measured error. Fourier is an optional compiler strategy, **not** canonical source semantics. Avoid fitting periodic Fourier to discontinuities or sharp contact transitions without error checks. Validate loop seams and off-keyframe behavior.
- **Materials/textures**: retain authored surface-field meaning; choose texture resolution and baking strategy under spatial/material error targets.
- **Rendering**: allow preview/final rendering choices (samples, resolution, backend) while distinguishing visual rendering settings from asset correctness.

For constrained motion, joint-angle tolerance alone does not bound foot sliding or end-effector error. Support future optional task-space metrics (e.g., planted-foot drift, world-space contact or silhouette) with clearly stated validation domains and verification methods; don't pretend a generic compiler can infer every contact constraint.

## Measurement and agent feedback

Instrument parse/typecheck, IR construction, geometry generation, field evaluation, skin/morph baking, animation sampling, texture baking, export, renderer startup/import and rendering. Report wall time, peak memory where available, output bytes, sample/keyframe counts, optimizer selected, requested bounds, measured errors, validation coverage and warnings. Make the report machine-readable for agent iteration and human-readable in the CLI/IDE.

Distinguish **guaranteed bounds**, **sampled estimates**, and **unmeasured quantities**. A green GLB schema test is not a Blender/Cycles visual quality result.

## Implementation sequence (proposal, not authorization)

1. Inventory existing quality knobs/defaults and establish a single typed resolved-config representation without changing current semantics or output.
2. Expose named source definitions plus CLI/IDE overrides, validation, diagnostics and provenance; test precedence and no-config compatibility.
3. Add per-stage timers and machine-readable quality report; benchmark the actual six-DOF leg and organic arm from source to independently rendered images.
4. Add one bounded optimization at a time, starting with adaptive animation sampling versus exact evaluator, then test Fourier with shared harmonic recurrence only when profiling justifies it.
5. Expand geometry/material/error budgets and task-space constraints after their measurement semantics are defined.

## Open design questions

- Are quality definitions source-local, reusable/importable, or both? How is a default selected if several exist?
- Which tolerances are absolute world units, relative to object scale, angular, screen-space, or perceptual?
- Should build time be a soft objective only, or can users request a hard deadline with explicit partial-output behavior?
- What is the exact failure policy when a requested bound cannot be established rather than demonstrably violated?
- How do IDE interactive preview overrides remain visible and reproducible in subsequent CLI exports?
- What guarantees can be validated without an independent renderer, and which require image-space acceptance gates?

This sketch does **not** change the priority of trajectory implementation, strict CI/render gates, or rest-field and pose-corrective semantics in PR #47.
