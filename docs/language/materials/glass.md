---
title: Glass
summary: Clear and tinted glass, and other materials that light goes through.
heads:
also: milky glass, opal glass, lampshade, lamp shade, bulb inside glass, transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR
---
# Glass

`transmission: 1` lets light through a solid. The `base_colour:` is the tint, and `roughness:` makes it clear
or frosted.

```aitna
let green_glass: Material = material(base_colour: (0.35, 0.75, 0.55), roughness: 0.03,
  transmission: 1, ior: 1.5)
let cork: Material = material(roughness: 0.9,
  base_colour: mix((0.45, 0.25, 0.11), (0.2, 0.09, 0.03), mask: smoothstep(pattern(noise, pitch: 0.004), 0.5, 0.6)))

glass_bottle = shape {
  part bottle = polyline([(0, 0, 0), (0.035, 0, 0), (0.035, 0, 0.1), (0.012, 0, 0.13), (0.012, 0, 0.17)])
    |> revolve(tau) |> thicken(-0.003)
  part stopper = cone(0.008, 0.024, 0.0092) |> move((0, 0, 0.168))
  finish bottle with: green_glass
  finish stopper with: cork
}
```

![A green glass bottle with a cork](../images/materials-glass.webp)

## Values

| material | `transmission:` | `roughness:` | `ior:` |
|---|---|---|---|
| clear glass | 1 | 0.02 | 1.5 |
| frosted glass | 1 | 0.4 | 1.5 |
| milky glass, for a lamp | 0.7 | 0.5 | 1.5 |
| water | 1 | 0.02 | 1.33 |
| clear plastic | 0.9 | 0.15 | 1.46 |

## A lamp with a shade of milky glass

```aitna
let milk_glass: Material = material(base_colour: (0.95, 0.93, 0.88), roughness: 0.5, transmission: 0.7, ior: 1.5,
  emission: (1, 0.6, 0.3), emission_strength: 0.25)
let warm_bulb: Material = material(base_colour: (0.02, 0.02, 0.02), emission: (1, 0.55, 0.2), emission_strength: 3)

globe_lamp = shape {
  let middle: Vec3 = (0, 0, 0.05)
  part shade = ((sphere(0.05) |> shell(0.003)) ∖ (cyl(0.02, 0.1) |> move((0, 0, -0.06)))) |> move(middle)
  part bulb = sphere(0.016) |> move(middle)
  finish shade with: milk_glass
  finish bulb with: warm_bulb
}
```

The bulb gives the shade no light in a game engine or in the live view. So the shade has a weak `emission:` of its own, and it looks lit. With no
`emission:`, you see a warm spot in a grey ball. More: [light and glow](glow.md).

## Rules

- **Give a container a wall.** The bottle is a line, turned round the axis, and `thicken` gives it 3 mm of
  glass on the inside. A full cylinder is a block of glass.
- **Leave `alpha:` out**, also for milky glass. `alpha: 0.3` is not glass. It makes the whole surface faint, also its shine. Use it for a hologram or
  for a viewer that has no transmission.
- Pale tints: each number of the colour from 0.3 to 1. Brown amber glass is `(0.65, 0.24, 0.03)`.
- A `catmull` in place of the `polyline` gives a round body with no edges.
- Let the stopper stand out: about half of it above the mouth. A cork that is all inside the neck does not show.

## Mistakes

```aitna wrong
finish bottle with: material(opacity: 0.3)                                      # E-ARG: use `transmission:` for glass, or `alpha:`
finish bottle with: material(transmission: 50)                                  # W-RANGE: 0 to 1, or `50%`
```
