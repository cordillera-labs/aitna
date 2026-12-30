---
title: A wheel or a fan
summary: A part that turns without an end.
heads: 
also: rotor, propeller, turntable, continuous rotation, motor, revolve about axis
---
# A wheel or a fan

A spin is a hinge with no end: a wheel, a rotor, a turntable.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

desk_fan = shape {
  part stand = cyl(0.07, 0.015) ∪ (cyl(0.01, 0.2) |> move((0, 0, 0.1))) ∪ (box((-0.025, -0.05, 0.18), (0.025, 0.03, 0.23)))
  let blade: Solid = box((0.01, -0.022, -0.002), (0.12, 0.022, 0.002)) |> rotx(0.5)
  let wheel: Solid = cyl(0.022, 0.03) ∪ weld(radial(count: 5) of { blade }) |> rotx(90°)
  part rotor = wheel |> move((0, 0.052, 0.205))
  joint turn = spin rotor to: (axis(segment((0, 0, 0.205), (0, 0.1, 0.205)))) -> a: angle in 0..tau rest: 0
  finish stand with: grey
  finish rotor with: orange
  animate turn loop period: 1.2
}
```

![Animation: a desk fan with five orange blades turns](../images/motion-spin.webp)

## Rules

- The range of a full turn is `0..tau`. The end is the same pose as the start, so the loop has no jump.
- **`joint turn = spin rotor to: line`, with nothing after it, is a complete wheel.** It turns by itself, one turn in 1.6 seconds.
- Write `animate turn loop period: 1.2` for another speed. `rate: 2` is two turns in one second.
- Draw the part round its line. If the line is not in the middle, the wheel wobbles.
- For the other direction, add `reversed`.

See also: [Gears that mesh](gears.md), [A lid or a door](hinge.md).

## Mistakes

```aitna wrong
animate turn loop period: 1.2 rate: 2  # E-ANIM: give one of `period:` and `rate:`
animate wheel_spin loop period: 1  # E-NAME: the name of a joint or of a `param`
```
