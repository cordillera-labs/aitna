---
title: The commands
summary: Check a program, review the built form, measure it, and export it.
heads:
picture: none
also: command line, CLI, terminal, run, build, compile, lint, validate, render, test, json, coding agent, exit code, measure, size, dimensions, bounding box, position, coordinates, distance, clearance, where is it
---
# The commands

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

shelf = shape {
  param boards: count in 2..6 = 3
  part side_walls = linear(count: 2, offset: (0.78, 0, 0), at: (-0.39, 0, 0.5)) of { cube((0.02, 0.3, 1)) }
  part planks = linear(count: boards, offset: (0, 0, 0.8 / (boards - 1)), at: (0, 0, 0.1)) of { cube((0.758, 0.3, 0.02)) }
  finish all with: grey
}
```

| command | what it does | when |
|---|---|---|
| `aitna check shelf.aitna` | reads the text: names, arguments, sorts, ranges. Very fast | after each change |
| `aitna review --tier=animation shelf.aitna` | builds the form and plays the joints: parts that go into each other, float or flicker | when `check` is clean |
| `aitna measure shelf.aitna` | prints where each part is: its box in the world, what moves it, and where each `attach` put it | when you ask "where did that land?" |
| `aitna export glb shelf.aitna -o shelf.glb` | writes the file for a game, a web page or Blender | when the review is clean |

## Rules

- **`check` cannot see the form.** A program can be correct and still have a part in the wrong place. Run the review, and then look at a picture.
- `check` ends with 1 when there is an error. A warning does not stop it.
- **For a program that reads the answer, add `--json`.** `aitna check --json` gives one line for each file, and it always ends with 0: read the `diags`.
- The review always writes JSON. The list `advisories` has a `code`, the `parts` and a message with the repair. An empty list is a clean model.
- **`aitna measure` answers in metres, in the frame of the world.** `--part planks` prints one part only, and `--part arm.tip` a part of an instance.
- `aitna measure --from flag --to arm` prints how far two parts are from each other and the two nearest points, or how deep they are in
  each other.
- `aitna measure --params '{"lift": 0.2}'` measures at a pose. It also takes the value of a joint: `"t"`, or `"arm.t"` in an instance.
- The boxes of `measure` come from the mesh, so a round part is a little smaller there than its exact shape. The place of a seat is exact.
- `--params '{"boards": 5}'` gives other values to the knobs, in the review, in `measure` and in the export.
- `aitna check --styles` adds advice about names and clear writing.
- `aitna --version` prints the version, and `aitna --help` all commands. `aitna review --help` explains one command, with its options and examples.

**You got a code that you do not know?** Search the pages of `errors/`: `grep -rl "W-OVERLAP" docs/language/errors`.

The editor in the browser does all of this while you write. See the README for its address.

See also: [Your first shape](first-shape.md), [The GLB file](../export/glb.md), [One design, many variants](../export/variants.md).

## Mistakes

```aitna wrong
param boards_two: count in 2..6 = 9         # E-CONSTR: the same message comes for `--params '{"boards": 9}'`
```
