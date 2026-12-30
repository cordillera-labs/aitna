---
title: A crate that breaks
summary: A painted crate with oak inside, and one line that breaks it into pieces that a game engine can drop.
heads:
also: break, breakable, destructible, destruction, shatter, smash, debris, pieces, rigid body, physics, mass, collision, Godot, game asset, cell fracture, RigidBody3D
---
# A crate that breaks

`break` says how a part breaks. The crate stays whole in the model, and the export writes its pieces too. The paint stays
on the old faces, and each new face shows the oak.

```aitna
let trunk: Frame = frame(origin: (0.08, 0.35, -0.3), normal: (1, 0.06, 0.03))
let wander: Texture = 1.6 * remap(pattern(noise, pitch: 0.12, stretch: 5, frame: trunk), -1, 1)
let year: Texture = smoothstep(pattern(rings, pitch: 0.017, frame: trunk, phase: wander), 0.3, 0.95)
let oak: Material = material(base_colour: mix((0.6, 0.39, 0.2), (0.33, 0.18, 0.075), mask: 0.8 * year),
  roughness: 0.6, density: 700)
let paint: Material = material(base_colour: (0.035, 0.16, 0.085), roughness: 0.45)

crate = shape {
  param pieces: count in 6..60 = 30
  param pattern_no: index in 0..50 = 4

  part boards = cube(0.55) |> shell(0.025)
  part rims = mirror(axis: z) of { (quad(0.63) ∖ quad(0.6)) |> extrude(0.07) |> move((0, 0, 0.235)) }

  finish all with: paint inside: oak
  break all with: fracture(count: pieces, seed: pattern_no)
}
```

![A green crate in pieces that move apart. Each broken edge shows the grain of the oak](../images/together-a-crate-that-breaks.webp)

## Why it works

- **`inside:` says what fills the part.** The paint covers it. So a new face is oak, and the oak gives the weight: see
  `density:` on [Material](../materials/material.md).
- **One `break` has one set of cracks.** `all`, or a list such as `break [boards, rims] with: …`, breaks the parts together.
  A piece is all that lies in one cell, with the materials and the weight of each part in it.
- **The pieces fit.** `gap:` is 0, so they fill the crate, and their weights add up to its weight.

## In a game

`aitna export glb crate.aitna` writes two files. `crate.glb` is the whole crate. `crate.pieces.glb` has a node for each piece,
at its centre of mass and at its place in the crate.

- **Godot** reads each piece as a `RigidBody3D` with its mass, its inertia and a convex collision shape. Show the whole
  crate, and when it breaks, put the scene of the pieces in its place.
- **Another engine** finds the mass in kg in `extras.mass` of the node.

`aitna review --json` lists the pieces under `breaks`, with no export.

## Change it

- `pattern_no` gives other cracks, and `pieces` more of them.
- `fracture(nx: 4, ny: 1, nz: 6)` cuts straight blocks, as for masonry.

## Where it stops

- **`count:` is the number of cells.** A cell in the hollow of the crate has no wood in it, so it gives no piece.
- The collision shape of a piece is convex, so it fills the corner of an angled piece.
- Parts that a joint moves against each other cannot be in one `break`. Write one for each.
- A part that does not break is in the whole model only.

## Mistakes

```aitna wrong
break oak with: fracture(count: 8)                         # E-ARG: name a part, not a material
break all with: fracture(boards, count: 8)                 # E-ARG: the `break` names the parts already
breakable boards                                           # E-PARSE: write `break boards with: fracture(count: 8)`
```
