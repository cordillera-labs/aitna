---
title: Walls and thickness
summary: Hollow a solid, thicken a sheet, or make a shape larger or smaller.
heads: shell thicken offset
also: hollow, solidify, wall thickness, inset, outset, grow, shrink, minkowski, box with lid, enclosure
---
# Walls and thickness

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

thin_walls = shape {
  part tray = (cube((0.12, 0.09, 0.05)) |> bevel(0.006) |> shell(0.004)) ∩ halfspace(normal: (0, 0, -1), at: (0, 0, 0.018))
  part sail = (sweep(segment((0, 0, 0), (0, 0.09, 0))) along (catmull([(0.1, -0.045, 0), (0.14, -0.045, 0.04), (0.2, -0.045, 0.05), (0.25, -0.045, 0.03)]))) |> thicken(0.004)
  let window: Surface = quad(0.1, 0.08) |> round(0.02)
  part gasket = ((window |> offset(0.008)) ∖ window) |> extrude(0.004) |> move((-0.14, 0, -0.025))
  finish all with: grey
  finish tray with: orange
}
```



## Mistakes

```aitna wrong
part bad = quad(0.1, 0.1) |> shell(0.004)            # E-SORT: a sheet has no inside; use `thicken`
part bad = cube(0.1) |> thicken(0.004)               # E-SORT: a solid is thick already; use `offset` or `shell`
```
