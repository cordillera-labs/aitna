---
title: A cut that does not fit
summary: What to do when the review says that a `bevel` or a `round` is too wide for its face, folds it, or misses an edge.
heads:
also: chamfer too large, fillet fails, clamp overlap, bevel limit, radius too big, black triangle, dent, W-CUT-NARROW, W-CUT-WIDE, W-CUT-MISS
---
# A cut that does not fit

A `bevel` or a `round` goes into the face on each side of its edge. The review tells you when a face has no room for it.

```aitna
let iron: Material = material(base_colour: (0.12, 0.16, 0.2), metallic: 0.6, roughness: 0.45)
let brass: Material = material(base_colour: (0.8, 0.55, 0.2), metallic: 1, roughness: 0.3)

lever = shape {
  # the hub and the bar each get their cut, and the union comes after that
  let hub: Solid = cyl(0.1, 0.2) |> round(0.014)
  let bar: Solid = cube((0.5, 0.05, 0.12)) |> round(0.014) |> move((0.25, 0, 0))
  let block: Solid = cube((0.12, 0.16, 0.18))
  part arm = (hub ∪ bar) ∖ cyl(0.05, 1)
  # the plate is 0.04 thick, so the cut has at most 0.02
  part plate = cube((0.9, 0.42, 0.04)) |> bevel(0.014) |> move((0.25, 0, -0.12))
  part grip = block |> round(0.02) |> move((0.56, 0, 0))
  finish arm with: iron
  finish plate with: iron
  finish grip with: brass
}
```

![A lever with a round hub, a bar with soft edges and a brass grip, on a plate with a chamfer](../images/errors-a-cut-that-does-not-fit.webp)

## Why it works

- **A cut takes its width from both sides of a thin face.** So a plate has room for half of its thickness. The kernel builds a wider cut
  as wide as it can, for all edges of the call, and `W-CUT-NARROW` gives that width.
- **A cut goes round a hub and its bar.** It moves the outline of the whole round wall. A cut of SOME edges can end in the middle of
  that wall, at an edge that stays sharp. It has its whole width there too, and a flat face ends it.
- **A seam is cut over its whole length.** Where two round bodies meet, the seam between them can get flatter than 40° on its way. The
  cut goes on round it. A seam that is flatter than 40° everywhere gets no cut.
- **One call cuts edges that meet.** The first of two calls makes the other edge shorter, so the second call does not find it.

## Change it

- A thicker plate, or a smaller cut: the message has the largest width that fits.
- Other widths for other edges: `bevel(SELECTOR, radius: 0.01)` cuts only the edges that you name.
- A soft corner between the hub and the bar: `weld([hub, bar], fillet: 0.02)`.

## Where it stops

- When the message says that the kernel causes the limit, the shape can have room. This occurs where one round wall goes all the way
  round the end of a face, as between two posts of different heights that touch. A `round` or a `bevel` with no selector has its whole
  width there when the posts are upright and their tops are flat. A selector or a post that leans can still be narrow. `W-CUT-WIDE` says
  that the cut folds a face at such a place. Cut the solids first, as above.

## Mistakes

```aitna wrong
part plate = cube((0.9, 0.42, 0.04)) |> bevel(0.03)   # W-CUT-NARROW: the plate is 0.04 thick, so 0.02 is the limit
part foot = (cube((0.0742, 0.0722, 0.0513)) ∪ (sphere(0.0732) |> move((0.0125, -0.0572, 0.0299)))) |> bevel(0.0102)   # W-CUT-WIDE: cut the block, and then join the ball
part arm = (cube((0.3, 0.3, 0.2)) ∖ cyl(0.13, 1)) |> bevel(0.015)   # W-CUT-NARROW: the wall beside the hole is 0.02, and the two cuts take 0.03
part grip = block |> bevel((∂ (planar(normal: (0, 0, 1)) on block)) ∩ (∂ (planar(normal: (0, -1, 0)) on block)), radius: 0.02) |> round((∂ (planar(normal: (1, 0, 0)) on block)) ∩ (∂ (planar(normal: (0, -1, 0)) on block)), radius: 0.01)   # W-CUT-MISS: the first cut made the second edge shorter; cut both with one call
```
