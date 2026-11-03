# Posed-path sweep: animated limb and tail stress test

**Status: EXECUTED RESEARCH / NEGATIVE RESULT FOR THIS DEFORMATION LAW (2026-11-02). Not ratified.**

This is the continuation of [the raptor-tail path-sweep spike](2026-11-02-posed-path-sweep-spike.md) and [the still-unsurveyed soft-tissue plan](../2026-08-14-soft-tissue-envelopes.md). **The user specifically asked to evaluate basic human, quadruped and tail articulation BEFORE any new language feature or anatomy-related restriction.** Aitna already provides DOF ranges; adding an anatomical constraint system is not this investigation's purpose.

## Reproduce real animated mesh deformation

```sh
python3 -m pip install 'numpy>=2,<3' 'matplotlib>=3.8,<4' 'pillow>=10,<12'
python3 tools/research/pose_sweep_spike.py --test
python3 tools/research/pose_sweep_anatomy.py --test
python3 tools/research/pose_sweep_anatomy.py --render \
  --output anatomy_results.json --render-dir anatomy_animations --frames 25 --fps 12
```

A GitHub Actions workflow, **manual dispatch only**, runs the tests and uploads the six generated animation GIFs and machine-readable measurements as an artifact. Animations are generated data, not source binaries checked into the repository. Each GIF compares the exact-in-this-prototype posed path sweep **left, turquoise**, with conventional *linear blend skinning (LBS) of the rest mesh* **right, purple**. **Red** marks sampled locally inverted patches of the posed sweep. The GIFs show real frame-by-frame FK evaluation and newly generated mesh surfaces, **not retimed static illustrations**; the poses are deliberately *illustrative*, not mocap or scientifically validated ROM data.

Source: `tools/research/pose_sweep_anatomy.py` (reuses `pose_sweep_spike.py`). Data: `tools/research/pose_sweep_anatomy_results.json`. 9 targeted tests passed, including assertions that the known failure cases reproduce; green tests **do not mean the model passed the anatomical viability gate**.

## Geometry and animation fixtures

| Fixture | Test sequence and named joints | Key pose comparison |
|---|---|---|
| Human arm | Shoulder swing, elbow 0–145° flexion | 60° elbow and 145° elbow |
| Human forearm twist | 90° elbow plus 60°–120° local axial forearm rotation | 90°+120° twist |
| Human leg | Hip swing, knee 0–135° and ankle | 45° knee and 135° knee |
| Quadruped foreleg | Shoulder, elbow 40°–125°, carpus | 40° and 125° elbow |
| Quadruped digitigrade hindleg | Hip, stifle, hock with a bent *rest* centerline | Neutral and −115°/100° stifle/hock |
| Raptor tail | Original source webpage's seven width/height profile stations | Four spatially phased joint rotations, traveling oscillation |

The continuous animations traverse the specified test range with a smooth periodic driver, not an actual creature locomotion solver. Joint rotations are local XY Z in degrees, with actual FK and quadrilateral surface reconstruction at every sampled frame. Skeleton placements, stations, proportions and angles are authored stress fixtures, not a biological model of any particular human or quadruped species. No new Aitna syntax and no anatomy rules are proposed.

## Quantitative findings

Signed local surface-area Jacobians are sampled on a 49-ring × 24-section grid for the explicit key poses; failures are corroborated with a finer 97 × 48 grid. A value <= 0 means a local loss or reversal of orientation for this single sweep. It is **not** a global self-intersection test, nor a proof of topology or watertightness. Distances are arbitrary model units.

| Fixture | First tested key pose already failing | Inverted samples at first failure | Inverted samples at deepest tested pose | Max sweep-vs-LBS point deviation at deepest pose |
|---|---|---:|---:|---:|
| Human arm | Elbow 60° | 1.24% | 2.39% at 145° | 0.122 |
| Human arm twist | Elbow 90° | 2.48% | 2.13% at 90° + 120° twist | 0.134 |
| Human leg | Knee 45° | 1.15% | 2.57% at 135° | 0.134 |
| Quadruped foreleg | Elbow 40° | 1.77% | 3.01% at 125° | 0.106 |
| Quadruped hindleg | **Neutral/rest** | 1.77% | 5.50% at deepest pose | 0.112 |
| Raptor tail | No failure at mild pose | 0% at +15°/+20° etc. | 1.51% at highest multi-axis test | 0.110 |

**Takeaway:** for this particular **LBS-deformed centerline + blended bone-frame + elliptical sweep** implementation, simple elbows and knees are already invalid at modest flexion. The current candidate does **not** pass a reasonable basic-limb gate. The tail is promising at modest deflections, but not reliable throughout all tested amplitudes.

In the *continuous clips* (33 × 16 samples at 25 time points), peak inversion fractions were 3.43% (human arm), 2.02% (arm twist), 2.42% (human leg), 3.02% (quadruped fore), 5.65% (quadruped hind) and 0.40% (traveling tail). The continuous and key-pose numbers intentionally use different sample grids and motion paths: do not compare their percentages as if they were exactly the same experiment.

### Controls: resolution, thickness, and joint smoothing

- **Refinement does not remove failures.** Elbow 60°: 1.09% at 25 × 12, 1.24% at 49 × 24, 1.60% at 97 × 48. Knee 45°: 0.36%, 1.15%, 1.21%. Quadruped foreleg 40°: 1.45%, 1.77%, 1.82%. Bent hindleg at neutral: 1.45%, 1.77%, 1.95%.
- **Increasing transition width postpones, but does not solve, flexion failure.** For the 60° elbow, transition half-width `s=0.17` removed sampled inversions where `s=0.085` failed. At 145°, a half-width of 0.17 still produced 3.55% inversion. Smoothing that much spans a substantial part of both bones, so tissue anchoring is another concern.
- **Thinning is not a general repair.** Scaling human arm radii down to 35% still produced local inversions at 145° (1.74% on a 65 × 32 grid); tail radii down to 50% removed inversions at the highest test pose. The failure depends on curvature, radius/profile and the *posed path construction* itself.
- **An ideal circular hinge fillet makes a different tradeoff.** For two 1.0-unit segments and a tube radius of 0.18, choosing a slightly larger circular fillet radius of 0.205 gives the local curvature clearance `R − r = 0.025`. But geometrically joining the original two straight segments then trims each by `R tan(theta/2)` and yields total path length `L1 + L2 − 2 R tan(theta/2) + R theta`. At 145° the total centerline is just **60.9% of the original length**. Avoiding a local fold this way comes at an untenable ~39% contraction of the modeled longitudinal coordinate. This is an **analytic comparison**, not a working alternative engine or claim about actual elbow flesh.

## What this does and does not refute

The failure is a **falsification of the current simple deformation law**, NOT proof that all pose-dependent paths or lofts must fail. There are still untested alternatives (joint-aware bridge surfaces, regional tissue blending, explicit cross-section displacement/flattening, field joints, implicit-to-parametric transitions). To justify further language design, the next research should demonstrate an **entire arm + knee** with a specific improved law that passes a repeated validation suite across flexion and twist, without artificial longitudinal contraction or geometry inversion.

The failures also highlight that a single closed swept tube is a poor universal model for *branching* hip/shoulder/thigh junctions. It can remain excellent for tails and relatively gentle tubular body sections while an alternative junction denotation handles articulations. **We should not ratify a new `deform` scope just because the tail looks good.**

Limitations intentionally left for later: true surface self-contact (especially folded limb-to-limb contact), inter-part collisions, skin volume, muscle bulging, surface-normal deviation, UV stretch/feature motion, end-cap integrity, animation curves from actual motion capture, species-specific physical ranges, and comparison against true posed implicit envelopes. The current `frame_direct` also uses the known global-UP rest-frame shortcut, so the experiment is not a full general 3-D rigging implementation.
