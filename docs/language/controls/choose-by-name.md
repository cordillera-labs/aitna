---
title: A choice with a name
summary: A `param` can pick a material, a colour, a solid or a whole component by its name.
heads:
also: variant, option, configuration, enum, dropdown, switch, style, select, preset, product configurator, material variants
---
# A choice with a name

A `param` can hold a thing in place of a number. The user picks it by its name.

```aitna
let white_paint: Material = material(base_colour: (0.62, 0.6, 0.55), roughness: 0.5)
let red_paint: Material = material(base_colour: (0.45, 0.03, 0.02), roughness: 0.35)
let brass: Material = material(base_colour: (0.7, 0.45, 0.14), metallic: 1, roughness: 0.25)

let knob: Solid = (sphere(0.016) |> move((0, 0.03, 0))) ∪ (cyl(0.007, 0.03) |> rotx(90°) |> move((0, 0.015, 0)))
let bar: Solid = box((-0.006, 0.02, -0.05), (0.006, 0.03, 0.05)) ∪ box((-0.005, 0, -0.045), (0.005, 0.022, -0.035)) ∪ box((-0.005, 0, 0.035), (0.005, 0.022, 0.045))

cabinet_door = shape {
  param paint: Material in <white_paint, red_paint> = white_paint
  param grip: Solid in <knob, bar> = knob
  let door: Solid = box((-0.12, -0.02, 0), (0.12, 0, 0.32))
  part panel_door = door ∖ box((-0.09, -0.006, 0.03), (0.09, 0.1, 0.29))
  part pull = grip |> move((0.105, 0.0005, 0.16))
  finish panel_door with: paint
  finish pull with: brass
}

two_doors = shape {
  part plain = cabinet_door()
  part fancy = cabinet_door(paint: red_paint, grip: bar) |> move((0.27, 0, 0))
}
```

![Two cabinet doors: a white one with a brass knob, and a red one with a brass bar](../images/controls-choose-by-name.webp)

## Rules

- **`param paint: Material in <white_paint, red_paint> = white_paint`.** The sort is `Material`, `Vec3` (a colour), `Solid` or `Shape`.
- Use the name as the thing itself: `finish panel_door with: paint`.
- Each option has a name. Give it one with `let`, `fn` or `shape` first.
- An option can be a call: `<knob, handle(long: 0.1)>`.
- **Do not number the styles.** A name says what it is, and the checker tests each option.
- From outside: `--params '{"grip": "bar"}'`.
- `Shape` takes a whole component with its joints: see [A choice that brings its joints](../together/turrets-on-one-port.md).

See also: [A part that is there or not](a-part-that-can-go.md), [A component with its own knobs](shapes-in-shapes.md).

## Mistakes

```aitna wrong
part bad = cabinet_door(paint: brass)  # E-CONSTR: `brass` is not one of the options
param shade: Material in <white_paint, knob> = white_paint  # E-SORT: each option must be a `Material`
param tone: Material in <white_paint, red_paint> = blue_paint  # E-CONSTR: the default is one of the options
```
