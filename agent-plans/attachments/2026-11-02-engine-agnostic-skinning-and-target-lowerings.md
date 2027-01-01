# Engine-agnostic character deformation: skinning experiment and future target lowerings

**Status: EXECUTED RESEARCH, NOT RATIFIED (2026-11-02).** This is a continuation of [posed-path anatomy viability tests](2026-11-02-anatomy-joint-stress-test.md) and [soft-tissue envelopes](../2026-08-14-soft-tissue-envelopes.md). No grammar, DOF-domain, or native engine-export decision is proposed here.

## Decision boundary: authoring semantics are not GLB semantics

Aitna's authored denotation is engine agnostic. It may eventually denote a procedural rest surface, its attachment to an articulated rig, a deformation function over declared DOFs, and optional procedural corrections. **GLB is a priority consumer, not the ceiling of denotation.** Direct Unreal/native lowerings may preserve useful behavior that glTF core cannot express as runtime constraints or pose-driven morphs. Blender, offline field evaluation, and other real-time consumers may require different representations. Every lowering must report approximation/loss; silently omitting an authored deformation is unacceptable.

A production architecture must separate:

1. **Rest geometry**, expressed with Aitna's existing sweeps, lofts, fields, named regions and stable chart/anchor provenance; its truth must not be defined by export tessellation.
2. **Articulation**, using existing named joints, frames, and DOF ranges; **do not impose human/animal anatomy semantics on authors**.
3. **Binding/deformation semantics**, potentially authoring-relevant but still *unselected*: procedurally generated fixed vertex influences, a more exact posed field/surface, corrections, or multiple equivalent/approximate representations.
4. **Consumer lowering**: GLB skin/joints/IBMs/animation and optional morph target; Unreal skeletal mesh plus a native runtime correction/rig mechanism, if useful; other consumers using their own equivalents. Exporters should not invent a new meaning for a joint or deform field.

**V1 investigation:** what does *standard conventional skinning generated from procedural rest geometry* do on basic human limbs, quadrupeds and tails? Prior tests showed that rebuilding a surface as a deformed sweep could locally invert the wall at modest elbow/knee flexion. We must not put that path-deformation law in the language without a better demonstration. Skinning is a candidate *lowering*, not proof of a satisfactory authoring denotation.

## Reproducible experiment

From repository root, after installing `numpy`:

```sh
python3 tools/research/procedural_skinning_spike.py --test
python3 tools/research/procedural_skinning_spike.py --output build/procedural_skin
```

The script imports the **same six anatomical fixtures** from `pose_sweep_anatomy.py` and samples one static rest mesh with a fixed `(s,theta)` chart. It derives normalized, fixed bone weights from the same overlapping influence functions previously used to deform the centerline; the mesh is no longer re-swept at runtime. It evaluates two deformation methods:

- **LBS**: fixed mesh, weighted current-bone transform times inverse rest-bone transform; four influences maximum per vertex. This is glTF core's standard skinning mode.
- **DQS**: the same rest mesh and weights under hemisphere-aligned rigid dual-quaternion interpolation. Comparison only: **glTF core does not prescribe DQS**, so exported GLBs use LBS, not DQS.

Both are sampled over the same authored joint configurations, with local surface inversion and side-wall area diagnostics. We also create six **real animated GLBs** plus a seventh with a demonstration corrective morph target. The GLB writer emits mesh positions, indices, `JOINTS_0`, `WEIGHTS_0`, UVs, joint hierarchy, skin inverse-bind matrices, and real bone-rotation animation channels; the corrective variant includes a morph target and a baked `weights` channel. Tests independently decode the GLB buffer/accessors, reconstruct global joint matrices, apply inverse binds, and compare the reconstructed animated vertices against local LBS. All six fixture GLBs and the corrective file were opened by an independent `trimesh` GLB loader.

The *corrective* fits one rest-space offset per vertex by inverting the LBS transformation **at one test pose**. It exactly reproduces that pose's **previously failing re-swept surface** when its morph target is fully active. This proves the output representation and inverse fitting equation, **not a high-quality corrective**; we must never treat an invalid target as evidence of fidelity. For arbitrary runtime poses, pose-dependent correction weights require a native engine mechanism or other explicit lowering; a GLB morph animation clip is only a sampled demonstration.

## Observations (48 rings × 16 sections; arbitrary model units)

The table reports the portion of sampled side-wall locations where the signed local Jacobian reverses, **not a proof of global self-intersection or perceptual quality**. The neutral digitigrade hindleg is already invalid as authored geometry.

| Fixture and tested flexion | LBS inverted | DQS inverted | Interpretation |
|---|---:|---:|---|
| Human arm, 60° elbow | 0% | 0% | Both pass this narrow local inversion check |
| Human arm, 145° elbow | 1.77% | 3.13% | Both fail at deep flexion; DQS not universally safer |
| Human knee, 45° | 0% | 0% | Both pass this narrow check |
| Human knee, 135° | 1.63% | 2.72% | Both fail at deep flexion |
| Quadruped forelimb, 40° elbow | 0.41% | 0.41% | Neither passes even the mild test in this geometry |
| Quadruped hindlimb, neutral bent pose | 1.63% | 1.63% | The authored rest geometry fails before any skinning |
| Raptor tail, moderate bend | 0% | 0% | Promising for gentle elongated articulation |

Differences from the earlier results arise from using **a fixed rest mesh** instead of rebuilding the sweep every pose, with a different sampling grid; do not compare percentages directly. The DQS experiment is a rigid-transform comparison, not an exportable DQS skin in generic glTF. Cross-sectional volume, muscle bulge, self-collision, skin sliding, attachment identity, normal continuity, and accurate biological proportions are *not* solved here. The tests validate technical GLB round-trip structure and reproduce failure cases, not anatomical acceptability.

## Next investigation, before modifying the language

1. Test alternative **procedural weight-generation laws** (surface-specific influence kernels, joint-centered optimization, regional binding) with fixed rest geometry; do not assume the path's centerline weights work for tissue.
2. Distinguish **invalid rest geometry** from **invalid deformation** with separate reports. Add mesh-normal, cross-section/volume, local strain and global collision checks; review actual animated renders, not just scalar scores.
3. Evaluate correction strategies against **independent plausible target poses**, rather than fitting to the invalid current posed sweep. Check interpolation across the DOF range, not just a keyframe.
4. Retain Aitna's engine-agnostic denotation and compare GLB-target output with any later **native Unreal target** for runtime corrective behavior, including explicit fidelity reports. A native Unreal exporter is a separate proposed engineering effort, not something this PR has implemented.
5. **Longer term, not v1:** images or calibrated orthographic drawings from concept art can supply silhouette and landmark objectives for fitting **fixed** skin weights and procedural pose-space corrections. Several projections can be inconsistent or underconstrain 3D; any optimizer needs confidence weighting, priors, error reports, and provenance. Pose-keyed correction functions belong to Aitna's denotation if accepted—not to one exporter. GLB can bake selected clips and morphs; a native engine consumer could evaluate the pose-dependent functions directly.

### Minimum useful gate

Before any new deformation syntax is ratified: produce viewable, exportable, satisfactorily deforming **human elbow and knee**, **quadruped fore/hind joints**, and **tail** across selected joint-range tests, without mesh foldover or implausible shortening. The current algorithms fail that gate. This is a research result, not an approval to introduce a generic `deform` block.
