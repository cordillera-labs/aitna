---
title: A function
summary: A `fn` makes a shape, a number or a material from its arguments, so that you write a form once.
heads: 
also: module, macro, reuse, template, procedure, helper, custom node, node group, subroutine, default argument, optional argument, keyword argument
---
# A function

A `fn` is a form with blanks. Each call fills the blanks and gives a new solid.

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

![Two grey rails with three orange posts of different thickness between them](../images/controls-functions.webp)

## Rules

- **`fn name(argument: sort): Solid = …`** The sort at the end is the sort of the result.
- One expression needs no braces. With `{ … }`, write the `let` lines first, and then `result`.
- It can give any sort: a `Solid`, a `Path`, a `Material`, a `distance` or an `angle`.
- A `fn` can stand above the shape, where all shapes can use it.
- **A `fn` gives one value, with no parts and no joints.** For a machine or a thing of two materials, use a
  [`shape`](shapes-in-shapes.md).
- Give the arguments in order, or by name: `post(tall: 0.4, thick: 0.02, rings: 3)`.
- **`wide: distance = 0.02`** gives an argument a default value, and a call can leave it out. A default can read
  the other arguments.
- If each argument has a default, the name alone is the call: `knob` is `knob()`.

```aitna
fn knob(wide: distance = 0.02, high: distance = 2 * wide): Solid = cone(wide, high, 0.5 * wide)
part left = knob |> move((-0.22, 0, 0.46))
part right = knob(high: 0.08) |> move((0.22, 0, 0.48))
```

See also: [Sizes that follow each other](derived-sizes.md).

## Mistakes

```aitna wrong
part bad = post(0.4, 0.02)  # E-ARG: give each argument
fn ball(r: distance): Solid = 2 * r  # E-SORT: the body is a number, and the result is a `Solid`
fn paint(c: Colour): Material = material(base_colour: c)  # E-SORT: no such sort; a colour is a `Vec3`
part bad = post(0.4, 0.02, rows: 3)  # E-ARG: the name in the `fn` is `rings`
part bad = post  # E-ARG: the name alone needs a default for each argument
fn slab(w: distance = sphere(1)): Solid = cube(w)  # E-SORT: a distance is a number
fn shift(by: Vec3 = 1): Solid = cube(1) |> move(by)  # E-SORT: a vector has three numbers, `(1, 1, 1)`
```
