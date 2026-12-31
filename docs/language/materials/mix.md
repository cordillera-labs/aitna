---
title: Mix and mask
summary: Combine patterns, colours and images with `mix`, `*`, `+`, `-` and turn a soft field into a hard mask.
heads: pattern mix smoothstep clamp remap
also: blend, lerp, mix node, color ramp, threshold, multiply, layer, overlay, mask, step, invert, levels, field, shader math
---
# Mix and mask

A texture is a value at each point. So you can calculate with it: `mix` blends two colours, and a
**mask** (a pattern from 0 to 1) says where.

```aitna
let spots: Texture = smoothstep(pattern(noise, pitch: 0.035), 0.5, 0.52)
let glaze: Material = material(
  base_colour: mix((0.6, 0.55, 0.42), (0.02, 0.08, 0.16), mask: spots),
  roughness: 0.6 - 0.5 * spots)

glazed_bowl = shape {
  part bowl = catmull([(0.004, 0, 0.008), (0.07, 0, 0.018), (0.11, 0, 0.06), (0.125, 0, 0.1)])
    |> revolve(tau) |> thicken(0.008)
  finish bowl with: glaze
}
```

![A bowl with a matte cream ground and glossy dark blue patches with sharp edges](../images/materials-mix.webp)

One mask drives two channels here, so the dark patches are also the glossy ones.

<!-- signature pattern -->
`pattern(noise, scale: 4)`. Names: `scale:` `pitch:` `frame:` `stretch:` `phase:`. Give one of `scale:` and `pitch:`.
<!-- end -->
<!-- signature mix -->
`mix(a, b, mask: m)`. Names: `mask:`.
<!-- end -->
<!-- signature smoothstep -->
`smoothstep(t, 0, 1)`.
<!-- end -->
<!-- signature clamp -->
`clamp(t, 0, 1)`.
<!-- end -->
<!-- signature remap -->
`remap(t, 0, 1)`.
<!-- end -->

## The operations

| write | result |
|---|---|
| `pattern(noise, pitch: 0.03)` | the bare value of a pattern, 0 to 1. Use it for a mask |
| `mix(a, b, mask: m)` | `a` where `m` is 0, `b` where it is 1. A number beside a colour is a grey |
| `smoothstep(t, 0.5, 0.52)` | 0 below 0.5, 1 above 0.52. Two near numbers give a hard edge |
| `remap(t, 0.2, 0.6)` | moves 0 to 0.2 and 1 to 0.6. `remap(t, 1, 0)` inverts a mask |
| `clamp(t, 0, 0.8)` | cuts the value off at the limits |
| `0.5 * t`, `-t`, `1 - t`, `t + u`, `m * colour` | arithmetic, point by point |

## Rules

- **Noise needs a `smoothstep`.** A `noise` stays near 0.5, so `mix(a, b, mask: pattern(noise, …))` looks
  like one average colour. [Wear](wear.md) has a table of the edge and the area.
- The texture comes first, then the limits: `smoothstep(t, 0.4, 0.6)`, not the order of GLSL.
- Of the two values of a `*`, one must be a grey value. To tint a picture, use `mix`.
- Two patterns of the same kind and `pitch:` are equal at each point, so they line up.
- The same words `smoothstep`, `clamp` and `remap` also shape an ease of an animation.

## Mistakes

```aitna wrong
finish bowl with: mix((1, 0, 0), (0, 0, 1), spots)                         # E-ARG: write `mask: spots`
finish bowl with: (glaze * 0.5)                                            # E-SORT: a material is no texture; calculate with its channels
finish bowl with: smoothstep(0.4, 0.6, spots)                              # E-SORT: the texture is first
let half = spots / 2                                                       # E-SORT: write `0.5 * spots`
finish bowl with: material(emission: mix((1, 0, 0), (0, 0, 1), mask: spots))   # E-TEX-CHANNEL: `emission:` takes one colour or one pattern
```
