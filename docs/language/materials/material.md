---
title: Material
summary: The look of a surface as a value (colour, metal, roughness, light) that a `finish` gives to a part.
heads: material
also: density, weight, mass, kg, PBR, principled BSDF, shader, paint, plastic, rubber, metal, gloss, matte, specular, appearance
---
# Material

A material is a value with named channels. Geometry has no look of its own: you make a material
with `let`, and a [`finish`](finish.md) puts it on a part.

```aitna
let steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.25)
let red_paint: Material = material(base_colour: (0.45, 0.02, 0.015), roughness: 0.25)
let rubber: Material = material(base_colour: (0.02, 0.02, 0.022), roughness: 0.85)

control_knob = shape {
  part plate = disc(0.05) |> extrude(0.008) |> bevel(0.0015)
  part grip = prism(12, 0.034, 0.024) |> round(0.003) |> move((0, 0, 0.02))
  part button = disc(0.02) |> extrude(0.012) |> round(0.003) |> move((0, 0, 0.032))

  finish plate with: steel
  finish grip with: rubber
  finish button with: red_paint
}
```

![A knob: a steel plate, a black rubber grip with twelve sides, and a glossy red button](../images/materials-material.webp)

<!-- signature material -->
`material(base_colour: (1, 0, 0))`. Names: `name:` `base_colour:` `metallic:` `roughness:` `emission:` `emission_strength:` `transmission:` `ior:` `alpha:` `normal:` `flow:` `flow_width:` `density:` `inside:`.
<!-- end -->

## The channels

Each channel is optional.

| channel | value | meaning |
|---|---|---|
| `base_colour:` | `(r, g, b)` or a texture | the colour. It is linear, not a screen value: see [Colour](colour.md) |
| `metallic:` | 0 to 1, or a texture | 1 for bare metal, 0 for all else. Paint on metal is 0 |
| `roughness:` | 0 to 1, or a texture | 0.05 is a mirror, 0.3 is satin, 0.8 is matte |
| `normal:` | a texture | small [bumps](bumps.md) |
| `emission:`, `emission_strength:` | a colour, a number | [light](glow.md) that the surface gives |
| `transmission:`, `ior:`, `alpha:` | numbers | [glass](glass.md) |
| `flow:`, `flow_width:` | 0 to 1 | a band of [light](glow.md) that runs along a sweep |
| `density:` | kg/m³ | the weight: steel is 7850, pine 510, water 1000 |
| `name:` | `"text"` | the name of the material in the exported file. Without it, the file has the name of the `let` or the `fn` |

## Rules

- A `let` of a material goes at the top of the file or in a `shape`. At the top, each shape sees it.
- A material can come from a `fn`, so that several materials share one recipe:

```aitna
fn paint(colour: Vec3): Material = material(base_colour: colour, roughness: 0.25)
finish button with: paint((0.02, 0.1, 0.4))
```

- For a second look, write a second material. There is no operator on materials. To blend two
  looks, blend their channels with [`mix`](mix.md).

- The material on a part gives its weight. A finish on faces is a coat and weighs nothing. `aitna review --json`
  has the weight, the centre of mass and the inertia of each part under `mass`. A part with no `density:` has no
  weight there, and nothing is guessed:

```aitna
let pine: Material = material(base_colour: (0.6, 0.4, 0.2), density: 510)
part shelf = cube((0.8, 0.2, 0.02)) |> move((0, 0, -0.01))
finish shelf with: pine                  # 1.632 kg
finish (faces(shelf)) with: red_paint     # it looks painted, and still weighs 1.632 kg
```

## Mistakes

```aitna wrong
let a = material(base_color: (1, 0, 0))              # E-ARG: the key is `base_colour:`
let b = material(base_colour: 0.5)                   # E-SORT: a colour is three numbers, `(0.5, 0.5, 0.5)`
let c = material(base_colour: (200, 30, 30))         # W-RANGE: each number is from 0 to 1
let e = material(density: 7.85)                      # W-RANGE: the unit is kg/m³, so steel is 7850
let d = material(shininess: 0.8)                     # E-ARG: use `roughness:`, and a low value shines
```
