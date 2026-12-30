---
title: Light that blinks
summary: An animated `param` in a material changes a colour or a glow, in a render and in the editor, but not in a GLB.
heads: 
also: emission animation, blinking, warning light, siren, pulse, fade, material keyframes, status led, shader animation
---
# Light that blinks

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

## Mistakes

```aitna wrong
animate light loop period: 1  # E-NAME: animate the `param` in the material, `glow`
```
