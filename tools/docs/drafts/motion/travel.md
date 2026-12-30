---
title: Along a curve
summary: A part follows a path and turns with it: a train, a chain, a belt.
heads:
also: follow path, curve modifier, track, conveyor, roller coaster, tram, belt, chain, motion path
---
# Along a curve

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

fn oval(): Path = catmull([(0.2, 0, 0.01), (0.12, 0.13, 0.01), (-0.1, 0.12, 0.01), (-0.2, 0, 0.01),
  (-0.08, -0.1, 0.01), (0.1, -0.13, 0.01), (0.2, 0, 0.01)])

wagon = shape {
  param place: ratio = 0
  # +Z of the part goes along the path, and +Y is up
  part car = box((-0.014, 0.006, -0.02), (0.014, 0.034, 0.02)) |> bevel(0.003)
  joint ride = travel car to: (oval()) -> t = place
  finish car with: orange
}

toy_train = shape {
  param drive: ratio in 0..1 = 0
  part rail = sweep(disc(0.005)) along (oval())
  part wagons = map(count: 4) of { i: index -> wagon(place: drive + i * 0.055) }
  finish rail with: grey
  animate drive loop period: 6
}
```

## Mistakes

```aitna wrong
joint bad = travel rail to: (oval()) -> t: angle in 0..1  # W-DOF-UNITS: the place on a path is a `ratio`
```
