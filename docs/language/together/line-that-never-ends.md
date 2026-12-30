---
title: A line that never ends
summary: Copies at equal distances on a closed path, so that a short clip looks like a machine that never stops.
heads:
also: conveyor, belt, carousel, bottling line, sushi train, tank track, seamless loop, loop trick, chain, assembly line
---
# A line that never ends

Sixteen bottles go round. Each one moves only to the place of the next one, and then the clip starts again.

```aitna
let steel: Material = material(base_colour: (0.35, 0.37, 0.4), metallic: 0.7, roughness: 0.4)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let green: Material = material(base_colour: (0.02, 0.16, 0.06), roughness: 0.15)

# a flat loop: the last point is the first one
fn track(): Path = catmull([(-0.12, -0.06, 0), (0, -0.08, 0), (0.12, -0.06, 0), (0.18, 0, 0), (0.12, 0.06, 0), (0, 0.08, 0),
  (-0.12, 0.06, 0), (-0.18, 0, 0), (-0.12, -0.06, 0)])

# +Z of the part goes along the path, and +Y is up
bottle = shape {
  param place: ratio = 0
  let glass: Solid = (cyl(0.014, 0.044) |> move((0, 0, 0.026))) ∪ (cone(radius_base: 0.014, height: 0.016, radius_top: 0.005) |> move((0, 0, 0.056)))
    ∪ (cyl(0.005, 0.016) |> move((0, 0, 0.07)))
  let way: Path = track()
  part body = glass |> rotx(-90°, about: origin)
  part cap = cyl(0.0065, 0.008) |> rotx(-90°) |> move((0, 0.0821, 0))
  joint ride = travel body to: way -> t = place
  joint ride_cap = travel cap to: way -> t = place
  finish body with: green
  finish cap with: orange
}

bottling_line = shape {
  param drive: ratio in 0..1 = 0
  let many: count = 16
  part belt = sweep(quad(0.036, 0.006)) along (track())
  # while `drive` goes from 0 to 1, each bottle goes only to the place of the next one
  part bottles = map(count: many) of { i: index -> bottle(place: (i + drive) / many) }
  finish belt with: steel
  animate drive loop period: 0.8
}
```

![Animation: green bottles with orange caps go round on a flat oval belt](../images/together-line-that-never-ends.webp)

## Why it works

- **All copies are the same, so nobody sees the jump.** After one step, bottle 3 stands where bottle 4 stood.
- `place: (i + drive) / many` puts the copies at equal distances and moves all of them by one distance.
- **On a closed path the value goes round**, so the last bottle goes to the place of the first one.
- The clip is 0.8 seconds long. A full round takes 16 times that, and the file does not hold it.
- `belt` and the joints use the same `track()`. If you change its points, both follow.

## Change it

- More bottles: change `many`. The distances follow.
- Another speed: change `period:`. The step stays one place.
- The same trick makes the links of a chain, the tread of a tank, or the steps of an escalator.

## Where it stops

- Each copy must look the same. With one red bottle, use `drive in 0..1` for the whole round: `i / many + drive`, and a longer `period:`.
- `travel` needs a path that is almost level: see [Along a curve](../motion/travel.md).

## Mistakes

```aitna wrong
part bad = map(count: 3) of { i: index -> bottle(spot: i / 3) }  # E-NAME: the `param` is `place`
```
