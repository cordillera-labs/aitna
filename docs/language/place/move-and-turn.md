---
title: Move, turn and scale
summary: Put a part somewhere, turn it round an axis, or change its size.
heads: move rotx roty rotz rotate scale
also: translate, rotate, transform, location, orientation, euler, pivot, degrees, radians, mirror, stretch
---
# Move, turn and scale

A part starts where its shape puts it, mostly at the origin. A pipe `|>` moves it, turns it or changes its size.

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

![Six blocks: one as built, one moved, one turned, an orange one tilted in its place, one on its end, and a ball stretched to an egg](../images/place-move-and-turn.webp)

<!-- signature move -->
`s |> move((1, 0, 0))`.
<!-- end -->
<!-- signature rotx -->
`s |> rotx(pi / 2)`. Names: `about:`.
<!-- end -->
<!-- signature roty -->
`s |> roty(pi / 2)`. Names: `about:`.
<!-- end -->
<!-- signature rotz -->
`s |> rotz(pi / 2)`. Names: `about:`.
<!-- end -->
<!-- signature rotate -->
`s |> rotate(pi / 2, (0, 0, 1))`. Names: `about:`.
<!-- end -->
<!-- signature scale -->
`s |> scale(2)`.
<!-- end -->

## Rules

- **The order counts.** The pipe goes from left to right: build, then turn, then move.
- **A turn goes round the origin of the world.** After a `move`, the part swings on an arc. Turn first, or write `about: center` to turn it in
  its place. `about:` also takes a point.
- `rotx`, `roty` and `rotz` turn round one axis. `rotate(30°, (1, 1, 0))` takes any axis.
- Write angles as `30°`. A bare number is in radians.
- `scale` takes one factor, or one for each axis. It also changes a wall and a bevel, so make the bevel after it.
- To put a part on another one, do not work out the numbers: use [`attach`](on-a-face.md). Then it follows when a size changes.

See also: [Frames and axes](frames.md) for a place with a direction.

## Mistakes

```aitna wrong
part bad = tile |> move(0.1, 0, 0)                    # E-ARG: ONE vector, `move((0.1, 0, 0))`
part bad = tile |> rotate(axis: (0, 0, 1), angle: 30°)   # E-ARG: `rotate(30°, (0, 0, 1))`
part bad = tile |> move((0.1, 0, 0)) |> rotz(30°)     # I-PIVOT: it turns round the origin; add `about: center`
```
