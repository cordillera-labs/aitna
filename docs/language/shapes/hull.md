---
title: Hull
summary: The tightest body round some shapes: slots, struts, rocks, rounded housings.
heads: hull
also: convex hull, slot, capsule, obround, stadium, minkowski, wrap, rock, wedge
---
# Hull

`hull` is the tightest body with no hollows round all that you give it, like a sheet of rubber.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

hull_parts = shape {
  part arm = hull([disc(0.03), disc(0.015) |> move((0.14, 0, 0))]) |> extrude(0.015)
  part limb = hull([sphere(0.03), sphere(0.015) |> move((0.12, 0, 0.08))]) |> move((0, 0.1, 0.03))
  part rock = hull([(-0.2, 0, 0), (-0.09, 0.01, 0), (-0.13, 0.09, 0), (-0.17, 0.02, 0.07), (-0.11, 0.05, 0.06)])
  finish all with: grey
  finish arm with: orange
}
```

![An orange flat arm with two round ends, a grey limb between two balls, and a rock with flat sides](../images/shapes-hull.webp)

<!-- signature hull -->
`hull(a, b)` or `hull([a, b])`. Names: `flat:`.
<!-- end -->

## Rules

- **Two round shapes and a hull make most levers, slots and limbs.**
- Flat shapes at one height give a flat shape, so `extrude` it. Solids or points in space give a solid.
- If the height of a flat shape is a `param`, say `flat: true`. Then the result is flat in any plane.
- A point inside the body changes nothing. A hull never has a hollow: for one, use `weld`, or cut it after.
- Five or six points make a rock or a crystal.

```aitna
part slot = quad(0.2, 0.05) |> extrude(0.006) |> move((0, -0.08, 0))
```

See also: [Loft](loft.md) for a smooth body, [Flat shapes](flat-shapes.md).

## Mistakes

```aitna wrong
part bad = hull([disc(0.03), halfspace(normal: (0, 0, 1))])   # E-CAP: cut a solid with the halfspace first
part bad = hull()                                   # E-ARG: give shapes or points
```
