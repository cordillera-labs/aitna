# Quality of an export: one visible error, `low`, `standard` and `high`

**Status: BUILT (2026-12-31).** The names, the default and "one error, not a
count" are RULED (§1). The two numbers of R1 are RULED: they are two constants in `detail.rs`. §3 has the measurements of the prototype, and §9 the ones of the build.

This plan is Part 2 of [2026-12-28-engine-ready-export.md](2026-12-28-engine-ready-export.md). The rule that a form
does not depend on its samples is in [2026-08-01-resolution-invariant-denotation.md](2026-08-01-resolution-invariant-denotation.md).

**Renamed on the same day (RULED).** The user wants two settings: the detail of the geometry and the detail of the textures. So `--quality` is
`--geometry-detail`, and it is what §1 to §9 say. `--texture-detail` is §10. The sections below keep the word "quality".

## 1. What is ruled

- The names are `low`, `standard` and `high`, everywhere. `standard` is the default and is today's detail.
- A setting is one length ε: the largest distance between a curve and its chords.
- Exact curves stay in the denotation. Only the export samples them.
- A count that the author wrote (`segments:` of a `bevel`, the sides of a `prism`) is form. No quality changes it.

## 2. Where the Rust kernel fixes a count today

Measured over the 378 programs that make a mesh, 6.75 million triangles. "Error" is the distance from the curve to its
chord. The last column is that error over the diagonal of the box of the model, in units of 0.01 %.

| Curve | Count today | Where | Error p50 / p95 | Error over the size, p50 / p95 / max |
|---|---|---|---|---|
| `cyl` | 48 round | `realize.rs` `CYL_SEG` | 0.09 / 0.96 mm | 0.37 / 4.6 / 21 |
| `cone` | 48 | `CYL_SEG` | 0.34 / 1.4 mm | 1.1 / 5.9 / 6.9 |
| `disc`, `annulus`, `sector` | 48; a sector takes 48 for its own angle | `CYL_SEG` | 0.12–0.73 / 2.1–3.2 mm | 0.4–4.7 / 5.8–7.6 / 11 |
| `revolve` | 48, for each angle | `CYL_SEG` | 0.74 / 2.6 mm | 1.2 / 7.3 / 7.4 |
| `sphere` | 32 × 16 | `SPH_SEG` | 0.31 / 2.4 mm | 1.3 / 8.8 / 13 |
| `circle` as a path | 48 | `curve.rs` `FULL_TURN_SEG` | 0.14 / 1.1 mm | 0.8 / 1.9 / 2.2 |
| `arc` as a path | 24, for each angle | `ARC_SEG` | 0.02 / 0.06 mm | 0.01 / 0.06 / 0.9 |
| `elbow` | 8 | `QUADBEZ_SEG` | 0.28 / 0.70 mm | 0 / 0 / 0.5 |
| one span of a `catmull` | 10 | `CUBIC_SEG` | 13 / 170 mm, from the racetracks | 0.08 / 1.6 / 6.6 |
| `loft([…])` between two sections | 10 | `loft.rs` `STEPS` | 0.71 / 170 mm, from the racetracks | 0.85 / 2.7 / 4.5 |
| `round(r)` of an edge | 4 for a quarter turn | `ROUND_SEGMENTS` | 0.23 / 1.3 mm | 1.1 / 5.5 / 13 |
| soft forms | a lattice step of 1/60 to 1/200 of the size | `sdf.rs` `voxel` | 0.20 / 0.39 mm | 0.4 / 1.4 / 1.4 |

The errors of `catmull`, `elbow`, `loft` and the soft forms are bounds from the second derivative or the smallest radius, not exact values.

Two counts are NOT in the realizer. A relief mark and a decal get their points at COMPILE time (`relief.rs` 48 spokes, `eval.rs` 48),
and the IR holds them as a mesh. No quality can change them without a change of the wire. They stay as they are in this plan.

**What the table says.** One count gives errors that differ by a factor of 1000. An `arc` of 90° has the points of a circle of 96. Only
11 % of the curves have an error over 0.02 % of the size, so 89 % have points that nobody can see. The largest circles are the coarse ones.

## 3. The measurements

ε is a share of the diagonal of the model. Textures are 256 pixels, so the size is mostly mesh. One machine, 4 cores.

| Model (diagonal) | | today | `low`, 0.02 % | 0.04 % | `high`, 0.005 % | 0.0025 % |
|---|---|---|---|---|---|---|
| hypercar (5.1 m) | triangles | 192,526 | 96,082 | 61,780 | 333,808 | 539,192 |
| | MB / s | 8.8 / 2.8 | 4.5 / 2.4 | 2.9 / 2.0 | 15.7 / 3.9 | 25.9 / 5.9 |
| strike craft (23 m) | triangles | 220,850 | 46,982 | 41,078 | 221,066 | 223,050 |
| | MB / s | 7.6 / 3.8 | 2.0 / 2.0 | 1.8 / 1.9 | 7.6 / 3.7 | 7.6 / 3.7 |
| inlaid table (1.0 m) | triangles | 487,630 | 182,912 | 157,860 | 542,958 | — |
| | MB / s | 6.0 / 10.0 | 3.9 / 7.5 | 3.4 / 7.5 | 6.7 / 13.5 | — |
| bombé chest (1.7 m) | triangles | 54,446 | 34,420 | 25,676 | 114,370 | — |
| | MB / s | 3.1 / 5.1 | 2.3 / 4.6 | 1.8 / 4.3 | 6.6 / 14.9 | — |
| hexapod (6.1 m) | triangles | 60,028 | 33,154 | 30,692 | 62,852 | 66,522 |
| | MB / s | 1.0 / 1.8 | 0.8 / 1.7 | 0.8 / 1.7 | 1.1 / 1.8 | 1.2 / 1.9 |

**The look.** At 0.02 % I found no difference from today in the five models at 640 × 480, and in a view that is 3 to 4 times closer.
At 0.04 % the light ring of the wheel of the car is a polygon in the close view. Smooth normals hide the rest.

**Damage, over 376 models and 2,953 parts** (two models with over 400,000 triangles left out):

| | `low` 0.02 % | 0.04 % | `high` 0.005 % |
|---|---|---|---|
| triangles of all | 3.19 M → 1.62 M | → 1.34 M | → 4.68 M |
| parts that open (closed before) | 2 | 1 | 0 |
| parts in more pieces | 1 | 1 | 0 |
| models with a new `W-OVERLAP` or `W-ZFIGHT` of the export mesh | 2 | 1 | 1 |
| models with a new `W-CUT-NARROW` | 0 | 0 | 1 |

A thin rod with 8 sides loses 10 % of its volume. That is the floor of 8 sides, and it is under ε.

## 4. The proposal

**R1. ε is a share of the size of the model.** `low` 0.02 %, `high` 0.005 % of the diagonal of the box of the whole model at rest. The box
comes from the exact curves (`geom.rs::geo_aabb`), so it needs no mesh. In a picture with the model 1000 pixels long, `low` is 0.2 pixels off.
A fixed length cannot serve a ring and a crane. The cost: the same bolt gets other points in another model. An option that
gives the length itself, `--max-error 0.2mm`, is parked (Q2).

**R2. `low` never has more points than today, and `high` never fewer.** `n = min(48, n(ε))` for `low` and `max(48, n(ε))` for `high`, and the same
for each count of §2. Without this, `low` gives a big circle MORE points than `standard`: at 0.02 %, a circle of a third of the model needs 92.

**R3. `standard` does not compute ε.** It takes the fixed counts, so it is byte for byte the output of today. The prototype proved this on four
models. So two rules stand side by side, in ONE function for each kind of curve: `steps(curve, quality)`. The cost is about 12 call sites
and one more argument. A later step can move `standard` to ε, and then the fixed counts go. That is a change of all goldens, and not part of this plan.

**R4. The count of a circle depends on its radius only, in steps of 4, from 8 up.** Two parts with one circle then get the same points:

- The radius is the one in the world, after a scale. A guard of 1e-9 before the rounding keeps two equal radii equal after different arithmetic.
- A `cyl`, `disc`, `annulus`, `sphere`, `revolve` and `circle` with one radius now agree. Today a sphere has 32 and a cylinder 48.
- An `arc` takes its part of the count of the whole circle. So an arc of 90° has the points of its circle, and today it has not. R2 comes first: at `low` a circle
  stops at 48 and an arc of 90° at 24.
- An `annulus` and a tube take ONE count, from the outer radius. A sweep takes one count for each section.

**R5. Only the mesh of the export reads the quality.** The compile, the charts, the seats, `faces(…)` counts, the poses and the IR run at `standard`.
In the code, the quality is an argument of `realize_part_in` and of nothing upstream. The Blender backend has the same border (DECISIONS, D5).

**R6. The review reads `standard`.** So a verdict does not change with the quality. The export compares its own mesh with `standard` at `low` and `high`
(`review/export.rs`). A part takes the mesh of `standard` when the other one is open, falls into another number of pieces, gets another width of a cut, or
meets another part in one of two new ways. The report names the part and the reason. Never a silent change. RULED 2026-12-31, the two ways:

- It goes into the part by more than ε. The quality promises an error up to ε, so a contact that is not deeper is no defect. `strike_craft` shows the case:
  the plate of the flame stands 1.7 mm into the bell at `low`, in a model of 23 m, and no picture shows it.
- A face of it lies in one plane with a face of the part, and the two did not share that plane at `standard`. Such faces flicker, so this counts at each depth.

**R6b. The quality does not change a texture.** RULED 2026-12-31. The automatic size of a texture reads the mesh, and one raster of the car went from 2048 to 1024
at `low` and at `high`. So `low` and `high` take the sizes that `standard` chooses (`SolidPlan::columns`).

**R7. The Blender names change.** `--quality preview|standard|fine` becomes `low|standard|high`. Its rule is a multiplier (×0.5, ×2). To take ε too,
`realize.py` needs the same function, and then the mesh gate can compare the two kernels at each quality.

## 5. What can go wrong

1. **Touching forms inside one part.** The prototype said that three parts break. The build found that none of them does:
   - `supply__accumulator` of `iris_hatch` joins a rod and a sphere of one radius, and the flange of `spiral_conduit` touches its pipe. At `low` two surfaces
     share one ring of edges, so four triangles meet at an edge. The first check called this open. Each edge still has as many triangles on one side as on the
     other, so there is no hole.
   - The `conduit` of `hologram_conduit_cube` is 12 tubes in one group. They are not joined, and some of them had a point in the same place by chance.
     The first check counted that as one piece. The build counts pieces by the vertices that the triangles share.
2. **A shaft in a bore.** Two polygons touch when the gap is less than ε. R4 gives near radii the same count in most cases, and R6 reports the others.
3. **A `round` after a finer curve.** The width of a round is limited by the shortest edge. At `high`, `spaceship_patrol` gets shorter edges, and its round is
   4.6 mm wide and not 8.4 mm. A quality never changes the size of a feature, so such a part keeps `standard`. A later step can take the limit from the exact curve.
4. **A size that moves.** One mesh serves each size, and the largest one needs the most points. So a part whose size moves in a clip keeps `standard`.
5. **The caches.** `csg_store` keeps the mesh of a loft, and the session of the editor keeps the mesh of a part. Both keys need the quality.

## 6. Where the choice shows

1. `aitna export glb --quality low|standard|high`. The report gives the quality, ε in millimetres and the triangles. `--quality standard` is the same file as no option.
2. The export panel of the editor: one list beside the texture size, kept in the browser as the texture size is.
3. Later: the live view can show `low` while a slider moves.

## 7. Order of the build

1. The function `steps(curve, quality)`, with `standard` byte-identical over the corpus. No new option yet.
2. `--quality` for the CLI, with R1, R2, R4 and the fallback of §5.1. A gate over the corpus: no part opens, no part splits.
3. The note of R6, and the editor.
4. The Blender names and ε in `realize.py`.

## 8. Open questions

- **Q1 — the two numbers. RULED 2026-12-31 (Alex):** 0.02 % and 0.005 %, from the pictures. `high` changes little where the parts are small (hexapod, strike craft).
- **Q2 — a length in millimetres** as a second way to ask. Parked in DEFERRED.
- **Q3 — the check of the export mesh.** RULED 2026-12-31: always, at `low` and `high`. §9 has its cost.
- **Q4 — the fallback.** RULED 2026-12-31: `standard` for the part, with the reason in the report.

## 9. The build, measured

All 378 programs that make a mesh, exported at each quality with textures of 256 pixels, two at a time on 4 cores:

| | `standard` | `low` | `high` |
|---|---|---|---|
| the file against the one of the CLI before this branch | 378 of 378 byte-identical | — | — |
| programs with no file | 0 | 0 | 0 |
| triangles | 6.75 M | 3.94 M | 8.88 M |
| programs with a part that keeps `standard` | — | 5 | 3 |
| parts that keep it | — | 18 | 5 |
| time of all exports | 153 s | 166 s | 184 s |

- 22 of the 23 parts would flicker: a circle gets the facets of a neighbour, in the same planes. One, in `spaceship_patrol`, would get a narrower round.
  No contact of the corpus gets deeper than ε. The first build counted each new contact, and 225 parts kept `standard`, 209 of them in `inlaid_table`.

The whole export of one program on a quiet machine with 4 cores, with the DEFAULT size of the textures:

| | `standard` | `low` | `high` |
|---|---|---|---|
| `speedway` | 42.1 s | 48.6 s | 51.8 s |
| `inlaid_table` | 15.6 s | 16.6 s | 16.8 s |
| `bombe_chest` | 12.9 s | 14.3 s | 19.3 s |
| `night_runner` | 4.8 s | 5.1 s | 6.6 s |
| `strike_craft` | 3.9 s | 4.5 s | 6.2 s |

- `standard` takes the time of the CLI before this branch. `high` of the chest has two times the triangles.
- `low` and `high` make each part at `standard` one more time, to compare with. That is on all cores, and equal shapes of the model are made one time.
- The size of an automatic texture reads the mesh of `standard`. So a model with textures is read and compiled a second time, on another core, beside the
  export. In the browser there is one core, so the second pass adds its whole time there.
- The test for flicker needs the exact plane of a triangle, which is slow. `review.rs::shared_faces` first drops each triangle whose plane no other part can
  share, with an interval round a number of the plane. On `speedway` this took the test from 21 s to 1 s.

## 10. The detail of the textures

**The rule.** The export measures the loss of each automatic raster of a solid pattern, in steps of 255 in a view where the model is
1500 pixels long ([2026-12-29-raster-budget.md](2026-12-29-raster-budget.md)). A material takes a larger raster while it loses more than
the limit. `standard` has the limit 5, as before. `low` and `high` have another limit, and the budget of the file stays.

**`low` needs one more step.** The first size of a raster comes from the texels of one repeat of the pattern, up to 1024 px, and it does not read
the loss. With a larger limit alone, `low` drops the growth and no more. So `low` also halves the first size, down to 256 px, while the
loss is inside the limit.

**What it does not change:** a pattern that repeats along a surface (`uv: chart`), whose loss nobody measures, and a picture of the author.

**The limits.** `low` 10, `standard` 5, `high` 2.5: twice and half, as with ε. The budget of the file and the largest side (4096 pixels) are the same
at each level. A raster that does not fit keeps its size, and the export names it.

**The numbers** (4 cores, the automatic texture size, the geometry at `standard`; file, graphics memory, time):

| model | low | standard | high |
|---|---|---|---|
| bombé chest | 4.9 MB, 11 MB, 3.6 s | 11.9 MB, 80 MB, 12.2 s | 15.3 MB, 117 MB, 20.1 s |
| inlaid table | 6.2 MB, 5 MB, 8.3 s | 12.5 MB, 75 MB, 14.4 s | 13.9 MB, 91 MB, 18.2 s |
| strike craft, `condition: 1` | 11.1 MB, 3 MB, 7.5 s | 12.6 MB, 32 MB, 9.9 s | the same as `standard` |
| Stewart platform | 3.2 MB, 7 MB, 3.0 s | 7.0 MB, 43 MB, 5.4 s | 11.3 MB, 64 MB, 8.2 s |
| glass paperweight | 0.5 MB, 1 MB, 0.2 s | 2.3 MB, 5 MB, 0.6 s | 9.4 MB, 21 MB, 2.4 s |
| all 378 programs | 298 MB, 429 MB | 365 MB, 1471 MB | 394 MB, 1919 MB |

46 of the 378 programs have a raster of a solid pattern. At `standard` each of the 378 files is the same as before.

**A known waste.** The loss does not know what the eye can see. The paperweight has four times the file at `high` for black felt under glass.
