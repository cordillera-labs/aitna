---
title: Move a joint of a ready-made part
summary: Write an arm one time, use it two times, and move each copy by its own name: `animate left.swing`.
heads:
picture: none
also: instance, sub-shape, prefab, nested rig, component, address a joint, robot arm, copies, namespace
---
# Move a joint of a ready-made part

An `arm` is a shape with its own joints. A machine has two of them. `left.swing` is the joint `swing` of the shape in the part `left`.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

arm = shape {
  part post = cyl(0.03, 0.17) |> move((0, 0, 0.115))
  part beam = box((-0.02, -0.02, 0.2), (0.02, 0.3, 0.23))
  joint swing = hinge beam to: (axis(segment((0, 0, 0.23), (0, 0, 0.2)))) -> a: angle in -90°..90° rest: 0
  finish post with: grey
  finish beam with: orange
}

machine = shape {
  part table = box((-0.6, -0.1, 0), (0.6, 0.1, 0.03))
  part left = arm() |> move((-0.4, 0, 0))
  part right = arm() |> move((0.45, 0, 0))
  finish table with: grey

  clip left_in = { animate left.swing over 0..90° once period: 1 }
  sequence cycle = [
    left_in,
    { animate left.swing over 90°..0 once period: 1 },
    { animate right.swing over 0..-90° once period: 1 },
  ]

  rangeset load = [left.swing, right.swing = 0]
  rangeset unload = [right.swing, left.swing = 0]
}
```

## Rules

- `PART.JOINT` stands in `animate`, in the lines of a `clip` or a `sequence`, and in a `rangeset`. For a shape inside a shape, write each part: `cranes.unit.swing`.
- **Write the name of the joint** and not the name of its movement: `left.swing`, not `left.a`.
- **An array is each copy.** With `part arms = map(count: 3) of { … }`, `animate arms.swing` moves the joint of all three. To move one alone, make it a part of its own.
- **A joint that follows a `param` of its shape cannot move from here.** Give that param in the call, `part left = arm(bend: q)`, and move `q`.
- If the shape has its own `animate swing`, a line `animate left.swing` outside the clips replaces it for `left`. A `clip` of the shape stays, with the name `left__NAME`.

See also: [Start and time a motion](animate.md), [One motion after the other](../export/sequences.md), [Joints that never move together](rangeset.md).

## Mistakes

```aitna wrong
animate left.a once period: 1                    # E-NAME: write the joint, `left.swing`
animate top.swing once period: 1                 # E-NAME: no part has the name `top`
rangeset bad = [left.swing over 0..120°]         # E-ARG: `swing` stops at 90°
rangeset bad = [left]                            # E-NAME: name a joint of it
```
