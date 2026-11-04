# Face Selection & Painting Plan — raycast → stable `finish` selectors

**Date:** 2026-07-07
**Status:** COMPLETE — Phases 1-3 shipped end-to-end (see the inline SHIPPED notes below); a browser + warm-Blender-in-the-loop smoke pass was the one deferred verification step.

This plan covers a specific tool on the Aitna web IDE's source-mutation layer:
**pick a face in the viewport, choose a material (later a texture), and have the
editor author a `finish` statement for it** — the visual counterpart to typing
`finish (<selector>) with:<material>` by hand.

Context: the general source-mutation seam is the IDE's visual-modeling work (its
`edit.py` → text → compile loop, private/not tracked in this repo); this doc is
one concrete tool built on it, a sibling of that work's "visual joint / attach
tool". Backend/IR dependencies live in the private backend-IR/IDE work (not
tracked in this repo). Finish/material semantics: `spec/
aitna_cheatsheet.md` (Materials section) and the materials op-sem. Shipped IDE
state + run: `ide/README.md`. Add the client/UX slice to the IDE backlog (private,
not tracked in this repo) when it starts.

## Goal

Click a face → pick a material → the editor emits a **stable, reparameterization-
safe** `finish (<selector>) with:<material>` and repaints live. Eventually the
same gesture paints **textures** (`with:<texture> uv:…`). Like every visual tool,
it authors *source*, not a side model:

- viewport click (a ray) → structured finish edit → text splice → normal compile loop

## Why this is the hard, interesting part

A raycast hands you a **concrete face** (a triangle on a realized mesh). But
Aitna selectors are **by meaning, never by index or coordinate** — that is the
property that makes them survive a param change, a generated-content nudge, or a rebuild
(§ "Selecting faces & edges" in the cheatsheet). So the real work is **selector
synthesis**: given a picked face, emit the minimal *meaning-based* selector that
names it. That is the **inverse** of what the realizer already does (selector →
faces).

The good news: the machinery to run it backwards already exists — but it is
**generate-and-test, not a tag lookup**. There is NO stored per-face provenance:
`_polys_from_geo` (`render.py:386`) re-realizes the named operand to a probe mesh
*on demand* and BVH-nearest-matches result faces within `tol = max(1e-3, 0.015 ×
operand_bbox)` (`render.py:405`). So the synthesizer does not *read* a face's
provenance — it **runs the forward matcher against each candidate selector and
keeps the narrowest one whose face set contains the hit face.** Two consequences
the design must own:
- **Cost**: each provenance candidate is a full CSG realize of that operand
  sub-tree; cost scales with the number of named operands tested. Rank/prune.
- **Overlap is intrinsic**: at a 1.5%-of-bbox tolerance, two operands whose
  surfaces coincide after a boolean can *both* claim the hit face. "Which
  operand" is a ranked ambiguity (by set size / tolerance margin), not a key.

We shipped a proof the narrow tier pays off: `faces from <operand> normal:(0,0,1)`
narrows a provenance set to the operand's top face (an additive `panel`'s seam
floor) — a selector fine enough to be worth emitting from a click.

## What exists vs. what's new

**Exists (reuse):**
- The **forward** matchers in `render.py` — `_polys_from_geo` (provenance, by
  on-demand probe+BVH), `_polys_by_normal`, `_polys_lateral`, `_polys_tubular` —
  which the synthesizer runs generate-and-test against candidate selectors.
- The **forward** classifier `_finish_target` (`evaluator.py:3423`): finish-target
  AST → region descriptor (`normal` / `lateral` / `tubular` / `provenance` /
  `side`). Synthesis emits an AST that this function must round-trip.
- **Part-level picking**: GLB meshes are tagged `aitna_part_id` / `aitna_part_flat`
  (`ide_worker.py`); the viewport already selects whole parts.
- **Span-exact literal rewrites** (`rewrite.py`) — the *literal-splice* layer.
- The **finish system**: specificity precedence (`all` < part < region), material
  `let` vocabulary, and — since 2026-07-06 — the geo hash folds in appearance, so
  a new/edited finish **repaints live** without a geometry edit.

**Cross-plan dependency — NOW SHIPPED (`aitna/edit.py`, 2026-07-07):**
- The **source-mutation seam `edit.py`** exists: `insert_statement` (append a
  statement to a shape body), `extract_to_let` (hoist a sub-expression span to a
  `let`, rewrite its use to the name), and `delete_statement`. Each is a span
  SPLICE (untouched bytes survive verbatim — human formatting + comments live
  through a tool edit) behind a DIFF-based **checker gate** (refuses on any NEW
  hard error; a pre-existing unrelated error doesn't block). Spans come from the
  real parser (`Node.end_*`), never a brace scan. Both write paths ride it now:
  `synth.add_finish` → `insert_statement` (one insertion impl, checker-gated), and
  `synth.name_operand` → `extract_to_let` (the isolable-if-named NAMING PATH).
  Teeth: `test_ir::test_edit_*` (pure, no Blender) + `test_geo::test_naming_path`
  (end-to-end: unnamed operand → hoist → `faces from peg` synthesized → authored →
  reparameterization-stable). This is the IDE visual-modeling work's build-order slice 2's
  template `insert_statement`, minus the general unparser (not needed — extracted
  text is verbatim, finishes are a per-kind template).

**New (this plan):**
1. **Selector synthesizer** — backend, pure, headless-testable. *The keystone.*
2. **Face-level picking** — raycast → the geometric hit (point + normal), not a
   face index.
3. **Finish-statement rewrite** — insert/update `finish (<sel>) with:<mat>`.
4. **Material / texture palette** — choose/define the material or texture.
5. **Selection feedback** — a **flashing highlight** for a picked face / sub-
   component (distinct from the part **bounding box**), plus a **properties
   panel** that reads the face's parent object and (optional) face name.
6. **Naming modal** — a human-facing prompt to name an unnamed piece when a pick
   needs one, and to optionally name a face. Never exposes `let` / `surface`.
7. **Named faces** — a face can carry its own name (a `surface` binding),
   reusable and listed alongside other named entities.

## The shared face-provenance substrate (backend spine)

Three features read the **same** "which construction feature is this output face"
model, in three directions — so it's one piece of infrastructure, not three:

| consumer | direction | question |
|---|---|---|
| **this plan's synthesizer** (Phase 1) | reverse: hit poly → selector | which feature did this face come from? |
| **mount/finish resolver** (`planar`/`cap`/`cylindrical`… for BOTH mount and finish) | forward: selector → faces | which output faces does this selector name? |
| **ambiguity / cardinality** | count | how many faces did it resolve to? |

**v1 (this plan) is generate-and-test — a deliberate workaround for not yet having
the table.** Phase 1 does the reverse direction by brute-forcing the forward one:
emit candidate selectors, resolve each via the existing `_polys_*` matchers, keep
those whose set contains the hit, rank narrowest. That is correct and shippable and
is the right v1 — but it is guess-and-check (one re-realize + BVH probe per
candidate) and it inherits the forward matchers' gaps (below). The **graduation
path** is a real per-face **provenance label** computed once at realize time:
`poly → {local-face-of-prim P | cap(start|end) of loft/sweep L | cylindrical wall
of C | surface B cut into A | loft-profile a}`, plus the inverse index. Read
reverse it IS the synthesizer (a lookup, not a sweep); read forward it IS the
resolver; counted it IS the ambiguity check. One table.

> **SHIPPED — the per-face provenance-id substrate (v2 backend, 2026-07-08).** Each geo
> node carries a `_prov` = the SOURCE SPAN of the AST expression that produced it (set by
> a one-line `Evaluator.eval()` wrapper, innermost-wins; `geo.py`). The id is
> `geo.prov_id(span)` — a **structural** id (pure function of source POSITION, not of
> evaluated coordinates), so it is reparameterization-stable by construction: perturb a
> dimension and the operand keeps its identity (verified: `prov_ids` identical across an
> `h` change). The realizer stamps it onto an `aitna_prov` FACE INT attribute
> (`realize._stamp_prov`, only-unset / bottom-up), which the EXACT boolean, join, bevel,
> and solidify all carry through (spike-verified; **remesh drops it** → logged proximity
> fallback via `render.PROV_FALLBACKS`). All three consumers now read it: **reverse** —
> `synth._hit_prov` maps a hit face → id → source span → is-it-named, an O(1) lookup that
> reaches operands nested inside combinator/`with{}` bodies the enumerate-and-test walk
> could not; **forward** — `render._polys_from_geo` selects by the operand's source-id set
> (`geo.prov_ids`), proximity kept only as the remesh fallback; **count** — distinct ids.
> The synthesizer offers a direct **isolable-if-named** candidate (carrying the operand's
> span) straight from the hit id, so `name_operand` → `faces from …` is one step. It is
> **editor-realize-only** — `export.py` sets `export_attributes=False`, so the game GLB
> never carries it (no meshopt interaction). Teeth: `test_geo::test_provenance_substrate`
> (+ `test_naming_path` now drives off the reverse-lookup span). Suites green (geometry
> 116/0, full `aitna.tests` ALL PASSED). This RETIRES the enumerate-and-test auto-half and
> the proximity heuristic as the primary path.

**Why the resolver shares this — it folds in the general `planar` mount/finish frame
mismatch.** `planar on X normal:N` is dual-purpose, but today MOUNT reads `N` in the
host's **local** frame (`_planar_on_solid` peels the transform, charts, re-applies)
while FINISH reads it in **world** (`_polys_by_normal` matches baked world normals) —
so on a **rotated** host the face you paint ≠ the face you mount on. Two latent holes
confirm the substrate is *missing*, not merely mis-tuned: (1) **`planar normal:(1,1,0)`
on a box does NOT error today** — verified VALID; the bbox-slide mount silently charts
a diagonal non-face (the cheatsheet's "ambiguity error" is aspirational, not built),
and (2) the **`family` flag is dead** — `_select_polys` for `kind=="normal"` ignores
it (`render.py:454`), so `planar normal:N` and `faces normal:N` paint the identical
set. A shared resolver fixes all three at once: resolve `N` in local frame, return
**world** planes, and **single-vs-family becomes a cardinality rule on its output** —
`planar` demands exactly 1 (a count ≠ 1 IS the ambiguity), `faces` takes the family.
Put the decision in the resolver and have both mount and finish consume it → a normal
ambiguous for mounting is ambiguous for finishing **by construction** (one function,
one count, nothing to drift). This is the generalization of what `cap on X at:…`
already proved: `_cap_plane` (eval) → `_polys_on_plane` (realize) for finish, the same
chart for mount, frame-correct because neither side re-supplies a normal.

> **SHIPPED (frame fix + single-face, the cheap two-thirds).** The `planar` FINISH
> path now mirrors `cap` exactly: `_planar_plane` (evaluator) charts the face through
> the SAME `_planar_on_solid` mount uses and emits a `planarplane` region (world point
> + normal); `_select_polys` paints it by **plane membership** (`_polys_on_plane`,
> `render.py`). This closes hole (1) — a rotated/scaled host now paints the face it
> mounts on (regression test: `test_geo.py` case 7, a `rotx(pi/2)` cube; it FAILS if
> `_planar_plane` is bypassed) — and hole (2): `planar` (plane-membership, ONE charted
> face) is now genuinely distinct from `faces normal:N` (the world-normal family). It
> migrated `instrument_console.aitna` off the hand-computed world-normal idiom to
> `normal:(0,0,1)` (now paints the actual gauge disc, 1 face, vs 6 wrong faces before).
> **Hole (3), the cardinality rule — NOW SHIPPED (realize-time):** a `planar` finish that
> resolves to `>1` disjoint face trips the `B-FINISH-AMBIGUOUS` build lint, and the
> synthesizer refuses to offer `planar` unless its face set is exactly one flat face (see
> the Phase 1 follow-up note below). What remains is only MOUNT's *eval-time* off-axis
> ambiguity (no mesh to count — it charts a single bbox plane), deferred to provenance v2.

**Analytic chart and provenance are complementary — the table does NOT replace the
chart.** The analytic chart already yields EXACT frames for the faces that enumerate
cleanly (prim faces, caps, cylinder/cone/sphere walls); provenance enumeration is
needed precisely for the **boolean-made and derived** faces — exactly where `faces
from` already points and bbox/analytic fails (see "Identity for destructive-op
fragments"). So: analytic chart for the well-behaved features, provenance labels for
the CSG-derived ones, one unified face table over both. Mount stays on the analytic
chart and `E-CAP`s on CSG-derived faces (**decided: boolean-face mounting is out of
scope** — it needs an eval-time frame before the mesh exists, and a cut face has no
closed-form chart; see Open questions); finish and the synthesizer are realize-time and
read the provenance labels.

**Stable identity is the crux, not enumeration per se.** A label must survive the user
changing a parameter — "the face the notch cut," never "poly 47" — which is the exact
reparameterization-stability property the smallest-slice test already pins (see
Sequencing). That is why the label is provenance-based; an index- or bbox-keyed table
gives neither a stable authored selector nor a re-findable click.

**Scope.** v1 ships on generate-and-test (Phase 1 as written). The provenance table is
the **v2 backend** that (a) turns the synthesizer from a sweep into a lookup, (b) makes
the general `planar` resolver parameter-robust and frame-consistent, and (c) gives
ambiguity one home. Because all three are gated behind the *same* realize-time
face-model investment, scope the visual editor and the general-`planar` fix as **one**
piece of infrastructure, not two.

## Dataflow

```
click (ray) ─▶ hit point + face normal + part id
            ─▶ POST /api/synthesize_selector {part, point, normal}
            ─▶ ranked candidate selectors (+ the face set each would paint, to preview)
            ─▶ user picks granularity + material
            ─▶ edit.py: insert/update `finish (<selector>) with:<mat>`
            ─▶ compile loop ─▶ appearance-hash change ─▶ GLB rebuild ─▶ repaint
```

## Phase 1 — the selector synthesizer (keystone; do this first)

> **SHIPPED — the smallest validating slice (2026-07-07).** `aitna/bpy/synth.py`:
> `synthesize(sd, params, part, world_point) → ranked candidates` (each `{text, kind,
> faces, family}`). It re-realizes the part, resolves the hit point to a polygon
> (`closest_point_on_mesh`), snaps the normal to a cardinal axis, and generates-and-tests
> `faces from <named-operand> [normal:N]` (provenance instance + family), `planar on
> <part> normal:N`, and `faces <part> normal:N` — parsing the very selector text it
> authors, so every candidate round-trips through `_finish_target` and is forward-verified
> to cover the hit before it's returned. A minimal `add_finish(src, sel, mat)` inserts the
> statement before the shape's closing brace (pre-named material; real `edit.py` still
> deferred). Verified headless (`test_geo.py::test_selector_synth`): synthesize a
> provenance selector on a protruding peg → author it → rebuild paints the hit → **perturb
> the param, rebuild, the SAME selector text still paints it** (the reparameterization-
> stability property). Also wired the miss channel: `apply_finishes` now RETURNS the
> B-FINISH-EMPTY list (race-free snapshot, module global kept for geo_review), `ide_worker`
> reports `finish_miss`, and `build_glb`/`_glb` cache it + surface it via an `X-Finish-Miss`
> header so a dead synthesized selector isn't silent. **NOT yet:** unnamed-operand
> "isolable-if-named" (needs the naming modal + statement insertion) and any client-side
> rendering of the miss header (that's Phase 2 UI).
>
> **SHIPPED — candidate tiers + the cardinality rule (2026-07-07, follow-up).** Added the
> curved-wall tier (`cylindrical`/`conical`/`spherical on <part> axis:A`, gated on the part
> peeling to a cyl/cone/sphere/prism prim, axis from the host) and the `double_sided` side
> tier (`<part>.front`/`.back`, gated on a thin-slab bbox). Implemented hole 3, the
> **cardinality rule**, in two consuming places: (a) the SYNTHESIZER only offers `planar`
> when its face set is exactly ONE FLAT face — a `>1`-disjoint-component set (two coplanar
> tabs) OR a curved wall's tessellation facet-cone (`_face_components` + `_facets_flat`,
> render/synth) is rejected, so `planar` never masquerades as a clean single face; (b) a
> new **`B-FINISH-AMBIGUOUS`** build lint fires when a shipped `planar` finish paints `>1`
> disjoint face (routed through `apply_finishes`→`FINISH_MISS`, so it reaches CLI geo_review
> AND the IDE). Tests: `test_geo::test_selector_synth_tiers` (curved/flat/slab/ambiguous)
> and the two `B-FINISH-AMBIGUOUS` check() cases. STILL just the realize-time cardinality —
> MOUNT's eval-time off-axis-normal ambiguity stays deferred to the provenance-table v2
> (mount charts a single bbox plane, no mesh to count).

Pure backend function, no frontend needed, headless-testable. **Generate-and-test**
(see above): produce candidate selectors, resolve each forward, keep those whose
face set contains the hit face, rank narrowest-first.

**Input:** `part id` + the **world-space hit point** (a face index can't cross a
rebuild — the GLB tags parts, not faces). Server-side, **re-realize the part and
resolve the point to a specific mesh polygon at synthesis time**, then classify
*that polygon*. The point is the seed; the resolved polygon is the identity. Do
NOT trust the client's raw ray normal — **snap any emitted `normal:` to an actual
face normal** (an off-axis normal like `(1,1,0)` matches nothing: `_polys_by_normal`
tol is 33°, so a cube edge-diagonal normal silently paints zero faces —
`render.py:291`).

**Output:** a **ranked list of candidate selectors**, narrowest-first, each with
the face set it would paint (so the UI previews and offers granularity):
1. primitive-native flat face → `planar on <part> normal:N`
2. curved wall → `cylindrical` / `conical` / `spherical on <part> axis:A`
   (axis from the host primitive, NOT the hit facet normal)
3. boolean-/additive-made face → `faces from <operand>`, narrowed by `normal:N`
   when one normal isn't unique (the mechanism just shipped)
4. a `double_sided` slab side → `<part>.front` / `.back`
5. a **destructive-op** face → offer the **inner/outer FAMILY** prominently:
   `<part>.skin` / `.cut` (today: `faces from <source>` = skin, base-coat =
   cut). For a click on a fractured/carved part this is usually the intended
   target (exploded-damage materials), so rank the family high, not just the
   single-shard candidates. (See "Identity for destructive-op fragments".)

**Also probe UNNAMED operands — the "isolable-if-named" candidate.** Generate-and-test
must not stop at *named* operands. When an **unnamed, inline** sub-expression's
provenance isolates the hit face (the common `hull(…) ∖ prim` case with an unnamed
cutter), return an **isolable-if-named** candidate that carries **the operand's
source span** — so the UI can offer targeted "name this piece" and, on confirm, run
extract-to-`let` + emit `faces from <newname>` (see Naming). This ranks **above**
family-only: a single face reachable by naming one piece beats painting the whole
group. Mechanically this is **now an inverse-lookup, NOT the enumerate-and-test sweep** once
projected. **SHIPPED (2026-07-08, superseding the sweep):** the provenance-id substrate
means `synth._hit_prov` reads the hit face's stamped id → its source span directly, and
`synth.synthesize` emits an **isolable-if-named candidate** (`kind:"isolable"`, carrying
that span + a suggested name from the prim kind) whenever the hit's operand is unnamed —
O(1), no per-operand realize, and it reaches operands *inside* combinator/`with{}` bodies
that standalone re-eval could never reproduce (the old walk's hard scope limit, now gone).
The extract-to-`let`-on-confirm half was already **SHIPPED**: `synth.name_operand` →
`edit.extract_to_let` hoists the span to a `let` and rewrites its use, after which the
provenance tier synthesizes `faces from <newname>`. End-to-end in
`test_geo::test_naming_path` (which now takes its span from the isolable candidate, i.e.
the reverse lookup, not an AST hand-parse). The IDE still resolves the *pick* → part+point
via the raycast; the synthesizer does the rest from the stamped id.

### Granularity — two discriminator axes (the model)

Requirement: a human must be able to click **any distinct face and paint it
alone**, AND ask for the **family** ("all the top faces"). Both are needed, and
both are achievable — *because a face a human perceives as "distinct" is distinct
for a **structural** reason*, and that reason is a stable discriminator:

- **Provenance** — the face came from a different named operand. `faces from
  <operand> normal:N` isolates it. (Verified: a `blockA ∪ blockB` of two cubes
  with coplanar +Z tops — `faces from blockB normal:(0,0,1)` paints only B's top.)
- **Structural index** — the face is a different *copy* of a combinator
  (`grid`/`linear`/`radial`/`ring`). Addressed by the copy's index, which
  ALREADY works via the material cycle: `finish buttons with:[lit, dim, dim, …]`
  lights exactly copy 0. (Verified: one green button in a 3×4 grid, rest dim.)

The **family** selector is the same selector *minus* the discriminator: `planar
on X normal:N` / `faces from <cells> normal:+Z` = every top face at once.

**So the model is two-level:** *family* = shared property (normal / shape-kind);
*instance* = family + a stable discriminator (provenance **or** structural index).
The synthesizer, on a click, resolves the discriminator and offers BOTH candidates
("this face" + "all like it"); the user chooses.

**Structural index is principled, and agent-ergonomic.** A combinator copy index
is NOT the banned geometric `[k]` (that bans *position-sorted* face/edge order,
which is unstable). A copy index is the combinator's OWN coordinate — cell (row,
col), stamp `i` — stable under resize and deterministic to write in source (a plus
for agents). Aitna already reasons this way: cycle lists, `of { i: index → … }`,
and `bank__i__` namespacing. `row/col` is more meaningful than a flat `i` for a
grid.

**The real gap (own it, don't paper over it):**
1. **Ergonomic single-copy targeting.** Painting ONE copy today means writing a
   whole cycle list (`[lit, dim, dim, …]`) — fine for a synthesizer to emit,
   awkward by hand. A targeted `finish buttons @ (row, col) with:m` (or `buttons[i]`)
   doesn't exist yet. This is the ergonomic form the row/col idea wants; add it.
2. **`panel` cells are second-class.** `panel` is *additive* (a Group folded into
   one part), so its cells aren't a clean addressable array the way `grid` copies
   are. **When per-cell control is wanted, author a `grid` of cell tiles** (a real
   array — the two-part deck+grid pattern), not `panel`; or expose panel's cell
   structure as an array. The synthesizer should prefer emitting against `grid`.
3. **Genuinely unaddressable: same-normal-DIRECTION + same-provenance + same-copy
   faces.** Face matching is offset-blind — `_polys_by_normal` matches normal
   *direction* within 33° (`render.py:437`) and provenance-narrow just intersects
   with it, so it's NOT only the coplanar case: one cutter carving two disjoint
   *parallel* regions (same normal, different plane offset) is grabbed as one set
   too. This is the *only* class with no stable discriminator — a boolean that
   splits one face into non-contiguous same-normal fragments, or a hand-authored
   polygon with coplanar facets. Painting these separately is not stably
   meaningful (resize and "which fragment" can swap). Honest UX: paint the
   family, OR offer a real geometry op that CREATES a discriminator (a groove /
   split that adds provenance). Never fake per-fragment stability with a
   coordinate. (`_select_polys` also currently ignores `_finish_target`'s `family`
   flag — `render.py:436` — so even the family/instance *distinction* isn't wired
   at the flat tier; that's a small realizer fix the synthesizer will need.)

Net: "any distinct face" is reachable for the overwhelming majority (distinct
operand ⇒ provenance; distinct copy ⇒ index); the residual is the same-normal-direction / same-provenance /
same-copy case, addressed next.

### Identity for destructive-op fragments (open design axis)

`panel` folding its cells additively is a limitation, but the fix is **not** a
one-line tag-add: `_xf_panel` returns `Group([base, cell0, cell1, …])` with the
**base as item 0** (`evaluator.py:1515`), so "cell *i*" ≠ group-index *i*, and a
cycle-list would mis-color the base. Exposing a clean cell index requires
**structurally separating the base from the cell array** (base as its own part /
distinguished group), which changes panel's part count and ripples into attach,
existing panel finishes, and the merge. So: **the synthesizer's default for
per-cell control is a `grid` of cell tiles** (a real array with no base in it —
the deck+grid pattern), and panel-cell-indexing is a **deferred nice-to-have**,
not a Phase-1 dependency.

**First, the COMMON fracture case is not per-shard at all — it's an inner-vs-outer
face FAMILY, and it already works.** The typical need is one material on the
original skin and another on the freshly-exposed cut faces (an exploded object:
normal texture outside, damage texture on the inner breaks). That's a *family*
(all-inner / all-outer), so it's stable and by-meaning — not the hard per-shard
identity problem. And it's authorable today by base-coat + provenance override:
```
finish shards with:damage           -- base coat = the op-created INNER cut faces
finish (faces from rock) with:skin   -- OUTER original surface overrides (rock = the named source)
```
`faces from <source>` matches exactly the faces that lie on the pre-fracture skin
(verified — CONFIRMED by construction: each shard is `src ∩ cell`, outer faces are
clipped by `src` and untouched, interior cuts recede by `gap/2`, so `_polys_from_geo`
BVH-matches only the boundary faces), and specificity precedence leaves the interior
faces on the base coat. **Caveat: "the outer half ships today" is conditioned on a
NAMED source** — `faces from rock` needs `rock` to be a `let`/`part`; an inline
`cube(2) |> fracture` has no outer handle (which is itself motivation for the sugar).

**The gap is asymmetry: the outer family has a positive name (`faces from rock`) but
the inner family is only "the base-coat complement."** The clean addition is a
**positive family handle for the created faces** — `.skin` / `.cut` (`.outer` /
`.inner`) on destructive ops: `finish shards.cut with:damage`. It generalizes: a
boolean `A ∖ B` splits original-skin vs cut-wall (`faces from B`), so `.cut` names
"faces this op CREATED" when there's no cutter to point at (fracture). ⚠ **This is
MODEST, not cheap** (Opus #3): (1) `.skin`/`.cut`/`.inner`/`.outer` **collide with
the sub-part namespace** — `_finish_target` routes any `FieldAcc(base, name)` with
name ∉ {front,back} to a `("subpart", …)` lookup (`evaluator.py:3443`), so the words
must be RESERVED there like front/back, permanently shadowing a user sub-part named
`cut`/`skin`; (2) `.cut` = *complement* of `faces from <source>`, and there is no
provenance-complement selector kind in `_select_polys` (`render.py:434`) — needs a
new one; (3) `_finish_target` must be threaded the part's **destructive-op source
geo** (it doesn't receive it today). Still worth doing — high-frequency — but scope
it as real plumbing. And it shrinks the per-shard / chart-anchor problem to rare:
most fracture material work is this family split, not single-shard targeting.

The genuinely hard case is **fragments a destructive op produces**: `fracture`
shards, boolean-carved face splits. `fracture dist:grid` has a natural `(i,j,k)`
and voronoi/poisson have a seed index — semi-structured, so a shard index *would*
be stable (except against the op's own seed/count, which are optimization DOFs).
⚠ **But that index is UNBUILT** (Opus review #3): `_fracture` returns
`_join(frags)` — **one merged mesh** (`realize.py:1055`), no per-shard object, no
`array__i__` namespace, no seed→shard selector. Exposing it hits the **same
joined-mesh obstacle** the plan uses to defer panel-cell indexing (not-joining →
a Group of parts → changed part count, ripples into attach/merge; or a new
selector kind). So a fracture shard index is **future work gated behind the same
decision as panel indexing**, not something to lean on today. Arbitrary
boolean-splits and voronoi shards likewise have **no intrinsic meaningful index**
available now.

**The unifying idea — anchor to the surface the face LIES ON — is right, but that
surface is NOT always the source, and that splits the hard case three ways**
(Opus review #2 caught the original "chart-anchor is the general solution"
overclaim; it is not). A chart-anchored selector *is* the persistent form of a
raycast — both answer "which realized face contains this point?" — but you must
anchor to whatever named surface the clicked face actually sits on:

- **Outer-skin split** (a boolean split the *original outer* face into pieces; a
  shard's inherited outer surface): the face lies on the **source's** charted
  skin. `faces of X at (source @ (u,v))` works — the tool back-projects the hit
  onto the source chart, recovers `(u,v)`, emits it. This is the ONLY case the
  chart-anchor operator is for.
- **Boolean interior cut** (`A ∖ B`'s cut wall): the face lies on the **cutter's**
  surface, not the source's. So the anchor is `faces from <cutter>` — which is
  **provenance, already shipped** (axis 1). Chart-anchor adds nothing here; route
  to provenance-on-cutter.
- **Fracture interior** (a voronoi/bisector crack face): lies on **no named
  surface at all** — nothing to chart or project onto. Chart-anchor CANNOT address
  it. Fall back to the **seed/dice index** (semi-structured) or family-only.

So the honest map is (best → fallback, per the spike results below):
**structural index** where it EXISTS TODAY (grid/radial/ring/linear copies via the
material cycle) → **provenance** for boolean cuts and the inner/outer skin family
(the cut wall lies on the cutter → `faces from <cutter>`; the skin → `faces from
<source>`) → **targeted naming** (isolable-if-named) → **chart-anchor** ONLY as a
last resort for an outer-skin split with no cutter (centroid-anchored; ~0–7% flip)
→ **family-only** for interior cracks and buried shards. A **fracture shard index**
(invariant under geometry params, so it *would* beat chart-anchor) sits ABOVE
chart-anchor in principle but is **unbuilt** (joined mesh, above) — so *today's*
real fracture ladder is: inner/outer skin-family (provenance) → targeted-naming →
family-only, with shard-index and chart-anchor both future work behind the same
gate.

**The "carved-away coordinate" problem is not special** — it's the general
"you named a thing a later rebuild deleted" problem, and a fragment INDEX
dangles the same way (fragment `i` can vanish). So don't try to make the selector
magically immune; make the **dangle detectable**. ✅ **Shipped:** a region finish
that resolves to zero faces now warns **`B-FINISH-EMPTY`** (build-tier, in
`geo_review`) — it fires on an off-axis `normal:` AND on a `faces from <operand>`
whose operand contributes no face (fully carved away / not in this solid), with a
cause-specific hint; test `test_geo` `FINISH_*`. Three known follow-ups (Opus
review #2), all small, fold into Phase 1:
- **⚠ CLI-only today.** `ide_worker.py` doesn't run `geo_review` — so the visual
  editor user won't see it. This is one instance of a **general gap: NO `B-*` lint
  reaches the IDE** (tracked in the IDE backlog, private/not tracked in this repo → "Surface build-time (`B-*`)
  diagnostics in the IDE" — likely a larger deferred effort). This slice pulls a
  **minimal** version forward — just surface `FINISH_MISS` from the worker into the
  `@@RESULT` payload — so the feature's own dead-selector case isn't silent; it's a
  down-payment on the general capability, not the whole thing.
- **Module-global `FINISH_MISS` is fine now** (serial CLI/one-warm-Blender) but
  the synthesizer (generate-and-test) will call `apply_finishes` repeatedly, each
  `clear()`-ing it — so **return the miss list** from `apply_finishes`/`build`
  before the synthesizer consumes it as a subroutine.
- **`part`/`subpart` misses still only `print`** (`render.py:526/535`) — route
  them through `FINISH_MISS` too (they know `owner`) so `bank.cap` targeting is
  covered consistently.
A `where <region> non-empty` constraint (rejecting such a tuning candidate
outright) is the optional next step. Detection over magic.

(The authoritative resolution ladder is the "honest map" above — index → provenance
→ chart-anchor last-resort → family-only. The concrete chart-anchor operator stays
deferred until the synthesizer's data forces it.) Optional future knob:
**seed-anchored voronoi** (seeds from named points, not a hash) for *controlled*
shatter, so a shard's identity is its named seed; keep hash-seed for don't-care
debris.

### Spike (inside Phase 1): back-project a click to a source-chart `(u, v)`

**Purpose.** Prove the chart-anchor idea *before* designing the `faces of X at
(source @ (u,v))` operator. The synthesizer is what actually forces the choice —
it must decide, on a click that lands on a fragment with no structural index,
whether a stable source-chart coordinate is recoverable. This spike answers that
on real fractured/carved geometry, and its result is a go/no-go on the operator.

**The experiment (headless, no frontend, no new operator yet). MUST test TWO
labeled face classes separately** — else picking an outer-skin face gives a false
PASS (per finding above, only outer-skin splits can anchor to the source):
1. Build a shape with a **named source** + a destructive op — `let slab: Solid =
   cube (…)`, then both `part shards = slab |> fracture dist:voronoi count:N seed:s`
   and a boolean-carve `slab ∖ cutter`.
2. Take a known world point on **(a)** an *inherited outer-skin* fragment face
   (predict: anchors) AND **(b)** a *fresh interior* face — a voronoi crack wall
   and a boolean `∖` cut wall (predict: does NOT anchor to the source; the cut
   wall lies on the *cutter*, the crack on an un-charted bisector).
3. **Back-project** onto the source chart: nearest point on `slab`'s surface →
   recover `(u, v)`. Note `chart.py` provides only the FORWARD χ_S; inversion is
   closed-form for planar/cyl/sphere but a **numeric nearest-point search over
   sampled frames** for ribbon/loft/revolve/tube — budget that. It also inherits
   every `_uncharted` gate (a solid `Prim`, a `diff`, a `Group` host return
   `_uncharted`, `chart.py:715/722/725`), which is *why* interior cuts won't
   anchor.
4. **Re-resolve**: `source @ (u, v)` → world point → point-in-face → the fragment.
5. **Stability**: perturb a source-moving param (NOT seed/count), rebuild,
   re-resolve the SAME `(u, v)`, assert it still lands on the corresponding face.

**Go/no-go criteria (report per face class):**
- **(a) outer-skin**: `(u, v)` well-defined AND stable under a geometry-param
  change? (The load-bearing question — if YES, the operator is worth building for
  this class.)
- **(b) interior cut/crack**: confirm it does NOT anchor (validates routing cuts
  to `faces from <cutter>` and cracks to seed-index/family — the operator must
  NOT claim them).
- **Boundary robustness**: a hit near a seam — consistent pick or flicker?
- **Carved-away**: a `(u, v)` over removed material resolves to empty →
  **detectable via the shipped `B-FINISH-EMPTY`**, not a silent no-paint.
- **Cost** per hover (nearest-point + point-in-face; plus numeric inversion for
  non-analytic charts).

**Spike RESULTS (ran 2026-07-07, analytical — voronoi shard identity == nearest
seed, which IS the fracture's definition; `_seeds3d` seeds are normalized to the
source bbox, so the pattern deforms coherently with the source):**
- **Raw click-point (u,v) anchor is boundary-fragile:** across source
  reparameterizations, **6–27%** of anchors landed on a *different* shard (width
  +10% → 6%; xy +50% → 12%; width +50% → 22%; anisotropic +25%/−20% → 27%), the
  flips concentrated near cell boundaries. Not good enough alone.
- **Centroid-anchoring fixes most of it:** emit the anchor at the shard's own
  centroid (deepest-interior point), NOT the click point → **0–7%** flips (≤ 1 of
  14 shards), and that residual is one pathological "buried seed" whose top-face
  projection isn't even in its own shard (baseline self-consistency 13/14). So the
  tool must resolve click → shard → **anchor at the shard centroid**.
- **Interior crack faces can never anchor** (margin ≈ 0, equidistant to two seeds
  — the fragile band taken to its limit), confirming the outer-skin-only scope.
- **Buried shards** (a shard with no exposed top-face representative) can't be
  anchored on that face at all → fall back to index/family.

**Reprioritization the spike forces (important):** a `fracture` shard index *would*
be **more stable than the chart-anchor** — invariant under geometry-param changes
(seed `i` is always seed `i`; only the fracture's own `seed`/`count` DOFs move it),
whereas the chart-anchor flips 0–7% under geometry changes and can't do
interior/buried faces at all. So IF the shard index existed it would outrank
chart-anchor — but it's **unbuilt** (joined mesh, above), so neither is a *current*
handle: today the fracture single-shard case falls through to family-only, and the
common inner/outer case is served by provenance (skin-family). Chart-anchor's
genuine (narrow) future niche shrinks to: an **outer-skin split with no shard index
AND no nameable cutter** — rare. **Verdict: viable but
low-value; centroid-anchored, gated to outer-skin, and a fallback BELOW index and
provenance, not "the general solution."** Build it only if that residual shows up
in practice; the empty-resolution diagnostic already makes its failures detectable
and manually fixable (which clears the "rare + fixable after the fact" bar).

### Instrument the family fallback — decide the chart/centroid rung by DATA

The centroid/chart-anchor identifier is **build-if-needed**, and we make that call
from evidence, not a guess. The **true** family-only fallback is reached only when
index, provenance, **AND targeted naming all fail** — i.e. there is *no* unnamed
operand whose provenance isolates the face (an "isolable-if-named" candidate would
have offered the naming affordance first and resolved it). So the fallback is the
genuinely un-isolable set: same-provenance coplanar fragments, an interior crack
with no cutter, buried shards. Instrument exactly that point:
1. **User-facing message** (human terms, no source jargon): *"This face can't be
   singled out — it shares everything with its neighbours here. Painted the whole
   group; split it if you need them separate."* (NOT a naming nudge — by definition
   naming can't help here; the naming offer already fired earlier for every case it
   could resolve.)
2. **A telemetry counter increments**, tagged with the **cause** — the op that made
   the face: `boolean-split` / `fracture-outer-skin` / `fracture-interior` /
   `fracture-buried` / `polygon-facet`. (Note per the unbuilt-index finding: for
   fracture the "index rung" is currently a no-op, so a fracture single-shard case
   reaching family-fallback with index "failed" is *expected*, not a signal — the
   `fracture-outer-skin` tag is the one that would justify the centroid rung.)
   Frequency tells us *whether* to build the rung; the cause tags tell us *which*
   mechanism the residual needs (centroid helps only the fracture-outer-skin
   flavour). **Also count the "isolable-if-named" offers and
   their accept rate** separately — that's the signal that the "tricky boolean"
   residual was a naming gap the targeted affordance already closed, not a missing
   selector.

Decision rule: build the centroid/chart-anchor operator only when the counter shows
the family-fallback is common AND its cause is one centroid actually serves.

**Expected dominant cause (Alex's read): complex boolean constructions** — e.g. a
`hull(…) ∖ prim` ("hull-difference-prim") where an outer face gets split by the
carve. Important nuance: these are usually **provenance-addressable** — the cut wall
lies on the cutter, so `faces from <cutter>` isolates it *if the cutter is a named
operand*. So the "tricky boolean" residual is mostly a **naming** gap (unnamed
cutter/operands), not a missing selector — and it's exactly what the
**isolable-if-named targeted-naming affordance resolves directly** (identify the
unnamed cutter → "name this piece" → `faces from <it>`). It therefore does NOT reach
the family fallback at all; the fallback is the genuinely un-nameable remainder. The
two counters together tell the story: a high "isolable-if-named accepted" rate ⇒ the
targeted affordance is carrying the load (build nothing more); a high true-fallback
rate with a `fracture-outer-skin` cause ⇒ the centroid rung is worth it.
Instrumentation is cheap and lands in **Phase 1** (the synthesizer already computes
both the isolable-if-named candidate and the fell-to-family signal); the user-facing
message + naming affordance are **Phase 2** (UI).

**Outcome.** If `(u, v)` is stable and boundary-robust → design the `faces of X
at (source @ (u,v))` operator and wire the synthesizer to emit it for
index-less fragments. If it drifts → fall back to structural index only, and the
same-normal / same-provenance / same-copy case stays "split it first" (family-only). Either way
the spike is the cheap experiment that decides it; it does not build the operator.

**Correctness test — containment is NOT enough** (the whole-part `{kind:whole}`
fallback, `evaluator.py:3508`, trivially "contains" the hit). Assert:
1. resolved set **contains** the hit polygon, AND is a **proper subset** of the
   whole part (unless the user explicitly asked for the part);
2. **reparameterization stability** — perturb a build param, rebuild, re-resolve
   the *same selector text*, assert it still paints the corresponding face. This
   is the property the "by meaning" design exists to guarantee, and a single-build
   check never tests it. Mirror `test_precise_face_finish` + add the param sweep.

## Phase 2 — face-level picking + selection feedback (frontend)

The three.js raycast already returns `intersection.point` and `intersection.face`
(hence a world normal). Map the hit object → `aitna_part_id` (already tagged),
send `{part, point, normal}`. On hover, call the synthesizer and **flash-highlight
the candidate face set** it returns so the user sees exactly what a click will
paint before committing — the flashing affordance (distinct from the part bbox;
see *Selection feedback*). On click, populate the **properties panel** (parent
object name + optional face-name field) and, when the pick needs a name, raise the
**naming modal**.

> **SHIPPED — the service seam (backend half of Phase 2, 2026-07-08).** The client can
> now reach the whole backend: **`POST /api/synthesize`** `{source, path, part,
> point[, normal, shape, params]}` → the ranked candidates (`{text, kind, faces,
> family}`, an `isolable` one also carrying `{span, suggest}`) — runs in the warm
> Blender worker (`ide_worker.run_synth` → `synth.synthesize`; `service.run_synth`
> rides the same scratch-file + `worker_job` path as `/api/glb`, no caching since a
> click is one-shot). **`POST /api/edit`** `{op, source, path, …}` applies the edit.py
> ops — `add_finish {selector, material}` · `name_operand {span, name}` · `delete
> {line, col}` — checker-gated, a refused edit returns **400 `{refused: true}`** with
> the reason, never a corrupt buffer (dispatch factored into the pure
> `service.apply_edit_op`). Verified end-to-end over HTTP against a live service +
> real worker (synthesize → isolable candidate → `name_operand` from its span →
> `add_finish`; refusal → 400). Regression coverage: `test_ir::test_service_edit_dispatch`
> (pure). What remains for Phase 2 is purely the **frontend**: raycast → these
> endpoints, hover flash-highlight, palette + properties panel, naming modal, and
> rendering the `X-Finish-Miss` header.

> **SHIPPED — the Phase 2 FRONTEND (2026-07-08), all five pieces (`ide/src/main.js` +
> `style.css`).** A **paint tool** (5th toolbar mode, key **P**) turns a viewport click
> into a face pick: the raycast hit is expressed in the part's **dof-0 space** (the pose
> matrix is inverted off the point; `hit.face.normal` is already the dof-0 geometry
> normal) and POSTed to `/api/synthesize`. The ranked candidates render in a **paint
> panel** as human-labelled, selectable rows ("this flat face" / "all faces of this
> piece" / "the cylindrical wall" / "isolate this piece — name it") with a
> **single/family/name** badge and the raw selector as a monospace subtitle. **(2)
> Flash-highlight:** each candidate now carries `tris` (world-space dof-0 triangles of
> its exact face set — added to `synth.synthesize`; index-INDEPENDENT, so the overlay
> lands on the picked faces with no mapping across the GLB's triangulation); the panel
> builds a pulsing overlay (`paintRoot`, smooth-sine opacity per the anti-flicker rule)
> that **tracks the part's pose matrix each frame**, and hovering a candidate row previews
> *that* candidate's set. **(3) Palette + properties:** the part name shows atop the
> panel; a material field is a `datalist` scanned from the live buffer's `Material` /
> `Texture` `let`s (free-text still works — the checker gate is the validator); Apply →
> `/api/edit add_finish`, and a refusal surfaces as a message with the buffer untouched.
> **(4) Naming modal:** an `isolable` candidate's Apply raises a human-facing **"Name this
> piece"** modal (no `let`/`surface` jargon, default = the prim-kind suggestion) →
> `/api/edit name_operand {span,name}` → re-synthesize on the same face → auto-author
> `faces from <name>`, one gesture. **(5) `X-Finish-Miss`:** the GLB build response header
> is read in `rebuildMeshes` and shown as a dedicated warn pill (`#pill-finish`, hidden
> when clean; tooltip carries the full `B-FINISH-EMPTY` / `B-FINISH-AMBIGUOUS` messages) so
> a dead synthesized selector is never silent. **Verification:** frontend builds clean
> (`npm run build`); the pure label/material-scan helpers unit-tested green in node;
> committed Blender coverage `test_geo::test_synth_tris` asserts every candidate carries
> well-formed face geometry (multiple-of-9, ≥ faces triangles). Browser + warm-Blender-in-
> the-loop smoke is DEFERRED (the box was at ~630 MB free / swap ~95% with the user's warm
> worker up — a 2nd concurrent Blender would risk the OOM killer; run the full `test_geo`
> + a browser paint pass when the box is free, or after the user restarts their IDE service
> to pick up the new `synth.py` + rebuilt `ide/dist`).

## Phase 3 — the finish rewrite (statement insertion — SHIPPED: `edit.py`)

**Insert** a `finish (<selector>) with:<mat>` into the shape's finish block, or
**update** an existing finish on the same target (don't stack a duplicate → the
checker's `N-FINISH-OVERRIDE`). Respect precedence (a region finish beats a part
finish, so order is irrelevant, but placement should read cleanly).

✅ The statement-insertion seam exists: `edit.insert_statement` (checker-gated
span splice), which `synth.add_finish` calls.

> **SHIPPED — section-grouped insertion + repaint (2026-07-08).** `insert_statement`
> now lands a new statement **with its own section** — a `finish` after the last
> finish, a `joint`/`animate` with the animation run — instead of always tacking it
> on at end-of-body; it groups by KIND (not a canonical order) so it follows whatever
> run-order the file already uses (a finish run may sit before OR after animation),
> falling back to end-of-body only when that section is empty. **`replace_statement`**
> (checker-gated in-place span splice over a statement's own extent — neighbouring
> lines byte-identical) is the retarget/repaint primitive. **`upsert_finish`** ties
> them together the way a paint gesture means it: if a finish already targets this
> exact region it REPLACES it in place (repaint — keeps position + any `uv:` hint,
> swaps the material), else it INSERTS one grouped with the finish run — so a
> second paint on the same face no longer stacks a dead duplicate (`N-FINISH-OVERRIDE`).
> The `/api/edit` `add_finish` op now routes through `upsert_finish`; a general
> `replace {line, col, text}` op is also exposed. Pure regression coverage:
> `test_ir::test_edit_section_grouping` + `::test_edit_replace_and_repaint`.
> Precedence (a region finish beats a part finish) is order-independent, so grouping
> is purely a legibility win. The synthesizer (Phase 1) is independent and unaffected.

## Phase 4 — material & texture palette

Choose an existing material `let`, define a new one (base_color / metallic /
roughness / emission — the material vocabulary), or reuse a preset. **Textures
ride the identical selector path** — `finish (<sel>) with:<tex> uv:box` — so once
selection + material-binding exist, textures are mostly a palette addition
(image upload / procedural pattern) plus the `uv:` projection control. Managing
material `let`s (create/rename/reuse) is its own small source-mutation surface.

> **Textures ride the SURFACE CHART, not a second UV system (design direction).**
> Today image textures are world **box-projected** (`render.py`: `projection = "BOX"`,
> no UV unwrap) — the uncooked part is that nothing follows the geometry. But a
> `Surface` value already carries a chart `χ_S` (`chart.surface_chart` →
> `sample(u,v) → origin, n̂, t̂_u, t̂_v`, with per-axis domain `bounded`/`periodic`/
> `poles`), and that chart is ALREADY the shared parameterization for `surf @ (u,v)`
> mounting and `C … on S` distribution. It *is* a UV parameterization — so texture UV
> becomes the THIRD consumer of the same chart, not a new subsystem: proper
> geometry-following UVs, seam-correct wrap for free where an axis is `periodic` (a
> cylinder wall), and correct tangent space (`t̂_u, t̂_v`) for the `normal` channel
> that box projection can't do. Direction: add **`uv:chart`** alongside
> box/triplanar/generated (the real UVs `generated` stood in for); default a charted
> target to its chart; fall back to box/triplanar for **un**chartable regions (reusing
> the existing `charted` predicate + E-CAP `reason`). A named `surface` (single face)
> has one chart; a `faces …` FAMILY (`Group`) textures **per-face** by default (the
> pattern repeats per face, each seam-correct), with a single projection as the
> fallback. Note the parameterization lives with the REGION (it is geometry), while
> the material/texture binding stays in `finish` (it is appearance) — see the surface
> design invariant under *Named faces*. This raises the value of first-class surfaces:
> they are the UV substrate, so they are sequenced BEFORE the texture cooking.

> **High-quality boolean-face UVs need a MESH UNWRAP — a standalone wasm lib, not Blender
> (portability invariant).** The chart refuses boolean/holed faces for soundness (it can't
> prove a wall survives a boolean without the mesh), so those faces — the ones the paint
> tool most exists for — get box/triplanar unless we mesh-unwrap them. That unwrap must NOT
> be Blender's Smart-UV: Blender is GPL (would make the client wasm kernel GPL, which the
> editor's licensing cannot accept) and entangled with bmesh. The end-state is **two UV sources**: the
> analytic `surface_chart` (pure, parametric faces — no library) and a realize-time mesh
> unwrap via **`xatlas`** (MIT, compiles to wasm) for boolean/arbitrary faces, box/triplanar
> the crude universal fallback. This is the SAME "capability → standalone wasm library"
> decision as CSG (→ `manifold`); the full realize-capability table lives in the IDE backlog
> (private, not tracked in this repo) → *Spike: wasm geometry kernel*. So a mesh fallback does NOT deepen the Blender coupling —
> it rides the realize layer already slated to move to wasm, landing as a library beside
> manifold, never as a Blender call.

## Selection feedback & the properties panel

Selection must read differently by *what kind of thing* is selected:

- **Part** → the existing **bounding box** (unchanged).
- **Face or sub-component** (selected via a face selector or a sub-component
  selector like `bank.cap`) → a **distinct flashing highlight** on that face /
  sub-component. A bbox around a single face is ambiguous and easy to miss; a
  pulsing emphasis on the actual geometry reads unambiguously and separates
  "I picked a face" from "I picked the whole part". (Respect the anti-flicker
  rules — a smooth pulse, not a sub-pixel strobe.)

The **properties panel**, on a face selection, shows:

- the **parent object** the face belongs to, **by name** (the human name of the
  part/operand — see naming below); and
- an **optional name for the face itself** (empty until the user names it) — an
  editable field that, when filled, creates a named face.

This makes the face's identity legible without the user reading source: "the top
of *deck*", optionally named "*solar bed*".

## Named faces (first-class, reusable)

A face can carry its **own name**. Backed by a `surface <name> = <selector>`
binding (the resolver already resolves a named surface to its selector), so a
named face is a genuine reusable handle — paint it, mount on it, reference it
again — not just a label. Named faces are listed **alongside other named entities**
(in the palette / structure tree), so a user can re-select and re-paint a face
they named earlier without re-picking it in 3D. Naming a face is optional; an
unnamed face is still fully paintable via its synthesized selector.

> **SHIPPED — named faces end-to-end (2026-07-09).** Backend `edit.name_surface`
> authors `surface <name> = <selector>` (identifier + collision checked, checker-gated,
> grouped into the geometry run by the section-aware `insert_statement`); `upsert_finish`
> targets a bare name unparenthesized (`finish topface with:steel`), and the `/api/edit`
> `name_surface` op exposes it. FRONTEND: the paint panel gained a **face-name field** —
> fill it and Apply authors the `surface` binding then finishes the NAME (a reusable
> handle), leave it empty for the inline finish. Named surfaces already list in the
> structure tree (outline `surface` members + `▧` icon); **clicking one opens a re-paint
> panel** (target = the name, candidate list + name field hidden) that upserts the finish
> in place — re-paint without a 3D re-pick, exactly the promise above. Coverage:
> `test_ir::test_edit_name_surface` (pure) + HTTP + headless browser (pick→name→author,
> and tree-click→re-paint→in-place swap) all green. The `surface` binding is geometry-only;
> appearance stays in `finish` (design invariant above).

> **A `surface` binding names a REGION, never an appearance (design invariant).**
> `surface <name> = <selector>` binds geometry only — you do NOT declare a material
> or texture inside it. Appearance attaches solely through a `finish` that *targets*
> a region, and a named surface is just ONE kind of targetable region (a part, a
> primitive, a `.front`/`.back` side, a `faces …` family, or a `surface` name all
> target uniformly). This is the same layer separation that keeps material off a
> `part` or a primitive: geometry (named regions included) stays appearance-free so a
> region can be restyled without a rebuild, reused for a *mount* without being
> painted, and overridden late. Do not fold `with:<material>`/`uv:` into the surface
> declaration — that re-couples appearance to geometry and is exactly the coupling
> `finish` exists to prevent. (`finish` is best understood as the appearance member
> of the region-keyed binder family — `attach` binds geometry to a region, `joint`
> binds motion to a part, `finish` binds appearance to a region.) The texture/UV
> parameterization is the one thing that *does* live with the region — via the
> surface's chart, see Phase 4 — because it is geometry, not appearance.

## Naming — the human-facing modal

Some picks **require** a name (a `faces from <operand>` selector needs a named
operand; naming a face needs a binding), and some are **optional** (the user just
wants to label a part or face). Both go through one **modal affordance**:

- It pops up when a click lands on an **unnamed piece that needs a name** (e.g. a
  face whose provenance operand is an inline, unnamed sub-expression), prompting
  the user to name that piece before the paint can be authored.
- It is also reachable to **optionally** name a part or a face (from the
  properties panel's name field).

**The modal is human-facing and MUST NOT mention `let` / `surface` / any source
syntax.** A human sees "Name this piece" / "Name this face", a text field, and a
confirm — the language is about the *thing*, not the code. The backend translates
the entered name into the right binding (a `let`/`part` for a piece, a `surface`
for a face) via the span-exact rewrite layer. Syntax is the editor's job, not the
user's.

**Targeted naming is the PRIMARY path to single-face selection, ahead of the family
fallback — surface it whenever possible.** When a click's face would be isolable by
`faces from <operand>` but that operand is **unnamed** (an inline sub-expression),
the synthesizer must not shrug to family-only — it must identify the *specific*
unnamed operand (see "isolable-if-named" in Phase 1) and offer, right there, an
actionable **"name this piece"** targeting exactly that geometry. Confirming it runs
an **extract-to-`let`** rewrite (introduce `let <name> = <that sub-expression>`,
replace the inline occurrence with the name) and then emits `faces from <name>` —
one gesture, click-to-paint. This is what makes the "tricky boolean" case
(`hull(…) ∖ prim`, an unnamed cutter) resolvable rather than a dead end: the user
gets their exact selection by naming the one piece that enables it. Only when NO
unnamed operand isolates the face (same-provenance coplanar fragments, an interior
crack with no cutter) do we reach the true family-only fallback and its counter.
(The extract-to-`let` rewrite is the same one a future extract-sub-shape tool wants.)

## Sequencing & rationale

- **Phase 1 first.** It's pure, load-bearing, and testable without any UI. Every
  later phase is plumbing on top of it. A wrong selector synthesized here would
  silently author drifting code, so it earns the stability tests up front.
- **Smallest end-to-end validating slice (no frontend):** synthesizer + a minimal
  `add_finish` template, on a **pre-named operand** (defers the naming modal).
  Headless test: build shape → resolve a known provenance face → synthesize
  `faces from op [normal:N]` → insert the `finish` → rebuild and assert that face
  painted → **perturb a param, rebuild, assert the same selector still paints it.**
  That one test exercises the keystone, the (borrowed) write path, and the
  reparameterization-stability property the whole "by meaning" design exists for.
  **Also in this slice** (Opus #2): surface `FINISH_MISS` from `ide_worker` so a
  synthesized dead selector isn't silent in the live editor, and return the miss
  list from `apply_finishes` instead of the module global before the synthesizer
  calls it repeatedly.
- Phases 2–4 are frontend + rewrite plumbing and land incrementally: pick →
  flash-highlight + properties panel → paint-one-material → naming modal (unblocks
  `faces from` on unnamed operands — the highest-value tier, so not a corner case)
  → named faces → palette → textures.

## Open questions

- **Granularity UX**: how to present "this face / this family / this operand"
  without clutter — a small popover on click, defaulting to narrowest?
- **Plain mirror/radial copy-addressability** (Opus #2): a *rigged* mirror/radial
  namespaces copies `0__/1__` (index-addressable), but a *plain* one folds to a
  2-item `Group` with no `array__i__` namespace (`evaluator.py:2644`). Verify a
  plain-mirror/plain-radial group cycles by item order; if not, the two halves are
  same-provenance/same-normal and fall into the residual — a hole in "distinct copy
  ⇒ index" for the commonest symmetry op.
- **Hit stability**: confirm point+normal resolves robustly on curved walls and
  boolean seams (where a hit near an edge is ambiguous); may need a small
  tolerance + tie-break toward the larger coplanar region.
- **Naming modal** (decided: human-facing, no source-syntax jargon): should it
  auto-suggest a default name, and is naming ever *forced* before a paint can
  proceed, or can it fall back to a less-specific selector (e.g. `planar on
  part`) when the operand is unnamed? Interacts with the extract-sub-shape tool.
- **Flashing highlight**: pulse rate/shape that reads clearly without violating
  the anti-flicker rules (no sub-pixel strobe); how it composes when several
  candidate faces are shown at once.
- **wasm-kernel future** (IDE backlog, private/not tracked in this repo → wasm geometry kernel): the
  synthesizer runs the realizer's matchers (`BVHTree`, `bpy` realize,
  `mesh.polygons`), so it is **Blender-bound** — it does NOT "port for free". It
  moves to the client only when realization itself moves to manifold/wasm
  (the private backend-IR/IDE work, unbuilt). Defer wholesale; don't budget it as pure.
- **Eval-time mount on provenance faces** (**decided: Option 2 — boolean-face
  *mounting* stays out of scope**): the provenance table is **realize-time** (it labels
  output polys), but MOUNT needs an eval-time frame — the mesh doesn't exist yet when a
  part is seated. Analytic-charted faces (prims/caps/cylinder walls) get exact eval-time
  frames; a **boolean-MADE** face has no closed-form chart and often no coherent single
  frame (non-planar / fragmented), so `E-CAP` is the honest answer, not a gap — and this
  is **already the behavior today** (`surface_chart` returns `_uncharted` on a boolean,
  so the mount drops). So the table is **finish + editor only**; mount keeps the analytic
  chart. (Minor future polish: make that `E-CAP` message point the author at an analytic
  face / `cap` / `cylindrical` alternative.) **Future option, gated on real demand
  (likely rare):** realize-then-mount — realize the host first, then seat off the
  labelled mesh (centroid + averaged normal of the provenance face). It's a two-phase
  build with a realize→seat dependency ordering (a mounted part can itself be a host),
  so only worth building if a genuine "mount on a carved face" case actually shows up;
  don't budget it now.
- **Textures**: projection controls (`box`/`triplanar`/`generated`), image asset
  storage, and whether procedural patterns get a mini-editor.
