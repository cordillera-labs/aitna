# General animation trajectories: ease versus trajectory

Status: accepted design, implementation required. Target: PR #47 / feat/skinned-deformation-phase1.

## Authoring contract

`animate <channel> ... ease:<fn>` remains the normalized-progress driver: the function receives u in [0,1], returns dimensionless progress (intentional overshoot permitted), and is mapped across the optional `over:` coordinate subrange. Existing named easing families and defaults must remain compatible. Extend `ease:` to ordinary user-authored functions with one numeric argument through the shared expression evaluator.

`animate <channel> ... trajectory:<fn>` is the mutually exclusive alternative. The function receives local animation time t in seconds, and returns the **physical typed coordinate** of the channel (angle in radians for hinges, distance for slides, etc.). No implicit normalization or range remapping. Joint-declared bounds remain authoritative. Existing `over:` must be rejected for trajectory, not silently ignored. Reject simultaneous `ease:` and `trajectory:`, invalid types, missing finite duration, nonfinite samples, and samples outside joint bounds. Preserve explicit `once`, `loop`, `pingpong` semantics, with time wrapping/reversal defined consistently; validate loop seam continuity or report it explicitly. `period:` or `rate:` defines the finite sampling window; no hidden duration.

## Implementation

- Parser, both grammar implementations, AST, Rust AST/IR, semantic checker, formatter/serializers, manifest and parity tests must agree. Avoid Python-only support.
- Reuse the existing named function, arithmetic, expression and type-checking machinery; do not create a separate animation mathematics evaluator.
- Introduce a single driver variant in the animation IR (eased range sweep or direct coordinate expression). Existing glTF joint channels, skinning, morph correction, baking and playback consume the same resolved q(t) coordinates.
- Ensure actual evaluator/export path samples the authored function at the correct time, including multiple coordinated channels and off-keyframe interpolation.
- Test ordinary `fn` in `ease:`, ordinary `fn` in `trajectory:`, rejection of both, rejection of trajectory+over, typed hinge and slide, bounds, nonfinite values, period/once/loop/pingpong, seam, and Python/Rust parser and IR equivalence.
- Integrate tools/iterate/leg_gait_ik.py external analytic IK gait into the source-authored leg using trajectories. Generate actual GLB and Blender/Cycles MP4 with enough frames to inspect planted stance, swing and joint motion. Keep quality gates strict; do not label the gait complete without real render evidence.

Future IK declaration is optional syntactic sugar lowering to the same trajectory IR; it is not a core runtime animation system.
