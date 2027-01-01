---
title: Loft
summary: A smooth or straight body through two or more sections.
heads: loft
also: skin, morph, blend sections, hull of ship, fuselage, duct, adapter, tapered, square to round
---
# Loft

`loft` makes one body through a list of sections. With three or more, the surface is smooth.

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

![A square duct that becomes round, an orange handle with a soft waist, and a gem with straight sides](../images/shapes-loft.webp)

<!-- signature loft -->
`loft(a, b)` or `loft([a, b, c])`. Names: `ruled:`.
<!-- end -->

## Rules

- **Write the sections in one list, from one end to the other.** Move each one to its place first.
- `ruled: true` gives straight sides, with an edge at each section. Two sections alone are always straight.
- **Do not make a curved body from many lofts of two sections.** One list gives one smooth body.
- Sections of different forms line up by themselves: a square goes to a circle with no `rotz`.
- Put the sections at almost equal distances. Very different distances make the surface swell between them.
- A section has no hole. For a hollow body, use `shell` or cut a smaller loft from it.
- Open lines as sections give a sheet, and `thicken` makes a panel from it.

See also: [Hull](hull.md) for the simple case, [Sweep](sweep.md) for one section along a route.

## Mistakes

```aitna wrong
part bad = loft(disc(0.05), disc(0.03), disc(0.02))   # E-ARG: three sections go in a list, `loft([a, b, c])`
part bad = loft([disc(0.05), segment((0, 0, 0.1), (0.1, 0, 0.1))])   # E-CAP: a closed section and an open line do not join
part bad = loft(quad(1, 0.9), quad(1, 0.4) |> move((0, 0.7, 0)))   # E-ARG: both sections lie in one plane; stand them up with `rotx(90°)`, or move one up
```
