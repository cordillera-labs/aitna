---
title: A flower that opens
summary: One petal with a joint, copied in rings, where each ring starts a little later, from one `param`.
heads:
also: bloom, petals, stagger, delay, offset animation, sequence, radial array, iris, umbrella, solar panel, deploy, unfold
---
# A flower that opens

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

## Mistakes

```aitna wrong
part bad = radial(count: 5, of: petal(spread: bloom))  # E-ARG: the copy goes in a block, `of { … }`
```
