---
title: Keep only the overlap
summary: `∩` keeps the volume that is in both solids.
heads: 
also: intersection, common, boolean, trim, clip, limit, crop
---
# Keep only the overlap

`∩` keeps what is in the first solid and in the second one.

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

dice = shape {
  param wide: distance in 0.01..0.1 = 0.05
  # a cube with its corners taken off by a ball
  part body = cube(wide) ∩ sphere(0.7 * wide)
  finish body with: orange
}
```

![An orange cube with corners that a ball rounds off](../images/combine-keep-the-overlap.webp)

## Rules

- The order does not matter: `a ∩ b` is `b ∩ a`.
- **Use it to put a limit on a form**: a pattern of bars inside a round frame, or a rock with a flat bottom.
- With a `halfspace`, it is a cut with a plane: see [Cut with a plane](../shapes/cut-with-a-plane.md).
- `a ∩ b` and `a ∖ b` together are all of `a`. So they make an inlay and its pocket: see
  [An inlay that breaks](../together/inlay-that-breaks.md).
- If the two solids do not meet, nothing is left, and the export stops with "the geometry is empty".

See also: [Cut one solid with another](cut.md).

## Mistakes

```aitna wrong
part bad = cube(wide) ∩ circle(0.03)  # E-SORT: a line has no volume; use a solid
```
