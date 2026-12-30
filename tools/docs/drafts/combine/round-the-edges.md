---
title: Round or bevel the edges
summary: `round` makes a curve on each edge and `bevel` a flat facet, on all edges or on those that you name.
heads: bevel round
also: fillet, chamfer, smooth edge, edge break, radius, soft edge, bevel modifier
---
# Round or bevel the edges

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

three_blocks = shape {
  let raw: Solid = box((-0.04, -0.04, 0), (0.04, 0.04, 0.05))
  part sharp = raw |> move((-0.1, 0, 0))
  part flat_edges = raw |> bevel(0.01)
  part top_only = raw |> round(∂ (planar(normal: (0, 0, 1)) on raw), radius: 0.016) |> move((0.1, 0, 0))
  part soft = raw |> round(0.012) |> move((0.2, 0, 0))
  finish sharp with: grey
  finish flat_edges with: orange
  finish top_only with: orange
  finish soft with: orange
}
```

## Mistakes

```aitna wrong
part bad = raw |> round(planar(normal: (0, 0, 1)) on raw, radius: 0.01)  # E-SORT: a face is not an edge; `∂` gives its rim
part bad = raw |> chamfer(0.01)  # E-NAME: the word is `bevel`
```
