---
title: Rows and grids
summary: Repeat a part in a row or in a grid, in space or on a face.
heads: linear grid
also: array, array modifier, pattern, linear pattern, rectangular pattern, for loop, repeat, duplicate, copies, spacing
---
# Rows and grids

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

repeated_parts = shape {
  part plate = cube((0.3, 0.18, 0.01))
  surface top = planar(normal: (0, 0, 1)) on plate
  part studs = grid(rows: 3, cols: 6, spread: (8%..60%, 15%..85%)) on top of { disc(0.007) |> extrude(0.012) }
  part fins = linear(count: 5, offset: 0.018) on (top @ (0.65..1, 0..1)) of { cube((0.004, 0.13, 0.05)) |> move((0, 0, 0.025)) }
  part posts = linear(count: 4, offset: (0.08, 0, 0), at: (-0.12, 0.13, 0.03)) of { cyl(0.012, 0.07) }
  finish all with: grey
  finish studs with: orange
}
```



## Mistakes

```aitna wrong
part bad = linear(count: 4, spacing: 0.1) of { cyl(0.01, 0.05) }   # E-ARG: in free space, `offset: (0.1, 0, 0)`
part bad = grid(rows: 2, cols: 2, gap: (0.1, 0.1, 0.1)) of { sphere(0.01) }   # E-ARG: a grid has two directions
part bad = linear(4, (0.1, 0, 0), cyl(0.01, 0.05))     # E-ARG: the body goes in `of { … }`
```
