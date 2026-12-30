---
title: Hull
summary: The tightest body round some shapes: slots, struts, rocks, rounded housings.
heads: hull
also: convex hull, slot, capsule, obround, stadium, minkowski, wrap, rock, wedge
---
# Hull

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

hull_parts = shape {
  part arm = hull([disc(0.03), disc(0.015) |> move((0.14, 0, 0))]) |> extrude(0.015)
  part limb = hull([sphere(0.03), sphere(0.015) |> move((0.12, 0, 0.08))]) |> move((0, 0.1, 0.03))
  part rock = hull([(-0.2, 0, 0), (-0.09, 0.01, 0), (-0.13, 0.09, 0), (-0.17, 0.02, 0.07), (-0.11, 0.05, 0.06)])
  finish all with: grey
  finish arm with: orange
}
```



## Mistakes

```aitna wrong
part bad = hull([disc(0.03), halfspace(normal: (0, 0, 1))])   # E-CAP: cut a solid with the halfspace first
part bad = hull()                                   # E-ARG: give shapes or points
```
