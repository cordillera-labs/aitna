---
title: Join solids
summary: `∪` makes one solid from two, and `weld` makes one from many, with no walls inside.
heads: weld
also: union, boolean, merge, add, fuse, combine, attach, glue, one mesh, join
---
# Join solids

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

wrench = shape {
  let handle: Solid = box((-0.09, -0.011, 0), (0.07, 0.011, 0.009)) |> bevel(0.002)
  let head: Solid = cyl(0.026, 0.012) |> move((0.085, 0, 0.0045))
  let ring_end: Solid = cyl(0.02, 0.012) |> move((-0.095, 0, 0.0045))
  let jaw: Solid = box((0.083, -0.009, -0.1), (0.2, 0.009, 0.1)) |> rotz(15°, about: (0.085, 0, 0))
  let bolt: Solid = prism(6, 0.011, 0.1) |> move((-0.095, 0, 0))
  part tool = weld([handle, head, ring_end]) ∖ jaw ∖ bolt
  finish tool with: grey
}
```

## Mistakes

```aitna wrong
part bad = handle + head  # E-SORT: write `handle ∪ head`, or `weld([handle, head])`
part bad = handle union head  # E-PARSE: the sign is `∪`
```
