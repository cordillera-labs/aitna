---
title: Ready-made materials
summary: One import gives finished metals and woods with their real weight, such as anodized aluminium in any colour or walnut.
heads:
also: standard library, std, preset, material library, anodized, anodised, aluminium, aluminum, 6061, stainless steel, chrome, brushed steel, brass, bronze, copper, titanium, cast iron, powder coat, black oxide, walnut, oak, maple, cherry, ash, pine, teak, density
---
# Ready-made materials

`import std "materials" as mat` is part of the language. You need no file. Each material has its look and its density,
so `aitna review` can weigh the part.

```aitna
import std "materials" as mat

shelf = shape {
  part board = cube((0.4, 0.18, 0.024)) |> bevel(0.002)
  part brackets = linear(count: 2, offset: (0.24, 0, 0), at: (-0.12, 0, 0)) of {
    (cube((0.03, 0.14, 0.006)) |> move((0, 0, -0.015))) ∪ (cube((0.03, 0.006, 0.12)) |> move((0, -0.067, -0.072)))
  }
  part screws = linear(count: 2, offset: (0.24, 0, 0), at: (-0.12, -0.062, -0.1)) of { cyl(0.006, 0.004) |> rotx(0.25◌) }
  finish board with: mat.walnut
  finish brackets with: mat.anodized_blue
  finish screws with: mat.brass
}
```

![A walnut shelf with end grain, on two brackets of blue anodized aluminium with brass screws](../images/materials-library.webp)

## The materials

| kind | names |
|---|---|
| metal | `steel` · `stainless_steel` · `aluminium` · `brass` · `bronze` · `copper` · `titanium` · `cast_iron` |
| with brush lines across X | `brushed_steel` · `brushed_aluminium` · `brushed_brass` · `brushed_bronze` · `brushed_copper` · `brushed_titanium` |
| aluminium with a coloured skin | `anodized_clear` · `anodized_black` · `anodized_red` · `anodized_orange` · `anodized_gold` · `anodized_blue` · `anodized_purple` |
| steel with a coat | `chrome` · `black_oxide` |
| wood, with the grain along X | `walnut` · `oak` · `red_oak` · `maple` · `cherry` · `ash` · `white_pine` · `teak` |

Two take a [colour](colour.md): `anodized_aluminium` and `powder_coated_steel`. A wood takes the direction of its trunk:
`along_x` is the one you get, and there are `along_y` and `along_z`. `brushed` puts the brush lines on any metal.

```aitna
finish brackets with: mat.powder_coated_steel(colour: (0.11, 0.17, 0.13))
finish screws with: mat.anodized_aluminium(colour: (0.1, 0.4, 0.2))
```

```aitna
finish board with: mat.oak(mat.along_y)
finish screws with: mat.brushed((0.8, 0.7, 0.5), 0.3, metal: mat.brass)
```

## Why it is good

- **A coat knows what is under it.** [`break`](../together/a-crate-that-breaks.md) an anodized part, and the broken faces show bare aluminium.
- **A wood is solid.** A hole, a cut and a broken face show the grain that is there.
- The wood keeps its size: one ring is 6 to 10 mm. So give the model its real size.
- For a wood of your own, or a trunk at another place, take the recipe on [Wood](wood.md).
- **Brush lines run along Y on a top face and along Z on a front face.** To turn them, turn the part with
  [`attach`](../motion/machine-with-ports.md) or a joint. A `rotz` in the `part` line turns the shape and not the lines.

## Mistakes

```aitna wrong
finish board with: mat.pine                                     # E-NAME: the message lists the names: `mat.white_pine`
finish brackets with: mat.anodized_aluminium((0.1, 0.4, 0.2), 0.3)   # E-ARG: it takes the colour only
```
