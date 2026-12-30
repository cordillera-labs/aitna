---
title: Cut one solid with another
summary: `∖` takes away the second solid: a hole, a slot, a pocket.
heads: 
also: difference, subtract, boolean, drill, hole, pocket, slot, carve, minus, countersink
---
# Cut one solid with another

`∖` takes the second solid away from the first one. Draw the hole as a solid, and cut with it.

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

bracket = shape {
  param holes: count in 1..4 = 2
  let plate: Solid = box((-0.08, 0, 0), (0.08, 0.1, 0.012)) ∪ box((-0.08, 0, 0), (0.08, 0.012, 0.09))
  # a hole for a screw with a wide head, drawn from the top of the plate
  let screw: Solid = cyl(0.006, 0.1) ∪ (cone(radius_base: 0.006, height: 0.006, radius_top: 0.012) |> move((0, 0, 0.0091)))
  let screws: Solid = weld(linear(count: holes, offset: (0.08, 0, 0), at: (-0.04 * (holes - 1), 0.06, 0)) of { screw })
  let window: Solid = box((-0.05, -1, 0.035), (0.05, 1, 0.07)) |> round(0.01)
  part angle_plate = plate ∖ screws ∖ window
  finish angle_plate with: orange
}
```

![An orange angle bracket with a round-cornered window and two screw holes with wide tops](../images/combine-cut.webp)

## Rules

- **Make the tool longer than the wall.** A tool that ends exactly at the face can leave a thin skin.
- For a pocket, stop the tool inside the body.
- Draw a hole with its wide top as one tool, and use copies of it.
- **One `weld` round the copies**, then one cut: `plate ∖ weld(linear(…) of { screw })`.
- Bevel the plate before the cut, if the rim of the hole must stay sharp.
- `difference(body, a, b)` is another way to write `body ∖ a ∖ b`.

See also: [Flat shapes](../shapes/flat-shapes.md) for holes in a plate, [Cut with a plane](../shapes/cut-with-a-plane.md).

## Mistakes

```aitna wrong
part bad = plate - screws  # E-SORT: write `plate ∖ screws`
part bad = plate ∖ disc(0.01)  # E-SORT: a flat shape has no volume; `cyl` or `extrude` makes one
```
