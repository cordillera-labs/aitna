---
title: A choice that brings its joints
summary: One mount takes a gun, a dish or a lamp, and each one keeps its own parts, joints and motion.
heads:
also: weapon slot, hardpoint, attachment, loadout, socket, modular, swap, variant with rig, interchangeable, module, turret
---
# A choice that brings its joints

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

# Each option has a `foot`, so each one fits the same mount.
twin_gun = shape {
  let tube: Solid = cyl(0.007, 0.12) |> rotx(90°)
  part base = cyl(0.035, 0.03) |> move((0, 0, 0.015))
  part barrels = weld([box((-0.028, -0.03, 0.045), (0.028, 0.03, 0.075)), tube |> move((-0.014, 0.08, 0.06)),
    tube |> move((0.014, 0.08, 0.06))])
  anchor foot = planar(normal: (0, 0, -1)) on base
  joint aim = hinge barrels to: (axis(segment((-0.02, 0, 0.06), (0.02, 0, 0.06)))) -> a: angle in 0..0.6 rest: 0.3
  finish base with: dark
  finish barrels with: orange
  animate aim pingpong period: 2 ease: sine.inOut
}

radar = shape {
  part base = cyl(0.03, 0.05) |> move((0, 0, 0.025))
  part dish = ((sphere(0.05) |> shell(0.005)) ∖ box((-1, 0.008, -1), (1, 1, 1))) |> move((0, 0.02, 0.105))
  anchor foot = planar(normal: (0, 0, -1)) on base
  joint sweep_round = spin dish to: (axis((0, 0, 1))) -> a: angle in 0..tau rest: 0
  finish base with: dark
  finish dish with: orange
  animate sweep_round loop period: 4
}

hardpoint = shape {
  param device: Shape in <twin_gun, radar> = twin_gun
  part block = box((-0.06, -0.06, 0), (0.06, 0.06, 0.04)) |> bevel(0.006)
  part tool = device
  attach tool to: ((planar(normal: (0, 0, 1)) on block) @ center) by: tool.foot
  finish block with: grey
}

two_mounts = shape {
  part left = hardpoint(device: twin_gun)
  part right = hardpoint(device: radar) |> move((0.18, 0, 0))
}
```

## Mistakes

```aitna wrong
part bad = hardpoint(device: grey)  # E-CONSTR: an option of a `Shape` is a shape
```
