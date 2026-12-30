---
title: Sizes that follow each other
summary: A `let` gives a name to a value, so that one knob moves all that depends on it.
heads: 
also: formula, expression, dependent dimension, relation, constant, variable, proportion, parametric design
---
# Sizes that follow each other

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

bottle_crate = shape {
  param across: count in 2..6 = 4
  param deep: count in 1..5 = 3
  param bottle: distance in 0.06..0.1 = 0.08
  let wall: distance = 0.008
  let cell: distance = bottle + 0.006
  let wide: distance = across * cell + (across + 1) * wall
  let long: distance = deep * cell + (deep + 1) * wall
  let hole: Solid = cube((cell, cell, 0.2)) |> move((0, 0, 0.1 + wall))
  part crate = box((-wide / 2, -long / 2, 0), (wide / 2, long / 2, 0.12)) ∖ weld(grid(rows: deep, cols: across, gap: cell + wall) of { hole })
  finish crate with: orange
}
```

## Mistakes

```aitna wrong
part bad = cube(widest)  # E-NAME: write the `let` with this name
```
