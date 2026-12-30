---
title: Units and directions
summary: Lengths are metres, angles are radians, Z is up, and the front looks along +Y.
heads:
also: metres, millimeters, mm, cm, inches, degrees, radians, axis, coordinate system, z-up, y-up, forward, front, left, right, origin, scale
---
# Units and directions

```aitna
let red: Material = material(base_colour: (0.6, 0.03, 0.02), roughness: 0.4)
let green: Material = material(base_colour: (0.04, 0.3, 0.05), roughness: 0.4)
let blue: Material = material(base_colour: (0.02, 0.08, 0.5), roughness: 0.4)
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

# an arrow of 10 cm along +Z
fn arrow(): Solid = (disc(0.004) |> extrude(0.08)) ∪ (cone(0.01, 0.02) |> move((0, 0, 0.0899)))

directions = shape {
  part ground = box((-0.14, -0.14, -0.01), (0.14, 0.14, -0.0005))
  part x_arrow = arrow() |> roty(90°) |> move((0.0115, 0, 0.012))
  part y_arrow = arrow() |> rotx(-90°) |> move((0, 0.012, 0.012))
  part z_arrow = arrow() |> move((0, 0, 0.023))
  part origin_ball = sphere(0.011) |> move((0, 0, 0.0115))
  finish ground with: grey
  finish [x_arrow, y_arrow, z_arrow] with: [red, green, blue]
}
```

![Three arrows from one point: red along X to the left, green along Y to the front, and blue along Z up](../images/start-units-and-directions.webp)

## Rules

- **A length is in metres.** 5 mm is `0.005`, and 2 cm is `0.02`. There is no unit for a length in the text. A very small or large
  number can have an exponent: `1e-05` is `0.00001`.
- **An angle is in radians.** Write `45°` for degrees and `0.25◌` for a part of a full turn. A bare `45` is 45 radians.
- **`+Z` is up, and `z = 0` is the ground.**
- **The front of a model looks along `+Y`.** So the face of a clock, the door of a car and the drawers of a cupboard are on the `+Y` side.
- **Look at the front, and `+X` is on your LEFT, `-X` on your right.** The back is the `-Y` side: the hinge of a lid is there, and the wall behind a
  cupboard.
- A turn goes by the right hand: the thumb along the axis, and the fingers show the direction. `rotz(90°)` takes `+X` to `+Y`.
- A colour is three numbers from 0 to 1 of light, not of a screen: see [Colour](../materials/colour.md).
- A `ratio` is from 0 to 1. You can write `50%` for `0.5`.
- In a GLB, `+Y` is up. The export turns the model for you: see [The GLB file](../export/glb.md).

Draw things in their real size. A chair of 45 has the height of a tall building, and its grain, its bevels and its light are then wrong.

See also: [Solids](../shapes/solids.md), [Move, turn and scale](../place/move-and-turn.md).

## Mistakes

```aitna wrong
part peg = cyl(0.01, 5mm) |> move((0.1, 0.1, 0.0251))      # E-PARSE: a length has no unit; write `0.005`
param tilt: angle in 0..90 = 45                         # W-RANGE: these are radians; write `0°..90°` and `45°`
part peg = cube(0.02) |> rotz(axis: z, 90°)             # E-ARG: the axis is in the word, `rotz(90°)`
```
