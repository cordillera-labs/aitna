---
title: Two sides of a sheet
summary: Give the front and the back of a thin sheet their own materials.
heads: double_sided
also: backface, two-sided, front and back, paper, flag, fabric, playing card, poster, leaf, sail, culling, one side invisible
---
# Two sides of a sheet

`double_sided` gives a sheet a `front` and a `back`. After `thicken`, each side takes its own finish.

```aitna
let paper: Material = material(base_colour: (0.62, 0.55, 0.4), roughness: 0.6)
let cover_red: Material = material(base_colour: (0.4, 0.03, 0.02), roughness: 0.35)

folded_card = shape {
  let page: Solid = quad(0.12, 0.17) |> double_sided |> thicken(0.0015)
  part left_page = page |> roty(-65°) |> move((-0.0285, 0, 0.056))
  part right_page = page |> roty(65°) |> move((0.0285, 0, 0.056))
  finish left_page with: paper
  finish right_page with: paper
  finish left_page.front with: cover_red
  finish right_page.front with: cover_red
}
```

![A folded card that stands like a tent, red outside and cream inside](../images/materials-two-sides.webp)

<!-- signature double_sided -->
`s |> double_sided`. Names: `front:` `back:`.
<!-- end -->

## Rules

- **The sides are `front` and `back`**: `finish sign.front with: …`. Names of your own for them paint nothing.
- The front of a flat shape looks up, along `+Z`. Turn the sheet after you name its sides.
- **Give the sheet a thickness.** A sheet with none is one face, and a game shows it from one side only: `I-DOUBLE-SIDED`.
- `finish left_page with: …` paints the edges too, and the finish of a side wins over it.
- For a picture on one side, use a [decal](decals.md).

See also: [Finish](finish.md), [Walls and thickness](../shapes/thickness.md).

## Mistakes

```aitna wrong
part bad = quad(0.1) |> double_sided(top: cover_red)    # E-ARG: there are only `front` and `back`
```
