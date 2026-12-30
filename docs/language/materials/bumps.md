---
title: Bumps
summary: Small relief on a surface (cast, hammered, knurled, leather) that changes the light and not the geometry.
heads:
also: normal map, bump map, height map, displacement, relief, knurl, hammered, cast iron, orange peel, grip, surface texture
---
# Bumps

`normal:` takes a texture and reads it as a height. The surface stays smooth for the geometry, but the
light sees the relief.

```aitna
let hammered: Material = material(base_colour: (0.75, 0.4, 0.25), metallic: 1, roughness: 0.25,
  normal: texture(pattern: voronoi, pitch: 0.014, range: (0, 1.6)))
let cast: Material = material(base_colour: (0.05, 0.05, 0.055), roughness: 0.6,
  normal: 0.5 * pattern(noise, pitch: 0.004))

small_pan = shape {
  part pan = catmull([(0.004, 0, 0), (0.08, 0, 0.002), (0.1, 0, 0.02), (0.108, 0, 0.055)])
    |> revolve(tau) |> thicken(0.003)
  part handle = sweep(disc(0.008)) along (catmull([(0.1, 0, 0.04), (0.17, 0, 0.06), (0.27, 0, 0.065)]))
    ∖ hull([pan])
  finish pan with: hammered
  finish handle with: cast
}
```

![A copper pan with a hammered surface and a rough black handle](../images/materials-bumps.webp)

## The height

**A value of 1 is 2 mm of relief.** So `0.5 * pattern(…)` is 1 mm high, and `range: (0, 0.1)` is 0.2 mm.
The height is in metres of the surface: one material gives the same bumps to a cup and to a tower.

| surface | `normal:` |
|---|---|
| cast metal, stone | `0.5 * pattern(noise, pitch: 0.004)` |
| hammered metal | `texture(pattern: voronoi, pitch: 0.014, range: (0, 1.6))` |
| shot-blasted metal, leather | `texture(pattern: voronoi, pitch: 0.003, range: (0, 0.3))` |
| ribs, a grip | `texture(pattern: wave, pitch: 0.004, range: (0, 0.8))` |
| open pores of [wood](wood.md) | `-0.1 * fibre` |

## Rules

- A soft pattern (`noise`, `wave`, `voronoi`) needs more height than a hard one (`dots`, `grid`).
- Keep the height smaller than about a quarter of the `pitch:`. A steeper bump looks like noise.
- The outline of the part does not change. For relief that you see from the side, build it: `emboss`,
  `engrave`, or a thread of real geometry.
- A picture works as a height too. It is a grey height map. A purple normal map from another tool is wrong here.

## Mistakes

```aitna wrong
finish pan with: material(normal: 0.5)                                           # E-SORT: a height is a texture
finish pan with: material(bump: pattern(noise, pitch: 0.01))                     # E-ARG: the channel is `normal:`
```
