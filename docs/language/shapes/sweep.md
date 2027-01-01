---
title: Sweep
summary: Pull a flat profile along a path: pipes, cables, handles, frames, a horn that gets thin, a twisted bar, a spring.
heads: sweep
also: follow path, bevel object, curve to mesh, pipe, tube, taper, twist, helix, coil, spring, rail, extrude along path, linear_extrude twist, multisection, sweep2rail, hose, cable, wire, torus, handle, moulding, extrude along curve, donut, mitre, miter joint, picture frame, sharp corner, round join
---
# Sweep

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
`sweep(p) along r`. Names: `profile:` `scale:` `twist:` `up:` `corner:`.
<!-- end -->

## A pipe with a bend, and a ring

```aitna
swept_parts = shape {
  let route: Path = elbow(from: (0, 0, 0), via: (0, 0, 0.14), to: (0.16, 0, 0.14), fillet: 0.05)
  part pipe = sweep(annulus(0.016, 0.02)) along route
  part torus = sweep(disc(0.012)) along (circle(0.05)) |> move((-0.1, 0, 0.012))
}
```

A closed route gives a closed ring, so the second part is a torus.

## Which profile

| the profile | the result |
|---|---|
| a filled shape: `disc`, `quad`, `ngon`, `polygon` | a solid |
| `annulus(0.03, 0.04)` | a hollow pipe |
| an open line: `segment`, `polyline` | a ribbon with no thickness; `\|> thicken(0.004)` gives it a body |
| `point(0.05, 0, 0)` with `twist:` | a path: the helix, for a spring |

## A sharp corner

A `polyline` has sharp corners. `corner:` says what the bar does there:

```aitna
three_corners = shape {
  let knee: Path = polyline([(0, 0, 0), (0.2, 0, 0), (0.2, 0.2, 0)])
  let section: Surface = quad(0.05, 0.05)
  part frame = sweep(section) along knee
  part strap = sweep(section, corner: pivot) along knee |> move((0.35, 0, 0))
  part pipe = sweep(section, corner: fillet(0.08)) along knee |> move((0.7, 0, 0))
}
```

| `corner:` | what you get |
|---|---|
| `miter`, if you write nothing | the two legs meet in one slanted plane, as in a picture frame, and the bar keeps its width |
| `pivot` | the profile stops at the corner and turns about the route, so the outside is round; it needs a filled profile, such as `disc` |
| `fillet(0.08)` | the route gets an arc of that radius at each corner, as a bent pipe has; it uses `0.08 * tan(turn / 2)` of each leg |

If a leg is too short for its miter, the build stops and names the corner. Write `corner: pivot` or a small `fillet`.

## Rules

- **`scale:` takes one factor or a pair.** `{ s -> 1 - 0.85 * s }` makes the section smaller. `{ s -> (1 - 0.5 * s, 1) }` changes
  only its X. A scale of 0 at an end makes a point.
- **`twist:` is the angle at `s`**, in radians, and not the angle for each metre. `{ s -> pi * s }` is half a turn in all.
- **No decal and no part on the sides of a sweep with `scale:` or `twist:` yet.** The build stops. A `finish` of all sides works.
- **A disc does not show a twist.** For a spring, sweep a `point` first, and then a `disc` along that path.
- **On a steep rail the profile stands as you drew it**: its X is X. On a flatter rail its Y points up and its X points to the left
  of the travel. The limit is 25.8° from the vertical.
- **`up:` states the direction**: `sweep(quad(0.06, 0.02), up: (0, 1, 0)) along rail` keeps the Y of the profile toward +Y on the
  whole rail. Use it when one line makes bars in many directions, or when a `param` tilts the rail.
- **The section must fit the bend.** If it is wider than the tightest turn of the route, the build stops and prints that radius. Make
  the bend wider or the section smaller. A `catmull` with points close together turns much harder than it looks.
- **A route may cross itself.** A coil with turns that touch, or a knot, becomes one solid. The review says so with `I-SWEEP-MERGE`.

## A bar that a param tilts

When `lean` crosses the limit, this bar turns by 90° about its own axis between one value and the next. The review
finds that and names an `up:` that works:

```aitna warns W-FRAME-JUMP
lever = shape {
  param lean: angle in 0..60° = 10°
  part bar = sweep(quad(0.06, 0.02)) along segment((0, 0, 0), (0, 0.4 * sin(lean), 0.4 * cos(lean)))
}
```

With `sweep(quad(0.06, 0.02), up: (1, 0, 0))` it is quiet, and the bar keeps its side at each value. See also:
[Paths](paths.md), and [Loft](loft.md) for a section that changes its shape.

## Mistakes

```aitna wrong
part rod = sweep(quad(0.05, 0.05), up: (0, 0, 1)) along mast        # E-ARG: `up:` runs along the rail; write `(0, 1, 0)`
part bar = sweep(quad(0.05, 0.05), taper: 0.5) along mast           # E-ARG: the word is `scale:`
part bar = sweep(quad(0.05, 0.05), scale: (0.5, 0.5, 0.5)) along mast   # E-SORT: a section is flat, so a pair at most
part bar = sweep(quad(0.05, 0.05), mast)                                # E-ARG: write `sweep(quad(0.05, 0.05)) along mast`
part bar = sweep(quad(0.05, 0.05), corner: round) along mast            # E-ARG: the words are `miter`, `pivot` and `fillet(r)`
part bar = sweep(disc(0.01)) along (disc(0.05))                         # N-RAIL-SURFACE: the rail is a line: `circle(0.05)`
```
