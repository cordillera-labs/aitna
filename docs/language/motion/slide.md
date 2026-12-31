---
title: A drawer or a piston
summary: A part moves along a straight line, between two ends.
heads: 
also: translate, prismatic joint, linear actuator, stroke, rail, sliding door, lift
---
# A drawer or a piston

A slide moves a part along a straight line, between two ends.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

drawer_box = shape {
  part cabinet = box((-0.12, -0.12, 0), (0.12, 0.12, 0.12)) ∖ box((-0.11, -0.11, 0.01), (0.11, 0.2, 0.11))
  let tray: Solid = box((-0.107, -0.1, 0.0115), (0.107, 0.12, 0.107)) ∖ box((-0.098, -0.09, 0.02), (0.098, 0.108, 0.2))
  part drawer = tray ∪ box((-0.03, 0.12, 0.055), (0.03, 0.135, 0.067))
  anchor way = segment((0, 0, 0), (0, 0.16, 0))      # as long as the way of the drawer
  joint pull = slide drawer to: way -> out: ratio in 0..1 rest: 0.6
  finish cabinet with: grey
  finish drawer with: orange
  animate pull pingpong period: 3 ease: sine.inOut
}
```

![Animation: an orange drawer slides out of a grey cabinet and back](../images/motion-slide.webp)

## Rules

- **Build the part where the slide is 0.** Here that is the closed drawer.
- **With a `ratio`, 0 is closed and 1 is the full length of the line.** Make the line longer, and the drawer goes farther.
- With `distance in 0..0.16`, the value is in metres, and the line gives only the direction.
- A joint can read an expression, `-> s = out`. Its kind comes from the annotation, `let out: ratio = …`, or from the result of a `fn`.
- The place where you draw the line does not matter: a slide adds the motion to the place of the part.
- A slide has no friction and no stop. Its two ends are the numbers after `in`.
- For a curve, use [`travel`](travel.md).

See also: [One knob, many joints](one-param-many-joints.md).

## Mistakes

```aitna wrong
joint bad = slide cabinet to: way -> a: angle in 0..1  # W-DOF-UNITS: a slide moves by a `ratio` or a `distance`
joint bad = slide cabinet to: way -> s: ratio  # E-DOF: give the two ends, `in 0..1`
```
