---
title: Round or bevel the edges
summary: `round` makes a curve on each edge and `bevel` a flat facet, on all edges or on those that you name.
heads: bevel round
also: fillet, chamfer, smooth edge, edge break, radius, soft edge, bevel modifier
---
# Round or bevel the edges

A small bevel or a round edge makes a part look made, not drawn. It catches the light.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

four_blocks = shape {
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

![Four blocks: a sharp grey one, an orange one with flat facets, one with a round top rim, and one that is round on all edges](../images/combine-round-the-edges.webp)

<!-- signature bevel -->
`s |> bevel(0.02)`. Names: `radius:` `fillet:` `segments:` `cuts:`. Give one of `radius:` and `fillet:`. Give one of `segments:` and `cuts:`.
<!-- end -->
<!-- signature round -->
`s |> round(0.02)`. Names: `radius:` `fillet:`. Give one of `radius:` and `fillet:`.
<!-- end -->

## Rules

- **With one number, all edges change**: `|> bevel(0.01)` or `|> round(0.012)`.
- With a selector, only those edges change, and the size has its name: `|> round(∂ top, radius: 0.016)`. See
  [Name a face or an edge](../place/faces-and-edges.md).
- Bevel each piece before you join it, or the whole after it. The second also cuts the edges of the joint.
- **Bevel before you drill.** A small edge near the cut makes the whole bevel smaller.
- If the cut is too large for the part, the build makes it smaller, and the review says so: [A cut that does not fit](../errors/a-cut-that-does-not-fit.md).
- For a flat shape, `round` works on its corners: see [Flat shapes](../shapes/flat-shapes.md).
- To fill an inner corner, use [a fillet](weld-with-a-fillet.md).

See also: [Edge wear](../materials/wear.md).

## Mistakes

```aitna wrong
part bad = raw |> round(planar(normal: (0, 0, 1)) on raw, radius: 0.01)  # E-SORT: a face is not an edge; `∂` gives its rim
part bad = raw |> chamfer(0.01)  # E-NAME: the word is `bevel`
```
