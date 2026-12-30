---
title: Struts between places
summary: Join two rings or rows of places with bars: trusses, towers, cages.
heads: connect strut
also: truss, lattice, scaffold, frame, beam, cage, space frame, bars between points
---
# Struts between places

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

strut_tower = shape {
  let low: FrameSet = ring(count: 6, radius: 0.1)
  let high: FrameSet = ring(count: 6, radius: 0.06, at: (0, 0, 0.18), start: 30°)
  let legs: Solid = weld(connect(low, high) with strut(cyl, 0.008))
  let base: Solid = sweep(disc(0.006)) along (circle(0.1))
  let crown: Solid = sweep(disc(0.006)) along (circle(0.06)) |> move((0, 0, 0.18))
  part tower = weld([legs, base, crown])
  finish tower with: orange
}
```



## Mistakes

```aitna wrong
part bad = connect(low, high) with cyl(0.01, 0.1)         # E-ARG: `strut(cyl, 0.01)`
part bad = connect([low, high]) with strut(cyl, 0.01)    # E-ARG: two arguments, `connect(low, high)`
```
