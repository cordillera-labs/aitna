---
title: Frames and axes
summary: A place with a direction: where a part sits, and the line that a joint turns about.
heads: frame point pivot axis path align
also: coordinate system, workplane, empty, origin, local axes, datum, reference frame, orientation, locator
---
# Frames and axes

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

framed_parts = shape {
  let arrow: Solid = cyl(0.006, 0.06) |> move((0, 0, 0.03))
  let tilted: Frame = frame(origin: (0.12, 0, 0.02), normal: (1, 0, 1))
  let route: Path = catmull([(-0.2, 0, 0), (-0.14, 0, 0.08), (-0.06, 0, 0.04)])
  part here = arrow
  part there = arrow |> align(tilted)
  part cable = sweep(disc(0.003)) along route
  part bead = annulus(0.006, 0.013) |> extrude(0.005) |> align(route @ 50%)
  finish all with: grey
  finish there with: orange
  finish bead with: orange
}
```



## Mistakes

```aitna wrong
part bad = arrow |> align((0.1, 0, 0))                 # E-SORT: a frame, not a point: `frame(origin: …, normal: …)`
part bad = arrow |> align(route)                       # E-SORT: one place on the path: `route @ 50%`
let bad = frame(origin: (0, 0, 0), direction: (0, 0, 1))   # E-ARG: the word is `normal:`
```
