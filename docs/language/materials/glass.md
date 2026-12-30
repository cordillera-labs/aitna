---
title: Glass
summary: Clear and tinted glass, and other materials that light goes through.
heads:
also: transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR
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
| water | 1 | 0.02 | 1.33 |
| clear plastic | 0.9 | 0.15 | 1.46 |

## Rules

- **Give a container a wall.** The bottle is a line, turned round the axis, and `thicken` gives it 3 mm of
  glass on the inside. A full cylinder is a block of glass.
- **Leave `alpha:` out.** Together with `transmission:` it makes the glass milky. `alpha: 0.3` is not glass. It makes the whole surface faint, also its shine. Use it for a hologram or
  for a viewer that has no transmission.
- Pale tints: each number of the colour from 0.3 to 1. Brown amber glass is `(0.65, 0.24, 0.03)`.
- A `catmull` in place of the `polyline` gives a round body with no edges.
- Let the stopper stand out: about half of it above the mouth. A cork that is all inside the neck does not show.

## Mistakes

```aitna wrong
finish bottle with: material(opacity: 0.3)                                      # E-ARG: use `transmission:` for glass, or `alpha:`
finish bottle with: material(transmission: 50)                                  # W-RANGE: 0 to 1, or `50%`
```
