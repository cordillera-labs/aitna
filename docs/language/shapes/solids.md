---
title: Solids
summary: The seven basic solids, their sizes, and where each one has its origin.
heads: cube box cyl cone prism sphere
also: torus, ring, donut, cuboid, block, cylinder, frustum, tapered, hexagon, ball, primitive, centered, center=true
---
# Solids

Six words make the basic solids. All sizes are in metres. All but `box` have their centre at the origin, and stand up along Z.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

basic_solids = shape {
  part block = cube((0.1, 0.08, 0.06)) |> move((-0.3, 0, 0.03))
  part slab = box((-0.2, -0.04, 0), (-0.1, 0.04, 0.03))
  part post = cyl(0.04, 0.1) |> move((0, 0, 0.05))
  part spike = cone(0.045, 0.1) |> move((0.12, 0, 0.05))
  part bucket = cone(0.03, 0.08, 0.045) |> move((0.24, 0, 0.04))
  part nut = prism(6, 0.045, 0.04) |> move((0.36, 0, 0.02))
  part ball = sphere(0.04) |> move((0.47, 0, 0.04))
  finish all with: grey
  finish slab with: orange
}
```

![Seven solids in a row: a block, an orange slab, a post, a cone, a bucket, a six-sided nut and a ball](../images/shapes-solids.webp)

<!-- signature cube -->
`cube(1)` or `cube((1, 2, 3))`. Names: `size:`.
<!-- end -->
<!-- signature box -->
`box((0, 0, 0), (1, 1, 1))`. Names: `min:` `max:`.
<!-- end -->
<!-- signature cyl -->
`cyl(0.5, 1)`. Names: `radius:` `height:`.
<!-- end -->
<!-- signature cone -->
`cone(0.5, 1)`. Names: `radius_base:` `height:` `radius_top:`.
<!-- end -->
<!-- signature prism -->
`prism(6, 0.5, 1)`. Names: `sides:` `radius:` `height:`.
<!-- end -->
<!-- signature sphere -->
`sphere(0.5)`. Names: `radius:`.
<!-- end -->

## Rules

- **`box` takes two corners, `cube` takes sizes.** `box((0, 0, 0), (0.1, 0.1, 0.02))` starts at the origin. `cube((0.1, 0.1, 0.02))`
  has its centre there.
- **To stand a solid on the ground**, move it up by half its height, as the program does. Or raise a flat shape:
  `disc(0.04) |> extrude(0.1)` starts at z = 0.
- `cube(0.1)` with one number has three equal sides. `cone` with a third number has a flat top.
- `prism` takes the distance from the centre to a corner, not to a flat side. It has a flat side toward −Y.
- Each size also has a name: `cyl(radius: 0.04, height: 0.1)`. Give a size by place or by name, not both.
- To lay a `cyl` on its side, turn it: `|> roty(90°)` points it along X, and `|> rotx(90°)` along Y.
- **A ring, or torus, has no word of its own**: `sweep(disc(0.012)) along (circle(0.05))`, see [Sweep](sweep.md). A flat ring is
  `annulus(0.03, 0.05) |> extrude(0.01)`.
- A `sphere` has no faces and no edges to select. The other five have both.

See also: [Flat shapes](flat-shapes.md), [Revolve](revolve.md) for any round form.

## Mistakes

```aitna wrong
part bad = box(0.1, 0.1, 0.1)                       # E-ARG: `box` takes two corners; for sizes write `cube((0.1, 0.1, 0.1))`
part bad = cyl(0.04)                                # E-ARG: give the height too
part bad = cylinder(0.04, 0.1)                      # E-NAME: the word is `cyl`
part bad = cyl(diameter: 0.08, height: 0.1)         # E-ARG: only `radius:`
part bad = cube((0.1, 0.1))                         # E-ARG: three sizes
```
