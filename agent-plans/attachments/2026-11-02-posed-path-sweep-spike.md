# Posed-path sweep experiment: does the existing geometry algebra extend to deforming anatomy?

**Status: EXECUTED RESEARCH SPIKE, NOT RATIFIED (2026-11-02).**

Parent question: Could an articulated **rest path** drive the pose of existing `sweep` / loft-like cross-sections, rather than making implicit fields the only primary organic-form denotation? This is an *alternative for evaluation*, not a rejection or supersession of [soft-tissue envelopes](../2026-08-14-soft-tissue-envelopes.md). The sibling filament thread may benefit from the same pose-dependent path values.

Executable, stdlib-only experiment: `tools/research/pose_sweep_spike.py`; captured metrics: `tools/research/pose_sweep_results.json`.

```sh
python3 tools/research/pose_sweep_spike.py --test
python3 tools/research/pose_sweep_spike.py
```

The tests ran successfully (**13 passing**, Python stdlib) for the scenarios here. This is **not** an Aitna parser/realizer feature, not a Rust/wasm implementation, and not a UE runtime test.

## Why this is an Aitna-specific idea

Aitna already denotes `sweep` along a `Path{Framed}` and `loft` between profiles. Construction-derived charts expose stable two-parameter `u,v` surface coordinates. The path value carries curve pieces independently of realization tessellation. The current E-ANIM invariant intentionally limits animated inputs to rigid transforms/materials: **geometry is not rebuilt during animation**. A new *pose-dependent geometry* scope would have to explicitly extend that law, not bypass it in a renderer.

Crucial nuance: the *path is not literally a rigid bone*. Bones are posed frames/transforms. The original authored path is a continuous geometric value which the bones deform. A single bone's axis does not contain enough shape information for an arbitrary curved tail.

## Experimental denotation

Rest path `C0(s)` is an interpolated cubic Hermite curve through **seven tail stations from the user-supplied dinosaur-earth HTML**, ordered from root to tip. It carries separate horizontal/vertical half-width profiles `w(s), h(s)` (numbers from the source's ring hull). The prototype uses **chord-length station coordinates** `s ∈ [0,1]`, not Aitna's normative exact arc-length inversion; that parameter choice must be designed before standardizing anything. The rest spline and profile interpolation are both explicit, not triangulation-derived.

Four hierarchical bone transforms `F_i(q, p) = posed_pivot_i + Q_i(q)(p - rest_pivot_i)` are computed by forward kinematics with pivots on the rest path. Overlapping scalar weights `w_i(s)` are assigned using smoothstep transitions, so `Σw_i = 1` and `Σw_i' = 0`. Those are **mathematical interpolation weights for a posed path**, not manually painted mesh-vertex weights.

Then:

```
C(s; q)   = Σ_i w_i(s) F_i(q, C0(s))
C'(s; q)  = Σ_i [ w_i(s) Q_i(q) C0'(s) + w_i'(s) F_i(q, C0(s)) ]
T(s; q)   = normalize(C'(s; q))
S(s, θ; q) = C(s; q) + h(s) cos(θ) N(s; q) + w(s) sin(θ) B(s; q)
```

`N,B` are orthonormal to `T` and carry **skeletal orientation**, not just the direction of the centerline. The tested *direct* frame is the normalized weighted quaternion of the global bone rotations, applied to the rest frame, with a shortest-arc correction to the **analytic posed tangent**. It is evaluated pointwise, so it does **not** depend on tessellation density. The alternative RMF (rotation-minimizing frame) implementation transports the initial frame along the posed centerline, with a finite sampling step. This is an exploratory frame law, not suitable for ratification without handling quaternion hemispheres, antiparallel cases, authored initial frames, and twist constraints.

In the valid region, `(s,θ)` is a persistent anatomical reference to an authored surface patch, regardless of final mesh resolution. This is promising for Aitna material charts and the Hell Chicken climbing-surface question. It **does not ensure a unique world-space point under foldovers**, or prevent the path from collapsing to a zero tangent.

## Measurements

Coordinates are in the HTML model's **arbitrary units**. The head/tail and widths were copied from its explicit procedural hull. The poses are **invented test rotations**, not animation data from that artifact. Each scenario samples 81 longitudinal × 24 circumferential locations for export approximation; a separate 60 × 24 grid estimates local inversions by finite-difference surface Jacobians.

| Scenario | Length / rest | max curvature × max radius (heuristic) | Locally inverted samples | LBS vs. posed sweep RMS | LBS vs. posed sweep MAX |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rest | 1.0000 | 0.138 | 0% | 0 | 0 |
| Gentle bend | 1.0004 | 0.431 | 0% | 0.00661 | 0.02694 |
| Strong bend | 1.0084 | 1.896 | **2.08%** | 0.03030 | **0.11052** |
| Deliberate fold | 1.0100 | 6.603 | **4.58%** | 0.05403 | 0.21327 |
| Axial rotations on curved tail | 1.0002 | 0.339 | 0% | 0.01916 | 0.08161 |

A local inversion means the **signed parametric surface-area Jacobian reversed** relative to the outward elliptical profile direction at the sampled point. The curvature-radius quantity is only a useful *warning*; neither number proves global self-intersection or watertightness. No direct-frame half-turn flips were observed on the 81-point longitudinal grid in these poses. The foldover happens **without** a frame flip and despite nonzero centerline tangents.

**Amplitude sweep:** scale all strong-bend joint angles together, from 0.0 to 1.5. A smaller 30 × 16 sample grid reports zero inversion through 0.6, a first nonzero inversion at **0.7** (0.21% of sampled locations), and 2.50% at amplitude 1.0. At amplitude 0.6, max `κ × max radius ≈ 1.02` is already a near-limit warning, while the sampled Jacobian remains positive. Finer sampling is needed to bracket a robust threshold; never encode the observed 0.7 as a global rule.

**Radius dependence at full strong pose:** halve BOTH elliptical radii → no inversions on the small grid (max curvature-radius 0.946), versus 2.5% sampled inversion at full radii (1.891). Wider profiles become invalid sooner under the same path curvature.

**Twist / incomplete path data:** On a perfectly straight radius-0.35 tube, rotating the bone chain about its own longitudinal axis leaves the entire centerline invariant (measured max distance `0.0`). Yet an orientation-aware surface point at `s=.6, θ=0` differs from the centerline-only RMF result by **0.548329 units**. Therefore `pose(path)` alone cannot carry an arbitrary authored skeletal twist; the deformation value must have orientation/frame data or an explicit roll rule.

**RMF numerical dependency:** At one fixed surface coordinate in the strong pose, 24 vs. 256 integration steps change the point by `1.286e-4` units; 256 vs. 1024 differ by `1.483e-6`. The pointwise orientation-aware frame method has no RMF integration parameter. Realized meshes still discretize the continuous denotation; simple bilinear mesh interpolation errors on a fixed off-grid sample set dropped as follows:

| Sweep tessellation | Max evaluated interpolation error |
| --- | ---: |
| 16 × 12 | 0.065739 |
| 32 × 24 | 0.019552 |
| 64 × 48 | 0.011604 |
| 128 × 96 | 0.001341 |

This convergence is evidence about *the tested* parametric surface; it is not a mesh-backend conformance guarantee. In particular, a mesh only approximates the analytic surface between vertices. Cross-sections remain labeled by the same `(s,θ)` values at all resolutions.

**Stability and correctness tests:** identity rest pose reproduces the rest curve and tangent to floating-point tolerance; interpolation weights partition unity with zero derivative sum; analytic `C'` agrees with finite differences (with a looser bound exactly at C1 smoothstep transition boundaries); the tested direct frames are orthonormal and show no adjacent flip in the strong pose; a `10^-5`-radian perturbation causes a small displacement; inversion cases are deliberately asserted; and the `UP`-based rest-frame fallback is shown to fail on a vertical path.

## What the experiment disproves or leaves unsettled

1. **Centerline-only is insufficient:** it loses roll. A path **with framed orientation or skeletal roll** is required for feather placement, UV orientation, and anisotropic profiles.
2. **Fold detection is necessary:** a continuous articulated path does NOT imply a valid closed swept solid for every pose. Existing static sweep self-crossing checks do not automatically cover the **pose domain**. The numerical Jacobian catches local inversions, but global collision/topology checks remain necessary.
3. **A field is not necessarily dispensable:** this single sweep describes one elongated continuous tube. A thigh meeting the pelvis, a jaw opening at a hinge, or a shoulder/wing membrane requires branching topology and explicit tissue connectivity. Implicit envelopes remain a credible complementary denotation for junctions.
4. **Rigid skinning export is approximate:** conventional LBS deforms the rest mesh. Re-sweeping at each pose differs even when both start from the same skeleton and scalar influences. A per-profile export lint should compare geometry, normals, silhouettes, and (where valid) volume over the declared DOF domain. The prototype reports positional differences only.
5. **Pose smoothness needs stronger contracts:** the test uses cubic-Hermite C1 paths, piecewise-linear radius profiles, and C1 smoothstep weights. Position and tangent continuity held in tests; higher-order curvature and **surface normal continuity at knots are not guaranteed**. Investigate C2 joins and radius interpolation before claiming animation quality.
6. **Generic framing remains unsolved:** choosing world-up to orient the rest path fails when the tangent parallels world-up. Aitna already denotes `Path{Framed}`; leverage its authored frame provenance instead. Test endpoint roll, closed-loop holonomy, 180° quaternion ambiguity, and multi-axis pose branches rather than selecting an arbitrary renderer fallback.
7. **Identity is not collision stability:** `(s,θ)` labels survive deformation, but foldover can map different coordinates onto overlapping locations. A game-authoritative collision mesh needs explicit stable topology and validated deformation, not just a stable chart.
8. **Topology and performance untested:** the experiment does not meshing, bmesh/CSG, glTF skin export, dynamic LOD, material charts in Aitna, or Rust/wasm equivalence. It also does not prove deterministic floating-point behavior across devices.

## Suggested next falsifiable experiment (before syntax)

Compare **three** pose-dependent organic constructions under identical reference skeletons, rest geometry, material anchors, and deformation cases:

- A framed, cross-sectionally varying posed sweep (this spike).
- The bone-contribution field from the soft-tissue-envelope plan.
- A hybrid with an explicit, checkable connection between a swept limb and an implicit shoulder/pelvis junction.

Test a straight tail, raptor tail, raptor neck with jaw, and one branching thigh/pelvis. Require stable charts/feature IDs, no unexplained orientation flips, thickness/volume metrics, declared DOF-domain validity diagnostics, and comparable Unreal-target GLB exports. Benchmark exact shape vs. skinned output and direct preview cost. Keep source geometry semantics distinct from realization resolution.

Only after that should Aitna choose whether a **deformation scope** denotes a general `pose → geometry` family of values (likely more reusable) and whether a new keyword is warranted. Do not repurpose an existing `skin` head without reviewing the current grammar and terminology collision flagged in the existing envelope plan.

## 2026-11-02 clarification: angular deformation versus the stress-test amplitude

The prototype's `STRONG` pose has four FK **controls**, of which the root is
identity. The remaining three controls are placed at normalized rest-path
`s = 0.25, 0.50, 0.75` and carry the following **local** angles:

| Control | STRONG Y (rad) | STRONG Z (rad) | 0.7× Y/Z (degrees) | 0.7× combined local SO(3) angle |
| --- | ---: | ---: | ---: | ---: |
| 1 | +0.66 | +0.55 | +26.5°, +22.1° | 34.3° |
| 2 | −1.03 | −0.77 | −41.3°, −30.9° | 51.2° |
| 3 | +0.90 | +0.67 | +36.1°, +26.9° | 44.7° |

Each input is scaled in **radians** before local quaternion composition
`Qx(ax) Qy(ay) Qz(az)` and FK. Thus amplitude 0.7 denotes ONE sampled
point on a one-dimensional ray through the 9-dimensional rotation-control
space (3 controls × 3 rotational DOF). Neither a geodesic SO(3) angle nor
its Euler components should be called a biological joint flexion angle
unless the local anatomical axes are explicitly established. Cancellations
from the alternating signs mean net tip orientation is likewise not the
sum of absolute control angles.

**The test controls are not vertebrae.** No vertebral count, specimen,
articulating facets, intervertebral disc/cartilage thickness, neutral pose,
or tissue constraints were modelled. The 0.7 fold threshold is therefore
not an anatomical maximum. It would be incorrect to compare these numbers
to per-vertebra fossil ROM estimates as though they described the same joint.

### Requirement for the next research slice: an anatomical feasible-pose set

1. Author named anatomical axes and rest frames at actual joints; specify
   whether each control represents ONE intervertebral joint or a coarser
   anatomical segment comprising many joints. In the latter case explicitly
   define how joint rotations are distributed along that segment.
2. Represent a *coupled feasible-pose set* `A_i` for each joint, rather
   than a scalar maximum bend. At minimum include asymmetric dorsal/ventral
   and lateral ROM, axial torsion, and coupling between these axes. Use an
   empirical feasible volume where measured; an ellipsoid/convex function
   is an approximation, not the denotation of anatomy by fiat.
3. Consider translations where mobility reconstruction requires them.
   A rotational box can exclude viable poses; there is published evidence
   that real articular mobility can require all 6 DOF.
4. For a smooth tail/neck spline, represent local *curvature and torsion
   density* as another possible control-space view, with an explicit
   mapping to vertebral joint rotations and finite arc lengths. Reuse
   Aitna's path+frame semantics; keep the rest-shape authoring separate
   from pose deformation.
5. Validity has TWO gates: the anatomical joint configuration is within
   its feasible-pose set, AND the posed surface is geometrically valid.
   A biologically allowed posture that folds the authored sweep is a
   modelling/representation failure requiring diagnosis; it must not
   silently shrink the animal's ROM to fit the mesher.
6. Capture provenance and uncertainty for every fossil-derived bound.
   Fossil bone geometry alone does not fix in-vivo motion because cartilage,
   ligaments, muscle, and pose-dependent articulation are not preserved.

Published methodological context (not numerical sources for THIS raptor):
- Manafzadeh & Gatesy (2022), *Advances and Challenges in Paleobiological Reconstructions of Joint Mobility*, DOI: `10.1093/icb/icac008`.
- Manafzadeh et al. (2021), *Paleobiological reconstructions of articular function require all six degrees of freedom*, DOI: `10.1111/joa.13513`.
- Taylor (2014), *Quantifying the effect of intervertebral cartilage on neutral posture in the necks of sauropod dinosaurs*, DOI: `10.7717/peerj.712`.

No real dromaeosaur tail ROM values are asserted in this spike.
## 2026-11-02: Animated human, quadruped and tail viability tests

The [anatomy joint stress test](2026-11-02-anatomy-joint-stress-test.md)
uses six animated FK fixtures to test the SAME proposed posed-path sweep
against conventional LBS and local surface inversion checks. Human elbow
(60°), human knee (45°) and quadruped foreleg (40°) flexions already produce
inverted swept surfaces; the bent quadruped hindleg fails even at rest.
These results **invalidate the current candidate deformation law for general
basic limb modelling**, not every possible pose-dependent path model. The
original soft-tissue field approach remains open. No Aitna syntax or DOF
changes are proposed.
