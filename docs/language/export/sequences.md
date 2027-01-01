---
title: One motion after the other
summary: `sequence` plays clips one after the other in one animation: a door opens, and then the leg swings out.
heads:
picture: none
also: timeline, choreography, chain animations, then, order, delay, wait, landing gear, state transition, cutscene, montage
---
# One motion after the other

A [clip](clips.md) plays its lines together. A `sequence` plays clips one after the other, and it is one animation of the file.

```aitna
let steel: Material = material(base_colour: (0.6, 0.62, 0.65), metallic: 0.7, roughness: 0.35)

gear = shape {
  part bay = box((-0.09, -0.24, 0.02), (0.09, 0.1, 0.04))
  part door = box((-0.092, -0.24, 0), (-0.09, 0.1, 0.018))
  part leg = cyl(0.012, 0.2) |> move((0, 0, -0.09))
  joint door_hinge = hinge door to: (axis(segment((-0.09, 0, 0.018), (-0.09, 0.1, 0.018)))) -> d: angle in 0..80° rest: 0
  joint leg_hinge = hinge leg to: (axis(segment((-0.1, 0, 0), (0.1, 0, 0)))) -> l: angle in 0..90° rest: 0
  finish all with: steel

  sequence extend = [
    { animate door_hinge once period: 1 },
    { animate leg_hinge over 90°..0 once period: 2 ease: sine.inOut },
  ]
  sequence retract = [
    { animate leg_hinge once period: 2 ease: sine.inOut },
    { animate door_hinge over 80°..0 once period: 1 },
  ]
}
```

The file has two animations of 3 seconds, `extend` and `retract`.

## Rules

- A `sequence` stands in the body of a `shape`. A step is a block of `animate` lines, or the name of a `clip`.
- **A joint stands at its first value from the start.** In `extend` the leg is folded while the door opens, because its first step starts at 90°. In
  `retract` the door is open from the start.
- **After its step, a joint holds its end.** The door stays open while the leg comes out. A joint that no step names is at rest.
- **A range is a place and no distance.** `over 90°..0` starts at 90° in each sequence. Say where a motion starts with `over`, also when the step
  before left the joint there.
- **A jump is `W-ANIM-JUMP`**: a step starts a joint at another value than the one that it has.
- **A step must end.** One of its lines is `once`. A `loop` in it runs until then: a wheel can turn while the leg goes up.
- **A step with no name is only in its sequence.** A named clip is an animation of its own too, also when a sequence uses it. One clip can
  stand in a list two times.
- To wait, make a step that moves nothing: `{ animate door_hinge over 80°..80° once period: 0.5 }`.
- Two steps cannot overlap. Put lines that run together in one step.
- **Do not repeat a sequence.** It plays one time, as a clip with a `once` line, and holds its end. The export says in `I-ANIM-ONCE` if a repeat would jump.

```aitna warns W-ANIM-JUMP
sequence jumps = [{ animate leg_hinge once period: 1 }, { animate leg_hinge once period: 1 }]    # write `over 90°..0` in step 2
```

**A jump on purpose** is a warning and no error, because it renders. Mark the line of the step that jumps. The comment
hides that one jump, and no other:

```aitna
sequence snap_shut = [
  { animate leg_hinge once period: 1 },
  { animate leg_hinge over 0..0 once period: 0.5 },  # aitna-ignore: W-ANIM-JUMP
]
```

See also: [Clips](clips.md), [Start and time a motion](../motion/animate.md).

## Mistakes

```aitna wrong
sequence bad = [extend, retract]                                     # E-ANIM: write the steps of the two here
sequence bad = [{ animate leg_hinge loop period: 1 }]                # E-ANIM: no line is `once`, so the step has no end
sequence bad = [fold]                                                # E-NAME: no clip has this name
sequence extend = [{ animate leg_hinge once period: 1 }]             # E-NAME: a sequence with this name exists
sequence bad = [animate leg_hinge once period: 1]                    # E-PARSE: put the line between `{` and `}`
```
