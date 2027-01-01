---
title: One design, many variants
summary: Build one file many times with other values: sizes, counts, styles.
heads:
picture: none
also: batch export, configuration, presets, parameters from command line, override, product range, size chart, generate models, script, LOD, --params
---
# One design, many variants

Each `param` of the last shape can get a value from outside. The file does not change.

```aitna
let oak: Material = material(base_colour: (0.4, 0.22, 0.09), roughness: 0.5)
let walnut: Material = material(base_colour: (0.09, 0.035, 0.015), roughness: 0.4)

table = shape {
  param long: distance in 0.8..2.4 = 1.4
  param legs_in: distance in 0.03..0.2 = 0.08
  param rounded: distance in 0.005..0.2 = 0.03
  param timber: Material in <oak, walnut> = oak
  where legs_in < long / 4
  let wide: distance = 0.7
  part top = (quad(long, wide) |> round(rounded)) |> extrude(0.03) |> move((0, 0, 0.72))
  part legs = grid(rows: 2, cols: 2, gap: (long - 2 * legs_in, wide - 2 * legs_in), at: (0, 0, 0.3597)) of { cube((0.05, 0.05, 0.7194)) }
  finish all with: timber
}
```

```sh
aitna export glb table.aitna -o small.glb --params '{"long": 0.9}'
aitna export glb table.aitna -o long-walnut.glb --params '{"long": 2.2, "timber": "walnut"}'
```

## Rules

- **The values are JSON.** A length is in metres and an angle in radians. A named choice is a text: `"walnut"`.
- A `param` that you leave out keeps its value.
- **A value outside its range stops the export**, and so does a set that breaks a `where`. The message names the `param`. So a script cannot build a bad table.
- `aitna review --params '…'` tests a variant. Test the smallest one and the largest one: faults hide at the ends.
- **Give a good set a name in the program**, with a [`loadout`](../controls/loadouts.md). Then `--loadout small` takes its values, and `--loadout all` writes
  one file for each: `table.default.glb`, `table.small.glb`. Values of `--params` go on top.
- For many files, write the sets in a list, and call the command for each one:

```sh
for long in 0.9 1.2 1.6 2.2; do
  aitna export glb table.aitna -o "table-$long.glb" --params "{\"long\": $long}"
done
```

- For a set that people use often, write a small `shape` that calls this one: `desk = shape { part body = table(long: 1.2, timber: walnut) }`.

See also: [A knob](../controls/param.md), [Limits between two knobs](../controls/limits-between-knobs.md), [A choice with a name](../controls/choose-by-name.md).

## Mistakes

```aitna wrong
param finish_name: Material in <oak, "walnut"> = oak        # E-CONSTR: in the program, an option is a name with no quotes
param height: distance = 2.5 in 0.5..1                      # E-PARSE: the range goes before the value
```
