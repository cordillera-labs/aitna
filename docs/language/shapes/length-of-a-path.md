---
title: The length of a path
summary: Measure a curve or an edge, and use the number as a size: a bar that is as long as an arc.
heads: length
also: arc length, arclength, curve length, perimeter, circumference, measure, distance along, how long, developed length, unroll
---
# The length of a path

`length(path)` is the arc length of the path: the distance that you travel along it, and not the straight distance between its ends.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let blue: Material = material(base_colour: (0.03, 0.12, 0.4), roughness: 0.35)

path_lengths = shape {
  param r: distance in 0.05..0.12 = 0.08
  let bow: Path = arc((0, 0, 0), r, 0, pi)
  let wave: Path = catmull([(-r, 0, 0), (-r / 2, r / 2, 0), (0, -r / 2, 0), (r / 2, r / 2, 0), (r, 0, 0)])
  part curve = sweep(disc(0.004)) along bow
  part straight = cyl(0.004, length(bow)) |> roty(90°) |> move((0, -0.03, 0))
  part across = cyl(0.004, 2 * r) |> roty(90°) |> move((0, -0.05, 0))
  part wavy = sweep(disc(0.004)) along wave |> move((0, -0.13, 0))
  part wavy_straight = cyl(0.004, length(wave)) |> roty(90°) |> move((0, -0.19, 0))
  finish all with: grey
  finish [curve, straight] with: orange
  finish [wavy, wavy_straight] with: blue
}
```

![An orange half circle and an orange bar of the same length, a shorter grey bar, and a blue wavy line with a blue bar of the same length](../images/shapes-length-of-a-path.webp)

The half circle has the radius `r`. Its length is `pi * r`, and the distance between its ends is `2 * r`. The orange bar shows the first number, and the grey one the second. The blue bar is as long as the wavy line.

<!-- signature length -->
`length(p)`.
<!-- end -->

## Rules

- **It takes each path:** a `segment`, an `arc`, a `circle`, a `polyline`, an `elbow` and a `catmull` with any number of bends. A path that you move, turn, mirror or scale has its new length.
- **The number is exact.** It comes from the curve and not from the triangles, so the quality of an export does not change it.
- A closed path gives the whole way round: `length(circle(r))` is `2 * pi * r`.
- **An edge of a box is a path too:** `length((∂ top) ∩ (∂ front))`, with `top` and `front` two of its faces. `length(∂ top)` goes round the face. The rim of a `cyl` or a `cone` works also.
- With a `param` in the path, each new value gives a new length. A size cannot follow an animated param, and `length` does not change that.

See also: [Paths](paths.md), [Derived sizes](../controls/derived-sizes.md), [Faces and edges](../place/faces-and-edges.md).

## Mistakes

```aitna wrong
part bad = cyl(0.004, length(cube(0.1)))                # E-SORT: a solid has no one length; measure one edge of it
part bad = cyl(0.004, length(edges(cube(0.1))))         # E-SORT: a cube has 12 edges; name one with its two faces
part bad = cyl(0.004, length([bow, wave]))              # E-SORT: ONE path, and it does not count a list
part bad = cyl(0.004, arc_length(bow))                  # E-NAME: the word is `length`
```
