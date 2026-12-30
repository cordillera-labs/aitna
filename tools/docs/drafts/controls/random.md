---
title: Random, but always the same
summary: A different value for each copy, the same at each build.
heads: hash rand
also: noise, seed, variation, jitter, scatter, randomize, stochastic, procedural, organic
---
# Random, but always the same

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

pebble_row = shape {
  param pattern_no: index in 0..99 = 3
  part floor_plate = box((-0.32, -0.12, -0.02), (0.32, 0.12, 0))
  part pebbles = grid(rows: 3, cols: 9, gap: 0.066) of { i: index ->
    let big: distance = rand(0.014, 0.03, i, pattern_no)
    let flat: scale = rand(0.5, 0.95, i, pattern_no + 100)
    result sphere(big) |> scale((1, 0.85, flat)) |> rotz(rand(0, pi, i, pattern_no + 200)) |> move((0, 0, big * flat + 0.0005)) }
  finish floor_plate with: grey
  finish pebbles with: orange
}
```

## Mistakes

```aitna wrong
let bad: distance = rand(0.1, 0.2)  # E-ARG: give the number of the copy, `rand(0.1, 0.2, i)`
```
