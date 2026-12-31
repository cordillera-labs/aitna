---
title: Extrude
summary: Raise a flat shape into a plate, a prism or a tube.
heads: extrude
also: pad, linear_extrude, push pull, solidify, height, prism, profile, tube, wall
---
# Extrude

`extrude` raises a shape straight up along Z. A filled shape gives a solid. A line gives a thin wall.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

cable_clip = shape {
  let profile: Surface = ((quad(0.08, 0.05) |> round(0.012)) ∖ disc(0.015)) ∖ (quad(0.016, 0.05) |> move((0, 0.025, 0)))
  part clip = profile |> extrude(0.03) |> bevel(0.0013)
  part sleeve = circle(0.03) |> extrude(0.04) |> thicken(0.003) |> move((0.09, 0, 0))
  finish clip with: orange
  finish sleeve with: grey
}
```

![An orange cable clip with rounded corners and a slot, and a thin grey sleeve beside it](../images/shapes-extrude.webp)

<!-- signature extrude -->
`p |> extrude(0.2)`. Names: `height:`.
<!-- end -->

## Rules

- The solid starts at z = 0 and grows up. It does not have its centre at the origin.
- **A filled shape gives a solid, and a line gives a sheet.** `circle(0.03) |> extrude(0.04)` is a tube with no thickness, so the
  program gives it one with `thicken`.
- Round the corners while the shape is flat, and `bevel` the edges after `extrude`.
- For another direction, turn the solid after you raise it.
- For a taper, use [`loft`](loft.md) between two sizes of the shape.

See also: [Flat shapes](flat-shapes.md), [Walls and thickness](thickness.md).

## Mistakes

```aitna wrong
part bad = cube(0.1) |> extrude(0.1)                # E-SORT: a solid is not a profile
part bad = linear_extrude(0.1)                      # E-NAME: write `profile |> extrude(0.1)`
```
