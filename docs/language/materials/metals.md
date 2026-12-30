---
title: Metals
summary: Recipes for brushed steel, turned aluminium, cast iron, brass and dark oxide, with the brush marks as fine relief.
heads:
also: brushed steel, stainless, anodized, aluminum, polished, chrome, machined, anisotropic, copper, gold, iron, brush marks, satin
---
# Metals

A metal has `metallic: 1` and gets its look from `roughness:` and from fine marks. Brush marks are a
noise that is much longer than it is wide: `stretch:` along the direction of the brush.

The [ready-made materials](library.md) have finished metals with their real weight: `mat.brushed_steel`,
`mat.brass`, `mat.anodized_aluminium((0.1, 0.4, 0.3))`. Write your own metal when you want another look.

```aitna
let brush: Frame = frame(normal: (1, 0, 0))
let marks: Texture = pattern(noise, pitch: 0.0009, stretch: 60, frame: brush)
let brushed_steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1,
  roughness: 0.22 + 0.2 * marks, normal: 0.05 * marks)
let polished_brass: Material = material(base_colour: (0.7, 0.45, 0.14), metallic: 1, roughness: 0.12)
let black_oxide: Material = material(base_colour: (0.03, 0.03, 0.034), metallic: 0.6, roughness: 0.45)

door_plate = shape {
  part plate = cube((0.2, 0.01, 0.07)) |> bevel(0.0012)
  surface front = planar(normal: (0, 1, 0)) on plate
  part boss = disc(0.024) |> extrude(0.008) |> bevel(0.001)
  part ball = sphere(0.022) |> move((0, 0, 0.034))
  part screws = linear(count: 2, offset: 0.16) on front of { disc(0.006) |> extrude(0.002) |> bevel(0.0006) }
  attach boss to: (front @ center)
  attach ball to: (front @ center)
  finish plate with: brushed_steel
  finish boss with: black_oxide
  finish ball with: polished_brass
  finish screws with: black_oxide
}
```

![A plate of brushed steel with a brass knob on a black ring, and two black screws](../images/materials-metals.webp)

## Recipes

| metal | `base_colour:` | `roughness:` | more |
|---|---|---|---|
| chrome | `(0.55, 0.56, 0.56)` | 0.05 | |
| stainless steel | `(0.56, 0.57, 0.58)` | 0.3 | the brush marks above |
| aluminium | `(0.91, 0.92, 0.92)` | 0.35 | |
| cast iron | `(0.12, 0.12, 0.13)` | 0.6 | `normal: 0.5 * pattern(noise, pitch: 0.004)` |
| brass · copper · gold | see [Colour](colour.md) | 0.1 to 0.3 | |
| black oxide | `(0.03, 0.03, 0.034)` | 0.45 | `metallic: 0.6` |
| painted metal | the paint | 0.3 | `metallic: 0` |

Turned metal, as on a lathe, has marks that go round the axis:

```aitna
let turned: Texture = pattern(rings, pitch: 0.0012, frame: frame(normal: (0, 0, 1)))
finish boss with: material(base_colour: (0.8, 0.81, 0.82), metallic: 1, roughness: 0.25, normal: 0.04 * turned)
```

## Rules

- A metal shows what is round it. In an empty scene it looks grey and flat: judge it in a scene with lights.
- Give a metal part a small `bevel`. The bright line on each edge makes it look real.
- For two directions of the brush, make two materials with two frames.
- Marks of 1 mm on a part of 1 m need a large texture. If the export says `W-TEX-DENSITY`, use
  `aitna export glb --texel-size 0.2mm`, or a larger `pitch:`.

## Mistakes

```aitna wrong
finish plate with: material(metalness: 1)                                        # E-ARG: the channel is `metallic:`
finish plate with: material(base_colour: (0.5, 0.5, 0.5), metallic: 1.5)          # W-RANGE: 0 to 1
```
