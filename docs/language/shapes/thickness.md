---
title: Walls and thickness
summary: Hollow a solid, thicken a sheet, or make a shape larger or smaller.
heads: shell thicken offset
also: hollow, solidify, wall thickness, inset, outset, grow, shrink, minkowski, box with lid, enclosure
---
# Walls and thickness

Three words change a thickness: `shell` makes a solid hollow, `thicken` makes a sheet solid, and `offset` makes a shape larger or smaller.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

thin_walls = shape {
  part tray = (cube((0.12, 0.09, 0.05)) |> bevel(0.006) |> shell(0.004)) ∩ halfspace(normal: (0, 0, -1), at: (0, 0, 0.018))
  part wave = catmull([(0.1, 0.02, 0), (0.14, -0.02, 0), (0.18, 0.02, 0), (0.22, -0.02, 0)]) |> extrude(0.06) |> thicken(0.004) |> move((0, 0, -0.025))
  let window: Surface = quad(0.1, 0.08) |> round(0.02)
  part gasket = ((window |> offset(0.008)) ∖ window) |> extrude(0.004) |> move((-0.14, 0, -0.025))
  finish all with: grey
  finish tray with: orange
}
```

![An orange open tray with thin walls, a wavy grey wall, and a flat gasket](../images/shapes-thickness.webp)

<!-- signature shell -->
`s |> shell(0.04)`. Names: `thickness:`.
<!-- end -->
<!-- signature thicken -->
`s |> thicken(0.04)`. Names: `thickness:`.
<!-- end -->
<!-- signature offset -->
`s |> offset(0.02)`. Names: `distance:`.
<!-- end -->

## Rules

| you have | you want | write |
|---|---|---|
| a solid | an equal wall round a hollow | `s \|> shell(0.004)` |
| a sheet | a panel with a thickness | `s \|> thicken(0.004)` |
| a solid or a flat shape | a larger one, or a smaller one | `s \|> offset(0.008)`, `s \|> offset(-0.008)` |

- **`shell` leaves no opening.** Cut one: the program keeps the part below a plane, and a tray is left.
- `thicken` grows on the front side of the sheet. A minus sign grows on the back.
- `offset` of a sheet moves it. It stays a sheet.
- Round the solid before `shell`, so that the inside is round too.
- Do not cut a smaller copy out of a solid to make it hollow. On a slanted side, that wall is not equal.

See also: [Extrude](extrude.md), [Revolve](revolve.md).

## Mistakes

```aitna wrong
part bad = quad(0.1, 0.1) |> shell(0.004)            # E-SORT: a sheet has no inside; use `thicken`
part bad = cube(0.1) |> thicken(0.004)               # E-SORT: a solid is thick already; use `offset` or `shell`
```
