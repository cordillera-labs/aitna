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

### 1.3 Response interpolation and composition — reuse existing `Ease`

**User clarification 2026-11-04:** No response-specific interpolation or extrapolation family, and no new `smoothstep` primitive. Aitna already has a typed 1-D function algebra in `Ease`: named families (`linear`, `sine`, `cubic`, `back`, `spring`, etc.), `bezier`, `stops`, `steps`, and compositional operations (`reverse`, `then`, `remap`, `clamp`, `smoothstep`). Reuse those **same value-level functions and evaluators** for pose responses, skin fields and other 1-D mappings where types agree.

The only new semantic operation should be a *typed coordinate binding*: resolve physical joint+DOF value `q`, map an explicit **physical interval** to dimensionless `t = (q-q0)/(q1-q0)`, and apply a shared `Ease` value to `t`. Unlike animation, `q` comes from the actual resolved pose, **not** clock time, clip keyframes, or a fraction of the DOF's declared bounds. A suitable illustrative spelling, **not ratified**, is:

```aitna
let rise = response(dof(elbow, bend),
                    over: deg(75)..deg(120), ease:sine.inOut)
let fall = 1 - response(dof(elbow, bend),
                        over: deg(120)..deg(150), ease:sine.inOut)
# These scalar pose fields multiply for a peaked elbow activation:
when: (rise * fall)
```

`rise * fall` is a derived pose field; the implementation must not invent another 1-D Hermite or keyframe interpolator. A custom existing `Ease` expression should work wherever a named family works.

**Extrapolation:** Existing `Ease` has a documented input domain `[0,1]`, and some families overshoot their **output** (e.g. `back`/`spring`). These are distinct issues. Define response behavior outside the physical interval using an **explicit typed extension/composition** of the same 1-D functions or their established domain-clamping mechanics; do not silently evaluate an arbitrary `Ease` outside its defined input domain. The exact spelling for extension is still an open grammar question. Do not automatically clamp outputs to `[0,1]` unless the consumer requires a bounded activation: doing so would change the meaning of a legitimate overshooting custom equation. Consumers can check/export their own limits.

For discrete source data with nonuniform physical knot positions, map each interval to `[0,1]` and reuse an existing `Ease` on the interval; the knot-domain piecewise binding is an adapter, **not** a newly defined interpolation algebra. Continuous exact formulas remain preferable to clip-derived samples.

- One DOF: bind an existing `Ease` value to a physical `dof(joint,label)` interval.
- Combined DOFs: multiply (or otherwise compose) their pose-field amplitudes using the typed field algebra.
- Per-instance pose lookup uses correctly namespaced joint and DOF identities.
- Invalid units, nonfinite values, incompatible DOF/knot intervals, unbound domain extensions, or non-neutral rest corrections are checker errors.
- Different animation periods, animation sweep ranges and widened allowable DOF bounds must preserve the response value at an identical resolved pose.

**GLB limitation:** glTF core does not have a general live joint-DOF-to-morph driver. Aitna's compiled clip can sample `A(gamma(t))` as morph-weight keys aligned with joint channels, with measured off-keyframe error. A freely posed GLB consumer still needs an equivalent runtime driver. This is a consumer limitation, not a reason to redefine `correct` as time-keyed.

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

## 4. Evaluation stages and dependency rules: finished rest geometry precedes seating

**User clarification 2026-11-04:** An ordinary `@ (u,v)` / `@ center` used to seat an attached or jointed part should read the **finished deformed REST surface**, just as Aitna's existing `emboss`/`engrave` seat law already evaluates the relieved host before mounting it. Source statement order must not accidentally decide whether a seat lands before or after a sculpt. The geometry at bind/rest is the input to joint and attachment seating, bind transforms and deformation lowering.

The present operational semantics (§3.9) already say **“Seats ride the relief”**: after relief, a face-chart sample for `attach` or a joint lands on the relieved surface, while marks themselves are authored on the original host. `compile.rs` currently orders parts → relief → attach seating → joints. Extend this **phase law** to rest `displace` without breaking its established relief/seat guarantees.

Proposed explicit dependency order (not necessarily a global eager pipeline):

1. **Base geometry + stable domains:** establish analytic part values, chart identities, coordinates, seam rules, local frames, region provenance.
2. **Rest fields and geometry effects:** evaluate author-defined rest scalar/vector fields; apply `displace` and relevant pre-existing relief/Boolean operations, with an explicitly specified relative order where they interact; produce **finished rest/bind geometry** `X_rest` and its surface sample/frame queries. A rest field may read base geometry but not the finished rest geometry that it is currently computing (no cycles).
3. **Finished-rest seating / contact:** sample `@ (u,v)` and `@ center` on `X_rest` for attachments and joint mounts. Preserve face normals, tangent frames, contact inset and existing assembly provenance. Evaluate any `by:` mate against the finished rest geometry of its own subject as well. Solve the static seat graph, then compute joint axes and **bind transforms**. This may require specialized geometry/contact algorithms for a displaced surface; a Boolean or sculpt does not automatically guarantee an analytic seat solver. Unsupported cases must fail visibly.
4. **Rig pose and deformation:** resolve actual joint DOF pose `q`, evaluate each corrective `A_i(q) Δ_i(u)` **independently** against the same final rest frame/domain, sum the contributions, then skin. Correctives must be neutral at declared rest pose. No corrective is accumulated on a previously corrected surface.
5. **Appearance:** evaluate finish fields using explicit base-rest/final-rest/posed coordinates as allowed by their types; chart-addressed material remains attached to its stable surface identity.
6. **Realization:** sample/bake complete geometry, final rest seats, joint binds, morph targets and animation clips into Blender/mesh/GLB at backend-selected resolution. This stage must not be the source of invented rest-seat meaning.

**Additive correction law (author direction):**

```text
X_rest(u)      = finished_rest_geometry(u)  # displace, relief, established rests
C_total(u, q)  = Σ_i activation_i(q) · displacement_i(u; X_rest)
X_corrected(u,q) = X_rest(u) + C_total(u,q)
X_posed(u,q)   = Skin_q(X_corrected(u,q), weights(u), bind_frames)
```

The order of authored `correct` statements cannot affect this *mathematical* result. Every displacement must use a compatible declared rest-coordinate frame evaluated on the **same** reference geometry; allowing later fields to read earlier corrected normals would break commutativity. The implementation can preserve deterministic canonical summation order for floating-point parity without assigning order semantics to the source statements.

**Scalar masks versus skin weights:** a “sculpt mask” is not a special class of geometry; it is one dimensionless scalar spatial field `m : S -> R` (commonly bounded to `[0,1]`). The `displace` consumer interprets it as a multiplier on a height/vector; the `deform` consumer interprets one or more such fields as *unnormalized joint influences*, validates nonnegativity and computes normalized skin weights `w_j(u) = f_j(u)/Σ_k f_k(u)`. Skin weights **can be computed from the exact same authored mask** if desired; they are not automatically derived from whichever mask happened to sculpt the surface. A bicep mask might be spatial support for both a bulge and a corrective, while an elbow blend mask might drive skin weights. The field core owns masks, not a separate “sculpt mask” type, and `deform` owns joint assignment and normalization. Weights are evaluated by stable rest addresses, not by resampling a mesh after displacement.

**Rest seat versus animated seat:** The finished-rest `@ ` sample establishes the **bind placement** and a stable joint connection. A jointed/attached assembly can then move coherently through its rig graph. But a rigid object attached to an **arbitrary blended skinned point** does not automatically follow that continuously deforming point under a single rigid parent matrix: that needs a well-defined posed-surface attachment frame/constraint and an export/runtime strategy. Core glTF has no general skin-blended-surface-to-node driver. Keep that as a distinct, explicit capability rather than silently promising runtime surface tracking from a rest-only seat.

**Watertightness:** applying continuous displacement to a watertight shape does not by itself guarantee a watertight, non-self-intersecting, valid realized solid, especially at cap boundaries. Seat meaning is still based on the defined finished rest surface, with validity and contact errors handled by the specialized geometry and seating consumers.

The stage graph rejects cycles, including a rest-sculpt field reading an attachment frame that is itself defined by seating on that rest sculpt. An implementation may evaluate lazily/cached provided it respects the same semantic dependencies.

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

  # Reads ACTUAL physical elbow DOF, never animation time.
  # Existing 1-D Ease functions shape the DOF interval.
  let bend_rise = response(dof(elbow, bend),
                           over:deg(80)..deg(120), ease:sine.inOut)
  let bend_fall = 1 - response(dof(elbow, bend),
                               over:deg(120)..deg(150), ease:sine.inOut)
  correct elbow_bulge on tissue
    with: displacement(on:skin,
                       vector:(0, 0.035, 0),
                       mask:elbow_fold)
    when: (bend_rise * bend_fall)

  finish tissue with:material(
    base_colour: mix(skin_colour, crease_colour, elbow_fold),
    roughness: 0.55 + 0.20*elbow_fold
  )

  # Merely produces q(t). Changing its period does not remap response.
  animate elbow pingpong period: 2.2
}
```

Important: today's experimental `deform` syntax accepts simple numeric/ramp/complement/sum/product expressions (plus a separate one-arg experimental `smoothstep(mask)` form), not arbitrary `let`-bound fields. Existing Aitna Texture/Ease `smoothstep(field, lo, hi)` should be reused, not shadowed by a long-lived incompatible overload. `correct`, `displace`, `brush_field`, `arc_ramp`, `response`, `dof`, and surface field passing are still proposals. The examples' `ease:` curves and custom response-domain binding are illustrative and not yet parseable. The same source should be used for cold-authoring syntax review and then incrementally implemented.

## 6. What must be decided before grammar ratification

**Recommended semantic decisions (awaiting review):**

1. **Pose contract:** `correct` is a function of resolved joint DOF values. Its evaluation is independent of animation/clip/timing. Physical-coordinate response is default; explicit normalized-domain response is optional.
2. **DOF reference:** choose a namespaced, statically typed DOF reference form, distinguishing joint identity from DOF label and handling coupled drivers. Suggested probe: `dof(elbow,bend)`.
3. **Response law:** reuse existing typed `Ease` families/custom expressions for interpolation and explicit domain extension, rather than defining corrective-specific smoothing. Decide the physical DOF interval binding and out-of-domain policy, including how legal overshoot is handled. Test editing declared DOF limits without moving response features.
4. **Surface field domain:** use stable named surface identity and chart coordinate views, not output mesh vertices; define one-chart v1 and fail closed for unsupported multi-chart surgery.
5. **Typed consumers:** `displace` consumes Distance/RestVector fields, `correct` consumes RestVector + PoseActivation, `finish` consumes appearance fields; the same dimensionless mask works across all three.
6. **Rest frames and seating:** rest sculpt fields may explicitly use the original base chart normal to avoid cycles. Corrective vectors must be measured in one consistent frame of the **completed rest geometry** so corrective addition is commutative. `@`-derived attach/joint seats read completed rest geometry (including applicable sculpt and relief) before joint bind frames are resolved. Define original-rest/final-rest geometry view names and relief/displace interaction precedence; preserve existing relief seat law.
7. **Existing language law:** retain existing `Texture` algebra, sample view-union mapping and source compatibility, including `uv:chart`/solid patterns. Improve their common substrate rather than introducing a shadow texture language.

**Unsettled spelling** is not grounds to postpone implementations of the *semantic value-level* operators. Prototype source integration under an experimental feature path with Python/Rust parity, then ratify once the cold-authoring tests validate names and composition.

## 7. Immediate integration experiments with definitions of done

**I0 — Reconcile and test field domain semantics**
- Implement/extend a single typed field evaluation layer, or a minimal common value API, with arithmetic, unit/frame checks, pullback, periodic seam and deterministic rest-chart sampling. Preserve existing geometry and `Texture` wire.
- Tests: same mask reused in two consumers without coordinate drift; two resolutions evaluate identical authored field values; no implicit post-sculpt-normal switching.

**I1 — `displace` end-to-end**
- Source-authored cylinder or tapered arm with one signed compact-support ridge and negative groove. Parse/check/lower in both Python/Rust, apply continuous rest displacement before skinning and materials; export at low/high resolution.
- Inspect decoded GLB positions/normals and compare same chart/field to the reference. Validate colour/roughness mask alignment if appearance consumers are available. Reject unsupported chart/Boolean provenance rather than silently fallback.

**I2 — pose-dependent additive `correct` end-to-end**
- One source-authored two-joint elbow, a charted vector corrective field and a keyed physical-angle response. Compile to continuous corrective IR and GLB morph target plus nonconstant morph-weight animation. Do not treat correction as a separate time curve.
- Test two animations at different periods/ranges that pass through **the same DOF angles**; geometry and activation at identical q must match. Reuse an existing named/custom `Ease` curve rather than implementing new interpolation. Test two correctives declared in reversed source order produce identical denotational positions; test changing the declared joint range with the same q and retaining response values; test changing rest to a nonzero-activation angle reports an error. Test finished-rest `@`/joint seats on a sculpted host and preservations of existing relief seats.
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
