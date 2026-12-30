---
title: A pattern goes through the part
summary: A pattern is a field in space that the part is cut from, so each cut, hole and bevel shows the inside of it.
heads:
also: solid texture, 3D texture, volumetric texture, object coordinates, generated coordinates, grain direction, end grain, marble, stone, strata, layers, plywood, texture stretching
---
# A pattern goes through the part

With no `uv:`, a pattern is a function of the position in space. The part is cut from it, like a
block from a quarry. So there is no seam and no unwrap, and a hole shows what is inside.

```aitna
let flat: Frame = frame(normal: (0.12, 0.05, 1))
let wander: Texture = remap(pattern(noise, pitch: 0.12, frame: flat), -0.8, 0.8)
let layers: Texture = pattern(wave, pitch: 0.022, frame: flat, phase: wander)
let grains: Texture = pattern(noise, pitch: 0.0025)
let sandstone: Material = material(roughness: 0.85,
  base_colour: mix((0.4, 0.24, 0.13), (0.27, 0.1, 0.05), mask: layers) * (0.6 + 0.8 * grains))

cut_stone = shape {
  let block: Solid = cube((0.3, 0.2, 0.2))
  let bore: Solid = cyl(0.045, 1) |> rotx(0.25◌) |> move((-0.07, 0, -0.03))
  let corner: Solid = sphere(0.13) |> move((0.15, 0.1, 0.1))
  part stone = block ∖ bore ∖ corner
  finish stone with: sandstone
}
```

![A block of sandstone with a round hole and a hollow at one corner. The layers go on through each cut](../images/materials-solid-patterns.webp)

## Direction and length

| you want | write |
|---|---|
| bands that lie flat, one each 2 cm | `texture(pattern: wave, pitch: 0.02, frame: frame(normal: (0, 0, 1)))` |
| rings round an axis, as in a trunk | `texture(pattern: rings, pitch: 0.01, frame: frame(normal: (1, 0, 0)))` |
| long fibres along X | `texture(pattern: noise, pitch: 0.002, stretch: 30, frame: frame(normal: (1, 0, 0)))` |

The pattern changes along the `normal:` of the frame, and `stretch:` makes it longer in that direction.
`rings` go round the normal. The `origin:` of the frame moves the pattern.

## Which space

- **`|> move(…)` and `|> rotz(…)` in a part move the part, and the pattern stays.** Two boards that
  you place in this way are cut from one block: their grain goes on from one to the other.
- **An instance, an `attach` and a joint carry the pattern with the part.** So a turned board keeps its grain
  along its own length:

```aitna
let board_shape: Solid = cube((0.2, 0.05, 0.02))
part lying = board_shape |> move((0, 0, 0.11))
part standing = board_shape
attach standing to: (frame(origin: (-0.16, 0, 0), normal: (-1, 0, 0), up: (0, 0, 1)))
finish lying with: sandstone
finish standing with: sandstone
```

## Rules

- Use `pitch:` for a part that you cut. `scale:` fits the pattern to the box round the part, so a cut
  that makes the part smaller also squeezes the pattern.
- A `checker`, a `grid` and `dots` are boxes and balls in space. On a flat face they can show
  one colour only. Give them [`uv: chart`](projection.md).
- An image is flat. It takes no `frame:` and no `stretch:`.

## Mistakes

```aitna wrong
finish stone with: texture(pattern: wave, pitch: 0.02, frame: (0, 0, 1))            # E-SORT: write `frame: frame(normal: (0, 0, 1))`
finish stone with: texture(pattern: wave, pitch: 0.02, frame: flat) uv: chart       # E-ARG: `uv: chart` is flat, so it has no frame
finish stone with: texture(pattern: noise, pitch: 0.02, frame: flat, phase: wander) # E-ARG: only `wave` and `rings` have bands to move
```
