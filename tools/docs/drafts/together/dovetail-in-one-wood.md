---
title: A joint that shows the end grain
summary: Two boards cut from two trunks meet in a dovetail, and each face shows the wood that the cut finds there.
heads:
also: dovetail, joinery, end grain, carpentry, box corner, finger joint, tenon, mortise, solid wood, woodworking
---
# A joint that shows the end grain

```aitna
fn wood(trunk: Frame, early: Vec3, late: Vec3): Material = {
  let year: Texture = smoothstep(pattern(rings, pitch: 0.009, frame: trunk), 0.3, 0.95)
  let fibre: Texture = smoothstep(pattern(noise, pitch: 0.0012, stretch: 30, frame: trunk), 0.42, 0.66)
  result material(roughness: 0.4 + 0.2 * fibre, base_colour: mix(early, late, mask: 0.8 * year) * (1 - 0.35 * fibre))
}

box_corner = shape {
  param tails: count in 2..5 = 3
  let wide: distance = 0.16
  let thick: distance = 0.022
  let pitch_y: distance = wide / tails
  let board: Solid = box((0, 0, 0), (0.2, wide, thick))           # lies along X
  let side: Solid = box((0, 0, 0), (thick, wide, 0.14))           # stands up
  # one tail is wide at the end of the board, and it goes up through the side
  let tail: Solid = polygon([(0, 0.18 * pitch_y), (thick, 0.28 * pitch_y), (thick, 0.72 * pitch_y), (0, 0.82 * pitch_y)]) |> extrude(thick)
  let all_tails: Solid = weld(linear(count: tails, offset: (0, pitch_y, 0)) of { tail })
  let corner: Solid = box((0, 0, 0), (thick, wide, thick))

  part flat_board = (board ∖ corner) ∪ all_tails
  part side_board = side ∖ all_tails
  finish flat_board with: wood(frame(origin: (0, 0.03, -0.05), normal: (1, 0.04, 0.02)), (0.17, 0.075, 0.033), (0.05, 0.02, 0.01))
  finish side_board with: wood(frame(origin: (-0.06, 0.1, 0), normal: (0.03, 0.02, 1)), (0.72, 0.48, 0.26), (0.5, 0.28, 0.12))
}
```

## Mistakes

```aitna wrong
finish side_board with: wood((0, 0, 1), (0.7, 0.5, 0.3), (0.5, 0.3, 0.1))  # E-SORT: the trunk is a `frame(normal: …)`
```
