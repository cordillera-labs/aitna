---
title: A drawer or a piston
summary: A part moves along a straight line, between two ends.
heads: 
also: translate, prismatic joint, linear actuator, stroke, rail, sliding door, lift
---
# A drawer or a piston

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

drawer_box = shape {
  part cabinet = box((-0.12, -0.12, 0), (0.12, 0.12, 0.12)) ∖ box((-0.11, -0.11, 0.01), (0.11, 0.2, 0.11))
  let tray: Solid = box((-0.107, -0.1, 0.0115), (0.107, 0.12, 0.107)) ∖ box((-0.098, -0.09, 0.02), (0.098, 0.108, 0.2))
  part drawer = tray ∪ box((-0.03, 0.12, 0.055), (0.03, 0.135, 0.067))
  anchor way = segment((0, 0, 0), (0, 1, 0))         # only the direction counts
  joint pull = slide drawer to: way -> out: distance in 0..0.16 rest: 0.1
  finish cabinet with: grey
  finish drawer with: orange
  animate pull pingpong period: 3 ease: sine.inOut
}
```

<!-- AF-395: a freed `ratio` moves the wrong distance in a clip, so the slides here use `distance`. When it is repaired, show `ratio in 0..1` with a rail of the real length. -->

## Mistakes

```aitna wrong
joint bad = slide cabinet to: way -> a: angle in 0..1  # W-DOF-UNITS: a slide moves by a `ratio` or a `distance`
joint bad = slide cabinet to: way -> s: ratio  # E-DOF: give the two ends, `in 0..1`
```
