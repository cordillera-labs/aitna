---
title: A joint with a fillet
summary: `weld(…, fillet:)` joins solids and fills the inner corner between them.
heads: 
also: weld bead, fillet, blend radius, casting, gusset, concave edge, cove
---
# A joint with a fillet

`weld` with `fillet:` joins solids and fills the inner corner with a round bead, as in a cast part.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

casting = shape {
  param bead: distance in 0.002..0.02 = 0.012
  let foot: Solid = cyl(0.07, 0.02) |> move((0, 0, 0.01))
  let post: Solid = cyl(0.025, 0.11) |> move((0, 0, 0.065))
  part sharp = foot ∪ post |> move((-0.17, 0, 0))
  part cast = weld([foot, post], fillet: bead)
  finish sharp with: grey
  finish cast with: orange
}
```

![Two posts on round feet: a grey one with a sharp corner, and an orange one with a round bead at the foot](../images/combine-weld-with-a-fillet.webp)

## Rules

- **`fillet:` is the radius of the bead**, in metres.
- It fills inner corners only. For the outer edges, use `bevel` or `round` on each piece first.
- The list can hold more than two solids, and each joint gets the bead.
- With no `fillet:`, `weld` is the same as `∪`.

See also: [Shapes that flow into each other](soft-blend.md), [Join solids](join.md).

## Mistakes

```aitna wrong
part bad = weld([foot, post], k: 0.01)  # E-ARG: the name is `fillet:`
```
