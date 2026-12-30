---
title: Soft, snappy, bouncy
summary: The curve of a motion: how it starts, stops, waits or overshoots.
heads: bezier reverse stops steps then
also: ease in, ease out, interpolation, f-curve, graph editor, bounce, spring, elastic, dwell, step, cubic-bezier, overshoot
---
# Soft, snappy, bouncy

`ease:` changes how a motion goes from its start to its end. The time and the two ends stay the same.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

easing_race = shape {
  part lanes = linear(count: 4, offset: (0, 0.06, 0)) of { box((-0.2, -0.025, 0), (0.2, 0.025, 0.01)) }
  part even = sphere(0.018) |> move((-0.15, 0, 0.0285))
  part soft = box((-0.17, 0.043, 0.0105), (-0.13, 0.077, 0.04))
  part past = cyl(0.018, 0.03) |> move((-0.15, 0.12, 0.0255))
  part servo = cone(radius_base: 0.02, height: 0.035) |> move((-0.15, 0.18, 0.028))
  joint run_even = slide even to: (segment((0, 0, 0), (1, 0, 0))) -> a: distance in 0..0.27 rest: 0
  joint run_soft = slide soft to: (segment((0, 0, 0), (1, 0, 0))) -> b: distance in 0..0.27 rest: 0
  joint run_past = slide past to: (segment((0, 0, 0), (1, 0, 0))) -> c: distance in 0..0.27 rest: 0
  joint run_servo = slide servo to: (segment((0, 0, 0), (1, 0, 0))) -> d: distance in 0..0.27 rest: 0
  finish lanes with: grey
  finish even with: orange
  finish soft with: orange
  finish past with: orange
  finish servo with: orange
  animate run_even pingpong period: 3
  animate run_soft pingpong period: 3 ease: sine.inOut
  animate run_past pingpong period: 3 ease: back.out
  animate run_servo pingpong period: 3 ease: steps(5)
}
```

<!-- AF-395: a freed `ratio` moves the wrong distance in a clip, so the slides here use `distance`. When it is repaired, show `ratio in 0..1` with a rail of the real length. -->

![Animation: a ball, a box, a cylinder and a cone cross four lanes, each in its own way](../images/motion-easing.webp)

<!-- signature bezier -->
`bezier(0.4, 0, 0.2, 1)`.
<!-- end -->
<!-- signature reverse -->
`reverse(e)`.
<!-- end -->
<!-- signature stops -->
`stops([0, 0.5, 1])`.
<!-- end -->
<!-- signature steps -->
`steps(4)`.
<!-- end -->
<!-- signature then -->
`then(a, b)`.
<!-- end -->

## Rules

| `ease:` | the motion |
|---|---|
| none | the same speed all the time |
| `sine.inOut` | starts and stops softly. A good first choice |
| `back.out` | goes past the end a little, and comes back |
| `bounce.out`, `elastic.out` | bounces, or swings, at the end |
| `steps(5)` | five jumps, as a cheap motor makes |
| `stops([0, 0, 1, 1])` | waits, moves, waits |
| `bezier(0.9, 0, 1, 0.3)` | your own curve, as in CSS |

- `.in` changes the start, `.out` the end, and `.inOut` both. The other families are `quad`, `cubic`, `quart`, `quint`, `expo`, `circ` and
  `spring`.
- `then(sine.in, sine.out)` joins two curves, and `reverse(e)` turns one round.
- `clamp(back.out, 0, 1)` takes away the part that goes past the end.
- With `pingpong`, the way back is the mirror image of the way there.

See also: [Start and time a motion](animate.md).

## Mistakes

```aitna wrong
animate run_even pingpong period: 3 ease: 0.5  # E-SORT: the name of a curve, `sine.inOut`
animate run_even pingpong period: 3 ease: bezier(2, 0, 1, 1)  # W-EASE: the first and the third number are times, from 0 to 1
```
