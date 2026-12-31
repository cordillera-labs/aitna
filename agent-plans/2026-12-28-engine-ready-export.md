# Engine-ready export: an asset that works in Unity and Godot without repair

**Status: DESIGN STAGE (2026-12-28). Q1, Q2 and Q5 of §6 are RULED; the rest is
UNRATIFIED.** The measurements in §2 are real. Of §3, Part 3 is BUILT (2026-12-31) without
its palette (rule 2), and nothing else is. Do not build a Part before its question in §6 has a
ruling. This file retires to `completed/` when the acceptance test in §5 passes.

Related plans, and what each one owns:

- `2026-08-18-static-merge-and-scene-budget-export.md` owns the merge pass. Part 3
  here gives it numbers and an order. It does not replace it.
- `2026-08-06-target-consumer-profiles.md` owns what each engine can READ. A profile
  states a capability. It does not state a quality.
- `2026-08-01-resolution-invariant-denotation.md` owns the rule that makes Part 2
  legal: a form does not depend on its sample count.

## 1. The goal

A game developer exports `iris_hatch`, puts the file in the engine, and does no repair.
The hatch has the correct size and look. It opens. It blocks the player when it is
shut. It fits the triangle budget and the draw budget that the developer gave.

## 2. What is true today (measured 2026-12-28)

The compiler was the CLI at `f175b680`. The hatch came from `c8dbb4d0`, the hexapod
from `c4d735ce`, the car and the gearbox from `main`. Textures were 512 pixels.

### 2.1 Godot reads the file

Godot 4.4.1, headless, imported the hatch with no manual step:

| check | result |
|---|---|
| parts, with their names | 38 of 38 |
| triangles | 36,084, equal to the export report |
| clip `loop` | 4.0 s, 17 tracks, set to repeat |
| parts that move at half the clip | 12 |
| nodes with the `aitna_*` record | 55 |
| surfaces, which are draws | 76 |
| **collision shapes** | **0** |

The hexapod imported too, with 146 parts and 59 tracks. **Not checked:** the look, the
frame rate, Unity and Unreal. This machine has no GPU and no Unity licence.

### 2.2 Triangles against detail

A throwaway build divided the default sample counts by 2 and by 4 (a full circle: 48,
24, 12). The counts that an author wrote did not change.

| asset | full | half | quarter | triangles that remain at a quarter |
|---|---|---|---|---|
| NIGHT RUNNER car | 183,428 | 85,686 | 60,212 | 33 % |
| planetary gearbox | 29,788 | 18,556 | 12,968 | 44 % |
| iris hatch | 36,084 | 24,152 | 18,292 | 51 % |
| hexapod | 59,968 | 40,580 | 31,328 | 52 % |

In one render at 760 × 480, the half car looks equal to the full car. The smooth
normals (`2026-12-28-smooth-normals.md`) hide the facets, and only an outline can show
them. At a quarter, the tyres and the wheel rings are visibly polygons.

Two conclusions follow:

1. A lower sample count is the cheapest large gain.
2. One divisor for all parts is the wrong rule. The body panels had triangles to
   spare when the wheels did not. The rule must measure the ERROR of each curve.

A sample count also has a floor. `vent_blades` and `seams` of the car have 15,528
triangles at every setting, because they have flat faces or authored counts.

### 2.3 Draws against merging

`main` has no merge pass. The table counts the primitives that remain when one merge
rule applies inside each rigid-motion group.

| asset | groups that move apart | today | same material | equal material values | plus one palette for plain colours |
|---|---|---|---|---|---|
| car | 1 | 58 | 37 | 19 | 10 |
| iris hatch | 17 | 76 | 70 | 60 | 33 |
| hexapod | 60 | 154 | 134 | 128 | 66 |
| gearbox | 11 | 17 | 13 | 13 | 13 |

- A merge by material is strong for a static asset and weak for a machine. A machine
  has many moving groups, and one group cannot merge with another.
- The palette is the large gain for a machine. A plain colour needs no texture of its
  own, so all plain colours of a group can share one material.
- "Plain" means opaque, with no texture and no emission.
- The car has no joints, so its wheels merge into its body. A car for a game needs a
  joint for each wheel first.

## 3. The work

### Part 1 — An engine test in CI

A script exports the hatch, imports it in headless Godot, and asserts the rows of
§2.1. Godot is one free binary of 62 MB. A person makes the same check in Unity once
for each release, with a written list, until a licence exists.

This Part is first, because each later Part can break an import.

### Part 2 — A quality setting

**One error, not many counts.** The realizer takes one length `ε`: the largest
distance between the exact curve and its chord. An arc of radius `r` and angle `θ`
then needs `n = ⌈θ / (2·acos(1 − ε/r))⌉` segments. A tyre gets many segments and a
bolt gets few. The functions that hold fixed counts today are the ones that read
`CYL_SEG`, `SPH_SEG`, `FULL_TURN_SEG`, `ARC_SEG`, `CUBIC_SEG` and the loft `STEPS`.

The setting may also differ from part to part, so a caller can give a wheel more detail
than a bracket. The export reports the triangle count of each part.

**What can go wrong.** A coarse shaft can touch a coarse bore, because both are
polygons. So the clash review must run on the mesh that ships, and curves that lie on
the same circle must have the same samples.

### Part 3 — The merge pass

Build the pass of the static-merge plan, with these additions from §2.3:

1. the group key is the nearest moving ancestor, then the material BY VALUE;
2. all plain colours of a group share one palette material;
3. a part with a joint, a port, or a visibility switch never merges away;
4. the `aitna_*` record states which parts are in each merged mesh.

It is a choice at export (`--merge parts|all|none`). RULED 2026-12-31: it is ON by default,
at `parts`, where each named part stays a node. DECISIONS, "An export merges the copies
inside a named part", has the rules and the numbers. Rule 2, the palette, is not built.

### Part 4 — Collision shapes

Each part gets a simple solid: a box, a cylinder, a sphere, or a convex hull. The
program already says which one, because the part was built from them. A part with a
hole gets more than one solid, or the hole closes for the player.

The shape rides its joint, so the hatch blocks the player when it is shut and lets the
player fall through when it is open. Godot reads a name suffix (`-convcolonly`) as a
collision shape. The form for Unity needs a survey (Q3).

### Part 5 — Detail levels

A detail level is one more export at a larger `ε`. Godot makes its own levels at import
(`generate_lods` is on by default), so this Part waits for a consumer that needs it.

### Part 6 — Decals and liveries that an engine can change (`layers` RULED 2026-12-31, not built; `--variants` UNRATIFIED)

Today the GLB bakes each decal into the colour picture of its host. That is one draw, and it works in each
reader. But a game cannot change the colour of the mark or take another mark, and a host with a pattern
that repeats gets one large picture of its own. The mark also takes the metal and the roughness of the host
(TECH_DEBT, "A decal in the GLB keeps the metal and the roughness of its host").

glTF 2.0 has no layers of pictures in one material. Two ways exist that need no new extension from a reader:

1. **`--decals layers`: each mark is its own thin mesh.** The mesh follows the faces of the host below the mark and
   stands a small distance in front of them. Its material has a white picture with the cover as the alpha, and
   `baseColorFactor` holds the colour. A game changes one number for another colour, and one picture for another mark.
   The host keeps its own material, so its pattern can repeat. The mark has its own metal and roughness. Cost: at
   least one draw for each moving group with marks, and pixels that the graphics card shades two times. All marks of one
   moving group and one colour can share one picture and one draw.
2. **`--variants PARAM`: each option of a named choice is in one file**, with `KHR_materials_variants`. It holds
   only when the param changes materials alone, which the slider link of the live view decides already. Else the
   export stops with an error. The extension has ONE flat list, so two params give each combination. Who reads it
   (checked 2026-12-31): Unity glTFast imports it. The importer in the Godot source does not name it.
   Unreal is not checked. A reader that does not know the extension shows the default.

A custom shader with a mask of areas ("this area takes the team colour") is the usual way in a game with many
players. glTF cannot carry that shader. The export can write the mask as a separate file and name it in the
`aitna_*` record; this waits for a consumer that asks.

**RULED 2026-12-31: the export gets `--decals baked|layers`.** `baked` is today's file and stays the default, because it
is the fastest to draw. `layers` is off by default. `--variants` is a proposal and is not ruled: do not build it.

The pictures of the marks and their cover are those that the live view makes for an instant
pick, so the live view comes first.

#### Design of `--decals layers`, from a measured prototype (2026-12-31, UNRATIFIED)

The prototype is a script that writes the GLB; no code of the export exists. "Lost" is the part of the mark that the host hides:
the worst of up to 10 views, from 0° to 84° off the normal, with a near plane of 0.1 m.

1. **The mesh is the faces of the host, cut to the box of the mark in the development of the host** (`decal.rs`: the plane of a flat face, the
   unrolled wall of a cylinder). A flat rectangle covers a hole, spans the grooves between the boards of
   `breakable_crate`, and leaves the wall of `reactor_drum_label`. The cut costs 12 triangles on the crate, 52 on the drum and 111 on a plate with two holes.
2. **The mesh stands in front of the host.** The same vertices with no distance work in three.js (0 % lost at 1 m to 50 m), but not in Godot 4.4.1.
   Its import rounds the positions of each mesh to 16 bits in the box of that mesh, so equal corners are no longer equal: 9 % to 59 % lost. With that
   compression off, nothing is lost. An export cannot rely on it.

   | distance, 24-bit depth, three.js | 1 m | 3 m | 10 m | 20 m | 50 m |
   |---|---|---|---|---|---|
   | 0 | 79 % | 72 % | 75 % | 67 % | 52 % |
   | 0.2 mm | 2.8 % | 0.9 % | 3.5 % | 4.8 % | 43 % |
   | 0.5 mm | 0 | 0 | 0 | 0.01 % | 41 % |
   | 1 mm | 0 | 0 | 0 | 0 | 14 % |
   | 2 mm | 0 | 0 | 0 | 0 | 0.4 % |

   The model of `W-ZFIGHT`, `z² / (n · 2²⁴)`, gives 0.24 mm at 20 m and 1.5 mm at 50 m, so two times the model is enough. Proposal:
   `h = max(2 z² / (n · 2²⁴), 2 · size / 65535)`, with `z` = 20 m, `n` = 0.1 m and `size` the largest side of the host. That is 0.5 mm for a host up to 16 m.
   A camera of 50° and 1080 rows sees 0.5 mm as less than one pixel from 0.6 m on, at each angle. A mark on a mark stands `h` higher again.
3. **`alphaMode` depends on the mark.** A plain rectangle needs no picture and is `OPAQUE`. A mark with a mark above it is `MASK`. Each other
   mark with a picture is `BLEND`. Two `BLEND` meshes on one face are wrong: three.js and Godot sort them by their centres, and the upper mark was
   gone in 3 of 8 views. With the rule it is there in all 8, in both. `MASK` for all is safe also, but thin lines break when the mark is 20 pixels wide,
   and the mark is almost gone at 8.
4. **The node of a mark is a child of the node of its host,** so it moves with it. Tested on 8 flaps with a hinge each. The merge pass joins marks as it joins
   parts, with one change: marks with `BLEND` may merge, because the host hides each mark that a nearer one could cover.
5. **Names.** The wire does not carry the name of the `surface`. The compiler must keep it beside the region, as `PartNode::names` does.

| model | draws baked / layers | file, kB | texture memory with mipmaps, MiB |
|---|---|---|---|
| `warning_placard` | 2 / 2 | 25.7 / 8.2 | 0.33 / 0.01 |
| `breakable_crate` | 9 / 9 | 3730 / 3715 | 22.7 / 21.5 |
| `decal_placard`, 5 marks | 2 / 6 | 63.5 / 14.5 | 5.3 / 1.7 |
| 8 flaps with a hinge | 16 / 16 | 15.2 / 19.7 | 0.33 / 0.33 |
| a wall of 4 m with a repeating pattern and one mark | 2 / 2 | 324 / 156 | 42.7 / 21.7 |

No merge ran for this table. A baked mark costs a draw also: its faces have a material of their own.

Open: Q6, the view distance of 20 m, which a user could set. Q7, a mark over a seam of a moving group: a mark has ONE host part today, so
the case does not exist until a mark can span parts.

## 4. Where a user sets this

The CLI and the IDE use the same names, the same defaults and the same code. The IDE
export panel shows the triangle count and the draw count before the download.

## 5. The acceptance test

The hatch passes when all of these are true in Godot AND in Unity:

1. It imports with no error, at the correct size, with all parts named.
2. The clip plays and repeats with no visible jump.
3. A ball falls on the shut hatch and stays on it. It falls through the open hatch.
4. It has at most 20,000 triangles and at most 35 draws.
5. One picture of it, next to a picture from the IDE, shows no difference that a
   person can name.
6. One hundred copies run at 60 frames per second on a machine that we name in advance.
7. A change to 9 blades exports again, and rows 1 to 6 stay true with no manual step.

Row 4 is a proposal. The half setting gives 24,152 triangles, the quarter 18,292, and
the palette gives 33 draws. Row 7 is the row that a generated mesh cannot pass.

## 6. Open questions

- **Q1 — the default. RULED 2026-12-28 (Alex).** An export with no option keeps today's
  detail. A lower detail is an option, and a HIGHER detail is an option too: a final
  render of a CGI scene can use a very high triangle count. So `ε` has no upper limit on
  detail by design; the export reports the count and the file size before a large write.
- **Q2 — a facet count that an author writes. RULED 2026-12-28 (Alex).** It is a form and
  not a detail level. `bevel` always means flat faces, and `round` always means the exact
  arc. `bevel(r, segments: 3)` is three flat faces with sharp edges, at every quality
  setting. `round(r, segments: 3)` is an error that names `bevel`. DECISIONS, "`bevel` is
  flat faces and `round` is the exact arc". Not built.
- **Q3 — collision in Unity.** Which form do the two common importers read?
- **Q4 — preset names.** `--quality low | medium | high` as names for three values of
  `ε`, relative to the size of the asset? A bolt and a crane cannot share a length.
- **Q5 — how a user asks for the merge. RULED 2026-12-31 (Alex); this replaces the ruling of
  2026-12-28, "off by default".** The merge is on by default and joins the copies inside one
  named part, so named parts stay distinct. `--merge all` joins all that moves together, and
  `--merge none` joins nothing. The merge also combines materials with equal values. This
  answers Q1 and Q2 of the static-merge plan.
