---
title: A knob
summary: A `param` is a number that the user of a design can change, with its limits.
heads: 
also: parameter, slider, property, customizer, variable, exposed value, driver, configuration, default
---
# A knob

A `param` is a setting of the design. In the editor it is a slider, and on the command line it is a value that you give.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

stool = shape {
  param tall: distance in 0.3..0.8 = 0.5
  param legs: count in 3..6 = 4
  param lean: angle in 0°..15° = 9°
  part seat = cyl(0.16, 0.03) |> bevel(0.006) |> move((0, 0, tall))
  let leg: Solid = cyl(0.014, tall / cos(lean)) |> roty(-lean) |> move((0.12 + tall / 2 * tan(lean), 0, tall / 2))
  part frame_legs = weld(radial(count: legs) of { leg }) ∩ box((-1, -1, 0), (1, 1, tall - 0.015))
  finish seat with: orange
  finish frame_legs with: grey
}
```

![A stool with an orange seat and four grey legs that lean out](../images/controls-param.webp)

## Rules

- **A `param` has a name, a sort, a range and a value**: `param tall: distance in 0.3..0.8 = 0.5`.
- The sort says what the number is: `distance`, `angle`, `count` (a whole number), `ratio` (0 to 1), `scale`, `index` or `bool`.
- **A count is not a distance.** With `legs: count`, `cube(legs)` is an error. Multiply it by the size of one:
  `cube(0.1 * legs)`.
- `in <13, 17, 21>` gives a set of values in place of a range.
- A value outside the range is an error, also when another shape gives it.
- **Make all the sizes follow the knobs.** Here the legs know the height and the lean, so the stool always stands.
- Try other values: `aitna export glb stool.aitna --params '{"legs": 3, "tall": 0.7}'`.

See also: [Sizes that follow each other](derived-sizes.md), [Limits between two knobs](limits-between-knobs.md).

## Mistakes

```aitna wrong
param wide: distance in 0.1..0.2 = 0.5  # E-CONSTR: the default is outside the limits
part bad = cube(wide)  # E-NAME: write the `param` first
```
