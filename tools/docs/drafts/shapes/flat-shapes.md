---
title: Flat shapes
summary: Filled shapes in one plane, with holes, that you raise into plates.
heads: disc quad square ngon polygon annulus sector
also: 2D, sketch, profile, region, face, circle, rectangle, washer, pie, hole, plate, linear_extrude
---
# Flat shapes

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

flat_plates = shape {
  let bolt_hole: Surface = disc(0.008)
  part washer = annulus(0.02, 0.045) |> extrude(0.008) |> move((-0.24, 0, 0))
  part bracket = polygon([(0, 0), (0.09, 0), (0.09, 0.03), (0.03, 0.03), (0.03, 0.09), (0, 0.09)]) |> extrude(0.012) |> move((-0.17, -0.045, 0))
  part plate = ((quad(0.12, 0.09) |> round(0.015)) ∖ disc(0.02) ∖ (bolt_hole |> move((0.045, 0.03, 0))) ∖ (bolt_hole |> move((-0.045, -0.03, 0)))) |> extrude(0.01)
  part wedge = sector(0.06, 0, 0.2◌) |> extrude(0.02) |> move((0.1, -0.03, 0))
  part hexagon = ngon(6, 0.045) |> extrude(0.015) |> move((0.23, 0, 0))
  finish all with: grey
  finish plate with: orange
}
```



## Mistakes

```aitna wrong
part bad = quad(0.1, 0.1) ∪ cube(0.1)                # E-SORT: a flat shape and a solid do not join; `extrude` it first
part bad = polygon((0, 0), (0.1, 0), (0, 0.1))       # E-ARG: ONE list, `polygon([a, b, c])`
part bad = polygon([(0, 0, 0), (0.1, 0, 0.05), (0, 0.1, 0)]) |> extrude(0.01)   # E-POLYGON-FLAT: the points lie in the plane z = 0
part bad = quad(0.1, 0.1) |> bevel(0.01) |> extrude(0.01)   # W-BEVEL-FLAT: use `round`, or `bevel` after `extrude`
```
