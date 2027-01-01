---
title: Put a part on a face
summary: Seat a part on the top, the side or the wall of another one, so that it follows.
heads: planar cap caps cylindrical conical spherical tubular
also: attach, snap to face, mate, workplane, align to surface, parent, seat, mount, on top of
---
# Put a part on a face

`attach` seats a part on a face of another part. When the size of that part changes, the seat follows.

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

![A grey block with a post on its top and a knob on its front, and a small orange lamp on the wall of the post](../images/place-on-a-face.webp)

<!-- signature planar -->
`planar(normal: (0, 0, 1)) on s`. Names: `normal:`.
<!-- end -->
<!-- signature cap -->
`cap(at: end) on s`. Names: `at:`.
<!-- end -->
<!-- signature caps -->
`caps on s`.
<!-- end -->
<!-- signature cylindrical -->
`cylindrical on s`. Names: `axis:` `facing:`.
<!-- end -->
<!-- signature conical -->
`conical on s`. Names: `axis:` `facing:`.
<!-- end -->
<!-- signature spherical -->
`spherical on s`. Names: `axis:` `facing:`.
<!-- end -->
<!-- signature tubular -->
`tubular on s` or `tubular(direction: (0, 1, 0)) on s`. Names: `facing:` `direction:`.
<!-- end -->

## Rules

- **Name the face by the way it looks**: `planar(normal: (0, 0, 1))` is the top, and `(0, 1, 0)` is the front.
- `face @ (30%, 50%)` is a place on it, from corner to corner, and `face @ center` is the middle.
- The origin of the part lands on the place, and its Z axis points out of the face. So build it up from z = 0: `disc(r) |> extrude(h)`.
- For a round body: `cylindrical` is the wall of a `cyl`, `conical` of a `cone`, and `spherical` the skin of a ball.
- `tubular` is the sides of a body with one outline along its length: a pipe, square tubing, a `loft`, an `extrude`.
- The first number goes round, and the second goes along. It is so on each of these bodies, and on a ribbon.
- `cap(at: end)` and `cap(at: start)` are the two ends of a body, and `caps` is both.
- `attach` stands on its own line. A part has one seat.
- Change `base_height`: the post, the knob and the lamp stay in contact.

## One side of a body with corners

The sides of a square or a polygon have no names. `direction:` picks one: the side that it points to, from the middle of the body.
`@ center` is then the middle of that side.

```aitna
let steel: Material = material(base_colour: (0.45, 0.48, 0.52), metallic: 0.8, roughness: 0.35)
let red: Material = material(base_colour: (0.8, 0.1, 0.08), roughness: 0.4)

square_post = shape {
  part post = loft([quad(0.12, 0.12), quad(0.07, 0.07) |> move((0, 0, 0.3))])
  surface front = tubular(direction: (0, 1, 0)) on post
  part button = disc(0.012) |> extrude(0.01)
  attach button to: (front @ (50%, 75%))
  part studs = grid(rows: 3, cols: 1, spread: (0, 15%..55%), at: (50%, 0)) on front of { sphere(0.006) }
  finish post with: steel
  finish [button, studs] with: red
}
```

- On all the sides together, `(tubular on post) @ (30%, 50%)`, the first number is a part of the whole way round. A long side has a larger part.
- A row along the body is a `grid` with one column, because `linear` goes round. Give `spread:`, because `gap:` needs a flat face.
- A body with no corner, such as a round pipe, has one side all round. Write `tubular on pipe` with no `direction:`.

**For a program of version 0.3.0 or older:** on a swept pipe and on a ribbon the two numbers had the other order. Such a program still builds, and its
parts stand in another place and turned by a quarter, with no message. The repair has three steps:

1. Exchange the two numbers: `@ (70%, 25%)` becomes `@ (25%, 70%)`.
2. Turn the part back before you place it: add `|> rotz(90°)`.
3. Make a `linear` along the pipe or the ribbon a `grid` with one column.

Version 0.3.0 also mirrored each part on a swept pipe. It does not do so now, so a letter or another part with a left and a right side can look different there.

See also: [Name a face or an edge](faces-and-edges.md), [Rings](rings.md) and [Rows and grids](rows-and-grids.md) for many copies on a face.

## Mistakes

```aitna wrong
attach knob to: front                                 # E-DOF: say where, `front @ center`
part p = attach knob to: (top @ center)               # E-PARSE: `attach` is a statement on its own line
part more = grid(rows: 2, cols: 2) on base of { sphere(0.01) }   # E-SORT: name one face: `on top`
```
