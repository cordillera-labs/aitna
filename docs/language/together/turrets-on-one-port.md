---
title: A choice that brings its joints
summary: One deck takes a gun or a dish in each slot, and each one keeps its own parts, joints and motion.
heads:
also: weapon slot, hardpoint, attachment, loadout, socket, modular, swap, variant with rig, interchangeable, module, turret
---
# A choice that brings its joints

The deck has two slots, and the user picks what goes in each one. The gun aims up and down, and the radar turns round.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let dark: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

# Each option has a `foot`, so each one fits the same deck.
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

deck = shape {
  param left_slot: Shape in <twin_gun, radar> = twin_gun
  param right_slot: Shape in <twin_gun, radar> = radar
  part plate = box((-0.17, -0.07, 0), (0.17, 0.07, 0.03)) |> bevel(0.006)
  surface top = planar(normal: (0, 0, 1)) on plate
  part left = left_slot
  part right = right_slot
  attach left to: (top @ (25%, 50%)) by: left.foot
  attach right to: (top @ (75%, 50%)) by: right.foot
  finish plate with: grey
}
```

![Animation: a grey deck with a gun that aims up and down, and a radar dish that turns](../images/together-turrets-on-one-port.webp)

## Why it works

- **`param left_slot: Shape in <twin_gun, radar>` holds a whole machine**: its parts, its materials, its joints and its clock.
- **Both options have an anchor with the name `foot`.** The deck reads `left.foot`, and does not have to know which one it got.
- The checker looks at each option, not only at the default. An option with no `foot` is an error before you pick it.
- `attach` puts the foot on the plate. If the plate changes, both options still stand on it.

## Change it

- A third option is one more `shape` with a `foot`, and its name in the list.
- An option can have its own values: `<twin_gun, radar, lamp(bright: 2)>`.
- Two radars: `aitna export glb deck.aitna --params '{"left_slot": "radar"}'`.

## Where it stops

- The choice is made when the design is built. It cannot change in a clip.
- **An option plays its own `animate` only in the shape that holds it.** If you put `deck` into a larger shape, the clip is empty today
  (AF-416). There, drive the joints with a `param` that you pass down: see [Legs that walk](legs-that-walk.md).

## Mistakes

```aitna wrong
param slot: Shape in <twin_gun, grey> = twin_gun  # E-SORT: an option of a `Shape` is a shape
```
