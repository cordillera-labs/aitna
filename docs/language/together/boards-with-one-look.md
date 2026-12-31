---
title: One look for many boards
summary: A shelf whose finish the user picks by name, with the grain along each board, upright and flat.
heads:
also: cabinet, cupboard, shelf, bookcase, furniture, grain direction, plank, frame, wood or paint, material variants, finish options
---
# One look for many boards

The user picks oak or paint with one name. The oak must run along each board, but one material has one trunk. The way out: draw one upright
plank as a `shape`, and turn the whole shape. A turned component carries its grain with it.

```aitna
fn wood(trunk: Frame, early: Vec3, late: Vec3): Material = {
  let wander: Texture = 1.6 * remap(pattern(noise, pitch: 0.09, stretch: 5, frame: trunk), -1, 1)
  let year: Texture = smoothstep(pattern(rings, pitch: 0.008, frame: trunk, phase: wander), 0.3, 0.95)
  let fibre: Texture = smoothstep(pattern(noise, pitch: 0.0014, stretch: 30, frame: trunk), 0.42, 0.66)
  result material(roughness: 0.4 + 0.2 * fibre,
    base_colour: mix(early, late, mask: 0.8 * year) * (1 - 0.4 * fibre))
}

let upright: Frame = frame(origin: (0.05, 0.03, 0), normal: (0.03, 0.02, 1))
let oak: Material = wood(upright, (0.5, 0.255, 0.105), (0.2, 0.075, 0.028))
let white_paint: Material = material(base_colour: (0.62, 0.6, 0.55), roughness: 0.5)

plank = shape {
  param long: distance in 0.05..2 = 0.3
  part board = cube((0.018, 0.12, long))
}

shelf_unit = shape {
  param look: Material in <oak, white_paint> = oak
  param wide: distance in 0.2..0.8 = 0.36
  part left = plank(long: 0.4) |> move((wide / 2, 0, 0.2))
  part right = plank(long: 0.4) |> move((-wide / 2, 0, 0.2))
  part shelves = linear(count: 3, offset: (0, 0, 0.17), at: (0, 0, 0.03)) of { plank(long: wide - 0.0181) |> roty(90°) }
  finish all with: look
}
```

![A shelf of oak: the lines go up in the two sides, and along the three shelves](../images/together-boards-with-one-look.webp)

## Why it works

- **`|> roty(90°)` on a solid turns the board, and the pattern stays.** The lines then go across it, and the review says
  [`W-GRAIN-ACROSS`](../errors/grain-across.md). On a component, such as `plank(…)`, the pattern goes
  with the board. See [which space](../materials/solid-patterns.md#which-space).
- `finish all with: look` paints each board, also those inside the components. So one [choice with a name](../controls/choose-by-name.md) is enough.
- The width is a `param`, and each shelf takes its length from it.

## Change it

- A door: `part door = plank(…)` with a wider board, and a [hinge](../motion/hinge.md#which-way-it-opens) on it.
- Boards of the same length show the same lines, because they are copies. Give one of them a turn of 180° to hide it.

See also: [Wood](../materials/wood.md), [A component with its own knobs](../controls/shapes-in-shapes.md).

## Mistakes

```aitna wrong
finish shelves with: oak_flat                       # E-NAME: `look` is enough, the plank brings its direction
part bad = plank(length: 0.3)                       # E-NAME: the unit has no such `param`
```
