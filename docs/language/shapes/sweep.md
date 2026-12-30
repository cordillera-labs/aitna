---
title: Sweep along a path
summary: A flat profile that runs along a path: a pipe, a horn that gets thin, a twisted bar, a spring.
heads: sweep
also: follow path, bevel object, curve to mesh, pipe, tube, taper, twist, helix, coil, spring, rail, extrude along path, linear_extrude twist, multisection, sweep2rail
---
# Sweep along a path

`sweep(profile) along rail` moves a flat shape along a path. `scale:` and `twist:` change it on the way: they
are functions of `s`, and `s` goes from 0 at the start of the rail to 1 at its end.

```aitna
let bone: Material = material(base_colour: (0.62, 0.5, 0.33), roughness: 0.45)
let iron: Material = material(base_colour: (0.07, 0.075, 0.085), metallic: 0.9, roughness: 0.4)
let slate: Material = material(base_colour: (0.09, 0.1, 0.12), roughness: 0.7)

three_sweeps = shape {
  let mast: Path = segment((0, 0, 0), (0, 0, 0.3))
  let curl: Path = catmull([(0, 0, 0), (0, 0, 0.09), (0.05, 0, 0.17), (0.13, 0, 0.17), (0.16, 0, 0.1)])
  let coil: Path = sweep(point(0.05, 0, 0), twist: { s -> 5 * tau * s }) along mast
  part horn = sweep(disc(0.035), scale: { s -> 1 - 0.85 * s }) along curl |> move((0.1, 0, 0.0015))
  part bar = sweep(quad(0.05, 0.05), twist: { s -> pi * s }) along mast
  part spring = sweep(disc(0.008)) along coil |> move((-0.2, 0, 0.009))
  part base = box((-0.29, -0.08, -0.03), (0.31, 0.08, 0))
  finish horn with: bone
  finish bar with: iron
  finish spring with: iron
  finish base with: slate
}
```

![A horn that curls over and gets thin, a square bar with half a turn, and a spring, on a dark base](../images/shapes-sweep.webp)

<!-- signature sweep -->
`sweep(p) along r`. Names: `profile:` `scale:` `twist:` `up:`.
<!-- end -->

## Which profile

| the profile | the result |
|---|---|
| a filled shape: `disc`, `quad`, `ngon`, `polygon` | a solid |
| `annulus(0.03, 0.04)` | a hollow pipe |
| an open line: `segment`, `polyline` | a ribbon with no thickness |
| `point(0.05, 0, 0)` with `twist:` | a path: the helix, for a spring |

## Rules

- **`scale:` takes one factor or a pair.** `{ s -> 1 - 0.85 * s }` makes the section smaller. `{ s -> (1 - 0.5 * s, 1) }` changes
  only its X. A scale of 0 at an end makes a point.
- **`twist:` is the angle at `s`**, in radians, and not the angle for each metre. `{ s -> pi * s }` is half a turn in all.
- **A disc does not show a twist.** For a spring, sweep a `point` first, and then a `disc` along that path.
- **On a steep rail the profile stands as you drew it**: its X is X. On a flatter rail its Y points up. The limit is 25.8° from
  the vertical.
- **`up:` states the direction**: `sweep(quad(0.06, 0.02), up: (0, 1, 0)) along rail` keeps the Y of the profile toward +Y on the
  whole rail. Use it when one line makes bars in many directions, or when a `param` tilts the rail.
- A bend that is tighter than the profile is an error, because the wall would go through itself.

## A bar that a param tilts

When `lean` crosses the limit, this bar turns by 90° about its own axis between one value and the next. The review
finds that and names an `up:` that works:

```aitna warns W-FRAME-JUMP
lever = shape {
  param lean: angle in 0..60° = 10°
  part bar = sweep(quad(0.06, 0.02)) along segment((0, 0, 0), (0, 0.4 * sin(lean), 0.4 * cos(lean)))
}
```

With `up: (1, 0, 0)` it is quiet, and the bar keeps its side at each value:

```aitna
lever = shape {
  param lean: angle in 0..60° = 10°
  part bar = sweep(quad(0.06, 0.02), up: (1, 0, 0)) along segment((0, 0, 0), (0, 0.4 * sin(lean), 0.4 * cos(lean)))
}
```

## Mistakes

```aitna wrong
part bar = sweep(quad(0.05, 0.05), up: (0, 0, 1)) along mast        # E-ARG: `up:` runs along the rail; write `(0, 1, 0)`
part bar = sweep(quad(0.05, 0.05), taper: 0.5) along mast           # E-ARG: the word is `scale:`
part bar = sweep(quad(0.05, 0.05), scale: (0.5, 0.5, 0.5)) along mast   # E-SORT: a section is flat, so a pair at most
```
