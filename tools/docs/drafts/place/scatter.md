---
title: Scatter
summary: Spread parts over a face at random, the same way each time.
heads: scatter
also: random, greeble, particles, instances on faces, distribute points, foliage, grass, rocks, debris, noise placement
---
# Scatter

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



## Mistakes

```aitna wrong
part bad = scatter(count: 9, dist: random) on top of { sphere(0.01) }   # E-ARG: `jittered`, `poisson` or `voronoi`
part bad = scatter(60) on top of { sphere(0.01) }       # E-ARG: `count: 60`
```
