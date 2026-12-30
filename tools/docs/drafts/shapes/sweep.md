---
title: Sweep
summary: Pull a profile along a path: pipes, cables, handles, frames, rails.
heads: sweep
also: pipe, tube, hose, cable, wire, torus, handle, moulding, follow path, extrude along curve, donut
---
# Sweep

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

swept_parts = shape {
  let route: Path = elbow(from: (0, 0, 0), via: (0, 0, 0.14), to: (0.16, 0, 0.14), fillet: 0.05)
  part pipe = sweep(annulus(0.016, 0.02)) along route
  part torus = sweep(disc(0.012)) along (circle(0.05)) |> move((-0.1, 0, 0.012))
  part rail = sweep(quad(0.03, 0.012)) along (catmull([(0.24, -0.05, 0.02), (0.28, 0, 0.05), (0.34, 0, 0.09), (0.4, 0.05, 0.1)]))
  finish all with: grey
  finish pipe with: orange
}
```



## Mistakes

```aitna wrong
part bad = sweep(disc(0.01), route)                 # E-ARG: write `sweep(disc(0.01)) along route`
part bad = sweep(disc(0.01)) along (disc(0.05))     # N-RAIL-SURFACE: the rail is a line: `circle(0.05)`
```
