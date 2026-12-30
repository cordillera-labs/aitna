---
title: Patterns
summary: The eight built-in textures (checker, grid, dots, noise, gradient, voronoi, wave, rings) and their size.
heads: texture
also: procedural texture, stripes, bands, tiles, polka dots, cells, perlin noise, clouds, two-tone, repeat, tiling, texture scale
---
# Patterns

`texture(pattern: KIND, …)` is a pattern that Aitna computes, with no image file. Two colours make
it a picture. With no colours it is a grey value, for a channel such as `roughness:`.

```aitna
let pale: Vec3 = (0.7, 0.66, 0.55)
let ink: Vec3 = (0.02, 0.06, 0.2)

pattern_blocks = shape {
  part blocks = grid(rows: 2, cols: 4, gap: 0.28) of { cube((0.24, 0.24, 0.08)) |> bevel(0.004) }
  finish blocks with: [
    texture(pattern: checker, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: grid, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: dots, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: wave, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: noise, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: voronoi, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: rings, pitch: 0.04, colours: [pale, ink]),
    texture(pattern: gradient, pitch: 0.24, colours: [pale, ink])]
}
```

![Eight blocks in two rows, each with one pattern in cream and navy](../images/materials-patterns.webp)

<!-- signature texture -->
`texture(pattern: checker)`. Names: `image:` `pattern:` `colours:` `scale:` `pitch:` `range:` `frame:` `stretch:` `phase:` `decode:` `filter:`. Give one of `image:` and `pattern:`. Give one of `scale:` and `pitch:`.
<!-- end -->

## The arguments

| argument | meaning |
|---|---|
| `pitch: 0.04` | the size of one repeat in **metres**: one square of a `checker`, one stripe with its gap of a `wave` |
| `scale: 8` | the number of repeats across the part. A larger part gets larger spots |
| `colours: [a, b]` | the ground first, then the lines, the dots, the cell edges or the crests |
| `range: (lo, hi)` | the limits of the grey value, for a number channel: `roughness: texture(pattern: noise, pitch: 0.05, range: (0.3, 0.6))` |
| `frame:`, `stretch:` | the direction, and a longer repeat along it: see [a pattern goes through the part](solid-patterns.md) |
| `phase:` | moves the bands of a `wave` or of `rings`: see [Wood](wood.md) |
| `image:`, `decode:`, `filter:` | a picture file in place of a pattern: see [Images](images.md) |

## Rules

- Give `pitch:` for a material, and `scale:` for a decoration that must fit its part.
- A pattern goes [through the part](solid-patterns.md): a `checker` is cubes in space, and `dots` are balls. So a
  `grid` or a `checker` needs a part that is an **even** number of repeats in each direction (here 6 × 6 × 2). With
  an odd number, a cell edge lies in the face, and the face shows one colour or speckles.
- For a `checker`, a `grid` or `dots` on one face, `uv: chart` is safer: see [Projection](projection.md).
- `noise` stays near its middle value, so it gives soft clouds. For hard spots, see [Wear](wear.md).
- Text is not a pattern. For letters and logos, use an [image](images.md) as a [decal](decals.md).

## Mistakes

```aitna wrong
finish blocks with: texture(pattern: stripes, pitch: 0.04)                     # E-ARG: stripes are `wave`
finish blocks with: texture(pattern: checker, scale: 8, pitch: 0.04)           # E-ARG: give one size, not two
finish blocks with: texture(pattern: checker, pitch: 0.04, colors: [pale, ink])   # E-ARG: the key is `colours:`
finish blocks with: texture(scale: 8)                                          # E-ARG: name a `pattern:` or an `image:`
```
