---
title: Mirror
summary: Make the other half of a symmetric model, with its joints.
heads: mirror
also: symmetry, reflect, mirror modifier, left and right, pair, bilateral, flip
---
# Mirror

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

glider = shape {
  let body: Solid = sphere(0.06) |> scale((0.8, 2, 0.7))
  let wing: Solid = hull([cube((0.02, 0.06, 0.008)), cube((0.01, 0.03, 0.004)) |> move((0.16, -0.03, 0.03))]) |> move((0.04, 0, 0))
  let tail: Solid = hull([cube((0.004, 0.03, 0.004)), cube((0.004, 0.02, 0.004)) |> move((0.02, -0.01, 0.05))]) |> move((0.01, -0.1, 0.01))
  part glider_body = weld([body, weld(mirror(axis: x) of { weld([wing, tail]) })])
  finish glider_body with: orange
}
```



## Mistakes

```aitna wrong
part bad = body |> mirror(axis: x)                     # E-ARG: the shape goes in `of { … }`
```
