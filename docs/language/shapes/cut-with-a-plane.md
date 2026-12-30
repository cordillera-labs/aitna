---
title: Cut with a plane
summary: Slice a solid with a half space, or take its flat cross section.
heads: halfspace section plane fill
also: split, slice, bisect, clip, trim, half, dome, cross section, projection, slanted cut
---
# Cut with a plane

A `halfspace` is all the space on one side of a plane. Its overlap with a solid keeps that side.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

plane_cuts = shape {
  part dome = sphere(0.06) ∩ halfspace(normal: (0, 0, 1), at: (0, 0, 0.01))
  part roof = cyl(0.045, 0.12) ∩ halfspace(normal: (0.5, 0, -1), at: (0, 0, 0.03)) |> move((0.14, 0, 0.06))
  let outline: Path = catmull([(-0.2, 0, 0), (-0.13, 0.05, 0), (-0.08, 0, 0), (-0.13, -0.03, 0), (-0.2, 0, 0)])
  part leaf = fill(outline) |> extrude(0.008)
  finish all with: grey
  finish dome with: orange
}
```

![An orange dome, a grey post with a slanted top, and a thin plate in the form of a leaf](../images/shapes-cut-with-a-plane.webp)

<!-- signature halfspace -->
`halfspace(normal: (0, 0, 1), at: (0, 0, 0))`. Names: `normal:` `at:`.
<!-- end -->
<!-- signature section -->
`section(s, plane(normal: (0, 0, 1)))`.
<!-- end -->
<!-- signature plane -->
`plane(1)` or `plane(normal: (0, 0, 1))`. Names: `size:` `normal:` `at:`.
<!-- end -->
<!-- signature fill -->
`fill(p)`.
<!-- end -->

## Rules

- **The normal points into the part that you keep.** `normal: (0, 0, 1)` keeps what is above `at:`.
- Tilt the normal for a slanted cut.
- `plane` is only the flat sheet. `section` uses it to give the flat shape where a plane goes through a solid. With no `at:`, the plane goes
  through the centre of the solid.
- `fill` gives the flat region inside a closed line that lies in one plane. So one curve makes a plate and its rim.
- A `halfspace` has no end. Do not make a part of it alone, and do not put it in a `hull`.

```aitna
part slice = section(cone(0.05, 0.1), plane(normal: (0, 0, 1))) |> extrude(0.004) |> move((0, 0.16, 0))
part rim = sweep(disc(0.003)) along (outline) |> move((0, 0, 0.011))
```

See also: [Flat shapes](flat-shapes.md), [Solids](solids.md).

## Mistakes

```aitna wrong
part bad = sphere(0.06) ∩ plane(normal: (0, 0, 1))   # E-SORT: a plane is flat; `halfspace(…)` keeps one side
part bad = fill(segment((0, 0, 0), (0.1, 0, 0)))     # E-CAP: the line must be closed
```
