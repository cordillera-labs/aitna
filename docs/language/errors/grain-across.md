---
title: The grain runs across a board
summary: What to do when the review says that the lines of a wood run across the long side of a leg, a post or a rail.
heads:
also: wood grain wrong direction, crossed grain, end grain on the front, grain sideways, table leg, post, rail, plank turned with rotz, W-GRAIN-ACROSS
---
# The grain runs across a board

No board is cut with the grain across it, because it breaks. The review finds such a part: `W-GRAIN-ACROSS`.

```aitna
import std "materials" as mat

two_posts = shape {
  let post: Solid = cube((0.07, 0.05, 0.4)) |> bevel(0.004) |> move((0, 0, 0.2))
  part base = cube((0.42, 0.16, 0.03)) |> bevel(0.004) |> move((0, 0, -0.0151))
  part wrong = post |> move((0.11, 0, 0))    # wrong on purpose  # aitna-ignore: W-GRAIN-ACROSS
  part right = post |> move((-0.1, 0, 0))
  finish base with: mat.walnut
  finish wrong with: mat.walnut
  finish right with: mat.walnut(mat.along_z)
}
```

![Two walnut posts on a board. The lines run across the one on the left, and up the one on the right](../images/errors-grain-across.webp)

## Why it works

- **A wood has a trunk, and its lines go along the trunk.** `mat.walnut` has the trunk along X. The post stands, so it needs
  `mat.walnut(mat.along_z)`. The message has the line for your part.
- **A turn of a solid does not turn the grain.** `plank |> rotz(90°)` turns the board, and the pattern stays in the part. Name the trunk of the finished
  board, as for `right`.
- **A copy carries its grain.** The spokes of a `radial` or a `ring`, and a component such as `plank(…)`, need no trunk of their own.

## Change it

- One finish for boards in many directions: draw one plank as a `shape`, and turn that. See
  [one look for many boards](../together/boards-with-one-look.md).
- A wood of your own: make the trunk a parameter of the function, as `wood(upright, …)` in [Wood](../materials/wood.md).
- The grain is across on purpose, as in the border of a veneer: write `# aitna-ignore: W-GRAIN-ACROSS` on the line of the part or of its `finish`.

## Where it stops

- It speaks for a piece at least 4 times longer than wide. Look at a shorter one yourself, such as a door.
- `aitna check` does not know the size of a part, so only `aitna review` and the editor say it.
- It reads the wood of a whole part, and not one on a face. The pieces of a `fracture` come from one block, so they get no row.

## Mistakes

```aitna wrong
finish right with: mat.oak                       # W-GRAIN-ACROSS: the post stands, so write `mat.oak(mat.along_z)`
finish right with: mat.oak(mat.along_y)         # W-GRAIN-ACROSS: Y is the short side of the post; Z is up
```
