---
title: Revolve
summary: Turn a line round the Z axis: cups, bottles, wheels, knobs.
heads: revolve
also: lathe, spin, rotate_extrude, turned, vase, cup, bowl, bottle, wheel, axisymmetric
---
# Revolve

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



## Mistakes

```aitna wrong
part bad = polygon([(0, 0), (0.05, 0), (0.05, 0.1)]) |> revolve(tau)   # W-REVOLVE-FLAT: a profile stands up: points `(radius, 0, height)` in a `polyline`
```
