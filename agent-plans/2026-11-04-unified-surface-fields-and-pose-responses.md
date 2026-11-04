# Unified surface-field algebra and pose-response correctives

**Date:** 2026-11-04  
**Status:** DESIGN REFINEMENT / UNRATIFIED. This is a review target, not a ratified grammar or implementation claim.  
**Priority:** Connect charting, appearance, sculpted rest surfaces, skeletal influence, and pose-dependent corrective geometry with one typed field model. Integrate `displace` and `correct` into actual Aitna source-to-animated-GLB tests before new standalone modeling research.

**Long-term architecture companion:** [Domain-field algebra and specialized consumers](2026-11-04-domain-field-algebra-and-specialized-consumers.md) surveys the existing `@`, chart, texture, relief, seat and rig code paths, defines shared-core versus consumer ownership, and lays out a staged migration. Its later refactor phases are **not prerequisites** for the immediate `displace`/`correct` compilations.

**Initiating distinctions:**

1. A `correct` relationship is intrinsically about **pose-dependent geometry**, not an authored animation clip, keyframe, time, or playback mode.
2. Response activation should normally read the **resolved physical joint DOF value**, with its unit and identity, not the fractional progress through the DOF declaration's allowed range.
3. A chart gives a stable coordinate domain on which a **shared scalar/vector field algebra** can express texture masks, brush strokes, displacement and joint influence. Separate consumers give the same fields different meanings.
4. Respect Aitna's already ordered geometry algebra, resolution-independent wire, and the **ratified 2026-10-21 composed-surface-appearance** law. Do not replace its `Texture` semantics with a second, incompatible texture system.

## 1. Separate the pose function from animation

Let `S` denote the stable authored rest-surface domain of a part, `u ∈ S` a surface address, `q ∈ Q` the resolved rig configuration (joint DOF values), and `t` time.

- Rest sculpt: `D_rest : S -> RestDisplacement`.
- Corrective: `D_k : S -> RestDisplacement`.
- Activation: `A_k : Q -> UnitInterval`.
- Animation: `gamma : Time -> Q`, one optional source of poses.
- Export geometry at pose: `G(u,q) = Skin_q(X_base(u) + D_rest(u) + sum_k A_k(q) D_k(u))`, with displacement frames made explicit by their type.

Thus `G(u, gamma(t))` is only the **animation evaluation** of the more fundamental posed geometry `G(u,q)`. A new animation, a changed playback speed, a different keyframe density, or an interactive rig drive does **not** alter `G` at the same `q`.

### 1.1 Response binds to an actual DOF, not to a clip

A joint declaration such as:

```aitna
joint elbow = hinge lower on upper to:elbow_axis
  -> bend: angle in 0..2.5 rest: 0
```

has (at least) two distinct identities: joint `elbow` and local degree of freedom `bend`. The prior independent-joint animation distinction remains: `animate elbow ...` names a joint, NOT the local DOF `bend`.

A corrective response should address a **typed reference to the resolved DOF**: joint identity plus DOF identity, with stable instance namespace. Its value is the current joint angle/translation/ratio **after** independent or coupled drivers and the rig's constraints have resolved the pose. It must not look up an animation track called `bend` or `elbow`.

**Suggested spelling for review, not grammar:** `dof(elbow, bend)`. A field-access spelling `elbow.bend` may be more elegant but requires collision/scope review; do not silently turn independent DOF labels into globally animatable names.

### 1.2 Key response to unitful DOF values

Use the declared physical coordinate by default: angle measured in the rig's angular unit (currently radian-valued source angles), translation in distance, and a travel/ratio parameter in its native unit. A `response` curve is a function of that coordinate:

```text
A(q_elbow) = interpolate points
  0.00 rad -> 0
  1.45 rad -> 0
  2.10 rad -> 1
  2.50 rad -> 0.25
```

**Not** a function of:
- `t`, clip phase, keyframe index, or animation period;
- the normalized percent `(q - min) / (max - min)` of the joint declaration's allowed domain;
- the animation's declared sweep range, which can change independently.

Changing the allowed range from `0..2.5` to `0..2.8` therefore **does not remap the response** at `q = 2.1`. It only changes which poses are reachable. A rest-pose change is different: the checker must verify `A(q_rest) = 0` and ask for an explicit adaptation if the new rest value activates a corrective.

An explicit `normalized(dof(elbow,bend), in:domain)` operation could provide a relative range response, but would make the dependency on allowed ranges obvious. For mirrored limbs, the anatomy author's chosen DOF sign convention or an explicit coordinate mapping must determine correspondence; do not silently negate named DOFs based on joint labels.

### 1.3 Response interpolation and composition

Review the response constructor as a pure **pose-field** operator, separate from the surface-field operator. An initial conservative form can have ordered knots, unitless [0,1] activation and clamped, nonovershooting C1 interpolation. Define extrapolation explicitly (e.g. hold/zero/error), and preserve neutral activation. Do not use an ordinary spline that overshoots into negative or greater-than-one activation without diagnostics.

- One DOF: `response(dof(elbow,bend), keys:[...])`.
- Conjunction of poses: product of two response fields, `A_elbow(q) * A_twist(q)`.
- Multiple correctives: sum their activated rest displacements.
- Per-instance pose lookup must use the correct namespaced joint and DOF.
- Invalid DOF references, incompatible units, nonsensical knot order, nonfinite responses, or a non-neutral rest response are checker errors.

Changing animation timing must leave response values unchanged for identical pose values. The core tests should explicitly compare two clips with different periods/ranges that pass through the same `q`.

**GLB limitation:** glTF core does not have a general live joint-DOF-to-morph driver. Aitna's compiled clip can sample `A(gamma(t))` as morph-weight keys aligned with the actual joint channels, with measured off-keyframe error. It must warn that a freely posed GLB consumer needs a driver extension or equivalent runtime logic. This is a consumer limitation, not a reason to redefine `correct` as time-keyed.

## 2. One surface domain, reusable typed fields

A chart is **a coordinate view of an authored surface**, not the field's meaning and not a realized triangle mesh.

Use a stable surface domain `S = SurfaceDomain(part, region)`. A chart `chi_i : U_i -> S` maps coordinates `(u,v)` to surface addresses, with periodic/seam identifications, orientation, rest metric and frame. The geometry evaluator then maps `X_0 : S -> R^3`, and posed geometry maps `X_q : S -> R^3`.

The conceptual algebra is `Field<S,V>`: a function from named surface domain `S` to a value in a typed codomain `V`. Examples:

| Field type | Values / units | Consumed by |
|---|---|---|
| `Field<S,UnitInterval>` | Dimensionless mask or joint weight | Material masks, sculpt strength, influences, corrective masks |
| `Field<S,Distance>` | Signed physical height | `displace` in rest-chart normal direction |
| `Field<S,RestVector>` | Typed local tangent/normal offset | Vector sculpt and `correct` |
| `Field<S,Colour>` | Linear colour | Material channel |
| `Field<Q,UnitInterval>` | Pose activation | `correct ... when:` |
| `Field<S x Q,RestVector>` | Derived pose-dependent vector field | Sum of activated correctives |

These are mathematical concepts, **not mandated source sort names or generic syntax**. The checker must distinguish different value units and coordinate frames. The existing `Texture` sort and appearance-channel defaults remain compatible specializations/consumers, not a second disconnected algebra. The existing ratified surface-sample `sigma(x)` / view-union law describes how appearance leaves read geometry/UV/frame/curvature views; preserve that rule and factor out its shared field combinators.

### 2.1 The primitive laws

On a common domain, pointwise algebra follows the value sort:

- Sum `f + g` for matching codomain/unit/frame; product `mask * distance_field` has distance.
- Mask product, complement, clamp and smooth interpolation.
- Compose kernels, local compact-support bumps, shape-derived geometric fields, and brush path fields.
- Pull back through a chart or coordinate mapping: `chi*(f) = f ∘ chi`.
- Reparameterize through a valid chart transition without changing the authored meaning.
- Restrict a field to a region, or explicitly combine local patches through a stated overlap rule.
- Differentiate, sample or integrate fields only where the chart/metric differentiability permits it.

Key algebraic consistency: valid pullback commutes with pointwise operators:

```text
chi*(f + g) = chi*(f) + chi*(g)
chi*(m * f) = chi*(m) * chi*(f)
```

Thus a field authored as a tubular brush on a part can be reused after a chart reparameterization, without secretly changing its texture/algebra semantics. A conversion from height to normal displacement is a **typed operation using a chosen rest frame**, not an implicit arithmetic cast.

Smoothness matters: `min/max` are legal where the codomain allows them but generally lose differentiability at ties. The checker/realizer must make that distinction for geometry and normals. The fact that two functions are continuous does not prove that their displaced surface remains invertible or free of self-intersections.

### 2.2 A brush is one field, not three independent features

A brush creates, for example, a dimensionless mask:

```text
brush_mask : Field<arm.skin, UnitInterval>
```

That identical field expression may drive:
- sculpt height `0.025 * brush_mask` (metres);
- a colour blend `mix(base, scar_colour, brush_mask)`;
- a roughness variation `0.55 + 0.20 * brush_mask`;
- a crease's pose-corrective spatial support `brush_mask`;
- joint influence, if explicitly normalized with the other joint fields.

Do **not** add separate brush semantics for sculpting, painting and weights. The field's chart footprint, falloff, seam behavior, geometry provenance and coordinate mapping are shared. What differs is the consumer's typed interpretation and stage.

Brush footprints must use physical distance from the chart's **rest metric** (or an explicitly selected posed metric at authoring time). UV-radius alone is not a physical brush radius on a tapered ellipse. A viewport may use sampled triangles to find a hit, but stores the resolved chart address and continuous path parameters.

## 3. The texture mapping payoff, and its limit

Given a stable surface address `u ∈ S`, rest sculpture and pose alter the embedding `X(u)`, **not the address**. Consequently:

```text
sculpted geometry : X_sculpt(u) = X_base(u) + h(u) N_base(u)
paint colour      : colour(u) = mix(base, scar, mask(u))
roughness         : roughness(u) = r0 + dr * mask(u)
posed geometry    : X_pose(u,q) = Skin_q(X_sculpt(u) + corrections(u,q))
```

The paint follows the sculpt and the animation **by construction**, because both fields evaluate at the same `u`. No UV reprojection from a generated mesh is necessary for an intrinsically charted pattern.

The benefits are significant but not automatic for every texture:
- A **rest-chart-anchored** pattern adheres as the sculpt is modified and the character moves. Physical stretch can still distort it in posed space; that may be desirable for skin tattoos, but needs inspection.
- A **rest-object-space solid pattern** reads `X_base(u)` or `X_sculpt(u)` through an authored rest frame; it sticks to the object under posing.
- A **posed/world-space** procedural pattern may intentionally slide across the character or respond to current geometric curvature/normals. Its coordinate choice must be explicit.
- Material leaves that read *posed curvature or normals* require the corresponding deformation stage to have been evaluated; they cannot feed displacement back into itself without an explicitly resolved fixed point.
- Topology-changing Boolean operations, multichart seams, folds, self-intersection, chart validity and atlas packing remain genuine geometry/parameterization problems. A shared algebra centralizes their coordinate rules; it does not magically solve them.

This subsumes the design goal of the ratified `2026-10-21 composed-surface appearance` plan, while adding a path for geometric displacement as a typed consumer.

## 4. Evaluation stages and dependency rules

To avoid a cyclic geometry-appearance definition, the compiler needs typed stage/reference rules rather than only a bag of coordinate names.

1. **Authored domain / rest chart**: named part + region, chart identity, metric, orientation, seam and path coordinates.
2. **Field expressions**: reusable masks, rest-frame vector/height fields, influence fields; expressions can sample legal rest-domain geometric views.
3. **Rest geometry `displace`**: apply signed normal/vector displacements in a declared original-rest-chart frame; obtain `X_sculpt`. V1 should not secretly switch a later displacement onto an earlier displaced normal.
4. **Rig / pose**: independently resolve actual joint DOF values `q`; evaluate influence fields and pose activations; accumulate corrective rest offsets (`correct`, morph-before-skin); apply skinning.
5. **Appearance**: sample materials using explicit rest-chart/rest-object/posed-world views, with stage checking. Output renderers sample geometry and appearance at their chosen tolerances.
6. **Export**: lower to mesh, skin weights, morph deltas and clip weight samples for GLB. Sampled arrays and tessellation remain consumer artifacts.

These stages are conceptual constraints, not a requirement for a monolithic evaluator. The implementation can lazily evaluate or fuse pure field expressions.

For field dependencies, form an explicit DAG: `field A reads X_sculpt` cannot be used to construct `X_sculpt` without an explicit and reviewed iterative operator. A height field masked by rest curvature is permitted; one masked by the very curvature it creates is not automatically permitted.

## 5. Illustrative authoring: one mask drives sculpt, paint and correction

**ALL NEW SPELLINGS BELOW ARE UNRATIFIED; this is not an executable sample.** Existing part, surface and animation constructs are shown only for compositional review.

```aitna
organic_arm = shape {
  part tissue = sweep(profile) along arm_spine
  surface skin = tubular on tissue

  # Same named surface domain and scalar mask for multiple consumers.
  let elbow_fold = brush_field(
    on: skin, path: crease_path,
    radius: 0.024, falloff: smooth
  )
  let bicep = brush_field(
    on: skin, path: muscle_path,
    radius: 0.12, falloff: smooth
  )

  displace tissue on:skin by:(0.045*bicep - 0.008*elbow_fold)

  let blend = arc_ramp(on:skin, along:arm_spine, over:0.43..0.58)
  deform tissue with:weights(
    upper: complement(blend),
    elbow: blend
  )

  # Reads ACTUAL elbow DOF (in angle units), never animation time.
  correct elbow_bulge on tissue
    with: displacement(on:skin,
                       vector:(0, 0.035, 0),
                       mask:elbow_fold)
    when: response(dof(elbow, bend), keys:[
      (0.0, 0.0),
      (1.45, 0.0),
      (2.10, 1.0),
      (2.50, 0.25)
    ])

  finish tissue with:material(
    base_colour: mix(skin_colour, crease_colour, elbow_fold),
    roughness: 0.55 + 0.20*elbow_fold
  )

  # Merely produces q(t). Changing its period does not remap response.
  animate elbow pingpong period: 2.2
}
```

Important: today's experimental `deform` syntax accepts simple numeric/ramp/complement/sum/product expressions, not arbitrary `let`-bound fields; `correct`, `displace`, `brush_field`, `arc_ramp`, `response`, `dof`, and surface field passing are still proposals. The same source should be used for cold-authoring syntax review and then incrementally implemented.

## 6. What must be decided before grammar ratification

**Recommended semantic decisions (awaiting review):**

1. **Pose contract:** `correct` is a function of resolved joint DOF values. Its evaluation is independent of animation/clip/timing. Physical-coordinate response is default; explicit normalized-domain response is optional.
2. **DOF reference:** choose a namespaced, statically typed DOF reference form, distinguishing joint identity from DOF label and handling coupled drivers. Suggested probe: `dof(elbow,bend)`.
3. **Response law:** agree on smooth interpolation, extrapolation, units and neutral-pose checks. Test editing declared DOF limits without moving response features.
4. **Surface field domain:** use stable named surface identity and chart coordinate views, not output mesh vertices; define one-chart v1 and fail closed for unsupported multi-chart surgery.
5. **Typed consumers:** `displace` consumes Distance/RestVector fields, `correct` consumes RestVector + PoseActivation, `finish` consumes appearance fields; the same dimensionless mask works across all three.
6. **Rest frame:** scalar normal displacement refers to the original rest chart's normal in v1; explicit frame transforms required for general vector fields. Define deformation and material evaluation staging.
7. **Existing language law:** retain existing `Texture` algebra, sample view-union mapping and source compatibility, including `uv:chart`/solid patterns. Improve their common substrate rather than introducing a shadow texture language.

**Unsettled spelling** is not grounds to postpone implementations of the *semantic value-level* operators. Prototype source integration under an experimental feature path with Python/Rust parity, then ratify once the cold-authoring tests validate names and composition.

## 7. Immediate integration experiments with definitions of done

**I0 — Reconcile and test field domain semantics**
- Implement/extend a single typed field evaluation layer, or a minimal common value API, with arithmetic, unit/frame checks, pullback, periodic seam and deterministic rest-chart sampling. Preserve existing geometry and `Texture` wire.
- Tests: same mask reused in two consumers without coordinate drift; two resolutions evaluate identical authored field values; no implicit post-sculpt-normal switching.

**I1 — `displace` end-to-end**
- Source-authored cylinder or tapered arm with one signed compact-support ridge and negative groove. Parse/check/lower in both Python/Rust, apply continuous rest displacement before skinning and materials; export at low/high resolution.
- Inspect decoded GLB positions/normals and compare same chart/field to the reference. Validate colour/roughness mask alignment if appearance consumers are available. Reject unsupported chart/Boolean provenance rather than silently fallback.

**I2 — pose-dependent `correct` end-to-end**
- One source-authored two-joint elbow, a charted vector corrective field and a keyed physical-angle response. Compile to continuous corrective IR and GLB morph target plus nonconstant morph-weight animation. Do not treat correction as a separate time curve.
- Test two animations at different periods/ranges that pass through **the same DOF angles**; geometry and activation at identical q must match. Test changing the declared joint range with the same q and retaining response values; test changing rest to a nonzero-activation angle reports an error.
- Independently decode GLB buffers and compare posed vertices at neutral, 90°, 120° and off-keyframe q; report interpolation approximation and explicit runtime-pose driver limitation.

**I3 — field reuse + interactive authoring**
- One brush mask controls sculpt displacement, material roughness/colour and pose-corrective support. Demonstrate stable mapping across a pose sweep, chart seam, and export resolutions, then use the same value as an editable viewport brush field.
- Compare paired renders with existing constant-radius anatomy and the tapered-arm fixture. Track fold/inversion, strain and silhouette, and preserve source field editability.

**Priority:** I0 is the *minimal shared abstraction*, not a multi-month generic field framework. Implement I1 and I2 against the real source → native GLB pipeline as soon as a minimal field API can support them. Avoid standalone Q0–Q6 prototypes until these integration gates advance; keep PR #47 draft and syntax unratified.

## 8. Related plans and compatibility constraints

- [Charted field sculpting and pose correctives](2026-11-04-charted-field-sculpting-and-pose-correctives.md) — brush authoring and posed-field fitting.
- [Relation-based deformation syntax](2026-11-02-deformation-syntax-evaluation.md) — candidate `deform` and `correct` clauses, names and checker rules (on PR #47).
- [Composed surface appearance](2026-10-21-composed-surface-appearance.md) — **ratified** view-union/sample law and appearance layering.
- [Texture sort and mapping](2026-10-18-texture-sort-and-mapping-law.md) — existing texture algebra and coordinate rules.
- [Resolution-invariant denotation](2026-08-01-resolution-invariant-denotation.md) — **ratified** analytic authored geometry, backend sampling.
- [Implicit soft-tissue envelopes](2026-08-14-soft-tissue-envelopes.md) — a possible independent deformation reference, not an alias for skinned correction.
- [Skeletal deformation implementation PR #47](https://github.com/cordillera-labs/aitna/pull/47) — operational source-to-animated-GLB implementation branch.

**Retirement:** This remains a review/implementation plan until semantic choices, grammar, Python/Rust parity and first two integrated exports are verified. Ratify decisions in `DECISIONS.md`, implement in `spec/` and move completed portions to `agent-plans/completed/` only after measured success.
