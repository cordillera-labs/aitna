---
title: An inlay that breaks
summary: Two woods in one board, broken by one set of cracks, with the grain and the layers correct on each broken face.
heads: fracture
also: inlay, groove, inset line, flush, channel, stringing, shatter, shattered, cell fracture, voronoi, broken, cracked, destruction, debris, marquetry, intarsia, inlaid wood, pieces, shards, dice
---
# An inlay that breaks

A star of maple lies in a pocket in a walnut board. The board is broken, and each crack goes through both
woods. On the broken faces you see the depth of the inlay and the grain inside the wood.

```aitna
let trunk: Frame = frame(origin: (0, 0.05, -0.12), normal: (1, 0.06, 0.02))
let wander: Texture = 1.6 * remap(pattern(noise, pitch: 0.09, stretch: 5, frame: trunk), -1, 1)
let year: Texture = smoothstep(pattern(rings, pitch: 0.011, frame: trunk, phase: wander), 0.3, 0.95)
let fibre: Texture = smoothstep(pattern(noise, pitch: 0.0014, stretch: 30, frame: trunk), 0.42, 0.66)
fn wood(early: Vec3, late: Vec3): Material = material(roughness: 0.4 + 0.2 * fibre,
  base_colour: mix(early, late, mask: 0.8 * year) * (1 - 0.4 * fibre))

broken_inlay = shape {
  param pieces: count in 4..30 = 9
  param crack: distance in 0.0005..0.03 = 0.01
  param pattern_no: index in 0..50 = 7

  let blank: Solid = cube((0.42, 0.27, 0.04))
  let star: Solid = (quad(0.14) ∪ (quad(0.14) |> rotz(0.125◌))) |> extrude(0.1) |> move((0, 0, 0.004))

  # Break the blank first. Then cut the two woods from the same pieces.
  let shards: Solid = weld(blank |> fracture(dist: voronoi, count: pieces, gap: crack, seed: pattern_no))
  part board = shards ∖ star
  part inlay = shards ∩ star

  finish board with: wood((0.17, 0.075, 0.033), (0.05, 0.02, 0.01))      # walnut
  finish inlay with: wood((0.72, 0.48, 0.26), (0.5, 0.28, 0.12))        # maple
}
```

![A broken walnut board with a star of maple. The cracks go through both woods and show how deep the star is](../images/together-inlay-that-breaks.webp)

<!-- signature fracture -->
`s |> fracture(count: 8)`. Names: `dist:` `count:` `nx:` `ny:` `nz:` `gap:` `seed:`.
<!-- end -->

## Why it works

- **A part is a solid.** So `∖` leaves a pocket with a floor, and `∩` gives the piece that fills it exactly.
- **The grain is a function of the position** in one `trunk`. It does not know about the pocket or the cracks, so
  each new face shows the wood that was there: see [a pattern goes through the part](../materials/solid-patterns.md).
- **The cracks belong to the blank.** `fracture` makes its cells from the box of the solid that it breaks. If you
  break the board and the inlay one by one, their boxes are different, and the cracks do not meet.
- **`weld` makes one solid from the pieces.** `fracture` gives a group, and `∖` and `∩` need a solid. The pieces stay
  apart, because a gap is between them.

## Change it

- `pattern_no` gives other cracks, `pieces` more of them, and `crack` opens them.
- A third wood is one more cut of `shards`. Take a line out of the board, and fill it:

```aitna
let line: Solid = (quad(0.36, 0.21) ∖ quad(0.352, 0.202)) |> extrude(0.1) |> move((0, 0, 0.012))
part board = shards ∖ star ∖ line
part border = shards ∩ line
finish border with: wood((0.6, 0.36, 0.17), (0.35, 0.17, 0.07))
```

- `dist: grid, nx: 4, ny: 3, nz: 1` cuts straight blocks in place of the cracks.

## Where it stops

- **Give `gap:` a value above 0**, if you cut the pieces afterwards. With no gap the pieces touch, and the build can stop.
- The gap is a saw cut: it takes material away, and the pieces do not move apart. All pieces are one part, so you
  cannot move or paint one of them.
- **Some patterns do not build**: 1 `seed:` in 50 with 9 pieces, and 1 in 3 with 30. The export says "boolean operand b
  is not a closed oriented surface". This is a defect of the kernel (AF-389): take the next number.
- The cells are flat on each side. A splinter along the grain needs a cutter that you draw.

## Mistakes

```aitna wrong
part bad = (blank |> fracture(count: 8, gap: 0.004)) ∖ star            # E-SORT: put `weld(…)` round the fracture
part bad = blank |> fracture(8)                                        # E-ARG: each setting has a name, `count: 8`
part bad = blank |> fracture(dist: cracks, count: 8)                   # E-ARG: the words are `grid`, `voronoi`, `poisson`
```
