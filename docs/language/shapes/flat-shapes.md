---
title: Flat shapes
summary: Filled shapes in one plane, with holes, that you raise into plates.
heads: disc quad square ngon polygon annulus sector fuse
also: 2D, sketch, profile, region, face, circle, rectangle, washer, pie, hole, plate, linear_extrude
---
# Flat shapes

A flat shape is a filled region in the plane z = 0. You can cut holes in it, and then `extrude` makes a plate.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

flat_plates = shape {
  let bolt_hole: Surface = disc(0.008)
  part washer = annulus(0.02, 0.045) |> extrude(0.008) |> move((-0.24, 0, 0))
  part bracket = polygon([(0, 0), (0.09, 0), (0.09, 0.03), (0.03, 0.03), (0.03, 0.09), (0, 0.09)]) |> extrude(0.012) |> move((-0.17, -0.045, 0))
  part plate = ((quad(0.12, 0.09) |> round(0.015)) ∖ disc(0.02) ∖ (bolt_hole |> move((0.045, 0.03, 0))) ∖ (bolt_hole |> move((-0.045, -0.03, 0)))) |> extrude(0.01)
  part wedge = sector(0.06, 0, 72°) |> extrude(0.02) |> move((0.1, -0.03, 0))
  part polygons = map(count: 4) of { i: index -> ngon(3 + i, 0.03) |> extrude(0.015) |> move((0.08 * i - 0.13, -0.11, 0)) }
  finish all with: grey
  finish plate with: orange
}
```

![A washer, an L-shaped bracket, an orange plate with rounded corners and three holes, and a pie slice; in front of them a triangle, a square, a pentagon and a hexagon, each on a flat edge](../images/shapes-flat-shapes.webp)

<!-- signature disc -->
`disc(0.5)`. Names: `radius:`.
<!-- end -->
<!-- signature quad -->
`quad(1, 0.6)`. Names: `width:` `height:`.
<!-- end -->
<!-- signature square -->
`square(1)`. Names: `size:`.
<!-- end -->
<!-- signature ngon -->
`ngon(6, 0.5)`. Names: `sides:` `radius:`.
<!-- end -->
<!-- signature polygon -->
`polygon([(0, 0), (1, 0), (0, 1)])`.
<!-- end -->
<!-- signature annulus -->
`annulus(0.2, 0.4)`. Names: `inner:` `outer:`.
<!-- end -->
<!-- signature sector -->
`sector(0.5, 0, pi)`. Names: `radius:` `a0:` `a1:`.
<!-- end -->
<!-- signature fuse -->
`fuse(a, b)` or `fuse([a, b], fillet: 0.1)`. Names: `fillet:`.
<!-- end -->

## Rules

- `fuse(a, b, fillet: 0.01)` joins flat shapes and rounds the inner corner between them.
- **Cut the holes while the shape is flat.** `∪`, `∖` and `∩` join flat shapes with flat shapes, and solids with solids.
- `disc`, `quad` and `ngon` have their centre at the origin. `polygon` uses its points as you write them.
- `quad(0.1)` is a square. `ngon` takes the distance from the centre to a corner.
- **A regular polygon stands on a flat edge,** toward −Y, as the four in front. For a corner there, write `|> rotz(pi / n)`.
- `|> round(r)` makes an arc of each corner. Do it before a cut that opens the edge.
- `annulus(inner, outer)` is a flat ring, with the smaller radius first, and `sector(radius, from, to)` a slice of a pie.
- A flat shape is a sheet with no thickness. `extrude` raises it along +Z.

See also: [Extrude](extrude.md), and `fill` in [Cut with a plane](cut-with-a-plane.md) for a region inside a curve.

## Mistakes

```aitna wrong
part bad = quad(0.1, 0.1) ∪ cube(0.1)                # E-SORT: a flat shape and a solid do not join; `extrude` it first
part bad = polygon((0, 0), (0.1, 0), (0, 0.1))       # E-ARG: ONE list, `polygon([a, b, c])`
part bad = polygon([(0, 0, 0), (0.1, 0, 0.05), (0, 0.1, 0)]) |> extrude(0.01)   # E-POLYGON-FLAT: the points lie in the plane z = 0
part bad = quad(0.1, 0.1) |> bevel(0.01) |> extrude(0.01)   # W-BEVEL-FLAT: use `round`, or `bevel` after `extrude`
```
