---
title: Keep only the overlap
summary: `∩` keeps the volume that is in both solids.
heads: 
also: intersection, common, boolean, trim, clip, limit, crop
---
# Keep only the overlap

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

dice = shape {
  param wide: distance in 0.01..0.1 = 0.05
  # a cube with its corners taken off by a ball
  part body = cube(wide) ∩ sphere(0.7 * wide)
  finish body with: orange
}
```

## Mistakes

```aitna wrong
part bad = cube(wide) ∩ circle(0.03)  # E-SORT: a line has no volume; use a solid
```
