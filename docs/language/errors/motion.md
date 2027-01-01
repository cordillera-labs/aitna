---
title: Errors: joints and animation
summary: A motion that does nothing, stops, tears the model apart or makes a very long clip.
heads:
codes: I-MOUNT I-RIG I-TRAVEL-SEG I-COUPLE I-ANIM-LCM W-ANIM-CLIP W-ANIM-KEYS
picture: none
also: animation not working, does not move, clip empty, loop jumps, rig broken, part left behind, joint error, keyframes
---
# Errors: joints and animation

Search this page for the code. A line stands alone in the first program, and the text after `#` is the repair.

```aitna
turret = shape {
  param sweep_angle: angle in 0..tau = 0
  part base = cyl(0.1, 0.04) |> move((0, 0, 0.02))
  part head = box((-0.05, -0.05, 0.041), (0.05, 0.05, 0.1))
  part gun = box((-0.01, 0.0505, 0.06), (0.01, 0.2, 0.08))
  joint yaw = spin head to: (axis((0, 0, 1))) -> a = sweep_angle
  joint pitch = hinge gun on yaw to: (axis(segment((-0.01, 0.05, 0.07), (0.01, 0.05, 0.07)))) -> up_angle: angle in 0..0.8 rest: 0.2
  animate sweep_angle loop period: 4
}
```

## One line

```aitna wrong
joint bad = hinge base to: (axis((0, 0, 1))) -> c: distance in 0..1     # E-DOF: a hinge turns, so its value is an `angle`
joint bad = spin base to: (axis((0, 0, 1))) -> c = up_angle             # E-DOF-DRIVER: a joint is not a value; let both read one `param`
joint bad = slide base to: (arc((0, 0, 0), 1, 0, 1)) -> s: ratio in 0..1  # I-TRAVEL: a slide goes straight; for a curve, write `travel`
animate pitch over 0..0.8 pingpong period: 2                            # I-ANIM-OVER: this is the full range already; leave `over` out
joint tip = hinge base to: (axis((1, 0, 0))) -> sweep_angle: angle in 0..0.1 rest: 0   # I-ANIM-NAME: `animate sweep_angle` plays the `param`; give this value a name of its own
animate pitch pingpong                                                  # W-ANIM-PERIOD: give the time, `period: 2`
animate base loop period: 1                                             # E-NAME: animate a joint or a `param`, not a part
part bad = cube(0.3) ∖ cyl(0.1 + 0.01 * sweep_angle, 1)                # E-ANIM: a piece of a `∖` cannot change its size in a clip
```

## Nothing moves

```aitna wrong W-ANIM-DEAD
param ghost: angle in 0..tau = 0
animate ghost loop period: 4                    # nothing reads `ghost`; use it in a joint, `-> c = ghost`
```

```aitna wrong I-INERT
flap = shape {
  param lift: angle in 0..1 = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to: (axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3   # write `-> a = lift`
}
fan = shape {
  part arms = chain(count: 4) of { flap() }
}
```

- **`E-ANIM`**: the motion moves one piece of a `∖`, and a GLB clip cannot show that. A clip moves, turns or scales whole parts, or it changes [a size](../motion/moving-size.md).
- **`E-ANIM` for two lines that move one joint**: animate its params, as many as you like, or the joint itself, and not both. Outside a `clip`, the lines need one mode: all `once`, or none.
- **`E-ANIM-TARGET`**: the export measured the clip, and it is too far from the exact form. The message gives the part and the distance.

```aitna wrong E-ANIM
param open_by: distance in 0..0.03 = 0.01
part box_with_slot = cube(0.1) ∖ (cube((0.02, 0.2, 0.2)) |> move((open_by, 0, 0))) |> move((0.5, 0, 0))   # make the moving piece a part
animate open_by pingpong period: 2
```

- **`W-ANIM-MULTI`**: two `param` values move whole parts with no joint. The GLB has both, and a Blender render shows one. Use joints.

```aitna wrong W-ANIM-MULTI
param tilt: angle in -0.4..0.4 = 0
param roll_by: angle in 0..tau = 0
part dish = cyl(0.05, 0.01) |> rotx(tilt) |> rotz(roll_by) |> move((0.4, 0, 0))
animate tilt pingpong period: 2
animate roll_by loop period: 2
```

## A part stays behind

```aitna wrong I-CARRY
part flag = cube(0.02) |> move((head @ center).origin + (0, 0, 0.0405))    # it reads the place of `head` and does not ride it; `attach` it
```

- **`I-MOUNT`**: two joints use the same sizes, but one does not ride the other. Write `on`: `hinge gun on yaw to: …`.
- **`I-RIG`**, **`W-DETACH`**: a `param` moves copies of a limb with no joint, so they can leave the body. Put the limb in a `shape` with a joint.

```aitna wrong W-DETACH
walker = shape {
  param ph: angle in 0..tau = 0
  fn limb(t: angle): Solid = {
    let lift: distance = 0.1 * sin(t)
    result cube((0.04, 0.04, 0.4)) |> move((0, 0, lift))
  }
  part legs = place(ring(count: 4, radius: 0.3)) of { limb(ph) }
  part body = cyl(0.3, 0.1)
  animate ph loop period: 2
}
```

- **`I-TRAVEL-SEG`**: a long part on a curve cuts the bend. Make it from short parts.
- **`I-COUPLE`**: two equal parts have a joint value each. If they move together, let both read one `param`.

## The clip is too long

- **`I-ANIM-LCM`**: the periods meet again only after a long time: 1.1 and 3.4 seconds need 37.4. Take 1.2 and 3.6.
- **`W-ANIM-KEYS`**: a long clip gets fewer keys in each second. Two periods such as 2.38 and 1.51 meet again only after 359 s. Take 2.4 and 1.5, which meet after 12 s, or make the periods divide each other.
- **`W-ANIM-CLIP`**: `--clip` names a joint that does not exist, or a joint is in no `--clip` and so not in the file. See
  [Clips](../export/clips.md).

See also: [Start and time a motion](../motion/animate.md), [Do the parts hit each other?](../motion/check-the-motion.md).
