---
title: Revolve
summary: Turn a line round the Z axis: cups, bottles, wheels, knobs.
heads: revolve
also: lathe, spin, rotate_extrude, turned, vase, cup, bowl, bottle, wheel, axisymmetric
---
# Revolve

`revolve` turns an outline round the Z axis, as a lathe does. `x` is the distance from the axis, and `z` is the height.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

turned_set = shape {
  part cup = polyline([(0, 0, 0), (0.035, 0, 0), (0.045, 0, 0.09)]) |> revolve(tau) |> thicken(-0.002)
  part vase = catmull([(0.002, 0, 0), (0.03, 0, 0.002), (0.05, 0, 0.05), (0.022, 0, 0.11), (0.032, 0, 0.14)]) |> revolve(tau) |> thicken(-0.003) |> move((0.13, 0, 0))
  part half_ring = (disc(0.01) |> rotx(0.25◌) |> move((0.05, 0, 0))) |> revolve(0.5◌) |> move((-0.1, -0.03, 0.01))
  finish all with: grey
  finish vase with: orange
}
```

![A grey cup, an orange vase with a narrow neck, and half of a ring](../images/shapes-revolve.webp)

<!-- signature revolve -->
`p |> revolve(tau)`. Names: `angle:`.
<!-- end -->

## Rules

- **Write the outline as points `(radius, 0, height)`** in a `polyline` for sharp edges, or in a `catmull` for a soft form.
- **An open outline gives a thin sheet.** `thicken(-0.002)` gives it a wall on the inside, and `thicken(0.002)` on the outside, when the
  outline goes up.
- To close the bottom, start at `x = 0`. With no point on the axis, the bottom has a hole.
- An outline that starts and ends on the axis gives a closed body.
- `tau` is a full turn. `revolve(0.5◌)` is half of one.
- A filled shape works too if you stand it up first: the half ring is a `disc` with `|> rotx(90°)`.

See also: [Paths](paths.md), [Walls and thickness](thickness.md).

## Mistakes

```aitna wrong
part bad = polygon([(0, 0), (0.05, 0), (0.05, 0.1)]) |> revolve(tau)   # W-REVOLVE-FLAT: a profile stands up: points `(radius, 0, height)` in a `polyline`
```
