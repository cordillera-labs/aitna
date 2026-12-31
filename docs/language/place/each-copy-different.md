---
title: Each copy different
summary: Give each copy its own size, turn or place from its number.
heads: map group
also: for loop, index, i, instance attributes, random, variation, list comprehension, staircase, spiral, loop
---
# Each copy different

`map` makes copies and gives each one its number. From the number you work out the size, the turn and the place.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

different_copies = shape {
  param steps: count in 4..20 = 12
  part stairs = map(count: steps) of { i: index -> box((0.02, -0.02, 0), (0.12, 0.02, 0.008)) |> rotz(i * 25°) |> move((0, 0, 0.02 * i)) }
  part column = cyl(0.02, 0.02 * steps + 0.02) |> move((0, 0, 0.01 * steps))
  part stones = map(count: 9) of { i: index -> sphere(rand(0.012, 0.028, i)) |> move((0.2 + 0.05 * mod(i, 3), 0.05 * floor(i / 3), 0)) }
  finish all with: grey
  finish stairs with: orange
}
```

![An orange spiral stair round a grey column, and nine grey stones of different sizes](../images/place-each-copy-different.webp)

<!-- signature map -->
`map(count: 3) of { i -> … }`. Names: `count:` `by:`.
<!-- end -->
<!-- signature group -->
`group([a, b])`.
<!-- end -->

## Rules

- **`{ i: index -> … }` names the number of the copy.** It starts at 0.
- The copies all start at the origin, so move each one: `|> move((0, 0, 0.02 * i))`.
- `ring`, `radial`, `linear`, `grid` and `mirror` give a number in the same way. Use them when the places are regular.
- `rand(0.012, 0.028, i)` is a random size that is the same at each build.
- For a table of rows and columns: `mod(i, 3)` is the column, and `floor(i / 3)` is the row.
- `group([a, b])` holds different shapes together, so that one word can act on all of them.

See also: [Rings](rings.md), [Rows and grids](rows-and-grids.md), [Scatter](scatter.md).

## Mistakes

```aitna wrong
part bad = map(count: 3) of { sphere(0.01 * i) }        # E-NAME: name the number: `{ i: index -> … }`
part bad = for i in 0..3 { sphere(0.01) }              # E-PARSE: `map(count: 3) of { i: index -> … }`
```
