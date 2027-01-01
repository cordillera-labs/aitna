# Procedural pose-space corrective morph generation (research direction)

**Status: RESEARCH PLAN / NOT RATIFIED (2026-11-02).** Parent: [engine-agnostic skinning and target lowerings](2026-11-02-engine-agnostic-skinning-and-target-lowerings.md). No Aitna syntax, DOF changes, or production exporter change is proposed.

## Why investigate

The [anatomical stress tests](2026-11-02-anatomy-joint-stress-test.md) show that a posed path sweep folds at elbow/knee joints. A follow-up generated conventional GLB skins, but simple LBS/DQS also exhibit deep-flexion problems. The next research question is whether **procedurally derived corrections with independent geometric objectives** can improve joint quality, and whether those corrections can be lowered faithfully to standard glTF morph-target plus skeletal animation.

The corrected target is **not** the previous re-swept surface; fitting to that already invalid geometry would only reproduce its failures.

## Established approaches worth comparing

- **Pose Space Deformation (PSD)**: Lewis, Cordner & Fong (2000), *Pose Space Deformation: A Unified Approach to Shape Interpolation and Skeleton-Driven Deformation*, SIGGRAPH. Corrective examples interpolate in pose space. DOI: https://doi.org/10.1145/344779.344862
- **EigenSkin**: Kry, James & Pai (2002), *EigenSkin: Real Time Large Deformation Character Skinning in Hardware*, SCA. Low-rank representation of example pose corrections. https://doi.org/10.1145/545261.545281
- **SMPL**: Loper et al. (2015), *SMPL: A Skinned Multi-Person Linear Model*. Pose-dependent blend shapes are functions of joint rotations. https://smpl.is.tue.mpg.de/
- **STAR**: Osman, Bolkart & Black (2020), *STAR: Sparse Trained Articulated Human Body Regressor*. Localized, shape-aware pose correctives. https://star.is.tue.mpg.de/
- **Neural Blend Shapes**: Li et al. (2021), *Learning Skeletal Articulations with Neural Blend Shapes*. Predicting skin bindings and corrective shape bases. https://peizhuoli.github.io/neural-blend-shapes/

These are **conceptual precedents**, not algorithms implemented or reproduced by this research spike. This spike tests a simple explicit, local corrective generator and pose interpolation, not ML training or biological realism.

## Proposed offline research pipeline

1. Author a procedural rest mesh via existing Aitna geometry and bind it to existing joint frames and DOFs. Verify the rest topology before deformation; a bent quadruped hindleg with a folded rest sweep is **not correctable by skinning alone**. Test Aitna's explicit `elbow … fillet:` corner treatment as a separate rest-mesh control.
2. Generate an **independent geometric reference** at sampled poses via shape/volume/strain constraints and non-inversion penalties. The test must describe the objective, boundary conditions, locality and its assumptions. Reject the reference if it is itself invalid.
3. For each reference pose `q_k`, solve a regularized inverse-LBS problem for a rest-space corrective `delta_k`. In glTF, morph deltas are applied **before** skinning. Treat singular blended transforms as a measurable failure, not a silent numerical fix.
4. Control corrective support with a joint-local influence field, not an anatomy-specific language keyword. Compare per-pose key shapes, localized pose-space interpolation and reduced-rank correction bases.
5. For standard GLB, export fixed skeletal skin weights, morphed positions/optional normals, and **baked synchronized skeletal and morph-weight clips**. Runtime arbitrary-DOF pose drivers are **not specified by glTF 2.0**; report that limitation. A separate native Unreal backend can lower authored pose-conditioned functions into target-specific runtime assets without changing Aitna's meaning.
6. Evaluate *held-out poses*, not just training samples, and publish animated visual comparisons and all failures.

## Math and validation contract

Let `x_0` denote a rest vertex, `w_i` its fixed bone influences, and `T_i(q)` rest-to-pose joint transforms.

```text
B(q) = sum_i w_i R_i(q)                          (3x3 blended rotation)
LBS(x_0, q) = B(q) x_0 + sum_i w_i t_i(q)
reference(q) = an independently constructed geometrically constrained target
delta_k = argmin_delta ||B(q_k) delta - (reference_k - LBS_k)||²
          + lambda ||delta||² + mu * (spatial smoothness)
corrected(q) = LBS(x_0 + sum_k a_k(q) delta_k, q)
```

When `B(q)` approaches singularity, inverse targets can be arbitrarily large. Report condition numbers and residual, cap correction magnitude, regularize the inverse, and show loss/failed cases. Morph basis compression and pose-driver fitting are separate errors from the reference solver.

**Minimum checks:** (a) neutral pose identity/no corrective activation; (b) continuous weights and no frame-boundary pops; (c) glTF exported animation genuinely reconstructs the CPU corrected pose, not just valid JSON; (d) held-out angle error; (e) local inverted-wall samples, separate from global self-contact; (f) normal/area/volume/strain and nonlocal movement; (g) artifact size and target count; (h) visual GIF comparison at consistent scale. Good metrics do not alone imply plausible anatomy.

## Key architectural boundary

Aitna's denotation must remain engine agnostic. GLB is a priority **consumer**, not the ceiling of the language. Aitna may one day describe pose-dependent corrections in its typed IR and realize them through GLB morphed clips, Unreal native pose-driver/corrective assets, or an exact internal evaluator. Never silently discard corrections or interpret a backend approximation as exact.

**Scope discipline:** research a practical corrective target and GLB output first; defer projection/AI concept art optimization, neural models, tissue simulation, new syntax and species-specific anatomical constraints until the basic biped/quadruped limb tests pass.
