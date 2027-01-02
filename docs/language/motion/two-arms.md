---
title: A machine with two arms
summary: Clips, a `sequence` and a `rangeset` on one machine: which joints work together, and what they do one after the other.
heads:
picture: none
also: robot, dual arm, loader, work cycle, choreography, state machine, machine modes, pick and place
---
# A machine with two arms

Each arm swings over the table, and they never do it together. Three statements say three different things:

| statement | what it says |
|---|---|
| `clip` | one motion |
| `sequence` | motions one after the other |
| `rangeset` | which joints work together, for the review alone |

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

loader = shape {
  part table = cyl(0.2, 0.1) |> move((0, 0, 0.05))
  part posts = linear(count: 2, offset: (0.8, 0, 0), at: (-0.4, 0, 0.1)) of { cyl(0.03, 0.2) }
  part left = box((-0.42, -0.02, 0.2), (-0.38, 0.45, 0.23))
  part right = box((0.38, -0.02, 0.2), (0.42, 0.45, 0.23))
  joint left_swing = hinge left to: (axis(segment((-0.4, 0, 0.23), (-0.4, 0, 0.2)))) -> l: angle in 0..90° rest: 0
  joint right_swing = hinge right to: (axis(segment((0.4, 0, 0.2), (0.4, 0, 0.23)))) -> r: angle in 0..90° rest: 0
  finish all with: grey
  finish [left, right] with: orange

  rangeset load = [left_swing, right_swing = 0]
  rangeset unload = [right_swing, left_swing = 0]

  clip left_in = { animate left_swing once period: 1 }
  clip left_out = { animate left_swing over 90°..0 once period: 1 }

  sequence cycle = [
    left_in,
    left_out,
    { animate right_swing once period: 1 },
    { animate right_swing over 90°..0 once period: 1 },
  ]
}
```

The file has three animations: `left_in`, `left_out` and `cycle`.

## What the review tests

- **A `rangeset` is a promise of the author.** The review tests the joints inside each set together, and a clash there is `W-CLASH`. It does not test that your
  game or your robot keeps the promise.
- Clips and sequences are tested too. If two arms move together in one step, that is a clash also when no set has them both.
- A clash that no set and no clip states is one line, `I-REACH`. Here it says that the two arms can meet:

```aitna warns I-REACH
rangeset hold = [left_swing, right_swing = 0]
```

See also: [Joints that never move together](rangeset.md), [One motion after the other](../export/sequences.md), [Clips](../export/clips.md).

## Mistakes

```aitna wrong
rangeset both = [left_swing, right_swing]                                             # W-CLASH: together they meet over the table
sequence bad = [{ animate left_swing once period: 1 animate right_swing once period: 1 }]   # E-PARSE: one `animate` on each line
```
