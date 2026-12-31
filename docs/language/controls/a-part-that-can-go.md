---
title: A part that is there or not
summary: A `param` of 0 or 1 turns a part on and off.
heads: 
also: optional, toggle, visibility, if, condition, boolean, variant, enable, hide, switch
---
# A part that is there or not

Aitna has no `if`. A part that can be absent is a row with 0 or 1 copies.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

mug_or_cup = shape {
  param handle: index in <0, 1> = 1
  param stripes: count in 1..4 = 2
  let wall: Solid = cyl(0.04, 0.09) ∖ (cyl(0.036, 0.09) |> move((0, 0, 0.005)))
  let bend: Path = catmull([(0.035, 0, 0.075), (0.066, 0, 0.068), (0.068, 0, 0.034), (0.035, 0, 0.02)])
  let loop_grip: Solid = sweep(disc(0.005)) along (bend) ∖ cyl(0.0401, 0.3)
  part cup = wall |> move((0, 0, 0.045))
  part grip = radial(count: handle, radius: 0) of { loop_grip }
  part bands = linear(count: stripes, offset: (0, 0, 0.012), at: (0, 0, 0.03)) of { cyl(0.0415, 0.005) ∖ cyl(0.0401, 0.1) }
  finish cup with: grey
  finish grip with: grey
  finish bands with: orange
}
```

![A grey mug with a handle and two orange bands](../images/controls-a-part-that-can-go.webp)

## Rules

- **`param handle: index in <0, 1> = 1`, and then `radial(count: handle, …)`.** With 0 there are no copies, and so no part.
- Try it: `aitna export glb mug.aitna --params '{"handle": 0}'`.
- For more than two forms, let the user [choose by name](choose-by-name.md).
- A hole works the same way: cut `weld(…)` of 0 or more copies.
- Do not do this to a machine that something is attached to. Put the switch inside its shape.

See also: [A knob](param.md).

## Mistakes

```aitna wrong
param lid: index in <0, 1> = 2  # E-CONSTR: 2 is not in the set
```
