---
title: Mirror
summary: Make the other half of a symmetric model, with its joints.
heads: mirror
also: symmetry, reflect, mirror modifier, left and right, pair, bilateral, flip
---
# Mirror

Build one half, and `mirror` makes the other half.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

glider = shape {
  let body: Solid = sphere(0.06) |> scale((0.8, 2, 0.7))
  let wing: Solid = hull([cube((0.02, 0.06, 0.008)), cube((0.01, 0.03, 0.004)) |> move((0.16, -0.03, 0.03))]) |> move((0.04, 0, 0))
  let tail: Solid = hull([cube((0.004, 0.03, 0.004)), cube((0.004, 0.02, 0.004)) |> move((0.02, -0.01, 0.05))]) |> move((0.01, -0.1, 0.01))
  part glider_body = weld([body, weld(mirror(axis: x) of { weld([wing, tail]) })])
  finish glider_body with: orange
}
```

![An orange glider with two equal wings and a tail with two fins](../images/place-mirror.webp)

<!-- signature mirror -->
`mirror(axis: x) of { … }`. Names: `axis:` `normal:` `at:` `by:`. Give one of `axis:` and `normal:`.
<!-- end -->

## Rules

- **`axis: x` makes the left side from the right side.** The mirror stands at x = 0.
- Build the half on one side of the plane, and draw the middle part only once, outside the `mirror`.
- `at: (0.4, 0, 0)` moves the plane, and `normal: (1, 1, 0)` turns it.
- The two halves are copies in one part. `weld(…)` makes one solid from them.
- `{ side: index -> … }` gives 0 for the half that you build and 1 for the copy.
- A half with joints moves as a mirror image too: see [Legs that walk](../together/legs-that-walk.md).
- For one mirrored copy without the first one: `wing |> scale((-1, 1, 1))`.

See also: [Rings](rings.md).

## Mistakes

```aitna wrong
part bad = body |> mirror(axis: x)                     # E-ARG: the shape goes in `of { … }`
```
