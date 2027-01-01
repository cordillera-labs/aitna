# Grain that follows a bend: steam-bent wood and glulam

**Status:** RULED by the user, 2026-12-31: "go straight to bend". The answers to the three questions are in §14.
`length(path)`, `solid |> bend(along: path)` and the cut after the bend are BUILT (steps 1 to 3 of §15). A Frame through
the bend (step 4, §18) is PARKED, and the showcase (step 5) is BUILT: `aitna/gallery/two_bows.aitna` and `glulam_arch.aitna`. The spellings A and B of §6 are not taken.

Part 1 (§1 to §9) is the study that led to the ruling. Its prototype had an option `proto_rail:` on a pattern, and it
did not land. Part 2 (§10 to §15) is the design of `bend`. §16 and §17 say where the build differs from it.

**How this file retires:** the decision is in `DECISIONS.md`. The file moves to `completed/` with step 5. `DEFERRED.md` holds step 4.

## 1. What it denotes

A solid pattern is a field `φ` over the part's object space. The part is cut from it, so each cut shows the inside. A
curved part of wood thus looks SAWN from a block: the lines leave the edge.

Steam-bent wood is the same field, put on BEFORE the bend. Let the rail be a path `C(s)` with the arc length `s`. Let
`U(s)` and `V(s)` be the two axes that `sweep` gives to its section (`realize::section_frames`). The bend is the map

    B(s, a, b) = C(s) + a·U(s) + b·V(s)

It takes the straight piece `(s, a, b)`, in metres, to the part. The colour at a point `p` of the part is `φ(B⁻¹(p))`.
`frame:`, `stretch:` and `phase:` keep their meaning, and they read the STRAIGHT piece: its X runs along the rail, from
the start of the rail.

Three facts follow, and each one is what a bent stick does:

- The rail is the neutral line. A `pitch:` along it is exact.
- At the offset `a` to the inner side of a bend with the radius `R`, a length along the grain is `1 − a/R` of its length
  on the rail. The outer fibres are longer and the inner ones shorter.
- Across the grain nothing changes. A growth ring keeps its thickness, and the end shows the same rings as before.

**A cut needs no rule of its own.** The field is defined at each point near the rail, and not on the surface alone. So a
face that a boolean makes reads the same field, and its lines meet those of the side at the edge.

## 2. The inverse, and where it is not unique

`B⁻¹(p)` is the nearest place on the rail, with the offset in the axes there. `texbake::Rail::unbend` finds it on 512
stations of equal arc length. Between two stations it shares the step by the distances to the two planes across the rail.

| Case | What happens |
|---|---|
| Inside the tube of a legal `sweep` | One nearest place in each turn of the rail. A `sweep` refuses a section that is wider than its tightest bend, so `a < R`. |
| Beyond the centre of a bend (`a ≥ R`) | Two or more places are equally near. The pattern has a jump there. No point of the swept solid lies there. A block that is welded to the inner side can. |
| Two turns of one rail near each other (a coil) | The nearest place can be on the other turn, if the section is much wider than the gap. Not examined. |
| A closed rail | The arc lengths 0 and L are one place. The wood has a butt joint there, as a real hoop has its scarf. A twist of the frames is spread over the length, as in `sweep`. |
| Beyond an end of an open rail | The piece goes on straight. |
| A corner of a `polyline` | `U`, `V` and the direction turn over one station. The lines break there, as at a mitre. |

**Measured:** on an arc with the radius 5.2 m and 11.4 m of length, the largest error is 0.013 mm. This is the sag of one
station, `h²/8R`. A growth ring is 4 mm. Two unit tests hold the bound and the continuity
(`unbend_is_the_inverse_of_the_bend`, `unbend_does_not_jump_inside_the_bend`).

## 3. Which shapes have a rail

The field asks for a path and not for a shape. So any part can use it: a sweep, a bevelled sweep, a loft, a boolean.

- **`sweep`:** the rail and the axes are its own.
- **`loft([…])`:** it has no rail in the language. A path through the centres of its sections serves. The wood then keeps
  its thickness, and the loft is CUT from the bent stick. That is right for a tapered leg.
- **`revolve`, a hull, a soft form:** no rail. An author can still name a path.
- **A later `bend` operation** (§6, C) would own the rail and carry the field by itself.

## 4. How it meets the rules that exist

- **"A texture follows the part's object space" (R13, R18).** The rail is in the object space of the part, as `frame:`
  is. An instance, an `attach` and a joint carry both. A plain `|> move` in the part moves the shape, and the rail stays:
  the author must move the path too. This is the trap of the prototype. Each picture of the arch avoids it: a board is a
  sub-shape, and the arch is an instance.
- **The wall of a cut (AF-487).** That ruling says which OPERAND gives the space of a cut wall. This plan does not touch
  it, because the field is in the material here. Spelling C would need it.
- **`W-GRAIN-ACROSS`** (not built yet; it comes with `feat/grain-note`). It warns for wood alone, which is a pattern of
  `rings`. It fires when the longest side of the part is at least 4 times the next one and the trunk is more than 45° away
  from that side. It gives one row for each authored part, and none for the parts of a `fracture`.
  - **A trunk along a path** must be compared with the RAIL and not with the box. The straight piece has the rail as its X,
    so the test is the angle between the `normal:` of the trunk and X. A box says nothing about a bent stick.
  - **A possible second rule, not built:** grain that runs out of the side of a `sweep`. A part that is SAWN on a curve, as
    the right chair, has a box with no long side, so the rule above is silent. A real part breaks at that place. The test
    would be the angle between the trunk and the direction of the rail, at each place of the rail.
- **`stretch:` and the texel size.** The bake gives fewer texels along a fibre. With a rail that direction turns, so the
  prototype gives the same texels in each direction. A long board thus costs more texels than it needs.

## 5. The consumers

| Consumer | Prototype | What is missing |
|---|---|---|
| GLB | works: the bake reads the field at each texel | nothing in the file changes; no extension is necessary |
| Live view of the editor | NOT RUN. By the code, a slot with a rail takes the baked raster | a shader. Per corner, `(s, a, b)` as an attribute is right on the sides of a sweep, and wrong on a large cut face. Per pixel, an arc and a line have a closed inverse; another path needs its stations in a data texture and a search. |
| X-ray view | the cut face shows the mean colour, as for each raster | the shader |
| Blender (the reference) | not built | `texfield.py` and the node graph |
| IR | the 512 stations ride in the leaf | the path itself, as pieces. Each leaf holds all the stations: one bent bar with one wood is 2.0 MB of JSON, and 15 kB with no rail. |
| Animation | not examined | A bend that moves keeps `(s, a, b)` for each point of the WOOD. So a baked atlas stays right on a morph, and the texture needs no animation. A rail that a param changes needs a bake for each pose if the shape is built again. |

**The cost of the bake:** one bent bar with a section of 30 × 50 mm and a wood of three patterns, two runs each on 4 cores. The
time is that of the whole export.

| Texel | No rail | With the rail | |
|---|---|---|---|
| 0.4 mm | 2.3 and 2.5 s | 3.7 and 4.2 s | 1.6 times |
| 0.2 mm | 8.5 and 8.6 s | 13.1 and 15.6 s | 1.7 times |

Each pattern looks for the place again. One search for each texel would do, because the patterns of one wood share the
rail. A row of three arches at 1.2 mm did not fit into 15 GB of memory. At 2.5 mm it did. That is the number of the
rasters (some 140 boards, each with its own), and not the bend.

## 6. Three spellings

None of these programs builds today. Each one writes the same bent bow. The sawn bow is the program with no rail.

### A. The trunk goes along a path

`along` already means "carried on a path" in `sweep(…) along r` and `linear(…) along r`. A frame can take it too.

```
import std "materials" as mat
bow_chair = shape {
  let bow: Path = arc((0, 0, 0), 0.27, -14°, 194°)
  part bar = sweep(quad(0.024, 0.052)) along bow |> round(0.006)
  finish bar with: mat.oak(trunk: frame(origin: (0, 0.03, -0.035), normal: (1, 0.01, 0.01)) along bow)
}
```

For: each wood of the library takes a `trunk:`, so all of them bend with no change. Each pattern takes it through `frame:`.
Against: a `Frame` along a path is a new value. It must be refused where a pose is needed (`attach`, `place`).

### B. The finish goes along a path

```
import std "materials" as mat
bow_chair = shape {
  let bow: Path = arc((0, 0, 0), 0.27, -14°, 194°)
  part bar = sweep(quad(0.024, 0.052)) along bow |> round(0.006)
  finish bar with: mat.oak along: bow
}
```

For: one word in one place. It works for each material, also for one with no trunk, such as a brushed tube.
Against: one finish then has one rail. Two woods of one `mix` cannot have two.

### C. The shape is bent, and it takes its wood with it

```
import std "materials" as mat
bow_chair = shape {
  let bow: Path = arc((0, 0, 0), 0.27, -14°, 194°)
  part bar = cube((0.98, 0.024, 0.052)) |> round(0.006) |> bend(along: bow)
  finish bar with: mat.oak
}
```

For: it says what a workshop does. `sweep` stays sawn, `bend` is bent, and the finish has nothing to say. A moved part
cannot leave its rail behind. The straight piece can have holes and notches before the bend.
Against: it is a new operation on solids in both kernels, with its own faces, charts and cuts. A cut after the bend needs
the ruling of AF-487 in its full form. It is the largest of the three.

**Advice:** A first. It is small, it is true for cuts today, and the wood library works with it at once. C is the better
word for an author, and it can come later on the same map `B`. A does not close that way.

## 7. The pictures, and what they show

The prototype drew a chair two times, with a bent bow and with a sawn one, and a glulam arch with a taper through five
layers. The pictures and their sources did not land with it.

What the pictures do not show truly: a knot, the tear of fibres at a cut, the shine that turns with the fibre
(anisotropy), and the wane of a board.

## 8. Work for A (not taken; §15 has the work for `bend`)

1. The value, the checker and the messages (a rail with no length, an edge set, a rail far from the part).
2. The IR holds the path as pieces, and both kernels read it. Blender gets the same function.
3. The shader for arcs and lines, then for another path.
4. The texel size along the fibre.
5. `W-GRAIN-ACROSS` compares a trunk along a path with its rail.
6. A page in the language docs beside "Wood", and one program in the gallery.

## 9. Question that stays

1. Should a `sweep` of a sawn wood warn where its lines run out (the second rule of §4), or stay silent?

---

# Part 2: `bend`

## 10. What `bend` denotes

```
import std "materials" as mat
bow_chair = shape {
  let bow: Path = arc((0, 0, 0), 0.27, -14°, 194°)
  part bar = cube((0.98, 0.024, 0.052)) |> round(0.006) |> bend(along: bow)
  finish bar with: mat.oak
}
```

`bend` is a map of SPACE, and the solid goes through it. Let `P` be a path with the length `L`, the point `C(s)`, the
direction `T(s)`, and the axes `X(s)` and `Y(s)` that `sweep` gives to its section (op-sem §3.7.1). Then

    B(x, y, z) = C(s) + y·X(s) + z·Y(s),   with s = x + L/2
    bend(S, along: P) = { B(p) : p in S }

The map does not depend on the solid. So `bend(A ∪ B) = bend(A) ∪ bend(B)`, and the same holds for `∩` and `∖`. A cut
before the bend is the cut of the bent piece. The map keeps volume where the section is centred on the path (Pappus).

## 11. The rules, with their reasons

| # | Rule | Reason |
|---|---|---|
| 1 | **The X of the shape goes along the path.** Its Y and Z become the X and the Y of a section of `sweep`. `up:` has the meaning that it has in `sweep`: the Z of the shape follows it. | The woods of the library run along X, and so does a copy of `linear(…) along`. On a flat path the Z of the board then points up, as it did before. One frame law serves `sweep`, `linear` and `bend`. |
| 2 | **No stretch.** The layer `y = z = 0` keeps each length. The inner side gets shorter and the outer side longer. | Real wood does this. A stretch to fit would change the size that the author wrote, with no message. |
| 3 | **`y = z = 0` lies on the path.** The path need not go through the middle of the solid. | It follows from the map. An author bends two layers of a beam along ONE path, at two heights, and they stay in contact. |
| 4 | **A solid that folds is an error.** At each place, the solid must end before the centre of the turn: `1 − κ·d > 0`, with the curvature `κ` and the reach `d` toward the centre. The message gives the place, the radius there and the least radius that works. | Behind the centre the map turns the solid inside out. `sweep` refuses the same case. |
| 5 | **A corner of the path is an error**, if the solid reaches it. The message names `elbow` and `catmull`. | A corner has the radius 0, so rule 4 refuses each solid with a thickness. |
| 6 | **A path that comes back to itself** can make two parts of one solid cross. The realizer refuses it, as for `sweep`. | The map is right at each place, and the result is still no solid. |
| 7 | **The result is a Solid without `Faces`.** `planar on bent` is an error, as on a `sweep`. The message says: name the face, or cut and mark it, before the bend. | Most flat faces are curved after the bend. A selector by direction would name a different set for each path. |
| 8 | **Marks before the bend ride along:** a boolean, a `bevel`, a `round`, an `emboss`, an `engrave`. | They are a part of the solid. |
| 9 | **An anchor does not ride along by itself.** An author names a place on the path: `bow @ 0.3`. | `anchor` is a statement of the shape and not a part of the solid. PR 4 lets `bend` take a Frame, with the same map. |
| 10 | **Each solid pattern rides along**, and not wood alone. | The material is on before the bend. This differs from a plain `\|> move`, which leaves the pattern where it is (R13). The docs must say so. |
| 11 | **A cut after the bend is straight, and its wall shows the grain of the bent piece.** | The ruling of AF-487, with the straight place of each point in the role of the space of the solid that is cut. |
| 12 | **Two bends in a chain** are the product of two maps. The second one reads the shape that the first one made. | It follows from the map, and it needs no rule. |
| 13 | **A param in the path** builds again. A param that is ANIMATED is refused for a GLB, as each param that changes a mesh is today. | No new rule. A morph is possible later: the straight solid does not change, so each vertex has one place at each value. |
| 14 | **A Path, a Surface or a Frame in place of the solid is `E-SORT`** for now. | The map takes them too. Each one needs its own work, and no author has asked. |

## 12. How it is built

**The node.** `Geo::Bend { child, rail, up, start }`. The rail holds its exact pieces, as in `Sweep`. The realizer samples
it at the error length of the build. So no material holds a rail, and the 512 stations of the prototype go away.

**The mesh.** The realizer makes the straight solid. It cuts its triangles along the planes `x = xᵢ`, one for each step of
the path. Then it moves each vertex by `B`. An edge that two triangles share is cut at one point for both, so a closed
mesh stays closed. The steps come from the same function as those of `sweep`, with the outermost layer as the radius.

**The normals.** A smooth surface of the straight solid has its exact normal `n` (`shade.rs`). After the bend the normal is
`J⁻ᵀn`, with `J` the derivative of `B`. A flat face that the bend curves becomes a smooth surface with such normals.

**The grain.** The bake and the live shader read ONE thing: the place of each corner in texture space
(`Mesh::texture_space`). A corner of a bent solid keeps its place in the straight solid. The triangles are not wider than
one step, so a linear reading between the corners is right within the error length of the mesh. Thus **the live shader
needs no change**, and no texel looks for its place on the path.

**The wall of a cut.** Its triangles can be large, and they have no corner of the straight solid. So:

1. An entry of `Mesh::tex_maps` becomes a short list of steps: affine, unbend, affine, and so on. Today's entry is the
   list with one affine step. A placement `M` after the bend puts `M⁻¹` before the first step, and
   its carry `M` after the last step. `compose_tex(c)` puts `c` after the last step. A bend of a bent part makes a
   longer list. A wall takes the entry of the triangle beside it in the solid that is cut (AF-487), and that rule moves
   the number of a triangle, so it does not see what an entry holds.
2. The realizer cuts the triangles of such a wall along the same step planes, and it finds the straight place of each new
   corner by the nearest place on the path (`Rail::unbend` of the prototype, 0.013 mm on the arch).
3. The sides of the bent solid have a vertex at each of these planes already. So the wall and the side keep one edge.

An unbend does not mirror, so the mirror sign of an entry (`linear_det`) is that of its affine steps. These readers of
`tex_of` take the new entry too: `decal.rs`, `pieces.rs`, the caps of `loft` and `extrude`, `realize/three.rs`, and
`rust/aitna-wasm/src/realize.rs`.

In Blender, the bend moves the vertices and leaves the attribute `aitna_tex`, so an uncut part needs no more work. The
wall of a later cut takes its map from a fit to the corners of the operand (`_number_maps`). An affine fit is wrong for a
bent operand, so `_tex_by_face` must apply the bend steps of the operand.

The other way is one affine map for each triangle of the bent mesh. It needs no new kind of entry. It is not taken: the
grain jumps on a wall from one step to the next, and there are as many maps as triangles.

Where the nearest place is not unique, no point of a legal bent solid lies (rule 4). Two turns of a path near each other
(a coil) can still give the place on the other turn. The test for it is not designed.

## 13. `bend` and `sweep`

| | `sweep(section) along path` | `solid \|> bend(along: path)` |
|---|---|---|
| You give | a flat section | a solid that is straight |
| The length | that of the path | that of the solid |
| Holes, notches, tapers | after, or by `scale:` | before, on the straight piece |
| The grain of wood | sawn: the lines go straight through | bent: the lines follow the curve |
| Use it for | a pipe, a cable, a moulding, a curve that is cut from a plank | a chair bow, a glulam layer, a bent rod with a flat end |

## 14. Three questions, with the answers of the user

The user took all three advices, and `length(…)` for the third.

1. **Where on the path does the solid lie?** Advice: its `x = 0` lies at the MIDDLE of the path. A `cube` is centred, so
   it lands in the middle with no more words. A `move` in X before the bend slides it. The other choice is `x = 0` at the
   START: right for a `box` that begins at 0, and wrong by half a length for each `cube`.
2. **What happens to a solid that is longer than its path?** Advice: it goes on STRAIGHT beyond each end, and a note gives
   the two lengths. A chair bow with straight ends then needs an arc alone. The other choice is an error. A closed path is
   an error in both cases, because the two ends would cross.
3. **How does an author get the length of a path?** The language has no word for it. Advice: `length(bow)`, a number, so
   that `cube((length(bow), 0.024, 0.052))` fits when a param changes the path. With no word, the note of question 2 is
   the only place that says 0.980 m.

## 15. The order, as pull requests that land one by one

It stands on two branches that are not on `main`: `feat/sweep-scale-twist` (the frame law, `up:` on `sweep`, the exact
rail in IR 9.0) and `fix/grain-of-a-cut` (AF-487).

1. **`bend` in both kernels:** the node, the checker, the messages, the mesh, the normals, the grain on the sides. A wall
   after the bend is refused with a clear message until the next one. `W-GRAIN-ACROSS` compares the trunk with X before the
   bend, so it needs no special case.
2. **A cut after the bend**, on `fix/grain-of-a-cut`.
3. **`length(path)`**, if the user wants it. It depends on nothing, so it can go first.
4. **A Frame through `bend`**, for a part that sits on a bent one.
5. **The showcase:** the chair and the arch with `bend`. Pictures first.

The docs, the cheatsheet, GRAMMAR_SPEC, the op-sem and the corpus programs go with the PR that they describe.

## 16. Where the build differs from the design

- **The node holds the exact pieces of the path and the place of `x = 0`**: `Geo::Bend { child, path, at, up }`. A
  consumer that reads the wire alone thus makes the same mesh, at each detail.
- **The fold test reads the exact curvature** (`1 − κ·d < 0.01` is an error) and not the steps of the mesh. So the answer
  is the same at each `--geometry-detail`.
- **The steps of the mesh** are those of the path's curves, refined until one step turns at most 1/48 of a turn
  (1/24 at `low`, 1/96 at `high`).
- **The grain is one affine map for each triangle of the bent mesh** (`Mesh::tex_maps`), and not a list of steps. The bake
  and the live view need no change for it. It is exact at each corner, on the sides and on a cut from before the bend.
- **A cut after the bend is not refused.** §17 has its grain.

## 17. A cut after the bend, as built

**The fault.** Each FLAT FACE of a cut takes ONE texture map (AF-487), and a bent board has one map for each triangle. So
the face of a long cut read the grain of ONE place. This is the largest error across the grain, against the exact way back
on an arc:

| The cut, after `bend` | Radius | Before | Now |
|---|---|---|---|
| a notch of 20 mm | 200 mm | 1 mm | 0.3 mm |
| a notch of 120 mm | 200 mm | 13 mm | 0.4 mm |
| a flat of the outer side, 10 mm deep | 200 mm | 71 mm | 0.4 mm |
| the top planed off the whole bow | 200 mm | 386 mm | 0.4 mm |
| a flat of a beam, 50 mm deep | 3 m | 184 mm | 4.9 mm |

What is left is the distance of the mesh from the arc between two steps: 0.43 mm at 200 mm, and 6.4 mm at 3 m. The bent
board without a cut has it too.

**The build.** §12 makes an entry of `tex_maps` a list of steps, and each reader of a map must then learn it. This is smaller:

- **A way beside each map** (`rail.rs::Way`, `bend.py::Way`): the rail of each bend with the matrix before it, and one
  matrix at the end. The map itself stays affine, so the bake, the live view and the decals do not change. A move of the
  solid changes the first matrix, and a placement the last one.
- **The wall picks a WAY** by its longest rim, where it picked a map. All triangles of one bent board have one way.
- **The wall is cut at the planes of the steps** (`bend.rs::follow`, `realize.py::_follow_bend`), and each piece takes the
  affine map of its own place. A new point on an edge goes to both its triangles, so the solid stays closed. The cut comes
  after the boolean and its store, and an edge never moves, so the form is the same.
- **The place of a wall point** comes from the rim and goes on along the edges of the wall (`Rail::back`). A straight
  segment in the solid meets the plane of a step one time at most. So the walk finds the right turn of a coil, which §12
  left open. A point of the rim takes the place that the side of the board gives it, so the two agree there to the last digit.
- **Only inside `csg::patterned`.** A solid with no pattern has no way, and its mesh does not change.
- **Not in it:** the inside of a piece of a broken part (`breaks`). It takes one map, as each such face did before.

`rail.rs` is a module of the layer `form`. So `geom` does not need `bend` any more, and one line of `core_layers.txt` is gone.

**The tests** read one table, `rust/aitna-core/tests/bend_cut_cases.json`, in both kernels: cuts on an arc against the
exact place, and the law that the grain does not jump at an edge, on a wave, a path in space, two bends, a mirrored and
scaled board, a cut of a cut, a coil, and a round hole.

## 18. A Frame through a bend (PARKED, `DEFERRED.md`)

With `B` the map of the bend and `J` its derivative at the origin of the Frame:

    bend(F) has   origin = B(F.origin),   normal = unit(J⁻ᵀ · F.normal),   up = unit(J · F.up)

- `J⁻ᵀ` is the rule for the normal of a surface. So a part that lies flat on a face before the bend lies flat on it after
  the bend, also on a slanted face.
- `up · normal = 0` before gives `up · normal = 0` after, because `(J u)·(J⁻ᵀ n) = u·n`. The Frame needs no repair.
- The origin lies on the EXACT path, as for `path @ t`, and it does not depend on the detail of the mesh.
- `1 − κ·d < 0.01` at the origin, a corner of the path, and a closed path that is too short are the errors of a solid.
- A rigid part on the Frame does not bend. A Point, a Path, a Surface and a FrameSet stay `E-SORT`.
