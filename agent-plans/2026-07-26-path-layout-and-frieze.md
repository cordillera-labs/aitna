# Plan — symmetry as language machinery: path domains, lattices, bonds, phase

**Date:** 2026-07-26 · **Revised:** 2026-12-29, measured again at `4c549167`
**Status:** READY FOR A RULING, target release 0.3. Nothing here is ratified. On 2026-12-29 the
user found the first recommendations fine "if we don't actually need the keywords", and asked that
the plan cover "all the useful glide wallpaper and frieze groups". The user then ruled on the
spelling: "useful names for the various symmetry groups as opposed to the technical jargon like
P2MG. Or a compositional thing that composes, semantic names." The technical names stay in this
plan and in tests only. So R3, R4 and Part F are
revised, and Part H is new. "Rulings" below
lists the decisions that the user makes. Each other question has an answer in its Part.

**The thesis.** The *surface* vocabulary is the artistic name people actually ask
for — `bond:running`, `dist:hex`, `herringbone`, `scales`, `glide`, `phase:wave`.
The *core* representation underneath every one of them is a symmetry group plus a
lattice basis. Authors get the word they were already reaching for; the compiler
gets an object it can reason about mathematically — to lint hand-rolled
arithmetic into the declarative form, to reduce a family to one template plus its
orbit, and to check only a fundamental domain instead of N copies.

Neither layer works alone. Group names on the surface would be a vocabulary
nobody asks for. Artistic names without the group underneath would be a bag of
special cases with no analysis, no canonicalization, and no way to steer an author
away from the fragile spelling.

**Provenance.** Proposed by Alex on 2026-07-25, from three cases: decorative bands along a
curve, footsteps along a curved path, and bolts on opposite sides of a seam. The text of
2026-07-26 is in the history of this file at `4c549167`. The Part letters are unchanged, because
other documents cite them.

**How this file retires.** A Part moves to `DECISIONS.md` when the user ratifies it and the build
lands, or to `DEFERRED.md` with a trigger.

**Files beside this plan** are in [attachments/2026-07-26-symmetry/](attachments/2026-07-26-symmetry/): six example assets that build today, and the
scripts behind each number here. `round/` holds the twelve programs of §0.2, as written, and `groups24.png` is the picture of the 24 groups.

---

## Rulings that this plan needs

| # | Question | Recommendation | Part |
|---|---|---|---|
| R1, **RATIFIED 2026-12-29** | Four pieces of code frame a path, and they disagree. Unify them? | Yes: the law of `sweep` for all. `travel` and `path @ t` change their roll, and the rig goldens change | G.1 |
| R2, **RATIFIED 2026-12-29** | How does a layout follow a path? | `linear(count: 12) along seam of { … }`. A copy has +X along the path, +Y to the left, +Z up | A |
| R3, **RATIFIED 2026-12-29** | How does an author write a pattern of a symmetry group? | By COMPOSITION, with no name of a group: a motif, rows, and a list that alternates. All 24 build today in 2 to 4 lines. One new argument: `alternate: rows`, `columns` or `chessboard` on `grid`, because the list alone depends on whether `cols` is odd | H |
| R4a, **RATIFIED 2026-12-29** | Which plain names, and where? | `pinwheel`, `flower`, `face`, `flipped` as LIBRARY functions, so the language gets no word | H.3 |
| R4b, **RATIFIED 2026-12-29** | Which bond words? | `bond:` with `running`, `hex`, `herringbone`, `basket` | C, H.4 |
| R4c, **RATIFIED 2026-12-29** | Does `turn: half` stay in, as ruled on 2026-07-26? | No, it is dropped. A list says it, and the angle is written in turns with `◌`: `of [link, link \|> rotz(0.25◌)]` | B |
| R5, **RATIFIED 2026-12-29** | Does `phase:` become an argument? | Yes, as an angle per copy, but LAST: authors write phases correctly by hand | D |
| R6, revised, **RATIFIED 2026-12-29**, spelling open | How does an author write a coil spring? | No `helix` operator. A swept POINT is a path, and the twist of a sweep makes it a helix: `sweep(point(0.1, 0, 0), twist: { s -> 5◌ * s }) along axis_line`. Then sweep a disc along it. `helix` is a LIBRARY function over that sweep, imported as `pinwheel` is | G.3 |
| R7, **RATIFIED 2026-12-29** but for springs | The order, and what leaves this plan | Frame law and `along`; `alternate:` with the bonds and the ornament library; marks; `phase:`. Springs come with the twist and the scale of a sweep (field-sort plan). Heights and patterns as textures go to the field plan | Slices |
| R8, **RATIFIED 2026-12-29** | What may a mark be? | Any flat region, turned, mirrored and laid out in any way. Today it is a `disc` or a `quad` | F |
| R9, **RATIFIED 2026-12-29** | How does a row fit a given length? | `linear(offset: 0.05) along edge` with NO `count:` takes the nearest whole number of steps and stretches them. Today both checkers accept it and no kernel builds it | H.5 |
| R10, **RATIFIED 2026-12-29** | Colours that swap, and strands that cross | Two woods come with `alternate:`: `finish field with: [maple, padauk]` follows the list. Over and under is not in 0.3. Both are one sign for each map of the group, the same law as a phase | H.5 |

---

## Part 0 — what is true today

Each row was run with `aitna check`, a Rust export and the Python IR.

| # | The text of 2026-07-26 said | On 2026-12-29 |
|---|---|---|
| 1 | A path clause needs no grammar change | **True for the grammar, false for one parser.** The operand of a clause has no clauses (GRAMMAR_SPEC, `operand`). The reference parser gave the `of { … }` to the path. Fixed on `fix/silent-layout-words` |
| 2 | The brief promises `place (along seam count:12)`, and nothing builds it | Still so. That spelling is `E-PARSE` now. **`linear(…) along seam` checked clean and built a straight row** (AF-210, refused on the same branch) |
| 3 | Each stamper goes through one path; `mirror` is the one improper map | Still so. A mirrored rig keeps its hinge sense, also through two levels |
| 4 | A reflection at each station of a curve is not safely authorable, because it skips the pseudovector law | **False now.** `leg(…) \|> scale((1, -1, 1)) \|> align((path @ t))` turns the hinge axis correctly, with no diagnostic |
| 5 | An oblique `mirror` is silently wrong | Fixed (DECISIONS, "`mirror` is a Householder reflection") |
| 6 | `grid` drops the z of `gap:` | Fixed: `E-ARG` |
| 7 | There is no `length(path)` | Still so, and still right (see "measured geometry") |
| 8 | A mark comes from `grid`, `linear`, `ring` and `radial` only | Still so. `scatter` of a mark, a mirror of marks and a group of marks are `E-SORT` |
| 9 | A bare `linear` of a unit with a free joint earns `I-INERT` | **False now**, for a call with no driver argument. All the copies are inert, and nothing says so |
| 10 | A parametric helix is not authorable | Still so: `E-ARG` for a list from `map`, and for a `let` that names a list |
| 11 | — | An unknown word was silent: `panel(dist: hex)` built the default. Refused on the same branch |

### 0.1 What composition does today

- **A glide on a straight axis:** `mirror(axis: y) of { i: index -> linear(…) of { … } \|> move((i * pitch / 2, 0, 0)) }`.
- **A glide on a curve:** `linear(count: 14) on ribbon of [right, right \|> scale((1, -1, 1))]`,
  where `ribbon` is a segment swept along the path. There is no index and no sign.
- **Two sides of a curved seam:** `linear(count: 8) on ribbon of { mirror(axis: y) of { bolt } }`.
  The body is in the frame of the station, so the mirror is local.
- **Links that turn:** `linear(…) of [link, link \|> rotz(0.25◌)]`.
- **Dihedral pairs:** `radial(…) of { mirror(axis: y) of { blade } }`
  ([dihedral_impeller](attachments/2026-07-26-symmetry/dihedral_impeller.aitna)).

So the gap is not expressiveness. The gap is a direct word for a path, the stagger of rows, the
helix, marks from `scatter`, and an object that the compiler can read.

### 0.2 The cold round of 2026-12-29

Twelve cold Sonnet authors, one shot each, four briefs that name no construct. Arm A read the
cheatsheet. Arm B read it with one paragraph more: layouts can stagger, offset a phase, follow a
curve and alternate, and the spelling is not given.

| Brief | Arm A, by hand (1 author) | Arm B, with a word if they want one (2 authors) |
|---|---|---|
| garden wall | correct, 6 parts, whole and half bricks apart | **no word at all**, twice: 4 and 5 parts by hand, correct |
| crawler with a ripple | correct: `phase - i * lag`, `gait + side * pi` | the same by hand, twice, correct. Second choices: `phase: pi` on `mirror`, `phase: ripple_lag` on `linear` |
| lamps on a winding path | correct, with 14 lines of arc trigonometry | **`linear(count: posts) along route of { … }`, twice** |
| boot prints | correct shape, `side = 1 - 2 * mod(i, 2)`; one `E-BIND`, a parameter named `along` | once `linear(count: prints, alternate: half_track) along route of [left_print, right_print]`; once by hand on a circle |

What it says, for a small sample:

1. **`along` is the word.** All three authors who followed a curve with a layout wrote the same
   clause. Both checkers accept the two lamp files in silence, and the export then stops.
2. **They agree on the pose:** +X along the path, +Z up. `align((path @ t))` gives +Z along the
   path, and one author avoided it for that reason.
3. **A phase is not hard to write.** Three of three crawlers push every foot forward, measured on
   the meshes, and all three wrote a later leg as MINUS.
4. **Nobody wrote `glide`, `bond`, `wave` or `opposed`.** For two sides, the author used a list of
   two prints.
5. **Two authors could not find how to make ONE reflected copy.** `mirror` gives both. The answer,
   `scale((-1, 1, 1))`, is not in the cheatsheet. This is a documentation defect.
6. All three walls give an odd course one whole brick fewer, and a half brick at each end.

---

## The core, as the code can hold it

**A layout is a list of maps.** Let `S` be the template: the body of the `of` clause. Copy `k` is
`M_k · S`, where `M_k` is the stamp map of op-sem §5.3 (`_frames_for` and `_stamp` in
`aitna/bpy/evaluator.py`, `grid_stamps` and its siblings in `rust/aitna-core/src/compile.rs`).
Today the kernels compute the list and forget the rule behind it. The core keeps the rule: a
short list of GENERATORS, each a map with a count.

| Spelling | Generators | Relations |
|---|---|---|
| `linear(count: N, offset: d)` | `T`, a move by `d` | none |
| `ring(count: n)`, `radial` | `R`, a turn by `tau / n` | `R^n = 1` |
| `mirror(axis: x)` | `M = I − 2 n̂ n̂ᵀ`, `n̂` the unit normal of the plane (`_mirror_mat`) | `M² = 1` |
| `linear` of the cycle `[e, m(e)]` | `G`, one step and a reflection | `G² = T`, a move of two steps |
| a nested layout | both lists; the outer map applies last | how the two commute |

**A bond is a lattice with a cell.** Copy `(r, c)` sits at `c·b_u + r·b_v + s(r, c)` and turns by
`θ(r, c)`. `b_u` and `b_v` are the two steps of `gap:`. `s` and `θ` depend on `r` and `c` modulo
the cell. The table is complete, and `attachments/2026-07-26-symmetry/bonds.py` tests in whole numbers that each bond covers
each unit square exactly once.

| Bond | `b_u`, `b_v` | cell | condition |
|---|---|---|---|
| `running` | `(p, 0)`, `(0, h)` | `s = (p / 2, 0)` on odd rows | none |
| `hex` | `(p, 0)`, `(0, p·√3 / 2)` | the same `s` | one pitch gives both steps |
| `herringbone` | `(w, w)`, `(2k·w, 0)` | one brick flat, one upright | brick length `k·w`, `k` a whole number |
| `basket` | `(k·w, 0)`, `(0, k·w)` | `k` bricks; the block turns when `r + c` is odd | the same |

Both constants are exact today: the hexagonal vent has `sqrt` nodes and no float on the wire.

**A phase is a map `φ` from the generators to the circle `ℝ/τℤ`.** Copy `g` runs the clock at
`t + φ(g)`. Three facts follow. The first two correct the text of 2026-07-26.

1. **The group limits a phase. It does not choose it.** `φ` is a homomorphism if and only if each
   relation sums to a whole turn. `attachments/2026-07-26-symmetry/character.py` solves the relations:

   | Layout | Phases that the group allows |
   |---|---|
   | row | any step |
   | ring or closed rail of `n` | `j·τ / n`, `j` a whole number: a whole number of waves |
   | mirror | `0` or a half turn |
   | mirror of a row, plane ALONG the row | any step, and `0` or a half turn for the mirror |
   | mirror of a row, plane ACROSS the row | `0` or a half turn for BOTH. A wave is not a symmetry |
   | mirror in a ring | `0` or a half turn for the mirror. The ring step is `0`, or a half turn if `n` is even |
   | glide with a step phase `ψ` for `G²` | `ψ / 2`, or `ψ / 2` plus a half turn |

   So "phases are derivable, not authored" is wrong as written. An author picks one of the allowed
   phases, and for a row that is a free number.
2. **A phase that is not a homomorphism is still a program.** Two rows that ripple outward from the
   middle are legal. The nested layouts add their offsets, and only the reductions of "What the
   core buys" are lost. The one real defect is a ring whose last copy does not meet its first.
3. **No phase makes a machine walk.** Let `p` be the push of one leg, averaged over a cycle. The
   push of copy `g` is `g·p`, and an average does not depend on the phase. The total is the sum of
   `g·p` over the copies, so it lies in the directions that every generator keeps.

   | Asset, measured on the meshes | Generators | Total push |
   |---|---|---|
   | `strider_body` | two mirrors, sides and ends | **0**. The front legs push against the rear legs |
   | `octopod_strider` | a ring of 8 | **0**. It turns on the spot |
   | `millipede_drone` | a row, and a hand-written `side: ±1` | **0**. The swing lacks its sign, so the left feet push backward |
   | `hexapod` | legs in a list; each gets its `heading` | forward, all six feet |
   | [strider_walks](attachments/2026-07-26-symmetry/strider_walks.aitna) | a mirror for the sides, a ROW for front and rear | forward, all four feet |
   | [millipede_declared](attachments/2026-07-26-symmetry/millipede_declared.aitna) | a mirror for the sides, a row | forward, all twenty feet |

**The four gaits.** `octopod_strider` and the tripod of `hexapod` are homomorphisms (ring step
half a turn; `k·π` in ring order, `6π` a whole number of turns). The metachronal wave of
`millipede_drone` is one too: 1.6 waves over an open row. **`strider_body` does not fit.** The
claim that one word lets it walk is false: a mirror across the walking direction reverses the
step, and only a layout change repairs that. **`hexapod` fits in phase, not in motion:** its legs
are not images of one leg, because `heading` turns each stroke back to the front.

---

## Part A — `along`: the 1-D placement domain

A `Path{Framed}` is a 1-D placement domain with a chart `χ: [0, 1] → Frame`, as a `Surface` is a
2-D one. The rules of "Mounting on a surface" apply one dimension down.

```aitna
part rivets = linear(count: 12) along seam of { rivet }
part beads  = linear(count: 20, offset: 0.04) along seam of { bead }      # 40 mm of arc length
part crest  = linear(count: 5) along (seam @ 0.2..0.8) of { fin }
part trail  = linear(count: 14) along route of [right_boot, left_boot]
part lamps  = linear(count: 7, up: (0, 0, 1)) along hill of { lamp() }    # each post vertical
```

- **The pose of a copy:** +X along the path, +Y to the left, +Z up. This is the frame of a ribbon
  whose section lies flat, and it is what the cold authors assumed.
- **With no `up:`**, the frame is that of `sweep` (Part G.1): on a slope the copy leans with the
  path. **With `up: v`**, +Z is exactly `v`, and +X is the direction of the path without its part
  along `v`. A path that runs along `v` has no such direction, so the build refuses it there.
- **With no `offset:`**, the copies fill the path, both ends included, as on a chart. A closed path
  steps by `1 / N`.

| Question | Answer |
|---|---|
| A-1 `along (edges(s))` | Yes: one layout per edge. `sweep` has the same rule |
| A-2 closed rails | Step `L / N`. An `offset:` that does not divide a closed rail is `W-RAIL-SEAM`, and nothing snaps, because a silent change of a stated length is worse |
| A-3 `offset:` or `pitch:` | `offset:`. `linear` has it already, on a face too |
| A-4 which heads | `linear` only. `map` binds a value, `grid` and `ring` need two dimensions. Each of them refuses with a steer |
| A-5 a bare `spread:` | It stays refused. No author asked, and one word with two units is a trap |

---

## Part B — glide and turn

**R4: no new word.** A list in `of` is the glide, on a line and on a curve, for parts and rigs:

```aitna
part trail = linear(count: 14) along route of [boot, boot |> scale((1, -1, 1))]
part run   = linear(count: 6, offset: (0, 0, -pitch)) of [link, link |> rotz(0.25◌)]
```

The compiler reads the generator `G` from the list: entry 2 is entry 1 under one rigid map. This
costs one lint and no syntax. **It changes a ruling.** On 2026-07-26 the user ruled that
`turn:half` is in, for legibility. The reason stands, and the cycle now meets it. The word was
also wrong for its own example: `hanging_chain` turns by a QUARTER.

- **`I-CYCLE`** (new lint) replaces `I-FRIEZE`. It fires on `mod(i, k)` that selects a variant, a
  sign or a fixed angle, and it writes the list. It fires on `hanging_chain` today.
- **The cheatsheet gets one line:** "`scale((-1, 1, 1))` makes ONE mirrored copy".
- **`shift: half`** is not a separate argument. `bond: running` is that shift.
- The same list gives every group that needs a glide (Part H.3).

**Turns as the unit of an angle are a different question, and they are built.** The user asked
whether a turn saves conversions in the engine, after Casey Muratori's "Turns are Better than
Radians". It does, and the exact layer uses it: `rotz(0.25◌)`, `rotz(90°)` and `rotz(pi / 2)` all
become `["turns", 1/4]` on the wire, and `cospi`/`sinpi` give exactly 0 and ±1 there
(DECISIONS, Q6). A typed `1.5707963267948966` gives `6.1e-17` in the matrix instead of 0. So a
quarter turn is exact whether a layout word or a list says it, and `turn: half` would gain nothing
in the engine. The angle of a moving joint is still a float in radians (`rigmath`, `pose.mjs`).

| Question | Answer |
|---|---|
| B-a does a glide halve the pitch or double the stations? | Neither. `count` counts the prints, each step moves one pitch, and the pattern repeats after two |
| B-b `mirror(plane(…))` | Keep `normal:` and `at:`. The TODO entry "first-class `plane` syntax" owns the wider question |

---

## Part C — lattices and bonds

```aitna
part bricks = grid(rows: 9, cols: 6, gap: (0.225, 0.075), bond: running) of { brick }
part floor  = grid(rows: 8, cols: 8, gap: (0.20, 0.05), bond: herringbone) of { plank }
```

The cold authors did not write a bond word, and they built each wall correctly, in 4 to 6 parts.
So `bond:` saves lines and gives the compiler the lattice. It does not remove an error that
authors make. The hexagonal case is harder by hand (`√3 / 2`, and a turn of each cell), and no
brief of the round tested it.

- **C.1, `dist: hex`**, on `scatter`, `panel` and `fracture` lands with `bond: hex`.
- **C.3, `layers:` and `pack:`**: PARKED. Trigger: an asset that needs a space frame. `connect`
  already draws the struts. When it lands, the refusal of a 3-tuple `gap:` becomes conditional: a
  2-tuple without `layers:`, a 3-tuple with it. Do not delete the refusal.
- **Space groups** stay out.

| Question | Answer |
|---|---|
| C-a `bond:` or `lattice:` | `bond:` only. Two words for one argument would need a rule to choose |
| C-b does a bond change the count? | Yes: an odd row has one copy fewer, so each row stays inside the extent. All four walls of this plan do that. The author adds the half bricks as a second layout |
| C-c `bond:` on `linear` | `E-ARG`, with the cycle as the steer |
| C-d hex on a closed chart | A row closes by itself at any `cols`, and it keeps its full count there. Only a chart that is closed in `v` (a torus) needs an even number of rows: `W-RAIL-SEAM` |

---

## Part D — phase

**R5: `phase:` is an angle per copy, and copy `i` runs LATER by `i` steps.**

```aitna
part legs = mirror(axis: y, phase: pi) of {
  linear(count: 2, offset: (wheelbase, 0, 0), phase: pi) of { leg(phase: gait) } }
```

**Meaning.** The body of copy `i` is evaluated with the clock `c` replaced by `c − i·step`. The
clock is the one `loop` parameter of sort `angle` that the body reads. Zero or two such
parameters is `E-PHASE`, which names them. Nested layouts add their offsets.

**The case against it, stated plainly.** The proposed order put `phase:` first, as a small slice
of high value. The round does not support that. Three of three authors wrote the arithmetic
correctly, and a phase cannot repair a layout that cannot walk. What the argument adds is
analysis: the compiler can check that a ring closes, and it can use a half turn to halve a review.

| Question | Answer |
|---|---|
| D-a spelling | A named argument on the layout head. Both second choices of the cold authors have this form. No words `wave`, `opposed`, `even`: an angle says all three |
| D-b E-ANIM | Legal. The parameter still drives rigid maps only. The five rebuilt and cold walkers have this form today, and in each one the driver reaches all of its joints |
| D-c layout or sub-shape | The layout holds the offset. The sub-shape keeps `-> dof = expr` |
| D-d `chain` | The same `phase:`. The deflections add along the chain, and the clock offsets are independent of that |

**Checks:** `W-PHASE-SEAM` when `count · step` on a ring is not a whole number of turns, and for a
step on `mirror` that is not `0` or a half turn. Both can fire on `gait - i * step` in the source
TODAY, without the argument. Build the check first.

---

## Part H — ornament: the 24 groups, in place, as a mark and as a texture

### H.1 The matrix

One comma, all 7 frieze and all 17 wallpaper groups. `attachments/2026-07-26-symmetry/gen_groups.py` writes each program in
the language of today, runs both the check and the export, and tests the mesh.

| What is decorated | Result for the 24 groups | Statements for the pattern | Test |
|---|---|---|---|
| (a) parts on a flat face | **24 work** | one for the cell and one for the layout, over 4 to 15 lines | each map of the group takes each corner of the mesh to a corner: 0 missing |
| (b) parts on a curved face | **24 work, by hand arithmetic** | ONE layout for each map: 1 to 12, with a shift in chart fractions in each | unrolled cylinder: each copy within 0.1 mm of its place, on steps of 100 mm |
| (c) marks: inlay, engrave, emboss | **0 work** with an asymmetric motif | — | `E-SORT` or `E-CAP` (Part F) |
| (c′) an inlay by a flat boolean | **24 work on a flat plate** | 6 to 17 lines | each one builds; a mirrored layout must be written as one `map`, because `weld` refuses a group of groups |
| (d) a texture or a mask | **0 work** inside the language | — | the stock kernels have no motif. An `image:` tile drawn elsewhere repeats, but `scale:` is one number, so its cell has the proportions of the face |

Lines for each group, columns (a) and (b), without the leaf and the host:

| maps | groups | (a) flat, map by map | (b) curved | (a) flat, composed |
|---|---|---|---|---|
| 1 | `p1`, frieze `p1` | 4 | 1 | 2 to 3 |
| 2 | `p2`, `pm`, `pg`; frieze `p11g`, `p1m1`, `p2`, `p11m` | 5 | 2 | 2 to 4 |
| 3 | `p3` | 6 | 3 | 3 |
| 4 | `cm`, `pmm`, `pmg`, `pgg`, `p4`; frieze `p2mg`, `p2mm` | 7 | 4 | 2 to 4 |
| 6 | `p3m1`, `p31m`, `p6` | 9 | 6 | 3 |
| 8 | `cmm`, `p4m`, `p4g` | 11 | 8 | 3 |
| 12 | `p6m` | 15 | 12 | 3 |

That table is the pattern written the hard way: one entry for each map. **Written as a composition
(H.3), column (a) falls to 2 to 4 lines for every group, with no shift and no index.** Column (b)
keeps its cost for the patterns with staggered rows, with a chessboard or on a hexagon, because
rows of rows do not follow a curved face.

### H.2 The core: a lattice and at most 12 maps

**The proposal holds.** A group `G` is a lattice `B = (b_u, b_v)` and a list of coset maps
`g_1 … g_n`, `n ≤ 12`. Each map has whole numbers as its linear part and halves as its shift, both
in lattice coordinates. A frieze group has one step and `n ≤ 4`. `attachments/2026-07-26-symmetry/groups.py` holds the 24
tables in fractions. It proves that each list closes, that each map keeps the lengths of its cell,
and that no two groups are alike. (`cm` and `cmm` have 2 and 4 maps on a rhombic cell. The table
writes them on a rectangle with a second point at its centre: 4 and 8.)

**PLACE** is `⋃ g·S` over `g` in `G`. It is the layout of "The core", with `n` maps for each cell.

**FOLD is a map, not a new operation.** Let `rep(x)` be the point of the orbit of `x` in one chosen
region. Then `f = m ∘ rep`, and the field plan already has `f ∘ φ`: it calls it pullback, and
`frame:` and `uv:` are its other maps. So an ornament read as a texture is a pullback.

**Three corrections to the proposal**, measured in `attachments/2026-07-26-symmetry/fold.py`:

1. **A fold is not free of seams in general.** `rep` is continuous only for groups that
   reflections generate: `pmm`, `p4m`, `p3m1`, `p6m`, and the friezes `p1m1` and `p2mm`. For the
   other 18 it jumps at the border of the region. The jump does not show if the motif stays inside.
2. **PLACE and FOLD agree exactly when the motif stays inside one region.** With such a spot they
   agree on all 24 groups. With a spot across the border they differ on up to 11 % of the plane.
   So the DENOTATION of an ornament field is the union over the maps, as for parts. The fold is the
   fast way to compute it when the checker can prove "inside".
3. **One baked tile needs the lattice and not the fold.** Each pattern with a lattice repeats after
   `b_u` and `b_v`. Bake one cell, and write `UV = B⁻¹·(u, v)` on the vertices: a square image with
   repeat then serves every lattice, the oblique and the hexagonal one too. A plain procedural
   pattern with a period can have this today, without any group.

**A motif has a region, and that is a check.** In the first version of
[inlaid_table](attachments/2026-07-26-symmetry/inlaid_table.aitna) each leaf sat on a mirror line of `p4g` and covered its own
image. Two woods filled one place, and the checker and the export said nothing. The compiler can
read the maps of the copies (H.3) and compare the motif with its nearest image: `W-MOTIF-OVERLAP`.

### H.3 The spelling: motif, rows, alternation

**The composition is complete.** `attachments/2026-07-26-symmetry/compose.py` lists each motif, each layout and each
alternation, 140 on the plane and 15 on a line. It computes the group of each result from the maps
of the copies alone. They reach **17 of 17 and 7 of 7**.

1. **The motif** is one thing, or a rosette of words that exist: `radial(count: 4, radius: 0) of
   { leaf }` is a pinwheel, `mirror(axis: x) of { leaf }` a face, a `radial` of a `mirror` a flower.
2. **The rows** are straight, staggered by half a step, or hexagonal.
3. **The alternation** flips each second copy: along the row, row by row, or as a chessboard.

| Pattern in plain words | The group (for tests) |
|---|---|
| one, pinwheel 2, face, flower 2, pinwheel 4, flower 4; straight rows | `p1`, `p2`, `pm`, `pmm`, `p4`, `p4m` |
| face, flower 2; staggered rows | `cm`, `cmm` |
| pinwheel 3, pinwheel 6, flower 6; hexagonal | `p3`, `p6`, `p6m` |
| flower 3; hexagonal; its petals between the neighbours, or toward them | `p3m1`, `p31m` |
| one; every other row flipped left for right | `pg` |
| pinwheel 2; each second one in the row flipped | `pmg` |
| pinwheel 2; STAGGERED rows, every other row flipped | `pgg` |
| pinwheel 4; a chessboard of flipped ones | `p4g` |
| on a line: one, face, pinwheel 2, "reflected in water", flower 2 | `p1`, `p1m1`, `p2`, `p11m`, `p2mm` |
| on a line: footprints; pinwheel 2 flipped in turn | `p11g`, `p2mg` |

**Two corrections to the proposed list.** A straight chessboard of pairs is `cmm`, not `pgg`: `pgg`
needs staggered rows. And the direction of the flip decides: one motif with every other row flipped
top for bottom is `pm`, a plain mirror, and only left for right gives the glide.

**All 24 build today.** `attachments/2026-07-26-symmetry/gen_composed.py` writes each one. Both the check and the export
are clean, and the corners of each mesh are the predicted corners, all of them and no others.

```aitna
let pin: Shape = radial(count: 4, radius: 0) of { leaf }
part field = grid(rows: 9, cols: 9, gap: (0.1, 0.1)) of [pin, pin |> scale((-1, 1, 1))]      # a chessboard

let row: Group  = linear(count: 9, offset: (0.1, 0, 0)) of { pair }
let back: Group = linear(count: 9, offset: (0.1, 0, 0)) of { pair |> scale((-1, 1, 1)) }
part cloth = linear(count: 9, offset: (0, 0.1, 0)) of [row, back |> move((0.05, 0, 0))]       # staggered
```

The step of the rows is any vector, so the oblique lattice is `offset: (0.03, 0.09, 0)`. The rhombic
one is staggered rows. The question of two free steps is closed for a flat field.

**What a word must still add.** Three things, measured:

- **The chessboard depends on the parity of `cols`.** The list runs through the copies in order. With
  9 columns the program above is a chessboard. With 10 it makes stripes, in silence, and a closed ring
  NEEDS an even number. So: `grid(rows: 9, cols: 10, gap: 0.1, alternate: chessboard) of [pin, flipped]`.
  `rows` and `columns` are the other two. Without `alternate:` the list keeps its order, as today. The
  same argument serves two woods: `finish field with: [maple, padauk]` follows the list of the layout.
- **Rows of rows do not follow a curved face.** `bond: running` and `bond: hex` on `grid` give the
  staggered and the hexagonal rows on a chart.
- **One mirrored copy has no visible word.** Two of twelve cold authors looked for it.
  `scale((-1, 1, 1))` is correct, and it does not say what it means.

**Plain names are a library.** `attachments/2026-07-26-symmetry/ornament.aitna` defines `pinwheel(n, leaf)`, `flower(n, leaf)`,
`face(leaf)`, `flipped(leaf)`, `straight`, `staggered` and `hexagonal` as ordinary functions. Both
kernels build a program with them today. So a name costs no word of the language, a cold round can
change it, and the compiler sees the same layouts below it.

**The compiler recovers the group.** `classify` in `compose.py` reads the maps of the copies and
nothing else. It names each of the 15 other tables of `groups.py` correctly, and each of the 24
programs. The kernels hold these maps exactly for a flat layout. A texture tile needs only the two
steps of the rows (H.2, correction 3), and the layout states them.

**What the compiler says.** It never prints a technical name.

| Situation | Message |
|---|---|
| a list of 2 on a `grid` with an even `cols` and no `alternate:` | `W-ALTERNATE`: "10 columns repeat the same order in each row, so this makes stripes. For a chessboard write `alternate: chessboard`" |
| a chessboard on a closed ring with an odd `cols` | the same code: "the pattern does not meet itself: use an even number of columns" |
| a motif that touches its own image | `W-MOTIF-OVERLAP`: "the leaf covers its mirror image. Move it 6 mm from the middle of the flower" |
| `mod(i, 2)` that selects a flip or a shift | `I-CYCLE`: the list, or `bond: running` |
| a pinwheel written as separate turned copies | `I-ARRAY` exists: "`radial(count: 4, radius: 0)`" |

**Rejected:** `symmetry: p4g` with the standard names (the user's ruling), and a list of generators
(most lists close to no group).

### H.4 Which bond words remain

`running`, `hex`, `herringbone` and `basket`. The last two say how a tile of `k : 1` fills the plane.
A composition can place their bricks, but it does not hold the condition on `k`. Herringbone is also
the case where a table of maps would fail: its group is `pgg`, each brick sits on a half-turn centre,
and the four maps give each brick twice (`attachments/2026-07-26-symmetry/herringbone_is_pgg.py`). The composition has no such
trap, because a brick is a motif that nobody turns onto itself.

### H.5 What ornament needs past the 24

| Need | Answer | When |
|---|---|---|
| **Counterchange** (two woods, chessboard) | One sign for each map: `σ(gh) = σ(g)·σ(h)`, the same law as a phase. `attachments/2026-07-26-symmetry/colours.py` counts the sign maps: 3 for `p4g`, 7 for `p4m`, none for `p3`, so `p3` has no two-colour version. By hand today: one layout for each colour, as the table does | 0.3, with `alternate:`. `finish leaves with: [maple, padauk]` follows the list of the layout, and `alternate:` makes it a chessboard |
| **Over and under** (braid, knotwork) | The same sign, read as "exchange top and bottom". A map with sign −1 also reflects the normal | not now. Trigger: the first knotwork asset. A braid needs no sign: three strands are ONE strand and a step of a third of its period ([braided_valance](attachments/2026-07-26-symmetry/braided_valance.aitna)) |
| **A braid that bends** | Each copy is rigid, so a bend opens it. The right form is a curve in the chart of the ribbon, `tape @ (…)`: Part E | not now. A short period hides it: 0.066 m on this edge is closed, 0.10 m was open |
| **Fit a whole number** | R9. A closed rail then closes by construction | 0.3, with `along` |
| **A border that turns a corner** | A quarter turn takes one side to the next, for ANY frieze. A mitre that joins without a break needs a frieze with an upright mirror: `p1m1`, `p2mg`, `p2mm`. Both forms leave room for a corner motif, and the author writes it | composition. No word |
| **A closed frame** | Four rows and a list of four corners, 3 statements | composition |
| **Fringe, tassels, dentils, gadroons** | `up: (0, 0, 1)` hangs from gravity, and no `up:` follows the normal of the edge (Part A). Today: `move((edge @ t))` for gravity, a ribbon for the normal | 0.3, with `along` |
| **Rosettes** | `Cn` is `radial(count: n, radius: 0)`, `Dn` is the same of a `mirror`. Nested rings are one line each | works today |
| **Clipping**, as in marquetry | `cells ∩ region`, one line, flat. It refuses a nested group | works today, on one `grid`. Rows of rows are a nested group and do not clip; `bond:` and `alternate:` give one group |
| **The motif as a tile of a texture** | PLACE as a field on the surface, one baked cell | the field plan |

**Which groups close on which surface.** The question is which map identifies the two sides of the seam.

| Surface | Rule | What the checker says |
|---|---|---|
| cylinder | It unrolls without stretch. A pattern closes if and only if the way round is a lattice vector. `cols` is a whole number, so all 17 close, and all 7 close in a ring | nothing. A free `gap:` that does not divide the way round: `W-RAIL-SEAM` |
| torus | the same in both directions | the same |
| cone | It unrolls to a sector of angle `α`. A wallpaper closes only if `α` is a turn of the group about the apex: a half, a third, a quarter, a sixth, and their multiples. Rings of friezes always close | `W-SYMMETRY-CHART` for a wallpaper: it closes in the chart, and its cells shrink toward the apex |
| surface of revolution | Each ring closes. The step round shrinks with the radius, so a turn of a third, a quarter or a sixth is not a symmetry of the surface | the same warning for `p3` to `p6m`, silence for the rest |
| sphere | no wallpaper closes. Rings do | the same warning |
| loft | open in the chart. The steps are fractions, not lengths | the same warning |

### H.6 Three pieces, and where they hurt

All three check and export with the language of today.

| Piece | What hurt |
|---|---|
| [inlaid_table](attachments/2026-07-26-symmetry/inlaid_table.aitna): `p4g` in two woods, cut by an oval; a `p2mg` border with corner stars | The leaf on the mirror line, in silence. `weld` refuses a mirrored row, so each border is one `map` with `mod` and `floor`. Cutting solids failed: each PAIR of cuts builds and the whole set does not (AF-214). The flat form works, in 12 s |
| [frieze_vase](attachments/2026-07-26-symmetry/frieze_vase.aitna): `p11g`, `p1m1`, `p2` and gadroons | A band is `wall @ (0..1, 0.74..0.741)`, a trick for "at this height". The motifs are rigid, so wide ones stand off the wall. The counts are whole by hand |
| [braided_valance](attachments/2026-07-26-symmetry/braided_valance.aitna): a braid and tassels on a curved edge | 13 typed points for one strand. The count comes from the length of the edge, which the author cannot read. 1.26 M triangles and 31 MB, because 102 equal strands do not share a mesh (AF-113). `edge @ t` with `move` hangs a tassel in one line, and that is good |

### H.7 Proposed cold round, not started

After the ruling: 4 briefs (a leaf wallpaper that turns around each corner, a border of footprints on
a vase, a two-wood chessboard of an asymmetric motif, a hexagonal tile). Two versions of the
cheatsheet: the composition alone, and the composition with the library of plain names. 2 authors for
each brief and version: 16 authors of about 150 000 tokens, 2.4 M in total. A first form with 2 briefs
is 8 authors, 1.2 M.

---

## Part E — `S @ path`: a curve in a chart

Not in 0.3. `linear … along` needs a path in space, and the smooth-loft plan
([2026-12-28](2026-12-28-smooth-loft-and-surface-regions.md)) owns regions of a surface.

| Question | Answer |
|---|---|
| E-a spelling | `face @ (catmull([(10%, 50%), (50%, 80%)]))`: `@` samples a domain at each dimension |
| E-b the sort | `Path{Framed}` whose up direction is the normal of the host. Then `sweep`, `travel` and `along` work with no change |
| E-c hosts | Metric hosts first, as for relief |

---

## Part F — marks

**R8: a mark is any flat region on a chart.** RATIFIED 2026-12-29. The entry is in DECISIONS, "A mark
accepts any flat shape" (branch `ccr-b066933e-ni95f4` until it merges). The three steps below are
the implementer's proposal. Measured on 2026-12-29: a mark accepts `disc` and
`quad`. A `polygon` is `E-SORT`, an `ngon` is `E-CAP`, and `quad(…) |> rotz(pi / 4)` is not a mark
at all. Both shapes are symmetric by themselves, so NO group with an asymmetric motif exists as a
mark. Three steps, each useful alone:

1. **Footprints:** `polygon`, `ngon`, a curved outline, a region with holes, a boolean of flat regions, and the rigid pipes and reflections
   of all of them. The exact arrangement of regions (`exact2d.rs`, `arrange.py`) already takes any
   polygon; a flat inlay goes through it today.
2. **Layouts:** `scatter`, a list of marks, and `alternate:`. A pinwheel or a flower of a flat leaf is
   ONE region (`weld(radial(…) of { leaf })` builds today), so step 1 already carries every motif. The evaluator already computes the
   place, the turn and the scale for `scatter`.
3. **A group of marks as a target** of `finish`, `emboss` and `engrave`. This was F-e, "not now".
   Ornament needs it: a border of two motifs is a group.

**A mark that does not fit its host** (proposal, not measured). The compiler compares the outline with
the chart, not only the centre of the mark. An outline that crosses the edge of a face is `W-LAYOUT`,
which exists for centres, and the message gives the length that sticks out. An outline that covers a
closed wall more than once is an error, because it meets itself. To cut a pattern at the edge on
purpose, the author writes `∩ region`.

An INLAY is then one line, `finish leaves with: maple`: a mark with no height. It follows a curved
wall, which a rigid part does not. The palmettes of [frieze_vase](attachments/2026-07-26-symmetry/frieze_vase.aitna) stand off
the wall at their tips for that reason.

**F.3, a height that varies over a mark, moves to the field plan**
(`2026-12-29-field-sort.md`, on the branch `ccr-b066933e-ni95f4`). That plan has the operation:
`under`, `{(u, z) : 0 ≤ z ≤ h(u)}` over a chart. Two scalar algebras for one height would be a
defect. The reasoning below goes with it.

### F.2 What relief accepts today

- **Target:** a NAMED charted mark, footprint `disc` or `quad` only — the checker
  says other prims are "a planned extension" (`checker.py:551-553`).
- **`depth:`** a positive scalar distance; not animatable (topology is a build
  knob).
- **`with:`** a Material/Texture — *paint*, not shape.
- **The height field is real and additive:** `height(p) = Σᵢ depthᵢ · [p ∈
  footprintᵢ]` — a sum of **binary indicators × constant depth**
  (`evaluator.py:450-470`). Overlap is exact: interacting marks are grouped, the
  footprint arrangement is computed exactly (`arrange.region_meshes` — every
  distinct overlap intersection is its own region), and each group realizes as at
  most two watertight solids with explicit step walls. Order-free, and an emboss
  cancelling an equal engrave is exactly flat (`evaluator.py:3799-3812`).

### F.3 The proposed generalization: a mark's height is a texture in [0,1]

Let a footprint carry a continuous `h: footprint → [0,1]` instead of a binary
indicator:

```
height(p) = Σᵢ depthᵢ · hᵢ(p)        with hᵢ ≡ 1 recovering today's semantics
```

**Every law survives** — the sum is linear in the contributions, so
order-independence, arbitrary overlap, and exact cancellation all hold verbatim.
`depth:` becomes the amplitude the [0,1] range maps onto, which is precisely the
requested reading.

**The syntax has a direct precedent one layer up.** `range:(lo,hi)` already
remaps a texture's [0,1] output, and *"on `normal:` that range IS the bump
amplitude"* (`aitna_cheatsheet.md:1174-1176`). So the material layer already has
heightmap-with-amplitude; the geometry layer does not. This Part is the geometric
sibling of a shading feature that already shipped — real geometry instead of a
faked normal.

It also **unifies the decal/relief duality**: a `finish` on an un-raised mark is
already a flat decal, and `emboss` raises it. Under one height field a decal is
just amplitude 0. And since an `image:` decal already honours the picture's alpha
to key its *shape*, keying its *height* from luminance is the same gesture.

**The honest fork — one algebra, two lowerings.** The exact region arrangement is
piecewise-constant *by construction*; that is what makes cancellation exact and
the output watertight with explicit step walls. A continuous heightmap cannot be a
region arrangement — it needs a displaced tessellation with a resolution knob,
which lands on the **ε-equivalence** side of the verification boundary
(`ROADMAP.md:33-56`) while the constant case stays byte-exact. So: keep the
constant case on the exact path, add a tessellated path for the continuous case,
and the algebra above is what says they compose.

**Answers, for the field plan to confirm.**

| Question | Answer |
|---|---|
| F-a, F-b, F-g the source of the height | `depth:` takes a field of distances: `emboss m depth: 0.004 * pattern(noise, scale: 8)`. It is separate from the paint, and it needs no new argument and no second language |
| F-c resolution | No knob on the mark. One tolerance, as for curves (the engine-ready export plan) |
| F-d a varying mark over a constant one | Add them, and promote the group to the tessellated path |
| F-e a group of marks as a target | Yes, step 3 of R8. `map` over faces still waits for the value-returning `map` |
| F-f other footprints | Any flat region, step 1 of R8. It does not wait for heights |

---

## Part G — path framing, helix, screw

### G.1 One frame law

**R1.** Four pieces of code frame a path today.

| Consumer | Law | Defect, measured in the Rust kernel |
|---|---|---|
| `sweep` (`realize.rs` and `realize.py`, `section_frames`) | parallel transport; a closed rail unwinds the rest of the turn | the seed switches at a slope of 64° |
| a layout on a swept ribbon (`chart.rs` and `chart.py`, a second copy) | parallel transport, with NO unwind | on a closed rail that is not flat, each copy tilts 22° against the mesh that it sits on. Open and flat rails: 0° |
| `path @ t`, so `align` and `attach` | world up, or world X past a slope of 64° | on a semicircular arch, copies step by 15° and then ONE step is **180°**. Two rails at 63° and 65° give opposite rolls |
| `travel` (`track_z_y` in `rigmath`, `pose.mjs`) | the track rule of Blender | no promise of continuity near vertical |

AF-212 holds the second and the third row.

### G.1.1 What everyone else does

Three families, and essentially nobody uses the fourth:

1. **Reference-vector / "look-at with up"** — `LookRotation(forward, up)` in game
   engines; Maya's motion paths (front axis + up axis + a *World Up Type*: scene
   up / object up / vector / normal); 3ds Max path constraints; Unreal spline
   components' default-up-vector; Blender's own `to_track_quat` (an *object*
   utility). Simple, predictable, **degenerate when the tangent nears the
   reference**.
2. **Rotation-minimizing / minimum-twist** — the convention DCC tools use for
   *curves specifically*. Blender curve data exposes a twist method with
   minimum-twist as its default (and modern geometry nodes expose the same
   trichotomy: Z-up / minimum-twist / free); Houdini's frame SOPs and sweep
   offer the same family. No degeneracy, twist-free, but the initial roll is
   arbitrary and a closed non-planar loop does not close (the holonomy defect).
3. **Explicit orientation modes + a guide curve** — the CAD answer
   (SolidWorks/Fusion/Onshape-class sweeps: follow-path, keep-normal-constant,
   follow-path-plus-guide-curve, twist-by-N-turns). Design intent beats
   canonicity; the author *names* the reference.
4. **Raw Frenet–Serret (TNB)** — used by nobody for authoring, and a non-starter
   here specifically: the normal is undefined at zero curvature, and Aitna's path
   set includes `segment` and `polyline`, which are *entirely* zero-curvature. It
   also flips at inflections.

Downstream formats offer no convention to inherit — glTF has no curves at all,
and USD's curve primitives carry no framing law — so this is a free choice on
merit. (The specific option names above are recalled, not verified; check them
before any of it is cited in `spec/`.)

### G.1.2 What agents expect

- Their **mental model** is family 1 — `LookRotation(tangent, up)` dominates the
  training data — so an agent will expect an `up:`-ish knob to exist and will
  not be surprised to find one.
- Their **quality judgement** is family 2: shown a sweep that twists, an agent
  calls it a bug. "Minimum twist" is what *correct* looks like.
- Decisively: **agents do not write degeneracy checks.** A reference-vector
  default guarantees a silent failure class in generated assets every time a
  curve goes vertical — and vertical is *everywhere* in this domain (masts,
  columns, conveyor risers, spiral stairs, coil springs). A law with no
  degeneracy is worth more to an agent than a familiar knob, and the knob can
  exist anyway as an explicit mode.

**Proposed.** Move the law of `sweep` into `rigmath`, pure and pinned, and let all four read it.
The default seed is world up, projected off the first tangent, at every slope. So the switch at
64° goes away. One start stays singular in any law: a path that begins exactly vertical has no
"up", and it takes world X. `roll: θ` turns the seed, and `up: v` replaces the law (Part A).
Retire `track_z_y`.

**What moves:** the axis that follows the path does not (`align` and `travel` keep +Z on it), but
the roll does on steep paths. `rigmath_golden.json`, `ide/src/pose.mjs` and the wire goldens with a
steep path change. The wire does not carry the law, so a reader of version 7 would pose a `travel`
part differently: this is a major version, and it should share a release with another one.

### G.2 and G.3 — helix and screw

**R6, RATIFIED 2026-12-29 (DECISIONS), after a remark of the user:** "it seems like we can compose simpler primitives into
things like helices and springs and twisted paths instead of doing like one-off functions." That is
right, and it needs no new primitive. The field-sort plan (2026-12-29) has the ratified law of a sweep
with a twist and a scale, each a function of the fraction `s` of the rail:

    X(s, p) = r(s) + F(s) · R(φ(s)) · diag(k₁(s), k₂(s)) · p

A profile is a set of points `p`: a region gives a solid, an outline a wall. **ONE point gives a
path.** That is the step of the dimension ladder (op-sem §3.4) below the ones that `sweep` has: an
outline gives a surface, a region gives a solid. Today the checker accepts `sweep(point(…)) along p`
with no message, and the build fails ("expected geometry, got Vec"). So the change is one sort rule,
`sweep(Point) along Path → Path{Framed}`, on top of `twist:` and `scale:`.

```aitna
let axis_line: Path = segment((0, 0, 0), (0, 0, 0.3))                            # spelling: open
let helix_line: Path = sweep(point(0.07, 0, 0), twist: { s -> 7◌ * s }) along axis_line
part spring = sweep(disc(0.009)) along helix_line
```

| Form | How |
|---|---|
| coil spring | a point, a twist, a straight rail |
| conical or barrel spring | the same with a scale `k(s)` |
| a strand of a rope, a vine round a branch | the same on a bent rail |
| a strand of a braid | the point `(1, 1)` with the pair `(k₁(s), k₂(s))`: any curve round the rail. It replaces the 13 typed points of `braided_valance` |
| twisted column, auger, screw thread | the PROFILE takes the twist, in one step |

`attachments/2026-07-26-symmetry/point_sweep.py` builds the first four from the formula. The picture is `swept_points.png` there. The helix agrees with
its closed form to 4·10⁻¹⁶ m.

**A spring needs two sweeps, not one.** A disc that stands off the axis and takes the twist stays
level, so it cuts a flat spring thin. For a radius of 0.10 m and a pitch of 0.03 m the wire is 5 % as
thick as intended across its run. The review can say so: "sweep a point first, then the wire".

**What the rule must add for a point:** `k` may be zero or negative, which it may not be for a
profile, because a path has no wall to fold. The frame of the new path is the one law of G.1. A
helix from a straight rail and a linear twist keeps an exact form; the other curves are sampled.

| Question | Answer |
|---|---|
| G-a a computed list of points | Yes, in its own plan ([value-returning map](2026-08-16-value-returning-map.md)). A swept point covers each curve round a rail before that |
| G-b the seed | `roll:`, on `sweep`, `travel` and `along`. A closed rail spreads the rest of the turn, as `sweep` does |
| G-c parameters | None. The rail gives the height, the twist the turns, the point the radius, the scale the taper. The library function `helix` names the common case; its parameters wait for the spelling of `twist:` |
| G-d `travel` | It takes the one law |

---

## Cross-cutting: measured geometry — and why ratio anchoring already wins

Finding 7 (no `length(path)`) raised the general question: **should an author read
a measured geometric quantity into an expression?** Surveyed 2026-07-26; the
answer is mostly **no**, and the reason is that the language already solved this a
better way.

### The governing pattern: the COMBINATOR measures, the AUTHOR doesn't

Measured geometry is already pervasive — it is just never a scalar in author
arithmetic. It surfaces as **frames and ratios**:

- `s @ center` / `s @ axis` — *"Realized at eval by MEASURING the Geo IR: `@ center`
  = bbox centroid, `@ axis` = the generating axis … pushed through the transform
  stack"* (`operational_semantics.md:311-318`). So a pivot **co-varies with build
  params** where a literal would drift off.
- `path @ t`, `surf @ (u,v)`, `S @ (a..b, c..d)`, `@ center` on a face chart, the
  named boundary handles (`.left_rail`, `.rim_0`, …) — all measured, all exposed
  as normalized positions.
- `chain` already stacks copies **tip-to-tail off each copy's measured extent**
  (`aitna_cheatsheet.md:1118`; `evaluator.py` ~3214, `acc_z += (zmax − zmin) + gap`).
  The author writes `chain(count: 5) of { seg }` and never sees a number.
- `spread:(a..b)` ratio-range fill, `count:` even division, `%` ratio literals.

That is the pattern to hold: **measurement lives inside the combinator; the author
names a ratio or a position.** `along … offset:0.04` is the same design as
`chain`'s measured pitch — it consumes arc length internally (the chart layer
already computes arc-lengths in `chart.py`) and never hands the author a scalar.

### The four things "measured geometry" could mean

| | what | verdict |
|---|---|---|
| 1 | **Measured anchors/ratios** — `@ center`, `@ axis`, `@ t`, `@ (u,v)`, boundary handles | **already in the language, and the right answer.** Nothing to do but keep extending it (Part E's chart-path lift is exactly this) |
| 2 | **Measured scalars in expressions** — `length(p)`, `bbox_min(part).z`, `volume(s)`, `area(f)`, `distance(a,b)` | **decline.** See below |
| 3 | **Measured predicates** — `where bbox_min(part).z >= 0` at rest and under swept pose | stays parked (`DEFERRED.md` "Measured-geometry `where`"). This is *validation*, not authoring — a different axis, with its own advisory-vs-hard-fail call |
| 4 | **Measured introspection** — "where did that actually land?" | **a TOOL, not a language feature.** `AUTHORING_ISSUES.md` AF-8 names this the *single most-repeated question when authoring with charts*, and its proposed fix is `aitna measure` (prototype committed at `tools/author/measure.py`: world bbox min/max/size per part, optionally at a posed param). Wanting to *inspect* a result is not wanting to *compute* with it |

### Why tier 2 declines

- **`length(path)` is not needed for its own motivating case.** "A rivet every 40 mm,
  however long the rail" is `offset:0.04`, which measures internally. Exposing the
  scalar invites `pitch = length(rail) / n` — precisely the arithmetic `count:`
  exists to abolish, and precisely the class §0.3 catalogues as where mistakes
  live. It would be a regression in authoring style dressed as a convenience.
- **`bbox_*` is tier 4 wearing tier 2's clothes.** Every use in AF-8 is *checking*,
  not constructing; and for constructing, `@ center`/`@ (u,v)` already track the
  host through resize and pose, which a hand-computed extent cannot.
- **`volume`/`area` need a realized mesh**, so they cross the byte-exact →
  ε-equivalence boundary (`ROADMAP.md:33-56`). A build-time scalar whose value
  depends on the CSG kernel is not a scalar you want in a `let`.
- **`distance(a, b)` is a mate**, and `attach`/anchors/`connect` own that
  structurally — the whole point of `connect(a, b) with strut(…)` is that
  the strut's length is *derived*, not authored.

**Position (agrees with Alex's instinct, 2026-07-26):** ratio-based distribution
and ratio/named-position anchoring are the better answer in nearly every case, and
they are already the idiom. Tier 2 should stay out of the expression language;
tier 3 stays parked as a validation question; tier 4 should be built as `aitna
measure` and is independently useful today (see AF-8, suggested home TODO).

The one thing worth watching: if a *specific* case appears where a ratio cannot
express the intent and no combinator can own the measurement, that is the trigger
to reopen tier 2 — with that case as the evidence, rather than on the general
principle. None of Parts A–G needs it.

---

## What the group in the core buys

1. **Lints on hand-written symmetry:** `I-CYCLE` (Part B) and `W-PHASE-SEAM` (Part D). Both need a
   recognizer and no syntax.
2. **Shared meshes for copies. This is the largest measured gain.** The copies of an orbit have one
   mesh and `count` maps. AF-104, AF-113 and AF-120 ask for it: the six legs of `hexapod` take
   2.03 MB of 3.36 MB, and one leg needs 0.34 MB. The exporter can key on the bytes of a mesh
   without a group. A reflected copy needs the group: its bytes differ, and the map has
   determinant −1.
3. **A smaller collision review: less than the text of 2026-07-26 claimed.**

   | Asset | Pairs of parts | After the box test | Classes under the symmetry of the motion | Work left |
   |---|---|---|---|---|
   | `hexapod` | 10 585 | 794 | 404 | 51 % |
   | `solar_concentrator` | 6 328 | 259 | 259 | 100 % |

   The box test already removes each pair of legs, so "one cell and its neighbours" saves nothing
   there. The gain comes from the left and right mirror with a half turn, and it is an upper
   bound: the moving track must share that symmetry. The mirrors of the solar plant follow the
   sun, which breaks their ring. So this is a factor of 2 for walkers. Do not build it for 0.3.
4. **Static checks:** the seam of a closed rail, a torus with an odd number of rows, the whole
   number `k` of a woven bond.

### Laws to add to `spec/aitna_equational_rewrites.md`

- **Family 5:** `linear … along segment(a, b)` is `linear` with an `offset:`; `bond: running` is the
  shift of odd rows; the cycle `[e, m(e)]` squares to a move of two steps.
- **Family 4:** the relations of the generator table, and the phase rule. It now restricts the
  phase of `radial_n` to the fundamental domain. That holds only for a phase that is a
  homomorphism.
- **Family 3, side condition:** `T(layout) = layout(T·)` for isometries and uniform scale only.

---

## Where this plan meets others

| Plan or entry | Who owns what |
|---|---|
| Field sort and core enumeration, 2026-12-29 (branch `ccr-b066933e-ni95f4`, not merged) | They own heights (F.3). **Their core has no layout.** §2 lists set operations, images, sweeps and fields, and the copies of a stamper appear nowhere. Add one row: *orbit*, group × shape → shape, "exists as `linear`, `ring`, `grid`, `mirror`". Its twin for a field is the pullback along `rep` (H.2), which their §3.3 already has. A phase is a pullback along `Time` |
| Value-returning `map`, 2026-08-16 | It owns computed lists (G-a) |
| Resolution-invariant denotation, 2026-08-01 | A helix joins its table of curves. A frame by transport is an integral, so a copy on a curve is a float on the wire, as `align` is now. `W-ZFIGHT` reports such a pair as INEXACT |
| Exact value layer (IR 6.0) | Bonds and all 24 groups stay exact: halves and `√3` are in the number field |
| Engine-ready export, 2026-12-28 | It owns shared meshes. This plan supplies the orbit |
| Ordinal law (DECISIONS 2026-08-13) | Unchanged. `phase:` adds no binder. A bond numbers its copies row by row, and a shorter row leaves no gap |
| `fix/unknown-named-args`, then `fix/silent-layout-words` | Each new argument is a row of `vocab.SIGNATURES`, and each bond word a row of `vocab.WORD_ARGS` |

---

## Slices, in order

Each slice is useful alone. The order follows the evidence, and it differs from the order that was
proposed for this revision (phase and running bond, `along`, glide, woven bonds, helix, layers).

| Slice | Contents | Acceptance asset | Lint or check |
|---|---|---|---|
| **0, no syntax** | `I-CYCLE`; `W-PHASE-SEAM` on hand arithmetic; `I-INERT` for a bare call and through nested stampers (DEFERRED); the cheatsheet line on one mirrored copy; examples that turn a part write the angle with `◌` (`hanging_chain` first); the composition set; repair `millipede_drone` | [dihedral_impeller](attachments/2026-07-26-symmetry/dihedral_impeller.aitna), [millipede_declared](attachments/2026-07-26-symmetry/millipede_declared.aitna) | the two codes |
| **1** | One frame law, then `along` with `up:` and `roll:` | [footprint_trail](attachments/2026-07-26-symmetry/footprint_trail.aitna) with `along`; a rivet arch | `W-RAIL-SEAM`; no step of 180° on the arch |
| **2** | `alternate:`, `bond: running` and `hex` on `grid`, `dist: hex`; the ornament library; fit without `count:` (R9) | the 24 programs of `gen_composed.py`, and the same on a cylinder with one `grid` each; [hex_grille](attachments/2026-07-26-symmetry/hex_grille.aitna); [brick_wall](attachments/2026-07-26-symmetry/brick_wall.aitna) | `W-ALTERNATE`, `W-MOTIF-OVERLAP`, `W-SYMMETRY-CHART` |
| **3** | Marks of any flat region, in any layout, and groups of marks (R8) | [inlaid_table](attachments/2026-07-26-symmetry/inlaid_table.aitna) and [frieze_vase](attachments/2026-07-26-symmetry/frieze_vase.aitna) with marks | the old `E-SORT` and `E-CAP` go |
| **4** | a point as the profile of a sweep, and `helix` in the library. It WAITS for `twist:` and `scale:` of the field-sort plan | a coil spring with its turns as a `param`; the strand of `braided_valance` | the fold test of `sweep`; the message on a level wire |
| **5** | `bond: herringbone`, `basket` | a deck, a floor | `I-BOND`; `E-ARG` when the brick is not `k : 1` |
| **6** | `phase:` | [strider_walks](attachments/2026-07-26-symmetry/strider_walks.aitna) | `E-PHASE`; `W-PHASE-SEAM` reads the argument |
| with the field sort | a flat composition as a pattern; one baked cell with `UV = B⁻¹·(u, v)`; heights | the vase, painted | the proof that a motif is inside its region |
| parked | `layers:`, `pack:`, `S @ path`, `screw`, a reduced review | — | — |

What each slice changes:

| Slice | Spec | Checkers | Kernels | Wire | Goldens |
|---|---|---|---|---|---|
| 0 | cheatsheet | 2 codes in both, `I-INERT` wider | none | none | comments of `millipede_drone` move its line numbers |
| 1 | op-sem §3.5, §3.7, `travel`; cheatsheet "Laying out along a path" | the `along` row, `up:`, `roll:` | both; one `section_frames` in place of four laws; `pose.mjs` | the meaning of `travel` changes: major | rig math and steep paths, reviewed one by one |
| 2 | op-sem §3.5: the order of a list; the picture of 24 in the cheatsheet, in plain words | rows in `SIGNATURES` and `WORD_ARGS`; three codes; `classify` for the overlap | both: the index of the list, and the shift of a row, in `grid_stamps` and the chart layout | none | new assets only |
| 3 | op-sem §3.9 | the mark gate | both: the footprint is a region, not two shapes | the mark record holds a region: minor | marks of the corpus must not move |
| 4 | op-sem §3.4: one row of the ladder | one sort rule | both: the curve that the sweep of a profile computes for one point | one path kind: minor | new assets only |
| 5 | the bond table | three words, one condition | both: a turn for each copy, which the chart layout already carries | none | new assets only |
| 6 | op-sem §9; cheatsheet | `E-PHASE` | both: one substitution in the scope of a copy | none | new assets only |

Each slice ends with a normal `aitna-eval` round.

**For 0.3: slices 0 to 3.** They cover the 24 groups on parts and on marks. Slices 4 to 6 follow if
there is time. **The words are proposals.** No cold author wrote `bond:`, `phase:` was a second
choice, and no round has tried `alternate:` or the library.

---

## Why none of this is a `fn`

**Higher-order `fn` (closure parameters) is a boundary to keep, not a gap to
fill.** The combinator *is* the higher-order construct, and every replication
being a syntactic form is what lets `check_instances`, `_stamp`'s rig harvest,
`E-INSTANCE`/`I-INERT`, `Uniform`, and the IR's `InstanceNode` reason about it. A
user-defined replicator would be opaque to all of that while looking identical at
the call site — `millipede_drone`'s `fn leg(local_phase, side)` is exactly that
failure mode already, hand-rolled: it works, and the compiler can see nothing.

What a `fn` still *is* good for here: the throwaway prototype that validates the
frame math and the `up:` reference on real curves before any of it reaches the
checker.

---

## Appendix — how to repeat each number

Run from the repo root, with a release build of the CLI.

| Claim | Command |
|---|---|
| The push of each foot | `python3 agent-plans/attachments/2026-07-26-symmetry/gaits.py` (3 minutes; it uses `feet.py`) |
| The phases that a group allows | `character.py` in the same folder |
| Each bond tiles | `bonds.py` in the same folder |
| The composition reaches all 24; the 24 short programs | `compose.py`, and `gen_composed.py OUT` |
| The 24 groups: tables, long programs, tests | `groups.py`, and `gen_groups.py OUT flat`, `curved` or `inlay` |
| Where a fold tears; the sign maps | `fold.py`, `colours.py` |
| The pairs of the review | `pairs.py` in the same folder. It reads a dump of the jobs of `review/clash.rs`; the file says which line to print |

The probes of 2026-07-26, in the syntax of today:

```aitna
glide = shape {
  let pitch: distance = 0.2
  part steps = mirror(axis: y) of { i: index ->
    linear(count: 4, offset: (pitch, 0, 0)) of { cube((0.06, 0.04, 0.02)) |> move((0, 0.08, 0)) }
      |> move((i * pitch / 2, 0, 0)) }
}
arch_flip = shape {
  let arch: Path = arc((0, 0, 0), 0.5, 0, pi) |> rotx(pi / 2)
  part a = map(count: 13) of { i: index -> cube((0.12, 0.02, 0.02)) |> align((arch @ (i / 12))) }
}
ribbon_tilt = shape {
  let rail: Path = catmull([(0.5, 0, 0), (0, 0.5, 0.35), (-0.5, 0, 0), (0, -0.5, -0.35), (0.5, 0, 0)])
  part ribbon = sweep(segment((-0.08, 0, 0), (0.08, 0, 0))) along rail
  part a = linear(count: 12) on ribbon of { cube(0.02) }
}
not_a_helix = shape {
  let pts = map(count: 20) of { i: index -> (0.1 * cos(i * tau / 10), 0.1 * sin(i * tau / 10), i * 0.01) }
  part spring = sweep(disc(0.008)) along (catmull(pts))        # E-ARG: a list must be written out
}
```
