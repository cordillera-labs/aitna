---
title: A lid or a door
summary: One part turns about a line on another part, between two angles.
heads:
also: which way it turns, direction, opens the wrong way, left door, right door, rotate, pivot, revolute joint, armature, flap, lever, swing, hatch
---
# A lid or a door

A hinge turns a part about a line. The two angles are the ends of the motion.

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

![Animation: the orange lid of a grey chest opens and closes](../images/motion-hinge.webp)

## Which way it opens

The front of a model is `+Y`, so the back is `-Y`: the line of this lid is at y = -0.1. The order of the two points gives the direction. Put the
thumb of your right hand from the first point to the second one, and the fingers show the turn.

| the part, seen from the front | the line | from | to |
|---|---|---|---|
| a lid that opens up | its back edge, at `-Y` | `-X` | `+X` |
| a door that opens to you, hinged on your left | its edge at `+X` | top | bottom |
| a door that opens to you, hinged on your right | its edge at `-X` | bottom | top |
| a flap that falls open to you, hinged at the bottom | its lower edge, at `+Y` | `+X` | `-X` |

```aitna
two_doors = shape {
  param open: angle in 0..1.8 = 1
  part case = box((-0.2, -0.2, 0), (0.2, 0, 0.4)) ∖ box((-0.19, -0.19, 0.01), (0.19, 0.1, 0.39))
  part left_door = box((0.001, 0.001, 0), (0.2, 0.016, 0.4))
  part right_door = box((-0.2, 0.001, 0), (-0.001, 0.016, 0.4))
  joint open_left = hinge left_door to: (axis(segment((0.2, 0.016, 0.4), (0.2, 0.016, 0)))) -> a = open
  joint open_right = hinge right_door to: (axis(segment((-0.2, 0.016, 0), (-0.2, 0.016, 0.4)))) -> b = open
}
```

## Rules

- **Build the part in its closed place**, where the angle is 0. The joint turns it from there.
- The line is `axis(segment(a, b))`. It must lie where the real pin is: a line far from the part gives `W-SEAT`.
- `in 0..1.9` is the range, and `rest: 0.9` is the pose of a still picture and of the model before it moves.
- **The part turns the wrong way?** Exchange the two points of the segment, or add `reversed`.
- **A joint moves one part.** For a door with a handle and straps, see [one joint, several parts](../controls/shapes-in-shapes.md#one-joint-several-parts).
- Leave a small gap between the two parts. Here the lid starts 1 mm above the box.
- The joint says how the part can move. [`animate`](animate.md) makes it move.

See also: [A wheel or a fan](spin.md), [Do the parts hit each other?](check-the-motion.md).

## Mistakes

```aitna wrong
joint bad = hinge body to: pin -> a: distance in 0..1  # E-DOF: a hinge turns, so its value is an `angle`
joint bad = hinge handle to: pin -> a: angle in 0..1  # E-NAME: name a part of this shape
```
