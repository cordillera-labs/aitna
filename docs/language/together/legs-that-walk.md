---
title: Legs that walk
summary: One leg, copied and mirrored, with a phase for each copy, so that one clock makes the whole gait.
heads:
also: walk cycle, gait, hexapod, spider, insect, robot, crawler, rig, armature, driver, instance, symmetry, offset animation, phase, wave, array modifier
---
# Legs that walk

You draw one leg. A `linear` makes three, a `mirror` makes six, and the number of each copy moves its step by half a
turn. Then three feet are always on the ground.

```aitna
let shell_orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.3)
let dark_metal: Material = material(base_colour: (0.06, 0.065, 0.07), metallic: 0.8, roughness: 0.4)

# One leg, on the +X side, with its hip at the origin. `gait` is its only input.
leg = shape {
  param gait: angle = 0
  let knee: Vec3 = (0.16, 0, 0.09)
  let hip_line: Frame = frame(origin: (0, 0, 0), normal: (0, -1, 0))
  let knee_line: Frame = frame(origin: knee, normal: (0, -1, 0))
  part arm = hull([sphere(0.028), sphere(0.018) |> move(knee)])
  part shin = hull([sphere(0.022) |> move(knee), sphere(0.009) |> move((0.24, 0, -0.13))])
  joint swing = hinge arm to: (axis((0, 0, 1))) -> yaw = 0.22 * cos(gait)
  joint lift = hinge arm on swing to: hip_line.normal -> rise = 0.3 * max(sin(gait), 0)
  joint hold = hinge shin on lift to: knee_line.normal -> bend = -0.2 * max(sin(gait), 0)
  finish all with: dark_metal
}

walker = shape {
  param clock: angle in 0..tau = 0
  part body = sphere(0.1) |> scale((0.9, 2.3, 0.5))
  part legs = mirror(axis: x) of { side: index ->
    linear(count: 3, offset: (0, 0.15, 0), at: (0.07, -0.15, 0)) of { row: index ->
      leg(gait: clock + (row + side) * pi) } }
  finish body with: shell_orange
  animate clock loop period: 1.6
}
```

![Animation: an orange robot walks on six dark legs. Three legs lift while the other three push](../images/together-legs-that-walk.webp)

## Why it works

- **A `shape` with a `param` is a machine with one input.** Each joint of the leg follows `gait`, so one number gives the
  pose of the whole leg: forward and back with `cos`, up and down with `sin`.
- **Each copy gets its own input.** `row` is 0, 1, 2 and `side` is 0, 1. `(row + side) * pi` is a whole or a half turn, so
  a leg and its neighbours are always opposite. This is the gait of an insect, and no line names it.
- **`max(sin(gait), 0)` lifts the foot in one half of the step only.** In the other half the foot stays low and pushes.
- **A mirror copies the motion too.** The left legs swing forward when their input says forward. You write no minus sign.
- **`gait` has no `in lo..hi`**, because a copy gets more than one turn: `clock + 3 * pi`. With a domain, a value outside it stops
  the build.
- **The clock is a full turn**, so the end of the loop is its start.

## Change it

- More legs: `count: 4` and a longer body. The gait still alternates.
- A wave that runs along the body, as in a millipede: `leg(gait: clock + row * 2 * pi / 3 + side * pi)`.
- A slow walk: `period: 3`. A higher step: 0.5 in place of 0.3 in `lift`.
- Six legs round a round body:

```aitna
part body = sphere(0.1) |> scale((1, 1, 0.6))
part legs = place(ring(count: 6, radius: 0.08)) of { i: index -> leg(gait: clock + i * pi) }
```

## Where it stops

- The body walks on the spot. Move the ground, or move the model in the engine.
- The foot goes on an arc, so it slides a little. For a foot that stays on a point, calculate the angles from the
  position of the foot, as [`hexapod.aitna`](../../../aitna/eval/programs/hexapod.aitna) does.
- A `fn` cannot hold joints. A part that moves and that you copy is a `shape`.
- For the loop to close, the steps round a ring must add up to whole turns. The checker says `W-PHASE-SEAM` if not.

## Mistakes

```aitna wrong
part foot = sphere(0.03) ∪ cube(0.02 + 0.01 * clock)                   # E-ANIM: a piece of a `∪` cannot change its size in a clip; make it a part
part more = map(ring(count: 6, radius: 0.1)) of { leg() }              # E-INSTANCE: a ring needs `place(…)`; `map` takes a count
part ring_of_legs = place(ring(count: 5, radius: 0.1)) of { i: index -> leg(gait: clock + i * pi) }   # W-PHASE-SEAM: five half turns do not close; use an even count
```
