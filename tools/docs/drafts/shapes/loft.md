---
title: Loft
summary: A smooth or straight body through two or more sections.
heads: loft
also: skin, morph, blend sections, hull of ship, fuselage, duct, adapter, tapered, square to round
---
# Loft

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

lofted_parts = shape {
  part duct = loft([quad(0.1), disc(0.05) |> move((0, 0, 0.07)), disc(0.035) |> move((0, 0, 0.14))])
  part gem = loft([disc(0.03), disc(0.06) |> move((0, 0, 0.04)), disc(0.045) |> move((0, 0, 0.08))], ruled: true) |> move((0.16, 0, 0))
  part handle = loft([
    quad(0.03, 0.02) |> round(0.006),
    quad(0.045, 0.03) |> round(0.012) |> move((0, 0, 0.05)),
    quad(0.03, 0.025) |> round(0.01) |> move((0, 0, 0.1)),
    quad(0.04, 0.03) |> round(0.012) |> move((0, 0, 0.15))]) |> move((-0.14, 0, 0))
  finish all with: grey
  finish handle with: orange
}
```



## Mistakes

```aitna wrong
part bad = loft(disc(0.05), disc(0.03), disc(0.02))   # E-ARG: three sections go in a list, `loft([a, b, c])`
part bad = loft([disc(0.05), segment((0, 0, 0.1), (0.1, 0, 0.1))])   # E-CAP: a closed section and an open line do not join
```
