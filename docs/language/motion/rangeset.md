---
title: Joints that never move together
summary: `rangeset` says which joints move together, so that the review does not report a clash of two arms that never meet.
heads:
picture: none
also: configuration space, work envelope, interlock, allowed poses, self collision, workspace, joint limits, robot modes, mechanism review
---
# Joints that never move together

`aitna review --tier=mechanism FILE` moves all joints together, each one through its full range. For a crane this is right. A robot with two
arms gets a clash that never happens. A `rangeset` tells the review which joints work together.

```aitna
let steel: Material = material(base_colour: (0.6, 0.62, 0.65), metallic: 0.8, roughness: 0.35)

saw = shape {
  param blade_out: ratio in 0..1 = 0
  part post = cyl(0.03, 0.2) |> move((0, 0, 0.1))
  part boom = box((0, -0.02, 0.21), (0.3, 0.02, 0.25))
  part blade = box((0.24, -0.006, 0.222), (0.31, 0.006, 0.238))
  part rack = box((0.36, -0.1, 0), (0.4, 0.1, 0.3))
  joint lift = hinge boom to: (axis(segment((0, 0.05, 0.23), (0, -0.05, 0.23)))) -> l: angle in 0..90° rest: 0
  joint slide_out = slide blade on lift to: (segment((0, 0, 0), (0.15, 0, 0))) -> s = blade_out
  finish all with: steel
  rangeset cut = [blade_out, lift over 45°..90°]
  rangeset park = [lift, blade_out = 0]
  rangeset service = [blade_out, lift = 90°]
}
```

`over` gives a joint a part of its range, and `=` holds it: in `service` the boom stands upright while the blade moves.

The blade hits the rack when the boom lies flat. The program says that the blade comes out only with the boom up, so this is no fault:

```aitna warns I-REACH
rangeset all_that_i_use = [blade_out, lift over 45°..90°]
```

## Rules

- A `rangeset` stands in the body of a `shape`. Its joints take each value of their ranges, in each combination. The others are at rest.
- An entry is a joint or a `param`: `lift` takes the full range, `lift over 45°..90°` a part of it, and `lift = 45°` holds it. A value can be an
  expression, `lift = 0.5 * open_angle`.
- **A joint of a shape inside a part** has the name of the part first: `left.swing`. See [Move a joint of a ready-made part](instance-joints.md).
- **For a joint that follows a `param`, write the `param`**: `blade_out`, not `slide_out`.
- **A clash in a set is `W-CLASH`**, and the message names the set. Clips are tested too, as before.
- **A clash that only another combination has is `I-REACH`**: one line with the number of pairs and the largest group. It is no fault, but read it one time. Add
  `--json --list-reach` to get the pairs, in one entry for each two joints that bring them together: two arms are one entry. The order does
  not change between two runs, so you can compare the lists before and after an edit.
- **A joint in no set is tested alone,** through its full range. A joint in a set is tested in its sets, and not alone.
- **With no `rangeset`, the review tests all joints together.** So write none for a crane or a machine where each joint can move at each time.
- **A smaller range hides a clash and does not repair it.** Write `over` only when something in the real machine stops the joint there.
- The sets change the review alone. The export and the sliders of the editor do not read them.

See also: [Do the parts hit each other?](check-the-motion.md), [Clips](../export/clips.md).

## Mistakes

```aitna wrong
rangeset bad = [slide_out]                # E-NAME: it follows a param, so write `blade_out`
rangeset bad = [lift over 0..120°]        # E-ARG: `lift` stops at 90°
rangeset bad = [lift, lift = 45°]         # E-ARG: one range or one value for each joint
rangeset bad = [arm]                      # E-NAME: no joint has this name
rangeset cut = [lift]                     # E-NAME: a set with this name exists
rangeset bad = [left.shoulder]            # E-NAME: no part has the name `left`
rangeset bad = lift                       # E-PARSE: write a list, `[lift]`
```
