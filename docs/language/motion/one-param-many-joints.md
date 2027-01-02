---
title: One knob, many joints
summary: Joints that follow one `param` move together and stay in step.
heads: 
also: driver, coupled, gripper, mimic joint, synchronised, expression, link, master control, drive two joints
---
# One knob, many joints

A joint can follow a `param` in place of a range of its own. Then one number moves many parts.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

tool_box = shape {
  param open: ratio in 0..1 = 0.8
  part body = box((-0.13, -0.08, 0), (0.13, 0.08, 0.1)) ∖ box((-0.12, -0.07, 0.01), (0.12, 0.07, 0.2))
  part lid = box((-0.13, -0.08, 0.101), (0.13, 0.08, 0.118))
  part tray = box((-0.116, -0.055, 0.045), (0.116, 0.065, 0.095)) ∖ weld(linear(count: 3, offset: (0.074, 0, 0), at: (-0.074, 0, 0)) of { box((-0.034, -0.049, 0.05), (0.034, 0.059, 0.2)) })
  part handle = box((-0.04, -0.012, 0.121), (0.04, 0.03, 0.129)) ∖ box((-0.03, 0, 0.1), (0.03, 0.021, 0.2))
  let first: ratio = min(2 * open, 1)       # the lid has the first half of the knob
  let second: ratio = max(2 * open - 1, 0)  # and the tray has the second half
  joint swing = hinge lid to: (axis(segment((-0.1, -0.08, 0.101), (0.1, -0.08, 0.101)))) -> a = 1.7 * first
  joint fold = hinge handle on swing to: (axis(segment((-0.04, -0.008, 0.125), (0.04, -0.008, 0.125)))) -> b = 1.4 * (1 - first)
  joint lift = slide tray to: (segment((0, 0, 0), (0, 0, 0.05))) -> s = second
  finish body with: dark
  finish lid with: grey
  finish tray with: orange
  finish handle with: orange
  animate open pingpong period: 3
}
```

![Animation: the lid of a tool box opens, its handle folds down, and then an orange tray rises](../images/motion-one-param-many-joints.webp)

## Rules

- **`-> a = …` in place of `-> a: angle in …`.** The right side is any formula with the `param`.
- **For parts that move one after the other, cut the knob in pieces.** `min(2 * open, 1)` is the first half, and `max(2 * open - 1, 0)` the second.
- `1 - first` goes backward.
- Animate the `param`, not the joints.
- One joint can also read two params, `-> s = size * wave`, and each `animate` has its own period. The joint follows both at each moment.
- A joint cannot read the value of another joint. Both read the same `param`.
- Give the pieces a sort: a slide reads a `ratio` as a part of its line, and a `distance` as metres.

See also: [A knob](../controls/param.md), [Gears that mesh](gears.md).

## Mistakes

```aitna wrong
joint bad = hinge body to: (axis((0, 0, 1))) -> a = c + 1  # E-NAME: read the `param`, `-> a = open`
```
