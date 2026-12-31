---
title: Textures in the file
summary: How a pattern becomes a picture, how large it gets, and how to make it sharper or the file smaller.
heads:
picture: none
also: bake, baking, texture size, resolution, texel density, file size, compress, blurry, pixelated, 4k, 1024, optimize, VRAM, memory
---
# Textures in the file

A pattern in Aitna is a formula. A GLB holds pictures, so the export draws the formula on each part and chooses the size.

```aitna
let speckled: Material = material(
  base_colour: mix((0.5, 0.45, 0.38), (0.1, 0.08, 0.06), mask: smoothstep(pattern(noise, pitch: 0.01), 0.55, 0.6)), roughness: 0.5)

stone_block = shape {
  part block = cube((0.2, 0.12, 0.08)) |> bevel(0.004)
  finish block with: speckled
}
```

The export prints how much it used: `textures of solid patterns: 5 of 128 MB of graphics memory, about 0.1 of 16 MB in the file`.

## The choices

| option | what it does |
|---|---|
| none | each material gets the size that keeps its detail, inside a limit for the whole file |
| `--texture-detail low` | smaller pictures and a smaller file: a game, a web page. A fine mark is softer in a close view |
| `--texture-detail high` | larger pictures for the materials that lose the most, inside the same limit of the file |
| `--texel-size 0.2mm` | the size of one point of the picture on the part. Write the unit |
| `--texture-size 1024` | the largest size of a picture: 256, 512, 1024, 2048 or 4096 |
| `--target unity` | a lower limit for a game engine: also `unreal` and `godot` |

## Rules

- **`--texture-detail` is `low`, `standard` or `high`,** as `--geometry-detail` is for the mesh. The two are separate. `standard` is the default.
- The export names each material that wants a larger picture than the limit of the file gives.
- With `--texture-size N`, the detail chooses each size up to N. `--texel-size` gives each size itself, so it and `--texture-detail` together are an error.
- The detail changes the patterns that go through a solid. A pattern that repeats along a surface (`uv: chart`) and a picture (`image:`) keep their size.
- The export panel of the editor has the same choice: **Texture detail**.
- **A plain colour needs no picture.** Numbers in `base_colour:`, `metallic:` and `roughness:` cost nothing.
- **The finest mark sets the size.** A `pitch:` of 1 mm on a table of 1 m needs a very large picture. Make the marks larger, or use them on a small part.
- `W-TEX-DENSITY` says that the marks are finer than the picture. The message names the material.
- One large part with a fine pattern costs more than ten small ones. Split it only if the seams do not show.
- Parts with the same material share one picture, and each part has its own area in it. So use one `let` for a material, and not a copy of it.
- A picture that you give with `image:` goes into the file as it is: see [Images](../materials/images.md).

See also: [A pattern goes through the part](../materials/solid-patterns.md), [Errors: materials and pictures](../errors/materials.md).

## Mistakes

```aitna wrong
finish block with: texture(pattern: noise, scale: 4, pitch: 0.02)   # E-ARG: give the size one way, `pitch:` or `scale:`
finish block with: texture(pattern: noise, pitch: 1cm)      # E-PARSE: a length has no unit in the program; write `0.01`
```
