---
title: Numbers and angles
summary: The arithmetic, the functions of a number, and angles in degrees or radians.
heads: abs acos asin atan atan2 ceil cos deg floor max min mod sin sqrt tan
also: math, trigonometry, sine, square root, modulo, remainder, clamp, absolute, degrees, radians, pi, power, expression
---
# Numbers and angles

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

wave_wall = shape {
  let posts: count = 41
  part wall = linear(count: posts, offset: (0.015, 0, 0), at: (-0.3, 0, 0)) of { i: index ->
    let turn: angle = 2 * tau * i / (posts - 1)
    let tall: distance = 0.16 + 0.07 * sin(turn) + 0.03 * abs(cos(turn))
    result box((-0.006, -0.02, 0), (0.006, 0.02 + 0.03 * max(sin(turn), 0), tall)) }
  finish wall with: orange
}
```

## Mistakes

```aitna wrong
let bad: angle = sin(30, 2)  # E-ARG: `sin` takes one number
```
