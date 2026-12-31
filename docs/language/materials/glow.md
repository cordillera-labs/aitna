---
title: Light and glow
summary: A surface that gives light: lamps, neon, screens, a blink and a band of light that travels along a tube.
heads:
also: emission, emissive, neon, LED, lamp, light, bloom, blink, pulse, hologram, screen, sci-fi, animated material, flash
---
# Light and glow

`emission:` is the colour of the light and `emission_strength:` is its power. The base colour is dark, so that
the lamp is black when it is off.

```aitna
fn neon(colour: Vec3): Material = material(base_colour: (0.02, 0.02, 0.02), emission: colour, emission_strength: 1.6)
let case_black: Material = material(base_colour: (0.02, 0.022, 0.028), roughness: 0.4)

signal_light = shape {
  part case = cube((0.1, 0.05, 0.26)) |> bevel(0.008)
  surface front = planar(normal: (0, 1, 0)) on case
  part lamps = grid(rows: 3, cols: 1, gap: (0, 0.076)) on front of { disc(0.027) |> extrude(0.01) |> round(0.004) }
  part ring = sweep(disc(0.002)) along (rect(0.1, 0.26) |> rotx(90°) |> move((0, 0.026, 0)))
  finish case with: case_black
  finish lamps with: [neon((1, 0.03, 0.01)), neon((1, 0.35, 0.01)), neon((0.02, 1, 0.15))]
  finish ring with: neon((0.05, 0.4, 1))
}
```

![A black signal box in the dark with a red, an amber and a green lamp, and a blue line of light round the front](../images/materials-glow.webp)

## A blink

An animated `param` can drive a channel of a material. The Blender render and the live view show it:

```aitna warns W-ANIM-MATERIAL
param blink: ratio in 0..1 = 1
finish ring with: material(base_colour: (0.02, 0.02, 0.02), emission: (0.05, 0.4, 1), emission_strength: 0.2 + 6 * blink)
animate blink pingpong period: 1.2
```

**A GLB cannot carry it.** The export keeps the value at rest and reports `W-ANIM-MATERIAL`. In a game engine,
change the emission from a script: put the material in a `let`, and the script finds it by that name.

## A band of light that travels

`flow:` is the place of a bright band along a sweep, from 0 to 1, and `flow_width:` is its length:

```aitna warns W-ANIM-MATERIAL
param run: ratio in 0..1 = 0.3
finish ring with: material(emission: (0.05, 0.4, 1), emission_strength: 9, flow: run, flow_width: 0.2)
animate run loop period: 2
```

## Rules

- 1 to 2 keeps a full colour, as here. From about 4 a renderer shows the colour nearly white, as a real lamp.
- The colour needs one strong number and small others: `(1, 0.03, 0.01)`, not `(1, 0.4, 0.4)`.
- The glow round a lamp comes from the renderer (bloom). It is not in the model.
- The surface lights other parts only in a path tracer, as Blender Cycles. In a game, add a light there.

## Mistakes

```aitna wrong
finish case with: material(emissive: (1, 0, 0))                                 # E-ARG: the channel is `emission:`
finish case with: material(emission: 5)                                         # E-SORT: a colour; the power is `emission_strength:`
```
