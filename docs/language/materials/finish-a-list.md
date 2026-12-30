---
title: One finish for many parts
summary: Paint a list of parts with one line, or let a short list of materials repeat over them.
heads:
also: alternate colours, cycle, stripes, palette, multi-material, assign material to selection, zebra, every other, colour sequence, batch
---
# One finish for many parts

`finish` takes a list in place of one part. With a list of materials too, the first part gets the first material, and the
list starts again when it ends.

```aitna
let red: Material = material(base_colour: (0.4, 0.03, 0.02), roughness: 0.5)
let navy: Material = material(base_colour: (0.02, 0.05, 0.16), roughness: 0.5)
let cream: Material = material(base_colour: (0.62, 0.55, 0.4), roughness: 0.6)
let oak: Material = material(base_colour: (0.4, 0.22, 0.09), roughness: 0.5)

# A book stands on z = 0. Its back is on the front side, +Y.
fn book(thick: distance, tall: distance, from_x: distance): Solid = box((from_x, 0, 0.0005), (from_x + thick - 0.001, 0.13, tall)) |> bevel(0.002)

book_shelf = shape {
  part b1 = book(0.03, 0.2, 0.115)
  part b2 = book(0.022, 0.17, 0.092)
  part b3 = book(0.038, 0.21, 0.053)
  part b4 = book(0.025, 0.18, 0.027)
  part b5 = book(0.034, 0.2, -0.008)
  part b6 = book(0.02, 0.16, -0.029)
  part board = box((-0.17, -0.01, -0.02), (0.17, 0.15, 0))
  part left_end = box((0.15, -0.01, 0.0005), (0.17, 0.15, 0.23))
  part right_end = box((-0.17, -0.01, 0.0005), (-0.15, 0.15, 0.23))

  finish [board, left_end, right_end] with: oak                 # three parts, one material
  finish [b1, b2, b3, b4, b5, b6] with: [red, navy, cream]      # red, navy, cream, red, navy, cream
}
```

![Six books on an oak shelf: red, navy, cream, and the same three again](../images/materials-finish-a-list.webp)

## Rules

- **The materials repeat.** Six parts and three materials give two rounds. With one material, all the parts get it.
- The order is the order of the list, not the place of the parts.
- **An entry can be a face**, or a part inside an instance: `finish [lid, (planar(normal: (0, 0, 1)) on base), bank.cap] with: steel`.
- **An array is one entry.** All its copies take one material. For one material for each copy, write the array with no brackets:
  `finish knobs with: [brass, steel]`.
- The rules of [Finish](finish.md) hold for each entry: a face wins over its part, and a part wins over `all`.
- To give two parts the same look, use one `let` for the material and a list. Then a change is in one place.

The top edge of three books in gold, with one line:

```aitna
finish [(planar(normal: (0, 0, 1)) on b1), (planar(normal: (0, 0, 1)) on b3), (planar(normal: (0, 0, 1)) on b5)] with: material(base_colour: (0.8, 0.5, 0.15), metallic: 1, roughness: 0.25)
```

See also: [Finish](finish.md), [Colour](colour.md), [Rows and grids](../place/rows-and-grids.md).

## Mistakes

```aitna wrong
finish [b1, b2] with: [red, navy, cream]          # N-FINISH-OVERRIDE: `b1` and `b2` have a finish already
finish [b1, shelf] with: red                      # E-NAME: each entry is a part or a face of this shape
finish [] with: red                               # E-ARG: name at least one part
finish [b1, [b2, b3]] with: red                   # E-SORT: one list, with no list in it
```
