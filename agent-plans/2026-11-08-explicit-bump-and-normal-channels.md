# Explicit bump and normal material channels

Status: approved direction; implementation pending. This is a breaking syntax change,
not a documentation-only alias.

## Existing behavior

The material channel currently spelled `normal:` consumes a scalar texture
interpreted as bump height. The authoring cheatsheet defines a unit height of
1.0 as 2 mm of relief. The Python checker currently calls `normal` a
texture-only material channel; the Rust evaluator, texbake and GLB exporter
must be migrated in lockstep. Do not mistake an RGB normal-map image for a
scalar bump field.

## Target semantics

- `bump:` accepts a scalar height Texture. Preserve existing physical
  amplitude and metric pitch semantics. Scalar texture arithmetic combines
  bump fields before differentiation. The geometry remains unchanged.
- `normal:` accepts a **typed vector-normal field**, not an untyped RGB
  texture. An explicit `normal_map(image: ..., space:tangent)` constructor
  is a syntax proposal until implemented and checked. Specify linear decoding,
  handedness, tangent basis, coordinate space and normalization.
- A material may provide both. Evaluate bump-height gradients first, then
  compose the resulting shading normal with the vector-normal field using
  a documented reoriented-normal-mapping (RNM) convention. Define ordering,
  flat-map identity and mirrored-UV behavior. Never add RGB values.
- `displace` remains actual geometric displacement and is independent from
  shading-normal perturbation. Shading normals must not change contact,
  bind pose or geometry.
- Reject the old scalar `normal:` spelling with an actionable diagnostic
  suggesting `bump:`; no silent compatibility alias.
- Keep the material's `normal:` distinct from geometric `normal:` arguments
  (face selectors, frames, axes, etc.). Do not perform a global textual rename.

## Engineering sequence

1. Add red tests in Python and Rust: scalar `bump:` accepted, old scalar
   `normal:` rejected with migration hint, vector `normal:` accepted only
   through a typed normal-field constructor; both channels coexist.
2. Update AST/checker, Rust parser/semantics and material IR/wire version.
   Preserve unrelated geometry-normal arguments.
3. Rename existing scalar-normal realization to bump throughout texture
   baking and Blender backend; migrate all source fixtures and goldens.
4. Implement typed normal-field decoding, explicit tangent/object-space
   transformation and ordered RNM composition in both GLB and Blender paths.
5. Test identity normals, height-only parity, normal-only parity, combined
   normals, UV seams, mirrored UVs, skinned deformation and nonuniform scale.
   Assert actual exported GLB normal textures and render parity, not just
   successful parsing.
6. Update spec, cheatsheet, README examples and migration notes together.

## Leg concrete acceptance

The six-DOF leg fixture must author its fine procedural concrete grain using
`bump:` and retain its source-authored ground. The crack normal-map asset may
be layered only once typed vector-normal decoding is implemented and validated.
CI must export the real Aitna GLB and compare its shading to the Blender
backend; no Blender-only material workaround.
