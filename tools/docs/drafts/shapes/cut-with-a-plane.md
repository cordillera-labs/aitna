---
title: Cut with a plane
summary: Slice a solid with a half space, or take its flat cross section.
heads: halfspace section plane fill
also: split, slice, bisect, clip, trim, half, dome, cross section, projection, slanted cut
---
# Cut with a plane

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



## Mistakes

```aitna wrong
part bad = sphere(0.06) ∩ plane(normal: (0, 0, 1))   # E-SORT: a plane is flat; `halfspace(…)` keeps one side
part bad = fill(segment((0, 0, 0), (0.1, 0, 0)))     # E-CAP: the line must be closed
```
