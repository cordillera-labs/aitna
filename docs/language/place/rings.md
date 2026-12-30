---
title: Rings
summary: Repeat a part round a circle: bolts, spokes, teeth, chairs.
heads: ring radial place
also: circular pattern, polar array, polar pattern, radial array, spokes, bolt circle, gear teeth, around an axis
---
# Rings

`ring` gives places round a circle, and each copy points away from the middle.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

ringed_parts = shape {
  part flange = disc(0.12) |> extrude(0.01)
  surface top = planar(normal: (0, 0, 1)) on flange
  part bolts = ring(count: 8, radius: 0.1) on top of { prism(6, 0.008, 0.012) |> move((0, 0, 0.006)) }
  part star = place(ring(count: 5, radius: 0.02)) of { box((0, -0.006, 0.01), (0.055, 0.006, 0.03)) }
  finish all with: grey
  finish bolts with: orange
}
```

![A grey flange with eight orange bolts near its edge and a star with five arms in the middle](../images/place-rings.webp)

<!-- signature ring -->
`ring(count: 6, radius: 1) of { … }`. Names: `count:` `radius:` `start:` `at:` `facing:` `by:`.
<!-- end -->
<!-- signature radial -->
`radial(count: 6, radius: 1) of { … }`. Names: `count:` `radius:` `start:` `at:` `facing:` `by:`.
<!-- end -->
<!-- signature place -->
`place(frames) of { … }`. Names: `by:`.
<!-- end -->

## Rules

- **On a face**: `ring(count: 8, radius: 0.1) on top of { … }`. The middle of the ring is the middle of the face.
- **In space**: `radial(count: 5, radius: 0.02) of { … }`, or `place(ring(…)) of { … }`. They lie flat, round the Z axis.
- The X axis of each copy points outward. So draw a spoke along +X.
- `start: 30°` turns the whole ring.
- `ring(…)` alone is only places. It needs `of { … }`, or a `place` round it.
- For a ring round another axis, turn the result: `weld(radial(…) of { … }) |> rotx(90°)`.

See also: [Struts between places](connect.md), [Each copy different](each-copy-different.md).

## Mistakes

```aitna wrong
part bad = ring(count: 6, radius: 0.1)                 # W-FRAMESET-PART: these are places only; add `of { … }`
part bad = map(ring(count: 6, radius: 0.1)) of { sphere(0.01) }   # E-SORT: `place(ring(…))`
part bad = radial(count: 6, radius: 0.1, axis: x) of { sphere(0.01) }   # E-ARG: for another axis, `place(ring(…, at: …))`
```
