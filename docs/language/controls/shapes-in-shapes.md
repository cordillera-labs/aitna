---
title: A component with its own knobs
summary: Use one `shape` inside another, and give each copy its own values and materials.
heads: 
also: component, instance, sub-assembly, prefab, class, nested, block, collection instance, module
---
# A component with its own knobs

A `shape` is also a component. Another shape can use it many times, with other values each time.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

drawer_unit = shape {
  param wide: distance in 0.2..0.8 = 0.4
  param drawers: count in 1..6 = 3
  let tall: distance = 0.16
  part body = box((0, 0, 0), (wide, 0.3, tall * drawers + 0.02))
  part fronts = linear(count: drawers, offset: (0, 0, tall)) of { box((0.012, 0.3, 0.018), (wide - 0.012, 0.316, tall + 0.004)) }
  finish body with: grey
  finish fronts with: orange
}

kitchen = shape {
  part narrow = drawer_unit(wide: 0.3, drawers: 4)
  part broad = drawer_unit(wide: 0.7, drawers: 2) |> move((0.31, 0, 0))
  part low = drawer_unit(wide: 0.4, drawers: 1) |> move((1.02, 0, 0))
  finish low.fronts with: material(base_colour: (0.03, 0.12, 0.2), roughness: 0.3)
}
```

![Three units of orange drawers side by side: a tall one, a wide one, and a low one with a blue front](../images/controls-shapes-in-shapes.webp)

## Rules

- **`drawer_unit(wide: 0.3, drawers: 4)`** makes one. The names are the `param` names of the unit. Those that you leave out keep their value.
- The unit brings its own materials, joints and motion.
- `finish low.fronts with: …` paints one part of one unit.
- **Which shape is built?** The last one in the file. Put the parts first and the whole at the end.
- To stand one unit on another one, give it an `anchor`: see [A machine that you use again](../motion/machine-with-ports.md).

See also: [A function](functions.md), [A choice with a name](choose-by-name.md).

## Mistakes

```aitna wrong
part bad = drawer_unit(drawers: 9)  # E-CONSTR: the `param` allows 1 to 6
part bad = drawer_unit(height: 1)  # E-NAME: the unit has no such `param`
```
