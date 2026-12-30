---
title: Gears that mesh
summary: Two wheels turn at the ratio of their teeth, from one `param`.
heads: 
also: cog, gear ratio, transmission, pinion, clockwork, sprocket, planetary, mesh teeth
---
# Gears that mesh

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

fn gear(teeth: count, module: distance): Solid = {
  let pitch_r: distance = teeth * module / 2
  let tooth: Solid = hull([box((pitch_r - 1.2 * module, -0.95 * module, 0), (pitch_r - 1.1 * module, 0.95 * module, 0.02)),
    box((pitch_r + 0.8 * module, -0.4 * module, 0), (pitch_r + 0.85 * module, 0.4 * module, 0.02))])
  result weld([cyl(pitch_r - 1.15 * module, 0.02) |> move((0, 0, 0.01)), weld(radial(count: teeth) of { tooth })]) ∖ cyl(2 * module, 0.1)
}

gear_pair = shape {
  param drive: angle in 0..tau = 0
  let m: distance = 0.008
  let apart: distance = (24 + 12) * m / 2
  part plate = box((-0.12, -0.12, -0.02), (0.22, 0.12, -0.002))
  part big = gear(24, m)
  part small = gear(12, m) |> rotz(15°) |> move((apart, 0, 0))
  joint turn_big = spin big to: (axis((0, 0, 1))) -> a = drive
  joint turn_small = spin small to: (axis(segment((apart, 0, 0), (apart, 0, 0.02)))) -> b = -24 / 12 * drive
  finish plate with: dark
  finish big with: grey
  finish small with: orange
  animate drive loop period: 6
}
```

## Mistakes

```aitna wrong
joint bad = spin plate to: (axis((0, 0, 1))) -> c = b  # E-DOF-DRIVER: a joint is not a value; read `drive`
```
