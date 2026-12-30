---
title: A machine that you use again
summary: A `shape` with a joint, a foot to stand on and a pad that carries the next thing.
heads: 
also: module, component, assembly, attach, mount, socket, sub-assembly, prefab, reuse, import, mate, parent to
---
# A machine that you use again

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

lift = shape {
  param raise: ratio in 0..1 = 0
  part post = cyl(0.03, 0.1) |> move((0, 0, 0.05))
  part ram = cyl(0.018, 0.1) |> move((0, 0, 0.0515))
  part table = cyl(0.06, 0.012) |> move((0, 0, 0.1075))
  anchor foot = planar(normal: (0, 0, -1)) on post
  anchor pad = (planar(normal: (0, 0, 1)) on table) @ center
  joint rise = slide table to: (segment((0, 0, 0), (0, 0, 0.08))) -> s = raise
  joint follow = slide ram to: (segment((0, 0, 0), (0, 0, 0.08))) -> s = raise
  finish post with: grey
  finish ram with: dark
  finish table with: grey
}

two_lifts = shape {
  param t: angle in 0..tau = 0.6
  part floor_plate = box((-0.2, -0.09, -0.02), (0.2, 0.09, 0))
  surface top = planar(normal: (0, 0, 1)) on floor_plate
  part low = lift(raise: 0.5 + 0.5 * sin(t))
  part high = lift(raise: 0.5 - 0.5 * sin(t))
  attach low to: (top @ (0.25, 0.5)) by: low.foot
  attach high to: (top @ (0.75, 0.5)) by: high.foot
  part crate = box((-0.03, -0.03, 0), (0.03, 0.03, 0.06))
  part ball = sphere(0.03) |> move((0, 0, 0.028))
  attach crate to: low.pad
  attach ball to: high.pad
  finish crate with: orange
  finish ball with: orange
  finish floor_plate with: dark
  animate t loop period: 3
}
```

## Mistakes

```aitna wrong
attach crate to: (top @ (0.5, 0.5))  # E-RESEAT: the part has a place already; keep one `attach`
joint bad = hinge low to: (axis((0, 0, 1))) -> a: angle in 0..1  # W-REL-OVERRIDE: a part has one place; turn `floor_plate`, and all of it turns
```
