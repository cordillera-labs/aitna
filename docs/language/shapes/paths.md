---
title: Paths
summary: Lines and curves: the rails of a sweep, the profile of a revolve, the route of a cable.
heads: circle rect segment arc elbow polyline catmull
also: curve, spline, bezier, wire, polyline, edge, line, NURBS, route, smooth curve, catmull-rom
---
# Paths

A path is a line with no body. It is the route of a `sweep`, the outline of a `revolve`, or the rail of a joint.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

path_samples = shape {
  let wire: Surface = disc(0.004)
  part straight = sweep(wire) along (segment((-0.3, 0, 0), (-0.3, 0, 0.12)))
  part corners = sweep(wire) along (polyline([(-0.25, 0, 0), (-0.25, 0, 0.12), (-0.18, 0, 0.12), (-0.18, 0, 0.05)]))
  part smooth = sweep(wire) along (catmull([(-0.13, 0, 0), (-0.13, 0, 0.12), (-0.06, 0, 0.12), (-0.06, 0, 0.05)]))
  part bend = sweep(wire) along (elbow(from: (0, 0, 0), via: (0, 0, 0.12), to: (0.08, 0, 0.12), fillet: 0.04))
  part ring_loop = sweep(wire) along (circle(0.04) |> rotx(90°) |> move((0.15, 0, 0.06)))
  part frame_loop = sweep(wire) along (rect(0.08, 0.1) |> rotx(90°) |> move((0.26, 0, 0.06)))
  part hook = sweep(wire) along (arc((0, 0, 0), 0.04, 0, 234°) |> rotx(90°) |> move((0.37, 0, 0.06)))
  finish all with: orange
}
```

![Seven orange wires: a straight one, one with sharp corners, one with a smooth curve, a bend, a ring, a frame and a hook](../images/shapes-paths.webp)

<!-- signature circle -->
`circle(0.5)`. Names: `radius:`.
<!-- end -->
<!-- signature rect -->
`rect(1, 0.6)`. Names: `width:` `height:`.
<!-- end -->
<!-- signature segment -->
`segment((0, 0, 0), (0, 0, 1))`.
<!-- end -->
<!-- signature arc -->
`arc((0, 0, 0), 0.5, 0, pi)`. Names: `center:` `radius:` `a0:` `a1:`.
<!-- end -->
<!-- signature elbow -->
`elbow(from: a, via: b, to: c, fillet: 0.1)`. Names: `from:` `via:` `to:` `fillet:`.
<!-- end -->
<!-- signature polyline -->
`polyline([a, b])`.
<!-- end -->
<!-- signature catmull -->
`catmull([a, b])`.
<!-- end -->

## Rules

- **`polyline` has corners, `catmull` is smooth.** Both go through each point.
- **To close a line, write the first point again at the end.** A closed `catmull` is smooth there too.
- `circle`, `rect` and `arc` lie flat in the plane z = 0. To stand one up, turn it: `|> rotx(90°)`.
- `elbow` is a straight line, a bend and a straight line. `fillet:` is the radius of the bend.
- `arc` takes a centre, a radius and two angles.
- **`path @ 0.2..0.6` is a part of a path**, from 20 % to 60 % of its length. It is a path too. `path @ 0.5` is the place in the middle.
- `∂` of a flat shape is its outline: `sweep(wire) along (∂ quad(0.1, 0.06))`.
- A path gives no body by itself. Sweep a `disc` along it, or use the filled shape: `disc` for `circle`, `quad` for `rect`.
- A point can hold any number: `(r * cos(a), r * sin(a), h)`. So a few points make a spiral.

See also: [The length of a path](length-of-a-path.md), [Sweep](sweep.md), [Revolve](revolve.md), [Loft](loft.md).

## Mistakes

```aitna wrong
part bad = circle(0.05)                             # W-PATH-PART: a line has no body; `sweep` along it, or use `disc`
part bad = sweep(wire) along (polyline((0, 0, 0), (0, 0, 0.1)))   # E-ARG: ONE list, `polyline([a, b])`
part bad = sweep(wire) along (circle(0.05) @ 0.6..0.2)   # E-ARG: a range goes up, `@ 0.2..0.6`
part bad = sweep(wire) along (elbow((0, 0, 0), (0, 0, 0.1), (0.1, 0, 0.1)))   # E-ARG: give the points by name
```
