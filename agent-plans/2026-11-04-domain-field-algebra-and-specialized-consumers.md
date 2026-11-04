# Domain-field algebra and specialized consumers: a long-term simplification of Aitna

**Date:** 2026-11-04  
**Status:** LONG-TERM DESIGN NOTE / UNRATIFIED. Architectural direction for review, not approved source syntax, an IR revision, or permission to reinterpret established features.  
**Scope:** Unify the overlapping coordinate, chart, sampling, field and frame mechanisms behind surface materials, UV mapping, relief, `@`, anchors, seating, skin weights, sculpting and pose correction while retaining specialized denotations and consumers.  
**Immediate constraint:** The ongoing PR #47 integration of source-authored `displace` and pose-driven `correct` must continue; this plan should help those features be the first real users of shared machinery, not divert the work into a rewrite.

## 0. Thesis and criterion for success

**Aitna has two complementary, ordered mathematical structures:**

1. **Geometry algebra** says *what geometric entities exist*, how they combine, where their boundaries and regions are, and what structure/provenance survives an operation.
2. **Domain-field algebra** says *what typed quantities vary over those entities*, which coordinate views they read, and how such quantities compose.

A **specialized consumer** interprets a field for one purpose: material appearance, rest-surface displacement, pose correction, joint influence, chart placement, contact solving, bounded relief, or a backend export. The consumer owns its own invariants. The field core does **not** become a universal material/mesh/rig/Boolean engine.

The practical test of this abstraction is not whether all code mentions one trait. It is whether previously different features can consume **the same field value with the same meaning**, and whether deleting redundant evaluators actually reduces conceptual and implementation complexity.

This must preserve the ratified Aitna principles:
- Source + typed IR denote analytic, backend-independent intent. Unless expressly authored, tessellation/bake resolution is a consumer choice.
- Existing appearance `Texture` laws (including surface-sample view union and one root mapping), material defaults and UV semantics do not silently change.
- `emboss`/`engrave` still mean bounded geometry / Boolean relief, not an automatic alias for `displace`.
- `@`, joints and mounting retain their established frame/axis/seat laws. A surface field abstraction cannot erase the mechanical relationship between parts.
- Python reference and Rust core must agree; goldens and normative `spec/` are not casually rewritten by a design document.
- A result that requires a different topology, invalid field domain, unsupported pose driver or unsupported realization must diagnose its limit rather than silently approximating the authored semantics.

**Central equation:** for a domain `D` and typed codomain `V`, a field is mathematically `f : D -> V`. A chart is one coordinate view into `D`; a texture, sculpt, weight mask, frame or corrective is a field *interpreted by a particular consumer*. Field algebra is broader than *surface fields*: paths and perhaps volumes can share it where their laws really align, but stable surfaces are the immediate implementation priority.

## 1. Existing implementation inventory: where overlap appears

This is a **code-guided survey**, not a claim that every module is redundant or has been deeply profiled. Paths below are the concrete implementation seams as of the main branch on 2026-11-04. Many contain parity-sensitive arithmetic and established failure paths that must not be erased.

| Existing concern | Representative code | Currently specific | Plausibly shareable substrate |
|---|---|---|---|
| Surface charts / parameterization | `rust/aitna-core/src/chart.rs`, `aitna/bpy/chart.py` | Surface kinds, `Domain::{Bounded,Periodic,Poles}`, mapping and frame sampling, capability checks | Domain addressing, periodic/seam behavior, position, normal/tangents, metric and transform laws |
| `@` along a path or on a surface | `rust/aitna-core/src/eval.rs`, `rust/aitna-core/src/compile.rs`, `aitna/bpy/evaluator.py` | An expression produces a point/frame; compiled `mount_kind` / `mount_value` and bases, source references | `sample(domain,address,views)` / frame and derivative fields; shared path/surface query API |
| Placement, anchors and seat inset | `rust/aitna-core/src/seat.rs`, `rust/aitna-core/src/relations.rs`, `rust/aitna-core/src/compile.rs` | Contact geometry, `SeatHost`, exact meridian/root solving, mates, rig/part attachment rules | Point/frame/normal, local chart footprint, geometric views, stable address and provenance |
| Relief, emboss and engraving | `rust/aitna-core/src/relief.rs` and `eval.rs`, `aitna/bpy/evaluator.py` | `MarkGeom`, `Footprint`, `relief_mesh`, interacting-mark arrangement, `Geo::MeshData` and CSG, post-relief seating height | Chart-domain footprint/mask, path-shaped support, signed height fields, field sampling and stage resolution |
| Texture leaves / procedural patterns | `rust/aitna-core/src/texbake.rs`, `aitna/bpy/render.py` | Image tiles, pattern kernels, colour encoding, PBR channel bake and bitmap output | Typed scalar/colour field expressions, view binding, coordinate pullback, sampling |
| Material mapping / decals / finish | `rust/aitna-core/src/finish.rs`, `aitna/bpy/render.py` | Slots, material identity, `uv:chart`/`box`/`generated`/`triplanar`, decal layering, per-corner mesh UV | Same domain/view resolution and field sampling as sculpting; consumer-specific projection and image packing |
| Selectors and identity | `rust/aitna-core/src/select.rs`, `rust/aitna-core/src/region.rs` | Mesh-face and provenance selectors, region topology and component membership | Stable domain/region identity and provenance for fields; **not** a blanket replacement for selection semantics |
| Skeletal binding / corrective research | `rust/aitna-core/src/skinning.rs` and `authored_deformation.rs` on PR #47 | Skin normalization, bind matrices, joint IDs, GLB palette limits, pose/morph lowering | Nonnegative rest-domain scalar fields, vector displacement fields and explicit pose-domain fields |
| Rig and animation | `rust/aitna-core/src/rigmath.rs`, `anim.rs`, `aitna/rigmath.py` | Joint DAG, constraints, axis/frame laws, evaluation of DOFs, clips/timebase | Frame queries for connection points and pose-domain field evaluation; **not** a field replacement for the joint graph |
| Realization / export | `rust/aitna-core/src/realize.rs`, `rust/aitna-wasm/src/realize.rs`, Blender adapter | Sampling density, Boolean mesh, normals, GLB buffer packing, animation channels | A common request protocol for sampling typed fields at stable domain addresses |

**Specific duplication or drift risks visible today:**

- `chart::Chart::sample` returns a position and oriented frame; `compile.rs::sample_mount_basis` also forms finite-difference bases for `@` placements. They share geometric information but not necessarily a single derivative contract.
- `relief.rs::relieved` already treats accumulated footprints as an additive signed height evaluation **on the original chart**, while `relief_mesh` separately constructs relief meshes for Boolean application. This is a concrete candidate for sharing the footprint/height semantics, but their distinct realization and bit-level ordering are material.
- `texbake::sample` / `sample3` implement pattern readings, while `finish` resolves per-slot projection and chart/mapped UVs. Under the ratified composed-appearance plan these are one surface-sample/view model; the field core should strengthen that model, not invent a separate one.
- `seat::SurfaceSample` and `chart::Frame4` both convey positions and bases with different consumer metadata. This may be an adapter boundary rather than a reason to merge the structs blindly.
- The experimental `skinning::WeightField` reimplements an elementary scalar algebra (constant, ramp, complement, sum, product) whose mathematical operations overlap with appearance masks. Its normalization and joint-coverage checks, however, belong in the *skin consumer*.
- Many call sites have separate notions of rest/current position, source identity, chart coordinate and exported mesh corner. A single explicit mapping between those notions can remove real classes of bugs.

**Name collision warning:** `rust/aitna-core/src/exact_field.rs` already implements **algebraic number fields**, a separate mathematical structure. Do **not** rename, merge or repurpose it as the surface/domain field evaluator; choose a precise implementation name such as `domain_field` only after a module-level audit.

## 2. Architecture boundaries

```text
Author's Aitna source and geometry values
                 |
       ┌─────────v───────────┐
       | GEOMETRY ALGEBRA    |
       | solids, paths, CSG, |
       | lofts, sweeps,      |
       | groups, provenance  |
       └─────────┬───────────┘
                 | exposes named domains and placements
       ┌─────────v───────────┐
       | DOMAIN + CHARTS     |
       | identity, regions,  |
       | chart views, metric,|
       | seams, frames       |
       └─────────┬───────────┘
                 | context for fields and sample requests
       ┌─────────v───────────┐
       | TYPED FIELD ALGEBRA |
       | constant, map, +, *,|
       | mask, pullback,     |
       | compose, sample     |
       └─────────┬───────────┘
                 |
       ┌─────────v──────────────────────────────────┐
       | SPECIALIZED CONSUMERS                      |
       | finish | displace | correct | deform        |
       | relief | @ | seating | joint construction  |
       └─────────┬──────────────────────────────────┘
                 |
       ┌─────────v───────────┐
       | REALIZATION         |
       | preview, Blender,   |
       | mesh/CSG, GLB, IR   |
       | sampling/baking     |
       └─────────────────────┘
```

This is a **logical layering**, not a literal procedural pipeline. A consumer such as `displace` produces a *new geometry embedding* on an existing stable domain; an explicit topology-changing consumer may produce a *new* domain with its own provenance. A joint pose may be queried directly; a material may sample a rest or posed view. These are legal, typed edges in a dependency DAG, not unrestricted calls between layers.

The layers should each have a narrow ownership rule:

### 2.1 Geometry algebra owns existence and topology

The geometry value says what a part is, what kind of surface or path it has, and how selection/provenance behave under transform and composition. A Boolean may split or destroy a region; it is not merely a scalar field update. Solid geometry and exact path mathematics should keep their own well-founded operators.

**A field can change the embedding of a valid domain** when a consumer defines that operation. It cannot invent a stable surface identity after an arbitrary topology-changing Boolean without a provenance rule.

### 2.2 Domain core owns addresses, charts and coordinate views

A `DomainRef` conceptually includes:
- stable source/instance identity and a region or component identifier;
- domain dimension/kind (path, surface; volume later);
- membership and boundary/singularity information;
- available charts and transitions, including periodic identifications;
- provenance from the geometry expression, not incidental mesh triangles.

A `DomainAddress` identifies a point on that abstract domain. A chart maps `χ : U -> D`, so `(u,v)` is a *coordinate* for an address rather than its entire identity. Multiple coordinates can refer to the same point. At periodic seams, `χ(0,v) = χ(1,v)` for a closed axis, and overlapping chart transition maps must agree where both are defined.

Domain *geometry views* are separate queries: `position_rest`, `normal_rest`, `tangent_rest`, `metric_rest`, `position_sculpt`, `normal_sculpt`, `position_posed(q)`, etc. Not every domain or stage supplies every view. `chart::Domain::{Bounded,Periodic,Poles}` is a useful starting inventory, not a complete abstract domain specification.

A frame is a typed geometric value derived from a sample, not an alias for the chart address. Surface frames, tangent bases, unoriented normal ambiguities and joint axes require explicit orientation conventions and physical units. Under a nonuniform transform, directions, covectors (normals), physical radii and metrics transform differently; one generic `multiply coordinate by matrix` rule is not enough.

### 2.3 Field algebra owns pure typed expressions, not their effects

Proposed conceptual representation — **not approved Aitna source syntax**:

```text
Field<Domain, Value, RequiredViews, EvaluationStage>

f : D -> V

FieldExpr =
  constant(value)
  leaf(domain/view, kernel_or_pattern, parameters)
  compose(operation, operands)
  pullback(field, mapping)
  restrict(field, region)
  transform_values(field, declared_frame_or_unit_mapping)
```

`Domain` defines where the function exists; `Value` supplies its operations and units; `RequiredViews` is the union of views demanded by its leaves (matching the already-ratified appearance law); `EvaluationStage` prevents reading a value before it exists.

The actual Rust/Python representation need not use a generic type parameter for every column. A compact tagged DAG with typed nodes and a checker-maintained view/stage effect is an acceptable realization if simpler and more portable for the IR. Neither source semantics nor wire should include a baked vertex list or an arbitrary raster resolution.

Field algebra should provide as little as necessary:
- Constants and pointwise arithmetic when the value types permit it.
- Type-safe mask complement, scale and combinations, with explicit behaviour outside a range.
- Pure coordinate composition / pullback, restriction and patch composition.
- A small family of analytic leaves: existing texture patterns, geometric quantities, linear/smooth ramps, compact-support brush kernels.
- Explicit unit/frame conversion, differentiability and capability information where a consumer requires them.
- A deterministic `evaluate(field, address, context)` entry point, independent of mesh topology.

**Do not put in the field core:** material colour-space encoding, mesh Booleans, bone-palette normalization, seat inset solving, skinning matrices, animation-clip baking, texture atlas allocation, IDE brush UX or solver fitting. Those are specialized algorithms consuming, authoring or lowering fields.

### 2.4 Consumers own denotational meaning and constraints

| Consumer | Reads | Owns uniquely |
|---|---|---|
| `finish` | Colour/scalar/mask fields over surface samples | Material identity, PBR channels, layer order, alpha/colour encoding, image/atlas/export |
| `displace` | Signed Distance or rest-frame Vector field | Rest-surface embedding modification, normal recomputation, fold and self-intersection diagnostics, permissible chart/provenance |
| `correct` | Rest-space vector field and pose-domain activation field | Morph-before-skin addition, neutral-at-bind rule, joint+DOF identity, pose response law, live-driver export warnings |
| `deform` | Rest-domain nonnegative influence fields | Named joint coverage, normalized weights, binding frames, GLB four-slot lowering and errors |
| `emboss`/`engrave` | Chart footprint, signed height / region masks | Raised/cut bounded geometry, interaction arrangement, CSG, face identity, material and relief seats |
| `@` / placement | Domain address → point/frame and derivatives | Source syntax / frame extraction / reference manifest; does not change geometry by sampling |
| `attach`/`joint` | Point/frame/normal/seat views, rigid part identities | Mating/contact, rig graph, articulation rules, instancing, parent dependencies |
| Realizers | Evaluations of continuous values at chosen samples | Mesh detail, triangle and UV packing, GLB accessors, approximation error and backend compatibility |

The consumer distinction matters: saying `@` and `finish` both use the field evaluator does **not** imply they should be the same language operator. One extracts a frame for placement; the other applies material to a selected region.

## 3. Algebra laws worth unifying

A good shared evaluator should make laws visible and testable. For a well-defined reparameterization `φ : U' -> U` and field `f : U -> V`, define pullback `φ*f = f ∘ φ`. Then:

```text
φ*(f + g)       = φ*f + φ*g
φ*(m · f)       = (φ*m) · (φ*f)
φ*(constant c)  = constant c
(φ ∘ ψ)*f       = ψ*(φ*f)
id*f            = f
```

The equalities are **denotational**, over compatible field value types and valid mappings. Floating-point evaluation may have different association/order and rounding; tests should distinguish mathematical laws within stated tolerance from byte-exact compatibility where already promised.

Specific laws:
- **Shared address:** evaluating the same field at the same domain address returns the same value for `finish`, `displace` and `correct` support, independent of output mesh resolution.
- **Seam consistency:** two chart coordinates naming one surface address yield equivalent values and compatible transformed tangent frames. Periodic brush distance must wrap in the **surface metric**, not merely in UV units.
- **Transform naturality:** changing a part's world placement does not alter a rest-chart-anchored scalar mask. A physical brush radius follows an explicitly transformed metric; normals transform as covectors. Negative scale / orientation reversal must have defined rules.
- **Source-space stability:** the domain's address is not reconstructed from glTF vertices, generated UV triangles or Boolean meshing accidents.
- **View-set union:** a composite field's required views are the union of its leaves' required views; consumers reject unsupported views by name. This reuses the ratified appearance law, not a competing mapping policy.
- **Stage safety:** a field used to define `X_sculpt` cannot implicitly read `X_sculpt`'s resulting curvature/normal; posed appearance may deliberately read it later.
- **Physical typing:** `mask × height` is a height; `mask × rest-vector` is a rest-vector. Distance + colour and rest-vector + posed-world-vector require explicit conversions or error.
- **Pose—not time:** a corrective activation at a fixed resolved joint/DOF pose `q` has one value regardless of which animation, time, clip range or playback speed supplied `q`. A DOF's changed allowed bounds do not remap its physical-coordinate response.
- **Neutrality:** the evaluated corrective at declared rest/bind pose is zero or raises a diagnosed error; the geometry consumer cannot patch this by resetting exported morph weights.
- **Determinism:** the same symbolic field, domain mapping, parameters and stage produce the same reference result subject to existing arithmetic laws. Do not reorder existing relief folds or exact seat arithmetic as an accidental refactor.

**Deliberately not a law:** a general `displace` surface is globally embedded, manifold, non-self-intersecting or topology preserving for arbitrary height. Those require separate validation. Likewise, mapping a field across a Boolean is not automatically defined.

## 4. How the hard cases become clearer

### 4.1 One brush mask for multiple uses

Let `m : S -> [0,1]` be the mask from a path brush, where `S` is the named original rest-surface domain.

```text
normal_height(u) = 0.02 metres · m(u)
roughness(u)     = 0.50 + 0.18 · m(u)
colour(u)        = mix(base, scar, m(u))
elbow_delta(u)   = 0.03 metres · m(u) · N_rest(u)
```

All consumers evaluate **the same `m`** at the same surface address. The mask's chart metric, seam and footprint are decided once. The three consumers may still have different validations, and the corrective also multiplies by a separate pose activation.

### 4.2 Sculpt and texture mappings stay aligned by identity

For rest embedding `X_0 : S -> R³` and signed normal displacement `h : S -> Distance`:

```text
X_sculpt(u) = X_0(u) + h(u) N_0(u)
paint(u)    = colour(u)
rough(u)    = roughness(u)
```

The **same `u ∈ S`** names the surface before and after the sculpt. This is the answer for surface-anchored paint and sculpt alignment: no post-export UV reprojection is needed. An object/rest-space or posed/world-space pattern may instead read a different **explicit** geometry view through the same sampling context; the choice is part of its meaning.

Caveats: physical area/length may change under deformation, so pigment stretching, solid pattern behavior, posed curvature and whether a texture follows cuts are separate policies. A shared algebra makes these visible; it does not solve them by fiat.

### 4.3 `@` is evaluation, not a second geometry language

A surface-address query is conceptually `sample(S,(u,v),position+frame)`; a path query is `sample(P,t,position+tangent/frame)`. The familiar `@` expression is the existing author-facing operation that requests such a sample. It should stay concise and continue to return the established value type.

This provides an audit target for `compile.rs::sample_mount_basis`, `eval.rs` chart access and `chart.rs` sampling. Reusing one evaluator is good; changing finite-difference bounds, analytic path length, exactness tier, singular handling or wire placement bases without matched Python/Rust tests is not.

### 4.4 Relief has both a field view and a topology effect

Existing relief has two interlocking but distinct operations:

1. Evaluate footprints, masks and additive signed heights over an original chart; this is a field-like concern that should share metric, local frame and support kernels with brushes and sculpting.
2. Realize the raised/cut region as bounded geometry and combine via Boolean; this is **not** equivalent to modifying a height field of the original surface. It changes sidewalls and can change topology.

Similarly, `relief::relieved` computes height for seats in a later phase. It may eventually read a common post-relief geometric view, but the existing accumulation ordering, containment tolerances, mixed-mark arrangement, material identity and seat geometry are normative and must survive migration. A new field kernel does not license treating `engrave` as a smooth negative sculpt.

### 4.5 Joint connections consume frames, not merely scalars

The same chart/field sample can provide an anchor position, normal and tangents. But a joint constructor must still resolve:
- parent/child part identity, instance namespaces and articulated topology;
- axis handedness and DOF sign/mirroring;
- contact/mate/inset and collision constraints;
- rest and posed transformations;
- whether a support point remains meaningful on a deforming surface.

Pose-dependent seats introduce an additional dependency: sampling a *posed* field can make the seat update each frame; sampling a *rest* field yields a bind placement. Neither should be an implicit universal default. A general field core should make the distinction possible without absorbing joint graph logic.

### 4.6 Paths, regions and volumes

A broader domain-field framework may support:
- `Path -> scalar/vector/frame` for variable radius, profile sweep, frieze, filament, travels and the scalar `@` case;
- `Surface -> scalar/vector/colour` for materials and sculpting;
- `Volume -> scalar distance/density` for implicit envelopes and eventually Boolean/SDF representations.

**Do not unify simply because the word “field” appears**. Path order, edge endpoints, chart atlas structure, volume orientation and zero-level-set topology are different constraints. Grow to these domains only after the stable-surface slice yields measurable simplification.

## 5. Evaluation stages, dependency graph and caching

A minimal semantic stage order:

1. **Source geometry**: analytic geometry, parts, source provenance, original charts/domains. Named surfaces are established from this stage.
2. **Rest-field definitions**: masks, profile fields, joint influences, rest geometry views and local frames; no later-stage reads.
3. **Geometry effects**: `displace` produces `X_sculpt` on a stable domain where legal; Boolean relief may produce additional geometry and provenance with explicit boundary rules.
4. **Rig resolution**: joints, connection frames, DOFs, constraints; evaluate resolved pose `q` independently of animation.
5. **Pose geometry**: `correct(u,q)` accumulates rest-space offset fields, then skinning produces `X_pose(u,q)`.
6. **Appearance**: `finish` evaluates its declared rest-chart, rest-object, sculpted or posed view; consumer checks for available views and unsupported runtime effects.
7. **Realization**: preview, Blender, GLB and other consumers select their own approximation, interpolation and baking policy.

This is a **partial order**, not a command to eagerly compute every field or a mandate that all materials read posed coordinates. A rest-chart material can be cached independently of current pose. A field reading posed curvature cannot. Dependency edges carry which values and stages the field uses; the evaluator rejects cycles rather than silently converging them.

Cache keys should be based on **field expression identity + domain/provenance + mapping/frame + relevant parameters + stage-specific dependencies + numeric/evaluation policy**, never merely on exported mesh density or a mutable UV array. Mesh/texture caches may additionally key sampling resolution. Avoid premature caches that would hide invalidations; add them only with benchmark and edit correctness tests.

## 6. Migration strategy: adapters before rewrites

**Guiding rule:** *No big-bang migration*. Preserve the published IR wire, existing source semantics, tests and Python/Rust parity as a baseline. Extract shared machinery in small slices, with back-to-back reference adapters. A “unified” API that cannot replace any existing code safely is an abstraction tax.

### M0 — inventory contracts and name the exact shared sample (design + tests)

- Document existing inputs/outputs for `Chart::sample`, `Seat::SurfaceSample`, `@` path/surface sampling, `texbake::sample3`, `finish` UV projection, relief footprint/height and PR #47 skin weights.
- Establish a small `SampleContext` vocabulary: stable domain address, requested views, source/instance frame and evaluation stage. Explicitly distinguish uncharted/unsupported/singular from a zero value.
- Write cross-backend probes for the **same** tubular/cylindrical sample through two consumers, including seams, chart subranges, mirroring, nonuniform scale and degenerate charts.
- **Exit:** a short compatibility table with known expected outputs and a common sample adapter. No syntax change or IR churn.

### M1 — minimal typed scalar field substrate (first actual reuse)

- Extract or adapt *only* common constant/ramp/mask/pointwise arithmetic and chart-address evaluation.
- The existing `Texture` tree / surface-sample view union is the compatibility anchor. Do not replace the already-ratified `Texture` model with a new, incompatible field sort.
- Connect the experimental PR #47 scalar `WeightField` semantics through a thin adapter or a shared engine where proofs and parity permit; weight coverage and normalization remain in `deform`.
- **Exit:** one scalar mask whose values match in appearance sampling and skin-weight evaluation at the same named rest address; two output mesh resolutions, field values invariant. Test both Python and Rust.

### M2 — `displace` integration: first geometric field consumer

- Implement a source-authored signed height field on a named chart, then a rest-vector displacement form when frames/units are settled.
- Keep the field expression and stable rest domain in the typed IR. Alter the *embedding*, not the chart's identity. Refuse unsupported ambiguous domains rather than approximating them from the realized mesh.
- Recompute visible geometry/normals through a chosen tolerance without changing authored intent. Demonstrate shared mask coordinates in material roughness/colour on the sculpted result.
- **Exit:** native source → GLB, low/high density; decoded positions/normals and matched renders; seam/metric/unit tests, deterministic updates and no regression to emboss/engrave.

### M3 — `correct` integration: pose-domain field consumer

- Author a continuous corrective spatial field and a separate response field of *resolved joint+DOF values*, **not of time** or percent-of-DOF-range by default.
- Validate neutral-at-rest, response units and instance-qualified DOF identity. Reuse the same spatial mask as a `displace` and `finish` expression when supported.
- Bake morph targets and nonconstant morph-weight clips in GLB without giving runtime players nonexistent live pose-to-morph semantics.
- **Exit:** two animations with different times/ranges reaching the same `q` yield identical corrective activation at that pose; widening allowed DOF bounds does not remap the response; independent off-keyframe GLB reconstruction, real paired renders.

### M4 — unify chart/`@`/placement sampling at a tested seam

- Route one call chain, preferably **surface `@` frame extraction**, through the shared domain sample interface while retaining the established output/frame/IR format.
- Make path `@` and joint placement use common address/frame queries where correct, preserving exact curve length, tangent conventions, instance identity, mirrored axes and seat inset solver.
- **Exit:** no observable semantic change, Python/Rust golden parity, no new sampling-density dependence, and deletion of at least one duplicate geometric sampling implementation.

### M5 — pull relief and material coordinate mechanics onto the core

- Reuse field footprints and signed-height evaluation behind relief placement; retain the existing symbolic `MeshData` + CSG and arrangement logic. Migrate `relief::relieved` only with a byte-order-sensitive golden comparison.
- For `finish` / `texbake`, centralize chart/solid view extraction and field composition, while leaving image decoding, PBR channel encoding, UV atlas, material layer order and export in material code.
- **Exit:** same mark mask can be inspected as a field where semantically valid, same seat/CSG result, matching Blender and native export visual/golden criteria. No unexplained UV seam or relief seat regression.

### M6 — optional widening, only if proven useful

- Add path fields for variable profile, travel and filament; investigate volume fields for implicit soft tissue separately.
- Add multi-chart atlas transitions and field restrictions/extensions only with clear topology/provenance laws and test fixtures.
- Allow higher-order field algebra or differentiation only if existing consumer requirements justify the cost.
- **Exit:** at least two independent consumers delete duplicate logic; otherwise retain specialized adapters rather than a general trait hierarchy.

**Priority clarification:** M0/M1 may overlap the immediate I0 milestone in [the unified surface-fields / pose-response plan](2026-11-04-unified-surface-fields-and-pose-responses.md), and M2/M3 are its real I1/I2 deliverables. The longer-term M4–M6 are **not** blockers for those exports. A pass of the Q0–Q7 numerical research probes does not satisfy an integration gate by itself.

## 7. Tests: measure simplification as well as correctness

A migration PR must report both **semantic preservation** and **real reduction of duplication**. Suggested gate matrix:

| Gate | Failure it should catch |
|---|---|
| Two-coordinate same-address field evaluation | UV seam discontinuity and chart reparameterization drift |
| Two consumers, same field | Mask sampled differently in geometry and material |
| Low/high tessellation source equivalence | Hidden reliance on vertex indices or mesh resolution |
| Rigid transformation and mirroring | Incorrect normal/frame/physical brush metric |
| Nonuniform scaling | Mistakenly treating normalized UV distance as metres |
| Rest vs sculpted vs posed geometry view | Circular field dependencies and sliding solid patterns |
| Multiple instances of same shape | Cross-instance field or joint identity leakage |
| `@` / joint / relief seat goldens | A refactor moved anchors or inverted normals |
| Relief overlap and Boolean goldens | Height-only approximation changed bounded topology |
| Numeric versus exact/symbolic parity | Changed accumulation/derivative order or backend-dependent value |
| Two animations, same joint pose | `correct` accidentally keyed to time or declared range |
| GLB independent decode off-keyframe | Correct source fields but incorrect morph/skin animation export |
| Runtime memory / evaluation benchmark | Generic field DAG introduced per-sample allocations or excessive dynamic dispatch |
| Source/IR backward compatibility | Existing source and golden wire changed without a ratified migration |

For each extraction report: how many duplicate branches/helpers disappeared; which public field semantics became shared; measured runtime/memory before/after; how many special consumer rules remained; whether Python/Rust behavior is within the established exact/ε contract. Fewer files and traits are not themselves a victory; fewer **independent coordinate laws** are.

## 8. Non-goals / hazards

1. **No “everything is a surface field” ontology.** Geometry topology, constraint graphs, camera/world-space effects, material channel rules, and Boolean kernels are not explained by a scalar function on one chart.
2. **No field-as-mesh representation.** GPU samplers, UV atlases and GLB morph arrays are lowered artifacts. The source/IR retains symbolic function identity and stable domains.
3. **No implicit interchange of rest/posed/world coordinate spaces.** Stable-address paint may stretch; solid rest-space paint may not. The choice must be declared by the field's views.
4. **No automatic chart regeneration that loses authored address identity.** Particularly not after a Boolean, selection, mesh join or different triangulation.
5. **No universal generic Rust trait before working adapters.** Enforce laws at the typed value/IR boundary and use explicit specialized consumers; optimize representation after performance measurements.
6. **No accidental new language semantics from a refactor.** Existing `@` spelling, texture mapping, relief/seat order and source-to-IR freeze survive until separately reviewed/ratified.
7. **No hidden evaluation of arbitrary poses by GLB alone.** The field model is stronger than glTF's morph-weight animation facilities.
8. **No false claim of “exactness” for approximate metrics or topology checks.** Curvature approximations, fitted brush basis, interpolation and mesh intersection diagnostics must state their error budget.
9. **No broad rewrite ahead of I1/I2.** The first shared field core should be justified by being used *now* to compile improved models, not by an indefinitely expandable type taxonomy.

## 9. Review questions before turning this into normative law

**Foundational:**
1. Is `DomainRef(part, region)` the authoritative field-domain identity, with charts as views, or must some local domains be independent of any one named surface (e.g. an assembled or shared seam)?
2. Can a chart-selected material/brush retain stable provenance across currently permitted transformations, nested instances, surface combinations and operations that leave topology unchanged? If not, where do we fail closed?
3. Should the source represent a named field asset as a new sort, use the existing `Texture` sort with typed range metadata, or make `Field<Domain,Value>` entirely an IR concept behind established constructors?
4. Which codomain operations should be overloaded, and which explicit (mask normalization, remap to Distance, rest-frame to world-frame conversion)? How are unitful numerical fields checked?
5. Which view reads belong to the original rest embedding versus the post-sculpt or posed embedding, and what cycles do we reject?
6. Should a chart expose exact partial derivatives / first fundamental form where possible, or a separately declared approximate metric? How does the physical brush radius work near poles and high distortion?

**Compatibility and implementation:**
7. Can `@` and seat consumers share a nontrivial implementation of sampled frame queries without changing the current byte-exact frame and finite-difference calculations?
8. Which `relief` footprint/height helpers can be factored out without changing the append-order fold or Boolean arrangement?
9. How does the new field evaluator reuse ratified surface-sample appearance and existing texture `TexOp` trees rather than creating parallel texture representations?
10. Where is the best first actual deletion of duplicated code? An adapter that merely forwards two incompatible coordinate rules does not qualify.
11. How will the cache invalidate a field that reads base geometry, sculpted geometry, a source parameter or a joint pose without rebuilding unrelated fields?
12. Can the new field sort preserve full instance-qualified joint/DOF naming needed by `correct` while leaving ordinary `animate joint` syntax intact?

**Outcome:** A ratification review should choose the minimal common sample and value laws, map them onto existing source/IR semantics, and only then promote them to `DECISIONS.md` and `spec/`. Track design decisions independently from implementation success; any unsupported migration remains in `DEFERRED.md` rather than silently redefining the language.

## 10. Related documents and intended retirement

- [Unified surface fields and pose-response correctives (2026-11-04)](2026-11-04-unified-surface-fields-and-pose-responses.md) — immediate I0–I3 design, especially physically keyed joint corrections.
- [Charted field sculpting and pose correctives (2026-11-04)](2026-11-04-charted-field-sculpting-and-pose-correctives.md) — analytic brush field and posed sculpt fitting.
- [Composed surface appearance (ratified 2026-10-21)](2026-10-21-composed-surface-appearance.md) — view-union / surface-sample mapping law, material composition.
- [Texture sort and mapping law](2026-10-18-texture-sort-and-mapping-law.md) — existing texture algebra, scalar/colour channels and compatibility.
- [Resolution-invariant denotation (ratified north star)](2026-08-01-resolution-invariant-denotation.md) — authored analytic geometry, backend-dependent sampling.
- [Soft-tissue envelopes](2026-08-14-soft-tissue-envelopes.md) — possible volume-domain/implicit reference, not a required subtype of skinning.
- [Deformation syntax candidate, PR #47](https://github.com/cordillera-labs/aitna/blob/feat/skinned-deformation-phase1/agent-plans/2026-11-02-deformation-syntax-evaluation.md) — relation spelling and checker concerns; do not confuse its initial “unimplemented” snapshot with subsequent experimental source-to-GLB progress.
- [Aitna engineering integration loop](https://github.com/cordillera-labs/aitna/blob/feat/skinned-deformation-phase1/LOOP_GOALS.md) — active implementation goals and evidence.

**Retirement rule:** This is a deliberately long-term architecture map. Move separately ratified laws into `DECISIONS.md` and normative `spec/`, turn completed migration slices into tested code and relocate completed portions to `agent-plans/completed/`. Leave unresolved multi-chart topology, volume fields or speculative generic traits as explicit open work; do not merge the whole document as one giant implementation requirement.
