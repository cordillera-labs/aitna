# Plan — symmetry as language machinery: path domains, lattices, bonds, phase

**Date:** 2026-07-26 · **Revised:** 2026-12-29, measured again at `4c549167`
**Status:** READY FOR A RULING, target release 0.3. Nothing here is ratified. "Rulings" below
lists the seven decisions that the user makes. Each other question has an answer in its Part.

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
scripts behind each number here. `round/` holds the twelve programs of §0.2, as written.

---

## Rulings that this plan needs

| # | Question | Recommendation | Part |
|---|---|---|---|
| R1 | Four pieces of code frame a path, and they disagree. Unify them? | Yes: the law of `sweep` for all. `travel` and `path @ t` change their roll, and the rig goldens change | G.1 |
| R2 | How does a layout follow a path? | `linear(count: 12) along seam of { … }`. A copy has +X along the path, +Y to the left, +Z up | A |
| R3 | How does a layout stagger its rows? | `grid(…, bond: running)`, and `hex`, `herringbone`, `basket`. An odd row has one copy fewer | C |
| R4 | Do `glide:` and `turn:` become words? | No. The cycle `of [right, left]` says it today. This changes the ruling of 2026-07-26 that `turn:half` is in | B |
| R5 | Does `phase:` become an argument? | Yes, as an angle per copy, but LAST: authors write phases correctly by hand | D |
| R6 | How does an author write a coil spring? | A path constructor: `helix(radius: 0.1, pitch: 0.03, turns: 5)` | G.3 |
| R7 | The order, and what leaves this plan | Frame law and `along`, then `bond:`, `helix`, woven bonds, `phase:`. Heights go to the field plan, `layers:` is parked | Slices |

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
- **Links that turn:** `linear(…) of [link, link \|> rotz(pi / 2)]`.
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
part run   = linear(count: 6, offset: (0, 0, -pitch)) of [link, link |> rotz(pi / 2)]
```

The compiler reads the generator `G` from the list: entry 2 is entry 1 under one rigid map. This
costs one lint and no syntax. **It changes a ruling.** On 2026-07-26 the user ruled that
`turn:half` is in, for legibility. The reason stands, and the cycle now meets it. The word was
also wrong for its own example: `hanging_chain` turns by a QUARTER.

- **`I-CYCLE`** (new lint) replaces `I-FRIEZE`. It fires on `mod(i, k)` that selects a variant, a
  sign or a fixed angle, and it writes the list. It fires on `hanging_chain` today.
- **The cheatsheet gets one line:** "`scale((-1, 1, 1))` makes ONE mirrored copy".
- **`shift: half`** is not a separate argument. `bond: running` is that shift.

| Question | Answer |
|---|---|
| B-a does a glide halve the pitch or double the stations? | Neither. `count` counts the prints, each step moves one pitch, and the pattern repeats after two |
| B-b `mirror(plane(…))` | Keep `normal:` and `at:`. The TODO entry "first-class `plane` syntax" owns the wider question |

---

## Part C — lattices and bonds

```aitna
part bricks = grid(rows: 9, cols: 6, gap: (0.225, 0.075), bond: running) of { brick }
part cells  = grid(rows: 7, cols: 9, gap: 0.1, bond: hex) of { cell }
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

**F.1, a scatter of marks, stays here.** `scatter(…) on top of { disc(0.02) }` is `E-SORT`, but the
evaluator already computes the place, the turn and the scale of each element. It is one more head
in a gate. It lands with `dist: hex`.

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
| F-e a group of marks as a target | Not now. `map` over faces needs the value-returning `map` first |
| F-f other footprints | Any flat region, once `depth:` takes a field |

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

**R6.** `helix(radius: r, pitch: h, turns: n)` is a path constructor beside `arc`, with its axis
on +Z. Then a coil spring is `sweep(disc(0.008)) along helix(radius: 0.1, pitch: 0.03, turns: 5)`,
`turns` can be a `param`, and `travel` along it is a screw motion. A thread and an auger are a
sweep too. A separate `screw` head waits for a profile that a sweep cannot carry.

| Question | Answer |
|---|---|
| G-a a computed list of points | Yes, in its own plan ([value-returning map](2026-08-16-value-returning-map.md)). A helix still earns a word: it is exact, and a list of points is not |
| G-b the seed | `roll:`, on `sweep`, `travel` and `along`. A closed rail spreads the rest of the turn, as `sweep` does |
| G-c parameters | `pitch` and `turns`. The height follows. `radius_top:` for a cone, as on `cone` |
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
| Field sort and core enumeration, 2026-12-29 (branch `ccr-b066933e-ni95f4`, not merged) | They own heights (F.3). **Their core has no layout.** §2 lists set operations, images, sweeps and fields, and the copies of a stamper appear nowhere. Add one row: *orbit*, generators × shape → shape, "exists as `linear`, `ring`, `grid`, `mirror`". A phase is their pullback along `Time` |
| Value-returning `map`, 2026-08-16 | It owns computed lists (G-a) |
| Resolution-invariant denotation, 2026-08-01 | A helix joins its table of curves. A frame by transport is an integral, so a copy on a curve is a float on the wire, as `align` is now. `W-ZFIGHT` reports such a pair as INEXACT |
| Exact value layer (IR 6.0) | Bonds stay exact: halves and `√3` are in the number field |
| Engine-ready export, 2026-12-28 | It owns shared meshes. This plan supplies the orbit |
| Ordinal law (DECISIONS 2026-08-13) | Unchanged. `phase:` adds no binder. A bond numbers its copies row by row, and a shorter row leaves no gap |
| `fix/unknown-named-args`, then `fix/silent-layout-words` | Each new argument is a row of `vocab.SIGNATURES`, and each bond word a row of `vocab.WORD_ARGS` |

---

## Slices, in order

Each slice is useful alone. The order follows the evidence, and it differs from the order that was
proposed for this revision (phase and running bond, `along`, glide, woven bonds, helix, layers).

| Slice | Contents | Acceptance asset | Lint or check |
|---|---|---|---|
| **0, no syntax** | `I-CYCLE`; `W-PHASE-SEAM` on hand arithmetic; `I-INERT` for a bare call and through nested stampers (DEFERRED); the cheatsheet line on one mirrored copy; the composition set; repair `millipede_drone` | [dihedral_impeller](attachments/2026-07-26-symmetry/dihedral_impeller.aitna), [millipede_declared](attachments/2026-07-26-symmetry/millipede_declared.aitna) | the two codes |
| **1** | One frame law, then `along` with `up:` and `roll:` | [footprint_trail](attachments/2026-07-26-symmetry/footprint_trail.aitna) with `along`; a rivet arch | `W-RAIL-SEAM`; no step of 180° on the arch |
| **2** | `bond: running` and `hex`; `dist: hex`; a scatter of marks | [brick_wall](attachments/2026-07-26-symmetry/brick_wall.aitna), [hex_grille](attachments/2026-07-26-symmetry/hex_grille.aitna), a rusted hatch | `I-BOND` on a row shift with `mod(r, 2)` |
| **3** | `helix` | a coil spring with `turns` as a `param` | the fold test of `sweep` |
| **4** | `bond: herringbone` and `basket` | a deck and a floor | `E-ARG` when the brick is not `k : 1` |
| **5** | `phase:` | [strider_walks](attachments/2026-07-26-symmetry/strider_walks.aitna) | `E-PHASE`; `W-PHASE-SEAM` reads the argument |
| parked | `layers:`, `pack:`, `S @ path`, `screw`, a reduced review | — | — |

What each slice changes:

| Slice | Spec | Checkers | Kernels | Wire | Goldens |
|---|---|---|---|---|---|
| 0 | cheatsheet | 2 codes in both, `I-INERT` wider | none | none | comments of `millipede_drone` move its line numbers |
| 1 | op-sem §3.5, §3.7, `travel`; cheatsheet "Laying out along a path" | the `along` row, `up:`, `roll:` | both; one `section_frames` in place of four laws; `pose.mjs` | the meaning of `travel` changes: major | rig math and steep paths, reviewed one by one |
| 2 | op-sem §3.5, §3.9; cheatsheet | `bond:` in the two tables; the mark gate | both: `grid_stamps` and the chart layout | none | new assets only |
| 3 | op-sem §3.7.1; cheatsheet | one signature row, `Framed` | both | one path kind: minor | new assets only |
| 4 | the bond table | two words, one condition | both: a turn per copy, which the chart layout already carries | none | new assets only |
| 5 | op-sem §9; cheatsheet | `E-PHASE` | both: one substitution in the scope of a copy | none | new assets only |

Each slice ends with a normal `aitna-eval` round.

**The words of slice 2 and 5 are proposals.** No cold author wrote `bond:`, and `phase:` was a
second choice. The round of the slice decides them.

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
