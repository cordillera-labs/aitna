---
title: Rows and grids
summary: Repeat a part in a row or in a grid, in space or on a face.
heads: linear grid
also: rows and columns, direction of a grid, plane, wall of holes, array, array modifier, pattern, linear pattern, rectangular pattern, for loop, repeat, duplicate, copies, spacing
---
# Rows and grids

`linear` makes a row and `grid` a field of copies. In space you give the distance. On a face you can also give the part to fill.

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

![A plate with orange studs in three rows, five upright fins beside them, and four posts in front of the plate](../images/place-rows-and-grids.webp)

<!-- signature linear -->
`linear(count: 3, offset: (1, 0, 0)) of { … }`. Names: `count:` `offset:` `gap:` `spread:` `up:` `roll:` `at:` `facing:` `by:`.
<!-- end -->
<!-- signature grid -->
`grid(rows: 2, cols: 3, gap: 1) of { … }`. Names: `rows:` `cols:` `gap:` `spread:` `at:` `facing:` `by:`.
<!-- end -->

## Rules

- **In space, `offset:` is the step from one copy to the next.** `at:` is the place of the first copy: the row does not have its middle there.
- **A `grid` in space lies flat: `cols` go along +X, and `rows` along +Y.** It has its middle at `at:`.
- `gap:` of a `grid` is the step too, from the middle of one copy to the middle of the next, and not the free space between them. Two numbers are the
  step along X and the step along Y: `gap: (0.1, 0.15)`.
- **For a grid that stands up, in the XZ plane, turn the copies as one**: `weld(grid(…) of { … }) |> rotx(90°)`. The rows then go up. See
  [holes in a front](../combine/cut.md#holes-in-the-front).
- `on face` puts the copies on a face, and each one points out of it.
- **On a tube a row goes round it, and the rows follow each other along it.** `grid(rows: 3, cols: 5) on (tubular on pipe) of { … }` is
  3 rings with 5 copies in each. A cylinder, a loft and a bar with flat sides have the same order.
- On a face, `spread: (8%..60%, 15%..85%)` says which part of the face to fill. `face @ (0.65..1, 0..1)` is a part of the face too.
- **On a face, a row has ONE step:** `linear(count: 5, gap: 0.2) on top of { … }`. `offset:` says the same. A range is a band to fill, in
  metres from the edge: `gap: 0.1..0.9`.
- `linear(count: 12) along route of { … }` follows a path, with both ends.
- **The number of copies is a whole number, and nothing rounds it.** For copies at a fixed distance, write
  `count: floor(length / step) + 1`. A function that gives a count says so: `fn slots(l: distance): count = floor(l / 0.1)`.
- A list makes the copies take turns: `of [a, b]`.
- All the copies together are one part, so one `finish` paints all of them.

See also: [Rings](rings.md), [Each copy different](each-copy-different.md).

## Mistakes

```aitna wrong
part bad = linear(count: 4, spacing: 0.1) of { cyl(0.01, 0.05) }   # E-ARG: in free space, `offset: (0.1, 0, 0)`
part bad = linear(count: 0.5 / 0.2, offset: (0.2, 0, 0)) of { cube(0.05) }   # E-ARG: 2.5 copies; `count: floor(0.5 / 0.2)`
part bad = grid(rows: 2, cols: 2, gap: (0.1, 0.1, 0.1)) of { sphere(0.01) }   # E-ARG: a grid has two directions
part bad = linear(count: 4, gap: (0.1, 0)) on (quad(1, 1)) of { cube(0.02) }   # E-ARG: a row has one step, `gap: 0.1`
part bad = linear(4, (0.1, 0, 0), cyl(0.01, 0.05))     # E-ARG: the body goes in `of { … }`
```
