---
title: A size that moves
summary: A part gets longer, thicker or another form while the clip plays, such as a muscle, a piston or a growing blade.
heads:
codes: E-ANIM-TARGET W-ANIM-GEOM
also: morph target, shape key, blend shape, grow, extend, telescope, stretch, inflate, breathe, muscle, flex, bulge, animate size, animate length, resize
---
# A size that moves

Put a moving `param` into a size. The part then changes its form in the clip, and a GLB has this motion as morph targets.

```aitna
let blue: Material = material(base_colour: (0.03, 0.3, 0.75), roughness: 0.3)
let red: Material = material(base_colour: (0.6, 0.05, 0.03), roughness: 0.5)
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

rig = shape {
  param grow: ratio in 0..1 = 0
  let long: distance = 0.04 + 0.1 * grow
  let fat: Scalar = 1 + 0.6 * grow

  part handle = cyl(0.014, 0.08) |> move((-0.06, 0, 0.04))
  part blade = cyl(0.008, long) |> move((-0.06, 0, 0.0805 + long / 2))        # it gets longer

  part belly = loft([disc(0.01), disc(0.022 * fat) |> move((0, 0, 0.12)), disc(0.01) |> move((0, 0, 0.24))])
    |> move((0.06, 0, 0))                                                     # it gets thicker in the middle

  finish handle with: grey
  finish blade with: blue
  finish belly with: red
  animate grow pingpong period: 2.5
}
```

![Animation: a blue blade grows out of a grey handle, and a red muscle beside it gets thicker](../images/motion-moving-size.webp)

## Rules

- **These sizes can move**: the sizes of a primitive (`cube`, `cyl`, `sphere` and so on), of a flat shape, of an `extrude` and of a `loft`.
- **A count can not move**, because the part then has other triangles.
- **A piece in a `∪`, `∖`, `∩`, a `weld` or a `sweep` can not move or change its size.** Move the whole part, or make the piece a part of its own.
- A part grows from its center. To keep one end in its place, move the part by half of its length, as `blade` does.
- To move a joint and a size together, let one `param` drive both: `-> s = grow`.
- For a large bend, use a [joint](joint-on-a-joint.md). A morph target moves each point on a straight line.
- **`E-ANIM-TARGET`**: the export measures the clip against the exact form, and it stops when a GLB cannot show the motion. The message says why. `--target three` permits more morph targets, and `--force` writes the file with the difference.
- **`W-ANIM-GEOM`**: the same message as a warning, from the live view of the editor, or a `param` that moves nothing in the file. It also
  names a decal that stretches with its face. `--decals layers` keeps a decal whole on a flat face, but not on a round wall.

See also: [Start and time a motion](animate.md), [Clips](../export/clips.md).

## Mistakes

```aitna wrong
part bad = cube(0.1) ∖ cyl(0.01 + 0.01 * grow, 0.2)      # E-ANIM: a cut can not change its size in a clip
part bad = prism(3 + floor(3 * grow), 0.05, 0.1)          # E-ANIM: a number of sides is a count
```
