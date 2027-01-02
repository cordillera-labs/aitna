---
title: Cut one solid with another
summary: `∖` takes away the second solid: a hole, a slot, a pocket.
heads: 
also: blind hole, holes in a front, not through, rack, difference, subtract, boolean, drill, hole, pocket, slot, carve, minus, countersink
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

## Holes in the front

A `cyl` and a `grid` stand along Z. Make the row of tools flat, and turn all of them with one `rotx(90°)`. These holes stop inside the block:

```aitna
rack = shape {
  param across: count in 1..6 = 4
  param high: count in 1..6 = 3
  let pitch_of_holes: distance = 0.1
  let deep: distance = 0.22
  let wide: distance = pitch_of_holes * across + 0.02
  let tall: distance = pitch_of_holes * high + 0.02
  # the tool is two times as long as the hole, and its middle is on the front: half of it cuts
  let bores: Solid = weld(grid(rows: high, cols: across, gap: pitch_of_holes) of { cyl(0.041, 2 * deep) }) |> rotx(90°)
  part block = (box((-wide / 2, -0.25, 0), (wide / 2, 0, tall)) |> round(0.01)) ∖ (bores |> move((0, 0, tall / 2)))
}
```

## Rules

- **Make the tool longer than the wall.** A tool that ends exactly at the face can leave a thin skin.
- For a pocket, stop the tool inside the body.
- Draw a hole with its wide top as one tool, and use copies of it.
- **One `weld` round the copies**, then one cut: `plate ∖ weld(linear(…) of { screw })`. It takes the copies of a `map`, a `grid` and a `radial` too.
- Bevel the plate before the cut, if the rim of the hole must stay sharp.
- `difference(body, a, b)` is another way to write `body ∖ a ∖ b`.

See also: [Flat shapes](../shapes/flat-shapes.md) for holes in a plate, [Cut with a plane](../shapes/cut-with-a-plane.md).

## Mistakes

```aitna wrong
part bad = plate - screws  # E-SORT: write `plate ∖ screws`
part bad = plate ∖ disc(0.01)  # E-SORT: a flat shape has no volume; `cyl` or `extrude` makes one
```
