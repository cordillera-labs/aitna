# Mounting Uniformity Plan — one placement grammar across attach / joint / mark / distribution

**Date:** 2026-07-10
**Status:** COMPLETE — SHIPPED, all §9 build steps 1-6 implemented + validated (see status block below).

> **STATUS: SHIPPED (2026-07-10).** All §9 build steps 1–6 implemented + validated.
> - Steps 1–3 (`c704f8a`): layout-first distributed marks — `<layout> on <face> of/with
>   { profile }` → N charted marks; profile-first `@ (layout)` retired; §13.B checker guard;
>   per-index `of { i: index -> … }` size (ChartedMark.variants + instances()); ring/radial
>   θ orients each mark; decal multimask generalized to per-mark footprints. §13.E Frame binder
>   rejected for marks.
> - Step 4 (`9c3bdb0`): joint `of` retired → bare `<kind> <part> to:… -> …` (5 sites: parser
>   bare-target, W-JOINT-OF-DEPRECATED, evaluator ×τ hinge+ratio scale + cyclic flag, checker
>   rotation acceptance set). Burndown: 419 in-tree joints migrated, 0 warnings across 173 assets
>   (alias removal = a follow-up). §13.D constant/derived hinges pass; §13.F ratio-on-hinge = τ·frac.
> - Step 5 (`2f9046f`): seat-sugar steering lint (Solid `on <face>` → "use `attach …`").
> - Step 6 (`9f1ea25` docs, `7567c31` eval): cheatsheet/op-sem/brief `of` burndown + layout-first
>   + dispatch-table note + hinge units; discoverability eval 2/2 (cold Sonnet authors reach the
>   form for uniform + per-index fields), one doc clarification folded in.
>
> Baselines held green: checker 363, geometry 143, eval 571, rig-parity all-pass. Follow-ups since
> shipped: the parts `Frame` closure binder now works (`dd4fb6e`), and the `of`-on-joints alias
> has been REMOVED (`f01c6c5`) — `<kind> of <part>` is now a hard parse error. Follow-up SHIPPED
> (2026-07-11): the enumerated **`of [list]` cycle** for the layout combinators — mixed-kind
> marks (disc/quad), seat sub-shapes, AND rigged sub-shapes (rig carried per copy) all cycle
> `i mod len`; the mark-profile union sort is the `disc | quad` chartable-profile join. The
> remaining DEFERRED items (seat sugar; rig-aware/cycled **scatter**) stay in `DEFERRED.md` with
> their triggers.

Aitna has grown several ways to put one thing onto another: `attach` (rigid seat),
`joint` (articulated seat), charted `marks` (conformal 2-D elements), and distribution
combinators (`grid`/`linear`/`ring`/`radial … on S of {…}`). They already share a
lot, but the sharing is implicit and the gaps are ad-hoc (marks couldn't distribute until
this session; the form I shipped is profile-first and inconsistent with parts). The goal
of this plan: **make mounting close to uniform — one skeleton, orthogonal optional slots,
dispatch on the mounted thing's type — so distribution, articulation, and per-copy
variation all compose instead of each being a special case.**

This is a DESIGN artifact to red-team before touching the evaluator. It also retroactively
frames the distributed-marks work already shipped this session (see §8) as one cell of the
table rather than a one-off.

Related: `agent-plans/completed/2026-07-09-charted-elements-and-markings.md` (§3.9 marks), the surface-mounting op-sem
(§3.8), `agent-plans/completed/2026-07-02-selective-edge-ops.md`. Cheatsheet: Seating/attach, Marks-on-a-face,
combinators (`radial/grid/linear/ring/place`).

---

## 0. The core insight — `attach` is a zero-DOF `joint`

The cheatsheet already treats them as one thing from opposite ends: a `joint … to:<frame>`
**seats AND articulates**, so adding an `attach` next to a joint on the same frame is dead
code (`W-REL-OVERRIDE` — "the joint already seats it"). So:

> **A rigid seat is a joint with zero degrees of freedom.** `attach X to:T` ≡ the no-`->`
> case of the joint family. `hinge`/`slide`/`travel` (plus the `spin` sugar → hinge) are just
> *names for the DOF's type* (angle / ratio-along-normal / …). Multi-DOF is **composition**,
> never a mega-verb.

That collapses "attach vs joint" into one operation with an optional articulation slot, and
it's the anchor for everything below.

---

## 1. The one skeleton

Every mount is the same statement with **orthogonal, optional** slots:

```
<thing>  <host-ref>  [by:<src-anchor>]  [-> <dof>: <type> <range> = <default>] …
```

- **`<thing>`** — what is mounted (dispatch axis, §3): a profile, a Solid, or a rigged
  sub-shape.
- **`<host-ref>`** — WHERE (§2): a chart coordinate `S @ (u,v)`, a path point `p @ t`, a
  named frame/anchor, or a distribution (`<layout> on S`).
- **`by:`** — which point ON the thing meets the target (default: its origin). Marks have
  no source anchor — they embed by their own centre — so `by:` is a seat/joint-only slot.
- **`-> dof …`** — articulation. Zero → rigid seat; one → 1-DOF joint; many → compose.

`attach X to:T` and `hinge of X to:T -> a: angle 0..τ` are the same skeleton with the DOF
slot empty vs filled. The two remaining spellings (`attach` bare vs `hinge of X`) are a
**cosmetic seam** to reconcile (§6.2).

---

## 2. The target vocabulary is already shared

Both `attach`/`joint` (`to:<target>`) and marks (`on <surface> @ (u,v)`) name the SAME
coordinate constructors:

| constructor | yields | used by |
|---|---|---|
| `S @ (u,v)` | a chart seat (origin + n̂ + in-plane frame) | attach/joint `to:`, mark `on … @` |
| `p @ t` | a frame along a spine (point + tangent) | attach/joint `to:`, travel `along` |
| `part.anchor` / `pivot` | a named frame | attach/joint `to:` |
| `<layout> on S` | a FrameSet in the chart (§4) | distribution `of/with` |

So the *where* is uniform. The only real split is `on` (a profile needs the **chart** —
metric extents + conformal bend) vs `to:` (a Solid needs only the sampled **frame**). That
split is dimensional and principled (§6.1), not an inconsistency to file off.

---

## 3. Dispatch table — the spine

`<thing> <host-ref> [-> dof]` dispatches on the thing's **type**:

| `<thing>` | single `… @ (u,v)` | distributed `<layout> on S of {…}` | `-> dof`? |
|---|---|---|---|
| **profile** (disc/quad/…) | conformal **MARK** — embeds in the chart, footprint, bends around the wall | N marks (uniform or per-index varied) | ✗ — a mark is baked into the host surface, it can't articulate |
| **Solid** (a part) | rigid **SEAT** (`by:` = origin default) | a bank of seated parts (today's `grid … of {e}`) | ✓ → a **joint** |
| **rigged sub-shape** (contains its own `joint`s) | seat **+ its joints ride along** | a bank of independently-articulated assemblies | ✓ (its own, inside) |

This is the whole model. Marks, seats, and joints are **rows of one table**, not three
subsystems. The distributed-marks work this session is the top-left→top-right cell.

---

## 4. Single vs many — `@` and `of`/`with` are the count axis

- **Single**: `<thing> … @ (u,v)` (or a bare frame).
- **Many**: a distribution combinator `<layout> on S of { <thing> }` (uniform) or
  `of { i: index -> <thing-expr> }` (per-copy). `<layout>` ∈ `grid/linear/ring/radial`,
  laid in S's chart by the **existing** `_chart_layout` / `_chart_frames`.

The distributed form is **identical across the table** — only the binding keyword and the
element type differ:

```
part    banks = grid rows:2 cols:5 on deck of { button }                 -- Solid → seats
surface studs = grid rows:2 cols:5 on top  of { disc 0.1 }               -- profile → marks
surface ads   = ring count:12 radius:R on barrier of { i -> logo (image: sponsors[i]) }
```

### The closure returns ANY typed value — no enumerated "indexable" set

`of { i: index -> <expr> }` evaluates `<expr>` fresh per index with `i` in scope and
returns a fully-constructed, typed value. Whatever that value's constructor exposes is
varied by writing an `i`-dependent expression for it — **there is no registry of
"indexable properties" and there should never be one.** Size, kind, rotation, a list
lookup (`sponsors[i]`, `A.Subscript` already exists), a custom part/rig param — all the
same mechanism, because all of them are "the closure returns a value built how you like."
This is exactly how the geometry closure works today (`_stamp` binds `i` and evals the
body; `place (radial …) of { i -> bar (rise: …) }`).

Concrete wins this unlocks compactly:
- **Sponsor barrier** (your racetrack): `ring count:12 … on barrier of { i -> logo (image: sponsors[i]) }`
  — a cycle of ad boards around a swept wall, one line, oriented tangent by the layout θ (§7.3).
- **Ramped studs**: `grid … on top of { i -> disc (0.04 + 0.008*i) }`.

### Enumerated cycle-list `of [ … ]` — the FIRST-CLASS way to alternate (not `[…][mod i]`)

For a fixed repeating pattern of elements, the idiom is an **enumerated list in the `of` block**
that CYCLES over the anchors — NOT a closure that hand-writes `[…][mod i 2]`:

```
grid rows:2 cols:5 on face of [disc 0.1, quad 0.1 0.1]      -- disc,quad,disc,quad,… over the 10 anchors
```

This is deliberately the SAME mechanism authors already know from two other places, so it reads
as one idea, not a new one:
- **Material cycles** — `finish buttons with:[lit, dim]` cycles a material list over an array's
  copies (`with:[a,b,c]` over 8 → `a,b,c,a,b,c,a,b`; a list *as long as* the array names each
  copy exactly; `aitna_cheatsheet.md:984`, checker law at `checker.py:1312`).
- **Scatter kits** — `scatter on S of [ kit ]` already puts a *list* in the `of` block.

Same cycling law across all three: a list shorter than N repeats to cover; a list of length N
names each copy exactly. The per-copy **closure** `of { i -> … }` stays the general escape
hatch for anything a static cycle can't express (ramps, `sponsors[i]`, custom params, computed
kinds) — `[…][mod i]` is legal but non-idiomatic. Mixed-KIND *inside* the list (`[disc, quad]`)
is the one part gated on the union sort (§10 Decision 4); a same-kind cycle (`[disc 0.1, disc 0.2]`,
sizes/rotations) needs no union sort and can ship with the enumerated form itself.

**Works for PARTS and RIGGED sub-shapes too — same list, same law:** `grid … on chassis of
[turret, radar]` cycles two *animated* assemblies over the seats, each keeping its own joints.
This is not free today, but it's ONE wiring point: `of [list]` currently PARSES but is dropped by
the combinators (`_stamp_or_frames`, `evaluator.py:2630`, only fires on the `{}` block); wiring the
list to cycle through `_stamp` lands parts + rigged FOR FREE, because `_stamp` already namespaces
each copy's rig + accumulates joints (`:2116`). Two caveats (see DEFERRED sizing): rigged cycling
already works via the closure escape hatch `of { i -> [turret,radar][mod i] }` TODAY (only the
idiomatic list sugar is missing); and **scatter is the exception** — it takes `of [kit]` but
picks RANDOMLY and is rig-UNAWARE (flat `Group`, no rig assembly), so rigged/cycled scatter is a
separate, larger upgrade, not part of this wiring.

---

## 5. Multi-DOF and distributed joints — by composition

- **Multi-DOF** = nest joints (a joint on an already-jointed part) or a rigged sub-shape
  that declares several — never a `joint2dof` primitive. (Existing `frame_two_dof` idiom.)
- **A joint is a STATEMENT, not a value** (cheatsheet: "attach/joint/anchor/surface are
  statements, never expressions"), so you can't `of { i -> hinge … }`. But a rigged
  **sub-shape** IS a value, and it carries its joints. So a bank of independently-spinning
  wheels is:

  ```
  part axle = grid rows:1 cols:6 gap:0.4 on chassis of { i -> wheel_hub (spin: rates[i]) }
  ```

  where `wheel_hub` internally does `hinge wheel to:… -> spin: angle …`. This reuses the
  **existing rigged-instancing** path (`_stamp` already stamps `Group{rig}` and namespaces
  the joints per copy) — distribution + articulation + per-index variation compose with
  zero new joint machinery. Confirm this is THE path (it is the least-surprising one).

---

## 6. The seams — one principled, one cosmetic

1. **`on <chart>` (marks) vs `to:<frame>` (seats/joints) — KEEP.** A frame is a sampled
   point+basis; a mark needs the whole chart (metric extents for its footprint + the
   conformal bend). So `on S` carries the chart for a profile and just a seat-source for a
   Solid — same coordinate `S @ (u,v)`, type-dispatched meaning. Dimensional, principled;
   not to be unified away.
2. **`hinge OF part` vs `attach part` — DECIDED: retire `of` via alias-burndown (option a);
   KEEP the keywords.** `hinge barrel to:mount -> a:…` becomes canonical; `hinge of …` keeps
   parsing with `W-JOINT-OF-DEPRECATED` until the assets are swept, THEN the alias is removed
   (§12.5, §9 step 4 — NOT a hard drop). `of` then means ONLY the distribution element block.
   Rejected: adding `of` to attach (ugly); and **collapsing the verb so the DOF *type*
   dispatches motion** (`attach X -> a: <units>`) — purer, but it trades a **soundness**
   property for it. The keyword is a REDUNDANT SPECIFICATION, and the redundancy is what
   lets the checker cross-check intent against units:
   - Under the collapsed form, `attach knob to:F -> a: dist 0..1` **silently builds a slide**
     — a unit slip becomes a wrong joint with no complaint.
   - With the keyword, `hinge knob to:F -> a: dist 0..1` is a **deterministic error** — `hinge`
     declares "rotation," so a `dist`-typed DOF is provably wrong.

   **Keyword→DOF-unit lint** (part of the joint work). Each keyword pins the motion, which
   constrains the DOF's unit; a mismatch is an ERROR, not a silent dispatch:

   | keyword | motion | DOF unit must be |
   |---|---|---|
   | `hinge` (and its `spin` sugar) | rotation | `angle` (abs radians) / `ratio` (fraction of a turn, §13.F) |
   | `slide` | translation along n̂ | `ratio` / `distance` |
   | `travel` | parameter along a path | `ratio` (0..1) |

   (`pivot` is a **Frame constructor**, not a joint kind — the joint kinds are exactly
   `hinge`/`slide`/`travel`, `vocab.py:43`, with `spin` desugaring to `hinge`. Corrected §13.A.
   A blind naming eval — 8 cold Sonnet authors, cheatsheet with the rotational-joint name
   redacted — then confirmed **`hinge` is correctly named, 6/8** (vs `turn` 1, `pivot` 1); do
   NOT rename to `pivot`. Key findings, reached blind: `slide`/`travel`/`hinge` are a coherent
   **mechanism-noun** family (a *slide* is hardware too), so `pivot`/`turn`/`rotate` — physics
   verbs — break the pattern; `hinge` uniquely connotes a **bounded** swing (matches the
   `swing: angle` DOF) where `pivot`/`swivel`/`spin` over-imply free rotation; and one author
   independently reproduced our real collision — *"`pivot` names the rotation CENTER, so
   `pivot part to:frame` risks reading `frame` as the pivot"* — i.e. renaming would fuse the
   joint with the Frame constructor it already rotates about. Naming principle banked: joint
   kinds are hardware-mechanism nouns, which is why `spin` stays sugar-over-`hinge`, not a peer.)

   Edge (DECIDED §13.F): a *normalized* rotation (0..1 → a full turn) is just `ratio` on a
   `hinge` — units-by-sort, exactly like `slide`'s ratio(fraction)/distance(absolute) split:
   `hinge` + `ratio` = fraction of a full turn (×τ), `hinge` + `angle` = absolute radians, BOTH
   valid. No new unit. The hinge hard-ERROR is then only `distance`/`length` (absolute
   translation on a rotation keyword — no coherent meaning).

   **Current state (checked 2026-07-10): the lint is HALF built.** `checker.check_dof_units`
   already validates `slide`/`travel` for `ratio`-vs-`distance` (`W-DOF-UNITS`) — but only
   the translation side, and as a *recoverable warning* (it has a sensible default). The GAP:
   `hinge` → `angle` is NOT checked (the filter is `jkind not in ("slide","travel")`),
   so `hinge knob -> a: dist …` sails through. And the SEVERITY should split — the slide/travel
   ratio-vs-abs case is ambiguous-but-recoverable (warn + default), but an incompatible MOTION
   (a `hinge` with a `distance` DOF) has no coherent default → hard ERROR. So this build item
   is: extend `check_dof_units` to constrain rotation kinds to `angle`, and raise incompatible-
   motion to an error — **but ONLY on a PROVEN conflict** (`unitless`/`None`/derived-`sin()`
   DOFs must PASS, or every `-> ride = 0` constant joint and every `sin(phase)*k` animation
   breaks — §13.D).

### Optional sugar — `X on S @ (u,v)` for a flat default-anchor seat

A Solid single-seat could borrow the mark's terseness: `wheel on face @ (u,v)` ≡ `attach
wheel to:(planar on face @ (u,v))`. But it's **scoped**: it can only bind the *target*
point and must assume `by: = origin` AND a default orientation (origin→point, +Z→n̂, yaw
square). That's right for FLAT-seated things (pads, plates, buttons — the Solid mirror of a
mark) and wrong for anything with a meaningful axis (a wheel wants its axle oriented, not
lying flat). So: **sugar only for the default-anchor flat seat; `attach … to: … by:` /
`<kind> of … to:` stay canonical** for explicit source anchors, oriented/edge/path targets,
and residual-DOF. Worth it only if the dispatch boundary stays crisp (2-D profile → mark,
3-D Solid → seat). **DECIDED: DEFERRED** (`DEFERRED.md`) — additive redundancy, not required
for the core. A companion steering **lint** fires on the not-yet-built form (`<Solid> on S @
(u,v)` → "did you mean `attach …`?") — a helpful error that doubles as the signal for whether
to build it. Build the lint now; the sugar later if the verbosity bites.

---

## 7. Constraints carried from the exploration

1. **Embed ≠ pose.** `_stamp` poses a *rigid* copy at each frame. A mark *conforms* to the
   chart. So marks reuse the closure + `i` binding but NOT `_stamp`'s placement — profile
   results route to the chart-embed path (which already consumes per-mark footprints, so
   relief + decal are ready; §8). This front-end embed is the real implementation work.
2. **Animatable subset is narrower than the authorable one.** Per the animation-export
   contract, size / rotation / colour are realtime-animatable; **kind and count are
   topology — optimization-time (static) knobs, NOT `animate`-able.** So per-index kind is
   fine for a fixed asset; you just can't animate the kind. State this so the generality
   doesn't over-promise.
3. **Orientation (θ) comes free from the layout.** `ring`/`radial` give each position a θ;
   today the mark path DISCARDS it (marks are axis-aligned). Applying it (rotate the
   footprint `tu/tv` by θ) makes ring/racetrack orientation automatic; the closure can add
   explicit rotation on top. Small but real addition.
4. **Doubly-curved hosts are gated elsewhere.** "Varying spherical globes" needs conformal
   placement on a non-developable surface = the log-map work (`CHARTED_…` plan step 7,
   deferred). Distribution composes with it once it lands; it isn't blocked by it, but it
   can't demo on a sphere yet.

---

## 8. What already exists (this session) — and the migration

Shipped (commits this session): a mark's `@` anchor accepts a layout (`disc r on face @
(grid …)`) — **profile-first distribution**. Downstream is already right: `ChartedMark`
carries N anchors; `_resolve_relief` clones per anchor (shared span → `finish` paints all,
region law composes); the decal descriptor carries a per-mark footprint list; distributed
flat decals paint per-pixel in object space (`_decal_flat_multimask`); single-mark decals
keep the UV path (cylinder + image). Emboss/engrave distribute on flat + cylinder; a
distributed decal is flat-only (`B-DECAL-DIST-CYL` otherwise).

**Migration under this plan:** the profile-first `@ (layout)` form is DROPPED (Alex's call —
consistency). Distribution becomes layout-first `<layout> on face of {…}`, matching
parts. The N-anchor downstream (relief footprints, decal object-space union) is REUSED
as-is — only the front-end (how N profiles are produced + the `of {}` closure) changes.
Single mark `disc r on face @ (u,v)` stays.

---

## 9. Build steps (each an independent, testable slice)

1. **Layout-first distributed marks.** Parse/eval `surface s = <layout> on <face> of {
   <profile> }`; dispatch a chart-layout of profile elements → N anchors (reuse
   `_chart_layout` + the existing N-anchor relief/decal downstream). Drop `@ (layout)`.
   Keep single `@ (u,v)`.
2. **The `of {}` closure for marks — binders by sort (§10 Decision 2).** Reuse the
   `_stamp` closure mechanism but bind each declared param by its sort — `index` and `Frame`
   (v1) — order-free (`{ i: index }` / `{ f: Frame }` / both), one mechanism for parts+marks.
   Route each returned profile into the chart-embed instead of a rigid pose. Per-index size
   flows through (footprints already per-mark); the decal object-space path must read
   per-mark `hw/hh` (currently collapses to `marks[0]` — generalize). Kind stays UNIFORM in
   v1 (mixed-kind union sort deferred, `DEFERRED.md`).
3. **Layout θ → mark orientation.** Stop discarding θ; rotate the footprint frame. Enables
   ring/racetrack.
4. **Deprecate `of` on joints (alias-burndown) + keyword→DOF-unit lint** (§6.2 + §12.5 + §13.C,
   decided). ORDER MATTERS — the bare form must exist before assets can migrate to it:
   **(4a)** teach `parse_joint` to consume a bare target when `of` is ABSENT (`hinge <part>
   to:…`) — today `of` is REQUIRED (`parser.py:388`; bare `hinge b to:…` is a ParseError), so
   this is NEW parser code, not a deletion (§13.C); guard it against swallowing `on`/`to:`/`->`.
   **(4b)** make `of` emit `W-JOINT-OF-DEPRECATED`. Then USE that warning as a burndown: sweep
   every in-tree joint in
   the shipped robots (`robot_penny/rover/medusa/johnny`) + `conveyor_lib` + tests + the
   parser's hardcoded error string to the bare form until the warning count is zero, THEN
   remove the alias (a follow-up commit). This protects any out-of-tree asset from a hard
   break and turns "did we migrate everything?" into a checker query. Then the soundness lint
   — CLOSING A GAP, not new: `check_dof_units` already covers `slide`/`travel`
   ratio-vs-distance (W-DOF-UNITS, warning). Add the missing `hinge`/`pivot`→`angle`
   constraint, but fire the ERROR **only on a PROVEN conflict** (an explicit translation unit
   — `dist`/`length`/`ratio` — on a rotation keyword, or vice-versa). An un-provable-angle DOF
   (a derived `sin(phase)*k` expression, or an unset kind) keeps the existing default/warning,
   NEVER the new error — else the animated robots' `-> swing = sin(phase)*0.32` hinges all
   break (§12.4).
5. **Seat-sugar steering LINT** (§6.3, `DEFERRED.md`) — fire on `<Solid> on S @ (u,v)` with
   a "did you mean `attach …`?" hint; the sugar itself stays deferred.
6. **Docs + eval.** Cheatsheet: fold marks/seats/joints into ONE "mounting" section with
   the dispatch table; op-sem §3.8/§3.9 cross-ref. A discoverability eval: given "a row of
   N identical badges" and "a ring of DIFFERENT sponsor logos", do cold authors reach for
   `<layout> on S of {…}`?

Steps 1–3 deliver the marks half of the table (the r37 ask, done right). Distributed joints
(§5) already work via rigged sub-shapes — no build step, just documentation + an eval to
confirm discoverability.

---

## 10. Decisions

Settled (with Alex, 2026-07-10):
- Distribution is **layout-first**, uniform with parts; drop profile-first `@ (layout)`.
- Single mark stays **profile-first** `disc r on face @ (u,v)`.
- Vary **anything** via the closure — no enumerated indexable-property set.
- Multi-DOF and distributed joints by **composition** (rigged sub-shapes), not new verbs.
- `attach` = the **zero-DOF** case of the joint family (conceptual anchor).
- **`of` deprecated on joints via alias-burndown** (Decision 1a; refined §12.5): canonical is
  `hinge barrel to:mount -> a:…` — one skeleton `<verb> <part> <to:/along target> [-> dof]`.
  `<verb> of <part>` keeps parsing with `W-JOINT-OF-DEPRECATED`; the warning drives a sweep of
  the shipped assets + library to zero, then the alias is removed. (Verb-collapse /
  DOF-type-dispatch rejected: purer but less legible — authors would infer
  hinge-vs-slide from a range's units.)
- **Closure binders are declarative by SORT** (Decision 2): the closure takes any subset of
  the per-copy values it names — v1 offers `index` (0..N-1) and `Frame` (the copy's chart /
  placement frame). `{ i: index -> … }`, `{ f: Frame -> … }`, `{ i: index, f: Frame -> … }`
  all work, order-free; one mechanism for parts and marks. `Closure.params` already carries
  `(name, sort?)`, so this parses today. Defer `t: ratio` / `count` until a ramp needs them.
- **`X on S @` seat sugar → DEFERRED** (Decision 3, §6.3) — see `DEFERRED.md`. Ships without
  it; a companion steering LINT (fires on the not-yet-built form, doubles as the
  build-it-or-not signal) is worth building now.
- **Mixed-KIND per distribution → DEFERRED, but its SURFACE is decided** (Decision 4) — ship
  UNIFORM-kind first, extend with a "chartable profile" union sort after; runtime is already
  kind-agnostic, so it's a clean checker-only fast-follow (`DEFERRED.md`). **The surface, when it
  lands, is the enumerated cycle-list `of [disc, quad, …]`** (§4) — the SAME cycling law as
  `finish with:[m0,m1,…]` and the same `of [kit]` shape as scatter — NOT a `[…][mod i]` closure.
  Prioritise the enumeration idiom over modulo (Alex, 2026-07-10). Same-kind cycles (`of [disc
  0.1, disc 0.2]`) need no union sort and can ship with the enumerated form; only mixed-KIND
  entries wait on it.

No open decisions remain for the core; the seat sugar and mixed-kind are parked with triggers.

---

## 11. Risks

- **Scope creep into an attach/joint rewrite.** Mitigation: attach/joint syntax is NOT
  ripped out — this plan fills gaps (mark distribution), aligns one cosmetic seam, and
  documents the shared model. The sugar is optional.
- **Embed-vs-pose divergence** — the one place marks can't reuse `_stamp` wholesale; keep
  the closure/`i` reuse but a separate embed sink.
- **Object-space decal cost grows with N** (per-mark node subgraph). Fine for typical decal
  counts; log a cap if a distribution is pathological (e.g. > ~64 marks), same discipline as
  other "no silent truncation" rules.
- **Over-promising animation** — kind/count are static; be explicit (§7.2).

---

## 12. Red-team resolutions (settled with Alex, 2026-07-10)

A code-grounded review (parser/evaluator/checker read + live grammar probes) surfaced six
items the plan under-weighted. All six are resolved as below; the recommendations were
accepted, with the `of`-alias upgraded to a **burndown** (§12.5).

1. **Profile→mark is a new type-branch in `_stamp`, and the checker can't always see it.**
   A mark = a profile carrying `on` (`checker.py:430`); in `grid … on S of { disc r }` the
   profile has NO `on`, so the host chart is injected from the *layout's* `on S`. `_stamp`
   (today: only ever a `Group` of rigid poses) branches: profile body + host chart → embed as
   a `ChartedMark` with N anchors; Solid body → seat. **Checker rule: classify by the closure
   body's syntactic head when legible (`disc`/`quad` → mark); when opaque (`sponsors[i]`, a fn
   call) DEFER to runtime — the `surface`/`part` LHS annotation is the author's declared
   intent, verified when the head is legible, not blocked when it isn't.** This is the one
   accepted static-checker gap; state it in the docs.

2. **`_stamp` binds only `params[0]` as the index — Decision 2 edits a load-bearing shared
   path.** `evaluator.py:2108`. Back-compat rule is LAW: **a sort-less param stays the index**
   (`of { i -> … }` across the robots must be byte-for-byte unchanged); the `Frame` binder is
   purely additive. Add a regression test pinning the existing part closures. (Per §10 Decision 2
   / §13.E — ship `index`-only for MARKS in v1; `Frame` is parts-only until a mark case needs it.)

3. **The sponsor-ring-on-a-curved-barrier showcase can't ship as an IMAGE decal in v1.**
   Distributed decals are flat-only (`B-DECAL-DIST-CYL`, `render.py:1181`); a swept barrier is
   cylinder-like. **v1 scopes the sponsor demo to RELIEF or a FLAT host** (relief already
   distributes on cylinders); lifting `B-DECAL-DIST-CYL` for the object-space multimask on
   developable cylinders is a fast-follow. The cheatsheet must NOT promise the curved
   image-decal ring until that lands.

4. **The hinge→angle lint fires ONLY on a proven conflict** — see §9 step 4. Shipped robots
   carry `-> swing = sin(phase)*0.32` hinges that don't PROVE `angle`; a strict rule breaks
   them. `angle in 0..1` (normalized angle, already shipped) passes (kind IS angle).

5. **`of`-on-joints → deprecation ALIAS used as a burndown, not a hard drop** (§9 step 4).
   Keep parsing `<kind> of <part>` with `W-JOINT-OF-DEPRECATED`; sweep the shipped robots +
   library to zero warnings; remove the alias in a follow-up. Dropping `@ (layout)` is the
   opposite — only `run_tests.py:42-43` + `test_geo.py:1528,1542` use it, so hard-drop it
   freely. (The "frees `of` for distribution" rationale is cosmetic: joint-`of` is parsed in
   `parse_joint`, a different context from CLAUSE_BLOCK `of` — there was never a real collision;
   the real motive is uniformity + legibility.)

6. **Gate mark-embedding on the surface-hosted combinators.** `place`/`map` also route through
   `_stamp` (`evaluator.py:2656`) but carry no `on S` host chart. A profile body under
   `place`/`map` **errors clearly** ("a mark needs a host face — use `<layout> on S of {…}`"),
   never silently rigid-poses a 2-D disc. Secondary: a nested `on`/`@` INSIDE a distribution
   closure (`grid … on S of { disc r on face @ (u,v) }`) is redundant/contradictory → a clear
   error, not silent. And θ×image-decal handedness (step 3) composes with the per-host `u_sign`
   flip — add a mirrored/double-rotated-glyph test even while the curved image case is deferred.

---

## 13. Independent second-pass review (2026-07-10) — corrections & additions

A fresh subagent reviewed the plan cold against the code and corroborated all six §12
resolutions. It also found items §12 missed — two of which correct false premises in the
plan body (now fixed inline). Verified against the code before recording.

**A — BLOCKER (spec error, now fixed): `pivot` is NOT a joint kind.** `vocab.py:43`
`JOINT_KINDS = ("hinge","slide","travel")`, `JOINT_KIND_SUGAR = {"spin":"hinge"}`. `pivot` is
a **Frame constructor** (`pivot pos about:axis`). The plan's §6.2 table + rejection rationale
paired "hinge/pivot" and leaned on "can't disambiguate hinge vs pivot" — a non-existent
distinction. **Corrected:** the lint's rotation set is `hinge` only (`spin` desugars to it
before the checker sees it). The verb-collapse rejection now rests solely on the
soundness/legibility argument, not the phantom hinge-vs-pivot ambiguity.

**B — BLOCKER (step 1 must GUARD, not just add): the layout-first form already parses, checks
CLEAN, and mis-evaluates today.** `grid rows:2 cols:5 on dt of { disc 0.1 }` type-checks with
no error right now and evaluates through `_stamp`'s fallthrough (`evaluator.py:2127`) to
rigid-posed flat discs — wrong geometry, silently. Worse, the checker lets `surface s = …`
bind a value `_stamp` returns as a `Group`, so LHS sort (`Surface`) and runtime value (`Group`)
ALREADY disagree for the profile case. **Decision:** step 1 lands the checker branch that
classifies `<layout> on S of { <profile> }` as the mark producer *and errors the
un-implemented paths*, so there is never a window where the form is accepted-but-wrong. Not
"add syntax" — "intercept an already-accepted, already-mis-evaluated form."

**C — EDGE (step 4 is larger; my earlier claim was wrong): the bare joint form does not parse
today.** `hinge b to:mount` → `ParseError: unexpected 'b'` — `parse_joint` (`parser.py:388`)
only reads the target *after* `of`, so `of` is currently REQUIRED. Step 4 therefore ADDS
optional-`of` target parsing (step 4a above) before the burndown target even exists; it is not
a deletion. Also update the hardcoded `hinge of door to:hinge_axis` example in the parser's
error string. (This corrects my earlier statement that dropping `of` was "syntactically
clean.")

**D — EDGE (the riskiest line, now pinned): the `-> x = 0` constant ride-joint.** The robots
carry many coupled hinges with constant DOFs — robot_penny 9×, robot_dog, robot_johnny,
robot_rover (`hinge … -> ride = 0`, `-> eye_set = 0`, `-> g = 0`). `dof_expr_kind(0)` →
`"unitless"`. **Test-gated decision:** `unitless` and `None` MUST pass; only `ratio`/`distance`/
`length` on a `hinge` is the error. Ship a regression test asserting `hinge … -> ride = 0`
stays clean, alongside the `sin(phase)*k` case (§12.4).

**E — EDGE (silent-wrong until step 2): a `Frame`-typed closure param checks clean but binds a
float.** `grid … of { f: Frame -> disc 0.1 }` type-checks today, but `_stamp` binds
`params[0][0] = float(idx)` regardless of the annotation (`evaluator.py:2108`) → `f.origin`
reads a float as a Frame. Since Decision 2 defers the Frame binder, **the checker should REJECT
a `Frame`-sorted closure param ("Frame binder not yet supported") until step 2 lands it** —
don't leave an annotation that silently mis-binds.

**F — DECIDED (i): a `ratio` on a `hinge` IS a normalized turn.** No new kind. Units-by-sort,
symmetric with `slide`/`travel`: on a `hinge`, `ratio` = fraction of a full turn (0..1 → 0..τ),
`angle` = absolute radians — both VALID, no error; the hinge hard-ERROR set is exactly
`distance`/`length` (absolute translation on a rotation keyword); `unitless`/`None`/derived DOFs
pass (§13.D). **CORRECTED SCOPE (third review, §14.1): this is NOT a checker-only change — it is
three sites, because the ×τ scaling does not live where §13.F first implied.**
- `decide_units` (`units.py:81`) only *labels* `(units, kind)`; it multiplies nothing, and for
  `hinge + ratio` it isn't even reached (the caller gate is `if jkind in ("slide","travel")`).
- **Evaluator scale (new):** the real scale site is `evaluator.py:4011-4014`, gated to
  slide/travel (`dof_value *= alen`). Hinge is excluded → a hinge DOF is consumed as RAW RADIANS,
  so `hinge -> a: ratio in 0..1 = 1` rotates 1 rad (~57°), NOT a turn — a silent unit slip.
  Add: `if jkind=="hinge" and ratio-typed: dof_value *= 2π` at that row source (everything
  downstream — `dof_values`/`build_rig`/keyframes/export/instancing — inherits from there).
- **Evaluator cyclic flag (new):** `evaluator.py:4048` flags a hinge cyclic only when
  `dof_kind=="angle"` and span≈2π. Extend to `(hinge and ratio and span≈1.0)` so a normalized
  full-turn wraps its keyframes like the `spin` sugar does.
- **Checker acceptance set (new, NOT a filter-widen):** do NOT implement the lint by removing
  `hinge` from the `check_dof_units` slide/travel skip (`checker.py:979`) — the existing
  else-branch (`checker.py:991`, `kind not in RATIO_KINDS+ABS_KINDS`) then fires `W-DOF-UNITS`
  on `angle` (∉ those sets) → **warns on every shipped hinge/spin**. Write a SEPARATE rotation
  acceptance set keyed on the resolved kind: `angle`→ok, `ratio`→ok, `distance`/`length`→ERROR,
  `unitless`/`None`→ok.
Reachability: an explicit `spin … -> r: ratio in 0..1` passes the parser's sugar (defaults only
inject when kind/domain are omitted, `parser.py:433`), so the under-rotation is reachable via
`spin` too — all three edits are required, not optional. No shipped asset uses hinge+ratio today
(all `angle`), so this is purely forward-looking — but accepting `ratio` WITHOUT the scale is
worse than erroring (silent wrong angle), so the scale is mandatory to honor the decision.

**G — MINOR: the burndown query won't catch docs.** Zero `W-JOINT-OF-DEPRECATED` warnings
proves assets + tests are migrated, but cheatsheet / op-sem examples using `hinge of` aren't
checker-visible — docs migration (step 6) is a separate manual pass; don't read a zero count
as "fully migrated."

**Sizing corrections (§9):** step 1 — sink reused as-is, but the *entry* is a brand-new
`_stamp` branch + the B guard (the combinator path never touches `_ev_At`); larger front-end
than "reuse downstream" implies. step 4 — FIVE code sites (parser bare-target; evaluator ×τ
scale + cyclic flag per §14.1; checker acceptance-set lint) + the ~60-statement asset burndown,
not one deletion. steps 2/3/5 sized correctly. **No open decisions remain** — F is decided
(i, above); A/C are fixed inline; B/D/E are test-gated build requirements.

---

## 14. Third-pass review (2026-07-10) — F re-scoped, one new boundary, otherwise clean

A third independent reviewer stress-tested the §12/§13 resolutions and the fresh §13.F decision
against the code. Baseline green (353). It corroborated every prior finding and produced two
that change build scope, plus drift fixes (all applied inline: §6.2 table now `angle`/`ratio`,
§6.2.2 wording "retire via burndown" not "drop", §12.2 cross-ref corrected).

**14.1 — §13.F is a 3-site change, not checker-only (BLOCKER, folded into §13.F above).** The
×τ normalized-turn scaling has no home in `decide_units` (a pure labeller); it must be added at
the evaluator row-source (`evaluator.py:4013`, today gated to slide/travel) or a hinge+ratio DOF
is consumed as raw radians and silently under-rotates. Plus the cyclic-flag extension
(`evaluator.py:4048`) and a *separate* checker acceptance set (un-skipping the slide/travel
filter warns on every `angle` hinge). Fully detailed in §13.F. This is the one item that was
NOT safe to implement as first written; it is now correctly scoped.

**14.2 — Mixed-kind boundary is incoherent between the checker and runtime (EDGE — decide).**
§10 Decision 4 defers mixed-KIND, and §12.1 defers OPAQUE closure bodies to runtime. Together:
the *legible* mixed form — now the enumerated cycle-list `of [disc, quad]` (§4) — is the one a
checker could flag, while the *opaque* form (`of { i -> pick(i) }`) sails past the checker and
BUILDS (runtime is kind-agnostic, Decision 4's own rationale). So the deferred feature is
reachable through the escape hatch but blocked in its documented spelling.
**Resolution:** v1 does NOT hard-block mixed-kind — it just doesn't statically VERIFY or
document it. The checker classifies mark-vs-seat by whether the body is profile-sorted; it does
not reject a legible mixed-kind `of [ … ]` list, and runtime (kind-agnostic) builds either form.
"Deferred" = "not first-class/checked/documented until the union sort lands," NOT "blocked." A
`W-` note on a legible mixed list ("mixed-kind marks are unverified in v1") is optional polish.
This removes the legible-rejected / opaque-accepted asymmetry. (New; neither prior pass caught it.)

**Clean bill on the rest.** The reviewer confirmed via probes: §13.A (no surviving §1–§8 text
calls `pivot` a joint kind), §13.B (guard necessary), §13.C (bare form genuinely unparseable
today), §13.D (`-> ride = 0` clean, must stay), §13.E (Frame-param is a net-new checker rule,
no current hook), §13.G, and that **no shipped asset uses a hinge+ratio DOF** (all `angle`), so
§13.F breaks nothing existing — the risk is purely forward. Verdict: **steps 1–3 (the marks
half) are safe to start; fix §13.F's scope and 14.2's boundary before step 4 is built.**
