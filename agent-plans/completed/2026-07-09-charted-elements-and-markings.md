# Charted Elements & Markings Plan — decals, relief, tracks, and text on surfaces

**Date:** 2026-07-09
**Status:** COMPLETE — build steps 1-4 SHIPPED (see §9 Build order below); steps 5-7 (topology/text/cone) were the remaining scope at time of writing.

This plan covers a family of author requests that all reduce to **one missing
primitive**: putting a lower-dimensional element (a curve or an area) *onto a
host surface's chart* and letting many different verbs consume it — paint it
(decal), raise/recess it (relief), slide a part along it (track), or flow light
down it (animation).

Motivating gap (r33 eval): the `marker_bollard` cold author wanted a "stamped,
bright-painted center mark" on a cap face and found no primitive for it — only
`inset` (a rectangular framed recessed panel) or hand-placed boolean cutters.
They faked it as a separate raised medallion `part`, which clutters the part
list, doesn't ride the host's chart, and can't be a flush decal or a recess.

The design imperative from the discussion: build this out of **simple composable
blocks + sugar**, NOT a pile of special-case operators (`mark`/`decal`/`engrave`/
`label`/`track` each re-specifying geometry). One element, orthogonal consumers.

Related docs: surface mounting (`spec/aitna_cheatsheet.md` §surfaces,
op-sem §3.8) is the point-placement machinery this generalizes; materials/finish
semantics (cheatsheet Materials); `agent-plans/completed/2026-07-07-face-selection-and-paint.md` (the visual
tool that will author these); `agent-plans/completed/2026-07-02-selective-edge-ops.md` (edges-as-Path / rails
/ travelling-trace — the proven precedent for "a Path is a universal handle").

---

## 0. Status & post-review corrections (v2)

A 3-lens Opus review (soundness / composability / feasibility, each verified
against `chart.py`, `vocab.py`, `realize.py`, the cheatsheet) returned a
unanimous **NEEDS-WORK**: the composable core (§1–§3, `finish` + `emboss` over a
charted Surface, `size:`/`@` sort-dispatch) is sound, but the plan oversold
maturity — it stamped the least-built piece "settled" and rested the headline
deliverable on a false premise. Corrections, applied throughout below:

1. **Cone is NOT metric-exact — it contradicts the shipped chart.** A cone
   develops to a *sector*, not a rectangle; its (θ,height) chart u-scale ∝ radius
   varies with height, and `chart.py` already sets cone `metric=False`. A naive
   arc-length rectangle shears vertical glyphs. **Fix:** v1 metric-exact tier is
   **flat + cylinder only**; cone needs a purpose-built analytic sector-
   development before it joins them (a real work item, §11).
2. **Doubly-curved placement is un-settled and a NEW realize-layer subsystem, not
   a chart reuse — and the right tool is a LOG MAP, not a global unwrap.** For a
   *decal*, the purpose-built method is a local **log map** (geodesic-polar about
   the anchor — Vector Heat Method / discrete exponential map): oriented frame +
   radius, no seams, ~conformal locally. It still needs a realized mesh
   (`chart.py` is pure-Python pre-realize), but it's lighter than a global LSCM
   solver and has a ready **MIT wasm-compilable** lib (**geometry-central**,
   Eigen-only for wasm). **`xatlas` is a whole-surface UV-atlas *packer*, NOT a
   decal parameterizer** — the earlier "unwrap=xatlas" line was a category error;
   xatlas is for channel-textures over a full curved part, the log map is for
   decals (§8, §11). **Fix:** v1 is still **developable-only** — a doubly-curved
   host is **refused with a NEW `metric=False` gate**, not chart.py's existing
   `charted=False` bail (which is for holed/boolean/group faces): a sphere/cone/
   tube *is* charted by chart.py, just `metric=False`, and point-placement on it
   isn't gated today (the existing non-metric guard fires only on `gap:`). The
   curved path is now clear and light. §11 un-marked SETTLED.
3. **A flush painted decal is NOT "region specificity."** Specificity resolves
   material *per face*; a sub-face mark is a 2-D area inside the chart and needs
   the **chart-UV + alpha-mask substrate** (FACE_SELECTION Phase 4 `uv:chart`,
   still box-projection today, unbuilt). **Fix:** v1 marks are **whole-face
   swaps** (existing `finish`) + **real-geometry `emboss` marks** (a raised disc
   = a selectable, finishable face — a strict upgrade on the r33 medallion, and
   ONE safe boolean). Flush painted decals are a follow-on gated on chart-UV.
4. **`text` is a Texture ALWAYS; geometry via explicit `outline(text)`.** Dropped
   the consumer-directed sort dispatch as primary — it is a new inference
   direction against Aitna's bottom-up sort algebra and breaks local
   readability. `outline` is a normal sort-raiser like `fill`/`stroke`.
5. **`flow` dropped — it is a name collision + redundant.** `flow:`/`flow_width`
   already ship as a material channel (travelling emissive trace); the "moving
   object" case is the existing `travel` joint. So the consumers are **2.5, not
   4**: charted Surface → `finish`/`emboss`; charted Path → `travel` joint, and
   the existing `flow:` trace pointed at a charted rail (no new verb).
6. **Text relief needs a NON-EXACT path — not the boolean watchdog, and not yet
   assembled.** Exact-solver union of many disjoint glyph solids hangs (the
   watchdog only saves the box, not the asset). The answer is a non-exact route
   (SDF-grid union or voxel remesh), but `realize.py` has only the *pieces*
   (`GeometryNodeSDFGridBoolean` is wired to smooth-min `_sdf_smin` only; voxel
   remesh is an inline `mode="VOXEL"`) — the many-glyph union path is unbuilt.
   manifold (wasm) handles many-disjoint CSG better, so text-relief is plausibly
   **post-port**.
7. **Build order re-scoped** (§9): the topology layer (`stroke`/winding-`fill`/
   `closed`) is for text + polyline-relief, NOT the marker payoff — demoted.
8. Smaller: `size:<percent>` = the chart's **bounded** axis (roll-independent,
   `E_v` is height on a cylinder but ribbon-*width* on a sweep); rail `@ t` must
   be **world** arc-length after χ, not chart-t; prim-inventory slips fixed
   (`bezier`/`segment` are not in `PATH_HEADS`; `polygon` is a Surface prim).

**Good news the review confirmed:** `chart.py` is real and wasm-portable;
multi-contour hole tessellation exists (`tessellate_polygon`, even-odd — nonzero
winding for hard fonts is still a delta); SDF-grid + voxel-
remesh *primitives* exist (not yet an assembled union route); `size:`/`@ (u%,v%)`
sort-dispatch is solid law; nonzero-winding is right for TrueType + CFF.

**Verdict-driven v1 slice:** a real-geometry `emboss (disc/quad) on <flat or
cylinder wall/cap>` mark + whole-face `finish` — closes the r33 gap, one safe
boolean, no conformal, no UV substrate, no text. Everything below is written with
these corrections in force; sections not yet fully rewritten defer to this §0.

**v3:** a pre-implementation code-facing review (verified against `chart.py`,
`realize.py`, `evaluator.py` as shipped 2026-07-09) added §12 — five
implementation landmines (chordal-mismatch ε-sink, Charted-in-the-checker,
region→provenance-selector desugar + remesh-drops-provenance, seat-aware
resolution, Solid-host gate) and the remaining micro-decisions. §12 is
binding on the build steps it names.

---

## 1. The core abstraction: a *charted element*

The single new block is **a Path (1-D) or Surface (2-D) embedded in a host
surface's (u,v) chart** — a curve or an area that lives *on* a face and rides its
frame. Everything else is a *consumer* of that one thing:

| element | consumer | reads it as | verb |
| --- | --- | --- | --- |
| charted **Surface** | appearance | a region to paint | `finish` |
| charted **Surface** | relief | a profile to raise/recess | `emboss` / `engrave` |
| charted **Path** | motion | a 1-D DOF domain | `travel … along` (joint) |
| charted **Path** | animation | a trajectory | *existing* `flow:` trace (no new verb) |

Author the element **once**, name it, point orthogonal verbs at it. Adding a
later consumer never touches the earlier ones — that is the composability
guarantee this whole plan exists to protect. (Honest count: **two elements, ~2.5
consumers** — the "animation" row is the *existing* `flow:` material channel
pointed at a charted rail, not a new verb; see §0.5, §7.)

**Scope honesty:** the v1 slice (§9 steps 1–2) does NOT yet exhibit this thesis —
its two consumers point at *different* things (`emboss` at a charted `disc`;
`finish` at a *whole face*, not the sub-face region — the flush sub-region finish
needs the chart-UV substrate). The **same-declared-element / orthogonal-consumers
demonstration lands at step 3** (chart-UV), where `finish` and `emboss` both
target one named `region`. v1 proves the weaker "author a charted disc + emboss
it; separately swap a face's material" — real and shippable, but not yet the
headline.

## 2. Layered architecture (the *decal/emboss core* is one new layer; the full plan is several — §8)

1. **Sorts** — Path(1), Surface(2), Solid(3); Material, Texture. *Have these.*
   Path prims: `PATH_HEADS = {polyline, catmull, arc, elbow}` plus `circle`/`rect`
   (the Path siblings of `disc`/`quad` via `checker._SIBLINGS`). `disc`/`quad`/
   `ngon`/`polygon`/`annulus`/`sector` are the filled Surface prims. `disc r ≡
   fill (circle r)`. (`segment` appears in the cheatsheet but has no `PATH_HEADS`/
   `PRIM_TRAITS` entry — status ambiguous; don't lean on it. `bezier` is proposed.)
2. **Chart embedding** *(new — a real realize op, not just a mount tweak)* — place
   a Path/Surface operand into a host surface's chart: `<element> on <surface> @
   (u,v)`. It shares the *syntax* of the point/frame mounting `on … @ (u,v)`
   already shipped (which lands a frame or seats a rigid part), but the semantics
   are new: the element must **conform** — tessellate its profile in chart-(u,v)
   and lift every vertex through `chart.sample`, so it rides the host's curvature
   (a rigid quad tangent-planes and lifts off a cylinder). On a flat host
   conform ≈ rigid-seat; on any curved host it is a new realize operation. (`surf
   @ (a..b,c..d)` already yields a *rectangular* sub-Surface; the new part is an
   *arbitrary-shaped* profile conformed onto the chart.)
3. **Naming** — reuse the `surface X = <selector>` handle pattern verbatim:
   `region cap_mark = disc r on cap_top @ center` (a charted Surface),
   `path rail = arc … on side_face` (a charted Path). A named charted element is
   a reusable handle, exactly like a named face today.
4. **Consumers** — each verb targets the handle uniformly (see §7).

## 3. Path topology & the two promotions (the foundation *text & polyline-relief* inherit)

`Closed` is already a first-class **facet** and the sort algebra gates on it
(`fill` needs Closed; `travel`/`@ t` wrap on closed, clamp on open; `∂ closed =
∅`; a bare Path part warns `W-PATH-PART`). **Build-order note:** this layer is NOT
first — the v1 marker slice uses a `disc` (already a closed Surface), needing none
of it; it is **build step 5** (§9), gating text + arbitrary-polyline relief, whose
authored profiles can be open/closed and fill-or-stroke. Two gaps to close *when
that step lands*, because those consumers inherit the answer:

- **Closedness must be a DECLARED, auto-closing keyword — never geometry-
  inferred.** For the point-list Path prims (`polyline`/`catmull`; `bezier` is a
  *proposed* addition, not yet in `PATH_HEADS`), `closed` BOTH sets the `Closed`
  facet AND auto-connects last→first (a straight edge for `polyline`; a periodic
  C¹ closure for `catmull`) — the author does NOT repeat the start point. This
  makes the open/closed distinction **exact and guaranteed by construction**: a
  `closed` path is topologically closed, period; no `last ≈ first` epsilon appears
  anywhere in the *semantics*. (`circle`/`rect` carry `Closed` intrinsically;
  `polygon` is a *Surface* prim — already a filled closed region, not a Path.
  Caveat: a closed `bezier`, if added, can only be C⁰ unless its seam handles are
  synthesized — state which; Catmull closure is C¹ for free.)
  Geometry epsilon appears ONLY in two advisory lints on near-coincident
  endpoints of a point-list prim, with distinct messages:
  - **declared `closed`, last ≈ first** → "`closed` already auto-connects the
    ends — drop the redundant return-to-start point."
  - **open (not `closed`), last ≈ first** → "these ends nearly meet — did you
    mean a loop? use `closed` (it auto-closes; drop the repeated point)."
  So semantics are keyword-exact; the epsilon is purely advisory, catching the
  two authoring-confusion cases without ever deciding topology.
- **`fill` is a named op but "stroke" is only "compose a sweep of a thin
  profile."** Asymmetric. The two ways a Path→Surface are:
  - **`fill`** — the *enclosed area*. **Closed only.** (holes via winding, below.)
  - **`stroke width:w [cap: join:]`** — a *neighborhood of the curve*. **Any
    topology.** (closed → a ring ribbon.)
  Make **`stroke` first-class and symmetric with `fill`** (desugars to a
  sweep under the hood, but declares intent and gets caps/joins/ribbon-vs-tube
  right). Then: *a Path becomes a Surface exactly two ways — `fill` (closed) or
  `stroke width:w` (any). `disc` is `fill (circle)`; an engraved groove is
  `stroke`.*

**`fill` must be winding-rule** (nonzero — correct for TrueType *and* CFF/Type1)
so nested contours hole correctly (O, A, e; general text). The realizer already
tessellates multi-contour-with-holes (`tessellate_polygon`, realize.py) — but by
**even-odd / containment, NOT nonzero winding**. The two agree on simple nesting
(most fonts) and **diverge exactly on overlapping / self-overlapping contours**
(some CFF, script, deliberately overlapped strokes) — which is what nonzero is
invoked to handle. So the tessellator is a starting point, not a free
winding-`fill`; the hard cases are a real delta.

**Why this doesn't multiply the consumers:** open/closed and fill/stroke resolve
*upstream* of the consumer. Surface consumers (`finish`-area, `emboss`) take a
Surface — a raw Path is a clean error with a fix-it ("`fill` for a blob, `stroke
width:` for a bead" / "open — `stroke` it, can't fill"). Path consumers (`sweep`
rail, `travel … along`, the `flow:` trace, `@ t`) take the 1-D curve directly,
topology-agnostic (closed = loop, already handled by the closed-rail holonomy
work). So topology is one decision at the profile, inherited by all consumers —
never a per-consumer special case.

**Audit item:** every Path prim declares a consistent open/closed story
(`polyline`/`catmull`/`arc`/`segment` open unless `closed`; `circle`/`rect`
closed; `polygon` is a Surface, not a Path), `fill` total on closed + clean error
on open, `stroke` total on both.

## 4. Appearance model — `finish` dispatches; textures live in channels

`finish <region> with:<X>` already **dispatches on sort**: a **Texture**
auto-wraps to `material base_color:<texture>` (albedo sugar); a **Material** is
the full PBR. Two things the discussion settled:

- **"Steel with scratches" / galvanized diamond-plate is NOT two finishes.** A
  real surface is *one material whose channels are textured*:
  ```
  let scuffed_steel: Material = material
    base_color:(0.60,0.62,0.65) metallic:0.9
    roughness:(worn 0.35..0.6)          -- a Texture drives the channel
    normal:(scratches strength:0.4)
  finish plate with:scuffed_steel
  ```
  This is the "cook the textures" task — and it is **mostly unbuilt** (correction
  §0): a **channel accepting a Texture-valued expression sampled over the chart**
  does not exist today (patterns are `checker/grid/noise/gradient/dots` only — no
  `worn`/`scratches` generators, no range-remap, and `render.py` currently BOX-
  projects rather than chart-samples). Only scalar-*param* channel animation
  exists. So this rides the chart-UV substrate (build step 3), not a freebie.
- **A WHOLE-FACE swap is `region` specificity; a FLUSH sub-face mark is NOT.**
  Specificity resolves the material *per face* — a decal smaller than the face is
  a 2-D area *inside* the chart, not a face-set, so a flush painted mark needs the
  **chart-UV + alpha-mask** substrate (correction §0.3), not a specificity win.
  v1 marks are therefore whole-face swaps (existing) + real-geometry `emboss`
  (the mark becomes its own selectable face); the flush painted decal waits for
  step 3.

Diamond-plate forks on the *same* `region` primitive: the look (`normal:(tread
diamond)`) rides the chart-UV substrate; real raised diamonds (`emboss (grid … of
{ pip }) on plate depth:d`) are geometry now.

## 5. Text — Texture by default, `outline(text)` for geometry (`typeset` evaporates)

`text "OK"` is a **`Group{Path}`**: separate glyphs, each one-or-more contours,
with holes, and — critically — a topology that is **font-determined and can be
mixed** (outline fonts = closed filled contours; stroke/CNC fonts = open
polylines rendered by pen width). But text has **two fundamentally different
uses**, and they want different type identities:

- **Text as appearance (a label/decal) — the 90% case.** Here text is *imagery*:
  a font renders itself to a (u,v)→color sampler. **A font already knows how to
  render itself** — outline fonts fill, stroke fonts stroke at their designed
  weight — so fill/stroke/open/closed/holes are **the font's internal concern,
  not the author's.** The topology question never surfaces.
- **Text as geometry (emboss/engrave, or a curve to animate along) — the niche.**
  Here text becomes glyph outlines you extrude/boolean, so topology surfaces —
  but mostly still automatically (below).

**Guiding principle:** *fill/stroke is the author's decision only when text
becomes physical geometry; as appearance it is the font's decision.*

Consequently — **`text` has ONE fixed output sort, `Texture`; geometry is an
explicit sort-raiser** (there is no consumer-directed dispatch):

- **`text "…"` is a Texture — always.** The font self-renders (fill/stroke/holes
  are its internal concern); this is the 90% case, bare, no `typeset`, no
  topology:
  ```
  finish nameplate with:(text "REACTOR-7" font:stencil size:0.4 color:hazard)
  ```
- **For geometry, promote explicitly with `outline(text …)`** — a normal
  sort-raiser like `fill`/`stroke`. Outline fonts (essentially all real fonts)
  are closed, so `outline` **auto-`fill`s**; a stroke/engraving font has no
  fillable area and adds a width via `stroke:`:
  ```
  emboss  (outline (text "12")) on cap depth:0.02                 -- outline → auto-fill
  engrave (outline (text "N") stroke:0.008) on plate depth:0.004  -- stroke font
  ```

Why explicit and not consumer-directed (sort resolved from the slot):
expected-sort-into-a-constructor is a new inference direction against Aitna's
bottom-up order-sorted algebra (every prim has a *fixed* output sort; sort
changes are explicit ops), and it breaks the local-readability convention
(`text "OK"`'s kind must be readable without looking at where it lands). `outline`
costs one word, only in the geometry niche.

So `typeset` never appears: appearance is the font's self-render; geometry is
`outline`, auto-filling for outline fonts and taking `stroke:` only for a stroke
font. Supporting **outline fonts as first-class** is what keeps the default
ceremony-free — CNC/stroke-only would force a width on every use. The internal
per-contour promotion (fill closed / stroke open + winding holes) is the
topology-agnostic op `outline` runs on a Group of mixed topology — surfaced to
the author only as the optional `stroke:`.

## 6. Decal placement grammar (the appearance form)

A decal = a **Texture placed on a chart region**. Text-as-texture is one content
kind; an image or a procedural pattern are others — same placement:

```
finish (region on nameplate @ (50%,50%)) with:(text "EXIT" size:30%)
```
**This flush form depends on the chart-UV + alpha-mask substrate (build step 3) —
it is NOT a v1 freebie** (§0.3): painting a sub-face area needs real chart UVs +
compositing, which `render.py` (box projection today) lacks. `size:30%` is the
scale-free default (chart-fraction of the chart's **bounded** axis); `size:<distance>`
switches to model-space (§11). Sugar candidate (defer): `label "EXIT" on
nameplate @ (u%,v%) size:… with:hazard`. Placement + size reuse `@ (u%,v%)`; a
non-metric host is **refused (a new `metric=False` gate)** until §11's tiers land.

## 7. Consumers in detail

```
finish  cap_mark with:paint_mark              -- appearance (whole-face v1; flush decal after step 3)
emboss  cap_mark depth:0.02 [with:m]          -- relief up  (embed→extrude→∪)
engrave cap_mark depth:0.005                   -- relief down (embed→extrude→∖)
travel slide = travel of bead along rail -> t: ratio 0..1   -- path = DOF domain
finish (sweep (disc 0.01) along rail) with:(material emission:c flow:phase)  -- travelling light (existing)
```

- **`emboss`/`engrave` are a NEW *constructive* binder — not a sibling of
  `attach`.** They loosely rhyme with the region-binder family (`attach`/`joint`/
  `finish` all bind something to a region), but unlike those — which seat/relate
  an *independent* thing and never touch the host mesh — emboss **creates relief
  and booleans it into the host geometry**. Frame it honestly as constructive.
  Desugar: embed-on-chart → `extrude` along the normal by `depth` → boolean
  `∪`/`∖`. Unified alt: one `relief … depth:±d`; two verbs read better.
  **Relief path (correction §0.6):** a single disc is one safe boolean. But TEXT
  (many disjoint glyph solids, holes) is the over-manifold class that HANGS the
  exact solver — the fuzz_build watchdog only saves the box, not the asset. Use
  a **non-exact route** (SDF-grid union / voxel remesh) for text relief —
  realize.py has the pieces (`GeometryNodeSDFGridBoolean`, wired only to
  smooth-min; inline `mode="VOXEL"` remesh) but NOT the assembled many-glyph
  union; cap voxel resolution (≤1 Blender / OOM); treat high-res text relief as
  post-wasm-port (manifold handles many-disjoint CSG better).
- **`travel … along <path>`** — the existing curve-slide joint (not a new
  `along` verb); the path is the DOF domain. On a non-metric host it must be
  **world-arc-length resampled** (§11), or the slide runs at non-constant speed.
- **Travelling light — no new verb.** A glow scrolling along the rail is the
  *existing* `flow:`/`flow_width` material channel (a bright emissive band along a
  shape's arc-length, `animate phase loop`) pointed at a swept charted rail; a
  glowing *object* moving is the `travel` joint above. Both already ship; the only
  new thing is the charted rail they consume. (Dropped the standalone `flow`
  verb — §0.5: it collided with the material-channel arg and added nothing.)

## 8. What's reused vs. genuinely new

- **Genuinely reused (verified):** the `on … @ (u%,v%)` mount *syntax*, the
  `surface X =` named-handle pattern, dimension-by-sort, Group distribution,
  `finish` Texture→albedo dispatch, `size:`/`@`-percent sort-dispatch (existing
  UNITS-BY-SORT law), the existing `flow:` trace + `travel` joint + sweep-along-
  rail, `chart.py`'s analytic charts, multi-contour tessellation
  (`tessellate_polygon`, **even-odd** — nonzero winding is a delta), the SDF-grid +
  voxel-remesh *primitives* (an assembled many-solid union route is NOT reused —
  it's unbuilt), the `Closed`/`OneSided`/`TwoSided`/`∂`/`@`-arc-length facets.
- **New — small:** **conforming chart-embed on the DEVELOPABLE metric tier
  (flat/cylinder)** — tessellate the profile in chart-(u,v) → lift each vertex via
  the existing `chart.sample`; ≈ a rigid seat on flat, a subdivide-and-lift on a
  cylinder. Modest bmesh work, no new dep — **this is the v1 keystone**. Plus:
  `region`/`path` naming keywords (prefer folding into the `surface` family — two
  lowercase keywords in one sort-neighbourhood confuse); declared auto-closing
  `closed` + two lints; first-class `stroke width:w`; the nonzero winding-`fill`
  *rule* on top of the even-odd tessellator; `emboss`/`engrave` (constructive)
  verbs; `outline(text)` sort-raiser; `text` = Texture leaf.
- **New — LARGE subsystems the plan must not undersell (each multi-week, none on
  either backend):** (a) **chart-UV + alpha-decal substrate** — for the flush
  decal AND channel-textures; (b) **cone sector-development** (analytic) to make
  cone metric-exact; (c) **conforming embed on DOUBLY-CURVED hosts = the local LOG
  MAP**
  (geodesic-polar about the anchor — Vector Heat Method / discrete exponential
  map), a realize-layer op but lighter than a global solver; ready MIT wasm-lib =
  **geometry-central** (Eigen-only for wasm); (d) a **font rasterizer/vectorizer**
  (raster/SDF for the Texture form, outline→curve for geometry — two paths,
  shaping for real fonts); (e) **channel-valued textures over the chart** —
  patterns + chart sampling; whole-surface UV atlas here = **xatlas** (MIT,
  self-contained, proven wasm ports), NOT for single-decal placement. Realize-
  capability → wasm-lib mapping (updates the IDE backlog table, private/not tracked in this repo): CSG=manifold,
  whole-surface-unwrap=xatlas, **decal-placement=log map (geometry-central/VHM)**,
  compression=meshoptimizer. The abstraction stays clean; "only one layer is new"
  is true of the *decal/emboss core*, false of the whole (§0).

## 9. Build order (re-scoped per §0)

The keystone is **chart-embedding a conforming element**, not the topology layer
(the marker payoff uses a `disc`, already a closed Surface — none of `stroke` /
winding-`fill` / `closed` is needed until text + polyline-relief). Ordered so the
first slice is genuinely shippable and eval-able, touching no research-grade or
wasm-absent code:

1. **Chart-embedding + naming (the true keystone)** — ✅ **SHIPPED (8b316d5)**
   as `surface X = disc|quad … on <face> @ (u%,v%)` (the `region` keyword folded
   into the `surface` family per §10; `Charted` is a checker FACET per §12.1.2).
   Embedding conforms (tessellate in chart-(u,v), curvature-driven subdivision →
   lift via `chart.sample`); metric gate refuses sphere/cone at build.
2. **v1 marks — whole-face `finish` + real-geometry `emboss (disc/quad)`.** —
   ✅ **SHIPPED (8b316d5)**: `emboss`/`engrave <mark> depth:d [with:m]`,
   ε-sink transversality (§12.1.1), Solid-host gate (§12.1.5), relief faces
   finish by provenance desugar (§12.1.3), seated-host test (§12.1.4),
   non-animatable depth, op-sem §3.9 + cheatsheet section, 14 checker cases +
   test_charted_marks (all suites green). Eval round pending.
   **v1.2 — the REGION law (stacked + straddling marks), SHIPPED**: marks are
   an additive height field realized through the exact 2-D arrangement of
   footprint outlines (`aitna/bpy/arrange.py`: canonical rotation → segment
   splitting → sweep-line trapezoidation → per-cell containment labels →
   watertight raised/cut solids with explicit step walls; per-face provenance
   to the most specific mark). Arbitrary overlap topology composes
   order-independently — nesting, straddling, mixed-sign, cancellation —
   fuzz-verified against a sampled additive-height oracle (ray-cast) plus
   pure edge-parity tests. Seats sum containing footprints.
3. **Chart-UV substrate** (`uv:chart`, analytic UVs from the flat/cylinder chart;
   FACE_SELECTION Phase 4) — the keystone for BOTH the flush painted decal AND
   channel-textures. Ship it once, both unlock. — ✅ **SHIPPED (c337721)**:
   `finish <region> with:<tex> uv:chart` bakes the region's own chart UVs onto its
   faces (render._bake_chart_uv fits the chart from the selected faces — planar/cap/
   normal → in-plane, lateral → angle/height around the given axis — with per-face
   seam unwrap and one metric scale so tiles read square; flat → [0,1]², cyl wall →
   u-wrap × v/circumference). Tubes/boolean faces fall back to box (never sheared).
   op-sem §3.8 + cheatsheet; POS + test_uv_chart + gen_uv_chart adversary +
   uv_chart_audit (finite guard). NOTE (deferred, needs a call): auto-defaulting a
   charted texture target to `chart` (vs today's explicit opt-in) — the plan's stated
   direction, held as opt-in overnight to avoid silently reprojecting existing assets.
4. **Flush painted `finish (region …)` decal + channel-valued textures**
   (`roughness:(worn …)`, `normal:(scratches …)`) — both ride step 3's UVs.
   - **4a channel-valued textures — ✅ SHIPPED (bad2a71)**: `roughness`/`metallic`
     accept a grayscale Texture, `range:(lo,hi)` remaps its output, `normal:<tex>`
     is a bump — all over the chart UVs. (Named `worn`/`scratches` sugar deferred —
     authors use `pattern:noise range:(…)`; those are a look-design call.)
   - **4b flush painted decal — ✅ SHIPPED via design (A) (2026-07-10).** Alex picked
     alpha-mask-on-chart-UV for fidelity to the "one element / orthogonal consumers"
     thesis. A `finish <mark> with:m` on an UN-raised charted mark now paints a flush
     decal, zero geometry. Implementation resolved the design's three open costs:
     * **Footprint = the relief footprint.** No new analytic-chart bake was needed:
       the decal reuses `_relief_footprint` (the model-space disc/quad tangent frame at
       `χ_S(u,v)`), so a decal lands on the EXACT area an `emboss` of the same mark
       would (verified by rendering both — identical silhouette). The evaluator threads
       `{o,n,tu,tv,hw,hh,ztol,axis}` in the finish target's region descriptor.
     * **Mask = `_fp_side` in the shader.** `_bake_mark_uv` writes a per-mark UV layer
       (`aitna_decal_<n>`), `_decal_mask_socket` is a disc(radial)/quad(box) MapRange
       with a thin feather. Flat host → tangent offset; cylinder wall → DEVELOPED
       (arc-length, height) so the disc stays a disc, far wall culled by face normal.
     * **Compositing = copy-and-layer.** `build_decal_material` COPIES the host face's
       current bpy material and splices a MixShader(base, decal, mask) before its
       output — so it composites over any prior finish / bare clay / earlier decal, and
       stacked decals chain (each its own UV layer, source-order). Where mask=0 the
       base shows unchanged. The "also embossed" question dissolves: raised marks take
       the provenance path (relief faces), so a decal is strictly the un-raised branch.
     Metric host only (flat/cap/cylinder wall); non-metric → `B-FINISH-EMPTY` at build.
     EEVEE-only (Workbench shows the flat base, same as every chart texture). Checker
     E-CAP relaxed; POS tests + `test_flush_decal` (centred UV, MixShader, emboss-
     orthogonal) + IR round-trip. Design (B) proud-patch was NOT taken.
5. **Topology/promotion layer** — auto-closing `closed` + the two-message lint,
   first-class `stroke width:w`, nonzero winding-rule `fill` (the even-odd
   `tessellate_polygon` is a starting point, but nonzero for hard fonts is a real
   delta), Path-prim audit. Needed only now, for polyline/arbitrary relief and text.
6. **`text`** — Texture form first (font self-render → a raster/SDF sampler, the
   90% case), then `outline(text)` geometry. **Text relief needs a NON-EXACT
   route** (SDF-grid union / voxel remesh) — assembled from realize.py's pieces
   (`GeometryNodeSDFGridBoolean`, wired only to smooth-min; inline `mode="VOXEL"`
   remesh), NOT exact boolean; cap voxel resolution (≤1 Blender / OOM), and treat
   high-res text relief as **post-wasm-port** (manifold handles many-disjoint CSG
   better).
7. **Cone sector-development** (analytic) → promotes cone into the metric-exact
   tier; **doubly-curved decal placement = a local LOG MAP** (geometry-central /
   Vector Heat Method, Eigen-only for wasm) → a realize-layer op, latest.

Each step is an independent eval-round candidate. Until steps 3/7 land, a
doubly-curved or (pre-step-7) cone host is **refused (a new `metric=False`
gate — the host is charted-but-non-metric, not chart.py-`uncharted`)** — no silent
sheared output.

## 10. Decisions & risks

Resolved:
- ~~Default footprint size~~ — SETTLED (§11): sort-dispatched `size:` (percent =
  chart-fraction of the bounded axis, distance = model-space, `fit:` = explicit
  anisotropy). *Sizing only* — placement tiering is partly open, below.
- ~~Declared vs inferred closedness~~ — SETTLED (§3): auto-closing `closed`.
- ~~Winding rule~~ — SETTLED: nonzero (TrueType + CFF); tessellation exists.
- ~~Sort-polymorphic `text`~~ — SETTLED (§0.4): dropped — `text` = Texture always,
  `outline(text)` for geometry.

Still open / risk:
- **Placement tiering (partly open, §11)** — flat/cylinder metric-exact now; cone
  needs the analytic sector-development to join them; doubly-curved decals use a
  deferred **log map** (geometry-central/VHM, wasm-portable). v1 errors
  refuses cone/curved (a `metric=False` gate, not chart.py-`uncharted`).
- **Text relief path** — a non-exact route (SDF-grid union / voxel remesh, to be
  assembled from realize.py's pieces; not exact boolean) with a resolution
  cap; likely post-wasm-port (manifold). Not the watchdog.
- **Font backend — two paths** — a raster/SDF glyph sampler (Texture form) and
  outline→curve (geometry form), both with shaping for real fonts, both wasm-
  portability items (freetype/harfbuzz→wasm), heavier than "like unwrap=xatlas."
- **`region` vs `surface` keyword** — fold region (charted sub-area) into the
  `surface` family or clearly delimit it from the face-selector `surface`.
- **Conforming-embed cost** — the keystone realize op; prove on flat/cylinder
  before any consumer beyond whole-face `finish`/`emboss`.

## 11. Parameterization & sizing (partly resolved — see §0)

How a charted element is laid out on the host chart, and how its size is
expressed. Applies to every charted element (paths, 2-D prims, logos, embossed
profiles, rails), text as the strictest instance. Design stance: *sensible
defaults (looks flat, scale-free) with explicit overrides.* **The sizing law is
resolved; the placement-frame tiering is only PARTLY resolved — the review
corrected the cone and un-settled conformal (§0.1–0.2).**

**Placement frame — tiered by *true* developability (defaults to "looks flat"):**
- **Metric-exact tier — flat + cylinder for v1** (a conservative subset of
  chart.py's `metric=True` charts, which also include the open sweep-ribbon and a
  straight-meridian revolve — add those once verified): a chart-space rectangle is
  a world rectangle, so develop-flat is a genuine isometry — correct shape AND
  scale. `size:<percent>`/`@ (u%,v%)` land
  directly. This is the v1 tier.
- **Cone is DEVELOPABLE but NOT a metric rectangle.** It develops to an annular
  *sector*: the (θ,height) chart's u-scale ∝ radius varies with height, and
  `chart.py` already sets it `metric=False`. A naive arc-length rectangle shears
  vertical glyphs (top spans less circumference than bottom). **The isometric
  sector-development exists in closed form and would make cone metric-exact — but
  it must be BUILT** (map (θ,h) → the flat sector's polar coords, place the mark
  there, wrap back). Until then, cone is treated as non-metric (fall to the
  non-metric/refit branch — it stays charted, just `metric=False`), NOT the
  perfect case §11 previously claimed.
- **Doubly-curved charts (sphere / warped loft / swept tube — `metric=False`)**:
  the shape-preserving answer for a *decal* is a **local log map** — geodesic-polar
  coordinates about the anchor (the modern robust form is the **Vector Heat
  Method**; its classic ancestor is the **discrete exponential map**). This is the
  *purpose-built* decal tool: it gives an oriented frame + geodesic radius about
  the anchor, is approximately conformal in the neighbourhood, and needs **no
  seams/cuts** — strictly better here than a global LSCM atlas. It is still a **new
  realize-layer capability** (needs a realized mesh; `chart.py` is pure-Python
  pre-realize), but LIGHTER than a global solver, and there is a ready
  **MIT-licensed, wasm-compilable** implementation: **geometry-central**'s Vector
  Heat Method (Eigen-based — use the Eigen solver path, NOT SuiteSparse, for wasm).
  Failure mode is a footprint approaching the anchor's cut locus (e.g. a sphere
  antipode) → a **drift/overlap lint**; a degenerate/pole-spanning span is an
  *error*, not soft overflow. **v1 still defers this** — a doubly-curved host is
  **refused with a NEW `metric=False` gate** (NOT chart.py's `charted=False` bail:
  a sphere/tube IS charted, just non-metric, and bare point-placement on it isn't
  gated today — the existing guard fires only on `gap:`) — but the eventual path
  is clear and lightweight. (Note: **`xatlas` is NOT this** — it's a whole-surface
  UV *atlas* packer, the right tool for channel-textures over a full curved part,
  the wrong tool for placing one oriented decal. Two tools, two jobs — §8.)
- **Isotropy caveat:** "locally isotropic → single-scalar sizing works" holds
  *infinitesimally*. On the exact (flat/cylinder, and a properly developed cone)
  tier it also holds *finitely* (a true isometry, λ≡1) — finite circles are
  circles, glyph sizes uniform. On any conformal tier it holds only in the small;
  that is why v1 is exact-tier-only.
- **Per-element overrides:** `metric:chart` (raw anisotropic u,v — for marks that
  SHOULD follow the surface: patterns, spirals) and `metric:project axis:…`
  (planar decal-projector). Default stays the flat-looking exact tier.
- Anchor at a surface Frame (`@ (u%,v%)` → origin + normal + tangents). **Pole /
  apex handling:** a sphere pole frame is *multivalued* (`DOMAIN_POLES`) — a
  pole-spanning mark is an **error**, not overflow; a cone apex is a *scale-
  collapse* (`E_u→0`) → lint. Other overflow (wrap past 360°) → the W-LAYOUT lint.

**Size — one scalar in the isotropic frame, sort-dispatched (resolved):**
Aitna is unit-agnostic, so size is a dimensionless convention; what the number is
a fraction/multiple OF is what `size:` dispatches on (via the arg's sort — the
same UNITS-BY-SORT law `travel` uses):
- `size:<percent>` (a **Ratio**) → **chart-fraction of the chart's BOUNDED
  axis** — roll-independent (measured on the chart axis, not the text's up, so
  rotating a label never resizes it), scale-free DEFAULT. Note `E_v` is *height*
  on a wall/cylinder but ribbon-*width* on a sweep, so "bounded axis" is defined
  per chart-kind; when *both* axes are bounded but unequal (non-square flat),
  default to the shorter; a **periodic** axis (cylinder u) is never the referent —
  fall back to its bounded partner or require `size:<distance>`.
- `size:<distance>` (a **Distance**) → **model/surface units** — opt-in for
  designs that mean their coordinates (a 0.05-unit serial that stays 0.05
  regardless of plate size).

Both are a **single scalar** (a height); width/aspect is **derived** — from font
metrics for text, from the profile's own aspect for a shape. A 2-axis anisotropic
fraction is **never** the default (it squashes glyphs / ellipsifies circles); the
only anisotropic form is the explicit `fit:(u%,v%)` for a deliberately
box-stretched banner.

**Rail arc-length (Path consumers) must be WORLD, not chart-t:** an element
authored in host chart coords and pushed through a non-metric χ has world
arc-length ≠ chart arc-length. So `travel … along rail` / the `flow:` trace on a
non-metric host must **resample the embedded curve by world arc-length after χ**,
or motion runs at visibly non-constant speed. (On the flat/cylinder exact tier
they coincide.)

---

## 12. Pre-implementation review (v3) — code-facing gaps, binding on the build

A final pass verified the plan's assumptions against the shipped code
(`chart.py`, `realize.py`, `evaluator.py`) and against machinery landed this
session (seat-aware finish, boolean provenance, mirror/transform laws, the
animation export contract). Five landmines that WILL bite if unaddressed, then
micro-decisions to make during step 1, then verified-good news.

### 12.1 Landmines (fix in the step that hits them)

1. **Chordal-mismatch ε-sink (step 1–2 — the "one safe boolean" footnote).**
   The conform-lift places relief-base vertices on the ANALYTIC host surface
   (`chart.sample`), but the realized host mesh is a CHORDAL polygon
   approximation (`create_cone(..., segments=seg)`): between host vertices the
   analytic surface sits sagitta-height ABOVE the chords (`r·(1−cos(π/n))`), so
   a flush conformed base floats off / knife-edges the host facets → cracks,
   slivers, or non-manifold union output. On flat hosts the flush base is
   exactly-coplanar instead — the coincident-face-soup case `_merge_coplanar`
   exists to clean up. ONE rule fixes both: **the relief solid's base sinks
   below the host surface by (sagitta + ε), and an `engrave` cutter protrudes
   above it by the same margin** — every boolean contact is transversal, never
   tangent. Compute sagitta from the host prim's actual segment count at
   realize time; on flat hosts sagitta = 0 and the ε alone suffices.
2. **"Charted" must have a checker representation — decide before parsing
   work (step 1).** The plan never says WHAT a charted element is to the sort
   algebra. Recommended: a **`Charted` facet on Path/Surface** (the same
   mechanism as `Closed`/`Rigged`), set by the `on <surf> @ (u,v)` embed form,
   carrying the host binding. Gates: `emboss`/`engrave`/flush-`finish` REQUIRE
   Charted; `attach`/`move`/`extrude`/booleans on a Charted operand are
   ERRORS in v1 (an embedded element is not a free-floating solid operand —
   un-embed by just not charting it). A facet keeps `disc r on cap @ (u,v)`
   locally readable (still a Surface) and reuses all facet plumbing.
3. **Region-handle → face-selector desugar is provenance — and remesh drops
   it (steps 2 and 6).** The "emboss result is a selectable, finishable face"
   claim is mechanically TRUE via the shipped provenance layer: `_stamp_prov`
   stamps operand faces bottom-up and the EXACT boolean carries the FACE int
   layer through (spike-verified, realize.py). So SPECIFY it: **a named
   `region` used in `finish` after relief desugars to the boolean-provenance
   selector of its relief solid** (`faces from <region>`) — that is the whole
   mechanism, write it in the evaluator that way. CAVEAT: **voxel/SDF remesh
   DROPS the provenance layer** (realize.py stamps note) — so step 6's
   text-relief route cannot paint engraved glyphs by provenance; it must use
   the documented proximity re-stamp fallback, or defer painted-recess text.
   State this in step 6 before building, not after.
4. **Seat-aware resolution — the bug class we JUST fixed (step 1 test
   matrix).** `_finish_target` resolves planes through `world_attach_mats`
   (`_seat_plane`, evaluator.py) because a finish on an ATTACHED part's face
   otherwise matches nothing — fixed this session. Charted elements hit the
   identical seam twice: (a) `emboss` on an attached host runs at realize on
   part-LOCAL geometry pre-seat — correct by construction, but assert it;
   (b) a `region` on a seated host that is later `finish`ed must resolve
   through the same seat-aware path. **Mandatory test case: attach a plate to
   a base, emboss + finish a mark on the seated plate's top face.** Without
   it we re-ship the bug we just killed.
5. **Host-sort gate: relief hosts must be `Solid` (step 2).** Boolean into an
   open shell (a loft/sweep Surface wall) is the over-manifold class that
   hangs the exact solver (the boolean-hang landmine). v1 `emboss`/`engrave`
   REFUSE a Surface-sort host with a fix-it ("relief needs a solid host —
   `extrude`/`weld` the shell first"). Revisit only with the non-exact route.

### 12.2 Micro-decisions (cheap now, expensive later)

- **`size:` vs intrinsic profile dims.** `disc 0.2 on cap @ center size:30%`
  double-specifies. Rule: the profile's authored dimensions ARE its
  model-space size (the `size:<distance>` case, implicitly); `size:` when
  present RESCALES the profile uniformly to the stated referent; giving BOTH
  a non-unit profile and `size:` is fine (size wins) but lints. Text has no
  intrinsic size, so `size:` is simply its height, as written.
- **In-chart rotation.** §11's "rotating a label never resizes it" implies a
  rotation control that has no syntax anywhere in the plan. Decide in step 1:
  a `spin:<angle>` arg on the embed form (rotation about the chart normal at
  the anchor), consistent with frame-mount vocabulary.
- **Mirror law (free, but must be STATED + tested).** `Chart.transformed`
  re-derives `t_v = n × t_u` to keep the frame right-handed even under a
  reflecting transform (chart.py) — so a charted element under `mirror` is
  re-embedded in a right-handed frame and **never mirror-images**: mirrored
  text stays readable, a chiral arrow decal points the SAME chart-relative
  way on both sides. This is the desired default; write it into the op-sem as
  a law with a mirrored-text test, and note the escape hatch is authoring the
  mirrored variant explicitly.
- **`emboss`/`engrave` params are NOT animatable.** Relief is a topology
  change; per the animation export contract, `depth:`/profile params are
  optimization knobs, excluded from `animate` (checker gate + message).
- **IR wire format.** New AST/Geo nodes (charted embed, `region`, `emboss`/
  `engrave`, later `stroke`/`outline`) need `aitna_ir` schema entries + a
  wire-version bump + contract-doc update — absent from §9; it is part of
  step 1's definition of done (the IDE consumes the IR).
- **`@ center` sugar.** §2's example `disc r on cap_top @ center` uses sugar
  that exists for parts (`part @ center`) but not for `surf @` — either add
  `@ center ≡ @ (50%,50%)` for surfaces in step 1 (trivial, reads well) or
  fix the example.
- **Engrave punch-through.** `engrave depth:` deeper than the local wall
  thickness of a hollow host silently pierces it. A cheap advisory (cutter
  bbox vs host thickness along the normal) is a DEFERRED lint candidate, not
  v1.
- **In-chart `stroke` ≠ the 3-D sweep desugar (step 5 scope note).** A stroke
  of a charted path is a flat ribbon IN THE CHART — 2-D polyline offsetting
  with miter/round joins in chart space, THEN lift — not the 3-D
  tube-along-rail sweep. §3's "desugars to a sweep" holds only for free-space
  paths; budget the 2-D offsetter (or vendor one) when step 5 lands.

### 12.3 Verified good (no action)

- **Cap charts are planar-Cartesian** (`_cap_chart_from`: origin + in-plane
  tangents + extents) — `@ (50%,50%)` is the Cartesian centre; NO polar-chart
  trap on the v1 cap target, and `size:%` referents behave.
- `PATH_HEADS = {polyline, catmull, arc, elbow}` and `_SIBLINGS`
  circle/rect↔disc/quad match §2's inventory exactly.
- The coplanar-boolean toolkit (`_planar_boolean` general-position trick,
  coplanar-face fusing) exists and is the right substrate for §12.1.1.
- `Chart.transformed` already implements the covector-normal / re-derived-t_v
  law — the mirror behaviour above is free, not new work.
