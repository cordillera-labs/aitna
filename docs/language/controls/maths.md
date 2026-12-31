---
title: Numbers and angles
summary: The arithmetic, the functions of a number, and angles in degrees or radians.
heads: abs acos asin atan atan2 ceil cos deg floor max min mod sin sqrt tan turns
also: math, trigonometry, sine, square root, modulo, remainder, clamp, absolute, degrees, radians, pi, power, expression
---
# Numbers and angles

You can write a formula wherever a number goes.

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

![A wall of thin orange posts. Their height and their depth go up and down in two waves](../images/controls-maths.webp)

<!-- signature abs -->
`abs(x)`.
<!-- end -->
<!-- signature acos -->
`acos(x)`.
<!-- end -->
<!-- signature asin -->
`asin(x)`.
<!-- end -->
<!-- signature atan -->
`atan(x)`.
<!-- end -->
<!-- signature atan2 -->
`atan2(y, x)`.
<!-- end -->
<!-- signature ceil -->
`ceil(x)`.
<!-- end -->
<!-- signature cos -->
`cos(x)`.
<!-- end -->
<!-- signature deg -->
`deg(x)`.
<!-- end -->
<!-- signature floor -->
`floor(x)`.
<!-- end -->
<!-- signature max -->
`max(a, b)`.
<!-- end -->
<!-- signature min -->
`min(a, b)`.
<!-- end -->
<!-- signature mod -->
`mod(x, n)`.
<!-- end -->
<!-- signature sin -->
`sin(x)`.
<!-- end -->
<!-- signature sqrt -->
`sqrt(x)`.
<!-- end -->
<!-- signature tan -->
`tan(x)`.
<!-- end -->
<!-- signature turns -->
`turns(x)`.
<!-- end -->

## Rules

| write | meaning |
|---|---|
| `a + b`, `a - b`, `a * b`, `a / b` | the usual four |
| `min(a, b)`, `max(a, b)` | the smaller, the larger. `min(max(x, 0), 1)` keeps x from 0 to 1 |
| `mod(i, 3)`, `floor(x)`, `ceil(x)`, `abs(x)`, `sqrt(x)` | the rest, down, up, with no sign, the square root |
| `sin(a)`, `cos(a)`, `tan(a)` | they take an angle |
| `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)` | they give an angle |
| `pi`, `tau` | half a turn and a full turn |

- **An angle is in radians.** Write `30°`, or `0.25◌` for a quarter turn. For a calculated part of a turn, write `turns(i / 6)`. `deg(30)` is the same as `30°`.
- A power is a product: `x * x`.
- A point is three numbers in `(…)`. `p + q`, `2 * p` and `p / 2` work on all three.
- `sqrt` of a number below 0, `acos` or `asin` of a number beyond 1, and a division by 0 have no value. The checker refuses
  a constant one, and a computed one stops the build.

See also: [Each copy different](../place/each-copy-different.md), [Random, but always the same](random.md).

## Mistakes

```aitna wrong
part bad = cube(acos(1.5))  # E-CONSTR: `acos` takes -1 to 1
let bad: angle = sin(30, 2)  # E-ARG: `sin` takes one number
```
