---
title: Errors: materials and pictures
summary: A finish that paints nothing, a pattern that does not fit, and a picture file that does not load.
heads:
codes: W-TEX-IMAGE W-TEX-DENSITY W-TEX-DECODE W-TEX-SPACE W-TEX-TREE W-TEX-UNITS W-FINISH-DROPPED
picture: none
also: material missing, texture not showing, pink, magenta, white model, wrong colour, sRGB, image not found, blurry texture, stretched texture
---
# Errors: materials and pictures

Search this page for the code. A line stands alone in the first program, and the text after `#` is the repair.

```aitna
let steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.3)
let spots: Texture = pattern(noise, pitch: 0.02)

tank = shape {
  part body = cyl(0.1, 0.3)
  part feet = linear(count: 3, offset: (0.07, 0, 0), at: (-0.07, 0, -0.1605)) of { cube(0.02) }
  finish body with: steel
}
```

## The finish

```aitna wrong
finish feet                                                           # E-FINISH-NOWITH: say with what, `finish feet with: steel`
let worn: Material = 0.5 * steel                                      # E-SORT: calculate in a channel, `roughness: 0.3 + 0.2 * spots`
finish (faces(body, made: bevel)) with: steel                         # W-FINISH-EMPTY: the body has no `bevel`, so nothing is painted
finish body with: material(roughness: 0.5)                            # N-FINISH-OVERRIDE: the part has two finishes, and the last one wins
finish feet with: [steel, steel, steel, steel]                        # N-MATERIAL-COUNT: four materials for three copies
finish feet with: material(metalness: 1)                              # E-ARG: the channel is `metallic:`
```

A normal can name more than one face:

```aitna wrong W-FINISH-AMBIGUOUS
part fork = cube((0.1, 0.1, 0.1)) ∖ cube((0.04, 0.2, 0.2)) |> move((0.3, 0, 0))
finish (planar(normal: (0, 0, 1)) on fork) with: steel                # two prongs, two tops; if you want both, this is right
```

- **`W-FINISH-DROPPED`**: the build lost the finish. The message names it and the reason.

## The pattern

`pitch:` is in metres, and a ball has no metres on its map:

```aitna wrong E-TEX-METRIC
part ball = sphere(0.05) |> move((0.3, 0, 0))
finish (spherical on ball) with: material(roughness: 0.5 * pattern(noise, pitch: 0.01)) uv:chart   # use `scale:`, or leave `uv:chart` out
```

A row of decals does not go on a round wall:

```aitna wrong W-DECAL-DIST-CYL
surface marks = ring(count: 4, radius: 0.03) on (cylindrical on body) of { disc(0.01) }
finish marks with: steel                                              # use `emboss`, or place each mark by itself
```

- **`W-TEX-DENSITY`**: the marks are too fine for the picture in the GLB. Make `pitch:` larger, or export with `--texel-size 0.2mm`.
- **`W-TEX-SPACE`**: `roughness:` and `metallic:` have patterns of different size or different projection. A GLB keeps both in one picture, so give them
  the same `pitch:`.
- **`W-TEX-UNITS`**: in a calculated pattern with `uv:chart`, `pitch:` counts across the part and not in metres. Use `scale:`, or leave `uv:chart` out.
- **`W-TEX-TREE`**: the export cannot write this calculated pattern. The message has the reason.

## Picture files

An image in a colour channel and in a number channel needs one reading:

```aitna wrong E-DECODE
let photo: Texture = texture(image: "a.png")                          # add `decode: srgb` for a colour picture, `decode: linear` for data
part card = cube((0.1, 0.1, 0.01)) |> move((0.3, 0, 0))
finish card with: material(base_colour: 0.8 * photo, roughness: photo + 0.1)
```

- **`W-TEX-IMAGE`**: the file is not there, or it cannot be read. The part gets a loud pink and black pattern. The path starts at the folder of the
  `.aitna` file.
- **`W-TEX-DECODE`**: the `decode:` that you wrote is not the one that a GLB uses for this channel, so another program shows other
  values.

See also: [Finish](../materials/finish.md), [Images](../materials/images.md), [Patterns](../materials/patterns.md).
