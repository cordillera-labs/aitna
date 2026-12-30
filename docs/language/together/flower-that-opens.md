---
title: A flower that opens
summary: One petal with a joint, copied in rings, where each ring starts a little later, from one `param`.
heads:
also: bloom, petals, stagger, delay, offset animation, sequence, radial array, iris, umbrella, solar panel, deploy, unfold
---
# A flower that opens

You make one petal with a hinge. Rings copy it, and the number of the ring says when it opens and how far.

```aitna
let pink: Material = material(base_colour: (0.75, 0.08, 0.16), roughness: 0.4)
let gold: Material = material(base_colour: (0.8, 0.42, 0.03), roughness: 0.5)
let leaf: Material = material(base_colour: (0.06, 0.2, 0.05), roughness: 0.5)

# One petal. It stands up when `spread` is 0, and lies down when it is 1.
petal = shape {
  param spread: ratio = 0
  param tall: distance = 0.1
  part blade = sphere(tall / 2) |> scale((0.06, 0.26, 1)) |> move((0, 0, tall / 2))
  joint fold = hinge blade to: (axis(segment((0, -0.01, 0), (0, 0.01, 0)))) -> a = 0.12 + 1.25 * spread
  finish blade with: pink
}

flower = shape {
  param bloom: ratio in 0..1 = 1
  let rings: count = 3
  part heart = sphere(0.007) |> move((0, 0, 0.012))
  part stem = cyl(0.006, 0.12) |> move((0, 0, -0.062))
  # ring 0 is outside. Each ring starts one fifth later than the ring before it.
  part petals = map(count: rings) of { ring_no: index ->
    radial(count: 7 - ring_no, radius: 0.028 - 0.008 * ring_no, start: ring_no * 25°) of {
      petal(tall: 0.1 - 0.016 * ring_no, spread: (1 - 0.28 * ring_no) * min(max(1.4 * bloom - 0.2 * ring_no, 0), 1)) } }
  finish heart with: gold
  finish stem with: leaf
  animate bloom pingpong period: 5 ease: sine.inOut
}
```

![Animation: a pink flower opens from a closed bud, ring by ring, and closes](../images/together-flower-that-opens.webp)

## Why it works

- **A `shape` with a `param` is a machine with one input.** `spread` moves the hinge of a petal, and nothing else has to know how.
- **A `map` of a `radial` gives each ring its own number.** From `ring_no` come the size, the count, the turn and the delay.
- **A delay is a subtraction.** `1.4 * bloom - 0.2 * ring_no` starts later for each ring, and `min` and `max` hold it from 0 to 1.
- **`radial` turns each copy**, and the hinge line turns with it. So each petal falls outward.
- One clock moves all petals, so the loop always closes.

## Change it

- More delay: 0.3 in place of 0.2, and 1.6 in place of 1.4, so that the last ring can still open.
- `bloom` with no `animate` is a slider: a bud, half open, open.
- The same program makes an umbrella, a solar panel that unfolds, or the iris of a camera. Change only `petal`.

## Where it stops

- The petals are thin and stay stiff. A petal that bends needs two or three pieces with a joint between them.
- If you add petals, look for `W-CLASH`: the closed bud has little room.

## Mistakes

```aitna wrong
part bad = radial(count: 5, of: petal(spread: bloom))  # E-ARG: the copy goes in a block, `of { … }`
```
