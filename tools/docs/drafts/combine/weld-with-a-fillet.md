---
title: A joint with a fillet
summary: `weld(…, fillet:)` joins solids and fills the inner corner between them.
heads: 
also: weld bead, fillet, blend radius, casting, gusset, concave edge, cove
---
# A joint with a fillet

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

## Mistakes

```aitna wrong
part bad = weld([foot, post], k: 0.01)  # E-ARG: the name is `fillet:`
```
