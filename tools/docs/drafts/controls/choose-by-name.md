---
title: A choice with a name
summary: A `param` can pick a material, a colour, a solid or a whole component by its name.
heads:
also: variant, option, configuration, enum, dropdown, switch, style, select, preset, product configurator, material variants
---
# A choice with a name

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

## Mistakes

```aitna wrong
part bad = cabinet_door(paint: brass)  # E-CONSTR: `brass` is not one of the options
param shade: Material in <white_paint, knob> = white_paint  # E-SORT: each option must be a `Material`
param tone: Material in <white_paint, red_paint> = blue_paint  # E-CONSTR: the default is one of the options
```
