---
title: Start and time a motion
summary: Play a joint or a `param` again and again, there and back, or once.
heads: 
also: timeline, keyframes, loop, ping-pong, yoyo, duration, fps, speed, playback, clip, action
---
# Start and time a motion

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

three_modes = shape {
  part base = box((-0.2, -0.05, 0), (0.2, 0.05, 0.02))
  part hand = box((-0.006, -0.006, 0.021), (0.006, 0.04, 0.035)) |> move((-0.13, 0, 0))
  part bob = cyl(0.03, 0.05) |> move((0, 0, 0.046))
  part flag = box((0, -0.02, 0.021), (0.07, 0.02, 0.027)) |> move((0.1, 0, 0))
  joint turn = spin hand to: (axis(segment((-0.13, 0, 0), (-0.13, 0, 0.03)))) -> a: angle in 0..tau rest: 0
  joint jump = slide bob to: (segment((0, 0, 0), (0, 0, 1))) -> s: distance in 0..0.1 rest: 0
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

<!-- AF-395: a freed `ratio` moves the wrong distance in a clip, so the slides here use `distance`. When it is repaired, show `ratio in 0..1` with a rail of the real length. -->

## Mistakes

```aitna wrong
animate turn loop  # W-ANIM-PERIOD: give a time, `period: 2`
animate base loop period: 1  # E-NAME: the name of a joint or a `param`, not of a part
```
