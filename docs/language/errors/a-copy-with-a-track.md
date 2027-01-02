---
title: A copy with a track
summary: Move, turn, mirror or scale a copy of a shape with a `travel` joint, and what to do instead of an uneven scale.
heads:
also: instance of a railway, scaled path, stretched curve, non-uniform scale, wagon leaves the rail, W-RAIL-SCALE
---
# A copy with a track

A shape can have a part that rides on a path. You can place copies of that shape as you like: each copy keeps its own part on
its own track. Only a scale that is different along X, Y and Z bends the track into another curve.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

ride = shape {
  param place: ratio = 0
  param thick: ratio = 1
  let track: Path = catmull([(0.4, 0, 0.01), (0.26, 0.24, 0.01), (0, 0.3, 0.01), (-0.26, 0.24, 0.01), (-0.4, 0, 0.01), (-0.26, -0.24, 0.01), (0, -0.3, 0.01), (0.26, -0.24, 0.01), (0.4, 0, 0.01)])
  part rail = sweep(disc(0.008) |> scale((thick, 1, 1))) along track
  part car = box((-0.03, 0.01, -0.025), (0.03, 0.06, 0.025)) |> bevel(0.006)
  joint run = travel car to: track -> t = place
  finish rail with: grey
  finish car with: orange
}

fairground = shape {
  param drive: ratio in 0..1 = 0.1
  part small = ride(place: drive)
  part large = ride(place: drive + 0.5) |> scale(1.8) |> rotz(0.5) |> move((1.3, 0.2, 0))
  part flat_rail = ride(place: drive + 0.2, thick: 2.5) |> move((0, 0.8, 0))
  animate drive loop period: 6
}
```

![Three oval tracks with an orange car on each: a small one, a large turned one, and one with a wide rail](../images/errors-a-copy-with-a-track.webp)

## Why it works

- **`move`, a turn, a mirror and `scale(1.8)` keep the form of the track.** The car, its speed and its direction follow.
- **An uneven size goes into the shape.** `thick` makes the profile of the rail wider, and the path stays the same.

## Where it stops

- `scale((2, 1, 1))` of a curved track makes a new curve. The car then has the right form and place only when nothing moves, and the
  review says so. A track that is one straight line can take each scale.

## Mistakes

```aitna wrong
part small = ride(place: drive) |> scale((2, 1, 1))   # W-RAIL-SCALE: scale by one number, or make the profile wider inside the shape
```
