---
title: Name a face or an edge
summary: Select a face or an edge by its meaning, to bevel it, finish it or build on it.
heads: faces edges boundary
also: selector, face index, edge index, select edges, selection, tag, chamfer one edge, top face, rim
---
# Name a face or an edge

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

named_edges = shape {
  let raw: Solid = cube((0.16, 0.1, 0.08))
  let top: Surface = planar(normal: (0, 0, 1)) on raw
  let front: Surface = planar(normal: (0, 1, 0)) on raw
  part one_edge = raw |> bevel((∂ top) ∩ (∂ front), radius: 0.02)
  part rim = raw |> round(∂ top, radius: 0.015) |> move((0.2, 0, 0))
  part uprights = raw |> bevel(edges(raw, direction: (0, 0, 1)), radius: 0.015) |> move((-0.2, 0, 0))
  finish all with: grey
  finish (faces(one_edge, made: bevel)) with: orange
  finish (faces(rim, made: round)) with: orange
  finish (faces(uprights, made: bevel)) with: orange
}
```



## Mistakes

```aitna wrong
part bad = raw |> bevel(edges(raw)[0], radius: 0.01)     # E-ARG: there is no index; name the edge by its two faces
part bad = raw |> bevel(circle(0.05), radius: 0.01)      # E-CAP: that line is not an edge of the solid
```
