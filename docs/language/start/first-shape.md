---
title: Your first shape
summary: A complete small program, line by line, from an empty file to a GLB that moves.
heads:
also: getting started, tutorial, hello world, quickstart, beginner, introduction, basics, syntax, structure of a file
---
# Your first shape

An Aitna file says what a thing IS: its parts, how they join, how they move and what they are made of. The tools make the mesh.

```aitna
# Materials and functions stand at the top, outside the shape.
let enamel: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.3)
let steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.3)

waste_bin = shape {
  # 1. The knobs: what a user of the design can change.
  param tall: distance in 0.2..0.8 = 0.4
  param mouth: distance in 0.08..0.2 = 0.14

  # 2. The sizes that follow from them.
  let wall: distance = 0.004
  let hinge_y: distance = -mouth - 0.006

  # 3. The parts.
  part body = cyl(mouth, tall) ∖ (cyl(mouth - wall, tall) |> move((0, 0, wall))) |> move((0, 0, tall / 2))
  part lid = disc(mouth + 0.003) |> extrude(0.012) |> bevel(0.003) |> move((0, 0, tall + 0.0005))
  part bracket = box((-0.03, -mouth - 0.012, tall - 0.05), (0.03, -mouth + 0.0005, tall - 0.004)) ∖ cyl(mouth + 0.0005, 2)

  # 4. The motion.
  joint open = hinge lid to: (axis(segment((-0.03, hinge_y, tall), (0.03, hinge_y, tall)))) -> angle: angle in 0..1.7 rest: 0.9
  animate open pingpong period: 3 ease: sine.inOut

  # 5. The look.
  finish body with: enamel
  finish [lid, bracket] with: steel
}
```

![Animation: the steel lid of an orange waste bin opens and closes](../images/start-first-shape.webp)

## What the words mean

| word | what it makes |
|---|---|
| `name = shape { … }` | a thing. The last one in the file is the one that the tools build |
| `param` | a setting with a range: see [A knob](../controls/param.md) |
| `let` | a name for a value, for you only: see [Sizes that follow each other](../controls/derived-sizes.md) |
| `part` | a piece that you can see, paint and move |
| `joint` | a way in which a part can move: see [A lid or a door](../motion/hinge.md) |
| `animate` | plays it |
| `finish` | paints it: see [Finish](../materials/finish.md) |

## Rules

- **Draw each part where it belongs, with all joints at 0.** The lid is drawn closed. The joint opens it.
- **Make two parts when they have different materials, or when one of them moves.** If not, join them with `∪`.
- **Read a line with `|>` from left to right**: make a disc, raise it, bevel it, move it.
- Give each number that you use two times a name. Then one change is enough.
- One statement stands on each line. A comment starts with `#`.

Then run the three commands: `aitna check`, `aitna review` and `aitna export glb`. See [The commands](commands.md).

See also: [Units and directions](units-and-directions.md).

## Mistakes

```aitna wrong
part foot = cube(0.1);                             # E-PARSE: no `;` at the end of a line
part foot = cube(100)  // in millimetres           # E-PARSE: a comment starts with `#`
part foot = cube(0.1, 0.2)                         # E-ARG: one size, or three in `(…)`: `cube((0.1, 0.2, 0.1))`
part foot = cylinder(0.1, 0.2)                     # E-NAME: the word is `cyl`
```
