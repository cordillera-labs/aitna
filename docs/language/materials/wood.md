---
title: Wood
summary: A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.
heads:
also: turned wood, round base, disc, grain direction, wood grain, grain direction, table leg, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots
---
# Wood

Wood is rings round a trunk, with fibres along it. Name the trunk as a frame, and cut the parts from
it. The ends then show rings, and the sides show long lines.

The [ready-made materials](library.md) have eight woods, such as `mat.walnut` and `mat.oak(trunk: mat.along_z)`.
This page shows how to write your own.

```aitna
fn wood(trunk: Frame, early: Vec3, late: Vec3): Material = {
  let wander: Texture = 1.6 * remap(pattern(noise, pitch: 0.09, stretch: 5, frame: trunk), -1, 1)
  let year: Texture = smoothstep(pattern(rings, pitch: 0.008, frame: trunk, phase: wander), 0.3, 0.95)
  let fibre: Texture = smoothstep(pattern(noise, pitch: 0.0014, stretch: 30, frame: trunk), 0.42, 0.66)
  result material(roughness: 0.4 + 0.2 * fibre,
    base_colour: mix(early, late, mask: 0.8 * year) * (1 - 0.4 * fibre))
}

let along_x: Frame = frame(origin: (0, 0.02, -0.03), normal: (1, 0.04, 0.02))
let walnut: Material = wood(along_x, (0.17, 0.075, 0.033), (0.05, 0.02, 0.01))

walnut_block = shape {
  let bore: Solid = cyl(0.028, 1) |> move((0.07, 0.01, 0))
  part block = (cube((0.3, 0.14, 0.08)) ∖ bore) |> bevel(0.004)
  finish block with: walnut
}
```

![A walnut block with a round hole. The top shows long grain, the end shows rings, and the hole shows both](../images/materials-wood.webp)

## What each line does

| line | effect | change it for |
|---|---|---|
| `trunk` | the heart of the tree: its place, and its direction as `normal:` | a heart in the block, or far below it for straight lines |
| `wander` | moves the rings a little along the trunk | calm wood (`0.5 *`) or wild wood (`3 *`) |
| `year` | one ring each 8 mm, from pale to dark with a sharp end | narrow rings: `pitch: 0.004` |
| `fibre` | thin dark pores, 30 times longer than wide | fine wood: a smaller `pitch:`; open oak: a larger one |

## A leg, a post, a rail: the grain follows the length

**Give each direction its own trunk.** With one trunk for a whole table, the lines go ACROSS the legs, and
no real leg is cut in that way ([`W-GRAIN-ACROSS`](../errors/grain-across.md)). The `normal:` of the trunk is the long direction of the part:

```aitna
let upright: Frame = frame(origin: (0.05, 0, 0), normal: (0.03, 0.02, 1))
part leg = cube((0.05, 0.05, 0.4)) |> move((-0.12, 0, -0.24))
finish leg with: wood(upright, (0.17, 0.075, 0.033), (0.05, 0.02, 0.01))
```

## A round base, a turned post, a ball

The grain does not follow the round form: a turned part is cut from a board or a bar. **A base is cut from a board that lies**, so its trunk lies too.
A post and the ball on it are cut from an upright bar:

```aitna
let bar: Frame = frame(origin: (0.05, 0.3, 0), normal: (0.03, 0.02, 1))
part base = disc(0.09) |> extrude(0.025) |> round(0.006) |> move((0, 0.3, 0))
part post = cyl(0.012, 0.2) |> move((0, 0.3, 0.1255))
finish base with: walnut
finish post with: wood(bar, (0.17, 0.075, 0.033), (0.05, 0.02, 0.01))
```

For boards in two directions that share one finish, see [one look for many boards](../together/boards-with-one-look.md).

## Other woods

```aitna
let oak: Material = wood(along_x, (0.5, 0.255, 0.105), (0.2, 0.075, 0.028))
let maple: Material = wood(along_x, (0.72, 0.48, 0.26), (0.5, 0.28, 0.12))
let strip: Solid = cube((0.3, 0.02, 0.08))
part oak_strip = strip |> move((0, 0.08, 0))
part maple_strip = strip |> move((0, 0.1, 0))
finish oak_strip with: oak
finish maple_strip with: maple
```

## Rules

- Tilt the trunk a little, as `(1, 0.04, 0.02)`. With an exact `(1, 0, 0)` the lines are too straight.
- Parts that you place with `|> move(…)` share the trunk, so the grain goes on from one to the other. For a
  board with a grain of its own, use an instance: see
  [which space](solid-patterns.md#which-space).
- The pattern has a size in metres. Give a chair its real size, or the rings look like a tree of toys.
- A line of another wood in a groove: [an inlay](../together/inlay-that-breaks.md#change-it). More: [an inlay that breaks](../together/inlay-that-breaks.md), and [bumps](bumps.md) for the pores.

## Mistakes

```aitna wrong
finish block with: wood(along_x, (0.5, 0.26, 0.1))                              # E-ARG: the recipe takes a trunk and two colours
finish block with: texture(pattern: wood, pitch: 0.01)                          # E-ARG: `wood` is no pattern; use this recipe
```
