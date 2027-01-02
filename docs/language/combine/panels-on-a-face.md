---
title: Panels on a face
summary: Cover a face with raised plates and seams, or frame it with a border.
heads: panel inset
also: panelling, plating, greeble, tiles, seams, hull plates, armour, brick, cobble, door frame, recessed panel, wainscot, sci-fi detail
---
# Panels on a face

`panel` raises plates on a face, with seams between them. `inset` puts a border round a lower field.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

three_doors = shape {
  let blank: Solid = cube((0.2, 0.03, 0.3))
  part plated = blank |> panel(rows: 4, cols: 2, gap: 0.008, depth: 0.006) on (planar(normal: (0, 1, 0)) on blank) |> move((0.24, 0, 0))
  part framed = blank |> inset(size: (0.13, 0.22), border: 0.02, depth: 0.012) on (planar(normal: (0, 1, 0)) on blank)
  part cracked = blank |> panel(dist: voronoi, count: 16, gap: 0.006, depth: 0.006, seed: 3) on (planar(normal: (0, 1, 0)) on blank) |> move((-0.24, 0, 0))
  finish [plated, framed, cracked] with: [grey, orange, grey]
}
```

![Three doors: one with eight raised plates, an orange one with a frame, and one with plates of irregular form](../images/combine-panels-on-a-face.webp)

<!-- signature panel -->
`s |> panel(rows: 2, cols: 3) on (planar on s)`. Names: `rows:` `cols:` `gap:` `depth:` `dist:` `count:` `seed:`.
<!-- end -->
<!-- signature inset -->
`s |> inset(size: (1, 1)) on f`. Names: `size:` `border:` `depth:`.
<!-- end -->

## Rules

- **Name each value**: `depth: 0.006`. `gap:` is the width of the seam, and `depth:` how far the plates stand out.
- `rows:` and `cols:` give equal plates. `dist: voronoi` with `count:` gives stones, and `dist: poisson` gives stones of more different sizes.
- Another `seed:` gives another pattern.
- The face must be flat, and it must look along X, Y or Z.
- The plates are part of the solid. So one `finish` paints all, and a `bevel` after it cuts their edges too.
- For parts of your own on a face, use a [grid](../place/rows-and-grids.md). For a random mix, use [`scatter`](../place/scatter.md).

See also: [Join solids](join.md), [Name a face or an edge](../place/faces-and-edges.md).

## Mistakes

```aitna wrong
part bad = blank |> panel(0.01) on (planar(normal: (0, 1, 0)) on blank)          # E-ARG: give each value its name, `depth: 0.01`
part bad = blank |> inset(size: 0.1) on (planar(normal: (0, 1, 0)) on blank)    # E-SORT: a width and a height, `size: (0.1, 0.1)`
part bad = blank |> panel(rows: 2, cols: 2) on blank                             # E-DROP: name one face, `planar(normal: …) on blank`
```
