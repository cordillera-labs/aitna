---
title: Projection (uv)
summary: How a pattern lies on a part: solid in space (the default), or flat on each face with `uv: chart`.
heads:
also: UV unwrap, UV mapping, box projection, triplanar, cube projection, wrap, seam, tile size, unwrapping, stretched texture, checker looks wrong
---
# Projection (uv)

`finish … uv:` says how a texture lies on the part. Two answers do almost all the work: **solid** (leave
`uv:` out), where the part is cut from the pattern, and **`uv: chart`**, where the pattern is wrapped round
one face.

```aitna
let tiles: Texture = texture(pattern: checker, pitch: 0.03,
  colours: [(0.7, 0.66, 0.55), (0.02, 0.06, 0.2)])
let plain: Material = material(base_colour: (0.02, 0.06, 0.2), roughness: 0.4)

two_drums = shape {
  let drum: Solid = cyl(0.09, 0.18)
  part solid_one = drum
  part chart_one = drum |> move((-0.24, 0, 0))
  finish solid_one with: tiles
  finish chart_one with: plain
  finish (cylindrical on chart_one) with: tiles uv: chart
}
```

![Two drums with a checker. On the left the squares get narrow at the sides. On the right they have one size and go round the wall](../images/materials-projection.webp)

## Which one

| pattern | `uv:` | because |
|---|---|---|
| wood, stone, noise, rust, brush marks | leave it out | the pattern goes through the part, with no seam |
| `checker`, `grid`, `dots` on a face or a wall | `chart` | it is printed on the surface |
| a road, a pipe, a long hull (`sweep`, `loft`) | `chart`, with `pitch:` | a small tile repeats, so a long part stays sharp |
| a [decal](decals.md) | none | the shape has its own place |

## Rules

- **With one face as the target**, `chart` uses the size of that face:
  `finish (planar(normal: (0, 0, 1)) on box) with: tiles uv: chart`, or `cylindrical on drum`. With a whole part as
  the target, it prints the pattern on each side.
- With `chart`, X goes round a cylinder and Y goes along it. A `wave` gives lines along the axis.
- With `chart`, a `noise`, a `voronoi` and `dots` close without a seam: Aitna rounds the number of repeats.
- With `chart` on a sphere or a cone, use `scale:`. A size in metres has no meaning there.
- `chart` has no effect on a composed texture ([`mix`](mix.md), `*`) with a `pitch:`. It stays solid.
- `box`, the default, places a **picture** on each side of the part from outside. `generated` uses one
  direction for all sides. `triplanar` hides the seams between them in Blender, and a GLB cannot do it.

## Mistakes

```aitna wrong
finish solid_one with: tiles uv: cylinder                      # E-DELIM: the words are `box`, `chart`, `generated`, `triplanar`
finish solid_one with: tiles, uv: chart                        # E-PARSE: no comma before `uv:`
```
