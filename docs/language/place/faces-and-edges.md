---
title: Name a face or an edge
summary: Select a face or an edge by its meaning, to bevel it, finish it or build on it.
heads: faces edges boundary
also: selector, face index, edge index, select edges, selection, tag, chamfer one edge, top face, rim
---
# Name a face or an edge

You name a face or an edge by what it is, not by a number. So the name still fits when the model changes.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)

named_edges = shape {
  let raw: Solid = cube((0.16, 0.1, 0.08))
  let top: Surface = planar(normal: (0, 0, 1)) on raw
  let front: Surface = planar(normal: (0, 1, 0)) on raw
  part one_edge = raw |> bevel((∂ top) ∩ (∂ front), radius: 0.02)
  part rim = raw |> round(∂ top, radius: 0.015) |> move((0.2, 0, 0))
  part uprights = raw |> bevel(edges(raw, direction: (0, 0, 1)), radius: 0.015) |> move((-0.2, 0, 0))
  finish all with: grey
  finish (faces(one_edge, made: bevel)) with: orange
  finish (faces(rim, made: round)) with: orange
  finish (faces(uprights, made: bevel)) with: orange
}
```

![Three grey blocks: one with a cut on one edge, one with a round rim, and one with cuts on its four upright edges. The cuts are orange](../images/place-faces-and-edges.webp)

<!-- signature faces -->
`faces(s)` or `faces from s`. Names: `normal:` `axis:` `made:`. Give one of `normal:` and `axis:`.
<!-- end -->
<!-- signature edges -->
`edges(s)` or `edges from s`. Names: `direction:` `normal:`. Give one of `direction:` and `normal:`.
<!-- end -->
<!-- signature boundary -->
`boundary(s)`.
<!-- end -->

## Rules

- `∂ face` is the rim of a face. **`(∂ top) ∩ (∂ front)` is the one edge that two faces share.**
- `edges(raw, direction: (0, 0, 1))` is all edges that go that way, and `faces(raw, normal: (0, 0, 1))` all faces that look that way.
- `faces(part, made: bevel)` is the new faces that a `bevel` made. This gives a worn edge its own [finish](../materials/finish.md).
- Select on the solid before the cut: `raw |> bevel(edges(raw, …), …)`.
- **A round wall is one face.** `normal:` takes it whole when a part of it looks that way, so on a block with a bore it takes the bore too.
- `normal:` takes each flat face within 15° of the direction, and no face at all is an error. A `finish` takes flat faces within 33°.
- **For one flat face and no round wall, write `planar(normal: …) on s`.** It is the outermost flat face that looks that way.
- `edges(s)` names the edges of the shape. A cylinder has two, its rims, and a round wall has none between them. A solid that is smooth all
  round has no edge, and that is an error.
- A real edge can be flat. `s |> round(edges(s), radius: 0.01)` also cuts a seam that turns by less than 40°, and `s |> round(0.01)` leaves
  a seam that is flatter than 40° over its whole length.
- `edges(…, direction:)` takes straight edges only. The rim of a round hole is one edge with no direction, so it stays sharp.
- `boundary(face)` is the same as `∂ face`.

See also: [Round or bevel the edges](../combine/round-the-edges.md), [Put a part on a face](on-a-face.md).

## Mistakes

```aitna wrong
part bad = raw |> bevel(edges(raw)[0], radius: 0.01)     # E-ARG: there is no index; name the edge by its two faces
part bad = raw |> bevel(circle(0.05), radius: 0.01)      # E-CAP: that line is not an edge of the solid
```
