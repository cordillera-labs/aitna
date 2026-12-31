---
title: An arm: a joint on a joint
summary: A joint `on` another one rides it, so a chain of parts moves as one arm.
heads: 
also: chain, robot arm, parent, bone, forward kinematics, pan and tilt, gimbal, shoulder, elbow, crane, rig
---
# An arm: a joint on a joint

A joint `on` another joint rides it. So the forearm goes with the upper arm, and bends on top of that.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

robot_arm = shape {
  let shoulder_at: Vec3 = (0, 0, 0.08)
  let elbow_at: Vec3 = (0, 0, 0.25)
  part base = cyl(0.07, 0.04) |> move((0, 0, 0.02))
  part upper = hull([sphere(0.032) |> move(shoulder_at), sphere(0.024) |> move(elbow_at)])
  part fore = hull([sphere(0.021) |> move(elbow_at), sphere(0.01) |> move((0, 0, 0.42))])
  joint turn = spin upper to: (axis((0, 0, 1))) -> yaw: angle in 0..tau rest: 0.4
  joint lean = hinge upper on turn to: (axis(segment(shoulder_at, shoulder_at + (0.02, 0, 0)))) -> a: angle in -1.2..1.2 rest: -0.5
  joint bend = hinge fore on lean to: (axis(segment(elbow_at, elbow_at + (0.02, 0, 0)))) -> b: angle in -2.2..0 rest: -1.3
  finish base with: dark
  finish upper with: orange
  finish fore with: grey
  animate turn loop period: 6
  animate lean over -0.7..-0.1 pingpong period: 3
  animate bend over -1.7..-0.8 pingpong period: 3
}
```

![Animation: an orange and grey robot arm turns on its foot and bends at the elbow](../images/motion-joint-on-a-joint.webp)

## Rules

- **`on` names the joint that carries this one.** Go from the foot to the tip: `turn`, then `lean on turn`, then `bend on lean`.
- One part can have two joints. `upper` turns and leans: the second is `on` the first, and moves the same part.
- Draw the whole arm straight, with all joints at 0. Give each pivot a name, and use it for the shape and for the joint.
- Each joint has its own `animate`, and all of them play together.
- `over -0.7..-0.1` uses only a piece of the range.

See also: [One knob, many joints](one-param-many-joints.md), [Legs that walk](../together/legs-that-walk.md).

## Mistakes

```aitna wrong
joint bad = hinge fore on wrist to: (axis((1, 0, 0))) -> c: angle in 0..1  # E-NAME: `on` takes the name of a joint above
joint bad = hinge base to: (axis((1, 0, 0))) -> c = b  # E-DOF-DRIVER: a joint is not a value; drive both with one `param`
```
