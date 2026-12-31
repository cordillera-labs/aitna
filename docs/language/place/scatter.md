---
title: Scatter
summary: Spread parts over a face at random, the same way each time.
heads: scatter
also: random, greeble, particles, instances on faces, distribute points, foliage, grass, rocks, debris, noise placement
---
# Scatter

`scatter` spreads parts over a face at random. The same `seed:` always gives the same picture.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

scattered_parts = shape {
  part ground = cube((0.36, 0.26, 0.02))
  surface top = planar(normal: (0, 0, 1)) on ground
  let pebble: Solid = sphere(0.012) |> scale((1, 0.8, 0.6))
  let post: Solid = disc(0.005) |> extrude(0.03)
  part litter = scatter(count: 60, dist: poisson, seed: 4, yaw: free, scale: (0.6, 1.4)) on top of [pebble, pebble, post]
  finish ground with: grey
  finish litter with: orange
}
```

![A grey plate with orange pebbles and small posts spread over it](../images/place-scatter.webp)

<!-- signature scatter -->
`scatter(count: 9) on s of { … }`. Names: `count:` `density:` `seed:` `scale:` `yaw:` `dist:` `by:`.
<!-- end -->

## Rules

- **A list is a mix.** Write a shape two times to get more of it, as the program does with the pebble.
- `dist: poisson` keeps the copies apart, `voronoi` spreads them very evenly, and `jittered` is a loose grid.
- `count:` is a target. With `poisson`, you get fewer copies when there is no more room.
- `yaw: free` turns each copy, and `scale: (0.6, 1.4)` sets the smallest and the largest size.
- The origin of a copy lands on the face. A ball sinks in by half. To stand a part on the face, build it up from z = 0.
- Use a new `seed:` until you like the result. It is a whole number. For a slider, declare `param k: index in 0..9 = 0`.

See also: [Each copy different](each-copy-different.md).

## Mistakes

```aitna wrong
part bad = scatter(count: 9, dist: random) on top of { sphere(0.01) }   # E-ARG: `jittered`, `poisson` or `voronoi`
part bad = scatter(60) on top of { sphere(0.01) }       # E-ARG: `count: 60`
```
