# Charted field sculpting and pose correctives

**Date:** 2026-11-04  
**Status:** DESIGN SKETCH / UNRATIFIED. No syntax, type, or IR change is approved by this document.  
**Scope:** Continuous surface sculpting, interactive brush authoring, and pose-dependent corrective fields.  
**Motivation:** Preserve Aitna's authored, resolution-independent geometry while allowing artists to sculpt organic forms directly.

## 1. The proposal

An interactive brush edits a **field over a stable surface chart**. It does not edit mesh vertices.

The same chart can carry permanent sculpting, skin influence, material masks, and pose-dependent corrections. Each consumer gives the field a typed meaning. The compiler retains field expressions in the authored value and wire. A realizer samples them only to produce an output.

A sculpting stroke can be an authored curve with radius, strength, pressure, and falloff. The editor can expose it as a brush operation. The field remains inspectable, editable, and suitable for procedural variation.

The proposed core is:

1. Start from an authored surface and its stable chart.
2. Add or subtract continuous displacement fields to sculpt the rest form.
3. Bind the resulting form to existing joints with continuous influence fields.
4. At a posed joint configuration, author another displacement field on the same chart.
5. Fit that posed correction back into rest-space field coefficients.
6. Export the composed result as a mesh and morph targets if the consumer requires them.

**Hard constraint:** No per-vertex offset array, mesh index, or tessellation-specific correspondence becomes a source-language or canonical IR definition. A GLB may contain such arrays as an export artifact.

The new part is not "sculpt an elbow at 120 degrees." Conventional tools already do that. The new part is that the result remains a continuous program over a named geometric domain.

## 2. What Aitna already provides

- **Charted surfaces and marks:** The language can select a cylinder wall with `cylindrical on part`. A chart supplies positions, normals, tangents, and surface coordinates.
- **Emboss and engrave:** A mark made from a `disc` or `quad` can follow a host chart. The Rust implementation in `rust/aitna-core/src/relief.rs` samples a chart, creates a relief `MeshData`, and combines it with the host using union or difference.
- **Additive relief heights for seats:** The relief path accumulates signed footprint depths to place frames on a raised or recessed surface. This is a useful precedent for field composition.
- **Texture algebra:** The `Texture` sort supports arithmetic, masks, and coordinate mapping. The ratified composed-surface design treats an appearance channel as a function of a surface sample.
- **Skinned deformation prototype:** The active deformation work in PR #47 proposes continuous rest-domain joint weights, pose activation, and morph-before-skin corrections. The current anatomy fixtures still use simple geometry and spatial weight ramps.

**Important limit:** Existing emboss/engrave is *not* a general persistent displacement-field operator. Its relief geometry is realized into `MeshData` and Boolean solids. Extending the chart and field machinery must not silently change that established behavior.

Related threads:

- [Charted elements and markings](completed/2026-07-09-charted-elements-and-markings.md)
- [Texture field algebra](2026-10-18-texture-sort-and-mapping-law.md)
- [Composed surface appearance](2026-10-21-composed-surface-appearance.md)
- [Resolution-invariant denotation](2026-08-01-resolution-invariant-denotation.md)
- [Soft-tissue envelopes](2026-08-14-soft-tissue-envelopes.md)
- [Skeletal deformation integration, PR #47](https://github.com/cordillera-labs/aitna/blob/feat/skinned-deformation-phase1/agent-plans/2026-11-02-skeletal-deformation-integration.md)
- [Deformation syntax candidate, PR #47](https://github.com/cordillera-labs/aitna/blob/feat/skinned-deformation-phase1/agent-plans/2026-11-02-deformation-syntax-evaluation.md)

## 3. Denotation: one rest chart, several typed fields

Let `C : U -> SurfaceSample` be the original rest-surface chart, with domain `U`. A sample at `xi = (u,v)` supplies:

- `p0(xi)`: the original rest position in the part frame;
- `n0(xi)`, `tu0(xi)`, `tv0(xi)`: a consistent rest frame;
- `g0(xi)`: the chart metric, including local distance scale;
- source identity and chart-region identity.

The **chart domain and its identity do not change** when the artist sculpts or poses the part. The editor must never derive canonical chart coordinates from incidental export triangles.

A scalar height field `h : U -> Distance` gives the simple surface:

```text
S(xi) = p0(xi) + h(xi) * n0(xi)
```

A vector displacement field `d : U -> Vec3` is the general form:

```text
S(xi) = p0(xi) + F0(xi) * d(xi)
```

Here `F0` maps local tangent/normal components into the part's rest frame. The scalar field is a shorthand for a displacement in the normal direction. An author can use both inward and outward values.

For v1, **all displacement fields use the original chart frame**. The compiler adds them before it computes the final surface. This choice avoids hidden order-dependent changes to later strokes. A future explicit operator may use the sculpted normal, but it must declare that dependency.

Skin weights are fields `w_j : U -> [0,1]` over the same chart. Their sum is one wherever the part exists. Corrective fields `delta_k : U -> Vec3` have pose activations `a_k(q)`, where `q` is the vector of existing joint DOF values.

The proposed evaluation order is:

```text
d_rest(xi) = d_sculpt(xi) + sum_k a_k(q) * delta_k(xi)
r(xi,q)    = p0(xi) + F0(xi) * d_rest(xi)
P(xi,q)    = sum_j w_j(xi) * T_j(q) * T_j(bind)^-1 * r(xi,q)
```

The final line uses homogeneous point transforms. The displayed vector arithmetic abbreviates that operation.

This model matches the proposed morph-before-skin semantics in PR #47. It does not require a new skeleton. An implicit soft-tissue envelope can remain a separate, richer pose-dependent geometry denotation.

### Field types, not one untyped texture

The implementation should share field *combinators* and coordinate mapping, not erase the distinctions between payloads:

| Field | Domain | Range | Consumer |
|---|---|---|---|
| Appearance | Surface sample | Colour or unitless scalar | `finish` / material channel |
| Height sculpt | Named rest chart | Distance | Rest-surface displacement |
| Vector sculpt | Named rest chart | Local displacement vector | Rest-surface displacement |
| Influence | Named rest chart | Nonnegative scalar | Joint binding |
| Pose activation | Joint DOF state | Scalar | `correct` relation |
| Corrective | Named rest chart | Local displacement vector | Morph-before-skin deformation |

A general `Field<Domain, Range>` is a *conceptual* type notation, not ratified Aitna source syntax. Existing `Texture` sorts and semantics must remain valid.

A field must carry physical units. Multiplying a unitless mask by a distance produces a distance field. The checker must reject applying a colour field as a displacement without an explicit conversion.

## 4. Brush strokes are editable field expressions

The editor records a stroke as a chart path with a compact, finite set of controls:

```text
stroke = (chart_id, path, radius(t), strength(t), falloff, sign, frame)
```

At a chart position `xi`, an illustrative scalar brush field is:

```text
h_stroke(xi) = strength(s*) * K( distance_C(xi, path(s*)) / radius(s*) )
```

The closest path parameter `s*` and intrinsic distance `distance_C` are defined by the source chart metric. A compactly supported, smooth kernel `K` gives predictable local influence.

This is a field definition, not a raster or a list of affected vertex IDs. The brush may use a temporary sampled preview for hit testing, selection, and fast display. That preview is never authoritative.

The authoring UI can provide these operations:

| Mode | Field operation |
|---|---|
| Inflate / deflate | Add or subtract a signed normal-height field |
| Crease / ridge | Add a narrow signed field along a chart path |
| Grab / slide | Add a vector field in the chart's tangent/normal frame |
| Mask / paint | Author a dimensionless scalar field for another consumer |
| Smooth | Fit or filter a local field expression; do not smooth mesh vertices |

**A smoothing brush requires care.** A local convolution or spline fit can be resolution independent. "Average the nearby vertices" cannot be the semantic definition. The filter must state its chart metric, support, boundary behavior, and approximation tolerance.

Each stroke may remain a separate source value, or an optimizer may reduce several strokes to a compact continuous basis. A reduction must preserve a stated approximation tolerance, stable provenance, and editability policy.

The editor should support layer visibility, ordering where an operation is not additive, undo/redo, mask reuse, and parameter editing. The language need not gain a keyword for every brush mode.

## 5. Example: sculpt a bicep, then correct an elbow

**ILLUSTRATIVE ONLY.** The expressions below are a design probe. In particular, `displace`, `brush_field`, `response`, and the field payload syntax are not accepted or ratified Aitna forms.

```aitna
arm = shape {
  part tissue = cyl(0.16, 1.0)
  surface wall = cylindrical(axis:(0,0,1)) on tissue

  # The editor could author these as paths and continuous brush fields.
  let bicep = brush_field(
    on: wall, path: bicep_path,
    radius: 0.12, strength: 0.045
  )
  let tendon = brush_field(
    on: wall, path: tendon_path,
    radius: 0.025, strength: 0.012
  )

  # Signed fields create permanent rest form.
  displace tissue on:wall by:(bicep - tendon)

  # These identifiers refer to existing joints.
  deform tissue with:weights(
    upper: 1 - bend_blend,
    elbow: bend_blend
  )

  correct deep_elbow on tissue
    with: elbow_corrective_field
    when: response(elbow, [
      (0.0, 0.0),
      (1.2, 0.0),
      (2.1, 1.0),
      (2.5, 0.0)
    ])
}
```

The finished arm has one authored rest chart. The bicep, tendon, joint weights, and elbow corrective all use its stable domain. A material can use these same masks for subtle colour or roughness effects.

A source editor should normally display a concise, structured field definition. It need not show dozens of generated `let` bindings for every brush stroke. A persisted authored field asset, with a clear source identity and typed symbolic representation, may be easier to edit.

### Relation to existing relief

Keep two distinct meanings:

- `emboss` and `engrave` create bounded raised/recessed features, with their existing material and face-identity rules.
- A new surface-displacement consumer deforms an existing charted surface continuously. It does not imply a Boolean union or difference.

Both can reuse chart selectors, geometric masks, paths, and falloff functions.

The order between displacement, Boolean geometry, anchors, material placement, and further chart selection must be explicit. For v1, apply displacement to a selected charted region **before** skinning, and refuse a target whose provenance or chart domain cannot be preserved. Do not silently regenerate the chart after a Boolean operation.

## 6. Sculpting at a posed joint

The editor shows the posed and deformed surface. The artist brushes the visible elbow where the LBS deformation pinches.

A viewport ray hit may use barycentric coordinates on a temporary mesh to recover a **chart coordinate**. The tool saves the chart coordinate, not the hit triangle or mesh index. The stroke's physical width should follow the metric of the posed surface during interaction. The stored field remains in the rest chart.

Let `A(xi,q)` be the linear component of the weighted bone transform at the chosen pose. A rest-space corrective displacement maps to an observed posed displacement through:

```text
delta_posed(xi) = A(xi,q) * F0(xi) * delta_rest(xi)
```

An editor can invert this map where it is well conditioned. At a deep bend, the map can be nearly singular. Direct inversion can produce unstable corrections.

**Proposed solution:** fit a continuous field basis to the artist's desired posed displacement. Represent a local correction as:

```text
delta_rest(xi) = sum_i c_i * phi_i(xi)
```

Each `phi_i` is a basis function on the original chart: a compact-support radial function, spline, or another explicit field primitive. The coefficients `c_i` may be vectors in the local chart frame.

Fit the coefficients with a regularized objective such as:

```text
min_c  sum_m || A_m F0_m delta_rest(xi_m) - target_m ||^2
     + lambda_s * smoothness(delta_rest)
     + lambda_d * magnitude(delta_rest)
```

The `xi_m` sample points, target measurements, and matrix factorizations are **solver inputs and transient data**, not the source representation. The output is the fitted field basis and coefficients.

The editor must:

- warn when the inverse map is poorly conditioned;
- show the residual error of the fitted correction;
- preserve the neutral/rest pose by using zero activation there;
- let the author inspect the correction at nearby and intermediate poses;
- reject or diagnose local folds, inverted normals, and excessive strain.

A single pose-specific fit does not imply a good interpolation across the whole joint range. Multiple fitted corrective fields and explicit response curves may be necessary.

## 7. Charts and geometry have limits

1. **Seams:** A cylinder has a periodic chart direction. Stroke distance and field evaluation must wrap correctly. A seam must not split a brush stroke or corrective.
2. **Metric:** The editor must measure brush radius in physical surface distance. Flat UV distance is wrong for a tapering cone, nonuniform scale, or a distorted chart.
3. **Multiple charts:** Complex forms need stable chart identities, overlap rules, and transitions. A texture-atlas layout alone is not a valid geometric parameterization.
4. **Changing source geometry:** A radius parameter may change while the chart domain stays stable. The field may remain meaningful, but its physical extent and any anatomical alignment still require review.
5. **Large displacements:** A smooth field can still fold or self-intersect the resulting surface. The checker must inspect the realized geometric mapping, not only field continuity.
6. **Topology:** Normal displacement of a fixed chart cannot create a hole, detach a limb, or describe every undercut. Boolean and implicit-volume modeling remain separate denotations.
7. **Dependency cycles:** A field may sample the original chart, the already-sculpted rest form, or the current posed geometry only when its type and stage permit it. The compiler must reject implicit cycles.
8. **Instancing:** Reused parts retain local chart identity. Namespaced joints and author-specified fields must not leak between instances.

The first prototype should support a single cylindrical chart. Do not claim full arbitrary-surface sculpting until the multi-chart and provenance laws are tested.

## 8. Realization and export

The canonical source and typed IR retain the chart, named field expressions, and pose activations.

- **IDE preview:** Evaluate fields at a chosen display tolerance. A temporary mesh or GPU surface evaluation may make direct sculpting fast. Recompute only affected chart regions if possible.
- **Mesh/GLB:** Sample the rest surface at the export tolerance. Evaluate skin influences and corrective fields at the generated export positions. Emit `JOINTS_0`, `WEIGHTS_0`, morph-target deltas, and animation channels as required.
- **GLB caveat:** glTF has morph-target weights but no general live pose-to-morph driver. An exported clip can bake corrective activation samples. Arbitrary runtime posing requires a consumer-side driver or an explicit loss diagnostic.
- **Other consumers:** An implicit or analytic renderer can use the field expressions directly where supported.

The GLB's vertex data is a *lowering*, never the meaning of the authored sculpture. Increasing export resolution must not alter the authored fields. A consumer-specific approximation may differ, but the tool must measure and report that difference.

Time fidelity matters as much as shape fidelity. The current six-fixture GLB audit exposed very long combined clip periods with too few samples. A field-based corrective system must test off-keyframe motion and sample density, not only GLB structure.

## 9. Concrete prototype and acceptance checks

**P0 — Field-only sculpting on a cylinder**

- Author a smooth positive bicep ridge and a negative tendon groove on a cylinder wall.
- Confirm that a physical-width brush wraps the cylindrical seam without a split.
- Compare sampled surfaces at several render resolutions against the same reference field.
- Confirm that the source IR contains field expressions and no per-vertex sculpt offsets.

**P1 — Brush editing in the browser**

- Raycast against a temporary preview surface and recover stable chart coordinates.
- Store a stroke path, falloff, radius, and strength as a named field value.
- Support add, subtract, adjust, undo, and redo without changing the field's definition when the preview tessellation changes.
- Confirm brush effects and material masks stay aligned after resampling.

**P2 — Pose-space corrective authoring**

- Bind the arm to two existing joints with a continuous weight field.
- At a deep elbow bend, paint a correction on the visible posed surface.
- Fit a rest-chart vector field with regularization. Show condition warnings and fit residuals.
- Sweep the joint range and measure section area, local inversions, strain, and visible collapse.
- Refit or revise where a single target does not interpolate acceptably.

**P3 — Export and comparative review**

- Export the same authored arm to GLB at low and high tessellation settings.
- Decode exported GLB data independently. Compare rest and posed positions with the core field evaluator.
- Render the neutral pose, sculpted rest pose, 90-degree bend, and deep bend.
- Compare the new result against the previous research arm or tail, not only the current structural anatomy fixture.
- Test animation at off-keyframe times. Verify corrective activation and joint motion use a compatible, bounded timebase.

**Definition of done for the first demonstration:** An artist makes a visible bicep sculpt and an elbow correction by brushing the viewport. The resulting source contains only charted continuous fields. Both export resolutions display the same intended form and motion within a measured geometric tolerance. The correction remains associated with the same chart when the arm radius changes. Any approximation failure appears as a diagnostic, not a silent change.

## 10. Questions for review before syntax ratification

1. Should `displace` be a relation on a part and selected surface, an operator on a surface value, or a general typed consumer of a displacement field?
2. What field sort or sorts express distance and vector displacement without conflating them with the existing `Texture` sort?
3. Should the canonical field asset store individual brush strokes, a reduced analytic basis, or both with separate provenance?
4. Which chart frames are permitted for a field? Is the original chart frame sufficient for v1, or must sculpted-surface frames be explicit?
5. How do local chart patches compose across seams and multiple charts? What is the behavior when a Boolean changes the surface domain?
6. Which fitting basis gives stable, local, editable corrective fields without an explosion of coefficients?
7. What solver result is an error versus a warning when the skinning transform is nearly singular?
8. How do posed sculpting and implicit soft-tissue-envelope reference shapes connect without making either representation mandatory?
9. How should the editor present field editing so that the user can edit a sculpt visually and still understand its source representation?

**Recommended sequence:** Prove the field algebra and physical brush metric on a cylinder. Then fit one posed elbow correction. Only then select and ratify syntax. Keep the six anatomical fixtures as later quality gates.

## 11. How this thread retires

A review must resolve the type, chart-identity, and source-representation questions before syntax ratification. Ratified semantic rules go in `DECISIONS.md` and `spec/`. Shipped implementation moves this file to `agent-plans/completed/`. An explicit decision not to pursue a part of the design goes in `DEFERRED.md`.
