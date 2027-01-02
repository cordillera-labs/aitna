---
title: Errors: solids and surfaces
summary: Parts that go into each other, flicker, float, vanish or fold, and cuts that do not cut.
heads:
codes: I-GAP I-HIDDEN I-SEAM I-SELF-CROSS W-SELF-CROSS W-LOFT-CROSS I-BEND-LONG I-SWEEP-MERGE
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
part bird = sphere(0.02) |> move((0, 0, 1))                          # W-FLOAT: nothing is near the part; `attach` it, or leave it if that is the design
part core = sphere(0.02)                                             # W-BURIED: it is inside `base`, and nobody can see it; move it out, or cut a window
part foot = cube((0.1, 0.1, 0.02)) |> move((0, 0, -0.06))            # I-LOOSE: the two touch, but nothing binds them; `attach` one if it must follow
part ear = cube((0.04, 0.1, 0.1)) |> move((0.22, 0, 0))              # I-HAND-PLACED: it meets `base` only at these sizes; use the `attach` line of the message
```

- **`I-GAP`**: a part touches nothing and stands close to another one. The line gives the gap. For a clearance, a seam or two parts
  that slide past each other that is correct. If the two must meet, use `attach`.
- **`I-HIDDEN`**: a part that an `attach` or a joint holds is inside a solid. For a mechanism in a closed housing that is correct.
- **`I-SEAM`**: two flat faces stand less than a hair apart. Use `attach`, so that they meet.
- **Parts that lie on each other**, such as rings on a post or a bottle on a table: let them touch. A gap shows. The `I-LOOSE` that a contact gives is advice, and you can leave it.
- **`I-HAND-PLACED`**: a part stands on another one because the numbers of its `move` fit. The message has an `attach` line for your
  program, tested: the part lands in the same place, and it follows when a size changes. If you leave it, each new size needs a new number.
- Copies that a `map` or an instance makes give one row of `I-LOOSE` for each two kinds of part, with the number of pairs.
- **A flat sheet on a face**, such as a `disc` that an `attach` lays on a plate, flickers too. Paint it on the face as a mark with a
  `finish`. The `W-ZFIGHT` row has the lines for your program.
- `W-OVERLAP` gives one row for each pair, with its depth. Start with the deepest.

## A part that is empty or open

```aitna wrong
part gone = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))               # W-EMPTY: the two solids do not meet, so nothing is left
part steel_part = material(metallic: 1)                               # E-SORT: a part is geometry; write `let` for a material or a number
part two = [cube(0.1), sphere(0.1)]                                  # E-SORT: a list is no geometry; write `group([…])`
part ring_line = circle(0.1) |> move((0, 0, 0.3))                    # W-PATH-PART: a line has no body; `sweep` a `disc` along it
part sign = quad(0.2, 0.1) |> move((0, 0, 0.3))                      # I-DOUBLE-SIDED: nobody sees it from behind; give it `|> thicken(0.002)`
```

## The surface goes through itself

- **`W-SELF-CROSS`**: after a cut, two faces or edges almost lie on each other. The part builds, but a 3-D printer can refuse it. Make the tool longer
  than the wall, or move it by a small distance.
- **`I-SELF-CROSS`**: the same, but too small to see. You can leave it.
- **`W-LOFT-CROSS`**: the sections of a `loft` are too near each other or turn too much. Put them at equal distances, or take one out.
- **`I-BEND-LONG`**: a solid is longer than the path of its `bend`, so its ends go on straight. That is right for a bow with straight ends. For an end at the end of the path, make the solid `length(path)` long.
- **`I-SWEEP-MERGE`**: the route of a `sweep` crosses itself, and the parts became one solid. Leave it if you want that. If not, move the
  turns away from each other, or make the section smaller.
- A `sweep` whose section is wider than the bend stops the build. Its message has the radius of the bend. A sharp corner with a leg that is too
  short for its miter stops it too: write `corner: pivot` or `corner: fillet(r)`.

## A `bevel` or a `round` that does not do its work

```aitna wrong
part cut = quad(0.1, 0.1) |> bevel(0.01) |> extrude(0.01) |> move((0, 0, 0.3))    # W-BEVEL-FLAT: use `round` on a flat shape, or `bevel` after `extrude`
```

- `W-CUT-NARROW`, `W-CUT-WIDE` and `W-CUT-MISS`: the cut is narrower than you wrote, folds the face, or misses an edge. See
  [A cut that does not fit](a-cut-that-does-not-fit.md).

## A wood whose lines run across it

- `W-GRAIN-ACROSS`: a leg, a post or a rail has its grain across. The message has the line to write. See
  [The grain runs across a board](grain-across.md).

## Simpler ways

These are advice. The part is correct.

```aitna wrong
part tray = box((-0.1, -0.1, 0.3), (0.1, 0.1, 0.4)) ∖ box((-0.09, -0.09, 0.31), (0.09, 0.09, 0.39))   # I-HOLLOW: `box(…) |> shell(0.01)` gives an equal wall
part washer = cyl(0.05, 0.004) ∖ cyl(0.03, 0.004) |> move((0, 0, 0.3))        # I-PLANAR-CSG: `annulus(0.03, 0.05) |> extrude(0.004)` is a flat ring
part halo = disc(0.02) |> move((0.1, 0, 0)) |> revolve(tau) |> move((0, 0, 0.3))   # I-REVOLVE-BAND: a flat disc makes a flat band; for a ring, stand it up with `|> rotx(90°)`
```

See also: [Do the parts hit each other?](../motion/check-the-motion.md), [Cut one solid with another](../combine/cut.md).
