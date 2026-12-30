---
title: A function
summary: A `fn` makes a shape, a number or a material from its arguments, so that you write a form once.
heads: 
also: module, macro, reuse, template, procedure, helper, custom node, node group, subroutine
---
# A function

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

# a turned post: three numbers in, one solid out
fn post(tall: distance, thick: distance, rings: count): Solid = {
  let shaft: Solid = cyl(thick, tall) |> move((0, 0, tall / 2))
  let ring_at: Solid = cyl(1.45 * thick, 0.35 * thick) |> bevel(0.1 * thick)
  result shaft ∪ weld(linear(count: rings, offset: (0, 0, 0.7 * thick), at: (0, 0, 0.6 * tall)) of { ring_at })
}

railing = shape {
  part rail = box((-0.3, -0.025, 0.412), (0.3, 0.025, 0.44)) ∪ box((-0.3, -0.025, -0.02), (0.3, 0.025, 0))
  part thin = post(0.412, 0.012, 2) |> move((-0.22, 0, 0))
  part wide = post(0.412, 0.022, 3)
  part ringed = post(0.412, 0.014, 6) |> move((0.22, 0, 0))
  finish rail with: grey
  finish thin with: orange
  finish wide with: orange
  finish ringed with: orange
}
```

## Mistakes

```aitna wrong
part bad = post(0.4, 0.02)  # E-ARG: give each argument
part bad = post(0.4, 0.02, rows: 3)  # E-ARG: the name in the `fn` is `rings`
```
