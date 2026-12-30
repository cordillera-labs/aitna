---
title: A lid or a door
summary: One part turns about a line on another part, between two angles.
heads: axis
also: rotate, pivot, revolute joint, armature, flap, lever, swing, hatch
---
# A lid or a door

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

chest = shape {
  part body = box((-0.15, -0.1, 0), (0.15, 0.1, 0.12)) ∖ box((-0.14, -0.09, 0.01), (0.14, 0.09, 0.2))
  part lid = box((-0.15, -0.1, 0.121), (0.15, 0.1, 0.14))
  anchor pin = axis(segment((-0.15, -0.1, 0.121), (0.15, -0.1, 0.121)))
  joint open = hinge lid to: pin -> angle: angle in 0..1.9 rest: 0.9
  finish body with: grey
  finish lid with: orange
  animate open pingpong period: 3
}
```

## Mistakes

```aitna wrong
joint bad = hinge body to: pin -> a: distance in 0..1  # E-DOF: a hinge turns, so its value is an `angle`
joint bad = hinge handle to: pin -> a: angle in 0..1  # E-NAME: name a part of this shape
```
