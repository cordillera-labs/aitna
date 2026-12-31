---
title: A crank and a piston
summary: A linkage that closes: the angles come from the triangle of the crank, the rod and the slide.
heads: 
also: slider crank, engine, piston, connecting rod, linkage, inverse kinematics, constraint, four bar, steam engine
---
# A crank and a piston

In a linkage that closes, the angles depend on each other. You work them out from the triangle, and each joint follows its formula.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

crank_engine = shape {
  param turn: angle in 0..tau = 0.8
  let throw: distance = 0.05
  let rod: distance = 0.16
  # the rod leans so that its far end stays on the X axis
  let lean: angle = asin(throw * sin(turn) / rod)
  let far: distance = throw + rod
  let pin: Vec3 = (throw, 0, 0.018)
  let reach: distance = throw * cos(turn) + rod * cos(lean)
  part frame_plate = box((-0.08, -0.08, -0.03), (0.3, 0.08, -0.012))
  part wheel = (cyl(0.07, 0.016) |> move((0, 0, 0))) ∪ (cyl(0.008, 0.03) |> move(pin))
  part link = weld([box((throw, -0.006, 0.012), (far, 0.006, 0.024)), cyl(0.016, 0.012) |> move(pin),
    cyl(0.014, 0.012) |> move((far, 0, 0.018))]) ∖ (cyl(0.009, 0.1) |> move((throw, 0, 0)))
  part piston = box((far - 0.025, -0.03, -0.01), (far + 0.04, 0.03, 0.01))
  joint spin_wheel = spin wheel to: (axis((0, 0, 1))) -> a = turn
  joint swing = hinge link on spin_wheel to: (axis(segment((throw, 0, 0), (throw, 0, 0.02)))) -> b = -turn - lean
  joint push = slide piston to: (segment((0, 0, 0), (1, 0, 0))) -> s = reach - far
  finish frame_plate with: dark
  finish wheel with: grey
  finish piston with: grey
  finish link with: orange
  animate turn loop period: 2.4
}
```

![Animation: a grey wheel turns, and an orange rod pushes a block forward and back](../images/motion-crank.webp)

## Rules

- **Aitna does not solve the loop for you.** Write the formula, and the parts stay together at each angle.
- For a crank: the end of the rod stays on a line, so `throw * sin(turn) = rod * sin(lean)`. That gives `lean`, and then `reach`.
- The rod rides the wheel, so its own angle also takes back the turn of the wheel: `-turn - lean`.
- The rod must be longer than the crank, or `asin` has no answer.
- Draw all parts for the angle 0, and give each point a name.
- Three lengths of a triangle give its angles with `acos`. That is the formula for a knee or an elbow that must reach a point.

See also: [Numbers and angles](../controls/maths.md), [An arm: a joint on a joint](joint-on-a-joint.md).

## Mistakes

```aitna wrong
part bad = cube(0.1) ∖ cyl(0.01, reach)  # E-ANIM: a cut cannot change its size in a clip; make the piece a part of its own
```
