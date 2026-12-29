# Is a superfrustum a good moving piece?

An experiment. `superfrustum` stays a reserved word, and no spelling here is a ruling.
The tools need numpy, scipy and scikit-image.

## Result

- **It moves well, and it is short to write.** For the same motion it needs 4 or 5 lines and
  7 to 11 numbers. A loft needs 8 to 10 lines and 19 to 27 numbers.
- **It does not export better.** With the same mesh, bones and morph targets, the superfrustum
  and the loft have errors of the same size. An ellipsoid is easier, where it fits the form.
- **The language has a larger gap.** Today no size can change in an exported file. An animated
  number in a `loft` is `E-ANIM`. An animated `scale` passes the checker, and the GLB export
  skips it with `W-ANIM-GEOM`. A size that follows the pose helps each of the three pieces.
- **Its bend does not repair a crease by itself.** The place of the bend does.

## The definition

`pieces.py` has it. The numbers are `width`, `depth`, `height`, `taper`, `bulge`, `bend` and
`roundness`. The order is: size, taper and bulge, roundness, bend. The bend is ONE circle arc,
and the length of the centre line stays. The rounding of an end is in proportion to that end.
A first version used the rounding of the base at both ends, and a narrow tip became a needle.
The definition comes from the list of parameters in `DEFERRED.md`. It is not compared with the
version of the blend branch, and there is no distance function here, so it is not tested in a
soft join.

## The four motions

Each piece has 5,680 triangles. A piece that bends has 8 bones, and any other piece has one.
The columns are morph targets. Each cell is the largest error in mm: `vertices / with the flat
triangles`. `far` is the distance between the form and the superfrustum, in mm.

| Motion | Piece | ε | 0 | 1 | 2 | 4 | far |
|---|---|---|---|---|---|---|---|
| gill | superfrustum | 0.020 | 1.660 / 1.66 | 0.004 / 1.50 | 0.000 / 1.49 | 0.000 / 1.49 | 0.0 |
| gill | loft | 0.020 | 0.799 / 0.84 | 0.009 / 0.36 | 0.001 / 0.35 | 0.000 / 0.35 | 1.7 |
| gill | ellipsoid | 0.020 | 0.000 / 0.17 | 0.000 / 0.17 | 0.000 / 0.17 | 0.000 / 0.17 | 99.9 |
| muscle | superfrustum | 0.023 | 48.002 / 48.00 | 0.717 / 0.75 | 0.200 / 0.89 | 0.019 / 0.89 | 0.0 |
| muscle | loft | 0.023 | 48.196 / 48.20 | 0.686 / 0.69 | 0.166 / 0.40 | 0.018 / 0.29 | 1.5 |
| muscle | ellipsoid | 0.023 | 46.806 / 46.81 | 0.387 / 0.47 | 0.018 / 0.14 | 0.018 / 0.14 | 11.4 |
| squash | superfrustum | 0.033 | 83.959 / 83.96 | 11.988 / 12.38 | 1.530 / 2.01 | 0.177 / 0.76 | 0.0 |
| squash | loft | 0.032 | 83.707 / 83.71 | 10.863 / 11.35 | 1.213 / 1.45 | 0.103 / 0.59 | 2.2 |
| squash | ellipsoid | 0.033 | 83.959 / 83.96 | 8.188 / 8.49 | 0.041 / 0.34 | 0.041 / 0.34 | 25.2 |
| tentacle | superfrustum | 0.051 | 1.974 / 2.13 | 0.206 / 0.57 | 0.003 / 0.41 | 0.001 / 0.41 | 0.0 |
| tentacle | loft | 0.051 | 3.933 / 3.95 | 0.395 / 0.69 | 0.032 / 0.43 | 0.002 / 0.43 | 4.7 |

- The loft has 7 sections, closer together at the ends. Even sections leave lumps: they are up
  to 3 times farther from the form with 7 sections.
- The ellipsoid cannot curl, so its rows for `gill` are not a fair rival. It has no row for
  `tentacle`.
- With 4 targets each piece is inside ε, but not `squash` with a superfrustum, a loft or an
  ellipsoid.
- One bend follows a curl of four joints to 1.1 % of the length. A wave that travels down the
  arm differs by up to 6.8 %, and by 2.0 % with two bends in a row.

`today/` has the loft and the ellipsoid in the language of today; the checker and the Rust
export accept them. `proposed/` has the same motions with the word, which no kernel builds.

## The crease

A round superfrustum with a bend is a tube with an even turn, so `crease.py` uses the exact
form and the blend of `posed_form`. Largest vertex error in mm, by morph targets. The meshes
are coarser than in that report, so compare these rows only with each other.

| Case | ε | 0 | 4 | 8 |
|---|---|---|---|---|
| `stalk_joints` | 0.14 | 4.55 | 0.17 | 0.14 |
| `stalk_arc` | 0.14 | 6.13 | 0.31 | 0.30 |
| `stalk_arc_root` | 0.14 | 30.43 | 0.96 | 0.64 |
| `stalk_late` | 0.14 | 0.95 | 0.01 | 0.01 |
| `elbow_hinge` | 0.07 | 41.44 | 2.22 | 2.10 |
| `elbow_60` | 0.07 | 24.17 | 2.71 | 1.68 |
| `elbow_100` | 0.07 | 1.70 | 0.15 | 0.16 |
| `elbow_160` | 0.07 | 0.87 | 0.01 | 0.00 |

- `stalk_arc` bends evenly from the brow. Its 42 vertices outside ε are all at the brow.
- `stalk_late` keeps the first 15 % straight. The bend starts above the join, and the crease
  at the brow does not move.
- `elbow_100` spreads 130° over 100 mm. The arm has a radius of 40 mm there, so the inner side
  folds if the length is less than 40 mm times the angle, 91 mm. The price is a round elbow.
- A tube with several joints can put its bend in the same place. This is not a reason for the
  superfrustum. It is a rule for the review: name a bend that is inside the reach of a join, and
  a bend that is shorter than the radius times the angle.

## How an agent would learn it

The text to try, not valid today:

```
superfrustum(width: 0.09, depth: 0.07, height: 0.24)     one soft solid that stands on z = 0
  taper: 1        the size of the top, as a part of the base (0.3 = a horn)
  bulge: 0        fatter in the middle (0.2 = a muscle), thinner if negative
  bend: 0         the whole piece curves towards +X by this angle; its length stays
  roundness: 1    1 = round like a sausage, 0 = sharp edges like a box
Use it for a limb, a muscle, a finger, a horn, a fin, a cushion. Join pieces with smoothmin.
For a form with an outline of its own, use loft. For an S-curve, use two pieces or a sweep.
```

The two examples are `proposed/muscle.txt` and `proposed/tentacle.txt`. The other group of an
eval gets `today/muscle_loft.aitna` and `today/tentacle_loft.aitna`: the same two forms and the
same amount of help. That eval did not run.

## A second superfrustum exists

Another session has a superfrustum for its smooth blends (its branch, not merged). It is a
different design. Its shape comes from a mesh and has no distance formula, it has no `bulge`,
its default roundness is 0.5, and its origin is the centre. The one here is an exact distance,
it stands on `z = 0`, and a pose moves it. The name stays reserved. A ruling on the word must
choose one of the two.

## How to run

```bash
cd tools/research/moving_piece
python export.py OUT.json                    # the four motions; about 5 minutes
python crease.py OUT.json stalk_late         # one case of the crease; 30 to 90 seconds
```
