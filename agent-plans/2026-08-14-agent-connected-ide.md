# The agent-connected IDE — the public-launch gate

**Status: DIRECTION RATIFIED (2026-08-14, Alex), parts unratified until
surveyed.** The public launch waits on two things: the web IDE at FULL
PARITY with the CLI surface, and a SELF-SERVE agent connection so a
visitor can drive the IDE with their own model credential. Everything
stays fully client-side — static hosting, no server infrastructure. The
whole tree, IDE included, ships open under the repo's dual license.

Successor to [2026-08-08-static-serverless-ide.md](2026-08-08-static-serverless-ide.md)
(Parts 1–13 SHIPPED: compile/realize/pose over `aitna-wasm`, browser
storage, bundled examples and reference docs, `.aitna`/`.glb` export,
share links, `outline`, `probe`, the 18 rewrites, checker-gated
structured edits, face-paint synthesis).

## Part A — the parity audit (FIRST; read-only; gates everything)

**AUDITED 2026-08-14** (read-only survey over `rust/aitna-cli/src/main.rs`,
`rust/aitna-wasm/src/lib.rs`, `aitna/bpy/{render,transpile}.py`,
`ide/src/main.js`). Headline: the whole authoring loop —
compile / check / realize / pose / outline / probe / the 18 rewrites /
structured edits / face-paint synthesis — is client-side TODAY
(`ide/src/main.js` `SERVER_MODES` is the empty set). The gaps are few
and named:

| # | Gap | Disposition |
|---|---|---|
| 1 | S-* style lint tier: the wasm `check(src, styles)` arg exists and is plumbed through the worker, but the app never sends it and no UI toggle exists | **SHIP** — cheap: a UI control + thread `styles` through recompile |
| 2 | ~~12~~ **7 (2026-08-15)** of 16 B-* review codes are Blender-only. NOT an IDE gap: the native Rust CLI lacks the same ones (`review.rs` carries W-EMPTY/W-FLOAT/W-ZFIGHT/I-SEAT-APPROX **plus E-DROP/W-SEAT/I-LOOSE/I-SEAM/I-HIDDEN**). The IDE tier selector shows "animation"/"mechanism" but degrades to a "needs the analysis service" pill | **DEFER-WITH-REASON** + a follow-up per-code triage: the contact-family codes (W-CLASH, W-OVERLAP, I-LOOSE) look portable by the same exact-geometry recipe as W-FLOAT/W-ZFIGHT; the UV/finish codes (I-SEAM, W-FINISH-*, W-DECAL-DIST-CYL) need their own assessment. **INTERIM SHIPPED 2026-08-15**: `ide/src/main.js` (`applyLintTierAvailability`, `detectService`) disables the "animation"/"mechanism" options in both the desktop and mobile tier selectors whenever no service answers, with a title explaining why; a tier persisted from an earlier service-backed session is dropped back to "standard" once absence is confirmed. The four portable codes (`standard` tier) stay fully functional client-side. The permanently-degraded pill path (`physicalReviewUnavailable` in `rebuildMeshes`) is left in place only for the mid-session service-loss edge case, not as the steady-state serverless experience. **TRIAGE DONE 2026-08-15** — see "Part A row 2 — the B-code portability triage" below. All 12 are portable; none needs Blender. The triage corrects one thing in this row: the gap is not confined to the two upper tiers. The DEFAULT (standard) tier is also incomplete, because it owes I-CARRY, W-SEAT, W-FINISH-EMPTY, W-FINISH-AMBIGUOUS and W-DECAL-DIST-CYL, and the IDE path owes E-DROP. **PORT ROUND 1 SHIPPED
2026-08-15**: the five S-size codes (E-DROP, W-SEAT, I-LOOSE, I-SEAM, I-HIDDEN)
are in `review.rs`. **PORT ROUND 2 SHIPPED 2026-08-15**: W-FINISH-EMPTY and
W-FINISH-AMBIGUOUS are in as well, so the standard rung now owes only I-CARRY
and W-DECAL-DIST-CYL, and the `animation` rung owes W-OVERLAP, W-CLASH and
W-DETACH. **PORT ROUND 3 SHIPPED 2026-08-15**: W-OVERLAP. **PORT ROUND 4
SHIPPED 2026-08-15**: I-CARRY — the triage's heaviest code, and the last
geometry hole in the DEFAULT rung. The standard rung now owes W-DECAL-DIST-CYL
alone (it waits on the Rust decal bake), and the `animation` rung owes W-CLASH
and W-DETACH. The tier selector's disabled options can be re-enabled per rung as
the remaining codes land |
| 3 | No image export at all in the IDE (the reference's headline artifact is `transpile.py` → studio-lit PNG / animated GIF via Blender) | **SHIP** a canvas-capture screenshot button (`canvas.toBlob`, no Rust work) and a client-side GIF capture of the animation loop; **DEFER** studio-render fidelity (structurally needs Blender) |
| 4 | Docs bundle carries 2 of 8 spec files | **SHIP** — one-line additions to `sync-docs.mjs` |
| 5 | Examples: 8 curated single-file assets vs the ~300-file corpus; `import`-based assets deferred with the bundle's `lib/` question | **DEFER** — deliberate curation, already tracked as the prior plan's Q4 |

**Reverse gaps — the IDE EXCEEDS the CLI/reference; do not "fix" these
into parity by removal:** live 3D preview with pose/animation scrubbing,
gizmo direct modelling, share-by-URL, browser workspace persistence,
profile-aware GLB export (the CLI has no GLB verb at all), and
face-paint synthesis with no Blender dependency.

Also noted: the agent-chat side panel already exists in the UI as an
honest stub ("— agent not connected —") — that is Part B's landing
site. And `agent-plans/2026-08-08-static-serverless-ide.md` has a stale
HEADER (it says Parts 9–14 are unratified; the body records them
SHIPPED) — fix that header when next touching the file.

"Full parity" for launch = rows 1, 3 (screenshot + GIF capture), and 4
land, and row 2's tier selector stops advertising tiers the build
cannot grade.

### Part A row 2 — the B-code portability triage

**TRIAGED 2026-08-15** (read-only survey over `aitna/bpy/realize.py`,
`aitna/bpy/render.py`, `aitna/bpy/ide_worker.py`,
`rust/aitna-core/src/{review,finish,relations,rigmath,anim,ir,compile}.rs`).

**Headline: all 12 unported codes are portable. None is structurally
Blender-bound.** Every check reads world bounding boxes, the realized
triangles, the attach/joint graph, a posed transform, or the finish
manifest — and the Rust core holds all five. The port needs exactly ONE
new algorithm (a 3D convex hull, for I-CARRY) and ONE new query on the
existing BVH (nearest point plus its face normal, for W-OVERLAP and
W-CLASH).

Two corrections to the guess this row carried:

* The tier split is wrong. The reference runs I-CARRY, W-SEAT and the
  three finish codes at the STANDARD tier, so the default rung is
  incomplete today, not just "animation" and "mechanism".
* I-SEAM is not a UV code. It reads world bounding boxes and the attach
  relation set alone — no UV, no material, no bmesh. It belongs with the
  contact family, and it is one of the cheapest ports in the table.

The four already-ported codes set the recipe this triage grades against:
realize the IR to triangles, weld by position, and state the predicate as
a metric or topological fact about the surface — never a triangle count, a
vertex order or a face id. `review.rs` already carries the parts that
recipe needs: an island split with union-find, a triangle BVH with
ray-parity `inside`, triangle-triangle intersection, exact coplanar plane
keys (`exact2d`), and the reference's contact tolerance.

| code | tier | grades | verdict | size | wasm |
|---|---|---|---|---|---|
| E-DROP | all (IDE) | a part the evaluator dropped, so it never reached the mesh | **PORTED 2026-08-15** | S | yes |
| W-SEAT | standard | a hinge subject whose pivot lies outside its own bounds | **PORTED 2026-08-15** | S | yes |
| I-HIDDEN | animation | a part every vertex of which lies inside another solid | **PORTED 2026-08-15** | S | yes |
| I-LOOSE | animation | two parts that touch across different attach components | **PORTED 2026-08-15** | S | yes |
| I-SEAM | animation | a static part a hand-alignment gap off another's face | **PORTED 2026-08-15** | S | yes |
| W-FINISH-EMPTY | standard | a finish region that matched no face | **PORTED 2026-08-15** | S–M | yes |
| W-FINISH-AMBIGUOUS | standard | a `planar` finish that matched more than one disjoint face | **PORTED 2026-08-15** | M | yes |
| W-DECAL-DIST-CYL | standard | a distributed texture decal on a cylinder wall | **PORTED 2026-12-28** | S | yes |
| W-OVERLAP | animation | volumes that interpenetrate at rest, with the depth | **PORTED 2026-08-15** | M | yes |
| I-CARRY | standard | a part seated on a rotor that the joint does not carry | **PORTED 2026-08-15** | L | yes |
| W-CLASH | animation + mechanism | parts that sweep through each other under motion | **PORTED 2026-12-28** | L | yes, with a cost budget |
| W-DETACH | animation (geom channels) | a pair that is joined at rest and loses contact under a rebuild sweep | **PORTED 2026-12-28** | L | yes, in the review worker |

Per-code rationale, portable codes with a recipe sketch:

* **E-DROP** — `AssetIR.skips` already carries the reference's
  `EVAL_SKIPS` rows verbatim (`"{shape}:{part}: {note}"`, `compile.rs`).
  Recipe: one advisory per row, part name split from the row.
* **W-SEAT** — the reference measures the distance from the joint pivot to
  the part's world bounding box, and fires above half the box diagonal.
  Recipe: `ir.joints` supplies `kind`/`part`/`pivot`; `rest_part_worlds`
  and the realized mesh supply the box.
* **I-HIDDEN** — a box-containment pre-filter, then a `+Z` ray-parity test
  on every vertex. `review.rs` already has `solid_of` and `inside`, built
  for the W-ZFIGHT exposure test. Recipe: reuse both, unchanged.
* **I-LOOSE** — the same contact graph W-FLOAT already builds, minus the
  pairs that share an attach component. Recipe: run `UnionFind` (already
  in `review.rs`) over the attach edges `logical_relations` collects, then
  report each touching pair whose components differ.
* **I-SEAM** — recipe: for each unrelated static pair, take the per-axis
  bounding-box gaps; require exactly one separating axis; require that gap
  to sit in `[0.005, 0.065] × face_scale`; require at least 0.35 overlap
  on the other two axes; drop pairs comparable on both perpendicular axes
  (`asym_frac` 0.7). Every input is a world bounding box, which is
  triangulation-invariant, so the port reproduces the verdict exactly.
* **W-FINISH-EMPTY** — `finish.rs` already resolves each finish to a
  triangle index set and already has the empty-match branch
  (`if idxs.is_empty()`). Recipe: emit the advisory there. One caveat
  decides correctness: the Rust selector layer REFUSES three cases the
  reference paints (a flush decal, a `tubular` selector, a pre-join array
  cycle). On a refused part the port must report "no answer" through
  `Review::part_errors`, never an empty match, or a refusal reads as an
  authoring defect.
* **W-FINISH-AMBIGUOUS** — needs `_face_components`: the count of disjoint
  components in the selected face set. Recipe: weld by position at
  `WELD_REL`, then union-find over shared edges of the selected triangles
  — the machinery `islands_of` already holds, restricted to the selection.
* **W-DECAL-DIST-CYL** — the predicate itself is trivial: more than one
  mark and a wall axis on the decal record. But the code is a CAPABILITY
  notice, not a geometric finding — it states that the Blender bake cannot
  do this shape. The Rust path refuses ALL flush decals today, a strictly
  wider refusal. Port it AFTER the Rust decal bake exists, or the same
  code fires for a different reason than the reference's, which is worse
  than not firing.
* **W-OVERLAP** — recipe: BVH overlap as the candidate filter, then the
  reference's `_probe_depth` — for each surface probe of A mapped into B's
  frame, the nearest-surface offset's component ALONG the face normal, and
  the depth is the maximum over both directions. Two new pieces: the
  deterministic ~220-point surface probe set, and a nearest-point query
  returning the location and the face normal. `review.rs`'s `Bvh` has a
  boolean `near` and a ray hit only, so the nearest query is the one real
  addition.
* **I-CARRY** — the heaviest, and the only code needing new computational
  geometry. Four of its five exemptions are already reachable: the
  zero-DOF box (the part's own basis instead of its rigged world),
  `_hinge_chain` (`ir.joints`), `_line_hits_box`, and `_axisymmetric` —
  the last one rotates sampled vertices by two generic angles and asks
  whether they land within `tol_frac · R` of the surface, which is exactly
  the boolean `Bvh::near` already there. The fifth, `_lies_inside`, needs
  a 3D CONVEX HULL of the candidate (`bmesh.ops.convex_hull` in the
  reference) plus the ray-parity point test. A quickhull is a few hundred
  lines of pure geometry with no Blender dependency. Port this FIRST of
  the standard-tier debts: it is the default rung's largest hole.
* **W-CLASH** — W-OVERLAP's probe-depth measure, repeated over posed
  relative transforms. `rigmath::part_worlds` supplies the poses and
  `anim::channel_tracks` supplies the declared animation path; for the
  mechanism tier, `channel_tracks` ALREADY re-assembles at each driver
  value, which is the operation the reachable DOF box needs, and
  `JointNode` carries `domain` and `drivers`. The remaining work is the
  low-discrepancy sampling of the DOF box, the two penetration thresholds
  (the game allowance versus surface tolerance), and the rest-pose
  exclusion that hands overlapping pairs to W-OVERLAP. Cost is
  `pairs × poses × probes`; the mechanism rung is the review's most
  expensive and needs a stated budget before it ships in a tab.
* **W-DETACH** — the only code that REBUILDS the mesh per sample, because
  it grades a geometry channel. `aitna-core` can compile at a parameter
  binding, which is the same thing `channel_tracks` does for a coupled
  driver, so the rebuild is available. The contact test is the pair
  contact the port already has. Note that the reference does NOT call this
  from `geo_review`; `render.py` calls it on the geometry-rebuild render
  path, so the port must decide its own entry point. In the browser it
  belongs behind an explicit request, not a keystroke-driven recompile.

**Where a verdict is uncertain, and the experiment that decides it.** No
code's PORTABILITY is uncertain. Two numeric agreements are:

* W-FINISH-AMBIGUOUS counts components over Blender POLYGONS; the port
  counts them over welded triangles. The two agree when the weld is right
  and diverge when it is not. Experiment: add a per-region component-count
  column to `grammar_freeze/geo_review_equiv.py` and compare the counts
  across the corpus, rather than comparing only the advisory sets.
  **RUN 2026-08-15. The weld was not the variable.** The counts diverged on
  the only asset that carried this code, and the cause was a ZERO-AREA
  polygon with a unit normal in the REFERENCE. Alex ruled: fix the
  reference. See "The two finish codes SHIPPED" below and DECISIONS.
* W-OVERLAP and W-CLASH report a DEPTH, and the reference builds its probe
  set from area-weighted polygons while the port has triangles. The pair
  SET should agree; the depth number will not agree to the last digit.
  Experiment: grade the pair set as the verdict and log the depth in the
  differential's envelope, the same way the island count is logged today.

**CORRECTION 2026-12-28: the browser ran NO `B-*` rule before this date.** The
audit above says that the portable codes "stay fully functional client-side". The
wasm crate never called `review::review`, so a static page showed the realizer's
own notes and nothing said that no review ran. The `review_module` export and the
review worker close this, and all three tiers of the selector work on a static
page. A rule that the core did not complete is in the `not_run` field and on
`pill-review`.

**Suggested order, cheapest first, standard tier first**: ~~E-DROP, W-SEAT,
I-LOOSE, I-SEAM, I-HIDDEN~~ (**DONE 2026-08-15**) → ~~W-FINISH-EMPTY and
W-FINISH-AMBIGUOUS~~ (**DONE 2026-08-15**) →
~~W-OVERLAP (which mints the nearest-with-normal query)~~
(**DONE 2026-08-15**) → ~~I-CARRY (which
mints the hull)~~ (**DONE 2026-08-15**) → ~~W-CLASH~~ → ~~W-DETACH~~ → ~~W-DECAL-DIST-CYL~~ (**DONE 2026-12-28**).
W-DECAL-DIST-CYL waits on the Rust decal bake. The coordinator sequences this; nothing here is filed in
TODO or DECISIONS yet.

**The five S-size codes SHIPPED 2026-08-15** in `rust/aitna-core/src/review.rs`,
at the reference's own tiers: E-DROP and W-SEAT at every tier (W-SEAT reading
the reference's standard-rung joint filter — animated hinges only below the
animation rung), I-LOOSE, I-SEAM and I-HIDDEN at `animation` and above. The
triage's estimates held: no code needed a new algorithm, and the only new
machinery is the attach-COMPONENT map (a union-find over the edges
`logical_relations` already collected) and the reference's `_world_bbox`, which
is the box of the transformed LOCAL bound box rather than the tight world AABB
(RESEARCH.md carries that finding).

`grammar_freeze/geo_review_equiv.py` now grades W-SEAT and E-DROP over the whole
corpus: 281 pass, 0 fail, 0 new pinned divergences — the port reproduces all
three reference W-SEAT rows and all three E-DROP rows exactly. E-DROP is graded
through the golden's `eval_skips` column, because the reference emits that code
from `ide_worker.py` rather than from `geo_review`.

**The two finish codes SHIPPED 2026-08-15** in `review.rs::finish_advisories`,
at the reference's own rung — `render.py::geo_review` replays the
`FINISH_MISS` list at EVERY tier, so both codes run from `standard` up. The
port replays `apply_finishes`'s side/region arm on the LOCAL mesh, because the
reference resolves every finish before the rig poses anything;
`realize_parts` now keeps a local copy, and only for an asset whose manifest
carries a side or region target.

Three of the triage's predictions held and one did not:

* The empty-match branch is where the triage said, and `W-FINISH-EMPTY` needed
  no geometry beyond the resolver. The advisory is per FINISH, not per part —
  `painted` sums over every object the finish owns.
* A REFUSAL is reported through the new `Review::finish_errors`, never as an
  empty match. The refusal set is narrower than the triage guessed: a flush
  DECAL needs no refusal, because the reference's own predicate reads the
  manifest (`marks`, `axis`) and the resolved face count, both of which the port
  has. `dist_mark_probe` proves it — the port reproduces the reference's
  `W-FINISH-EMPTY` on the distributed-decal-on-a-wall case exactly. The live
  refusals are a `tubular` selector, a relief-sugar target the wire cannot
  narrow, and a pre-join array cycle.
* `finish_errors` excuses ONLY the two finish codes on that asset, not the whole
  asset. `part_errors` skips an asset entirely, and that is right for a part the
  realizer could not build; a finish the resolver declines leaves every geometry
  code perfectly gradable, because none of them reads a finish.
* The component count did NOT agree, and the count column is what showed it.
  See the ruling below.

One rename rides on this code and has not landed yet: DECISIONS ratifies
`W-SELECT-EMPTY` as `W-FINISH-EMPTY`'s name, covering geometry selectors as well.
The port emits the CURRENT reference's spelling, because the differential grades
against goldens baked from it. Whoever lands the rename renames both sides in one
commit, plus `PORTED_CODES` in the harness.

**The component-count experiment, and the one thing it found.** The reference
now records `components` on its `W-FINISH-AMBIGUOUS` advisory
(`render.py::apply_finishes`, evidence only), `tools/dump_review.py` carries it
into the golden, and `geo_review_equiv` compares the counts per region
(`component_diff`) instead of comparing only the advisory sets. The committed
goldens predate the column, so a re-bake is what turns the comparison on;
`component_ungraded` counts the rows waiting for it.

The finding: the reference's `W-FINISH-AMBIGUOUS` evidence in this corpus was
ONE asset, `solar_concentrator`, and all 36 of its rows rested on ZERO-AREA
geometry. Its reflector is `cube |> bevel(0.018)` on a plate 0.035 thick, and
the reference's bevel leaves 8 degenerate quads at the plate's mid plane.
Blender gives a zero-area polygon the default unit normal `(0, 0, 1)`, so
`_polys_on_plane` accepted the ghosts alongside the real top face — they share no
vertex, so the count was 2. The port's `select::on_plane` refuses a triangle whose
cross product is shorter than 1e-9 and answers 1. The two realizers agree on the
solid: both build 44 triangles, and the 16 the port drops are those same 8 quads.
RESEARCH.md carries the measurement.

**RULED 2026-08-15 (Alex): FIX THE REFERENCE, no pin.** The advisory claimed the
author had written an ambiguous selector, and the author had not — the ambiguity
was bevel garbage. `render.py::_polys_on_plane` now guards on `_has_normal`, one
predicate both kernels compute the same way: a face takes part in a plane
selection when `‖(b − a) × (c − a)‖ = 2·A > 1e-9`. DECISIONS holds the record
("A zero-area polygon is invisible to plane selection") and the reasoning for
`1e-9` over exact zero. The asset stays as authored: `bevel(0.018)` on a 0.035
plate is legal, and only the selector rule changed. The goldens were re-baked and
the baseline re-pinned in the same change.

**The corpus sweep, 2026-08-15** (`geo_review_equiv --verbose`, 292 assets,
graded codes now the 8 above):

| count | value | against the 2026-08-15 baseline |
|---|---|---|
| pass | 280 | 281 — `solar_concentrator` moved to `fail` |
| fail | 1 | 0 — the 36 zero-area rows above, one asset |
| known / known_asset | 31 / 13 | unchanged |
| skip / ref_fail / no_golden | 0 / 0 / 0 | unchanged |
| island_diff | 17 | unchanged |
| stale_known | 0 | unchanged |
| finish_excused | 3 | new column |
| component_diff | 0 | new column |
| component_ungraded | 36 | new column — the goldens predate it |

`W-FINISH-EMPTY` agrees on the whole corpus: the reference's one row
(`dist_mark_probe`, the distributed-decal-on-a-wall case) is reproduced exactly,
and no asset carries a spurious one. The three excused assets are exactly the
refusals the triage predicted — `gear_spinner_beacon` (a pre-join array cycle),
`halo_ring` and `region_finish_probe` (a `tubular` selector). The relief-sugar
refusal fires on no corpus asset.

`--gate` refuses this run, correctly and for the stated reason: the graded code
set moved, so the baseline needs a deliberate re-pin. That re-pin belongs in the
same commit as the `W-FINISH-AMBIGUOUS` ruling, not before it.

**ROUND 3 SHIPPED 2026-08-15: W-OVERLAP, and the animation rung is baked.**

The port is `review.rs::overlap_pairs` + `probe_depth` + `overlap_advisory`, at
the reference's own rung (`animation` and above) and with its message bytes. It
mints the one new query the triage named: `Bvh::nearest`, the nearest surface
point with the winding normal of the triangle that carries it — the boolean
`Bvh::near` widened into a measurement, standalone, and what W-CLASH will reuse.
The predicate is the reference's: BVH surface overlap as the candidate filter,
then for each surface probe the component ALONG the face normal of the offset to
the nearest surface, maximized over both directions, against
`eps = max(1e-6, 5e-4 · min(local diagonal))`.

The differential now has a SECOND golden tree, `aitna/golden/geo_review_animation/`
(298 assets, baked through the same `tools/dump_review.py`), with its own index
and its own baseline path. `--tier animation` re-points those four constants;
every existing path — bake, `--changed`, `--seed-cache`, `--gate` — works
unchanged. A second tree beat one merged record because the bake, the index, the
input-hash cache and the ratchet are per-record already, and because the
`standard` tree keeps grading the standard rung's OWN verdicts (`W-SEAT` asks
only the animated hinges there, so the two rungs are different questions).
`W-OVERLAP`'s advisory names a UNION of parts and claims a set of PAIRS, so both
sides now carry the pair set as evidence (`pairs` in the golden,
`overlap_pairs` in the Rust envelope) and the harness grades ONE ROW PER PAIR.
The depth is logged, not graded (`overlap_depth_logged`, plus the ratio band):
over the 748 pairs both sides report, the median ratio is 1.000.

**The animation rung's first grading (292 assets, 12 graded codes): 257 pass, 6
known-asset, 31 FAIL. NOTHING IS PINNED.** The first sweep read 256/32; class 5
below was a PORT defect, and fixing it closed 4 of its 5 rows and moved nothing
else (the standard rung stayed exactly on its baseline, 281 pass / 0 fail). The
remaining fails are four divergence classes, and every one of them is a defect
in a rule or an implementation, not a tolerance:

1. **`W-OVERLAP`'s verdict rides a 220-point SUBSAMPLE (34 EXTRA rows, and part
   of the 40 MISSING).** `_surface_probes` DECIMATES the vertex list
   (`pts[::step]`) once a mesh carries 220 vertices, so the pair set depends on
   the mesh's vertex order. PROVEN on `carousel_lamp`: the reference reports 8
   pairs at `sub=220` and 12 at `sub=20000`, and the four extra ones are exactly
   the housing-to-housing pairs the port reports. Where both sides probe one
   pair, the depths agree (0.053573650627425355 port against
   0.05357367359101772 reference). RESEARCH carries the measurement. The port
   cannot reproduce this pair set by construction; the RULE needs a ruling.
2. **The candidate filter at a tangency (part of the MISSING rows).** Blender's
   `BVHTree.overlap` counts a touching or coplanar triangle pair as an overlap;
   `review.rs::tri_tri_intersect` answers `false` for a pair coplanar within f64
   resolution, which is the same exact test `W-FLOAT`'s `tangency` pin already
   records. Measured on `tuned_silo` (`body`+`end_cap`: the port computes the
   depth 0.15608 and the reference 0.15608, and the port suppresses the pair
   because it finds no crossing) and on `carousel_lamp`'s bulb-in-housing.
3. **A phantom depth at a rim (the rest of the MISSING rows).** On
   `hazard_pad_tile` the port measures depth EXACTLY 0 for `floor_plate` against
   each `stripe_*` — a stripe laid flush on the plate's top plane, overhanging
   its bevel — and the reference measures 0.104, which is the plate's own
   thickness. `_probe_depth` reads the nearest face's normal, and for a point
   beyond the rim the nearest face is not the face above it. Same shape:
   `gondola_line` (0.0777 against 0), `conveyor_straight`'s two rollers (0.0026
   against 3.6e-17), `pile_driver`. Flush contact is depth 0 by the rule's own
   words, so the reference's positive number is the anomaly.
4. **`geo_review` sees DIRECT joints only (9 EXTRA `W-SEAT`, 8 MISSING
   `I-SEAM`).** `E.eval_joints` says it in its own docstring: an instanced
   sub-shape's joints ride the `Group{rig}` value and are harvested elsewhere.
   The port reads `AssetIR.joints`, which carries every joint at any depth. The
   port therefore ASKS `W-SEAT` where the reference never asks (`chain_probe`,
   `chain_tentacle`, `mirror_scan_rig`, `frigate`, `mining_crawler`) and EXEMPTS
   `I-SEAM` where the reference grades (`hexapod`'s thighs). `I-CARRY` reads the
   same list, so it inherits the question before it is written.
5. **One PORT defect — FIXED 2026-08-15, 4 of its 5 `I-LOOSE` rows closed.** An
   attach on a GROUP leaves only per-part rows in the IR
   (`attach middle to:base.top` gives every part of `middle` the host `base`),
   and the reference's assembly graph keeps the GROUP row as well, which is what
   connects the parts into one component. `review.rs::group_attaches` recovers
   it from the signature the flattening leaves: every part under one namespace
   prefix carrying the SAME host. Two rejected repairs are recorded in RESEARCH,
   both caught by the corpus — expanding the host to its parts costs two true
   `W-FLOAT` rows at the standard rung, and gating on "the host names no part"
   misses `orbital_dock`, whose groups attach to a part. The fifth row,
   `cargo_crane`'s `boom`+`trolley`, is NOT this class: the reference's
   `part_touch` does not join those two parts at all, so it belongs with the
   tangency class above.

`I-HIDDEN`'s 5 MISSING / 3 EXTRA rows sit inside classes 2 and 3: the
`conveyor_curved` rows are the existing `realizer` divergence (the port builds
cleats the reference builds empty), and the `carousel_lamp` rows are the same
bulb-in-housing tangency as class 2, read from the other side.

**No baseline is written for the animation tree, and the rung is deliberately
NOT wired into the Rust gate yet.** A baseline recording `fail 32` would pin
five open questions. The standard tree keeps its own baseline and stays green.

**What the differential CANNOT grade, and what a bake would need.** *(This
section states the position round 1 left, and the bake above answers it.)*
I-LOOSE,
I-SEAM and I-HIDDEN run at the `animation` rung and the committed goldens are
baked at `standard`, so no golden row exists to compare against. The harness
lists them in `UNGRADED_CODES` with that reason rather than counting an empty
golden set as agreement. To grade them, a bake must produce a SECOND golden tree
at the `animation` tier (`TIER = "animation"` with its own `GOLDEN_DIR`), or one
record per asset that carries every tier's advisories. Both need Blender and a
whole-corpus sweep. The port's own numbers at that rung, for whoever bakes it:
over 292 corpus assets it emits 710 I-LOOSE (126 assets), 46 I-HIDDEN (20
assets) and 13 I-SEAM (6 assets).

**ROUND 3, THE FOUR RULINGS — LANDED 2026-08-15. The reference moves on all
four; nothing is pinned for them.** Alex ruled each of the four open animation
divergence classes a defect in the REFERENCE rule, with the port as the
measured-correct side. DECISIONS.md carries one entry per fix; RESEARCH.md marks
each measurement FIXED.

1. **The probe set is a function of the surface** (class 1). Neither kernel
   decimates the vertex list. `render.py::_surface_probes` and
   `review.rs::surface_probes` keep every vertex and top up only when the
   vertices fall short of the budget.
2. **A probe measures penetration only from INSIDE the other solid** (class 3).
   `_probe_depth` / `probe_depth` gate each probe on the ray parity walk both
   kernels already carry, and `overlap_pairs` measures in WORLD space on both
   sides so the parity ray is the same ray. `hazard_pad_tile`'s four phantom
   pairs go to zero.
3. **The review grades the FULL joint set** (class 4). `geo_review` reads
   `_full_assembly_graph(...).assembly_joints` — the list `AssetIR.joints`
   publishes and the port reads — instead of `eval_joints`' direct set.
4. **The hull answers a halfspace test** (the `_in_hull` class, which gates
   `I-CARRY`). `realize.py::_hull_planes` + `_in_hull` are
   `hull.rs::Hull::contains`, predicate for predicate.

**Both golden trees were re-baked whole-corpus.** The `standard` tree did not
move at all (`new 0 changed 0`): the standard rung filters the joint list to the
ANIMATED channels before `W-SEAT` and `I-CARRY` read it, `W-OVERLAP` does not run
there, and no corpus part is thin enough to reach the hull defect. `--gate`
answers `GATE: on baseline` unchanged (281 pass, 0 fail), so no re-pin is due.
The `animation` tree moved 116 assets, and every moved row traces to one of the
four fixes:

| moved | rows | fix |
|---|---|---|
| `W-SEAT` added | 9 (`chain_probe` 3, `chain_tentacle` 2, `frigate` 1, `mining_crawler` 1, `mirror_scan_rig` 2) | 3 |
| `I-SEAM` removed | 8 (`hexapod` 4, `conveyor_tee` 2, `conveyor_straight` 1, `spaceship_patrol` 1) | 3 |
| `I-CARRY` added | 3 (`kneeling_walker` 2 on `legs::N__knee`, `spaceship_patrol` 1 on `gun::traverse`) | 3 |
| `W-OVERLAP` pairs removed | 14 (`hazard_pad_tile` 4, `sensor_dome` 2, `conveyor_curved` 2, `banked_racetrack` 1, `tuned_silo` 1, `dive_helmet` 1, `alternating_cog_ring` 1, `inner_rib_pipe` 1, `ornithopter_drone` 1) | 2 |
| `W-OVERLAP` pairs added | 7 (`draped_cable` 6, `facing_probe` 1) | 1 |
| `W-CLASH` removed | 3 (`mirror_scan_rig` 2, `mining_crawler` 1) | 2 |
| `W-CLASH` added | 1 (`hangar_lamp`) | 1 |

**THE ANIMATION BASELINE IS STILL NOT WRITTEN, and the reason changed.** The
grading went 31 FAIL to 20 FAIL: `W-SEAT` and `I-SEAM` are now clean corpus-wide,
and `W-OVERLAP` fell from 74 divergent rows to 54. But the survivors are THREE
classes, and only one of them is `tangency` — see RESEARCH.md, "What SURVIVES on
the animation rung after the four fixes". The other two are a RULE gap in the
reference (the candidate filter misses full containment: `softened_console`
measures depth 0.0278 with `BVHTree.overlap` answering false) and a resolution
limit of the probe measure (a shallow corner clip reads depth EXACTLY 0 on the
side whose probes miss it: `pile_driver`, `harbor_crane`, `truss_probe`). Pinning
those under `tangency` would file two open questions under a reason that does not
describe them, so nothing is pinned and the rung stays out of the gate.

**ROUND 4 SHIPPED 2026-08-15: I-CARRY, and the standard rung is complete.**

The port is `review.rs::carry_advisories`, at the reference's own rung
(`standard` and above, on the reference's animated-joint filter) and with its
message bytes. It closes the triage's "heaviest code" row: the DEFAULT rung now
owes only `W-DECAL-DIST-CYL`, which waits on the Rust decal bake.

The predicate chain is the reference's, term for term. The pose it reads is the
rotor at ZERO DOF on an unbroken chain of hinges (`_hinge_chain`), and the
zero-DOF pose is exactly the port's LOCAL mesh — `realize` bakes each part's
transform into its vertices, so the part's own basis is the identity and the rig
reaches it only through the joint empty. `realize_parts` therefore keeps one
local clone per joint subject, and nothing else. The five exemptions and their
constants:

| exemption | reference | port |
|---|---|---|
| the author named a host | `render.py::_explicit_hosts` | `review.rs::explicit_hosts` — `attach_parent` plus the two AF-2 "rides on" edges, WITHOUT the group edges `logical_relations` adds |
| the rig parents the candidate | `o.parent is not None` | `PartNode::owner` naming a joint the IR carries |
| the candidate SURROUNDS the rotor | `_wraps_footprint` | exact, no constant |
| the rotor turns INSIDE the candidate | `_lies_inside`, `CARRY_INSIDE_FRAC = 0.1` over a `14³` grid sample | `hull::convex_hull` of the candidate's world VERTICES + `contained_fraction` |
| a BEARING | `_line_hits_box` + `_axisymmetric` + `not _carries_a_chain` | the same three, with `AXISYM_TOL_FRAC = 0.03`, angles `(0.7, 1.9)`, a 600-vertex STRIDE sample, and the boolean `Bvh::near` at `tol_frac · R` |

The triage's estimate held on both halves it named. `_axisymmetric` needed no new
query — the existing boolean `Bvh::near` answers `find_nearest(q)[3] <= lim`
exactly. `_lies_inside` needed the hull, and `hull.rs` landed ahead of it with
the integrator notes it needed; nothing in those notes turned out wrong.

**The grading.** The `standard` tree: 281 pass, 0 fail, 31 known, 0 stale. The
four `I-CARRY` goldens — `hanging_chain` (`hanger_eye`), `gondola_line`
(`cable`), `radar_sentry` (`arm`) and `stamp_press` (`connecting_rod`) — agree
row for row, and no asset gains a row the reference does not have. The two rows
`TECH_DEBT.md` calls false positives (`gondola_line`, `hanging_chain`) reproduce
as they stand: the port grades the rule in the tree, not the rule we may want.
The BASELINE was re-pinned, for the one reason `--gate` demands it: the graded
code set grew by `I-CARRY`. Every count is unchanged.

The three thin-part hull probes agree through the real pipeline, all three
FIRING on both sides after the reference's halfspace repair: `p1_shim`,
`p4_taper` and the `p3_thick` control.

**One animation-rung row diverges, and it is a PRECISION class.**
`spaceship_patrol`'s `gun::traverse` ← `gun__base` fires in the reference and is
silent in the port. `_wraps_footprint`'s third condition, `cmn.z < tmx.z`, is an
exact strict comparison, and the seat is flush. Blender stores every vertex as
float32, so the reference quantizes BOTH boxes to `f32(-0.29)` and reads an
exact tie; the port keeps f64, and only the rotor carries the f32 value (it is a
`bevel` output the port matches to stay inside the ε mesh gate). The tie breaks
by `8.3e-9`. RESEARCH carries the measurement. Nothing is pinned — the animation
rung stays ungated while its two overlap rulings are open.

**ROUND 5 (2026-08-15): the containment clause LANDED; the animation baseline
still is not written, and the reason is measured now instead of inferred.**

*Ruling A — the candidate filter learns containment.* Both kernels now admit a
pair when the surfaces CROSS **or** when an island of one part lies inside the
other's solid, guarded by a world-AABB test and answered by the parity walk both
already carry (`render.py::overlap_pairs`, `review.rs::overlap_pairs`;
DECISIONS, "The `W-OVERLAP` candidate filter has two clauses"). The depth
measure and `eps` do not change, so a false admission costs compute and never an
advisory. The reference gained **46 pair rows across 19 assets** and lost none —
every one a part embedded in another (studs in a plate, dials in a panel, a lens
in a housing, a chip in a body). `softened_console` fires at 0.027836 and
`nested_finish_probe` `arm__rib`+`wings__1__rib` at 0.019737, on both sides.
The `standard` tree did not move (`new 0 changed 0`; `GATE: on baseline`, 281
pass / 0 fail). The animation grading went 20 FAIL to **19 FAIL**.

One correction the corpus forced on the ruling's own mechanism: the clause SCANS
an island's vertices rather than trusting its first. "No crossing, therefore
every island is wholly in or wholly out" holds only for DISJOINT surfaces, and
the pairs the clause exists to catch share faces — `console` is
`cabinet |> bevel(...)`. A vertex on the other's surface has no defined parity;
measured, `cabinet`'s deciding vertex is index 6 of 8.

*Ruling B — NOT executed.* The rung's survivors were instrumented on BOTH sides
for the first time (a temporary per-pair trace of the port's `crossing`,
`contained`, `depth` and `eps`), and the split ruling B assumed is not the split
the corpus has:

| class | ruling B expected | measured |
|---|---|---|
| `tangency` (the filters disagree) | `orbital_dock` boom+collar, `carousel_lamp` bulb+housing, `cargo_crane`'s contact row, the `I-HIDDEN` residue | **0 `W-OVERLAP` rows.** Both filters agree on all 43. It keeps `carousel_lamp`'s 2 `I-HIDDEN` rows (one vertex 8.33e-09 from the host's surface) and `cargo_crane`'s 1 `I-LOOSE` row |
| probe resolution | a shallow CORNER clip: `pile_driver` rungs, `harbor_crane` ties, `truss_probe` | **all 43**, both directions, to 0.0867 deep (`orbital_dock` 0.086693 vs 0.000000; `gondola_line` 0.077725 vs 0.000000; `mining_crawler` 0.076109 vs 0.000000). Not a corner effect |
| `f64-exactness` | `spaceship_patrol`'s `I-CARRY` | holds, 1 row |
| — | — | `realizer` takes 6 rows (`conveyor_curved`, whose cleats the reference builds empty) and 3 (`tower_crane`, on the `yellow_super` mesh divergence `mesh_equiv` already pins) — 9 in all |
| — | — | **a fourth mechanism, unnamed**: `cooling_towers`'s 2 `I-HIDDEN` rows. The lens is 0.0495 inside the housing at every vertex; the port's `+Z` parity ray grazes the UV sphere's seam (`y = -1.3e-17`) and miscounts |

Pinning that state would file a fourth mechanism under a name that does not
describe it, so **nothing is pinned**. RESEARCH carries the full table ("Every
surviving `W-OVERLAP` row is ONE class"), and the superseded three-class entry
now says which of its calls were guesses.

*The gate is wired ahead of the baseline.* `geo_review_equiv_gate.rs` now runs
`gate_at("standard")` and `gate_at("animation")`, one test each, and the
animation test SKIPS on the missing baseline exactly as the harness's
`no baseline` path intends. `geo_review_equiv.py` also gives each rung its OWN
pin table (`_KNOWN_AT`): an animation-only pin listed once for both rungs would
be a STALE pin at `standard`, where the four animation codes have no golden row,
and a stale pin reddens the gate.

## Part B — the client-side agent loop

**IMPLEMENTED 2026-08-15**, with Part C connectors 1 and 2 and Part C
item 4. See "Part B — what shipped" below.

A plain tool-use loop in the browser. The tool schema is the IDE's
existing Rust endpoint surface: compile, realize, pose, `outline`,
`probe`, the rewrites, checker-gated structured edits. The checker and
the lint advisories are the grading signal — the loop is the same
write → check → advisory-names-the-line → edit → re-check cycle the
eval rounds run, in the visitor's tab. The bundled cheatsheet is the
system-prompt substrate (it already ships in the bundle).

Guardrails: a per-turn token ceiling, a visible running spend estimate,
a hard stop the user sets. The loop must be interruptible at every tool
boundary.

### Part B — what shipped

New tree under `ide/src/agent/`, one module per concern. Everything
except `panel.js` is PURE — no DOM, no `fetch` — which is what lets
`ide/test/unit/agent-tools.test.mjs` and `agent-loop.test.mjs` grade the
schema, the dispatch and both wire shapes without a browser or a paid
call.

| file | holds |
|---|---|
| `tools.js` | the 12-tool schema, the OpenAI conversion, the result compaction, the dispatch table |
| `providers.js` | the wire adapters — Anthropic Messages, OpenAI chat-completions, and OpenRouter on the second |
| `openrouter.js` | the OpenRouter sign-in: PKCE, the addresses, the key exchange (Part C) |
| `loop.js` | the agentic loop, the guardrails, the spend estimate |
| `prompt.js` | the system prompt, in readable prose (Part D) |
| `settings.js` | the store of the connections, and the opt-in that gates writing a key |
| `broker.js` | the one module that holds the keys and sends a request with one (Part C, item 2c) |
| `connections.js` | the list, the wizard and the model picker put together (Part C, item 2c) |
| `webmcp.js` | the dormant second registration (Part C item 4) |
| `panel.js` | the chat tab: transcript, tool rows, interrupt |

`main.js` contributes ONE thing: `agentHost`, the object that routes each
tool onto the wasm worker call the IDE's own UI already makes. The agent
gets the same endpoints the visitor does, never a privileged one.

**The tool list, as the model sees it:** `get_source`, `set_source`,
`edit_source`, `check`, `realize`, `outline`, `probe`, `list_rewrites`,
`apply_rewrite`, `pose_state`, `set_pose`, `screenshot`.

**The grading loop is enforced in the schema, not the prompt.**
`edit_source`, `apply_rewrite` and `set_source` each run `check` and
return the diagnostics in their own tool result, so the model cannot
stack an edit on an error without having read the advisory first.

**Nothing raw reaches the conversation.** `realize` answers with a part
list, each part's rest-pose world bounding box rounded to 4 decimals, and
the B-* advisories — never a triangle. Diagnostics cap at 40 rows, parts
at 60, with a row that states the remainder.

**Guardrail defaults:** 25 tool calls per turn, 30 model round trips per
turn, a $1.00 cumulative hard stop. `max_tokens` per response is 16000
for Anthropic and OpenRouter, and 8192 for an OpenAI-compatible server. The
first and last are visitor-settable in the panel. The running spend
estimate reads the provider's own `usage` fields against the model's
list price. The interrupt button aborts the `fetch` through an
`AbortController` AND stops at the next tool boundary, leaving a legal
conversation the next turn resumes from.

**Credentials (Part C, Part D).** One `localStorage` key,
`aitna-ide-agent`. The API key is written only when the visitor ticks
"Remember the key in this browser" for that connection; unticking it
rewrites the record WITHOUT the key rather than merely hiding it. No key
touches a share link or an export — the share payload is built from the
design alone. With no credential the panel says how to connect and the
rest of the IDE is unaffected.

**Connector 1, Anthropic direct.** `POST api.anthropic.com/v1/messages`
with the `anthropic-dangerous-direct-browser-access: true` opt-in the
browser origin requires. Models: `claude-sonnet-5-6` (default),
`claude-opus-5-6`, `claude-haiku-5-5`. A settings record with an older
id gets the listed model of the same family. The assistant turn goes
back VERBATIM, and one conversation keeps ONE system prompt: the current
models refuse a history that changed before a thinking block. A later
change of the open design goes into the next user message. A change of
the connector starts a new conversation.

**Stop reasons.** A refusal runs no tool call, and the refused answer
does not enter the history. A response that `max_tokens` cut off runs no
tool call, and each call gets an error result. The panel names each stop
reason to the visitor.

**Connector 2, OpenAI-compatible.** (The hosted editor reaches only the
hosts of Part D.) Base URL plus an OPTIONAL key, so a
localhost Ollama or LM Studio drives the IDE with no credential at all.
Model name is free text. One wire difference is load-bearing: a
chat-completions `tool` message carries text only, so the screenshot
follows as its own `image_url` user turn.

**Still open on this thread:** Part C item 3, the Codex OAuth spike (the
browser-origin CORS question is untested); and the Connectors-Directory
relay, which stays deferred behind launch. Neither blocks Part B.

Design calls the plan left open, made here:

* **Twelve tools, not one per wasm export.** `instance_records`,
  `synthesize` and `tracks` are UI affordances that need a 3D pick or a
  cursor; a model has neither. They are omitted rather than exposed as
  tools the model would call blind.
* **The screenshot is a tool, not an automatic attachment.** An image
  costs far more context than a diagnostic, so the model asks for one
  when the form itself is the question.
* **`realize` reads the mounted mesh, not a fresh build.** The GLB's
  vertex data is world-baked at dof 0, so a geometry bounding box IS the
  rest-pose world box — the summary is free.
* **A refusal is a tool result, never a throw.** A checker-gated edit
  that the checker rejects comes back as `{ok:false, error}` for the
  model to read and act on. That IS the grading signal; an exception
  would end the turn instead.
* **Assistant text renders through a small markdown-lite writer that
  builds nodes**, not through `marked`. The docs panel may hand `marked`
  a bundled spec file, because that file shipped with the build; a
  model's answer did not.

## Part C — the credential connector

**Connectors 1 and 2 SHIPPED 2026-08-15 with Part B; item 4 ships
dormant. Item 3 (Codex OAuth) is unstarted — the spike still owes the
browser-origin CORS answer.**

Two connector kinds, both keys-in-browser-storage-only, never sent
anywhere except the provider:

1. **Anthropic direct.** The API permits browser-origin calls behind an
   explicit opt-in header (`anthropic-dangerous-direct-browser-access`).
   The user pastes an API key.
2. **OpenAI-compatible base URL + key.** One connector covers OpenAI
   and LOCAL models — Ollama and LM Studio expose
   OpenAI-compatible endpoints on localhost, so a local model drives the
   IDE with no credential at all.

2b. **OpenRouter with a sign-in — BUILT 2026-12-29.** A **Connect
   OpenRouter** button runs OAuth with PKCE (S256), with no server of
   ours. The page keeps a new verifier and a new state for each attempt
   in `sessionStorage`. It deletes them on return. It removes the code
   from the address bar before other code runs. The callback address
   holds the state and no fragment, so a shared design does not go to
   OpenRouter. A record in `sessionStorage` opens the same design after
   the return. The form asks for a spending limit on the key (`limit`).
   The key follows the storage rule of Part D. A visitor can also paste a
   key. The model field is free text with suggestions. The spend estimate
   reads `usage.cost`, which OpenRouter states for each request.

   Not tested against the real service. The build environment could not
   reach `openrouter.ai`. Search results of its documentation give the
   `/auth` parameters, `state`, `limit`, `key_label`, the exchange body
   and the `https`-or-`localhost` callback rule. No source states that the
   exchange endpoint answers a browser origin. The documentation shows a
   browser `fetch` to it. If it refuses, the page says so, and the visitor
   pastes a key. The OpenRouter documentation advises against a key in
   browser storage. The opt-in of Part D is off by default.

   **The button is gone since 2027-01-01** (item 2c). The code, its
   tests and the keys that came from it stay.

2c. **AI connections — BUILT 2027-01-01.** API keys only. The form of one
   credential became a list of connections, a wizard of four steps
   (provider, key, model, name), and a model picker at the top of the
   chat. Fourteen providers stand in one table (`catalog.js`) with the
   source of each fact, and "another server" covers the rest on
   localhost. `models.js` tests a key with the live list of models and
   hides what cannot chat or takes no tools, from stated data or from a
   small name filter. `broker.js` holds the keys behind a small
   interface (list, models, send, cancel), so that they can move to a
   page on an origin of its own later. The old record becomes one connection. The opt-in
   to store a key is for each connection. NVIDIA refuses web pages. A
   host can offer a pass-through on its own origin (`via.js`; the README
   of the editor has the contract). With none, the wizard shows two
   other ways.

   Not tested against a real provider, and no test calls one. The build
   machine could not reach most provider sites, so the table marks what
   has no official source. That each cloud provider accepts a browser
   origin needs one check with a real key for each row.

3. **ChatGPT subscription (Codex OAuth) — VIABLE, spike required.**
   OpenAI's position since 2026-04 is explicit: "We want people to be
   able to use Codex, and their ChatGPT subscription, wherever they
   like." Third-party tools run the Codex device-auth flow and draw on
   the user's plan quota. The open question for THIS design is
   browser-origin completion: device auth polls a token endpoint, and a
   static page can finish it only if those endpoints permit CORS. Spike
   it; if CORS refuses, ship the copy-paste device-code step rather
   than a relay (a relay bends the no-infra rule).

4. **WebMCP (`navigator.modelContext`) — ADOPT EARLY, DORMANT.** The
   W3C proposal lets the PAGE declare callable tools to an agent that
   runs in the visitor's browser — the visitor brings their whole
   agent, subscription included, and the IDE needs no credential at
   all. Status 2026-08: Chrome origin trial only, and NO mainstream
   agent client calls `modelContext` tools yet (May 2026 audit). So it
   cannot be the launch path — but Part B already defines the IDE's
   tool schema, and WebMCP is a second registration of the SAME schema
   behind feature detection. Ship it dormant; when an agent client
   lights up, the IDE is the demo the standard was invented for.

**Deferred, shape RATIFIED (2026-08-14) — the Anthropic Connectors
Directory as a DUMB-PIPE RELAY.** A directory listing is a hosted
remote MCP server (works across claude.ai / Desktop / Code, gets
usage-ranked in-chat suggestions). The hosted part is a ROUTER, not a
service: the IDE session opens an outbound WebSocket and registers
under the design's unique identifier; the relay's MCP tools forward
each call down the socket; the BROWSER executes it (wasm
compile/check/edit, canvas capture for renders) and the result routes
back. The server compiles nothing, renders nothing, stores nothing —
it moves text and images. Per-session routing of this shape is the
Worker + Durable Object sweet spot, near-zero cost until usage is
real.

Design pins: the tool schema is the SAME Part B schema (third
transport, after the in-page loop and WebMCP). The identifier doubles
as the pairing key now (short-lived, single-use, unguessable, shown in
the IDE and pasted into claude.ai) and the account-backed handle when
cloud save exists; OAuth arrives with accounts. The IDE shows a
visible "agent connected" indicator while paired. Constraint: the pipe
is live only while the tab is open — "drive my IDE" works, "work while
I am away" waits for the cloud-save era. The parity checklist's canvas
screenshot (gap 3) is the same capability the relay's render tool
reads. Sequenced AFTER launch; submission requires a Team/Enterprise
org.

**Recorded so it is not re-litigated:** the providers SPLIT on
subscription access in 2026. OpenAI sanctions third-party use of a
ChatGPT plan through the Codex flow (connector 3). Anthropic cut off
third-party use of Claude Code OAuth tokens, so a claude.ai
subscription has no sanctioned path — Anthropic access is API key only
(connector 1) until that changes.

## Part D — launch hygiene

**The page policy — BUILT 2026-12-29.** `ide/public/_headers` sends a
`Content-Security-Policy`, `Referrer-Policy: no-referrer` and
`X-Content-Type-Options: nosniff`. That file is the one source:
`vite preview` reads it, and a browser test runs the editor under it.
`script-src` is `'self' 'wasm-unsafe-eval'`. `style-src` also has
`'unsafe-inline'`, because CodeMirror adds a `<style>` element and a
static host cannot give it a nonce. `connect-src` names the
providers of `catalog.js` and `localhost` and `127.0.0.1` on any port. The chat panel
reads the policy of its own page, and names a base URL that the policy
refuses. The policy limits where a script can send a key. It does not
close every path: an allowed provider accepts a request from any
account. The protection against that is `script-src`, and since
2027-01-01 Trusted Types (`ide/src/trusted.js`). The workers have a
policy of their own that names no host.

- A key stays with the provider and the address that it came with. A
  change of either one clears the key.
- Keys live in browser storage behind an explicit opt-in; the page
  works fully without one (the IDE stays useful credential-free).
- The agent loop's system prompt and tool schema are part of the open
  tree like everything else.
- The shrinking-contact explainer
  ([2026-08-14-joint-seat-and-travel.md](2026-08-14-joint-seat-and-travel.md))
  and the seating-depth page are the launch demo pages; the agent loop
  is what makes their claim self-evident.

## Part E — the desktop application (outside this repository)

**Ruled 2026-12-29:** the installed desktop application is a separate project. Its shell and its
packaging are not in this repository, and no work on them starts here.

What this repository owes to it, and to any other host of the editor:

- **The editor is one static bundle** that builds and runs with no server and no shell.
- **A host can replace a service through an interface:** the storage of designs
  (`ide/src/workspace.js`), and the history of a design. The browser implementation is the default.
- **The editor detects a capability at run time.** It has no build flag for a host, and it works in
  full when the host gives nothing.
- **The formats are documented:** the source, the history file and the asset IR.

## Part F — the staged preview (preview-export / high-quality mode)

**Status: SLICE 1 SHIPPED 2026-08-18** (commit c5f175b), built from the
design review at
[attachments/2026-08-18-part-f-design-review.md](attachments/2026-08-18-part-f-design-review.md)
— the review CORRECTS this section's original draft; where they
disagree, the review is the record. Part F is NOT launch-gating (the
parity definition is rows 1, 3, 4); the launch gallery can fall back to
the shipped simple-shaded capture if needed.

The work viewport stays fast and simply shaded. The staged mode answers
"what does the ARTIFACT look like": a second `loader.parse` of the SAME
export buffer keeps `gltf.scene` + `gltf.animations`, wrapped in a root
Group rotated by `yupToZup` (the exporter is Y-up; every IDE framing
constant is Z-up — the review's F2 blocker), staged with stock
three.js: RoomEnvironment → PMREM IBL, ACES filmic, one shadow-mapped
key fitted to the model bbox, a contact-shadow ground. One renderer,
one canvas; the mode swaps scene+camera and saves/restores renderer
state; the staged scene is disposed on exit.

Honesty corrections the review forced, now shipped as stated:

- **Fidelity is a three.js claim, not a consumer claim.** The staged
  view is PINNED to the `three` profile and says so; pointer-profile
  channels (babylon/unity/godot) are unreadable by GLTFLoader (F1).
- **The GLB's clips are a measured SUBSET of the live view** (F3): 20
  of 100 animating corpus assets export no node clip (geom channels;
  material channels below a pointer profile). The staged strip states
  "N channels are not in the exported clip", wired through
  core-worker, which previously DISCARDED review.animation and the
  W-ANIM-* advisories. Note: those advisories now also reach the
  in-page agent's build summary — a deliberate widening of what the
  agent sees per build.
- **The export round-trip property was already true of the work view**
  (F9): `wasmRealize` realizes at `exportTarget` and loads through
  GLTFLoader. Part F's new content is the staging and the clip replay.
- Capture is DPR-independent at `CAPTURE_LONG_EDGE = 1280`,
  parameterized over (renderer, scene, camera); the gallery path calls
  `fitCamera` immediately before capture (F5/F6). A travel part
  differs from the work view by ~8e-4 at rest BY DESIGN (the two
  travel-rest laws; RESEARCH).
- The shipped geom-GIF defect (24 identical frames, success pill) is
  FIXED: one awaited recompile per frame, measured 24–333 ms/frame on
  the bundled examples, a 45 s budget refusal above that.

**Deferred, each with its reason (no UI stubs shipped):**
pointer-profile replay (GLTFLoader cannot read the channels);
geometry-channel motion in staged mode (needs re-realize + GLB reload
per frame — a work-view-only capability, said plainly); and the
**presentation-export tier**, one work item (ruled 2026-08-19, closes
the review's F8 OPEN):

- **Scope:** turntable orbit capture, plus **alpha (transparent
  background) export** for stills AND GIFs. They ship together
  because they share the writer work and the same "presentation
  quality" bar. The GIF case is a named motivation: an author must
  not have to mask a background out of a finished GIF by hand.
- **The context-flag ruling:** the interactive canvas KEEPS
  `alpha:false` (`ide/src/main.js:2162`). Alpha capture creates a
  short-lived OFFSCREEN `alpha:true` renderer for the capture frames
  only, then disposes it. Capture is already parameterized over
  (renderer, scene, camera), so the seam exists; the interactive
  path never pays the per-frame compositing cost and never re-opens
  the reviewed render path.
- **Translucent materials are live today**, not hypothetical: the
  material model ships `alpha`/`transmission` and the exporter writes
  `alphaMode: BLEND` (`rust/aitna-wasm/src/realize.rs:793`). The
  offscreen path must therefore accumulate real destination-alpha
  coverage with the premultiplied convention correct — glass over a
  transparent background is the acceptance case, validated in this
  one path only.
- **Writers:** GIF transparency is 1-bit per pixel. That is exactly
  right for background masking and wrong for partial coverage (soft
  glass edges). The in-house GIF89a writer already emits the Graphic
  Control Extension with the transparent-index byte, currently
  flagged off (`ide/src/main.js:1500`) — the binary case is a small
  change to a writer we own. Partial-coverage capture (and the
  turntable's "presentation-quality" bar) needs APNG or WebM — the
  same writer upgrade, which is why the two items are one tier.

Composes: the capture buttons pointed at this scene are the
gallery/launch render path; the soft-tissue tier later uses this mode
to judge the LBS export skin against the raymarched work view.

## Open questions

- Which models are named in the picker at launch, and what the default
  effort/turn budget is.
- Whether the agent loop ships with a curated task library ("add a
  hinge to this asset") or free-form prompt only.
- Where the parity audit draws the SHIP line for the review ladder
  (B-tier advisories in the browser need the geometry goldens story
  thought through — the ladder grades against Blender bakes the browser
  cannot run).
