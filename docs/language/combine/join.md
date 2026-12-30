---
title: Join solids
summary: `∪` makes one solid from two, and `weld` makes one from many, with no walls inside.
heads: weld
also: union, boolean, merge, add, fuse, combine, attach, glue, one mesh, join
---
# Join solids

`∪` joins two solids, and `weld` joins a list of them. The result is one body with no walls inside.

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

![A grey wrench with an open jaw at one end and a six-sided hole at the other](../images/combine-join.webp)

<!-- signature weld -->
`weld(a, b)` or `weld([a, b], fillet: 0.1)`. Names: `fillet:`.
<!-- end -->

## Rules

- **`a ∪ b` and `weld([a, b])` do the same.** Use `weld` for more than two, and for the copies of a `linear` or a `ring`.
- The pieces must overlap or touch. If they stay apart, they are still one part, but in two bodies.
- **Join what is one material and one body.** Keep two parts when they have different finishes, or when one of them moves.
- `∩` goes before `∪` and `∖`. Write `(…)` when you are not sure.
- A pipe acts on all that is before it: `a ∪ b |> bevel(0.002)` bevels the whole result.
- `union(a, b)` is another way to write `a ∪ b`.

See also: [A joint with a fillet](weld-with-a-fillet.md), [Shapes that flow into each other](soft-blend.md).

## Mistakes

```aitna wrong
part bad = handle + head  # E-SORT: write `handle ∪ head`, or `weld([handle, head])`
part bad = handle union head  # E-PARSE: the sign is `∪`
```
