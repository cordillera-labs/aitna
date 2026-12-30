---
title: Bridge two solids
summary: Connect the ends of two solids with a wall that finds its own form.
heads: bridge
also: connect faces, loft between faces, pipe joint, transition, adapter, coupling, link, manifold
---
# Bridge two solids

`bridge` joins the two nearest flat faces of two solids. You give no section and no path.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

joined_ends = shape {
  let round_end: Solid = cyl(0.03, 0.06) |> move((0, 0, 0.03))
  let square_end: Solid = cube((0.09, 0.06, 0.05)) |> move((0.04, 0, 0.17))
  part duct = bridge(round_end, square_end)
  let low_block: Solid = cube((0.06, 0.05, 0.03)) |> move((-0.17, 0, 0.015))
  let high_block: Solid = cube((0.03, 0.03, 0.03)) |> move((-0.13, 0.02, 0.16))
  part column = bridge(low_block, high_block)
  finish [duct, column] with: [orange, grey]
}
```

![An orange duct from a round end to a square end, and a grey column that leans from a large block to a small one](../images/combine-bridge.webp)

<!-- signature bridge -->
`bridge(a, b)`.
<!-- end -->

## Rules

- **Both solids need a flat face.** A ball has none.
- The result holds the two solids and the wall between them, as one body.
- **Move one of the solids, and the wall follows.** For a wall whose sections you choose, use [`loft`](../shapes/loft.md).

See also: [Loft](../shapes/loft.md), [Hull](../shapes/hull.md).

## Mistakes

```aitna wrong
part bad = bridge(disc(0.02), disc(0.03) |> move((0, 0, 0.1)))     # E-SORT: these are flat; `loft([a, b])` joins two sections
part bad = bridge([round_end, square_end])                         # E-ARG: two solids, with no list
```
