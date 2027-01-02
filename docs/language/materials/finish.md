---
title: Finish
summary: The statement that puts a material on a part, a face, one copy of an array, or the whole shape.
heads:
also: inside, core, coating, plating, painted wood, color(), apply material, assign material, material slot, paint a face, face colour, per-face material, colour a part, base coat, precedence
---
# Finish

`finish TARGET with: MATERIAL` is a statement on its own line. The target is a part, a selection of
faces, or `all`.

```aitna
let cream: Material = material(base_colour: (0.62, 0.55, 0.4), roughness: 0.35)
let walnut_brown: Material = material(base_colour: (0.09, 0.035, 0.015), roughness: 0.4)
let brass: Material = material(base_colour: (0.7, 0.45, 0.14), metallic: 1, roughness: 0.25)
let steel: Material = material(base_colour: (0.56, 0.57, 0.58), metallic: 1, roughness: 0.3)

radio = shape {
  part body = cube((0.3, 0.12, 0.18)) |> round(0.012)
  surface front = planar(normal: (0, 1, 0)) on body
  part knobs = linear(count: 4, offset: 0.055) on (front @ (0..1, 0.6..1)) of { disc(0.016) |> extrude(0.016) |> bevel(0.002) }

  finish all with: brass                                   # every part with no other finish
  finish body with: walnut_brown                           # one part
  finish front with: cream                                 # one face of it
  finish knobs with: [brass, brass, brass, steel]          # one entry for each copy
}
```

![A brown radio with a cream front, three brass knobs and one steel knob](../images/materials-finish.webp)

## The targets

| target | example |
|---|---|
| a part | `finish body with: steel` |
| a flat face, by its normal | `finish (planar(normal: (0, 0, 1)) on body) with: steel` |
| a round wall | `finish (cylindrical on tank) with: steel`, also `conical`, `spherical` |
| the sides of a pipe, a `loft` or an `extrude`, with no ends | `finish (tubular on post) with: steel` |
| one of these sides | `finish (tubular(direction: (0, 1, 0)) on post) with: steel` |
| the faces that a cut made | `finish (faces from hole) with: steel`, where `hole` is a `let` |
| the edges that a `bevel` or a `round` made | `finish (faces(body, made: bevel)) with: steel` |
| a side of a sheet | `finish panel.front with: steel`, after `double_sided` and `thicken` |
| the copies of an array | `finish knobs with: [brass, steel]`: the list repeats |
| some parts or faces | `finish [lid, base, knob] with: steel` |
| some parts, each with its own | `finish [p0, p1, p2, p3] with: [brass, steel]`: brass, steel, brass, steel |
| a part inside an instance | `finish knob.cap with: steel`, where `part knob = my_knob()` |
| a part inside an instance inside an instance | `finish desk.lamp.lid with: steel` |
| a flat shape on a face | a [decal](decals.md) |
| all parts | `finish all with: brass` |

## Rules

- **The more exact target wins**, and the order of the lines has no effect: a face wins over its
  part, and a part wins over `all`.
- A `finish` on a solid fills the solid. A cut through it shows the same material: see
  [a pattern goes through the part](solid-patterns.md).
- **`inside:` says what is under the look.** `with:` then covers the part like paint, and the material of `inside:`
  fills it and gives its weight (see `density:` on [Material](material.md)). A material can hold its own `inside:`:

```aitna
let pine: Material = material(base_colour: (0.6, 0.4, 0.2), density: 510)
let enamel: Material = material(base_colour: (0.5, 0.02, 0.02), roughness: 0.2, inside: steel)
finish body with: cream inside: pine                   # it looks cream, and it weighs what pine weighs
finish knobs with: enamel                              # red enamel on steel
```

- **On the front face, the first copy is at the right side of a viewer**, because `+X` is to the left there. For red,
  amber, green from left to right, write the list from right to left.
- **On an array, the direction is that of each copy.** `finish (planar(normal: (1, 0, 0)) on ring) with: red`
  paints the same side of each copy, also when the ring turns them. `planar` is one face of each part of the
  copy, and `faces(ring, normal: (1, 0, 0))` is all the faces that look that way.
- **A list also works on a face of an array.** `finish (planar(…) on knobs) with: [a, b]` paints that face
  of the first copy with `a`, of the second with `b`, and so on.
- For lists of parts, see [One finish for many parts](finish-a-list.md).
- **In a list of parts, an array is one entry**: all its copies take one material. `finish knobs with: [a, b]`
  gives each copy its own, and `finish [knobs, lid] with: [a, b]` gives `a` to all the knobs.
- **A list of fillings repeats in the same way**: `finish [p0, p1, p2] with: cream inside: [pine, steel]` fills them
  with pine, steel, pine.
- A `shape` keeps its own finishes when you use it as an instance. The shape that uses it can
  replace them, and wins.
- `with:` also takes a texture. It becomes the `base_colour:` of a plain material.
- A part with no finish is a neutral grey.

## Mistakes

```aitna wrong
finish body with: 0.5                                         # E-SORT: give a material or a texture
finish body.lid with: steel                                   # E-NAME: `body` is one piece, and it has no part `lid`
finish body with: chrome                                      # E-NAME: no such name; write the `let` first
finish (faces(body, made: bevel)) with: steel                 # W-FINISH-EMPTY: this body has a `round` and no `bevel`, so nothing is painted
finish knobs with: [brass, steel, brass, steel, cream]        # N-MATERIAL-COUNT: five materials for four copies
finish front with: cream inside: brass                         # E-ARG: a face has no inside; write it on `body`
finish (planar(normal: (0, 0, 1)) on [body, knobs]) with: steel   # E-SORT: write `finish [(… on body), (… on knobs)] with: steel`
finish body with: steel                                       # N-FINISH-OVERRIDE: `body` has two finishes, and the last one wins
```
