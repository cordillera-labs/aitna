---
title: Put a part on a face
summary: Seat a part on the top, the side or the wall of another one, so that it follows.
heads: planar cap caps cylindrical conical spherical tubular
also: attach, snap to face, mate, workplane, align to surface, parent, seat, mount, on top of
---
# Put a part on a face

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

seated_parts = shape {
  param base_height: distance in 0.03..0.15 = 0.06
  part base = cube((0.2, 0.14, base_height))
  surface top = planar(normal: (0, 0, 1)) on base
  surface front = planar(normal: (0, 1, 0)) on base
  part post = disc(0.025) |> extrude(0.1)
  part knob = disc(0.015) |> extrude(0.015) |> bevel(0.002)
  part lamp = disc(0.01) |> extrude(0.02)
  attach post to: (top @ (30%, 50%))
  attach knob to: (front @ (25%, 50%))
  attach lamp to: ((cylindrical on post) @ (50%, 70%))
  finish all with: grey
  finish lamp with: orange
}
```



## Mistakes

```aitna wrong
attach knob to: front                                 # E-DOF: say where, `front @ center`
part p = attach knob to: (top @ center)               # E-PARSE: `attach` is a statement on its own line
part more = grid(rows: 2, cols: 2) on base of { sphere(0.01) }   # E-SORT: name one face: `on top`
```
