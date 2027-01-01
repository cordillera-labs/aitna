---
title: Frames and axes
summary: A place with a direction: where a part sits, and the line that a joint turns about.
heads: frame point pivot axis path align
also: coordinate system, workplane, empty, origin, local axes, datum, reference frame, orientation, locator
---
# Frames and axes

A frame is a place with a direction. `align` puts a part there, with its Z axis along the normal of the frame.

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

![A grey pin that stands up, an orange pin that is tilted, and an orange ring on a curved cable](../images/place-frames.webp)

<!-- signature frame -->
`frame(origin: p, normal: n)`. Names: `origin:` `normal:` `up:`.
<!-- end -->
<!-- signature point -->
`point(0, 0, 0)`.
<!-- end -->
<!-- signature pivot -->
`pivot(p, about: v)`. Names: `origin:` `about:` `normal:`. Give one of `about:` and `normal:`.
<!-- end -->
<!-- signature axis -->
`axis(segment(a, b))`.
<!-- end -->
<!-- signature path -->
`path(a)`.
<!-- end -->
<!-- signature align -->
`s |> align(f)`.
<!-- end -->

## Rules

- `frame(origin: …, normal: …)` makes a frame from numbers. `up:` sets the turn about the normal. With no `up:`, a steep normal
  keeps X as X, and on a flatter one the Y of the frame points up. The limit is 25.8° from the vertical.
- **Take a frame from the model when you can.** `route @ 50%` is the middle of a path, `face @ center` the middle of a face, and
  `part @ axis` the axis of a round part. They follow a change of size.
- `align` only puts the part there. `attach` also makes it follow the other part in a motion.
- `move(frame)` takes the place and forgets the direction.
- `axis(segment(a, b))` is the line that a joint turns about. `axis((0, 0, 1))` is a direction through the origin.
- `pivot(p, about: v)` is a short form of a frame for a joint.
- `path(a)` turns an axis into a line that a part can slide along.

See also: [Put a part on a face](on-a-face.md), [Paths](../shapes/paths.md).

## Mistakes

```aitna wrong
part bad = arrow |> align((0.1, 0, 0))                 # E-SORT: a frame, not a point: `frame(origin: …, normal: …)`
part bad = arrow |> align(route)                       # E-SORT: one place on the path: `route @ 50%`
let bad = frame(origin: (0, 0, 0), direction: (0, 0, 1))   # E-ARG: the word is `normal:`
```
