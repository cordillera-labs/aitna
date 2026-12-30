---
title: Errors: solids and surfaces
summary: Parts that go into each other, flicker, float, vanish or fold, and cuts that do not cut.
heads:
codes: I-SEAM I-SELF-CROSS W-SELF-CROSS W-CUT-WIDE W-CUT-MISS W-LOFT-CROSS
picture: none
also: z-fighting, flicker, intersecting, overlap, non-manifold, self-intersection, empty mesh, invisible, back-face culling, hollow, coplanar faces
---
# Errors: solids and surfaces

The build and `aitna review` give most of these codes, because they need the real form. `aitna check` reads only the text.
A line stands alone in the first program, and the text after `#` is the repair.

```aitna
bench_box = shape {
  part base = cube((0.4, 0.3, 0.1))
  part lid = cube((0.4, 0.3, 0.02)) |> move((0, 0, 0.0605))
}
```

## Two parts and their place

```aitna wrong
part peg = cyl(0.03, 0.2)                                            # W-OVERLAP: two parts fill the same space; cut a hole, `base ∖ cyl(0.031, 1)`
part strip = box((0.1, -0.15, 0), (0.2, 0.15, 0.05))                 # W-ZFIGHT: two faces lie in one plane and flicker; move one by 0.0005, or join them
part bird = sphere(0.02) |> move((0, 0, 1))                          # W-FLOAT: the part touches nothing; `attach` it, or leave it if that is the design
part core = sphere(0.02)                                             # I-HIDDEN: nobody can see it inside `base`; take it out, or cut a window
part foot = cube((0.1, 0.1, 0.02)) |> move((0, 0, -0.06))            # I-LOOSE: the two touch, but nothing binds them; `attach` one if it must follow
```

- **`I-SEAM`**: two flat faces stand less than a hair apart. Use `attach`, so that they meet.
- **Parts that lie on each other**, such as rings on a post or a bottle on a table: let them touch. A gap shows, and each part gets
  `W-FLOAT`. The `I-LOOSE` that a contact gives is advice, and you can leave it.
- One row of `W-OVERLAP` names all pairs, with the depth of each one. Start with the deepest.

## A part that is empty or open

```aitna wrong
part gone = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))               # W-EMPTY: the two solids do not meet, so nothing is left
part ring_line = circle(0.1) |> move((0, 0, 0.3))                    # W-PATH-PART: a line has no body; `sweep` a `disc` along it
part sign = quad(0.2, 0.1) |> move((0, 0, 0.3))                      # I-DOUBLE-SIDED: nobody sees it from behind; give it `|> thicken(0.002)`
```

## The surface goes through itself

- **`W-SELF-CROSS`**: after a cut, two faces or edges almost lie on each other. The part builds, but a 3-D printer can refuse it. Make the tool longer
  than the wall, or move it by a small distance.
- **`I-SELF-CROSS`**: the same, but too small to see. You can leave it.
- **`W-LOFT-CROSS`**: the sections of a `loft` are too near each other or turn too much. Put them at equal distances, or take one out.
- A `sweep` whose section is wider than the bend stops the build. Its message has the radius of the bend.

## A `bevel` or a `round` that does not do its work

```aitna wrong
part cut = quad(0.1, 0.1) |> bevel(0.01) |> extrude(0.01) |> move((0, 0, 0.3))    # W-BEVEL-FLAT: use `round` on a flat shape, or `bevel` after `extrude`
```

- **`W-CUT-WIDE`**: the cut is so wide that it runs into a hole of the same face. The message has the largest size that fits.
- **`W-CUT-MISS`**: the selector names edges that this solid does not have, because an earlier cut changed them. Select on the solid just before the
  cut: `s |> bevel(edges(s, …), …)`.
- A `bevel` that is much smaller than you wrote: a small edge is near it. Bevel first, and drill after.

## Simpler ways

These are advice. The part is correct.

```aitna wrong
part tray = box((-0.1, -0.1, 0.3), (0.1, 0.1, 0.4)) ∖ box((-0.09, -0.09, 0.31), (0.09, 0.09, 0.39))   # I-HOLLOW: `box(…) |> shell(0.01)` gives an equal wall
part washer = cyl(0.05, 0.004) ∖ cyl(0.03, 0.004) |> move((0, 0, 0.3))        # I-PLANAR-CSG: `annulus(0.03, 0.05) |> extrude(0.004)` is a flat ring
part halo = disc(0.02) |> move((0.1, 0, 0)) |> revolve(tau) |> move((0, 0, 0.3))   # I-REVOLVE-BAND: a flat disc makes a flat band; for a ring, stand it up with `|> rotx(90°)`
```

See also: [Do the parts hit each other?](../motion/check-the-motion.md), [Cut one solid with another](../combine/cut.md).
