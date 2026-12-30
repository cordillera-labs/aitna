---
title: Wear, rust and dirt
summary: Chipped paint, rust patches and bright worn edges, from one mask and the faces of a bevel.
heads:
also: weathering, chamfered edge, chipped paint, scratches, rust, grunge, dirt, aged, edge wear, worn edges, scuffed, grime, patina
---
# Wear, rust and dirt

Worn paint is two materials in one: a hard [mask](mix.md) picks paint or steel at each point, for the
colour, the metal and the roughness together. The bright edges are the faces that the `bevel` made.

```aitna
let bare: Texture = smoothstep(pattern(noise, pitch: 0.02), 0.59, 0.61)
let worn_paint: Material = material(
  base_colour: mix((0.55, 0.24, 0.008), (0.4, 0.4, 0.41), mask: bare),
  metallic: bare,
  roughness: 0.4 - 0.05 * bare)
let bright_steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.3)

tool_box = shape {
  part body = cube((0.34, 0.18, 0.14)) |> bevel(0.004)
  finish body with: worn_paint
  finish (faces(body, made: bevel)) with: bright_steel
}
```

![A yellow tool box with small patches of bare steel and bright steel edges](../images/materials-wear.webp)

## How much is worn

The first limit of the `smoothstep` sets the area:

| `smoothstep(noise, …)` | area of the second colour |
|---|---|
| `0.45, 0.47` | about 75 % |
| `0.5, 0.52` | about 45 % |
| `0.55, 0.57` | about 20 % |
| `0.58, 0.6` | about 10 % |
| `0.62, 0.64` | about 3 % |

## Rust

Rust is rough and is not metal. A second noise, finer, gives the colour of the rust a change:

```aitna
let eaten: Texture = smoothstep(pattern(noise, pitch: 0.05), 0.5, 0.56)
let tone: Texture = mix((0.24, 0.07, 0.02), (0.07, 0.025, 0.012), mask: pattern(noise, pitch: 0.008))
finish body with: material(
  base_colour: mix((0.55, 0.24, 0.008), tone, mask: eaten), roughness: 0.4 + 0.5 * eaten)
```

## Rules

- Change `pitch:` for the size of the patches, and the limits of the `smoothstep` for their number.
- A wide `smoothstep`, as `0.5, 0.65`, gives a soft edge: good for dirt, wrong for paint.
- `faces(body, made: round)` selects the edges of a `round`. On one operand of a boolean:
  `faces from bracket(made: bevel)`.
- A label on worn paint must be a part: see [Decals](decals.md#place-it).
- No input knows the shape. Aitna cannot yet put dirt in the corners or wear on each edge by itself:
  give the edges a `bevel`, and select it.

## Mistakes

```aitna wrong
finish body with: material(base_colour: mix(worn_paint, bright_steel, mask: bare))   # E-SORT: `mix` takes the channels, not two materials
finish (faces(body, made: chamfer)) with: bright_steel                              # E-ARG: the words are `bevel` and `round`
finish (faces(body, made: round)) with: bright_steel                                # W-FINISH-EMPTY: this part has a `bevel` and no `round`
```
