---
title: Clips
summary: Put the motion into one clip or into several with their own names, and set how many keys they get.
heads:
picture: none
also: animation clip, action, NLA, keyframes, fps, walk cycle, idle, Animator, AnimationMixer, AnimationPlayer, export animation, bake animation
---
# Clips

A clip is a piece of motion with a name that an engine plays.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

crane = shape {
  part mast = cyl(0.03, 0.5) |> move((0, 0, 0.25))
  part jib = box((-0.03, -0.03, 0.501), (0.03, 0.4, 0.54))
  part hook = cyl(0.012, 0.1) |> move((0, 0.36, 0.44))
  joint swing = spin jib to: (axis(segment((0, 0, 0.5), (0, 0, 0.54)))) -> a: angle in 0..tau rest: 0
  joint drop = slide hook on swing to: (segment((0, 0, 0), (0, 0, -0.25))) -> s: ratio in 0..1 rest: 0
  finish all with: grey
  animate swing loop period: 6
  animate drop pingpong period: 3
}
```

**With no option**, all that repeats goes into one clip with the name `loop`, and all that is `once` into a clip `once`.

**For clips of your own**, name each one and its joints:

```sh
aitna export glb crane.aitna -o crane.glb --clip turn=swing --clip lift=drop --clip work=swing,drop
```

## Rules

- **A joint that is in no `--clip` is not in the file.** The export says so with `W-ANIM-CLIP`.
- `--clip` takes the name of a joint, or of a `param` that you animate.
- **The clip is as long as all its periods together need.** 6 and 3 seconds give 6. 1.1 and 3.4 seconds give 37.4: choose periods that divide each other.
- The export writes 24 keys for each second. `--keys-per-second 12` makes a smaller file, and `--keys 48` gives an exact number. A jump of `steps(…)` keeps its place, and so does a corner such as the end of `min(1, 3 * open)`.
- **Do not repeat the clip `once`.** glTF has no word for that, so the file says it in the `extras` of the clip: `aitna_playback: once`.
- The pose at rest is the pose of `rest:`. An engine shows it when no clip plays.
- A clip moves, turns and scales whole parts. It can also change a size, as morph targets: see [A size that moves](../motion/moving-size.md).

See also: [Start and time a motion](../motion/animate.md), [Errors: joints and animation](../errors/motion.md).

## Mistakes

```aitna wrong
animate jib loop period: 2                     # E-NAME: animate the joint, `swing`
animate drop pingpong period: 3 rate: 2        # E-ANIM: give the time one way, `period:` or `rate:`
animate drop once period: 1                    # E-ANIM: `drop` has an `animate` already; write one line for each
```
