# A param that picks a named thing

**Status:** RATIFIED 2026-12-30 (Alex: "yes to both, start size sliders and build named choices"). The eval is
done. Not built.

## 1. The gap

A param is a number, a bool or an angle. A design with four wheel styles numbers them, and tests the number:
`map(count: when_is(wheel_style, 1)) of { … }` (`night_runner.aitna`). The number has no meaning for a reader,
and the editor can show only a number.

## 2. The proposal

    param inlay: Material in <fresh, aged, maple> = aged
    param handle: Solid in <knob, lever, ring> = knob
    param dorsal: Shape in <twin_cannon, railgun, missile_box> = twin_cannon

- The kind is a sort. The choice set lists values of that sort. The default is one of them.
- The meaning is substitution: a build with the option `v` is the program in which the param is `v`. So there
  is no new value, and no `animate`. An operation on a pick is legal exactly when it is legal on the option
  (`tint * 0.5` for a `Vec3`): a special rule would break "a name does not change the result".
- The grammar accepts this today (`kind_name ::= IDENT | SORT`, the choice set takes expressions). The checker
  refuses the kind ("unknown kind"). There is no new syntax.
- The name of an option is its name in the program. For a call, it is the text of the call.
- A `Shape` option can be an assembly with ports and joints. Each option must have the ports that the program
  uses. The checker checks each option, not only the default.
- The editor shows a material or a colour as a coloured square, and a shape as a small picture.
- The review builds each option once for each such param, and pairs only on request.

## 3. The eval (round r58, 8 cold authors, one shot, half Haiku and half Sonnet)

| test | result |
|---|---|
| **Use** (4): a cabinet and a gunboat, two picks each | 4 of 4 used it correctly; with each pick replaced by each of its three options, 12 of 12 programs pass the checker |
| **Guess** (4), with no description of the feature | 1 wrote exactly `param x: Material in <…>`, 3 wrote `param x: choice in <names>` |

Of the three with `choice`, one used the pick directly as the thing, and two invented a table (`pick(p) of {…}`,
`choose(p, name: value)`). So `choice in <names>` needs a hint that gives the sort form.
No author numbered the options.

## 4. Open

- How a GLB carries the picks: one build for each file (today), or `KHR_materials_variants` for materials.
