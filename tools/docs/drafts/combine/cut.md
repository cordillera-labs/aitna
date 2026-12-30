---
title: Cut one solid with another
summary: `∖` takes away the second solid: a hole, a slot, a pocket.
heads: 
also: difference, subtract, boolean, drill, hole, pocket, slot, carve, minus, countersink
---
# Cut one solid with another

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

## Mistakes

```aitna wrong
part bad = plate - screws  # E-SORT: write `plate ∖ screws`
part bad = plate ∖ disc(0.01)  # E-SORT: a flat shape has no volume; `cyl` or `extrude` makes one
```
