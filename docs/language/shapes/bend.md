---
title: Bend a solid
summary: Bend a straight solid along a path: a chair bow, a glulam beam, a bent rod. The grain of the wood bends with it.
heads: bend
also: steam-bent wood, laminated beam, glulam, bentwood, curve deform, bend modifier, bend along curve, follow path, arch, bow, hoop, rod, grain along a curve, sheet metal bend
---
# Bend a solid

`bend` takes a straight solid and bends it along a path, as a workshop bends a strip of wood. Its length does not change, and the grain follows the curve.

```aitna
import std "materials" as mat

bent_wood = shape {
  let bow: Path = arc((0, 0, 0), 0.12, 10°, 170°)
  part bent = cube((length(bow), 0.02, 0.03)) |> round(0.003) |> bend(along: bow)
  part sawn = sweep(quad(0.02, 0.03)) along bow |> move((0, -0.09, 0))
  part strip = (cube((0.3, 0.03, 0.008)) ∖ (cyl(0.006, 1) |> move((0.12, 0, 0)))) |> bend(along: arc((0, 0, 0), 0.08, 30°, 150°)) |> move((0, -0.16, 0))
  finish [bent, sawn] with: mat.oak
  finish strip with: mat.walnut
}
```

![Two oak arches, one with the grain along the curve and one with the grain straight through, and a walnut strip with straight ends and a hole](../images/shapes-bend.webp)

The first arch is bent: the grain goes round with it. The second one is a `sweep`, as a piece that is sawn from a plank: the grain goes straight through. The strip is longer than its arc, so its ends stay straight.

<!-- signature bend -->
`s |> bend(along: p)`. Names: `along:` `up:`.
<!-- end -->

## Rules

- **Make the solid along X.** Its X goes along the path, and `x = 0` lies at the middle of the path. The line `y = z = 0` lies on the path.
- **Its Z points up** on a flat path. `up: (0, 0, 1)` states the direction, as in a [sweep](sweep.md).
- **Cut first, then bend.** Holes, tapers and bevels are easy on a straight solid, and they bend with it.
  A cut after the bend, such as a flat planed on a bow, shows the grain of the bent wood too.
- **A bend does not stretch.** `cube((length(bow), …))` ends where the path ends. A shorter solid covers the middle, and a longer one goes on straight. The note `I-BEND-LONG` then gives the two lengths.
- **The path must be wider than the solid is thick.** At the inner side a solid gets shorter. Past the centre of the turn it folds, and that is an error.
- **Each solid pattern bends,** also stone and paint. A plain `|> move` leaves a pattern where it is, and a bend takes it along.

See also: [The length of a path](length-of-a-path.md), [Sweep](sweep.md), [Wood](../materials/wood.md).

## Mistakes

```aitna wrong
part bad = cube((0.2, 0.02, 0.02)) |> bend(bow)                                        # E-ARG: name the path, `along: bow`
part bad = disc(0.1) |> bend(along: bow)                                                # E-SORT: a flat shape; `extrude` it first
part bad = cube((0.2, 0.3, 0.02)) |> bend(along: bow)                                   # E-ARG: the solid reaches the centre of the turn and folds
part bad = cube((0.2, 0.02, 0.02)) |> bend(along: polyline([(0, 0, 0), (0.1, 0, 0), (0.1, 0.1, 0)]))   # E-ARG: a corner; use `elbow` or `catmull`
```
