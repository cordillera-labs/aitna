---
title: Random, but always the same
summary: A different value for each copy, the same at each build.
heads: hash rand
also: noise, seed, variation, jitter, scatter, randomize, stochastic, procedural, organic
---
# Random, but always the same

`rand` gives a number between two limits. For the same copy it is always the same number.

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

![A grey plate with orange pebbles of different sizes in three rows](../images/controls-random.webp)

<!-- signature hash -->
`hash(i, k)`.
<!-- end -->
<!-- signature rand -->
`rand(lo, hi, i, k)`.
<!-- end -->

## Rules

- **`rand(low, high, i)`**: `i` is the number of the copy.
- **Use another last number for each property**: `rand(…, i, 0)` for the size and `rand(…, i, 1)` for the turn. With the same number, all
  large copies also turn the same way.
- Put a `param` in that last number, and the user can go through the variants.
- `hash(i, k)` is the same thing from 0 to 1.
- Small limits look natural. From 0.9 to 1.1 is often enough.
- To spread copies over a face, use [`scatter`](../place/scatter.md).

See also: [Each copy different](../place/each-copy-different.md).

## Mistakes

```aitna wrong
let bad: distance = rand(0.1, 0.2)  # E-ARG: give the number of the copy, `rand(0.1, 0.2, i)`
```
