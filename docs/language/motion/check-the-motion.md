---
title: Do the parts hit each other?
summary: `aitna review` plays the animations and names two parts that pass through each other, a part that floats, and a pivot in the wrong place.
heads: 
also: collision, clash, interference, clearance, penetration, range of motion, limits, validate rig, debug animation, wrong pivot
---
# Do the parts hit each other?

`aitna review FILE` plays each joint that has an `animate`, and looks for parts that go through each other.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

barrier = shape {
  part post = box((-0.02, -0.02, 0), (0.02, 0.02, 0.12))
  part arm = box((-0.03, 0.021, 0.09), (0.24, 0.035, 0.11))
  part stop = box((-0.09, 0.015, 0), (-0.06, 0.045, 0.06))
  joint tilt = hinge arm to: (axis(segment((0, 0.04, 0.1), (0, 0, 0.1)))) -> a: angle in 0..1.3 rest: 0.6
  part ground = box((-0.12, -0.05, -0.012), (0.27, 0.06, 0))
  finish post with: grey
  finish stop with: grey
  finish ground with: dark
  finish arm with: orange
  animate tilt pingpong period: 2
}
```

```aitna warns W-CLASH
part stop = box((0.15, 0.015, 0), (0.18, 0.045, 0.11))
```

![Animation: the orange arm of a barrier goes up and down beside a grey post](../images/motion-check-the-motion.webp)

## Rules

- **Run `aitna review --tier=animation FILE` after you add a joint.** `aitna check` reads only the text, and it does not see a clash.
- `W-CLASH` names the two parts, the pose and the depth. Make the range smaller, move the pivot, or give the parts more room.
  It looks at the rest pose first, also with no `animate`: a `rest:` value that turns one part into another is reported.
  A wheel that turns in place, slightly inset in the ground, is not.
- **`aitna review --tier=mechanism FILE` moves the joints over their full ranges, also with no `animate`.** It tests each joint at its ends, each
  two joints at their ends together, and 64 poses between them. Then it looks for a contact of each two parts: it moves the joints to where
  the two parts come nearer. Two parts that meet in a very small corner of the ranges can still have no message.
  `--clash-samples=12,256` tests 256 poses.
  Two arms that never move together need a [`rangeset`](rangeset.md).
- **A part that starts inside a solid and comes out is `W-CLASH`:** a lens in a cap, a piston in a block. Cut the opening with `∖`. A pin that always stands in
  its hole gives no message.
- `W-SEAT` says that the pivot is far from the part: the part was not drawn at its joint.
- `W-FLOAT` says that nothing is near a part. `I-GAP` gives the gap to the nearest part, and a clearance is no fault.
- If a message is not a fault here, write `# aitna-ignore: W-FLOAT` at the end of the line of the part that it names.
- **Look at the pose at rest yourself.** If a part with a joint already stands inside another part at rest, the review says nothing, also when
  the joint has an `animate`. A joint with no `animate` is not played at all.

This stop is in the way of the arm:

```aitna warns W-CLASH
part stop = box((0.15, 0.015, 0), (0.18, 0.045, 0.11))
```

See also: [A lid or a door](hinge.md), [Joints that never move together](rangeset.md).

## Mistakes

```aitna wrong
joint bad = hinge stop to: (axis(segment((0.5, 0, 0), (0.5, 0.02, 0)))) -> c: angle in 0..1  # W-SEAT: draw the part at its pivot
```
