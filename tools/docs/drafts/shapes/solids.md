---
title: Solids
summary: The seven basic solids, their sizes, and where each one has its origin.
heads: cube box cyl cone prism sphere
also: cuboid, block, cylinder, frustum, tapered, hexagon, ball, primitive, centered, center=true
---
# Solids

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



## Mistakes

```aitna wrong
part bad = box(0.1, 0.1, 0.1)                       # E-ARG: `box` takes two corners; for sizes write `cube((0.1, 0.1, 0.1))`
part bad = cyl(0.04)                                # E-ARG: give the height too
part bad = cylinder(0.04, 0.1)                      # E-NAME: the word is `cyl`
part bad = cyl(diameter: 0.08, height: 0.1)         # E-ARG: only `radius:`
part bad = cube((0.1, 0.1))                         # E-ARG: three sizes
```
