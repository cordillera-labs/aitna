---
title: Move, turn and scale
summary: Put a part somewhere, turn it round an axis, or change its size.
heads: move rotx roty rotz rotate scale
also: translate, rotate, transform, location, orientation, euler, pivot, degrees, radians, mirror, stretch
---
# Move, turn and scale

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

placed_blocks = shape {
  let tile: Solid = cube((0.08, 0.05, 0.02))
  part as_built = tile
  part moved = tile |> move((0.12, 0, 0.03))
  part turned = tile |> rotz(30°) |> move((-0.12, 0, 0))
  part upright = tile |> roty(0.25◌) |> move((0.22, 0, 0.03))
  part in_place = tile |> move((-0.24, 0, 0.02)) |> roty(30°, about: center)
  part stretched = sphere(0.03) |> scale((1, 1, 2)) |> move((0.3, 0, 0.05))
  finish all with: grey
  finish in_place with: orange
}
```



## Mistakes

```aitna wrong
part bad = tile |> move(0.1, 0, 0)                    # E-ARG: ONE vector, `move((0.1, 0, 0))`
part bad = tile |> rotate(axis: (0, 0, 1), angle: 30°)   # E-ARG: `rotate(30°, (0, 0, 1))`
part bad = tile |> move((0.1, 0, 0)) |> rotz(30°)     # I-PIVOT: it turns round the origin; add `about: center`
```
