---
title: Shapes that flow into each other
summary: `smoothmin` joins solids as if they were soft clay, with a smooth neck between them.
heads: smoothmin
also: metaball, blend, smooth union, fillet between parts, organic, sculpt, SDF, melt, goo, voxel remesh
---
# Shapes that flow into each other

`smoothmin` joins two solids with a smooth neck between them. `k:` is the width of the neck.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

pear = shape {
  param soft: distance in 0.001..0.06 = 0.03
  let low: Solid = sphere(0.05) |> move((0, 0, 0.05))
  let high: Solid = sphere(0.028) |> move((0, 0, 0.115))
  part fruit = smoothmin(low, high, k: soft)
  part hard = (low ∪ high) |> move((-0.14, 0, 0))
  part stalk = sweep(disc(0.003)) along (catmull([(0, 0, 0.1435), (0.003, 0, 0.158), (0.012, 0, 0.17)]))
  finish fruit with: orange
  finish hard with: grey
  finish stalk with: grey
}
```

![An orange pear made from two balls that flow together, and beside it two grey balls that only touch](../images/combine-soft-blend.webp)

<!-- signature smoothmin -->
`smoothmin(a, b, k: 0.1)`; nest it for a third one. Names: `k:`.
<!-- end -->

## Rules

- **A small `k:` is almost a plain `∪`, and a large one melts the two together.** Start with half the size of the smaller solid.
- The blend adds material round the joint. The rest of each solid keeps its form.
- For a third solid, nest it: `smoothmin(smoothmin(a, b, k: 0.02), c, k: 0.02)`.
- The result is one skin with many small faces. It has no flat face and no edge to select.
- Use it for bodies, limbs, fruit and handles. For a machine part, use [a fillet](weld-with-a-fillet.md).

See also: [Loft](../shapes/loft.md), [Hull](../shapes/hull.md).

## Mistakes

```aitna wrong
part bad = smoothmin(low, high, radius: 0.02)  # E-ARG: the name is `k:`
part bad = smoothmin([low, high], k: 0.02)  # E-ARG: two solids; nest it for a third one
```
