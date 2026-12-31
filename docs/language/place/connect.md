---
title: Struts between places
summary: Join two rings or rows of places with bars: trusses, towers, cages.
heads: connect strut
also: truss, lattice, scaffold, frame, beam, cage, space frame, bars between points
---
# Struts between places

`connect` puts a bar between the places of two rings or rows, one bar for each pair.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

strut_tower = shape {
  let low: FrameSet = ring(count: 6, radius: 0.1)
  let high: FrameSet = ring(count: 6, radius: 0.06, at: (0, 0, 0.18), start: 30°)
  let legs: Solid = weld(connect(low, high) with strut(cyl, 0.008))
  let base: Solid = sweep(disc(0.006)) along (circle(0.1))
  let crown: Solid = sweep(disc(0.006)) along (circle(0.06)) |> move((0, 0, 0.18))
  part tower = weld([legs, base, crown])
  finish tower with: orange
}
```

![An orange tower: a large ring below, a small ring above, and six slanted bars between them](../images/place-connect.webp)

<!-- signature connect -->
`connect(a, b) with strut(box, 0.1)`.
<!-- end -->
<!-- signature strut -->
`strut(box, 0.1)`. Names: `thickness:`.
<!-- end -->

## Rules

- **The first place of one goes to the first place of the other.** Give both the same
  `count:`; a place with no partner gets no bar.
- Turn one ring with `start:` to make the bars slant.
- `strut(cyl, 0.008)` is a round bar, and `strut(box, 0.008)` a square one. The number is its thickness.
- `connect` takes places, not solids. Draw the rings too if you want to see them.
- `weld` makes one body from the bars and the rings.

See also: [Rings](rings.md), [Sweep](../shapes/sweep.md).

## Mistakes

```aitna wrong
part bad = connect(low, high) with cyl(0.01, 0.1)         # E-ARG: `strut(cyl, 0.01)`
part bad = connect([low, high]) with strut(cyl, 0.01)    # E-ARG: two arguments, `connect(low, high)`
```
