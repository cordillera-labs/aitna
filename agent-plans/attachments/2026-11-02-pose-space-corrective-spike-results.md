# Pose-space corrective GLB experiment: anatomical joint fixtures

**Status: EXECUTED RESEARCH SPIKE — NOT RATIFIED (2026-11-02).**

This is a concrete follow-up to [the procedural-corrective research note](2026-11-02-procedural-corrective-morph-research.md), the [conventional skinning spike](2026-11-02-engine-agnostic-skinning-and-target-lowerings.md), and the [animated anatomical stress tests](2026-11-02-anatomy-joint-stress-test.md).

## Executed method

A standalone Python experiment at `tools/research/pose_space_corrective_spike.py` reuses all SIX existing fixtures, their local joint poses, authored ranges and 40 × 16 procedural rest meshes. **No Aitna syntax or interpreter change is involved.**

- Base deform: fixed four-influence LBS skinning on the procedural rest surface.
- **Target generation**: for each chosen pose, optimize *rest-space morph vertex offsets* directly through the actual blended LBS transform, minimizing a **joint-local geometric loss**. The objective penalizes sampled reversed surface orientations, changes in cross-section area, large vertex offsets and spatially nonsmooth corrections. It is a basic differentiable geometry prior implemented in PyTorch, NOT a scanned target, physics simulation, body-volume conservation, or a reproduction of STAR/SMPL.
- **PSD-style compression/activation**: use two pose-key corrective shapes (half and full excursion) for human/quadruped limbs, and four phase-key shapes for the moving raptor tail; interpolate weights through the existing 1-second clips. For ordinary limbs weights depend on the existing periodic excursion parameter; for the tail weights are interpolated by clip phase. General independent multi-DOF pose interpolation is deliberately untested.
- **Portable output**: six standard animated GLB 2.0 files with skinned meshes, joint hierarchy, inverse bind matrices, weights, UVs, rest/morph normals and matching joint-rotation/morph-weight channels. GLB *morph deltas occur before skinning*. A separate independent buffer decoder reconstructed the posed mesh at 0.25, 0.50 and 0.75 clip times for each file with max vertex difference under 4e-5 units. `trimesh` independently opened all six GLBs; this is not Unreal import or an interactive real-time renderer test.
- **Visual output**: six GIFs show CPU-evaluated, matched-camera mesh deformations: LBS baseline versus corrected LBS. The corresponding GLB buffers reconstruct these same authored keyframe deformations. GIFs are not recorded from a running glTF viewer. The manually triggered CI workflow can reproduce GIFs/GLBs as an artifact.

## Measurements

**Local inversion fraction:** fraction of sampled side-wall points with nonpositive signed area Jacobian, evaluated against the authored centerline. Lower is better, but zero does NOT prove absence of global self-intersections, valid end caps, correct volume, or convincing anatomical appearance. This is the same narrow diagnostic as earlier spikes. Numbers are peak over **25 sampled frames** (40 rings × 16 cross-sections), arbitrary model units; labels are illustrative, not species-specific motion data.

| Fixture | Peak LBS inversions | Peak corrected inversions | Max correction displacement |
|---|---:|---:|---:|
| Human arm/elbow | 1.97% | **0.99%** | 0.077 |
| Human forearm twist | 1.64% | **0%** | 0.081 |
| Human leg/knee | 1.81% | **0.16%** | 0.122 |
| Quadruped foreleg | 2.80% | **0%** | 0.118 |
| Quadruped hindleg | 4.11% | **1.64%** | 0.218 |
| Raptor tail | 0% | **0%** | 0.010 |

**At the deep fitted pose (phase 0.5)**, the arm, forearm, leg, and quadruped foreleg have 0% sampled local inversions. However, the human arm's held-out 0.375 pose retains **0.99%**, and the human knee retains **0.16%**. Thus optimization of a few pose keys does not ensure all intermediate poses are valid. The hindleg remains invalid at neutral (1.64%) because its *authored rest surface* already folds: zero morph activation at neutral preserves that failure. It must be corrected upstream with better explicit rest geometry (e.g. Aitna's `elbow ... fillet:` corner construction), not disguised by a pose-dependent correction.

## Limitations / negative findings

1. **This improves an optimization metric, not proven realism.** The target has no measured anatomical surface or reference art. At maximum flexion some corrected silhouettes appear visibly squashed or bulged; their aesthetic realism still needs evaluation.
2. No automatic global self-collision test, true enclosed-volume checks, surface-strain report, biomechanical model, or physical friction/soft tissue response. Side-wall Jacobian alone can be gamed by an optimizer in undesirable ways.
3. Gradient optimization is OFFLINE; interactive playback uses ordinary LBS plus two or four morph targets and synchronized morph weights. The engine-independent denotation is not extended here.
4. A standard GLB supports **baked** morph-weight animation, not a universal runtime driver evaluating arbitrary joint DOFs. A native Unreal backend could eventually export pose drivers from a richer Aitna denotation without limiting the language to GLB.
5. The procedural test geometry has no anatomical hip/shoulder junctions, meaningful muscle layering, skin sliding, real tissue constraints, or character-specific validation. The poses are intentionally synthetic.
6. The morph basis is a few full-resolution pose-key shapes, not a learned low-rank EigenSkin basis, orthographic-concept-art optimization, or proof of compression efficiency. Joint locality is softly encouraged, not guaranteed.

## Reproduce

From the repository root:

```sh
python3 -m pip install numpy torch pillow trimesh
python3 tools/research/procedural_skinning_spike.py --test
python3 tools/research/pose_space_corrective_spike.py --test
python3 tools/research/pose_space_corrective_spike.py --output build/pose_space_correctives --iterations 180 --rings 40 --render --frames 21
```

The script writes `metrics.json`, six animated GLBs (`*_corrected.glb`), and `animations/*.gif`. A manual GitHub Actions workflow `pose-space-corrective-spike.yml` generates downloadable artifacts without consuming CI minutes on every PR update.

## Next experiment

Add a **geometrically independent reference**: e.g. an energy-based deformable volume or joint-specific surface interpolation with documented constraints, plus an explicit rest-mesh fillet control for the digitigrade hindleg. Optimize correction bases against that target and evaluate at unseen *multi-DOF* poses and different body proportions; test proper closed-mesh intersection/volume rather than only local orientation. No new Aitna syntax until those tests demonstrate satisfactory anatomical joints.