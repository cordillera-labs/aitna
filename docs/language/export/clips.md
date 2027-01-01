---
title: Clips
summary: `clip` gives a motion a name of its own, so that a game can play it alone. Set how many keys it gets.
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
  clip search = {
    animate swing loop period: 6
    animate drop over 0..0.2 pingpong period: 3
  }
  clip lower = { animate drop once period: 2 }
  clip raise = { animate drop over 1..0 once period: 1 }
}
```

The file has three clips, `search`, `lower` and `raise`. A `clip` stands in the body of a `shape`, between `{` and `}`, with one `animate` on each line.

## Rules

- **One joint can move in many clips**, each time in another way: `lower` goes down in 2 seconds, and `raise` goes up in 1.
- **A joint that a clip does not name is at rest in it**, when the clip plays alone. The arms of a robot do not hit each other when
  no clip moves both, and `aitna review` plays the clips one after the other.
- `over` can go down, `over 1..0`. With no `over`, the motion takes the full range.
- **One `once` line makes a clip that plays one time.** It ends with its longest `once` line. A `loop` or a `pingpong` in it runs until then. A
  clip with no `once` line repeats.
- **An `animate` outside the clips goes into the clip `loop`, or into `once`.** `loop` is for what always runs, as a fan: start it together with each other
  clip. A joint moves in the clips or outside them, not both.

```aitna warns I-ANIM-ONCE
clip nod = { animate drop over 0..0.5 once period: 1 }
```

- **A model inside a model brings its clips.** `part tool = gripper()` with a `clip grab` in `gripper` gives the clip `tool__grab`. The copies of one row
  play together. When two parts are a `gripper()` and a clip moves a `param` of it, give each part its own param: `gripper(open: q)`.
- **A clip that repeats is as long as all its periods together need.** 6 and 3 seconds give 6. 1.1 and 3.4 seconds give 37.4: choose periods that divide each other.
- The export writes 24 keys for each second. `--keys-per-second 12` makes a smaller file, and `--keys 48` gives an exact number. A jump of `steps(…)` keeps its place, and so does a corner such as the end of `min(1, 3 * open)`.
- **Do not repeat a clip that plays one time.** glTF has no word for that, so the file says it in the `extras` of the clip: `aitna_playback: once`.
- `--clip` on the command line makes other clips from the same lines, and the clips of the program are then not in the file. A joint in no
  `--clip` is not in the file either, and the export says so with `W-ANIM-CLIP`:

```sh
aitna export glb crane.aitna -o crane.glb --clip turn=swing
```

- The pose at rest is the pose of `rest:`. An engine shows it when no clip plays.
- A clip moves, turns and scales whole parts. It can also change a size, as morph targets: see [A size that moves](../motion/moving-size.md).
- **The editor and the viewer play one clip at a time.** Choose it in the list of the channels, or beside the clock of the viewer.

See also: [One motion after the other](sequences.md), [Start and time a motion](../motion/animate.md), [Errors: joints and animation](../errors/motion.md).

## Mistakes

```aitna wrong
clip turn { animate swing loop period: 6 }     # E-PARSE: write the `=`, `clip turn = { … }`
clip loop = { animate swing once period: 6 }   # E-NAME: `loop` and `once` are the names of the motion outside the clips
animate drop loop period: 3                    # E-ANIM: `drop` moves in the clips; put this line in a clip too
animate jib loop period: 2                     # E-NAME: animate the joint, `swing`
animate drop pingpong period: 3 rate: 2        # E-ANIM: give the time one way, `period:` or `rate:`
```
