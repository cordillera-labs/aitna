---
title: Light that blinks
summary: An animated `param` in a material changes a colour or a glow, in a render and in the editor, but not in a GLB.
heads: 
also: emission animation, blinking, warning light, siren, pulse, fade, material keyframes, status led, shader animation
---
# Light that blinks

A `param` in a material can change with the time: a lamp that blinks, a colour that fades.

```aitna
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

beacon = shape {
  param glow: ratio in 0..1 = 0.8
  let light: Material = material(base_colour: (0.7, 0.1, 0.01), roughness: 0.2, emission: (1, 0.15, 0.01), emission_strength: 6 * glow)
  part base = cyl(0.06, 0.03) |> move((0, 0, 0.015))
  part lamp = cyl(0.018, 0.06) |> move((0, 0, 0.0605))
  part shade = (cyl(0.04, 0.07) ∖ cyl(0.034, 0.1) ∖ box((0, -0.03, -0.1), (0.1, 0.03, 0.1))) |> move((0, 0, 0.0655))
  joint turn = spin shade to: (axis((0, 0, 1))) -> a: angle in 0..tau rest: 0.5
  finish base with: dark
  finish shade with: dark
  finish lamp with: light
  animate turn loop period: 1.6
}
```

```aitna warns W-ANIM-MATERIAL
animate glow pingpong period: 0.8
```

![Animation: a dark shade with a slot turns round a bright red lamp](../images/motion-blink-and-pulse.webp)

## Rules

- **A GLB cannot hold a material that changes.** The export keeps the value at rest and says `W-ANIM-MATERIAL`. The editor and a
  Blender render do show the change.
- **For a game or a web page, move something.** The program turns a shade round a steady lamp, and that goes into the GLB.
- For the change of the light itself, animate the `param` that the material reads:

```aitna warns W-ANIM-MATERIAL
animate glow pingpong period: 0.8
```

- You can animate `base_colour:`, `emission:`, `emission_strength:`, `alpha:`, `metallic:` and `roughness:`. A pattern does not change.
- `finish` must read the `param` itself. Paint the lamp in the shape where the `param` is.

See also: [Light and glow](../materials/glow.md), [Start and time a motion](animate.md).

## Mistakes

```aitna wrong
animate light loop period: 1  # E-NAME: animate the `param` in the material, `glow`
```
