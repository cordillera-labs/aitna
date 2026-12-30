---
title: Wood
summary: A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.
heads:
also: wood grain, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots
---
# Wood

Wood is rings round a trunk, with fibres along it. Name the trunk as a frame, and cut the parts from
it. The ends then show rings, and the sides show long lines.

```aitna
let trunk: Frame = frame(origin: (0, 0.02, -0.03), normal: (1, 0.04, 0.02))
let wander: Texture = 1.6 * remap(pattern(noise, pitch: 0.09, stretch: 5, frame: trunk), -1, 1)
let year: Texture = smoothstep(pattern(rings, pitch: 0.008, frame: trunk, phase: wander), 0.3, 0.95)
let fibre: Texture = smoothstep(pattern(noise, pitch: 0.0014, stretch: 30, frame: trunk), 0.42, 0.66)
fn wood(early: Vec3, late: Vec3): Material = material(roughness: 0.4 + 0.2 * fibre,
  base_colour: mix(early, late, mask: 0.8 * year) * (1 - 0.4 * fibre))

let walnut: Material = wood((0.17, 0.075, 0.033), (0.05, 0.02, 0.01))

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

## Other woods

```aitna
let oak: Material = wood((0.5, 0.255, 0.105), (0.2, 0.075, 0.028))
let maple: Material = wood((0.72, 0.48, 0.26), (0.5, 0.28, 0.12))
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
- More: [an inlay that breaks](../together/inlay-that-breaks.md), and [bumps](bumps.md) for the pores.

## Mistakes

```aitna wrong
finish block with: wood((0.5, 0.26, 0.1))                                       # E-ARG: the recipe takes two colours
finish block with: texture(pattern: wood, pitch: 0.01)                          # E-ARG: `wood` is no pattern; use this recipe
```
