# Aitna — Architectural North Star

> **Aitna describes what a 3D object is, not how it must be represented.**

**Status:** Architectural vision and design criteria, 2026-11-07. This document guides future proposals; it does **not** ratify new syntax, redefine existing operations, or claim that a native shader renderer is implemented. Normative grammar, IR and operational semantics remain in `spec/`; existing decisions remain in `DECISIONS.md` until individually revisited.

## Purpose

Aitna is a language for **authored, composable, typed, mathematically coherent 3D form**, with the long-term goal of making models *executable, inspectable mathematical programs*. A source program should preserve the meaning of parts, frames, constraints, materials, geometry, pose and relationships rather than treating an exported surface representation as the object itself.

The distinction matters particularly for agent-generated modeling. A human polygon-modeling workflow often iterates by manipulating vertices, edge loops, weight painting and baked assets. An agent can instead iterate on named parameters, equations, relationships and measurable constraints, evaluate the result, identify failures and revise the relevant semantics. Visual feedback remains important; it need not be the only feedback.

This does **not** make meshes obsolete. Triangles are effective for hardware rasterization, spatial acceleration, collision, simulation, editing, interchange and existing production workflows. They are an excellent **lowering** where appropriate. They should not be the *only* authoritative representation Aitna can ultimately express.

## Non-negotiable architectural commitments

### 1. One meaning, many lowerings

Aitna source and its checked, typed, backend-neutral IR define the model. A renderer, mesh generator or exporter chooses an execution strategy, not the object's meaning.

Backends may use triangle meshes, parametric patches, analytic intersections, distance fields, ray tracing, rasterization, GPU compute or hybrids. No single primitive representation—**including SDFs**—is the universal normal form.

Any change that requires a particular backend to guess the meaning of source syntax belongs in the language/IR semantics instead. Backend differences must be explicit, measured and diagnosed, never quietly substituted.

### 2. Standard-format export remains first-class

**Export to established formats is a permanent product commitment, not a transitional compatibility feature.** In particular, maintain and strengthen glTF/GLB for games, DCC tools, conventional renderers and practical adoption. Other standard outputs may be added when there is a sound use case and a well-defined semantic mapping.

Aitna proves its backend independence by lowering the *same* source to useful conventional assets **and** to alternative runtimes. A native renderer must not become a reason to weaken GLB quality, texture/material fidelity, animation fidelity, diagnostics, or interoperability.

Some runtime capabilities cannot fit a standard format unchanged. Exporters should choose an explicit target profile and honestly identify which semantics can be represented exactly, approximated within a stated tolerance, sampled/baked, or not carried. Strict export must not silently drop significant behavior. The author should retain control over permitted approximations.

### 3. Executable, state-dependent geometry is a target

Where the semantics allow it, geometry, deformation and appearance should be evaluable functions of authored parameters, space, pose, time and **typed, declared runtime inputs**. Their evaluation need not require CPU reconstruction of a mesh or rebaking of textures for every value change.

A native Aitna runtime/export target may package an optimized field/geometry program, material expressions, compiled GPU shaders, parameter layouts, bounds, animation laws, dependency information and provenance. Its exact representation and packaging are TBD. Native execution is **an additional target**, never a replacement for conventional export.

Avoid implying all changes are free: updating uniform parameters can be cheap; changing program structure, topology or a shader specialization may require recompilation or caching. The CPU may still manage scheduling, scene state, acceleration structures, physics and resource lifetimes.

### 4. Preserve semantics for agents and tooling

Named structure, coordinate domains, source provenance, constraints and relationships should survive compilation where meaningful. Models should be queryable beyond their pixels:

- surface position, normals, material response and deformation at selected coordinates and states;
- measurements, clearances, intersections and validity across bounded parameter/pose ranges;
- which expressions and parameters influence a region or measurement;
- diagnostics that identify the relevant source-level cause.

These capabilities enable an agent to **propose → evaluate → measure → diagnose → revise** rather than relying on hand editing an opaque mesh. Differentiation, sensitivity analysis and constraint solving may be added for mathematical subsets that actually support them; do not promise differentiability for discrete or topology-changing operators.

### 5. One language, target-specific capabilities

An analytic GPU backend should lower Aitna's existing typed expressions rather than introduce an unrelated hand-authored shader language. Capability checks must distinguish:

- **direct** semantics: the target implements the expression or surface faithfully;
- **lowered/baked** semantics: a conventional target materializes an equivalent or bounded-approximation result;
- **unsupported** semantics: the target rejects it with a precise explanation.

Do not have different backends accidentally reinterpret the same operator. Coordinate spaces, units, rest addresses, pose/time domains, numeric precision, topology and material colour spaces are part of the contract.

### 6. Measure performance, don't assume it

A mathematical representation is not automatically faster than meshes. Direct evaluation may save mesh allocations, CPU remeshing, texture baking and memory bandwidth for responsive procedural objects. It may also spend more GPU time evaluating expensive fields, tracing rays, handling divergence or computing gradients.

Evaluate against conventional, optimized mesh rendering under matched conditions. Measure CPU frame time, GPU frame time, latency of runtime parameter changes, peak memory, visual/geometry accuracy, acceleration-structure maintenance and shader compilation/caching cost. A hybrid backend may win.

## Example target architecture

```text
Aitna source
    |
    v
checked typed IR + explicit mathematical/coordinate semantics
    |
    v
shared optimization, capability analysis and bounded approximation
    |
    +--> standard exporters: GLB/glTF, future conventional formats
    |        meshes, skinning, morphs, textures, baked clips where needed
    |
    +--> native executable asset: optimized expressions + metadata
    |        analytic geometry / parametric surfaces / field evaluation
    |        GPU material and deformation programs / hybrid rendering
    |
    +--> reference evaluators and tools: measurements, probes,
             diagnostics, simulation interfaces, test oracles
```

This is a **conceptual** compiler architecture, not a declaration that every node in the diagram currently exists. Standard export and native rendering must be independently useful products of the same source.

## Relationship to current ratified decisions

Some existing Aitna decisions intentionally define **current** meaning or real-time behavior using the mesh reference implementation:

- `DECISIONS.md` ratifies the mesh-kernel and sampled-realization contract for the present port, including the ε-gate against the reference output. It cannot simply be replaced with idealized analytic SDF interpretations when those change output geometry or topology.
- `DECISIONS.md` also states E-ANIM's current browser/GLB strategy: animated parameters drive rigid transforms/material channels, and morphs lower to standard skin/morph/animation channels rather than arbitrarily rebuilding topology at runtime.

**Do not silently override either contract.** A future cross-representation semantics proposal must explicitly identify which operations already have independent mathematical denotations, which are currently defined by sampling/meshing behavior, and what it would mean to reconcile or version their semantics. A new native-runtime capability can initially support a smaller, explicitly checked subset without changing existing GLB behavior.

The project should not prematurely promise resolution-independent exactness for every construction: discrete meshing operations, topology-changing constructs, sampled path operators, externally sourced images and numerical precision require honest semantics.

## Practical implementation path

1. **Keep standard export healthy.** Continue closing GLB/source-to-asset and rendered-corrective integration gaps. No native-renderer experiment should block work on portable output.
2. **Unify evaluable field expressions.** Identify a shared typed mathematical subset across material texture trees, rest-space skin/displacement fields, analytic primitives and animation/response functions. Preserve original rest/chart coordinates and source provenance.
3. **Prove the smallest GPU backend.** Compile a defined material/field subset to WGSL and compare GPU samples against CPU reference evaluations over edge cases, parameter ranges and coordinate spaces. Record numeric tolerances.
4. **Add live deformation.** Evaluate continuous weight and corrective fields in vertex/compute shaders on a base mesh. Compare arbitrary off-keyframe poses with the source evaluator, not only sampled GLB clip frames.
5. **Prototype direct geometry.** Support bounded analytic primitives and a narrow SDF/implicit subset with conservative bounds and correct tracing; then compare against equivalent GLB/raster results. Add hybrid spatial strategies only when evidence warrants them.
6. **Define a native asset/runtime contract.** Only after successful experiments: executable package, input/state ABI, resource limits, caching, versioning, capability profiles, reproducibility and failure reporting. Preserve useful outputs for conventional engines.

## Acceptance criteria for architectural proposals

A proposed capability advances this vision when it can answer:

- What does the operation **mean**, independently of the realization strategy?
- Which source identities, coordinate spaces, domains and constraints must survive?
- How does a conventional exporter represent or approximate it, with truthful diagnostics?
- Can a separate evaluator produce independently checked equivalent results?
- Does this materially improve agent authoring/inspection, runtime responsiveness or portability?
- What is the measured performance/accuracy tradeoff, rather than the expected one?

The success criterion is **a more inspectable and executable model with more faithful lowering targets**, not fewer triangles at any cost.
