---
title: A border round an edge
summary: Draw one half of a motif; a mirror makes it whole, and `linear … along` repeats it round any outline and closes.
heads:
also: follow path, array along curve, curve modifier, pattern on path, distribute along path, frieze, trim, inlay, marquetry, ornament, repeat, rosette, rivets, fence, chain, footprints, symmetry
---
# A border round an edge

`linear(count: 13) along line of { … }` puts 13 copies on a path. Each copy turns with the path. You draw one half of
the flower, and you calculate no position and no angle.

```aitna
let trunk: Frame = frame(origin: (0, 0.1, -0.2), normal: (1, 0, 0))
let year: Texture = smoothstep(pattern(rings, pitch: 0.016, frame: trunk, phase: pattern(noise, pitch: 0.12, stretch: 5, frame: trunk)), 0.3, 0.95)
let walnut: Material = material(base_colour: mix((0.13, 0.065, 0.035), (0.05, 0.024, 0.012), mask: year), roughness: 0.4)
let purpleheart: Material = material(base_colour: (0.24, 0.028, 0.10), roughness: 0.35)

# A flat leaf, with its tips on X: the common part of two large discs.
fn leaf(long: distance, bow: distance): Surface = {
  let r: distance = (long * long / 4 + bow * bow) / (2 * bow)
  result (disc(r) |> move((0, r - bow, 0))) ∩ (disc(r) |> move((0, bow - r, 0)))
}

table_top = shape {
  param pairs: count in 8..20 = 13
  let thick: distance = 0.02
  let deep: distance = 0.004
  let edge: Path = catmull([(0.36, 0, 0), (0.29, 0.29, 0), (0, 0.33, 0), (-0.29, 0.29, 0), (-0.36, 0, 0), (-0.29, -0.29, 0), (0, -0.33, 0), (0.29, -0.29, 0), (0.36, 0, 0)])
  let line: Path = edge |> scale((0.82, 0.82, 1))
  # one half of the motif: X runs along the border, and x = 0 is the mirror line
  let half: Surface = (leaf(0.062, 0.004) |> rotz(0.22) |> move((0.031, -0.008, 0)))
    ∪ (leaf(0.034, 0.007) |> rotz(1.0) |> move((0.013, 0.010, 0)))
    ∪ (leaf(0.026, 0.005) |> rotz(1.15) |> move((0.041, 0.010, 0)))
    ∪ (leaf(0.022, 0.0045) |> rotz(-0.75) |> move((0.034, -0.020, 0)))
    ∪ (disc(0.0045) |> move((0.062, 0.013, 0)))
  let pair: Solid = (half ∪ (half |> scale((-1, 1, 1)))) |> extrude(deep) |> move((0, 0, thick - deep))
  let border: Group = linear(count: pairs) along line of { pair }
  part top = (fill(edge) |> extrude(thick)) ∖ weld(border)
  part inlay = border |> move((0, 0, 0.0002))
  finish top with: walnut
  finish inlay with: purpleheart
}
```

![A walnut table top with 13 purple flowers of leaves in a closed border along its rounded edge](../images/together-border-round-an-edge.webp)

## Why it works

- **`along` gives each copy a place and a direction.** +X of a copy runs along the path, +Y is to its left, and +Z is up. So draw the
  motif at the origin, with X as the direction of the border.
- **The copies divide the path equally.** On a closed path there is no gap and no double copy, for each `count:`. On an open path the
  first and the last copy are at its ends.
- **The path is the edge, made smaller.** `edge |> scale((0.82, 0.82, 1))` keeps the border inside the top when you
  change the outline.
- **One `border` cuts the pocket and fills it**, so the two woods always fit. The inlay stands 0.2 mm above the top. Two faces at
  exactly the same height can flicker.
- **The motif is flat until the end.** `∪` and `scale((-1, 1, 1))` of flat shapes are fast, and one `extrude` makes the solid.

## Change it

- More or fewer flowers: `pairs`. Each count closes.
- A motif that changes sides: a list, `of [pair, pair |> scale((1, -1, 1))]`, with an even `count:`. Left and right footprints use the same
  form.
- A fixed distance between the copies: `linear(count: 9, offset: 0.1) along line`. The distance is along the path.
- Posts on a hill that stand upright: `linear(count: 9, up: (0, 0, 1)) along hill`.
- A row of brass studs between the border and the edge:

```aitna
part studs = linear(count: 60) along (edge |> scale((0.94, 0.94, 1))) of { cyl(0.004, 0.002) |> move((0, 0, thick + 0.001)) }
finish studs with: material(base_colour: (0.8, 0.55, 0.2), metallic: 1, roughness: 0.25)
```

## Where it stops

- A copy turns and does not bend. In a tight corner a long motif leaves the path, so keep it shorter than the corner.
- `weld` takes a row of solids, and not a row of groups. So the pair is one flat shape here, and not `mirror(axis: x) of { … }`
  in the row. For a row that you do not `weld`, the mirror is correct, and it also mirrors the grain of the wood.
- The path is a path. For a flat shape, take the outline that you gave to `fill`.

## Mistakes

```aitna wrong
part x = linear(count: 27) along line of [pair, pair |> scale((1, -1, 1))]   # W-ALTERNATE: two equal copies meet where the path closes; use 26 or 28
part x = ring(count: 6, radius: 0.1) along line of { pair }                   # E-ARG: only `linear` follows a path
part x = linear(count: 9, gap: 0.1) along line of { pair }                    # E-ARG: `offset:` is the distance along the path
part x = linear(count: 9, offset: (0.1, 0, 0)) along line of { pair }         # E-ARG: `offset: 0.1`, one distance, because the path gives the direction
part x = linear(count: 9, up: (0, 0, 1)) of { pair }                          # E-ARG: `up:` needs `along`
```
