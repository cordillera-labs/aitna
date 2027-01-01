# The shaders

The live viewport draws a model with shaders where a file would hold a picture. The folders follow the STAGES of the
pipeline. A folder exists when a file is in it.

| Stage | It answers | Where |
|---|---|---|
| `math` | functions that more than one stage uses: hash, noise, cell distance | `math/noise.glsl` |
| `geometry` | where the surface is | nothing yet; three places, below |
| `surface` | which material is at this point | `surface/` here, `ide/shared/shaders/surface/` for what joins it to Three.js |
| `view` | what the editor shows and no export has: the cut of the X-ray, the glow of a changed part | `ide/shared/shaders/view/` |

Three.js makes the light, so there is no folder for it.

## The three places of `geometry`

- **`geometry/base`, a generator:** (a place on the surface, the params) → a point. Example: the strip of a ball that
  rolls along an edge. Each one belongs to one kind of shape.
- **`geometry/deform`, a deformation:** a point → a point, of a finished surface. Example: a bend along a curve. It
  knows nothing of the shape, so one serves each generator. They chain, and the order counts. The normal goes through
  the derivative `J` of the map: the cofactor matrix of `J` times the normal, then normalized.
- **`pose`:** one rigid matrix for each part. Three.js applies it, so there is no shader of ours.

Which one is a new shader? Does it need to know which shape it draws? Then `base`. Does it only move the points that it
gets, and distances inside a part change? Then `deform`. Do no distances change? Then `pose`.

A size that moves is `base` with another param and not `deform`: a stretch of the points turns an exact round into an
ellipse.

## What one stage hands to the next today

`rust/aitna-wasm/src/realize/three.rs` writes the attributes, and `ide/shared/three-target.js` gives them to the shader.

| Value | Name | What it is |
|---|---|---|
| the position on the screen | `gl_Position` | from Three.js: camera × pose × position |
| the normal | `normal` | from Three.js, in the space of the camera. The relief of a material turns it |
| the position that a solid pattern reads | `vAitnaP` | metres, in the frame of the part BEFORE its placements and its pose |
| the same as a share of the box of the part | `vAitnaG` | 0 to 1 on each axis, for a pattern with `scale:` |
| the normal of the face in that frame | `vAitnaN` | the same for the whole face. It says which cell shows on the border of two |
| the coordinate of a chart | `vAitnaU0` to `vAitnaU3` | the UV sets of the mesh |
| the width of a pixel in each coordinate | `aitnaWP`, `aitnaWG`, `aitnaWU0` … | a kernel leaves out the detail that a pixel cannot hold |

Only the values that a material reads are there. No shader knows its part: Three.js draws one mesh with one material, so
the material is the program and its uniforms (`aitnaK`).

**A pattern and a body that changes its form.** A pattern must read the point before `deform`, so that the grain goes
with the wood. No shader deforms today: the kernel builds the part again for each value of the param, and the pattern
then reads the position on the NEW body. So in the live viewport the grain stands still and the body moves through it. A
GLB has one raster and one set of UV for the whole clip, so there the grain goes with the body. Keep this in mind when
the first deformation comes: `vAitnaP` must come from the point that goes in.

## Who defines a kernel

`rust/aitna-core/src/texbake.rs` DEFINES each pattern, because the bake of a GLB uses it. The GLSL is the same arithmetic
in float32. Two gates hold them equal: `cargo test -p aitna-core shader` writes the values of the bake to
`ide/test/shader/kernels.json`, and `ide/test/browser/shader-kernels.test.mjs` compares the shader with them.

## To add a pattern

1. Write it in `texbake.rs`, and in the Python reference.
2. Write the same arithmetic in `surface/patterns.glsl`, with its value for a wide pixel.
3. Name it in `kernel` of `surface/patterns.rs`, with its work. The tests there then ask for its cases.
4. Run `REGOLD=1 cargo test -p aitna-core shader`, and the browser test.
