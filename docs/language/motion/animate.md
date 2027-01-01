---
title: Start and time a motion
summary: Play a joint or a `param` again and again, there and back, or once.
heads: 
also: timeline, keyframes, loop, ping-pong, yoyo, duration, fps, speed, playback, clip, action
---
# Start and time a motion

`animate` plays a joint or a `param`. You say how it repeats and how long one round takes.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

three_modes = shape {
  part base = box((-0.2, -0.05, 0), (0.2, 0.05, 0.02))
  part hand = box((-0.006, -0.006, 0.021), (0.006, 0.04, 0.035)) |> move((-0.13, 0, 0))
  part bob = cyl(0.03, 0.05) |> move((0, 0, 0.046))
  part flag = box((0, -0.02, 0.021), (0.07, 0.02, 0.027)) |> move((0.1, 0, 0))
  joint turn = spin hand to: (axis(segment((-0.13, 0, 0), (-0.13, 0, 0.03)))) -> a: angle in 0..tau rest: 0
  joint jump = slide bob to: (segment((0, 0, 0), (0, 0, 0.1))) -> s: ratio in 0..1 rest: 0
  joint raise = hinge flag to: (axis(segment((0.1, 0, 0.021), (0.1, -0.01, 0.021)))) -> b: angle in 0..1.4 rest: 0
  finish base with: grey
  finish hand with: orange
  finish bob with: orange
  finish flag with: orange
  animate turn loop period: 2
  animate jump pingpong period: 1
}
```

```aitna warns I-ANIM-ONCE
animate raise once
```

![Animation: a hand turns, a cylinder jumps, and a flag lies flat on the same grey base](../images/motion-animate.webp)

## Rules

| word | what it does |
|---|---|
| `loop` | plays from the start to the end, and starts again. Use it for a full turn |
| `pingpong` | plays there and back |
| `once` | plays one time and stops |

- **`period: 2` is the time of one round in seconds.** `rate: 2` is two rounds in one second. Give one of them.
- With no time, a round takes 1.6 seconds, and the checker reminds you with `W-ANIM-PERIOD`.
- **A `loop` starts again at its first value**, so a slide jumps back in each cycle. Write `pingpong`, or let the pattern repeat: a belt that moves by one pitch looks
  endless.
- **The name of the movement works too**: `animate a loop period: 2` plays `turn`, because its movement is named `a`.
  If a `param` or another joint has that name, that one plays, and `I-ANIM-NAME` says so:

```aitna warns I-ANIM-NAME
param b: distance in 0..0.05 = 0
part pin = cyl(0.006, 0.02) |> move((0, -0.042, 0.03 + b))
finish pin with: orange
animate b pingpong period: 2
```

- **A shape plays its own `animate` in each copy.** A copy that gets the `param` from the call follows the call:
  `gun(flex: 0.5)` stands still, and `gun(flex: q)` follows `q`.
- To play a joint of one copy from the outside, write its part first: `animate left.swing`. See [Move a joint of a ready-made part](instance-joints.md).
- `over 0.2..0.8` plays only a piece of the range, in the same unit as the range.
- **Choose periods that divide the longest one**: 6, 3 and 1.5 seconds. Then the exported clip is short and closes.
- To play motions apart, put them in named clips: `clip open = { animate lid once period: 1 }`. See [Clips](../export/clips.md).
- `once` goes to a clip of its own in the GLB:

```aitna warns I-ANIM-ONCE
animate raise once
```

See also: [Soft, snappy, bouncy](easing.md).

## Mistakes

```aitna wrong
animate raise pingpong  # W-ANIM-PERIOD: give a time, `period: 2`
animate turn loop period: 1  # E-ANIM: `turn` has an `animate` already, so remove one of the two lines
animate base loop period: 1  # E-NAME: the name of a joint, its movement or a `param`, not of a part
```
