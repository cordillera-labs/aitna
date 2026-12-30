---
title: Paths
summary: Lines and curves: the rails of a sweep, the profile of a revolve, the route of a cable.
heads: circle rect segment arc elbow polyline catmull
also: curve, spline, bezier, wire, polyline, edge, line, NURBS, route, smooth curve, catmull-rom
---
# Paths

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

path_samples = shape {
  let wire: Surface = disc(0.004)
  part straight = sweep(wire) along (segment((-0.3, 0, 0), (-0.3, 0, 0.12)))
  part corners = sweep(wire) along (polyline([(-0.25, 0, 0), (-0.25, 0, 0.12), (-0.18, 0, 0.12), (-0.18, 0, 0.05)]))
  part smooth = sweep(wire) along (catmull([(-0.13, 0, 0), (-0.13, 0, 0.12), (-0.06, 0, 0.12), (-0.06, 0, 0.05)]))
  part bend = sweep(wire) along (elbow(from: (0, 0, 0), via: (0, 0, 0.12), to: (0.08, 0, 0.12), fillet: 0.04))
  part ring_loop = sweep(wire) along (circle(0.04) |> rotx(0.25◌) |> move((0.15, 0, 0.06)))
  part frame_loop = sweep(wire) along (rect(0.08, 0.1) |> rotx(0.25◌) |> move((0.26, 0, 0.06)))
  part hook = sweep(wire) along (arc((0, 0, 0), 0.04, 0, 0.65◌) |> rotx(0.25◌) |> move((0.37, 0, 0.06)))
  finish all with: orange
}
```



## Mistakes

```aitna wrong
part bad = circle(0.05)                             # W-PATH-PART: a line has no body; `sweep` along it, or use `disc`
part bad = sweep(wire) along (polyline((0, 0, 0), (0, 0, 0.1)))   # E-ARG: ONE list, `polyline([a, b])`
part bad = sweep(wire) along (elbow((0, 0, 0), (0, 0, 0.1), (0.1, 0, 0.1)))   # E-ARG: give the points by name
```
