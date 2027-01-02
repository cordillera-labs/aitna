---
title: The box of a shape
summary: `bounds(s)` is the smallest box round a shape: use its faces, its edges and its places to fit another part.
heads: bounds
also: bounding box, size of a part, extent, dimensions, width, height, how big, fit around, crate, tray, case, packaging, AABB, envelope, measure a shape
---
# The box of a shape

`bounds(s)` gives the smallest box that holds `s`, with its sides along X, Y and Z. It is a solid like each other box.

```aitna
let glass: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.25)
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

packed_rod = shape {
  param tilt: angle in 0..60° = 35°
  let rod: Solid = (cyl(0.02, 0.2) ∪ (sphere(0.035) |> move((0, 0, 0.1)))) |> roty(tilt)
  let room: Solid = bounds(rod)
  let floor: Surface = planar(normal: (0, 0, -1)) on room
  let front: Surface = planar(normal: (0, 1, 0)) on room
  let lip: Solid = sweep(disc(0.004)) along ((∂ floor) ∩ (∂ front))
  part goods = rod
  # the tray lies under the box and is as large, for each value of `tilt`
  part tray = ((room |> move((0, 0, -0.008))) ∖ room) ∪ lip
  finish goods with: glass
  finish tray with: grey
}
```

![An orange rod with a ball on its end leans over a grey tray, and the tray is exactly as wide as the rod](../images/shapes-box-of-a-shape.webp)

<!-- signature bounds -->
`bounds(s)`.
<!-- end -->

## Rules

- **The box is exact.** It does not come from the mesh, so a round shape has its true size, also when it is turned.
- Its faces have names as on a `cube`: `planar(normal: (0, 0, 1)) on bounds(s)` is the top, and `(∂ top) ∩ (∂ front)` one edge.
- It takes a solid, a group, the copies of a layout, or a part. The box is that of the shape as it was made, before an
  `attach` or a joint moves it.
- An empty shape has an empty box. A flat shape or a path has no inside, so it has no box: give it a thickness first.
- **`bounds` never estimates.** Where a cut, an intersection or a `bevel` takes the outermost place, or for a smooth `loft`, it can stop
  with an error. The message names the side and what to write in its place, most often `bounds(body)` with the body before the cut.
- To look at a size, and not to use it in the program, run `aitna measure`.

See also: [Name a face or an edge](../place/faces-and-edges.md), [The commands](../start/commands.md).

## Mistakes

```aitna wrong
part tray = bounds(quad(1, 1))  # E-SORT: write `bounds(quad(1, 1) |> extrude(0.01))`
part tray = bounds(rod, ball)   # E-ARG: `bounds` takes ONE shape: write `bounds(rod ∪ ball)`
```
