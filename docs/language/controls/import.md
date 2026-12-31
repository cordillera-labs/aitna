---
title: Import your own file
summary: Keep materials, functions and shapes in a file of their own, and use them in each program with one `import` line.
heads:
also: import, library, module, include, link, append, asset library, shared parts, reuse, split a file, kit of parts, more files, namespace
---
# Import your own file

A file with no main shape is a library. This one, `fittings.aitna`, has two materials, a function and a shape:

```aitna file fittings.aitna
let steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.3)
let rubber: Material = material(base_colour: (0.02, 0.02, 0.022), roughness: 0.8)

fn pull(wide: distance = 0.12): Solid = box((-wide / 2, 0.02, -0.006), (wide / 2, 0.03, 0.006))
  ∪ box((-wide / 2, 0, -0.006), (-wide / 2 + 0.01, 0.025, 0.006)) ∪ box((wide / 2 - 0.01, 0, -0.006), (wide / 2, 0.025, 0.006))

caster = shape {
  param size: distance in 0.03..0.1 = 0.06
  part plate = cube((0.05, 0.05, 0.006)) |> move((0, 0, -0.003))
  part fork = box((-0.018, -0.012, -0.006 - 0.6 * size), (-0.013, 0.012, -0.006)) ∪ box((0.013, -0.012, -0.006 - 0.6 * size), (0.018, 0.012, -0.006))
  part wheel = cyl(size / 2, 0.022) |> bevel(0.003) |> roty(90°) |> move((0, 0, -0.01 - size / 2))
  finish plate with: steel
  finish fork with: steel
  finish wheel with: rubber
}
```

A program in the same folder imports it, and gives it a short name with `as`:

```aitna
import "fittings" as fit

trolley = shape {
  part body = box((-0.2, -0.13, 0), (0.2, 0.13, 0.22)) |> bevel(0.004)
  part drawers = linear(count: 2, offset: (0, 0, 0.105), at: (0, 0.133, 0.0575)) of { cube((0.37, 0.006, 0.095)) |> bevel(0.0015) }
  part pulls = linear(count: 2, offset: (0, 0, 0.105), at: (0, 0.136, 0.0575)) of { fit.pull(0.14) }
  part casters = grid(rows: 2, cols: 2, gap: (0.32, 0.18)) of { fit.caster(size: 0.07) }
  finish body with: material(base_colour: (0.7, 0.05, 0.03), roughness: 0.4)
  finish drawers with: material(base_colour: (0.75, 0.74, 0.7), roughness: 0.4)
  finish pulls with: fit.steel
}
```

![A red trolley with two cream drawers, steel handles and four black wheels in steel forks](../images/controls-import.webp)

## Rules

- **`import "fittings" as fit`** stands at the top of the file. Do not write `.aitna`.
- **Write the short name and a dot before each thing**: `fit.steel`, `fit.pull(0.14)`, `fit.caster(size: 0.07)`.
- You can use each `let`, `fn` and `shape` that stands at the top level of the file. A `let` in a shape stays private.
- The path starts at the folder of the file that has the `import`: `import "lib/fittings" as fit`.
- In the editor, each saved design is a file: another design can import it by its name.
- A change in the library changes each program that imports it.
- **An import does not pass on.** If `fittings` imports `screws`, your program cannot write `fit.screws`: import `screws` too.
- Two files cannot import each other. Put the common part in a third file.
- A shape of a library brings its materials and its joints: see [Shapes in shapes](shapes-in-shapes.md).

See also: [A function](functions.md), [Choose by name](choose-by-name.md).

## Mistakes

```aitna wrong
part bad = pull(0.14)                    # E-NAME: write `fit.pull(0.14)`
finish body with: fit.chrome             # E-NAME: the message gives the names in the file
```

```aitna wrong E-IMPORT
import "fitings" as fit                  # no such file: the name is `fittings`

box_with_pull = shape {
  part body = cube(0.2)
}
```
