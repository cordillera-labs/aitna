# Aitna — Authoring Issues

> Renamed from `AUTHOR_FEEDBACK.md` (2026-08-01): these are issues FROM authors
> TO the language designers — the old name read equally as guidance *for*
> authors, and agents kept taking it that way. The `AF-n` entry ids are
> historical and keep their prefix.

A triage inbox for findings from **using** the language to author a real asset, as
opposed to working on the implementation. Each entry is one problem hit in
practice, with the evidence that produced it and a proposed fix. Entries are
unratified by construction — triage routes each one out to its permanent home
(`RESEARCH.md` for a gotcha that turns out to be correct-but-surprising,
`DECISIONS.md` for "we chose the current behaviour", `DEFERRED.md` for
"not now, here's the trigger", `TECH_DEBT.md` for an accepted shortcut,
`TODO.md` for planned work) and deletes it from here.

**Every entry now carries a `STATUS` line** (added 2026-07-23). The text below each
one is the ORIGINAL finding, kept verbatim — including proposals that triage went on
to reject, so the reasoning stays auditable. Where `STATUS` and the entry body
disagree, `STATUS` is the current truth: read it first. Discharged entries are being
kept here deliberately for now rather than deleted; the permanent record of what
shipped is the commit each `STATUS` names, and the ongoing work is in `TODO.md`.

**Round-1 tally:** DONE — AF-2, AF-4, AF-5, AF-6, AF-9, AF-10. PARTIAL — AF-1
(documented, not fixed). TRIAGED but not fixed, with its proposed fix rejected —
AF-3. DONE later — AF-8. Still untriaged — AF-7, AF-11.

**Provenance of this round.** One asset, one session (2026-07-22): the Reroute
wall-mounted pusher — 14 parts, a 5-stage telescope on chained slide joints,
attach-seated instrument cluster, swept-path plumbing, texture/normal channels,
driven to zero diagnostics at `--geo-check animation`. Findings are weighted by
how much author time each one cost. A single asset is a narrow sample: treat
frequency claims as anecdote, not measurement.

---

## AF-1 — `faces from` provenance ALIASES across `let`s that share a base solid

**Kind:** correctness bug · silent wrong output, no diagnostic · **highest cost of anything here**

**STATUS — PARTIAL (2026-07-23).** The caveat is now DOCUMENTED (the cheatsheet's
`faces from` entry carries the aliasing failure mode and the duplicate-base workaround,
`d5da033`). The bug itself is UNFIXED and `N-PROVENANCE-ALIAS` does not exist. One
constraint found while triaging, which the proposals below do not account for: the
`aitna_prov` layer is a SINGLE INT per face, so proposal (1)'s "widen the id" cannot
carry a path *set* — a workable shape is re-stamping at let/use boundaries, keyed on
`(binding span, use-site span)`, which stays a pure function of source position but is
a bigger change than the entry implies.

Two `let` bindings derived from a common base are not distinguishable by
`faces from`. Both selectors resolve through the shared root and select the union;
the later `finish` wins. The checker reports `VALID (no diagnostics)`, the geo
review is clean, and the render is simply wrong.

Minimal repro (whole file):

```
let red:  Material = material name:"Red"  base_color:(0.9, 0.1, 0.1)
let blue: Material = material name:"Blue" base_color:(0.1, 0.1, 0.9)

prov = shape {
  let base:   Solid = box (-0.05, -0.05, 0) (0.05, 0.05, 0.1)
  let bank_a: Solid = base |> move (-0.2, 0, 0)
  let bank_b: Solid = base |> move ( 0.2, 0, 0)
  part probe = bank_a ∪ bank_b
  finish (faces from bank_a) with:red
  finish (faces from bank_b) with:blue
}
```

→ `VALID (no diagnostics)`, and **both** cubes render blue. Give `bank_a` and
`bank_b` their own `box` bindings and it renders red + blue as written.

Found the hard way: the pusher's alternating hazard bumpers (two banks, both built
from one `bumper` let) shipped as four black blocks. Nothing in the toolchain said
so — I caught it by looking at a picture. The workaround (duplicate base solids
under different names) is then flagged by `I-LET`, so the language pushes you into
the bug and complains when you climb out.

### Why it happens

`geo.prov_id` (`aitna/bpy/geo.py:544`) hashes a node's **source span**, and
`realize._stamp_prov` stamps that id onto the faces the node *introduces*. Faces are
introduced by the primitive, so every face of both banks carries `prov_id(span of
the shared `box(…)`)`. The forward matcher `geo.prov_ids(g)` then returns the union
of ids over the target's whole subtree, so both `prov_ids(bank_a)` and
`prov_ids(bank_b)` contain that same box id — and each selector matches every face
in the part.

This is worth stating precisely because **the obvious fix is wrong**: "make a `let`
its own provenance root" would break the property the design deliberately buys —
`prov_id` is a pure function of source position "so it is stable across a param
change", which is what lets the reverse synthesizer (hit face → span) and the
forward resolver agree without sharing objects. Don't trade that away.

**Proposed fix**, in preference order:

1. **Qualify the stamp by use-site, not just introducing node.** Make the stamped
   value a function of `(introducing span, path of spans by which this instance was
   reached)`. Two uses of `base` reach it through different `let` spans, so they
   stamp differently, while both remain pure functions of source position — the
   param-stability invariant survives intact. The walker in `geo.walk` already
   descends the tree that carries this path; the change is threading it into
   `_stamp_prov` and widening the id.
2. **Loud instead of silent, immediately** (cheap, no semantic change, ships today):
   at finish resolution, compute the id sets of every `faces from` target in the
   shape; if two intersect, emit `N-PROVENANCE-ALIAS` naming both bindings and their
   shared operand. `N-FINISH-OVERRIDE` already exists for "two finishes on the same
   target, later wins" — this is that same hazard reached by a different route, and
   the fact that `N-FINISH-OVERRIDE` does *not* fire here is itself the tell. Even
   with (1) planned, ship this first: it converts the failure from invisible to
   diagnosed.
3. *Considered and not recommended:* subtracting ids shared between sibling
   `faces from` targets would make the repro behave, but it makes a selector's
   meaning depend on which other finishes happen to exist in the shape. Noted so
   triage doesn't have to re-derive it.

**Also, regardless of fix:** the cheatsheet's `faces from` entry says provenance is
"tracked per-operand across the WHOLE boolean tree" — accurate, and exactly why this
aliases, but it reads as a capability rather than a caveat.

**Suggested home:** (2) → fix now; (1) → `TODO.md`; the mechanism note →
`RESEARCH.md`; cheatsheet caveat → spec edit.

---

## AF-2 — the relation graph counts only `attach`-to-a-PART, but three constructs express "rides on"

**Kind:** lint accuracy · causes real restructuring for zero geometric change

**STATUS — DONE (2026-08-01, step 7 of
`agent-plans/2026-07-31-seating-and-frame-consumers.md` §G).** Both proposed pieces
shipped. `relation_resolution.stamped_host_parts` unions in the `on` host of the
stamping family (`grid`/`linear`/`ring`/`radial`/`scatter … on S`), through a new
`_unwrap_stamp_call`; `_attach_hidden_host_parts`'s `let`-hosted attach edge now
feeds the same graph, not only `opaque_attach_warnings`. `render.py`'s
`_logical_relations` unions both edge kinds into the same union-find as
`attach_parent`. An intensive-tier scan of the 287-file corpus (0 errored) measured
the effect: `I-LOOSE` fires dropped from 1025 across 165 files to 977 across 146
files; `W-FLOAT` is unchanged at 326 fires across 91 files. No geometry changed —
the edit touches only the lint's relation graph.

`relation_advisories` / `_logical_relations` (`aitna/bpy/render.py`) build their
graph exclusively from `attach_parent` edges between parts. Two other constructs
place geometry *onto a named host* and register nothing:

- `grid rows:3 cols:2 on (planar on pusher_frame normal:(0,-1,0)) of { bolt_hex }`
  — mounts a bank on a part's face, then `I-LOOSE` fires on the bolts and the frame.
- `attach X to:(planar on <let> …)` — charts and seats correctly against a `let`,
  but the host is not a part, so no edge exists and `I-LOOSE` fires against
  whichever part contains that `let`.

I rewrote the bolt bank from `grid … on` to a hand-centred bank plus an explicit
`attach` purely to satisfy the linter. **The exported geometry is byte-identical.**
When the fix for a lint is bookkeeping rather than geometry, the lint is measuring
the wrong thing.

### The resolution machinery already exists

`relation_resolution._attach_hidden_host_parts` (`:149`) resolves an attach target
through opaque wrappers — `Name` → its `let` binding → recursively → the part the
geometry lives in. It is already called at `:321`, but its result is used *"only for
warnings"* (`opaque_attach_warnings`). So the `let`-hosted case is already
**computed**; it is just not allowed to count.

**Proposed fix**, two independent pieces:

1. **`let`-hosted attach:** when `relation_advisories` / `_logical_relations`
   (`aitna/bpy/render.py`) build the union-find used for `I-LOOSE` / `W-FLOAT`,
   union in the hidden-host edge from `_attach_hidden_host_parts` as well as
   `attach_parent`. Deliberately keep `attach_parent` itself untouched — that edge
   carries rig/assembly semantics and a `let` genuinely isn't an assembly node. Only
   the *lint's* notion of "these two are related" needs widening, which is the
   narrow, low-risk version of this change.
2. **Surface-mounted combinators:** `grid`/`ring`/`radial`/`scatter … on S` are not
   `attach` statements, so nothing resolves their host at all. Run the same host
   resolution over the combinator's `on` clause and feed the result into the same
   lint-side relation graph.

If instead the current behaviour is intended, then `I-LOOSE`'s remedy is the thing
to change: "`attach` one to the other if it should ride it" is advice the author
already followed — via `on` — and the message gives them no way to tell that it
didn't count.

**Suggested home:** `TODO.md` if fixing (both pieces are small and testable),
`DECISIONS.md` + a reworded diagnostic if intended.

---

## AF-3 — `I-CARRY` is gravity-shaped, and has no suppression scope between "one line" and "whole file"

**Kind:** lint accuracy + suppression granularity

**STATUS — TRIAGED, NOT FIXED — and the fix proposed below is REJECTED (2026-07-23).**
Skipping the check on a near-horizontal travel axis would trade this false-positive
class for a false-NEGATIVE one that is physically common: a tray sitting on a
horizontally-sliding drawer is a genuine carry miss. The pusher's 16 advisories are not
caused by the axis — they come from the seating predicate being BBOX-shaped, so a
horizontal ram passing THROUGH a housing satisfies "centroid in XY footprint + rises
above target top + vertically touching" with no supporting face anywhere. The right fix
is to require real support (area overlap against a genuinely up-facing top region, or
reuse `_contact_analysis`) instead of bbox adjacency. Also a correction to the entry:
per-PART suppression already exists — `geo_review`'s `keep()` maps an advisory to its
parts' declaration lines — so `-- aitna-ignore: I-CARRY` on each seated part works. What
is missing is per-JOINT scope; file-level was chosen because 16 parts meant 16 lines.

`carry_advisories` (`aitna/bpy/realize.py:1871`) is an explicitly Z-up predicate:
centroid inside the target's XY footprint, rising above its top, vertically
touching. Every joint in the pusher is a **horizontal** slide along −Y, and every
static part sits above the piston axis and inside the ram's narrow footprint. Result:
**16 advisories, all false**, and no authoring change can dodge them — the parts are
symmetric about the piston axis by construction.

The only available escape was `-- aitna-ignore-file: I-CARRY`, which also blinds any
genuine carry miss in the file. That is a bad trade to be forced into.

**Proposed fix**, cheapest first:
1. Skip the check when the joint's travel/rotation axis is near-horizontal. The
   README already concedes the rule "won't catch sideways/hanging mounts"; it should
   also decline to *fire* on them. This alone removes all 16.
2. Honour an ignore directive on the `joint` line (per-joint scope), so one
   pathological joint can be excused without silencing the file.
3. Optionally, let the author state intent: `joint push_1 = slide … carries:none`.

**Suggested home:** `TODO.md`.

---

## AF-4 — an ignore directive is only honoured if it LEADS the first comment on the line

**Kind:** bug or doc gap · cheap to fix · costs a full check cycle to discover

**STATUS — DONE (`d5da033`, branch `aitna-author-feedback-batch`).** `.search` instead
of `.match`. Accepting a mid-comment directive made a new hazard live — a rationale that
MENTIONS other codes — so codes now bind only up to the next `--`. Regression case added
(`NO_IMPROVE`, directive after prose).

`scan_suppressions` (`aitna/checker.py:156`) takes the first `--` on the line and
then `_DIRECTIVE_RE.match(...)` — anchored. So the directive must be the first
token of the first comment.

```
∪ (disc 0.038 |> extrude 0.008 |> move (0, 0, 0.038))   -- wheel web  -- aitna-ignore: I-LET   ← ignored
∪ (disc 0.038 |> extrude 0.008 |> move (0, 0, 0.038))   -- aitna-ignore: I-LET -- wheel web    ← works
```

The cheatsheet says "Put it on the line the diagnostic reports" and says nothing
about ordering, so the natural authoring instinct — explanatory comment first,
machine directive appended — silently does nothing.

**Proposed fix:** `.search` instead of `.match` (accepting a directive anywhere in
the comment), or state the constraint in the cheatsheet's suppression paragraph.
Prefer the former; a suppression that silently fails is worse than one that is
strict *and* says so.

**Suggested home:** bug → fix.

---

## AF-5 — `I-CARRY`'s remedy names an `of` clause that no joint form has

**Kind:** diagnostic wording

**STATUS — DONE (`d5da033`).** Root cause worth keeping: the AST field for a joint's
part is literally named `.of`, so the message leaked an internal field name into
author-facing text. The same phrase appeared in `I-MOUNT`; both now name the surface
syntax (`attach` / `on <joint>`), including the Rust twin in `sem.rs` and its
exact-message assertion.

> `Nest it into the joint's `of` target so the rig carries it.`

The joint forms are `slide|hinge|spin <part> [on <joint>] to:<anchor> [by:<port>]`.
There is no `of`. I went looking for it before concluding the message was written
for a different construct.

**Proposed fix:** branch the remedy by joint form, or phrase it structurally
("make the part a child of `<joint's part>`, or attach it to that part").

**Suggested home:** bug → fix (one string).

---

## AF-6 — geometric advisories name the pair but not the magnitude

**Kind:** diagnostic detail

**STATUS — DONE (`d5da033`).** `overlap_pairs` returns `(a, b, depth)`; `W-OVERLAP`
sorts deepest-first and prints each depth; `W-ZFIGHT` names the shared plane (normal +
signed offset). Depths print unitless at `.4f`, matching `W-CLASH`'s existing style while
keeping sub-mm overlaps visible.

> `W-OVERLAP: 1 interpenetrating part-pair(s) ('pusher_gauge'+'pusher_dial')`

Overlapping by 2 mm because I recessed a dial two millimetres too deep, or
overlapping catastrophically? The message doesn't say, and the two call for
completely different responses. I wrote a bbox-dump probe to find out — and
`overlap_pairs` / `_probe_depth` **already compute** the penetration depth and throw
it away.

Same for `W-ZFIGHT`: naming the coincident plane (or even just its normal) would
have pointed me straight at the bore/gland radius collision instead of the four
candidate faces I reasoned through by hand.

**Proposed fix:** print the depth (and axis/plane where known) in the message.

**Suggested home:** `TODO.md`.

---

## AF-7 — the renderer has no view control, and its fixed +Y camera is wrong for back-modelled assets

**Kind:** tooling gap

**STATUS — OPEN (2026-07-23).** The prototype (`tools/author/preview.py`, `081d674`)
is committed and was used for every figure in this round; the graduate-or-discard call on
a real `--yaw` / `--view` flag has not been made.

`setup_camera_lights` (`aitna/bpy/render.py:1518`) hardcodes `u = (0.55, 0.60, 0.52)`.
Its comment explains the choice well — +Y is the prefab forward, so keying off +Y
frames the front — and then warns *"Don't flip Y back to −Y — that shows the back
of every front-facing part, the recurring 'the ports are hidden' bug."*

But this asset is deliberately modelled backwards (Reroute's pusher/laser/flamer are
authored with their working face on −Y; the runtime applies a π flip). So every
stock render showed its back: no pad, no gauge, no telescope, no hazard stripes. The
comment's own failure mode, arrived at from the other direction.

I wrote a preview harness that rotates the camera and lights about the subject
centre. Rotating the *objects* instead is a trap worth a warning: `build()` returns
`objs` whose rig-parented members (`pusher_ram_s1` under `push_1_joint`) are not
roots, so a naive per-object rotation leaves the whole telescope behind and produces
a render with the piston floating several tiles away from its housing.

**Proposed fix:** `--yaw <deg>` and/or `--view front|back|left|right|top`, applied to
the camera+lights, not the geometry. Five lines against a recurring cost.

**Working prototype:** `tools/author/preview.py` (takes yaw, a param value for a
posed render, and an optional elevation override). Produced every figure used to
iterate this asset. Promote or discard — it exists so triage can judge the shape of
the flag rather than the idea of it.

**A second instance, and this one is a plain sign bug (2026-08-06):**
`aitna/eval/programs/station_clock.aitna` reads (its own comment) "stood upright
with rotx (pi/2) so the face reads sideways … dial face -> +Y". The code disagreed
with its own comment: `rotx(pi / 2)` sent the dial's authored +Z to WORLD −Y, not
+Y (confirmed by reading `clock_head__dial`'s world bbox: y ∈ [−0.0215, −0.0195],
the −Y side). The stock `--anim` GIF (any frame) showed only the drum's back — no
dial, no hand — and read as "the hand never animates". It was not: keyframing a
scratch copy with `rotx(-pi / 2)` (dial correctly facing +Y) showed the SAME
channel sweeping a full circle, confirmed by a three-frame pixel diff. The render
path (`resolve_channels`/`drive_rig`) was not the bug; `rotx(pi / 2)` needed to
read `rotx(-pi / 2)`.

**STATUS — FIXED (2026-08-06, the corpus zero-lint pass).** `rotx(pi / 2)` is now
`rotx(-pi / 2)`; the dial faces +Y as the asset's own comment states. The asset's
goldens (`aitna/golden/{mesh,anim,material}_equiv/…station_clock.json`,
`rust/aitna-core/tests/corpus/eval__programs__station_clock.aitna`) were rebaked
in the same pass as a deliberate, reviewed regold — see `CORPUS-PASS-report.md`
in that session's scratchpad for the exact drift.

---

## AF-8 — there is no way to ask "where did that actually land?"

**Kind:** tooling gap · the single most-repeated question when authoring with charts

**STATUS — DONE (2026-12-31).** `aitna measure FILE [--part NAME] [--params JSON] [--json]` prints the box of
each part in the world, the joint that moves it, the part that it sits on, and the point and the normal of each
seat. It measures at a pose. `tools/author/measure.py` is gone, and the command gives the same boxes as that script. Two steps
follow: the closest points of two parts (`--from A --to B`), and the seats inside an instance (`TECH_DEBT.md`).

`attach X to:(planar on H normal:n) at:(u,v)` is the right primitive and I used it
everywhere. But the follow-up question — *where is X now, in world coordinates?* —
has no answer short of writing a Blender probe. I wrote `bbox.py` early and then
leaned on it constantly: verifying clearances against the robot footprint, checking
the stowed pad against the wall plane, confirming the feed flange landed on the block
face, diagnosing `W-OVERLAP`.

Deriving it by hand is possible but unpleasant: the chart's `u` axis is "the first of
local +X/+Y/+Z not parallel to `n̂`" and `v = n̂ × u`, so predicting where `at:(0.19,
0.79)` lands means reconstructing a cross product and the host's bbox extents in your
head — for every seat, every time a host's bbox changes.

**Proposed fix:** `aitna measure FILE [--part NAME] [--param k=v]` printing per-part
world bboxes (and, ideally, resolved seat points for each `attach`). This is
groundwork the deferred "measured-geometry `where`" thread (`DEFERRED.md`) would
want anyway, and it is useful on its own long before predicates land.

**Working prototype:** `tools/author/measure.py` — world bbox min/max/size per part
plus each part's rig parent, optionally at a posed param value (checking clearances
at full extension is usually the point). Resolved seat points are the obvious next
field and are NOT implemented.

**Suggested home:** `TODO.md`, cross-linked from the `where` entry in `DEFERRED.md`.

---

## AF-9 — `fn` exists, but the idiom docs route you away from it, and `I-LET` looks for the wrong duplication

**Kind:** docs / discoverability + a missing improve-rule

**STATUS — DONE (`50564ba` docs, `9c31146` + `0623ec4` the lint).** Both halves
shipped: the telescoping-mast examples now state their segment body once via
`fn tube(…)` (a proven pure refactor — evaluated parts and joints are structurally
identical at extend = 0 / 0.5 / 1), and `I-FN` exists in both front ends, gated through
`grammar_freeze/regressions/`. The design changed under measurement: literal-erasure
alone missed the mast (its constants are per-stage `let`s, not inline), and an
ungated rule fired 8× on the corpus with ONE true positive — see the `I-FN` entry in
`TODO.md` for the three gates that fixed it. STILL OPEN from this entry: tightening
`I-LET`'s 16-character floor.

Correction to my own first read: I concluded mid-session that Aitna had no helper
function form and authored five near-identical telescope stages by hand. **It does**
— `fn cap(r: Distance): Surface = disc r`, cheatsheet line 951, with a block-body
form and shape-param capture. I missed it because the telescoping-mast reference I
was told to follow writes its stages out explicitly, so "write them out" read as the
idiom rather than as that example's shortcut.

That is worth fixing on both sides:

- The multi-stage/mast guidance should either use `fn` or say why it doesn't.
  A five-stage telescope differing in three constants per stage is the textbook case
  for it, and hand-copied stage bodies are exactly where drift bugs live.
- **`I-LET` is textual where the real duplication is structural.** It fired on a
  coincidental collision — the bleed valve's `move (0, 0, 0.038)` matching the
  gauge's, in an unrelated assembly — while five hand-copied stage *bodies* were
  invisible to it. So the rule nagged about an accident and stayed silent on the
  genuine problem.

**Proposed fix — `I-FN`, reusing the `I-LET` machinery.** `Checker._collect_dups`
(`aitna/checker.py:1317`) already builds a `signature → nodes` table over statement
expressions and reports signatures recurring 2+ times at ≥16 chars. Add a second
pass over the same walk with a **literal-erasing** normalizer (numeric literals →
a hole), giving `shape signature → [instances]`. Report `I-FN` when a shape recurs
**≥3×** and its instances differ in only a small number of hole positions —
"these N parts share a body differing in K constants; bind a `fn f(…)`". My five
telescope stages are precisely that pattern (identical modulo three numbers each);
the current rule cannot see them because no two are textually equal.

Worth pairing with a tightening of `I-LET` itself: the 16-character floor is low
enough that a bare `move (0, 0, 0.038)` qualifies, so short signatures collide
across unrelated assemblies. Either raise the floor for cross-`part` matches, or
require short signatures to recur within one `part` before reporting.

**Suggested home:** cheatsheet/idiom edit (the mast reference) + `TODO.md` for
`I-FN` and the `I-LET` threshold.

---

## AF-10 — `radial` and `ring` differ in a way the combinator table doesn't signpost

**Kind:** docs · minor

**STATUS — DONE (`d5da033`).** The `radial` row now states "WORLD XY only — no axis
param" and points at `place (ring … at:)`.

I wanted a bolt ring in the XZ plane, read `radial count:6 radius:2 of { bolt }`,
found no axis parameter, and built it in XY then `rotx`'d the welded result.
`ring … at:(0,0,1)` has exactly the axis control I wanted, and line 1630 elsewhere
recommends `place (ring …)` over `radial` — but neither fact is visible from the
`radial` row of the combinator table, which is where an author looks.

**Proposed fix:** one cross-reference on the `radial` line ("no axis — use `ring
… at:` for an arbitrary plane").

**Suggested home:** cheatsheet edit.

---

## AF-11 — the warm build path exists, is undiscoverable from the CLI, and can't reach the tiers an author needs

**Kind:** workflow + a concrete capability gap

**STATUS — PARTIAL (2026-08-11, `2507a23`).** The IDE now exposes
`standard` / `animation` / `mechanical`, threads the selected tier through the
service to the warm Blender worker, and keys review caches by tier so a standard
hit cannot masquerade as a mechanism pass. A static IDE keeps the WASM model but
says plainly that strict review needs the analysis service. Still open from this
entry: the CLI watch front-end and the authoring-loop documentation.

I authored this entire asset paying a **cold Blender launch (~10–30 s) per geometry
check**, dozens of times. A warm path was in the repo the whole time:
`python -m aitna.service` keeps ONE warm Blender child (`aitna/bpy/ide_worker.py`,
the `WARM_BLENDER_DESIGN` pattern) behind a geometry-hash cache, so edits that touch
only params/animation/materials never pay a round trip at all. Nothing in the
author-facing docs points a command-line user at it — it reads as web-IDE
infrastructure, so a CLI author never looks.

But this is not purely discoverability, and that is the part worth triaging:

**`ide_worker.py:117` hardcodes the tier —** `RD.geo_review(sd, src_text, objs,
"standard", analysis=an)`. So the warm path can only ever run `standard`. The
`animation` and `mechanism` tiers — the ones that matter precisely when you are
rigging, and the ones that caught both real defects on this asset — are reachable
*only* through a cold `blender -b -P render.py --geo-check`. Even the IDE cannot ask
for them. The most expensive checks are locked to the slowest path.

**Proposed fix:**
1. Thread a tier through the service → worker (`/api/glb` or a dedicated
   `/api/review` taking `geo_check: off|standard|animation|mechanism`), replacing the
   hardcoded `"standard"`. This is the substantive half.
2. Give the CLI a warm front-end that reuses the service —
   `aitna check --watch FILE --geo-check animation` — so the authoring loop and the
   IDE share one warm child instead of the CLI having no access to it.
3. Docs: a short **authoring loop** page. The *normative* knowledge here is well
   organised; the **operational** knowledge is not. I learned the geo-check tiers,
   the suppression mechanism, the camera convention, and the `build()` return
   contract by reading `render.py` and `realize.py`, not by reading docs. A page
   covering how to preview, how to measure, how to debug an attach that landed
   wrong, and how to iterate warm would have front-loaded most of this document.

**Suggested home:** (1) and (2) → `TODO.md`; (3) → docs.

---

## AF-12 — `I-CARRY` reads a BEARING as an unbound seat, and no rig spelling answers it

**Kind:** false positive · geometric advisory · costs a real re-design

**STATUS — FIXED (2026-08-07).** Found while authoring
`aitna/eval/programs/gear_spinner_beacon.aitna` (the animated-symmetry re-author).

**What shipped.** `I-CARRY` now stays silent on two arrangements, and the design
record is `DECISIONS.md` "I-CARRY and the bearing":

- **The bearing.** `realize.py::_axisymmetric` asks whether the candidate is a
  body of revolution about the rotor's own axis. It rotates a sample of the
  part's vertices by two generic angles and measures the distance from each
  rotated point to the part's surface, divided by the part's radius.
  `AXISYM_TOL_FRAC = 0.03` is the threshold; measured, a round part scores
  0.00214–0.00473 and the square flag fixture scores 0.28925.
  `_carries_a_chain` withholds the silence from a part that holds ANOTHER joint
  further along the same axis — that part is a link, not a bearing.
- **The explicit mount.** `render.py::_explicit_hosts` gives `carry_advisories`
  the host the author named (`attach`, a `by:` port, a `let`-hosted or stamped
  host). `I-CARRY` asks who carries a part; when the author already said, it does
  not ask again.

The repro below now falls silent. `tower_crane.aitna` loses all four hits.
`test_geo.py` pins both halves with `CARRY_BEARING` and `CARRY_MOUNTED`, and
`check_carry_pre_af12` asserts that the pre-fix predicate fired on each, so
neither fixture can pass by accident. The three older fixtures keep their
verdicts.

Candidate (2) — a suppression scope keyed on the pair — remains AF-3's. The case
this fix cannot see (a coaxial part that SHOULD ride the rotor) is filed in
`DEFERRED.md` under "A coaxial stator that SHOULD ride the rotor".

A bearing is a FIXED part that passes coaxially through a ROTATING one: a mast
through a gear bore, a lamp inside a rotating shroud. `carry_advisories`
(`aitna/bpy/realize.py:2162`) reads that arrangement as "seated on the rotor and
not carried by it", because all four halves of its bbox predicate are true —
`in_foot` (the stator is coaxial, so its centroid falls inside the rotor's
footprint), `above`, `rises` and `touching`. The remedy the message gives
(`attach lamp to:(… on optic …)`) is WRONG for a bearing: the stator must NOT
ride the rotor. That is the point of the part.

**Repro** (`--geo-check animation`, standard Blender 5.x):

```
carry_probe = shape {
  part mast = disc(0.1) |> extrude(1)
  part lamp = disc(0.17) |> extrude(0.26) |> move((0, 0, 1))
  let carrier: Solid = annulus(0.19, 0.3) |> extrude(0.05) |> move((0, 0, 1))
  let vane: Solid = (sector(0.3, 0, tau * 0.34) ∖ disc(0.195)) |> extrude(0.1) |> move((0, 0, 1))
  part optic = carrier ∪ vane
  anchor optic_axis = axis(segment((0, 0, 0.9), (0, 0, 1.6)))
  joint optic_spin = spin optic to:optic_axis
  animate optic_spin loop period: 1.6
}
```
→ `I-CARRY: part 'lamp' is seated on 'optic' … but isn't carried by it`.
The lamp is the lamp. It is meant to stand still inside the shutter.

**What the asset did instead.** The beacon's first draft raised three of these.
Two STRUCTURAL changes removed all three, with no suppression directive:

1. Put the drive gear OFF-AXIS (`gear_offset = 0.5`). The column's centroid then
   falls outside the gear's footprint, so `in_foot` is false.
2. Give the rotating optic a z-centre ABOVE the fixed lamp's, so `above` is false.

Both are better models than the coaxial draft, so the advisory did useful work by
accident. Neither is available when the design really is a bearing.

**Proposed fix (as filed; candidate 1 shipped):** the advisory needs a way to say
"this pair is a bearing, and that is the design". Three candidates, in order of
preference:

1. A rig spelling for the relation — the checker knows `optic` spins about
   `optic_axis` and knows `lamp`'s footprint is centred on that same axis. A
   stator on the rotor's own axis is a recognisable shape, and the advisory could
   simply not fire on it.
2. An `I-CARRY` exemption keyed on the pair, not the file (this is AF-3's
   suppression-scope gap in a second instance).
3. Failing both, a second sentence in the message naming the bearing case, so an
   author reads it as a question rather than a defect.

**Suggested home:** `TODO.md` for (1); AF-3 already owns (2).

---

## What worked — worth protecting through the port

Recording these so they don't get optimised away, and so the list above reads as a
punch-list rather than a verdict.

- **The lint ladder is the best design decision in the tool.** "Plausible static
  model → plausible animated model → possible physical object" is the right axis,
  the tiers are honestly costed, and each earned its keep on this asset.
  `--geo-check animation` caught two defects I would otherwise have shipped: the
  bore/gland z-fight, and a dial buried inside its own gauge case after I recessed
  it 2 mm too far.
- **`attach` + charts pay off once you trust them.** The accumulator rode the housing
  roof through four redesigns — rerouted feed line, added bleed valve, moved flange —
  without my touching a placement coordinate once. That is the whole promise of the
  primitive, delivered.
- **Materials-by-name with late `finish` binding is exactly right for a game
  pipeline.** The consumer's palette table owns colour; the model never re-exports
  for a restyle. AF-1 is a bug *in* this system, not an argument against it.
- **Zero-diagnostics is an achievable and motivating target.** That matters more than
  it sounds: it makes the checker something an author drives toward rather than
  something they learn to scroll past. Every false positive (AF-2, AF-3) costs
  disproportionately because it erodes exactly that.

---

## AF-13 — an `angle` track has no stated winding semantics

**Kind:** language/runtime contract · cross-backend correctness · high visual cost

**STATUS — PARTIAL (2026-08-11, `2507a23`).** The browser now interpolates
rotational joint samples by the shortest angular arc, Blender makes every baked
quaternion compatible with the rest pose and its predecessor, and the Rust/GLB
writer canonicalizes quaternion signs. The solar-concentrator fixture pins all
three paths. The runtime failure is fixed; the language-level distinction between
a bounded orientation and an accumulated turn remains unratified.

**Provenance.** Found while authoring
`aitna/eval/programs/solar_concentrator.aitna`: one shared `drive` feeds 36 indexed
two-axis heliostats (72 derived joint DOFs). Each azimuth is the spherical angle of
a vector bisector:

```
let aim_yaw: angle = atan2(bisector_y, bisector_x)
joint azimuth = hinge reflector to:yaw_axis -> yaw = aim_yaw
```

For several instances the physical orientation moves smoothly through the negative
X direction while `atan2` changes representation from just below `+pi` to just
above `-pi`. Those numbers are adjacent orientations but a scalar linear
interpolator reads them as almost a full reverse turn. The field therefore snapped
violently once per loop even though every sampled endpoint was correct. This was
especially misleading because still renders and integer-frame inspection looked
fine.

The same ambiguity appears in quaternion form: `q` and `-q` encode the same
orientation. glTF specifies short-path rotation interpolation, but raw Blender
quaternion F-curves do not repair an opposite-sign key sequence; subframes,
motion blur, retiming, or key reduction could expose the long path.

**Design issue.** “Shortest path” is right for a bounded hinge orientation, but it
is not a universal rule for every `angle`. A spin may intentionally accumulate one
or several complete turns. The type currently says that a quantity is angular but
does not say whether its winding number is meaningful, leaving each backend to
guess from samples and joint kind.

**Proposed direction:**

1. Make interpolation semantics a property of the driven joint/track in the
   normative runtime contract, not a viewer repair. A hinge orientation is circular
   and normally takes the shortest adjacent arc.
2. Preserve explicit winding for continuous spin. This could be derived from the
   `spin` joint kind or represented as an explicit unwrapped/turn-valued track; do
   not silently collapse an authored full revolution because its endpoints agree.
3. Require quaternion-emitting backends to choose a compatible hemisphere from the
   rest pose through every key, even when the target format promises to do so at
   playback.

**Suggested home:** `DECISIONS.md` + animation/runtime spec; keep the committed
cross-backend solar regression as the conformance fixture.

---

## AF-14 — indexed rig composition produces the right machine but cannot explain one generated joint

**Kind:** authoring observability · IR provenance · no new syntax required

**STATUS — OPEN (2026-08-13).** The IDE selected-instance inspector now exists
(`ide/src/main.js`, the "instance" section of the part control panel). Selecting a
generated part shows the provider chain innermost-first (provider head, ordinal,
count), the bound binders, the generated frame and applied placement, and the
sub-shape call's argument bindings, each with a click-to-jump source button. A
part not under a distribution shows nothing extra. The panel reads the Rust
core's opt-in `instance_records` wasm export lazily on selection, cached per
document version, never on the keystroke compile loop.

This closes three of the four asks below. It stays OPEN for the fourth: derived
DOF provenance — the expression chain from `drive` through `aim_yaw` to the two
DOFs — is NOT covered by instance records and NOT part of this slice; it is
AF-15's trace and AF-17's `derive`.

The motivating composition feature succeeded: one authored `heliostat` is nested
under `map` and `place(ring …)`, receives `row_index` and `sector_index`, and preserves
its two live joints. At defaults the result is 36 independently aimed instances and
one top-level `drive` fans out to 72 DOFs. That is exactly the abstraction the asset
needed and is worth protecting.

The hard part was answering a much smaller question: **why is this selected mirror
at this angle?** The generated part/joint id identifies a stamp, and source navigation
can return to the shared combinator or sub-shape declaration, but no author-facing
surface shows:

- the selected stamp's bound `row_index` and `sector_index` — COVERED (`binders[]`);
- the generated placement/frame supplied by the ring — COVERED (`frame_*` / `placement_*`);
- the argument bindings passed into `heliostat` — COVERED (`call_args[]`);
- the expression chain from `drive` through `aim_yaw` / `aim_pitch` to the two
  DOFs — NOT COVERED; this is AF-15's trace and AF-17's `derive`, both still
  unratified.

Debugging therefore meant reconstructing an instance's indices from names, repeating
the math externally, and comparing pictures. That method does not scale to nested
grids, robotic arrays, repeated linkages, or any other indexed rig.

**Proposed fix:** extend the IR's optional authoring/provenance surface with a stable
instance context: combinator binder name, bound index value, source span, generated
local frame, argument bindings, and `derived_from` edges for joint DOFs. The IDE can
then provide a generic selected-instance inspector. Keep it out of geometry identity
and runtime payloads that do not request debug metadata; it is explanation, not new
model semantics.

Do this before adding convenience syntax. The build demonstrated that the current
composition syntax is expressive enough; the missing capability is seeing what it
already means for one generated result.

**Suggested home:** `TODO.md` for additive IR debug metadata + IDE inspector.

---

## AF-15 — there is no generic trace for “this derived value over that driver”

**Kind:** tooling gap · animation debugging · broadly applicable

**STATUS — OPEN (2026-08-11).**

AF-14 explains one generated instance at one pose. The adjacent missing tool is a
time/domain view. The solar flip would have been obvious in a plot of one selected
joint's raw DOF against `drive`: a smooth physical motion with a numeric jump from
`+pi` to `-pi`. Instead it was discovered only by watching a large animated field,
then narrowing browser, WASM/GLB, and Blender behavior by hand.

This need is not optics-specific. The same question occurs for cams, easing curves,
linkages, indexed delays, travel paths, material channels, and any coupled param:

> For this selected output, what values does it take over this declared driver
> domain, and which expression produced each value?

**Proposed fix:** a generic trace seam over the existing evaluator/animation sampler,
available to both CLI and IDE. Given a selected authored or generated value and a
driver, return sampled raw values, interpreted pose values, source provenance, and
discontinuity markers. The IDE can render the result as a small plot/table; the CLI
can emit JSON. For vectors and frames, the same data should feed generic arrow/frame
overlays rather than introducing domain-specific ray tooling.

The distinction between **raw** and **interpreted** is important: an `atan2` branch
jump is real in the scalar expression but may be continuous after circular
interpolation. Hiding either side would make the tool unable to explain the exact
class of bug that motivated it.

**Suggested home:** `TODO.md`; build on channel sampling and AF-14 provenance.

---

## AF-16 — a shared mesh buffer moved, but only one primitive's culling bounds moved with it

**Kind:** IDE renderer correctness · visual output falsely implicated authored geometry

**STATUS — DONE (2026-08-10, `c9fde57`).** Every geometry primitive now recomputes
its own bounding box and sphere after the shared position buffer is transformed;
the solar browser regression pins two material primitives per reflector while the
rig is posed and the camera moves.

The reflector is one beveled solid with a galvanized body and a separately finished
optical face. GLB imports it as multiple Three.js primitives that share the same
POSITION buffer. The IDE converts imported Y-up geometry to Aitna's Z-up coordinates
once per shared buffer, correctly avoiding a double transform. It originally
recomputed bounds only on the geometry object that performed that transform.

The later primitive therefore kept its old Y-up bounding volume. Its triangles were
present and correctly posed, but frustum culling sometimes rejected them as the
camera zoomed. The optical face blinked out while the backing remained. This looked
like a bad selector, reversed face, thin-solid problem, or rig error in the source;
none of those was true.

**Tooling lesson:** any importer-side transform deduplicated by a shared attribute
buffer must invalidate derived caches on **every** geometry object that references
that buffer. Visual regressions need camera movement and multi-material fixtures;
a single still image at the default view does not exercise frustum-culling state.

**Suggested home:** discharged by the regression; retain here as authoring evidence
for why render/backend failures must be separated from language failures.

---

## AF-17 — a coupled joint drive is not a named observable derived binding

**Kind:** language/IR design · generic closure binding · rig composition

**STATUS — OPEN (2026-08-11).** The current language can express the behavior, but
lowering retains only the endpoints: a named input `param`, joint-local resolved
values, and `{param → joint ids}` fan-out. The named derivation between them is not
an addressable value.

The solar field made this distinction concrete. Each generated heliostat computes
two meaningful derived signals, `aim_yaw` and `aim_pitch`, from the shared `drive`
plus its closure-bound row and sector indices. Those signals are then consumed by
coupled joint clauses. They have useful names in source, but they are ordinary
`let` values: after lowering there is no stable item that means “the azimuth drive
for row 2, sector 5,” no source-linked dependency expression, and no generic value
for an inspector, trace, exporter, or another composed mechanism to bind.

This is adjacent to an existing, more general design thread rather than a
solar-specific feature:

- `spec/aitna_language_brief_v2_3.md` already defines indexed per-instance DOFs as
  `map count:n of { i -> sub(dof: f(driver, i)) }` and closures as pure functions
  with lexical capture.
- `agent-plans/2026-07-11-collections-and-zip.md` proposes positional product
  destructuring alongside today's legacy sort-role closure binders; the follow-up
  `2026-08-11-closure-context-and-derived-bindings.md` first proposed an explicit
  `context(...)` binder pattern, then withdrew it (v4, §9 J, 2026-08-12). Context
  arrives as ordinary collections and destructures; only the ordinal keeps a
  binder.
- `DEFERRED.md` explicitly parks distribution binder roles beyond `index` and
  `Frame`, with `ratio` and `count` as likely additions.
- `spec/aitna_asset_ir.md` deliberately omits coupled DOF expressions today; a
  different driver value still requires evaluator re-entry.

The concepts should be designed together, but not collapsed. A closure has three
different sources of names:

1. **supplied context** from its combinator (`index`, `frame`, `fraction`, `count`),
   explicitly distinguished from positional product payloads;
2. **lexical capture** from its enclosing scope (the shared `drive`, constants, and
   helper functions);
3. **named derived outputs** produced from those inputs and consumed by a joint or
   another composed value (`aim_yaw`, `aim_pitch`).

Only the first category is supplied by the distribution, through an explicit
`context(role:name)` pattern; ordinary annotations remain type checks. Treating a
drive as another implicit binder would be ambiguous for mechanisms with two angle
drivers and incorrect for distributions that have no canonical driver at all.
Drives should remain explicit named captures/arguments; the generalization is to
let an author deliberately promote a pure typed derivation to a stable named
channel/binding whose dependencies and per-instance context survive lowering.

**Proposed direction:** define a small named observable derived-binding/channel model,
not a solar or joint-only construct. It should preserve a stable authored name,
sort, source span, dependency edges, and the closure instance environment that
specialized it. Joint DOFs can consume such a binding, but so could a material
channel, transform, trace, or future composed closure. Decide separately whether
the runtime representation is a serializable expression subset, sampled data, or
an evaluator-owned handle; AF-14 and AF-15 need the identity and provenance either
way.

**Suggested home:** the new
`agent-plans/2026-08-11-closure-context-and-derived-bindings.md`, which depends on
the collections plan's product destructuring without expanding `zip`'s scope; then
ratify the runtime boundary in `spec/aitna_asset_ir.md`. This likely subsumes the
narrow “named joint drive” idea while preserving the useful distinction between
closure context and an authored driver.

---

## What worked in the solar-concentrator build

- **Indexed composition of rigged sub-shapes delivered its motivating case.** One
  reflector definition, nested row/sector combinators, one shared drive, and 72 live
  joint DOFs worked without flattening the mechanism into copied source.
- **Typed scalar/vector math was sufficient for a nontrivial derived mechanism.** The
  reflection bisector required no privileged solver or callback. The request above
  is for better general observability, not a solar-specific language feature.
- **The same source could become the regression fixture.** Browser pose continuity,
  emitted GLB quaternion continuity, and Blender key continuity now fail against one
  canonical authored example, which was much more effective than synthetic backend-
  specific cases.
- **Iterative visual inspection found failures numeric checks did not.** The culling
  bug and the long-path rotation both had correct-looking authored samples. Render
  inspection plus transform/bounds assertions was necessary to localize them.

---

## AF-18 — the checker accepts two `mirror` spellings that no backend realizes

**Kind:** checker/evaluator divergence · silent geometry loss · found while ratifying
the ordinal law

**STATUS — FIXED for the cycle, one item OPEN (2026-08-12).** Alex ruled: implement
`of [a, b]`, because it is the only tier that varies the PART per side — a `finish`
cycle varies the material and the `i` binder varies the arguments. Both front ends
now cycle the list. What stays open is the second spelling below,
`mirror(axis:x, a)`, which still checks clean and drops the part.

Found while surveying how many spellings select a combinator instance
(`agent-plans/2026-08-11-closure-context-and-derived-bindings.md` §9 J.1). Not an
authoring failure on a real asset; a probe of the selector surface.

`mirror` takes an instance ordinal through `of { i: index -> … }`
(`evaluator.py:3864`). Every other stamper ALSO takes the same ordinal positionally,
as an `of [a, b, …]` cycle (`_of_cycle_items`, `evaluator.py:3559`; `place` uses it at
`:3770`). The checker types a `mirror … of [ … ]` the same way it types the block
form, and accepts it. No backend implements it.

**Repro.**

```aitna
demo = shape {
  part a = box((0,0,0),(0.2,0.2,0.2))
  part pair = mirror(axis:x) of [a, a]     # accepted; realizes in neither backend
}
```

```
$ aitna check mir.aitna
mir.aitna: OK — no diagnostics
$ aitna realize --json mir.aitna
{"aitna_realize":1,"error":"mirror `of` expects a `{ … }` body", …}
```

Python is worse than Rust here. `_call_mirror` falls to
`self.eval(n.pos[0])` (`evaluator.py:3874`) with an empty `n.pos`, so the same source
raises `IndexError` — an internal crash, not an `EvalError` an author can read. (Read
from the source; not run, because the Python geometry path needs Blender.)

A second spelling fails worse. `mirror(axis:x, a)` — the subject as a positional
argument — also checks clean, and `aitna realize` emits NO `pair` part at all. The
geometry is silently dropped:

```
mirror(axis:x) of { a }    parts: a, pair   (pair spans x = -0.20..0.20 — mirrored)
mirror(axis:x, a)          parts: a         (pair is gone, with no diagnostic)
```

**What the survey found about the gap.** The gap was narrower than the first read
suggested. Rust's INSTANCE path already cycled the list: `compile::combinator_of`
accepts `Some("mirror")` with an `ExprKind::List`, so
`mirror(axis:x) of [plain, horned]` over two sub-shapes already realized correctly
in Rust. Two holes remained — the Rust RAW-GEO tier (`eval_mirror_geo` demanded a
closure) and the whole Python side (one site, `evaluator.py:3874`, reached by both
tiers, which is why the reference raised `IndexError` even from `compile_ir`).

**Fixed (2026-08-12).** `_call_mirror` and `eval_mirror_geo` both cycle
`elems[i % len]` for the two instances. A one-entry list gives both sides the same
body; an empty list refuses. Tests: `test_ir.py`
`test_mirror_of_a_list_cycles_the_part_per_side` (the sub-shape tier, per-side part
ids), `eval_geo.rs` `mirror_of_a_list_cycles_the_part_per_side` (the raw-geo tier,
plus the one-entry and empty-list laws), and `test_geo.py`
`test_mirror_of_a_list_varies_the_part_per_side` (the realized geometry: the two
sides differ in z reach only when each takes its own entry). The cheatsheet's mirror
entry now documents three tiers, not two.

**The silent drop is FIXED too (2026-08-12), family-wide.** The survey that followed
this entry found the same hole on `map`, `place` and `chain`, plus the retired
`with { … }` body on every replicator, and Alex ratified the law that closes all of
them: DECISIONS.md, "The body rides `of`; the positional slot is the domain".
`mirror(axis:x, a)` is now `E-ARG` in both front ends. See AF-19 for the measured
table and what shipped.

**Also open, and wider than `mirror`.** An OVER-LONG cycle is silently truncated on
every stamper: `place (ring 2) of [a, b, c]` never mentions `c`. The finish cycle
has `N-MATERIAL-COUNT` for exactly this case. A matching notice for `of [ … ]` would
be consistent, and is deliberately NOT part of this fix, because it belongs to every
stamper rather than to `mirror`.

**Suggested home:** the ordinal law owns the spelling question
(`agent-plans/2026-08-11-closure-context-and-derived-bindings.md` §9 J.1);
`TODO.md` owns the checker/backend fix once the spelling is decided.

---

## AF-19 — "the body rides `of`" is a stated law that nothing enforces

**Kind:** checker gap · silent geometry loss · family-wide (AF-18 is its `mirror` case)

**STATUS — FIXED (2026-08-12).** Alex ratified the law it was always meant to be:
DECISIONS.md, "The body rides `of`; the positional slot is the domain". Both front
ends now refuse a positional body (`E-ARG`) and the retired `with { … }` body
(`E-PARSE`). Zero corpus diagnostics over 300 files.

The cheatsheet states the law: `of` is the CONTENT, `with` is an APPLIED RESOURCE,
and every replicator takes its body under `of`. Commit `55b028d` (2026-07-11) moved
every replicator's body from `with { … }` to `of { … }` for exactly this reason.

The checker never learned it. A body supplied POSITIONALLY, or under the retired
`with { … }`, still checks clean on every replicator. Measured with
`aitna check` + `aitna realize` (2026-08-12):

| spelling | check | realize |
|---|---|---|
| `mirror(axis:x, a)` | OK | part silently MISSING |
| `map(count:2, a)` | OK | part silently MISSING |
| `place((ring(count:3, radius:0.5)), a)` | OK | part silently MISSING |
| `chain(count:3, gap:0.1, a)` | OK | part silently MISSING |
| `grid(rows:2, cols:2, gap:0.5, a)` | OK | runtime error |
| `linear(count:3, offset:(0.3,0,0), a)` | OK | runtime error |
| `radial(count:3, radius:0.5, a)` | OK | runtime error, "expected a number, got Geo" |
| `<any replicator> with { a }` | OK | runtime error, "unsupported clause `with`" |

Four silent drops and four unreadable runtime errors, for eight spellings the
reference documentation already calls wrong. The `with { … }` row is the migration's
unfinished half: the docs moved to `of`, and the checker never refused the old form,
so source written before `55b028d` still passes `aitna check` and then builds
nothing.

The cheatsheet also mis-stated its own law until 2026-08-12: it read "there is NO
`of { … }` body block (it's a parse error)", where `55b028d`'s commit message makes
plain it meant `with { … }`. Fixed in the same pass that filed this entry.

**Proposed fix.** One gate on the replication family, in both front ends: a
positional argument whose sort is geometry (`Solid`/`Surface`/`Group`/`Path`), or a
`with { … }` block, is an `E-ARG` naming `of { … }` and `of [ a, b, … ]`. Keep it a
per-head rule rather than a blanket one — each replicator's positional slot has a
declared expected sort, and the error is a BODY sitting in a DOMAIN slot:

- `place` takes a FrameSet, `map` a count or collection, `ring`/`radial`/`grid`/
  `linear`/`chain` their layout numbers. None of them takes a part.
- `group(a)` and `connect a b with strut` are NOT replicators. `group`'s positional
  slot IS its content, and `connect`'s are its endpoints. The gate must not touch
  them.

This NARROWS the accepted language, so it needs a decision record: the frozen
grammar accepts these spellings today. No corpus asset uses one (measured), and
every one of them is already broken at realize, so the narrowing costs an author
nothing that works.

**What shipped (2026-08-12).** The rule is per head, as proposed:

- `mirror` refuses a positional `Solid`/`Surface`/`Path`/`Group`. Its positional
  slot names the PLANE (`mirror(x)`), so the refusal is by sort, not by arity. This
  also catches the piped spelling `cube(1) |> mirror(x)`, where inference injects
  the piped subject as `pos[0]` — that spelling reaches the realizer as "unsupported
  transform 'mirror'", so refusing it is the point, not a casualty.
- The eight stamp heads refuse a positional `Solid`/`Surface`/`Path`. `Group` is
  deliberately absent: a bare frame-laying head types as a Group, so
  `place (radial …) of { … }` passes a Group as its DOMAIN. That was the one false
  positive the first draft produced, caught by grading the corpus rather than by
  reading the rule.
- `with { … }` is refused in the PARSER, where the reference already refused it
  (`parser_postfreeze.py:867`); the Rust port grew the same `ParseError::WithBlock`
  with the identical migration message.

Sites: `checker.py::_inf_Call` + `sem.rs`, both through a new speculative
`_infer_quiet`/`infer_quiet` so the question does not double-report the node's own
errors. Tests: four `NEG` cases plus one `POS` case in `run_tests.py`,
`sem_parity.rs::e_arg_a_replicator_body_must_ride_of` (all eight spellings and four
legal ones).

**It also uncovered a port bug.** Two regression fixtures were written in the
positional spelling. Rewriting them to `of { … }` made `N-MATERIAL-COUNT` stop
firing in Rust while the reference still fired it: `sem.rs::count_of_expr` read the
head off the raw node, and the reference AST FOLDS an `of` clause into the one
`A.Call` where this port wraps it in a `Clause`. So every count-reading notice was
silently dead on the CANONICAL spelling, and the old fixtures hid it. Fixed with a
`clause_base` peel.

**Suggested home:** discharged. AF-18 is the same defect seen through `mirror`
alone, and closes with it.

---

## AF-20 — a part that RIDES a track cannot also DECLARE that it rests on it

**Kind:** expressiveness gap · the author must keep a hand-computed stack height ·
found while re-authoring `gantry_arm` to the seating idiom (2026-08-13)

**STATUS — CLOSED (2026-08-14).** The override is DELIBERATE — see DECISIONS
("A later joint replaces an earlier attach because a joint is a placement law,
not a rider"). Route 1 below is REFUSED: an attach under a joint asserts a fact
that is only true at some DOF values. The residual expressiveness gap (a slide
that seats on one face and travels along another direction) moves to
[agent-plans/2026-08-14-joint-seat-and-travel.md](agent-plans/2026-08-14-joint-seat-and-travel.md);
an eval round decides the spelling.

The cheatsheet is emphatic: "To seat a part ON another part, PREFER `attach` over a
hand-typed `move`." A carriage on a rail is the textbook case — and it is the one
case the language refuses.

`gantry_arm` builds a rail box over `z ∈ [0, 0.1]` and a carriage box over
`z ∈ [0.1, post_top]`. The literal `0.1` appears twice; nothing ties the two. The
carriage also carries `joint rail = slide carriage to:rail_axis`, because it rides
the track. Both facts are true, and only one of them is expressible.

Three routes, all measured on the real asset (2026-08-13):

| route | result |
|---|---|
| model the carriage base-at-origin + `attach carriage to:(planar(normal:(0,0,1)) on rail_track) at:(50%,50%)` | `W-REL-OVERRIDE` — "this attach on 'carriage' is dead code — the joint 'rail' below replaces it". The carriage realizes at `z ∈ [0, 0.15]`: it sinks 0.1 into the rail, and only a LINT says so |
| let the joint seat it: `slide carriage to:rail_axis` with a bare `to:` | a Path/Axis target is PIVOT GEOMETRY and never seats (opsem §5.1; the cheatsheet's "Four joint targets"). The carriage stays where it was built |
| let the joint seat it by a mate: `slide carriage to:rail_axis by:<port>` | an Axis target co-aligns the LINE. A FACE port therefore turns the carriage's underside onto the rail direction — measured: a 0.15-high box realizes 0.15 WIDE in x, rotated a quarter turn. A LINE port (`anchor glide = axis(segment(…))`) is the documented spelling, but bare `by:` reads the SUBJECT's ports only, and a raw local `part` has none: `E-PORT-MISSING` |

The relation resolver is the binding constraint. `analyze_shape_relations`
(`relation_resolution.py`) kills an `attach` whenever ANY later joint names the same
part — it never asks whether that joint actually seats. Here the slide provably does
not seat (it is a Path target), so the attach and the joint describe two independent
facts about the carriage: WHERE it rests, and WHAT it slides along. The resolver
merges them and drops the first.

The same limit holds `conveyor_segment`'s `carrier` at a hand-computed
`carrier_z = housing_height * 0.5 + carrier_height * 0.5`. That asset shows both
sides in one file: its `roller_near`/`roller_far` carry no joint and seat cleanly on
the housing's top face, and its `carrier` cannot, for this reason alone.

**Proposed fix (one of two).**

1. Narrow the override rule. A joint that does NOT seat — `travel`, a Path target,
   an Axis target, a target derived from the subject — must not kill an `attach` on
   the same part. The evaluator already computes exactly this predicate
   (`_joint_target_seats` / `_bare_joint_seats`), so the resolver can ask it. A part
   would then carry at most one SEAT and any number of non-seating DOF, which is
   what the one-seat law already means. This is the smaller change and it makes the
   two statements read as what they are.
2. Or make the seat side of a track mate reachable: let `slide … to:<Axis>
   by:<face port>` seat the face on the LINE without turning the part onto it. This
   is a bigger semantic call (what does a face mate onto a line mean?) and route 1
   does not depend on it.

**Suggested home:** DECISIONS if the current merge is deliberate; TODO if route 1
ships.

---

## AF-21 — a seating `by:` joint cannot read a `.origin` off another anchor (Rust only)

**Kind:** port defect · realize fails, check passes · found beside AF-20 (2026-08-13)

**STATUS — FIXED (2026-08-13), residuals below.** The generic `Env::eval`
`Field` arm now dispatches `.origin`/`.pos` off an evaluated `Val::Frame`,
mirroring the reference's `_ev_FieldAcc` (`rust/aitna-core/src/eval.rs`, the
AF-21 comment; regression `tests/af21_anchor_field_regression.rs`). The r46
eval asset `desk_fan` hit this in the wild hours after filing and now
realizes. Three findings from the fix:

1. The claim below that the bare (no `by:`) form "evaluates and realizes"
   was wrong — it did not crash because `bare_joint_seats` and the pivot
   pass SWALLOW the eval error and default the pivot, silently mis-shifting
   the part. The fix repairs both spellings.
2. RESIDUAL: `.normal`/`.axis`/`.up`/`.right` still evaluate only at the
   joint `to:` top level — the reference's tagged axis triple has no `Val`
   counterpart yet. A nested `deck.normal` inside an expression still
   refuses.
3. The order-sensitivity note below did NOT reproduce at HEAD — both
   checkers report the identical `E-PORT-MISSING` regardless of declaration
   order (`_subject_static_ports` scans the whole body). It needs a concrete
   second repro or it is retracted.

The cheatsheet's winch worked example builds joint geometry from a measured frame:
`anchor top = (planar(normal:(0,0,1)) on post) @ center`, then
`segment(top.origin + …, top.origin + …)`. That works — until the joint that reads
the anchor also SEATS by a `by:` port. Then the Rust core cannot evaluate the field
access at all.

Minimal repro (whole file), `aitna check` VALID, `aitna realize --json`:

```
p8 = shape {
  part base = box((-1, -0.2, 0), (1, 0.2, 0.1))
  anchor deck = (planar(normal: (0, 0, 1)) on base) @ center
  part car = box((-0.2, -0.2, 0), (0.2, 0.2, 0.15))
  anchor track = axis(segment(deck.origin + (-1, 0, 0), deck.origin + (1, 0, 0)))
  joint ride = slide car to:track by:(planar(normal: (0, 0, -1)) on car)
    -> shift: length in 0.1..1 rest: 0.1
}
```

```
{"aitna_realize":1,"error":"cannot evaluate Field(Expr { kind: Name(\"deck\") … }, \"origin\")"}
```

Drop the `by:` clause and the identical `track` anchor evaluates and realizes.
Replace `deck.origin + …` with the two literal points and the identical `by:` seat
evaluates and realizes. Only the pair fails, which points at the mount pass reading
`to:` before the anchor environment carries `deck`.

**Suggested home:** RESEARCH if it is an ordering law the reference shares; TODO as a
port bug otherwise. Note that the reference's own port lookup is DECLARATION-ORDER
sensitive next door to this: `anchor glide = …` written BEFORE `part car` reports
`E-PORT-MISSING`, and the same anchor written AFTER it checks clean — while the seat
is a silent no-op either way, because a raw local `part` has no ports.

---

## AF-22 — a `weld` of a zero-radius ring stacks its copies on one pivot, and the overlap is razor-thin

**Kind:** lint candidate · found by the `head__rotor` diagnosis (2026-08-13)

**STATUS — UNTRIAGED (2026-08-13).**

`desk_fan`'s rotor blades use `place(ring(count:3, radius:0)) of { blade() }` —
the cheatsheet's own "pure rotational fan" idiom — then `weld`. A ring of
radius 0 puts every copy's pivot on ONE exact point, so three thin (0.003)
blades cross there in razor-thin slivers. Both realizers accept it: the
reference's Blender exact solver tolerates the self-crossing join, and the
Rust side's `fold_union` usually cleans it. `desk_fan` is the one corpus case
where the fold's own accumulator re-enters the kernel gate and refuses
(`boolean operand a self-intersects`) — the fold residual is TECH_DEBT's to
fix, but the PATTERN is lint-worthy on its own: a `weld` over coincident
placements manufactures near-degenerate overlap by construction, and the
author gets no signal. A candidate `I-` lint: a `weld` whose placement set has
coincident frames and thin elements.

**Suggested home:** the lint ladder if ratified; otherwise DEFERRED with the
fold_union fix as the trigger.

## AF-23 — I-HOLLOW fires on `shelled ∖ cut`, and tells the author to use `shell`

**Kind:** lint false positive · found in the r48 re-run probe (2026-08-15)

**STATUS — UNTRIAGED (2026-08-15).**

`eval-rounds/r48/periscope_mirror.aitna:39` opens one wall of a SHELLED box —
the exact pattern the cheatsheet recommends:

```
let housing_shell: Solid = box(…) |> shell(wall_t)
part housing = housing_shell ∖ front_cut
```

I-HOLLOW fires on the `∖` and steers "prefer `<outer> |> shell t`" — advice
the author already followed. Mechanism: the 2026-08-15 carve-out (static AABB
containment + concentricity) cannot fold a `shell(…)` operand, so the check
falls back to the old placed-only predicate, which sees two same-head boxes.
The r48 author independently asked for an "open one wall of a shelled box"
recipe; the lint punishing that recipe compounds the gap. Proposed fix:
when the OUTER operand's pipe chain contains `shell`, the lint is silent —
a shelled outer cannot be a hand-rolled hollow. Cheap syntactic check, both
kernels, plus the missing cheatsheet recipe next to the I-HOLLOW note.

---

## AF-24 — `W-ANIM-DEAD` does not look inside a `fn` body

**Kind:** lint false positive · found while porting a generative-art sketch
(2026-08-16) · BOTH kernels (Python `aitna.cli` and `rust` release `aitna check`)

**STATUS — FIXED (2026-08-17).** The reachability walk is now transitive over
`fn` calls, in both kernels. A call head is a plain string (Python `A.Call.head`)
and Rust's `expr_children` omits it (its "trap 1"), so the reference closure never
saw a call site at all. `refgraph.called_names` / `sem.rs::called_names` collect
the heads, `refgraph.fnmap` / `sem.rs::fnmap` map each shape-body `fn` to its
formals and body, and `ref_closure(…, fns=…)` /
`sem.rs::ref_closure_thru_fns` expand a call site into the free names of that
body. The `fn` graph is acyclic, so a `done_fns` guard walks each body once. A
`fn`'s own formals are subtracted: a formal that shadows the animated `param`
leaves the channel dead, which is correct.

A file-scope `fn` is deliberately out of the map. Its body resolves its free
names in FILE scope, so a shape `param` can never be one of them; the only way it
moves a param is through an argument, and the argument sits at the call site,
where the plain walk already reads it. Including file-scope bodies could
therefore only mask a genuinely dead param through a name collision.

Six cases are pinned in each kernel (`run_tests.py` `_anim_cases`, `sem.rs`
`anim_dead_descends_into_a_fn_body`): direct, one hop, two hops, a hop through a
`let`, a `fn` that never names the param, and the shadowing formal — the last two
must STILL report `W-ANIM-DEAD`. Corpus sweep over 634 files: zero movement in
both kernels.

An animated `param` that reaches its transform THROUGH a `fn` call is reported
as dead. Minimal repro:

```
c = shape {
  param phase: angle in 0..tau = 0
  fn dx(): distance = cos(phase)
  part p = sphere(0.2) |> move((dx(), 0, 0))
  animate phase loop
}
```

Both kernels say `W-ANIM-DEAD: animate 'phase' drives nothing`. The same
program with the body inlined (`move((cos(phase), 0, 0))`) is clean, and
reports `W-ANIM-PERIOD` instead. So the reachability walk for `W-ANIM-DEAD`
scans part/anchor/joint/transform expressions but does not descend into the
body of a `fn` those expressions call.

This punishes the `fn` factoring the cheatsheet asks for (§"REACH FOR IT ON
REPEATED STAGES", and AF-9 on the docs routing authors away from `fn`). An
author who obeys the advice gets a lint that says the animation has no effect,
which is false — the rig does animate.

Proposed fix: make the `W-ANIM-DEAD` reachability walk transitive over `fn`
calls. Collect the free names of each `fn` body once, then treat a call site as
referencing that set. A `fn` graph is acyclic (no recursion), so a single
fixpoint pass over the file's `fn`s is enough, and it costs nothing at check
time. Add the repro above to the diagnostics suite in both kernels.

---

## AF-25 — a bound point list reaches no constructor: two refuse it loudly, two accept it and crash

**Kind:** first-classness gap · found while porting a generative-art sketch
(2026-08-16) · BOTH kernels (Python `aitna.cli` and `rust` release `aitna check`)

**STATUS — HALF FIXED (2026-12-29).** `group(v)`, `polygon(v)`, `weld(v)` and `weld(group(v))` of a named
list check and build in both kernels: Rust now follows the name to the list. Two forms stay OPEN:

- `<layout> … of v`. The checkers accept it, Rust stops, and the reference builds another part than
  for `of [a, b]`. It should cycle `v`, by the naming law. The fix is wide: about a dozen readers in the
  checkers and the harvest of jointed copies test for a list literal.
- `catmull(v)`, `polyline(v)` and `loft(v)`. The checkers refuse them on purpose, so to accept them is a
  change of the language. `agent-plans/2026-08-16-value-returning-map.md` owns it.

The text below is from 2026-08-17, before the evaluator of the reference could read a named list.

**STATUS — UNTRIAGED (2026-08-16); RE-SCOPED 2026-08-17.** Two corrections from
a red-team of `agent-plans/2026-08-16-value-returning-map.md`, which carries the
fix as its build step 6:

1. **The original title had the `polygon`/`group` half backwards.** They do not
   demonstrate the correct behaviour. They accept a bound list at CHECK time and
   die at BUILD time, which is the worse failure — see the measurements below.
   All four constructors are broken; two are broken loudly and two silently.
2. **The fix is NOT separable, and the ordering is the opposite of what this
   entry first said.** Moving `catmull`/`polyline` to a sort test BEFORE the
   evaluators can build and consume a value list would convert their clean
   `E-ARG` into a second silent build crash — exactly the state `polygon` is in
   now. It lands AFTER the value-list evaluator work (that plan's steps 3 to 5)
   and TOGETHER with the reverse fix on `polygon`/`group`.

The cheatsheet calls `[…]` a "list — variable ordered collection", which reads as
a first-class value. For two path constructors it is not one. A `let`-bound list
of the SAME literal points is refused:

```
e = shape {
  let r = 0.4
  let pts = [(r,0,0), (0,r,0.2), (-r,0,0.4)]
  part rail = sweep(disc(0.02)) along (catmull(pts))   # E-ARG
}
```

`polyline` fails the same way as `catmull`. `polygon(pts)` and `group(items)`
accept the identical binding and are VALID — and then fail at build (measured
2026-08-17):

```
part face = polygon(pts) |> extrude(0.02)
  aitna check   → OK, both kernels
  aitna realize → polygon needs a point list: polygon [p0, p1, …]

part x = group(items)
  aitna check   → OK, both kernels
  aitna realize → cannot evaluate List([...])
```

So no constructor in the language reads a computed point list. Two say so at
check time and two do not.

Mechanism: `checker.py:6004` gates on `isinstance(e.pos[0], A.ListLit)` — a
SYNTACTIC test on the AST node, not a sort test. The useful checks it guards
(at least 2 points; each point a `VEC`/`POINT`) sit inside the `else` branch,
so they are reachable only through a literal.

Cost to an author: a point list a `fn` or a `let` computes cannot reach a rail.
That blocks the ordinary parametric-path idiom the cheatsheet itself teaches
("Points may be COMPUTED, not just literals"), the moment the author factors the
list out of the call site.

Proposed fix: gate on the SORT, not the node. Accept any expression whose type is
a list of `VEC`/`POINT`, and move the arity and element checks to that type
(a literal keeps its exact per-item spans for the diagnostic). Both kernels, all
FOUR constructors, and only once the evaluators can consume a value list.

This is the same defect class as `AF-29` (a seat subject tested by its AST node
rather than its binding) and it is the third and last known site: a syntactic
test standing where a semantic one belongs. `AF-29` shipped its two sites in
2026-08-17; this one waits on the evaluator work because, unlike a seat subject,
there is no correct answer for the checker to accept yet.

---

## AF-26 — `map` is a one-way valve: values go in, only geometry comes out

**Kind:** language-surface gap, and a checked-clean-died-at-eval hole ·
found while porting a generative-art sketch (2026-08-16) · both kernels

**STATUS — UNTRIAGED (2026-08-16).** A design thread now carries the fix:
`agent-plans/2026-08-16-value-returning-map.md`.

The cheatsheet documents three `map` modes, and the third is the value functor:
"`map(coll) of { x -> f(x) }` = element-wise over a COLLECTION (closure gets
each VALUE)". `checker.py:6588` states the same law — "`map` is the value
functor; `place` poses". An author reads that and expects a `map` to return a
list of whatever the body makes. It does not. A `map` can only make geometry.

### What an author cannot write

No expression in the language builds a list of VALUES:

```
let pts = map(count: 10000) of { i: index -> point(px(i), py(i), 0) }
part rail = sweep(disc(0.02)) along (catmull(pts))
```

So every constructor that eats a list of values — `catmull`, `polyline`,
`polygon` — takes only a list a person typed out by hand. The cheatsheet
teaches the opposite ("Points may be COMPUTED, not just literals"), and it is
right about one point at a time and wrong about the list. This is what blocks
an ordinary parametric rail: a helix of 40 points, a computed profile, a
sampled curve. (`AF-25` blocks the same idiom one step earlier, at the call.)

### Three layers disagree, and nothing catches it

| Layer | Behaviour | Evidence |
|---|---|---|
| Cheatsheet | ~~promises the value functor~~ — SUPERSEDED 2026-08-17: it describes the DOMAIN, not the codomain, and its worked example is geometry. The case rests on the checker's behaviour alone. | "closure gets each VALUE" |
| Checker (both kernels) | ACCEPTS a value body, types it `Group(τ)` | `checker.py:6623` returns `group_of(elem, UNIFORM)`; `elem` is whatever `_block_elem` infers |
| Rust realizer | refuses or crashes | `eval.rs:2295` refuses the collection form; `eval.rs:308` dies "expected geometry, got Num(0.1)"; `eval.rs:1223` cannot evaluate a bare list of numbers |
| Python realizer | half works | `_map_over` (`bpy/evaluator.py:3913`) is sort-agnostic — it collects `self.eval(closure.body)` at any sort — but only the collection form reaches it; the count form goes to `_stamp`, which builds geometry |

Reproductions, all VALID in BOTH checkers today:

```
m6 = shape { part x = map(count: 3) of { i: index -> i * 0.1 } }
```
A `part` whose body is a list of NUMBERS. `python3 -m aitna.cli` and
`aitna check` both report no diagnostics. `aitna realize` reports
`expected geometry, got Num(0.1)`.

```
m3 = shape {
  let base = [0.05, 0.09]
  let big  = map(base) of { r -> r * 2 }
  part x = map(big) of { r -> cyl(r, 0.4) |> move((r*8, 0, 0)) }
}
```
VALID; `aitna realize` reports `cannot evaluate List([...])`.

The corpus never exercises the mode (`grep "map(\["` over `aitna/eval`,
`aitna/assets`, `aitna/gallery` finds nothing), which is why the hole survived:
a documented construct with no user and no gate.

### Two defects, one small and one large

1. **The E-SORT hole is a bug, and it is separable.** A `part` must hold a
   `Shape`. A `Group` of numbers is not one. Both checkers must refuse it. That
   change needs no new capability and turns today's silent realizer crash into a
   diagnostic.
2. **The missing capability is the value codomain.** `Group(τ)` is already
   generic in `τ` in the type layer (`types.py:109`), so the type system is
   ready. The realizers are not: Rust `Val` (`eval.rs:242`) has no list variant
   at all, and a value list has no representation to be carried in.

The plan file owns the second one, including which consumers demand
`τ <: Shape` and which take any homogeneous `τ`.

---

## AF-27 — the rotation gate refuses `rotz(f * tau)`, the fix its own message prescribes

**Kind:** self-contradicting diagnostic · found by a kind-arithmetic trial
(2026-08-17) · BOTH kernels · PRE-EXISTING, not caused by the 2026-08-17
ordinal-erasure change

**STATUS — FIXED (2026-08-17).** Alex ruled that the constants must carry the
correct kind. Both kernels now read `units.CONST_KINDS` / `units::const_kind`
from general inference, so `tau`/`pi`/`π`/`τ` infer `Angle` and the growth
constants stay `Scalar`. See `DECISIONS.md`, "A named constant carries its
numeric KIND". The proposed fix below is what shipped, measurements included.
The `Index / Count → Ratio` rule this entry blocked is now unblocked.

```
t5 = shape {
  param f: ratio in 0..1 = 0.25
  part p = cube(0.1) |> rotz(f * tau)
}
```

```
E-SORT 'rotz' rotates — its argument is an angle (radians), not a Ratio;
       a fraction needs an explicit turn: `rotz (frac * tau)`
```

The author wrote `frac * tau`. The message asks for `frac * tau`. There is no
edit that satisfies it except abandoning the `ratio` kind on `f`.

Mechanism: the named circle constants have no numeric kind in general
inference. `_inf_Name` (`checker.py:4646`) returns `T(SCALAR)` for every member
of `CONSTS`, so `tau` is a `Scalar`, `Ratio × Scalar = Ratio` holds the kind,
and the gate at `checker.py:6074` (which refuses `DISTANCE`/`LENGTH`/`RATIO`)
fires on the corrected program.

`units.py::CONST_KINDS` ALREADY records the right answer — `pi`/`π`/`tau`/`τ`
are `"angle"`, the growth constants are unitless — and its own comment states
the consequence it wants ("`phase / tau` is angle/angle → a ratio — the
block_and_tackle idiom"). Only `dof_expr_kind` reads that table. General
inference does not. So the two deciders disagree, which is the exact failure
mode rule 4 of the 2026-07-29 numeric-sort decision exists to prevent.

**Proposed fix.** `_inf_Name` reads `units.CONST_KINDS` for a `CONSTS` member
and mints `Angle` for the circle constants, `Scalar` for the rest. The Rust
`sem.rs` arm takes the same change off `units.rs`. One table, one decision
point — rule 4 applied to a site that predates it.

**Measured (2026-08-17, trial patch, Python kernel):**
- corpus and conformance diagnostics over 634 sources: ZERO moved.
- `python3 -m aitna.run_tests`: one row moves — `0..(tau/2)` infers its Range
  element as `Angle` instead of `Scalar`, with no new diagnostic. That reads as
  a correction, not a regression: `0..(tau/2)` is an angle range, and it is the
  domain spelling `param x: angle in 0..tau` already uses. The test pins the
  weaker answer and would be re-pinned deliberately.
- `rotz(f * tau)` and `rotz(i / n * tau)` both go clean; `rotz(i / n)` still
  fires, which is the case the gate is for.

**Blocks:** the `Index / Count → Ratio` proposal left open in `DECISIONS.md`
("An ORDINAL under arithmetic is a MEASURE", 2026-08-17). Until the constants
carry their kind, that rule turns `rotz(i / n * tau)` — a correct program —
into an E-SORT.

---

## AF-28 — `param r: Distance` is legal per the grammar spec and the reference parser refuses it

**Kind:** three-way parser divergence, against the spec · found by a grammar
review of the `Group<τ>` proposal (2026-08-17) · PRE-EXISTING, unrelated to that
proposal

**STATUS — FIXED for the case-insensitivity half (2026-08-17); a second,
narrower divergence found on the way stays OPEN (below).**

`spec/GRAMMAR_SPEC.md:429` states the rule and gives this exact example:

```
kind_name ::= IDENT | SORT   (* … sort names are case-insensitive, so
                                `param r: Distance` is legal *)
```

Measured:

```
q = shape {
  param r: Distance in 0.1..1 = 0.3
  part x = cyl(r, 0.4)
}
```

| Front end | Verdict |
|---|---|
| RD (`aitna/parser_postfreeze.py`, the reference) | `E-PARSE 2:12 expected IDENT, got 'Distance'` |
| PEG (`grammar_freeze/grammar_peg.py`) | accepts |
| Rust (`rust/aitna-core/src/parser.rs`) | accepts |

So the reference implementation refuses what the normative grammar blesses, and
two of the three front ends disagree with it. The lowercase `param r: distance`
works everywhere.

Why the harness is green: no corpus asset writes a capitalized `param` kind
(measured — `grep "param [a-z_]*: [A-Z]"` over `aitna/eval`, `aitna/assets` and
`aitna/gallery` finds nothing), and `same_source_equiv` grades the three front
ends over the corpus. A divergence the corpus never writes is invisible to it.
This is the same blind spot `TECH_DEBT.md` records for the E-tier diagnostic
filter, in a different layer.

Cost to an author: the spec says one thing and `python3 -m aitna.cli` says
another, with a parse error that names no fix. An agent author who reads the
grammar spec — which the repo asks porters to treat as normative — writes the
form the reference rejects.

**The Rust side was worse than "accepts".** It parsed the capitalized spelling
and then bound the WRONG kind: `param_kind_sort` matched the lowercase word only
and fell back to `Scalar`. Measured through a kind-aware gate — the charted `at:`
slot — `param r: distance` fired `E-SORT` and `param r: Distance` was silent. So
the spec-blessed spelling silently lost its kind, which is the failure mode this
repo likes least.

**FIXED (2026-08-17), all three layers.** The RD parser reads `kind_name ::=
IDENT | SORT` (`parser_postfreeze.py::parse_param`), and both checkers normalize
the case before the lookup (`Checker._param_kind_key`,
`sem.rs::param_kind_sort_opt`). `param r: Distance` and `param r: distance` now
bind the same kind and fire the same gate in both kernels. The "unknown kind"
message echoes the author's own spelling rather than the normalized one.

**STILL OPEN — the Rust checker has no unknown-kind gate at all.** `param r:
blorp` is `E-SORT: unknown kind 'blorp'` in Python and SILENT in Rust
(`grep -c "unknown kind" sem.rs` → 0), because `param_kind_sort` falls back to
`Scalar` for any unrecognized word. That predates this entry and is independent
of case: a typo'd kind binds `Scalar` and the param survives with no diagnostic.
It belongs with the E-tier diagnostic-parity filter in `TECH_DEBT.md`, which is
why the harness never saw it — `E-SORT` IS one of the four `SEM_CODES`, but no
corpus asset writes a bad kind, so the multiset guard has nothing to compare.

---

## AF-29 — a seat subject is checked by its AST NODE, not by what it names

**Kind:** two defects, one root · found while reviewing the value-map plan
(2026-08-17) · BOTH kernels

**STATUS — FIXED (2026-08-17).** Both sites now test the binding role. The
proposed fix below is what shipped.

`attach` and `joint` both SEAT a subject. Both gated that subject on the AST node
kind and neither asked what the name resolves to.

```
checker.py  if not isinstance(st.shape, (A.Name, A.Call)):  → E-REL-SUBJECT
sem.rs      } else if !matches!(&subject.kind, ExprKind::Name(_) | ExprKind::Call{..}) {
```

A bare `n` IS an `A.Name`, so it passed whatever it was bound to. This is the
same defect class as `AF-25`, where `catmull` tests `isinstance(e.pos[0],
A.ListLit)` instead of the sort: a syntactic test where a semantic one belongs.

### The two defects differ in severity

**`attach` — the law existed, at the wrong layer.**

```
mt1 = shape {
  let n = 0.1
  part b = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))
  surface top = planar(normal:(0,0,1)) on b
  attach n to:(top) at:(0.5,0.5)
}
```

VALID in both checkers. The real rule lived in the evaluators — `compile.rs:2570`
and `bpy/evaluator.py:5385`, both "attach must name an already-declared part" —
so an author got a build-time SKIP instead of a check-time error. And the wire
came out inconsistent: the relation graph is built from the AST, so the edge was
emitted for the statement the evaluator declined.

```
edges: [{"child": "n", "kind": "attach", "parent": "b"}]
skips: ["mt1:attach@5: EvalError: attach must name an already-declared part"]
```

A `Shape` was not enough either: `let lid = cube(0.2)` — a good Solid — skipped
with the identical error. The law is about the relation graph, not the sort.

**`joint` — no law anywhere, and it reached the rig.** `check_joint` gated the
`by:` branch and the instance-call branch and left a plain `A.Name` subject
unchecked, and no evaluator guard existed:

```
joint sw = hinge n to:(piv) -> a: angle in -1..1 rest: 0
```

VALID in both kernels, and it compiled to a fully formed rig node with
`skips: []` — a hinge actuating a number, in the IR wire and the GLB skeleton.

### The fix

One predicate, `_check_seat_subject` / `check_seat_subject`, at both sites. A
`Name` subject must resolve to a binding whose ROLE is `part`; a `shape` role is
an instance seat and is legal only with `by:`, the law the instance-call arm
already stated. Everything else is `E-REL-SUBJECT`, naming what the subject
actually is.

The role table is pre-bound for the whole shape body (`checker.py`'s prebind
loop), so a FORWARD reference still resolves — `attach lid …` above
`part lid = …` stays VALID, which the tests pin in both kernels.

`is_shape` is deliberately NOT the predicate. These constructs need a PART, which
is stricter than a geometric value.

### Measured

Every seat subject in the corpus, by role: `joint` 242 `part` without `by:`, 10
`part` with `by:`, 2 `shape` with `by:` (the sub-shape instance seats in
`crane_cab_pillar` and `harbor_searchlight`); `attach` 35 `part` without `by:`,
24 `part` with `by:`. No other role appears, and the sweep over 634 corpus and
conformance sources moved ZERO diagnostics.

---

## AF-30 — the binding-shadow battery skipped every FILE-SCOPE binder, including the import alias

**Kind:** a documented invariant the code never held · found 2026-08-17 while
checking whether an import alias can shadow a primitive · BOTH kernels

**STATUS — FIXED (2026-08-17).**

An import alias could take the name of a builtin, silently:

```
import "lib/kit" as cube
w = shape { part p = cube(0.2) }     # VALID — `cube` now means the module
```

Investigating that showed the gap is not about imports. **No file-scope binder
ran the shadow battery.** `let cube = 0.2`, `fn cube(…)`, `cube = shape { … }`
and the import alias were all silent at file scope, while the identical name
inside a shape body warned `W-SHADOW-HEAD`. `run` called `_reserved_bind` — the
hard reserved-word check — and stopped there; the import called neither.

### Two documents already claimed the invariant

`RESEARCH.md:516`, under the heading "Binding-shadow lints run at EVERY binding
site": "runs recursively at **top-level statements**, fn & closure PARAMS, and
block-local let/fn". `checker.py`'s comment above `_shadow_head` says the same:
"All applied at EVERY binding site through `_flag_binding_shadows` — **top-level
statements**, …". Neither was true.

A Rust test pinned the real behaviour as `toplevel_binding_is_exempt_from_shadow`
— but its own comment gives the reason as "matching the reference's `run`", so it
was a PORT-FIDELITY pin, not a ruling. No `DECISIONS.md` or `DEFERRED.md` entry
ever argued for an exemption. The port faithfully reproduced a drift and then
pinned it, which is how a stated law stays false for as long as nobody writes the
one-line probe.

### The fix

Every file-scope binder — import alias, top-level `let`, `fn`, `shape` — now
calls `_flag_binding_shadows` / `flag_binding_shadows`, the SAME helper a
shape-body member calls. Not a new check: one call site per binder, no per-site
subset, which is the only arrangement that cannot drift again. The helper's
existing `self.library` gate still stops the nudges at the import boundary, so a
library's own names are not warned about — that boundary was already right.

Severity matches a shape-body member exactly: `W-SHADOW-HEAD` for an operator
name, `W-NAME-CONST` for a constant, `W-RESULT-NAME` for `result`,
`I-LABEL-NAME` for a conventional argument label, and the hard reserved-word
error unchanged. Raising any of those to `E-` would be a separate ruling that
moves every binding site, not only file scope.

The Rust test is reversed and renamed `toplevel_binding_runs_the_shadow_battery`,
carrying the reason above so the next reader does not restore the exemption.

### Measured

Corpus and conformance sweep, 634 sources, against the pre-session baseline:
**2 rows move, and they are the same asset twice** —
`aitna/eval/programs/chain_tentacle.aitna:10` and its flat conformance twin,
where `segment = shape { … }` shadows the `segment(a, b)` primitive. That is a
genuine collision the lint is built for: line 24 calls `segment(bend: …)`, which
resolves to the shape by declared-wins, and a reader has no way to tell from the
call site. The corpus already carried two `W-SHADOW-HEAD` rows before this
change, so a third is consistent rather than novel.

**The corpus asset is RENAMED (2026-08-17, a separate commit).** `segment` →
`tentacle_segment`, because "allowed" is not the same as "clear": the call site
`segment(bend: …)` reads exactly like the primitive and only the declaration
tells a reader otherwise. The rename moved four things, all reviewed: the source
and its flat conformance twin (`gen_conformance.py --update`), the registration
in `test_ir_wire_postfreeze.py`, and the golden `ir_wire_postfreeze/segment.ir.json`
→ `tentacle_segment.ir.json`. That golden's content diff is the shape identity
string plus `source_ref` line numbers shifted by the two comment lines the rename
added — no geometry and no rig moved. The corpus is back to ZERO diagnostic
movement against the pre-session baseline.

`test_ir_wire_postfreeze` was NOT in `python3 -m aitna.tests` — only
`test_ir_wire` was — so the rename passed the standard gate and failed the
post-freeze wire suite, which had to be run by hand. That is the hazard
`CLAUDE.md` already names ("a suite left out of a session's habit is how
`test_ir` silently broke"), and it was live in a second suite. **FIXED
2026-08-17**: the suite is in the gate (91 assets, ~3 s of a ~58 s run), the
`CLAUDE.md` command table lists it, and `tests.py`'s docstring now opens with
"NOTHING IS OPTIONAL". Verified by corrupting a golden and confirming the gate
exits 1.

---

## AF-31 — nothing holds a caller to a `param` domain or to a `where`

**Kind:** silent acceptance · found while the mechanism library took its sizes
as parameters (2026-12-28) · BOTH kernels

**STATUS — FIXED (2026-12-29); Alex approved the error.** A value outside the kind, the domain or
a `where` of the shape is `E-CONSTR`, as the spec says (opsem section 11). The checker asks where the
argument is a constant. The build asks for each other argument, for each copy of a `map` and for each
sample of a clip. `aitna export glb --params` and `aitna review --params` ask too. RESEARCH, "A domain
refused by the build finds wrong programs", has what it found. The table of cases for both kernels is
`rust/aitna-core/tests/param_domain_cases.json`.

```
u = shape {
  param w: distance in 0.1..0.5 = 0.2
  param bend: angle in 0..2 = 0.5
  where bend < w * 5
  part a = cube(w)
  part b = cube(w) |> move((0, 0, 1))
  anchor ax = axis(segment((-1, 0, 0), (1, 0, 0)))
  joint j = hinge b to:ax -> q = bend
}
top = shape {
  part x = u(w: 0.1, bend: 0.9)   # breaks the `where`: 0.9 < 0.5 is false
  part y = u(w: 0.9)              # outside the domain 0.1..0.5
}
```

`python3 -m aitna.cli` prints `VALID (no diagnostics)`, and `aitna check` prints
`OK — no diagnostics`. Both kernels fold a `where` at the shape's OWN defaults
only (`W-WHERE-REST`). The checker compares a domain with the shape's own
default only. An instance call reaches neither test.

**What it costs.** The author of a library cannot refuse a bad size. A `where`
in a library shape reads as a guard and guards nothing.

**What the mechanism library does instead.** It derives. Each clear range is a
`let` over the sizes, and the shape clamps the motion into it:
`let held_bend: angle = min(max(bend, -dip), pi + dip)`. The mechanism then
cannot collide with itself at any `bend`. The cost is a slider that stops acting
before its end, with no message.

**Proposed fix.** At an instance call whose arguments fold to constants, fold the
callee's domains and its `where` predicates in the call's environment, and raise
an error on a false one. `_scalar_folder` already does this at the defaults.

---

## AF-32 — a domain may read a size, but a slider does not follow it

**Kind:** two readers of one domain disagree · found with AF-31 (2026-12-28)

**STATUS — OPEN, untriaged.**

```
u = shape {
  param w: distance in 0.1..0.5 = 0.2
  let hi: angle = w * 5
  param bend: angle in 0..hi = 0.5
  part a = cube(w)
  part b = cube(w) |> move((0, 0, 1))
  anchor ax = axis(segment((-1, 0, 0), (1, 0, 0)))
  joint j = hinge b to:ax -> q = bend
}
top = shape { part x = u(w: 0.1, bend: 0.9) }
```

The checker accepts the domain `0..hi`. The joint of the instance carries the
domain `(0, 0.5)`, so it does follow `w`. But `evaluator.shape_params`, which
feeds a slider and the domain sweep of `W-CLASH`, evaluates the domain at the
DEFAULT sizes, so it answers `(0, 1)` at every `w`. And `bend: 0.9` is accepted
(AF-31). This is the spelling an author wants for "the swing range follows from
the sizes". It is not usable until the readers agree and a value is held to it.

---

## AF-33 — a shape cannot take a `Material` as a parameter

**Kind:** missing parameter kind, and a checker that disagrees with the evaluator
· found with AF-31 (2026-12-28)

**STATUS — OPEN, untriaged.**

`param coat: Material = steel` is `E-SORT` (unknown kind). The nearest spelling
is a choice of names:

```
let steel: Material = material(base_colour: (0.6, 0.6, 0.6), metallic: 1)
let brass: Material = material(base_colour: (0.8, 0.6, 0.2), metallic: 1)
u = shape {
  param w: distance in 0.1..0.5 = 0.2
  param coat: choice in <steel, brass> = steel
  part a = cube(w)
  finish a with:coat
}
top = shape { part x = u(coat: brass) }
```

Both checkers refuse it: "`with:` must be a Material or Texture, got Scalar".
The Python evaluator, given the same program, paints `brass`.

**The spelling that works** is the composition-site finish: `part hinge =
clevis()`, then `finish hinge.bracket with:brass`. It needs no parameter, it
takes any material, and the mechanism library documents it. The gap that stays:
one argument cannot recolour several parts, and `attach clevis()` with no name
gives the author no obvious handle to finish.

**Proposed fix.** Type a `choice` parameter by the sort of its items.

---

## AF-34 — the mechanism tier cannot see a pin that is wider than its bore

**Kind:** false negative in the build-tier review · found by breaking the clevis
on purpose (2026-12-28) · the Python review

**STATUS — OPEN.** The first half is `I-OVERSEAT` (DEFERRED), whose trigger
fired on 2026-08-18. This entry adds the repro and the second half.

**1. A jointed pair that overlaps AT REST has no rule.** `clash_advisories`
skips it ("interpenetrates at rest — W-OVERLAP's job"), and `overlap_pairs`
asks unrelated pairs only. In `clevis_hinge.aitna`, replace the bore radius
`pin_radius + clearance` with `pin_radius - 0.001`. The knuckle is then cut into
by the pin at every pose, and the mechanism tier raises nothing. A tongue wider
than its fork is silent for the same reason.

**2. `_surface_probes` puts points where there is no surface — FIXED by #69,** which
measures on the real triangles and has no such function. It fanned each
polygon from its first vertex. The end face of a bored knuckle is one polygon
with a hole, so some of its "surface" points lie inside the bore, where the pin
is. `clash_advisories` then measures an overlap at rest that does not exist, and
skips the pair for the whole sweep. `Mesh.calc_loop_triangles` gives the real
triangulation.

The same points also INVENT a clash: as a block moves along its rail, a phantom
point in the bore comes near the rail's surface and reads as shallow penetration.
`rail_carriage` at some sizes raises `W-CLASH` with a depth near 0.0004 this way.
With points off `calc_loop_triangles`, the same rule raises nothing.

**3. `_probe_depth` trusts one parity ray — FIXED by #69,** which confirms a point with
the winding number. A ray that grazes an edge miscounts,
and a point far from the solid then reads as inside it (measured: a point 0.37
below a link, depth 0.00007).

**4. `W-SEAT` compared a POSED part with an UNPOSED pivot — FIXED (2026-12-28), both
kernels.** The rule read the part's bounds after the rest pose and the pivot before it,
so a joint fired as soon as its parent rested away from 0. Both sides are now read at
zero DOF. Five false warnings go away in the corpus goldens (`chain_tentacle` 2, `frigate`,
`mining_crawler`, `tentacle_lash`, and `maintenance_gantry` never gets one). One TRUE
warning appears: `work_lamp`'s head was drawn at the origin, 0.37 from its hinge, and
the folded rest pose hid that. The rule still says "the part carries no seat" without
a look at the seat, so a part that turns about a far centre on purpose always fires
(`rail_carriage`'s `on_curve`, `cleat_belt`).

`aitna/bpy/test_mechanisms.py` measures every pair itself for these reasons.
**Do not read zero warnings at the mechanism tier as proof of clearance.** A port
of `W-CLASH` to Rust should not copy points 2 and 3.

---

## AF-35 — a payload on a moving port was placed, but it did not ride

**Kind:** a specified limit that no diagnostic reported · found when one library
mechanism was attached to the `pad` of another (2026-12-28) · BOTH kernels

**STATUS — FIXED (2026-12-28).** Alex ruled that a payload rides the port it is
attached to, and that a joint on a whole assembly carries the joints inside it. The law
is in the operational semantics (section 5, "A port carries"), the reason in DECISIONS.
`port_carry_probe.aitna` holds one member per case.

```
import "rail_slide" as rs
top = shape {
  param s: ratio in 0..1 = 0.4
  part g = rs.guide(travel: s)
  part knob = cube(0.02)
  attach knob to:g.pad      # rides the carriage now
}
```

**The assembly half.** In `joint r = slide arm to:rail -> s = run`, with `arm` an
instance that has a hinge inside, the bracket used to slide and the tongue stayed.
`maintenance_gantry` had the defect: `slew` turned the crane's head, and the boom did
not follow. The root joints of an instance now ride the joint on the instance. Two
goldens moved, with Alex's approval: `maintenance_gantry` (joint parents) and
`parts_drawer` (the `parent_joint` record).

Eight `geo_review` goldens moved too, with Alex's approval: `maintenance_gantry` in each
of the three tiers, and `chain_tentacle`, `frigate`, `mining_crawler`, `tentacle_lash` and
`work_lamp` in the animation tier (AF-34, point 4). The gantry's
mechanism record also shows a true overlap: the flap is 0.035 deep in `bracket_stem` at
rest and 0.038 at the end of its swing. Both kernels report it.

One `mesh_equiv` golden moved as well, with Alex's approval: `maintenance_gantry`, the part
`upper__arm__service__inspection_flap`. The old golden held the flap 1.2 above its
bracket, where the defect left it. Both kernels now put it on the bracket.

The head of `work_lamp` was 0.37 from its hinge, and the flap of `maintenance_gantry` cut
into its bracket. Both assets have a new design (2026-12-28), and neither fault is left.

**OPEN, and silent:** a port that is hand-built from literals names no part, so
its payload stays with the instance as a whole. No diagnostic says so.

---

## AF-36 — a joint does not see a driver that is read inside a `fn` body

**Kind:** silent loss of a driver, the same root as AF-24 · found while
`cleat_belt` was written (2026-12-28)

**STATUS — FIXED (2026-12-28), both kernels.** The driver closure of a joint, of an
instance argument and of a material reads the body of each `fn` that the shape declares.
AF-50 is the same loss for a `let` in a block.

```
belt = shape {
  param drive: ratio in 0..1 = 0
  fn along_rail(n: index): ratio = mod(drive + n / 6, 1)
  part lead = cleat(station: along_rail(0))   # the joint of `cleat` reads `station`
}
```

`assembly_drivers` does not list `drive`, because `ref_closure` does not enter the
body of `along_rail`. The joint then counts as undriven: the mechanism tier sweeps
each cleat alone over its whole domain and reports clashes that no user can reach.
Pass the driver as an argument, `along_rail(drive)`, and it is found.

---

## AF-37 — `aitna check` and `aitna review` did not read `# aitna-ignore`

**Kind:** a silent ignore, Rust only · found with `mechanism_chain` (2026-12-28), and again with the
speedway (2026-12-29)

**STATUS — FIXED (2026-12-29).** The cheatsheet documents the directive, and the Python kernel obeyed it. The Rust
kernel had it only in the text of a message. So the CLI and the IDE printed 310 rows for `speedway.aitna`
where the reference prints one. `suppress.rs` is the one reader now. The checker, the review and the
build notes of an export use it. `review --json` sends the rows that a directive covers in the field `silenced`.

What a directive does not touch: a code of severity `error`, an `E-` row of a build, a lost part, an
image that does not load, and the `not_run` rows. A rule that did not run is no finding.
`ignore_cases.json` is one table for both kernels, and `ignore_probe` holds the forms in the corpus.

A directive reads the LINE of a row, and 13 codes had another line in Rust than in Python: about 400 rows of the
corpus, for example each `I-DOUBLE-SIDED` and `I-ARRAY`. The IDE marked the wrong line too. An error after the
operands took the span of the last operand. `infer` restores the span now, and each suggestion points at its own
statement. `diag_surface.py` compares the line with the code, so a new difference is red.

**Three forms that said nothing, ruled and FIXED (2026-12-30), in both kernels:**
1. A code of a directive that matches no row is `W-IGNORE` at the line of the directive, with the nearest code after a
   typo. `vocab.CODES` tells which command runs the rule of a code. `check` answers for the codes of the checker, and
   `review` for the codes of its tier, with no answer for a rule that is in `not_run`. After an error in the program,
   or a review with `--params`, only a wrong code is a fact. The review of a model with a pick gives no `W-IGNORE`: the row
   can belong to another option.
2. A directive with no code is `E-IGNORE`, and it hides nothing. In a sentence of prose the word alone is no directive.
3. `W-OVERLAP` is one row for each PAIR of parts, so a directive on a part hides the rows of that part only. No other code
   puts two findings in one row: `W-ZFIGHT`, `W-CLASH`, `W-DETACH` and `I-SEAM` give one row for a pair, `I-LOOSE` one
   for a loose group, and the rest one for a part or a finish.

**A limit.** Four codes have rules in two places: `I-CARRY` and `W-DETACH` in the checker and in the review,
`W-ANIM-DEAD` and `W-ANIM-MATERIAL` in the checker and in an export. No command runs both, so none says
that such a directive matches nothing.

---

## AF-38 — two ports of an instance that the Rust kernel misreads

**Kind:** kernel divergence, silent in Rust · found when `mechanism_chain` failed
`ir_equiv` (2026-12-28) · Rust only; the Python reference is right

**STATUS — FIXED (2026-12-28), with two forms OPEN.** The cause of item 2 was
wider than the port. `compile.rs::transform_mat` was a second reader of the pose
pipes. It ignored `align`, and it ignored the pivot of `rotz(a, about: p)` and
of `rotate(a, <frame>)`. The WHOLE instance stayed un-posed, not the port alone. An
instance now takes its pose from `Env::apply_transform`, the reader that every
other subject uses. A path port is now in the port record, and `travel` accepts a
`segment` (a direct `travel … to:<segment>` had no path either).
Still open, in Rust: a path port that a second instance forwards (`anchor s =
g.stroke`, read as `m.s`).
The Rust evaluator has the head `path(axis(…))` since 2026-12-29. Still open, in BOTH kernels, for a ruling: only a `segment` port
rides the pose of its instance. An `arc`, `polyline` or `catmull` port stays where
the sub-shape wrote it (`_pose_anchor_value`), so `guide() |> move(…)` leaves its
rail behind. Rust now agrees with the reference on this. No corpus asset uses either spelling, so `ir_equiv`
did not measure them before.

```
guide = shape {
  part car = cube(0.1) |> move((-0.3, 0, 0.1))
  anchor stroke = segment((-0.3, 0, 0.1), (0.3, 0, 0.1))
  anchor pad = (planar(normal: (0, 0, 1)) on car) @ center
}
top = shape {
  param run: ratio in 0..1 = 0
  part g = guide() |> align(frame(origin: (0, 1, 0), normal: (0, 1, 0)))
  part plate = cube(0.05) |> align(g.pad)               # 2
  joint ride = slide plate to:g.stroke -> s = run       # 1
}
```

1. **A PATH port.** `slide plate to:g.stroke` gets pivot `(0, 0, 0)` and axis
   `(0, 0, 1)`, with no skip row. The reference gets the segment. An `axis(…)` port
   and a `Frame` port are right.
2. **A port of an instance that a pipe ALIGNED.** `g.pad` is read as if the `align`
   were absent. `move`, `move(<frame>)` and `rotx` are right.

The library uses neither spelling.

---

## AF-39 — an instance with a `travel` joint breaks when it is moved or attached

**Kind:** wrong pose, silent · found while a curved carriage was measured on a
bench (2026-12-28) · BOTH kernels (the IR is equal, and the pose law is shared)

**STATUS — FIXED on 2026-12-29** (DECISIONS, "A copy of a shape with a `travel` joint moves
as one piece"). The geometry on the wire changes, and a joint can have the new key
`rail_turn`, in IR 9.0. The law is opsem §5, "The pose of a travel rig". The tests are
`test_travel_instance_pose` (`aitna/bpy/test_eval.py`) and
`rust/aitna-core/tests/travel_pose.rs`.

Two limits stay. A non-uniform scale of a rail that bends is right at the rest pose only,
and `W-RAIL-SCALE` says so in the review and at the export of a clip. An instance that is
seated BY a port on its own carriage (`attach a by:car_port`) still reads the port as if
the carriage stood at the origin of the shape.

```
tram = shape {
  param t: ratio in 0..1 = 0
  part car = cube(0.1)
  part bed = box((-0.5, -0.1, -0.2), (0.5, 0.1, -0.1))
  anchor track = polyline([(-0.4, 0, 0), (0.4, 0, 0)])
  joint ride = travel car to:track -> s = t
}
top = shape {
  param k: ratio in 0..1 = 0.5
  part a = tram(t: k) |> move((0, 2, 0))
}
```

At `k = 0.5` the centre of the car is at `(0, 2, 2)`. It must be at `(0, 2, 0)`.
The `move` transports the points of the path, which is right, and it also
transports the mesh of the car. The travel law then applies the frame of the path to
the mesh as if the mesh were still at the origin, so the offset counts twice, the
second time turned by the frame. A rotation of the instance rolls the car about its
track. An `attach` does the same as a `move`.

The mechanism tier can stay silent: a car thrown clear of its rail overlaps
nothing. `aitna/bpy/test_mechanisms.py` therefore also requires each moving part to
stay within a running fit of its unit.

**What the library does instead.** `rail_carriage` and `cleat_belt` turn their
blocks about the centre of the arc with a `hinge`, which poses correctly. A track
that is not an arc has no such spelling, so the library has none.

**The fix.** The pose moves the PATH, and `rail_turn` holds its rotation. The mesh of a
part on the carriage stays in the frame of the carriage: it takes a scale and a
reflection from the pose, and nothing else. The child joints of the carriage, their
parts, the finish regions and the ports on them follow the same rule. A guest that was
mounted on a port of the carriage had the same defect, so it stood on the wrong car at
the right place.

---

## AF-40 to AF-55 — a name changes the result

**Kind:** one defect class, sixteen sites · found by `aitna.test_naming_law` (2026-12-28)

A `let` names a value, so `f(e)` and `let v = e` with `f(v)` must agree. At each
site below a kernel reads the SYNTAX of an argument and does not follow the name.
AF-25 and AF-29 are the same class. #62 fixed it for `axis(…)`.

**STATUS — FIXED (2026-12-28), except AF-49 and AF-54**, which wait on a ruling.

The checkers accept the named program unless the entry says otherwise. An OPEN
entry has a row in the `KNOWN` table of `aitna/test_naming_law.py`, and a FIXED
entry has its pair in `HOLDS`. When a fix makes a row stale, the test fails: move
the pair and close the entry.

**The common fix.** Each kernel has one function that resolves a name to its
defining expression, through every hop, and gives the scope of that expression:
`evaluator.py::Scope.follow` and `eval.rs::Env::follow`. A pass that has no
environment uses `refgraph.follow` / `sem::follow`. Each site that reads syntax
calls it, and refuses what it does not know. The SILENT entries were silent
because an unknown argument took a default.

---

## AF-40 — a `let` in the block of a combinator is lost

**STATUS — FIXED (2026-12-28), Rust.** The harvest opens the block of each copy
(`compile.rs::StampScope::open`) and binds its `let`s and `fn`s after the binder.
The raw-geometry tier of `mirror` and `scatter` evaluates the whole block.

```
x = shape {
  part p = mirror(axis: x) of {
    let v = (0.3, 0, 0)
    result cube(0.1) |> move(v) }
}
```

**Wrong:** RUST. Loud: `unbound name 'v'`.

`compile.rs::combinator_of` keeps `body.result` of the block and drops its
locals. `mirror`, `scatter` and `chain` take that path for every block. `map`,
`place`, `grid`, `linear`, `ring` and `radial` take it when the block makes an
instance; with plain geometry they are right.

**Proposed fix.** Carry the block's `let`s with the stamp, and bind them (after
the binders) in the environment that evaluates the result.

---

## AF-41 — an instance behind a `let` is not found

**STATUS — FIXED (2026-12-28), Rust.** `instance_of` and `combinator_of` follow each
`let` (`StampScope::follow`), at the shape, in a block and at the top of the file.
Each argument and each pipe evaluates in the scope that it is written in.

```
leg = shape {
  param t: angle in -1..1 = 0
  part p = cube(0.1)
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge p to:pin -> q = t
}
x = shape {
  let v = leg()
  part p = v
}
```

**Wrong:** RUST. Loud: `unsupported head 'leg'`.

`compile.rs::instance_of` and `combinator_of` match the syntax of the `part`
expression. They do not follow a `let`. The same fault meets `part p = v` of a
layout of instances (`unbound name 'leg'`), and `place(v) of { leg() }` of a
named ring.

**Proposed fix.** Follow the `let` hops with `Env::bound_def_expr` before the
match, as #62 did for an anchor.

---

## AF-42 — a joint on a named port of an instance takes the default axis

**STATUS — FIXED (2026-12-28), both kernels.** Rust looks for the port behind the name
(`instance_port_geom`). In both kernels a `to:` target that gives no line is now a
skip row that names the joint, not a silent default axis.

```
leg = shape {
  param t: angle in -1..1 = 0
  part p = cube(0.1)
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge p to:pin -> q = t
}
x = shape {
  param d: angle in 0..1 = 0
  part a = leg()
  part q = cube(0.1)
  let v = a.pin
  joint k = hinge q to:v -> s = d
}
```

**Wrong:** RUST. SILENT: the hinge gets the default axis, `(0, 0, 1)` in place
of `(1, 0, 0)`. This is the #62 fault at another site.

`compile.rs::eval_joint_target_both` looks for an instance port BEFORE it
follows the `let`, and not again after. The target then fails to evaluate, and
the caller's `Err(_) => {}` arm keeps the default pivot and axis.

**Proposed fix.** Look for the port again after `resolve_to_expr`, and make a
target that does not evaluate a skip with its text. The second half stops the
whole class.

---

## AF-43 — `halfspace(v)` of a named plane cuts at the origin

**STATUS — FIXED (2026-12-28), both kernels.** `_plane_arg` / `plane_arg` follows the name. It
refuses each other value, so a plane that a `fn` receives as a parameter is a skip
row and not a cut at the origin.

```
x = shape {
  let v = plane(normal: (0, 0, 1), at: (0, 0, 0.5))
  part b = sphere(1) ∩ halfspace(v)
}
```

**Wrong:** BOTH kernels. SILENT: the cut goes through the origin, not through
the named plane. `section(s, v)` has the same fault in Python only (row `AF-43-section`);
Rust is right there.

`eval.rs` (the `halfspace` arm) and `evaluator.py` test that the argument IS a
`plane(…)` call, and use the default plane if it is not. `section` in
`evaluator.py` does the same.

**Proposed fix.** Evaluate the argument to a plane value, and refuse any other
value.

---

## AF-44 — `surface @ v` of a named pair does not evaluate

**STATUS — FIXED (2026-12-28), both kernels.** `_coord_pair` / `coord_pair` follows the name and
accepts a value of two numbers. A literal pair of ranges stays the only spelling of
a sub-patch: the test has a `range-pair` row for it.

```
x = shape {
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  let v = (0.2, 0.5)
  part s = cube(0.1) |> move(top @ v)
}
```

**Wrong:** BOTH kernels. Rust is loud. Python drops the part (or leaves the seat
out) and records a skip; a mark stays flat.

The `@` arm reads the pair from a tuple literal. A named NUMBER inside a literal
pair, `@ (c, 0.9)`, is right.

**Proposed fix.** Evaluate the coordinate, and accept a value of two numbers. A
named pair of RANGES is refused by both checkers, so it is not part of this
entry.

---

## AF-45 — `anchor a = v` of a named axis loses the anchor or its exact record

**STATUS — FIXED (2026-12-28), both kernels.** Each kernel reads the `axis(…)` behind the name.
The two checkers also read the sort of a port behind its names, so `by:` of a slide
takes a named axis.

```
x = shape {
  part b = cube(1)
  let v = axis(segment((0, 0, 0.36), (0, 0, 0.52)))
  anchor a = v
}
```

**Wrong:** BOTH kernels. Rust is SILENT: the anchor is gone from the IR. Python
keeps it, but its exact record is gone and the axis reads `0.16000000000000003`
in place of `0.16`.

`eval_anchor_both` in Rust dispatches on the `axis(…)` syntax; an axis has no
value form there. Python evaluates the name to floats. The operational semantics
lets an exact value carry more than a float, but it gives no reason for the name
to matter.

**Proposed fix.** Resolve the name to its definition before the dispatch, in
both kernels.

---

## AF-46 — `finish` reads a named selector as a part name

**STATUS — FIXED (2026-12-28), both kernels.** A target name stands for its expression
(`finish_bindings` / `FinishNames`), and `refgraph.mark_call` / `sem::mark_host` is
the one test of a mark. The name of a solid that reads no part still paints nothing,
and the build says so.

```
x = shape {
  let red = material(base_colour: (1, 0, 0))
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  let v = (planar(normal: (0, 0, 1)) on b)
  finish v with:red
}
```

**Wrong:** BOTH kernels. SILENT: the paint covers the whole part, or no part at
all, and `specificity` goes from 3 to 0. The name becomes the target `["part",
"v"]`.

`_finish_target` (`evaluator.py`) and `finish_target` (`compile.rs`) know a
`surface` name and a part name. They read any other name as a part. A `let` of a
selector, `surface s = v` of that `let`, `v @ (…)` of a named mark, and `let v =
inst.part; finish v` all fail.

**Proposed fix.** Resolve a `let` name to its definition, and refuse a name that
is neither a part nor a selector.

---

## AF-47 — `panel … on v` goes to the top face

**STATUS — FIXED (2026-12-28), both kernels.** A name stands for its selector, and a face that a
`fn` receives gives its own normal. An operand that is not a face selector is
refused: the part drops with a skip row.

```
x = shape {
  let c = cube((1.2, 0.8, 0.1))
  let v = (planar(normal: (0, -1, 0)) on c)
  part p = c |> (panel(rows: 2, cols: 2, gap: 0.01, depth: 0.02) on v)
}
```

**Wrong:** BOTH kernels. SILENT: the panel goes to the default (top) face.

The `panel` arm reads the normal from the selector syntax after `on`.

**Proposed fix.** Evaluate the operand of `on` to a face, and refuse any other
value.

---

## AF-48 — `strut(v)` takes the default member

**Superseded by AF-153 (2026-12-28):** the profile of a `strut` is a word, so `strut(v)` is `E-ARG`.

**STATUS — FIXED (2026-12-28), both kernels.** The names of the member and of the `strut(…)` are
followed. A member that a `fn` receives as a parameter is refused. One spelling
stays loud and unsupported: a `strut(…)` in a `let` of a BLOCK, because a block
evaluates each `let` and `strut` has no value.

```
x = shape {
  let hi = ring(count: 3, radius: 0.3) |> move((0, 0, 1))
  let lo = ring(count: 3, radius: 0.4)
  let v = cyl(0.02, 0.06)
  part p = connect(hi, lo) with strut(v)
}
```

**Wrong:** BOTH kernels. SILENT: each member is the default box, not the
cylinder.

`eval.rs` and `evaluator.py` ask if the argument of `strut(…)` is a call.
`connect … with v` of a named `strut(…)` has the same fault for a member that is
not the default.

**Proposed fix.** Evaluate the argument to a shape or a profile word.

---

## AF-49 — a `param` default that reads a `let` of its shape fails in an instance

**STATUS — FIXED (2026-12-29).** Both kernels evaluate a default in the scope of its shape (op-sem,
"Helper shape values"). The fault was larger than this entry said: they evaluated it in the scope of
the CALLER. A caller with a `let r0 = 0.4` of its own gave the pin a radius of 0.4, with no message. A
default that reads another param failed too.

```
pin = shape {
  let r0 = 0.2
  param r: distance in 0.1..0.5 = r0
  part p = cyl(r, 1)
}
x = shape {
  part a = pin()
}
```

**Wrong:** BOTH kernels. Rust is loud: `unbound name 'r0'`. Python drops the
parts of the instance, and records a skip. The shape alone compiles.

An instance binds the defaults of the shape before the `let`s of that shape
exist.

**Proposed fix.** Bind the `param` defaults in the environment of the shape, in
the order of their dependencies; or refuse the default in the checker. The spec
must say which.

---

## AF-50 — a driver that goes through a `let` in a block is lost

**STATUS — FIXED (2026-12-28), both kernels.** The driver closure reads the `let`s of
each block around the argument. AF-36 is the same loss for a `fn` body, fixed too.

```
leg = shape {
  param t: angle in -1..1 = 0
  part p = cube(0.1)
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge p to:pin -> q = t
}
x = shape {
  param d: angle in 0..1 = 0
  part p = map(count: 2) of { i: index ->
    let v = d + i * 0.1
    result leg(t: v) }
}
```

**Wrong:** PYTHON (Rust stops earlier, at AF-40). SILENT: `assembly_drivers`
does not list `d`, so no slider moves the joints.

`ref_closure` does not enter the `let`s of a block. AF-36 is the same root for a
`fn` body.

**Proposed fix.** Add the `let`s of the block, and of a `fn` body, to the
reference closure. One fix closes both entries.

---

## AF-51 — a named layout on a port of an instance does not move with the port

**STATUS — FIXED (2026-12-28), both kernels.** The site walk of the relation graph follows a
`let` (`_unwrap_stamp_call` / `unwrap_stamp_call`).

```
leg = shape {
  param t: angle in -1..1 = 0
  part p = cube(0.1)
  anchor top = planar(normal: (0, 0, 1)) on p
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge p to:pin -> q = t
}
x = shape {
  param d: angle in 0..1 = 0
  part a = leg(t: d)
  let v = grid(rows: 1, cols: 2) on (a.top) of { cube(0.01) }
  part p = v
}
```

**Wrong:** BOTH kernels. SILENT: the IR has no `part-owner` edge for `p`. When
`d` moves, the port moves and the layout stays behind.

The relation graph reads the host from the `on` clause of the `part` expression.
It does not follow a `let`. In Python, a layout of INSTANCES on a plain host
also loses its `instance-parent` edge.

**Proposed fix.** Resolve the name before the read of the `on` clause.

---

## AF-52 — `faces from` finds no plane behind a second name

**STATUS — FIXED (2026-12-28), both kernels.** The walk follows each hop, and two names of one
cutter are the same cutter (`refgraph.last_name` / `sem::last_name`). A mount on a
named `faces from` also passes both checkers.

```
x = shape {
  let v = halfspace(normal: (1, 0, 0), at: (0.1, 0, 0))
  let c = v
  part b = cube(1) ∩ c
  surface f = faces from c
  part p = grid(rows: 1, cols: 1) on f of { cube(0.1) }
}
```

**Wrong:** BOTH kernels. Loud in Rust (`E-CAP`). Python drops the part and
records the same text as a skip.

`faces from c` finds the plane through one `let` hop, and `let c = v` makes two.

**Proposed fix.** Follow the hops to the end.

---

## AF-53 — `gap: v` and `spread: (v, …)` of a charted layout

**STATUS — FIXED (2026-12-28), Rust.** `split2_axis`, `axis_item` and `first_axis`
follow the name, and a computed pair gives one number to each axis.

```
x = shape {
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  let v = (0.2, 0.3)
  part p = grid(rows: 2, cols: 2, gap: v) on top of { cube(0.1) }
}
```

**Wrong:** RUST. Loud: `expected a number, got Vec`. A named range in `spread:
(v, 0.1..0.9)` fails too. Without `on`, a named `gap:` is right.

The charted layout reads the pair from a tuple literal.

**Proposed fix.** Evaluate the argument, and accept a value of two numbers or
two ranges.

---

## AF-54 — the Python checker refuses a named `frame.normal` as a hinge target

**STATUS — FIXED (2026-12-29).** A name does not change the result (`test_naming_law.py`), so the
naming law gives the answer for both faults. In both checkers, `to:v` has the type of the member that
`v` names. The hinge is accepted, and the bare `attach` over a named axis port is an `E-DOF`.

```
x = shape {
  param d: angle in 0..1 = 0
  part q = cube(0.1)
  let f = frame(origin: (0, 0, 1), normal: (0, 1, 0))
  let v = f.normal
  joint k = hinge q to:v -> s = d
}
```

**Wrong:** PYTHON checker. Loud: `E-DOF`, "target is Vec". The Rust checker
accepts it, and both compilers agree on the result.

The Python checker types `f.normal` as an Axis only at the `to:` site itself.

`attach … to:v` has the same fault in BOTH checkers: `to:a.pin` of an axis port is
`E-DOF` (a bare attach over a line), and `let v = a.pin` with `to:v` is accepted.

**Proposed fix.** Ratify one answer. The two checkers must agree, whichever it
is.

---

## AF-55 — the Python checker does not see a mark behind a `let` in a block

**STATUS — FIXED (2026-12-28), Python.** The checker and the evaluator share one test
of a mark, `refgraph.mark_call`, which reads the `result` of the block.

```
x = shape {
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  surface m = ring(count: 3, radius: 0.2) on top of {
    let v = 0.02
    result disc(v) }
  emboss m depth: 0.01
}
```

**Wrong:** PYTHON checker. Loud: `E-SORT`, "the target must be a charted mark".
The Rust checker accepts it, and both compilers are right.

The Python checker looks for the profile call in the block, and does not step
over the `let`s.

**Proposed fix.** Read the `result` of the block.

---

## AF-56 — Rust does not read a scalar of an imported module

**Kind:** Rust, loud, at compile · (2026-12-28)

**STATUS — FIXED (2026-12-28).** `Env::in_module` evaluates the `let` in the
scope of its module, with the module's own imports. The environments for the
declared params, the channels, the ports and the finishes of a sub-shape had no
imports at all, so a default `= h.r` or a `finish a with: h.steel` in an
instanced shape failed too. All of them now come from `Imports::env`.

```
# h.aitna
let r: distance = 0.3
# main.aitna
import "h" as h
x = shape { part p = cube(h.r) }
```

Both checkers accept it, and the Python kernel compiles it. Rust fails with
`cannot evaluate Field(…)`.

The `Field` arm of `Env::eval` (`eval.rs`) looks for an instance port and for a
member of a Frame. It never looks in `mod_scopes`, where `ModScope::defs`
already holds the `let` of the module.

**Proposed fix.** In that arm, if the base is an import alias, evaluate
`defs[member]` in the scope of the module, as `call_module_fn` does for a `fn`.

---

## AF-57 — Rust refuses a nested boolean after a rotation

**Kind:** Rust realizer, loud · (2026-12-28)

**STATUS — FIXED (2026-12-28), one spelling OPEN.** The suspected cause was half
right. The rounding is the trigger, and the harm is not a small crossing: the
kernel cut the shared base plane of the two cones into slivers (1166 triangles for
380, genus 16). `bell` alone exported that mesh in silence. A boolean below a turn
now runs in the frame the author wrote, and the pose applies to the result
(`realize.rs::authored_frame`; RESEARCH, "A turn breaks the coincident faces of a
boolean"). Still open: two operands that EACH carry the turn, `(a |> roty(t)) ∖ (b
|> roty(t))`, have no common authored frame.

That spelling is PARTLY closed by the exemption for the kernel's own output
(DECISIONS, "The kernel's own output skips the crossing test"). Seven angles were
tried with the collar. Five now export a closed mesh, whose volume is that of the
unturned part to 7 digits, and the review gives `W-SELF-CROSS` (0.7e-6 to 1.3e-6 deep, 564 to 1174
pairs): the slivers are still there. The angles 0.3 and 1.1 still stop, with `boolean
operand a is not a closed oriented surface`.

```
x = shape {
  let bell = (cone(0.075, 0.1, 0.02) |> move((0, 0, -0.05))) ∖ (cone(0.07, 0.094, 0.0144) |> move((0, 0, -0.053)))
  let collar = annulus(0.014, 0.02) |> extrude(0.035) |> move((0, 0, -0.005))
  part shade = (bell ∪ collar) |> roty(-0.9)
}
```

`aitna export glb` stops with `boolean operand a self-intersects`. Without the
`roty`, or with a quarter turn, it exports. The six other angles that were
tried all fail; some report `a directed edge is used twice`. `bell` alone and
`collar` alone export at the same angle.

The realizer moves a transform down to the leaves, so the boolean runs on
rotated operands. `csg.rs::check_operand` then refuses the result of the inner
`∖` as operand `a` of the outer `∪`. The cause is probably the float32 rounding of
that result: it moves the vertices off their planes, and the crossing predicate is
exact. The size of the crossings was not measured. RESEARCH, "The boolean kernels guarantee topological validity, NOT
crossing-freedom", records the same cause for a fold of unions. Here the operand
is a kernel result inside a tree.

**Proposed fix.** Realize the boolean tree in the frame in which the author
wrote it, and apply the outer rigid transform to the mesh. A second option is to
skip the crossing test for an operand that is itself a kernel result, and to
keep the test for outside meshes. Both change meshes, so both need a run of the
mesh gate.

---

## AF-58 — a fully subtracted part gives no `W-EMPTY` in Rust

**Kind:** Rust review, silent · (2026-12-28)

**STATUS — FIXED (2026-12-28).** `review.rs::has_no_object` names the values for
which the Blender realizer returns no object: a Path, an Edges value, a `section`
that misses, a `fracture` of nothing, and an operation on such values alone. Every
other empty part stays in the review and gives `W-EMPTY`. `aitna export glb` still
writes no node for it and returns 0.

```
gone = shape {
  part keep = cube(0.2)
  part p = cube(1) ∖ cube(2)
}
```

`aitna review` lists the part `keep` only: no `W-EMPTY`, no part error. `aitna
export glb` writes one part and returns 0. `aitna/bpy/test_geo.py` requires
`W-EMPTY` for this case in Blender.

`review.rs::realize_parts` reads `Ok(None)` as "a bare Path, not a part" and
goes to the next part. A boolean that leaves nothing also returns `Ok(None)`.
`empty_advisories` therefore never sees it. Its unit test passes because it
makes an empty mesh by hand.

**Proposed fix.** On `Ok(None)`, keep the part with an empty mesh when its
geometry has the sort of a solid or a surface. Drop it only for a Path or an
Edges value.

---

## AF-59 — the Rust compiler panics on a transform with a missing argument

**Kind:** Rust, panic · (2026-12-28)

**STATUS — FIXED (2026-12-28) for the transforms and `extrude`.** The checker and
the evaluator of each kernel raise one text (`vocab.transform_arity_error`,
`sem.rs::transform_arity_error`). `scale(1, 2, 3)` is refused too: the reference
evaluator already refused it, and Rust read the first number alone. Still open:
both checkers accept `smoothmin()`, `bridge()`, `thicken()`, `shell()` and
`offset()` without an operand. The Rust compile now gives an error, not a panic.

```
x = shape { part p = cube(1) |> rotate(axis: (0, 0, 1), angle: 0.5) }
```

`aitna compile` and `aitna export glb` do not run the checker, so they panic:
`index out of bounds: the len is 0` in `eval.rs::apply_transform`. Both checkers
refuse this program (`E-ARG`).

The arms of `rotate`, `move`, `rotx`/`roty`/`rotz`, `scale` and `extrude` read
`pos[0]` and `pos[1]` with no test of the length. Two of them panic on a program
that the Rust checker ACCEPTS: `cube(1) |> scale()` and `disc(1) |> extrude()`.
The Python checker accepts `scale()` too.

**Proposed fix.** One helper, `arg(pos, i, head)`, that returns `Err` with the
text of the checker, for every arm that reads a positional argument by its
index. The checkers must also require the argument of `scale` and `extrude`.

---

## AF-60 — `attach … at:center` passes the checker and does not seat

**Kind:** both kernels · (2026-12-28)

**STATUS — FIXED (2026-12-29).** Both checkers refuse it (E-ARG) and name `at:(0.5, 0.5)`. The spec
gives `at:` a pair, and `center` is a word of `@ center`. The cause was wider: no checker read the `at:`
and the `roll:` of an `attach`, so each unknown name in them passed too. They now get E-NAME.

```
x = shape {
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  part q = cube(0.2)
  attach q to:top at:center
}
```

Both checkers accepted it. Rust failed with `unbound name 'center'`. Python left
`q` at the origin and recorded a skip. `at:(0.5, 0.5)` is right.

**Proposed fix.** Read `center` as `(0.5, 0.5)`, as `@ center` does, or refuse
it in the checkers.

---

## AF-61 — a moved FrameSet: `connect` differs between the kernels

**Kind:** kernel divergence, silent · found with the pairs of `test_naming_law`
(2026-12-28) · not a naming defect

**STATUS — FIXED (2026-12-28), both kernels, ruled by the user:** a layout that is moved
lands exactly where the author put it, for each reader. `rot` takes `linear(mat)`, the
matrix without its translation. No corpus asset and no golden moved (471 shapes compared
before and after). `grammar_freeze/generative_laws.py` holds the rule in each kernel by
itself. AF-220 is the sibling that the same laws found.

```
x = shape {
  let hi = ring(count: 3, radius: 0.3) |> move((0, 0, 1))
  let lo = ring(count: 3, radius: 0.4)
  part p = connect(hi, lo) with strut(cyl(0.02, 0.06))
}
```

The struts are 1.005 long in Python and 2.002 long in Rust. `_apply_mat` poses a
frame as `Frame(mat · pos, mat @ rot)`, and `mat @ rot` keeps the translation of
`mat`. `Frame.mat()` then applies that translation a second time. `connect` reads
`Frame.pos` in Python, so it sees one move. Rust stores the flattened matrix and
sees two. `place(hi)` sees two in both kernels.

No corpus asset pipes a `move` into a FrameSet that `connect` reads, so `ir_equiv`
does not measure it.

**Proposed fix.** Drop the translation of `mat @ rot` in both kernels. `place` of
a moved FrameSet then lands where the author put it, which changes the result of a
program that compiles today: it needs a ruling.

---

## AF-62 — the native kernel loses a library part whose rest pose is tilted

**Kind:** a part that builds in one pose and fails in another · found while
`portal_harbor_crane` was written (2026-12-28) · Rust realizer (native and browser)

**STATUS — FIXED (2026-12-28), Rust, with AF-57:** the boolean runs in the authored frame.
Measured with the same 60 poses: 0 failures for each unit. It was the costliest entry of
this round.

```
import "piston_ram" as pr
t = shape {
  part b = cube(0.1) |> rotx(0.7)
  part m = pr.strut(rod_radius: 0.022, stroke_length: 0.32, eye_bore: 0.014, wall: 0.006)
  attach m to:((planar(normal: (0, 0, 1)) on b) @ center) by:m.foot
}
```

`aitna realize --json` returns `m__sleeve` with
`"error": "boolean operand a self-intersects"`, and `aitna export glb` refuses the
file. The kernel does the boolean on operands that are already in the world pose, so
faces that share a plane in the author's frame miss each other by a rounding error.
Measured with 60 random tilts in ±1.2 rad and random offsets:

| unit | failed, tilted | failed, level |
|---|---|---|
| `strut` (the bored sleeve) | 53 of 60 | 0 of 60 |
| `yoke` (`frame`, `swing_arm`) | 35 of 60 | 0 of 60 |
| `clevis` (`bracket`) | 10 of 60 | 0 of 60 |

**What it costs.** The library says that every size works. In the browser, a unit on
a sloped face fails at most angles. `test_mechanisms.py` measures the units level, in
Blender, so it does not see this.

**What the crane does instead.** It seats each unit on a level face and lets a joint
do the tilt: the realizer applies a joint after the boolean.

**Proposed fix.** Do the boolean in the frame of the unit, and move the result.

---

## AF-63 — `finish instance.part with:` does nothing on a plain instance

**Kind:** a documented override that is silent and has no effect · found with AF-62
(2026-12-28) · BOTH kernels

**STATUS — FIXED (2026-12-28), both kernels.** The match read array copies only
(`u__0__body`), and a plain instance has no copy index.

```
let brass: Material = material(name: "BR", base_colour: (0.9, 0.6, 0.1), metallic: 1)
unit = shape {
  part body = cube(0.1)
  finish body with: material(name: "INNER", base_colour: (0, 0, 1))
}
top = shape {
  part u = unit()
  finish u.body with: brass
}
```

`aitna materials --json` and the Blender build both paint `u__body` with `INNER`.
The wire carries the finish, with the target `["subpart", "u", "body"]`. No checker and
no build reports it. The same line on an array of the unit works. A finish on
the whole instance (`finish u with: brass`) works too. The header of each file of the
mechanism library, and AF-33, tell the author to write the form that fails.

**What the crane does instead.** The two rams are one `linear(count: 2, …)`, so
`finish rams.piston` works.

---

## AF-64 — the mechanism tier moves a SIZE as if it were a pose

**Kind:** false positive · found with AF-62 (2026-12-28) · BOTH kernels

**STATUS — FIXED (2026-12-28), both kernels.** Each pose reads its own model: a param that
feeds the geometry and a joint builds the meshes again (`DECISIONS`, "A pose of the clash
sweep has its own meshes"). AF-36 is fixed with it, so a pose law can read a size in a `fn`
or outside it. The comment "WHY THE POSES ARE `fn`s OF THE CYCLE" in the crane is history.

```
d = shape {
  param reach: distance in 0.5..2 = 1
  param turn: ratio in 0..1 = 0
  part wall = box((reach + 0.1, -0.5, -0.5), (reach + 0.2, 0.5, 0.5))
  part car = cube(0.1)
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = turn * reach
}
```

The car stops before the wall at every `reach`. Both kernels report a `W-CLASH` at
`reach≈1.21, turn≈0.94`. A driver is each param in the closure of the DOF expression, so
the sweep moves `reach`. The joint then follows the new size, and the meshes stay at
the default size. That pose cannot exist. An assembly that derives a motion from its
sizes, which is the rule of the mechanism library, meets this in each joint.

**What the crane does instead.** Its pose laws are `fn`s that take the cycle as an
argument and read the sizes from the shape: `-> a = luff_at(cycle)`. AF-36 makes that
spelling hide the sizes from the sweep. The sweep still drives `cycle` over its whole
domain. A fix of AF-36 alone would bring the false positives back.

**Proposed fix.** Sweep only a param that feeds no geometry, or realize the meshes
again for a param that does.

---

## AF-65 — `W-OVERLAP` reports a deep overlap between parts that do not touch

**Kind:** false positive on thin tubes · found with AF-62 (2026-12-28) · measured in
the Rust review; the reference has the same parity walk, not measured

**STATUS — FIXED (2026-12-28), both kernels.** `W-OVERLAP` confirms its witness by winding
number. `I-HIDDEN` had the same defect.

`portal_harbor_crane` at commit `1392871`, with `boom_length: 1.8188,
tower_height: 0.727, portal_height: 0.45, rail_gauge: 0.6868, boom_bays: 10,
outreach: 0.1727, inreach: 1.0, drop_angle: 3.0936, travel_run: 0.4033`: the review
reports `'lattice'+'ram_a__sleeve' (~0.1174)`. The bars of the lattice are 0.008
thick, so no point can be 0.117 deep in one. On a like setting the two parts were
0.088 apart (20 000 surface points on the lattice, 3 000 on the sleeve). 10 of 24 random
settings of that version fired.

**Cause.** `inside` casts a ray along +Z and restarts it `1e-4` after each hit. A ray
that clips the edge of a thin tube has its two hits closer than that, counts one, and a
point in the air reads as inside. `W-CLASH` met the same defect and confirms each witness
with the winding number (`review/clash.rs`, "Each witness is confirmed"). `W-OVERLAP` does
not.

**What the crane does instead.** The lattice is now the part that the luffing joint
moves, so `W-CLASH` grades it.

**Proposed fix.** Confirm the witness of `W-OVERLAP` in the same way.

---

## AF-66 — a param that drives a joint cannot also animate a material

**Kind:** silent loss of a channel · found with AF-62 (2026-12-28) · measured in Rust;
the Python checker is silent too

**STATUS — PARTIAL (2026-12-28), both kernels.** A coupled channel that feeds a material is
now in both lists. **OPEN:** `aitna export glb` writes no material clip. It warns with
`W-ANIM-MATERIAL`.

```
d = shape {
  param cycle: angle in 0..tau = 0
  part lamp = cube(0.1)
  part arm = cube(0.1) |> move((1, 0, 0))
  joint turn_arm = hinge arm to:(axis(segment((1, 0, 0), (1, 0, 1)))) -> a = cycle
  finish lamp with: material(emission: (1, 0, 0), emission_strength: 1 + sin(cycle))
  animate cycle loop period: 4
}
```

`aitna anim --json` lists `cycle` as `coupled` and lists no `material` channel. Remove the
joint, and `cycle` becomes a `material` channel. The lamp therefore stops blinking when
the clock also turns an arm, and no checker says so. The crane gives its beacons a clock
of their own.

---

## AF-67 — a baked clip has 24 keys, whatever its length

**Kind:** quality limit with no message · found with AF-62 (2026-12-28) · Rust

**STATUS — FIXED (2026-12-28).** An export takes 24 keys for each second of the clip, and 24
at least. `--keys-per-second N` and `--keys N` change it, and so does the control beside the
export button of the IDE (`DECISIONS`, "The keys of an exported clip follow its length").

`anim.rs` baked `DEFAULT_KEYS` = 24 keys per loop, and the
IDE asks for 24 samples (`main.js`, `op: "tracks"`). A loop of 24 s gets one key per second,
with a straight line between two keys, and `aitna export glb` has no option for it. An
action of 1 s in a long work cycle can fall between two keys. The crane starts and stops
each phase on a 24th of the cycle.

---

## AF-68 — an asset that imports the library cannot open in the browser IDE

**Kind:** missing path between two features · found with AF-62 (2026-12-28) · IDE

**STATUS — PARTIAL.** The workspace of the browser is flat (`workspace.js`,
`safeName`), so `import "../assets/lib/piston_ram" as pr` has no spelling there, and a
bundled example or a share link is one file. `ide/tools/inline-imports.mjs` now folds the
imports of a BUNDLED example into one source. **OPEN:** an author who writes a new design
in the IDE still cannot use the mechanism library, except by a copy of the file.

---

## AF-69 — `Point + (x, y, z)` is refused with a message about a scalar

**Kind:** misleading message · found with AF-62 (2026-12-28) · BOTH checkers

**STATUS — PARTIAL (2026-12-28), both checkers.** The message now names the point and tells
the author to annotate `Vec`. **OPEN:** whether `Point + Vec` is legal needs a ruling.

```
fn raised(a: Point): Solid = cube(0.1) |> move(a + (0, 0, 1))
```

`E-SORT`: "'+' has no Vec + Scalar form — add a Vec". The author did add a `Vec`. The
annotation `a: Vec` is accepted, for the same call. The cheatsheet writes points and
vectors as the same tuple and does not say that a `Point` parameter has no arithmetic
with a literal.

---

## AF-70 — a flat region with three round holes extrudes the wrong way

**Kind:** wrong geometry, silent · found by `mesh_equiv` on `portal_harbor_crane`
(2026-12-28) · Rust realizer (native and browser)

**STATUS — FIXED (2026-12-28), Rust.** `manifold-rust` 0.10.0 repairs the ear clipper.
With 0.9.2, 33 of 150 random plates with 1 to 7 holes were wrong.

```
d = shape {
  part plate = (disc(0.5) ∖ (disc(0.1) |> move((0.35, 0, 0))) ∖ (disc(0.1) |> move((-0.2, 0.3, 0)))
    ∖ (disc(0.1) |> move((-0.2, -0.3, 0)))) |> extrude(0.2)
}
```

The plate must fill z from 0 to 0.2. `aitna realize --json` gives a mesh from z = -0.2
to 0.2, with a volume of 0.165 in place of 0.138. With one hole or two holes, the
result is right. An `annulus` in place of the `disc` does the same. Blender builds the
plate correctly. No diagnostic fires. The crane builds its sheaves from a hub, a rim and
spokes.

---

## AF-71 — the reference bends a thin `extrude(annulus)` that is moved in x and y

**Kind:** a small error in the reference mesh · found with AF-70 (2026-12-28) · Blender
backend

**STATUS — FIXED (2026-12-28).** The trigger is the distance from the origin, z included.
`SOLIDIFY` computes a direction of its own for each vertex, and its error grows with that
distance over the size of a face. The normals of the mesh have no such error. The backend
now places the new skin itself (`realize.py::_solidify_mod`). No mesh or material golden
moves. The depths in nine records of the geometry review move by 2.5e-6 at most.

```
t = shape {
  part a = annulus(0.0049, 0.0054) |> extrude(1) |> move((0.1, 1.5, 0.3))
}
```

The vertices of `a` lie at radii from 0.00487 to 0.00544 in the Blender mesh, an error of
4e-5 on a wall of 5e-4. Float32 storage at 1.5 explains 1e-7. A move in x alone or in y
alone keeps the radii. The Rust realizer gives 0.0049 and 0.0054. The volume of the wall
moves by 0.25 %, so `mesh_equiv` fails the part. `sweep(annulus(…)) along (segment(a, b))`
is right in both kernels, and the crane uses it for its ropes.

---

## AF-72 — `I-LET` does not see a repeated call of an imported shape

**Kind:** checker divergence · found by `diag_surface` on `portal_harbor_crane`
(2026-12-28) · Rust only

**STATUS — FIXED (2026-12-28), Rust.** `part a = lib.unit(x: 1, y: 2)` and
`part b = lib.unit(x: 1, y: 2)`: the Python checker suggests a `let`, and `aitna check`
does not. The crane writes one size of its second clevis as `ram_arm * soft`, so the two
calls are not one expression.

---

## AF-73 — an attach inside an instance loses its host when the instance is attached

**Kind:** IR divergence · found by `ir_equiv` on `portal_harbor_crane` (2026-12-28) ·
Rust only

**STATUS — FIXED (2026-12-28), Rust.**

```
unit = shape {
  part turn_table = cube(0.1)
  part lid = cube(0.05)
  attach lid to:((planar(normal: (0, 0, 1)) on turn_table) @ center)
  anchor foot = (planar(normal: (0, 0, -1)) on turn_table) @ center
}
top = shape {
  part base = cube(1)
  part u = unit()
  attach u to:((planar(normal: (0, 0, 1)) on base) @ center) by:u.foot
}
```

The reference writes `u::lid` with `attach_parent: u::turn_table`. The Rust compiler
writes `base`. The poses are equal, so only the wire and the `mate` edges show it. The
crane gives each turning part of its tool a hinge of its own on one driver.

---

## AF-74 — an axis that a `fn` returns loses its exact value

**Kind:** IR divergence · found by `ir_equiv` on `portal_harbor_crane` (2026-12-28) ·
Rust only

**STATUS — FIXED (2026-12-28), Rust.** The value of a segment keeps its exact ends. With
`fn line(x: Scalar): Path = segment((x, -0.02, 0), (x, 0.02, 0))` and
`joint j = hinge wheel to:(axis(line(0.1))) -> a = turn`, the reference writes the exact
`x.pivot` and `x.axis` of the joint, and the Rust compiler writes neither. With the
`segment` written inside `axis(…)`, both write them.

---

## AF-75 — four things that cost time on the new `sensor_tower` (2026-12-28)

Each one is legal, and each one gives a wrong or a surprising result.

1. **`anchor top = unit.port` reads the port before the seat.** `radar` is attached
   7.5 m up, and `anchor top_point = radar.tip` gave z = 1.096. `attach … to:unit.port`
   reads the seated port. Proposal: read the seated frame in both places, or refuse
   the first. The asset writes the number.
2. **A material param does not animate through a sub-shape argument.**
   `top_section(glow: beacon)` with `glow` in a `finish` makes `beacon` a channel that
   rebuilds the geometry (`W-ANIM-GEOM`). The route that works is a `finish` at the
   composition site: `finish top.lamps with:pulse`. The cheatsheet now says so.
   Proposal: follow the param through the call.
3. **A seat on a `let` operand binds no part.** `attach bolts to:(planar(…) on plate)`
   with `let plate` inside `part body = plate ∪ …` seats the bolts, but `I-LOOSE` still
   calls `body` and `bolts` unrelated. A unit that is itself attached to a port binds all
   its parts, so the asset is a kit of units on one plain part.
4. **`I-SEAM` does not see a third part in the gap.** Two flanges with a deck plate
   between them read as a seat that missed by the thickness of the plate.

---

## AF-76 — four things found while two corpus models got a new design

**Kind:** mixed, one repro each · found with `work_lamp` and `maintenance_gantry`
(2026-12-28)

**STATUS — OPEN, untriaged.**

**1. `fill` does not realize.** Both checkers accept `part a = fill(∂ cube(1))`, the
example of the cheatsheet. Rust drops the part (`EvalError: unsupported head 'fill'`), and
the Python build gives 0 parts. There is also no way to turn a `polyline` meridian into a `Solid`: a
closed `revolve` is a `Surface`, so no boolean accepts it.

**2. A mount on `@ center` moves when the host grows.** A ring mounted on the underside of a
lamp base was concentric. A cord joined to the base on one side then moved the ring by
0.05, because `planar(…) on base @ center` is the centre of the bounding box. No
diagnostic said so. Only a render showed it.

**3. A lens through a tilted face is refused in Rust.** A cone and a coaxial cylinder that
passes through its end face, both turned by `roty(pi / 2 + 0.45)`: the union of two such
pairs with other solids gives `boolean operand a self-intersects` at 7 of 11 positions
along Z. The kernel stores float32, so the tilted end face is not flat. The same pair on a
cardinal axis passes at all 11.

**4. Two rules do not see a relation inside a nested instance.** `I-LOOSE` reports two parts
that an `attach` or a joint of the sub-shape relates. The id of an anchor two instances
down also differs: `upper::arm::service::pin_ax` in Python, and
`upper::arm__service__pin_ax` in Rust. `ir_equiv` fails on it.

---

## AF-90 — `round(r)` on a flat region gives sharp corners

**Kind:** silent wrong output, both kernels · found while `loft` learned to read rounded
sections (2026-12-28)

**STATUS — FIXED (2026-12-28).** Every reader takes the exact outline, and a region without
one is `E-CAP` (op-sem §3.4, "Rounded corners of a flat region"; DECISIONS). `bevel` of a flat
region is a warning (AF-95).

```
x = shape {
  part plate = quad(1, 0.6) |> round(0.1) |> extrude(0.05)
}
```

The plate has four sharp corners. Op-sem §3.3 gives `round` on a `Surface{Planar}` the
meaning of a 2-D contour, and the checker accepts it. The realizer sends the flat mesh to
the edge bevel of a solid, which finds no edge between two faces and changes nothing. No
diagnostic tells the author.

A scan of 450 corpus shapes found no use of it.

**Proposed fix.** Let the realizer of a flat region read `loft.section`, which has the exact
outline: lines and arcs. `round` of a region without such an outline must then be `E-CAP`.

---

## AF-91 — Rust: `loft(disc, quad)` had faces that point inward

**Kind:** kernel divergence, silent · found while the two forms of `loft` were compared
(2026-12-28)

**STATUS — FIXED (2026-12-28).**

```
x = shape {
  part a = loft(quad(1), disc(0.5) |> move((0, 0, 1)))
  part b = loft(disc(0.5) |> move((0, 0, 1)), quad(1))
}
```

The two parts are one solid. Blender gave the signed volume 0.928 for both. Rust gave 0.912
for `a` and 0.697 for `b`, with the same area. `realize::bridge_rings` had two defects.

1. Where a ring rests on one point, it wrote a quad with a repeated corner. Half of that quad
   is a triangle with no area. It agrees with every neighbour, so `recalc_normals` turned
   some faces of the wall inward. The bridge now writes a triangle there.
2. It moved the start of the SECOND ring only. A coarse second ring has too few starts to fit
   a fine first ring. The ring with more samples now moves.

Rust now gives 0.925 for both. The rest of the difference is the choice of the triangles
between two rings with different counts, which stays best-effort.

---

## AF-92 — Rust: a two-profile tube that goes down faces inward

**Kind:** kernel divergence, silent · found while AF-91 was fixed (2026-12-28)

**STATUS — OPEN, untriaged.**

```
x = shape {
  part a = loft(circle(0.5), circle(0.3) |> move((0, 0, 1)))
  part b = loft(circle(0.5) |> move((0, 0, 1)), circle(0.3))
}
```

`b` has the signed volume 0.251 in Blender and −0.251 in Rust. The realizer in Blender turns
the faces of the open tube outward. `realize::bm_loft` calls `recalc_normals` for a capped
loft only, so the wall of a tube keeps the side that `bridge_rings` gives it.

**Proposed fix.** Decide the front first. The list form has the front profile × ruling for a
tube (op-sem §3.4), and Blender's result for two profiles is the outside. Then make both
kernels agree.

---

## AF-93 — Blender: `extrude` of a union of a curved region lost volume

**Kind:** silent wrong output in the reference, kernel divergence · found while AF-90 was
fixed (2026-12-28)

**STATUS — FIXED (2026-12-28).**

```
x = shape {
  part a = (disc(0.5) ∪ quad(1.3, 0.3)) |> extrude(0.1)
}
```

The volume is 0.08781. Rust gave that, and Blender gave 0.08650. The outline of the union has
collinear points, and the tessellation of the flat result made a triangle on three of them.
That triangle has no normal, so a corner of the sheet took a wrong side, and `extrude` moved it
down. `realize._no_flat_triangles` now removes such triangles.

---

## AF-94 — `hull(a, b)` used `a` only

**Kind:** silent wrong output, both checkers accepted it · found while AF-90 was fixed
(2026-12-28)

**STATUS — FIXED (2026-12-28).** `hull(a, b)` is `E-ARG` in both checkers and at build, and the
message shows `hull([a, b])`. AF-96 lists the other heads with this defect.

**CHANGED the same day, by a ruling of Alex:** "both forms of hull syntax should work." `hull(a, b)`
is now `hull([a, b])`, and `hull()` stays `E-ARG`.

---

## AF-95 — `bevel` of a flat region did nothing, and `round(x, r)` was not built

**Kind:** silent no-op, and a checker that accepted what the build refused · found while AF-90
was fixed (2026-12-28)

**STATUS — FIXED (2026-12-28).** `bevel` of a flat region is `W-BEVEL-FLAT` in both checkers, and the
region stays as it is (DECISIONS). `round(x, r)`, `bevel(x, r)` and the call form of the transforms
build in both kernels as the pipe form does.

---

## AF-96 — other heads dropped a surplus argument in silence

**Kind:** silent wrong output, both checkers accepted it · found by a probe of each geometry head
with one argument too many (2026-12-28)

**STATUS — FIXED (2026-12-28).** `vocab.OPERANDS` and its twin `sem.rs::operand_error` hold the fewest
and the most operands of each head, and its legal form. Both checkers and both builds give `E-ARG`
with the same text, for a surplus operand and for a missing one. The heads: `group`, `hull`,
`bridge`, `smoothmin`, `section`, `faces`, `edges`, `boundary`, `fill`, `mesh`, `field`, `sweep`,
`double_sided`, `extrude`, `thicken`, `shell`, `offset`, `revolve`, `round`, `bevel`.

No program in the corpus, the library, the IDE examples, the README or the cheatsheet used a dropped
argument. AF-97 was the same defect in the flat primitives.

---

## AF-97 — the flat primitives and some paths dropped a surplus argument

**Kind:** silent wrong output, both checkers accepted it · found by the probe of AF-96 (2026-12-28)

**STATUS — FIXED (2026-12-28).** `disc`, `quad`, `square`, `plane`, `ngon`, `polygon`, `annulus`, `sector`,
`circle`, `rect`, `segment`, `arc` and `elbow` are in the table of AF-96. A named parameter counts as an
operand, so `disc(1, radius: 2)` is `E-ARG` too. `elbow(a, b, c)` put every point at the origin; it takes
its points by name only.

No program in the corpus, the library or the IDE examples changed its verdict. Five test sources used an
`arc` without a center, which never built. They have a center now, and their expected codes stay.

---

## AF-98 — an unknown named argument of a geometry head was dropped in silence

**Kind:** silent wrong output, both checkers accepted it · found while AF-97 was fixed (2026-12-28)

**STATUS — FIXED (2026-12-28).** `vocab.SIGNATURES` lists the arguments of every built-in head, and both
checkers and both builds refuse the rest (DECISIONS, "Nothing is ignored"). `quad(1, zzz: 2)` was a
square of side 1. The same change covers a user `fn` and a `shape` (AF-114), a piped `weld`, `min` and
`max` of three numbers, and a wrong name in a `finish … with:` or an `ease:`, which dropped the whole
finish or curve in the Python build.

---

## AF-170 — `hull` built nothing in Rust, and dropped flat shapes, paths and points in Blender

**Kind:** silent wrong output, both checkers accepted it · found by Alex (2026-12-28)

**STATUS — FIXED (2026-12-28).** Every `hull(…)` passed the check, and the Rust kernel then said "no
parts to export". In Blender two discs worked, but two discs in one plane gave a mesh with volume 0, and
two `circle` paths or four points gave no part and no message. A `halfspace`, a `Frame` or a number was
accepted too.

`hull` now takes any set of points in both kernels (op-sem §3.6). The sort comes from the text, and
the rule is a ratified decision (DECISIONS, "`hull` takes any set of points").

---

## AF-99 — `shell` of a solid with arcs differs between the kernels

**Kind:** kernel divergence, small · found with the probe of AF-90 (2026-12-28) · it does not need
`round`

**STATUS — OPEN, untriaged.**

`sector(0.4, 0, 2) |> extrude(0.2) |> shell(0.02)` has the volume 0.014598 in Blender and 0.014117 in
Rust. `quad(1, 0.6) |> round(0.1) |> extrude(0.1) |> shell(0.02)` gives 0.031504 and 0.031729. A box and a
full cylinder agree. The two kernels differ in the even offset of a vertex where wall steps of
different angles meet.

**Proposed fix.** Port the weights of Blender's Solidify for such a vertex. `mesh_equiv` then grades a
hollow rounded plate.

---

## AF-151 — `W-OVERLAP` between a flat part and a solid differs between the kernels

**Kind:** divergence of the review, tier `animation` · found with the probe of AF-90 (2026-12-28) · it
does not need `round`

**STATUS — OPEN, untriaged.**

A `disc(0.4)` part and a `cube(0.04)` part at the origin cross each other. Rust reports `W-OVERLAP`, and
Blender does not. For a `quad` part both report it.

**Proposed fix.** Decide whether a flat part can overlap a solid, and give both kernels that rule.

---

## AF-110 — `faces from` loses a flat face when two bevelled extrudes share a side plane

**Kind:** wrong material, silent · found while the hexapod got its worn edges
(2026-12-28) · Rust; the Blender reference is right

**STATUS — FIXED (2026-12-29).** The two slabs hold the same `quad(0.4, 0.2)`, and the identity of
a face in Rust was the structure of its node. So `faces from steel` also took the flat faces of the
outer slab. A node that occurs more than one time in a part now has an identity that names its parent
too (`select.rs::part_ids`; RESEARCH, "Equal nodes of two operands shared one face identity"). Rust
gives PAINT 0.1555 and STEEL 0.0179. No GLB of the corpus changed. What stays: the rims of the two
slabs lie in the same planes, and no rule says which operand owns a face that both have. Blender
gives all of it to `steel`, and Rust gives the two short sides, 0.0019 m², to the outer slab.

**One case stays OPEN, for a ruling.** Two operands with EQUAL text, which only the part moves apart:
`let a = cyl(0.1, 0.4)`, `let b = cyl(0.1, 0.4)`, and `part p = plate ∪ (a |> move(…)) ∪ (b |> move(…))`.
`faces from a` paints both bosses in Rust (0.5649 m²) and one in Blender (0.2809 m²). The wire gives
the target as a copy of its geometry, and the two copies are equal, so no reader of the IR can tell
them apart. It needs a new key on the wire that says WHICH occurrence. With the `move` in each `let`,
the two operands differ, and Rust is right (`operand_faces.rs`).


```
fn slab_of(thick: Scalar, chamfer: Scalar): Solid = quad(0.4, 0.2) |> extrude(thick) |> move((0, 0, -thick / 2)) |> bevel(chamfer)
d = shape {
  let steel: Solid = slab_of(0.012, 0.002)
  part a = slab_of(0.016, 0.0055) ∪ steel
  finish a with: material(name: "PAINT", base_colour: (1, 0.4, 0))
  finish (faces from steel) with: material(name: "STEEL", base_colour: (0.3, 0.3, 0.3))
}
```

`steel` is thinner, so only its rim comes through the chamfer. Its two flat faces are
inside the other slab. Painted areas, in square metres:

| | PAINT | STEEL |
|---|---|---|
| Blender | 0.1536 | 0.0198 |
| Rust | 0.0085 | 0.1650 |

Rust gives the flats of the OUTER slab to `steel`. The condition is the four side planes
that both slabs share. With the outline of `steel` 1.5 mm smaller, Rust gives 0.0138
to STEEL, which is right. `cube` in place of `quad |> extrude` is right too. The `fn` is
not the cause: the same text written out twice gives the same areas.

**What the hexapod does instead.** The steel plate is `inset` by 1 mm.

---

## AF-111 — the IDE compiles the whole asset 48 times before it draws a clock-driven instance

**Kind:** the first frame is slow · found while the hexapod was timed (2026-12-28) ·
Rust kernel and IDE

**STATUS — FIXED by #83.** The IDE draws the first frame before the tracks, and one compile
serves all keys. The hexapod now has its first frame after 1.4 to 1.6 s, on the same 4 cores.

The defect was this. `recompileTimed` (`ide/src/main.js`) awaited the tracks before
it started the realize. `channel_tracks_of` compiled the asset once per sample, 24 times
for each coupled channel, and the first realize baked the clip with 24 compiles more.
`compile::joint_rests` served all keys from one compile only when the param reached the
DOFs of DIRECT joints. The idiom of the cheatsheet for a gait,
`leg(phase: drive + k * pi)`, passes the clock as an argument of an instance, so it took
the slow path.

Measured before the fix in headless Chromium on 4 cores, first frame:

| asset | first frame | of it: tracks | first realize call | the mesh alone |
|---|---|---|---|---|
| `portal_harbor_crane` | 10.7 s | 5.2 s | 5.0 s | 0.4 s |
| `hexapod`, new, the head on a library unit with its own clock | 30.0 s | 13.8 s | 15.4 s | 0.3 s |
| `hexapod`, new, the head on direct joints | 19.0 s | 10.2 s | 8.1 s | 0.3 s |

One native compile of the hexapod takes about 130 ms. In a callgrind profile,
`source_ref_value` has 25 % of the instructions, and `harvest_copy` spends most of the
rest on serde round trips of `Geo` through `serde_json::Value`.

**The fix that the entry proposed.** Any one of: evaluate the DOF expressions of an instance argument
without the geometry (`joint_rests` for instances); draw the mesh before the tracks
arrive; share one set of compiles between the tracks and the clip.

---

## AF-112 — a clip closes on its first key, so a conveyor runs backwards

**Kind:** wrong motion in the export, silent · found on the track of the hexapod
(2026-12-28) · Rust `export glb`; the Blender export is not measured

**STATUS — DONE for the Rust export (2026-12-28) and the live view (2026-12-29).** The closing key has the value at the end
of the domain, and a jump inside a clip has two keys (DECISIONS, "A jump in an exported clip
is two keys"). The Blender export writes no closing key, so it does not run back there. Its
jumps inside a clip are open, and nothing reads that clip (TECH_DEBT, "The clip of the Blender
exporter has no keys at a jump").

```
d = shape {
  param drive: angle in 0..tau = 0
  part belt = cube(0.1)
  let run: distance = drive / tau
  joint go = slide belt to:(segment((0, 0, 0), (0, 1, 0))) -> s = run
  animate drive loop period: 4
}
```

The 25 keys of the GLB go 0, 0.042, … 0.958, 0. `sample_channel_closed` reads the last key
at phase 1, and the sweep wraps to the value of phase 0. For a full turn both are one pose.
For a slide they are not: the belt goes back by its whole travel in the last 1/24 of the
loop. A repeated pattern (slats, a chain, a texture) needs the value at the END of the
domain there. The IDE viewport is right, because its table ends at the end of the domain.

**Proposed fix.** Evaluate the closing key of a `loop` channel at `hi`, not at `lo`. Where
the two poses are equal nothing changes, and where they differ the player jumps at the loop
point, which is what `loop` says.

---

## AF-113 — the copies of a stamp do not share a mesh in the GLB

**Kind:** file size · found with AF-111 (2026-12-28) · Rust `export glb`

**STATUS — FIXED (2026-12-29),** DECISIONS "Copies of a part share their vertices in the
GLB". The hexapod is 1.46 MB for 3.23. `map(count: 6) of { k: index -> leg(…) }` gives six legs whose
parts have equal geometry in their joint frames. The hexapod writes 146 meshes for 146
nodes. The vertex and index data of the six legs take 2.03 MB of 3.36 MB, and one leg needs
0.34 MB. The old hexapod did the same with 13 meshes.

**Proposed fix.** Key each mesh on its bytes in the joint frame, on a grid as in
`solid_bakes`, and let the nodes of equal meshes point to one mesh.

---

## AF-114 — a call of a `fn` drops an argument that has no parameter

**Kind:** silent acceptance · found when a mast of the hexapod stood in the wrong place
(2026-12-28) · BOTH kernels

**STATUS — FIXED** (tested on 2026-12-29 on the 0.2.0 tree): ``E-ARG fn `f` got 2 arguments. It
takes `a` ``, and the export refuses the program. The rule is in DECISIONS.

```
fn stud(r: Scalar, h: Scalar): Solid = cyl(r, h)
d = shape { part a = stud(0.1, 0.2, (5, 0, 0)) }
```

Both checkers print no diagnostic, and the stud stands at the origin. The third argument is
gone. A built-in head refuses this (`E-ARG`). The case is common after an edit: a `fn` loses
a parameter and one of its calls keeps the argument.

**Proposed fix.** `E-ARG` for more positional arguments than parameters.

---

## AF-115 — the timing report skips each program that imports the library

**Kind:** a tool that does not see the slow assets · found with AF-111 (2026-12-28) · IDE

**STATUS — FIXED (2026-12-29).** The report opens a program that imports by a path as one file
(`inline-imports.mjs`, `workspaceFiles`). Only `spaceship_patrol` is still skipped, by name: its library
file imports another file. Before, `ide/tools/pipeline-timings.mjs browser` reported `hexapod`,
`sensor_tower` and `portal_harbor_crane` as `skipped` ("imports a file that the flat browser
workspace cannot hold"). These are the three heaviest assets that the IDE ships, and it opens
them as folded sources.

**Proposed fix.** Read such a program through `inlineImports`, as `sync-examples.mjs` does.

---

## AF-116 — a second clock thins the keys of the first one

**Kind:** quality limit with no message, a second case of AF-67 · found on the hexapod
(2026-12-28) · Rust `export glb`

**STATUS — FIXED** (tested on 2026-12-29 on the 0.2.0 tree): clocks of 4 s and 16 s in one clip
get 384 keys in 16 s, so 96 for each cycle of 4 s. The 24 keys cover the SHARED loop. With a gait of 4 s and a
head that looks around in 16 s, the gait gets 6 keys per cycle, and the feet slip. With
24 keys per cycle the slip between two keys stays under 0.13 mm for a stride of 380 mm.

**What the hexapod does instead.** Both clocks have a period of 4 s, and the head gets its
variety from a second harmonic.

**Proposed fix.** 24 keys per cycle of the FASTEST channel.

---

## AF-117 — the reference cannot see `faces from` a `loft([a, b, c])`

**Kind:** wrong material, silent, and on another part · found by `material_equiv` on the
hexapod (2026-12-28) · Blender backend; Rust is right

**STATUS — FIXED (2026-12-29),** with both parts of the proposed fix. The node has an identity, and a
part that does not hold the operand has none of its faces.

```
d = shape {
  let nose: Solid = loft([disc(0.2), disc(0.3) |> move((0, 0, 0.3)), disc(0.1) |> move((0, 0, 0.6))])
  part a = (cube((1, 1, 0.2)) ∪ nose) |> move((0, 0, 2))
  finish a with: material(name: "PAINT", base_colour: (1, 0.4, 0))
  finish (faces from nose) with: material(name: "NOSE", base_colour: (0.3, 0.3, 0.3))
}
```

Blender paints no face with NOSE, and Rust paints 0.88 m². With the two-profile
`loft(a, b)` both are right. `geo.py` gives a source identity to the node types of
`GEO_TYPES`, and the faces of a `LoftN` get none. The lookup then falls back to a search by
distance over EVERY part, in the frame of the operand before its seat. On the hexapod it
painted the slats of the track, which lie where the unseated hull was drawn.

**What the hexapod does instead.** `loft([…]) |> move(…)`: the move has an identity, and it
takes the faces that have none.

**Proposed fix.** Add `LoftN` to `GEO_TYPES`. Also hold the search by distance to the part
that consumes the operand.

---

## AF-118 — a debug build overflows a test stack on a large asset

**Kind:** red test on `main`, and a depth limit with no message · found while the gates of the
hexapod ran (2026-12-28) · Rust

**STATUS — DONE (2026-12-29).** #81 gives each test thread 16 MiB (`rust/.cargo/config.toml`).
An evaluation inside more than 256 definitions is now `E-CONSTR` in both kernels, and Rust refuses
before the end of its stack, in the browser too (RESEARCH, "The stack of the evaluator"). A `fn`
that calls itself each time, and a chain of 1500 `let`s, ended a release build. The checker refuses
that `fn`. `cargo test -p aitna-core --test fn_memo_corpus` aborted
with a stack overflow on `main` at `9063ab67`, without the new hexapod. A test thread has 2 MB. With
`RUST_MIN_STACK=4194304` the test passes. The least stack for `aitna compile` in a debug
build, by `ulimit -s`:

| asset | stack |
|---|---|
| `portal_harbor_crane` | 2300 to 2600 KB |
| `hexapod` | 1300 to 1600 KB |
| `sensor_tower` | 1000 to 1300 KB |

The evaluator recurses through each lazy `let`, `fn` and instance argument. A release build
uses less, and the browser IDE opens all three.

**What the hexapod does.** It binds each joint angle of a leg to a `let` (`femur_now`), so
the rams do not evaluate the kinematics again below the scope of the library unit.

---

## AF-150 — Python shares one material between the copies of a named sub-assembly

**Kind:** Python evaluator, silent · (2026-12-28)

```
import "lib/piston_ram" as pr
x = shape {
  let v = pr.strut()
  part p = linear(count: 2, offset: (0.5, 0, 0)) of { v }
}
```

With `of { pr.strut() }`, both kernels give each copy its own `mid`. With the `let`,
Python gives both copies the `mid` of the first, and Rust does not. The colours are
the same. The difference is the number of GLB material slots.

`test_naming_law` finds it on `portal_harbor_crane` (`part rams`), but only when the
random sample picks that site, so the Python gate fails on some runs. Replay:
`python3 -m aitna.test_naming_law --seed=3430152730`.

**STATUS — FIXED (2026-12-28).** Python evaluated the `let` once and reused the value, the
`mid` of each material included. Each read of the name now gives the unit's own materials a
new `mid` (`evaluator.py::Env._unit_mids`). A material that the unit receives from the scope
around it stays shared. Three pairs hold it (`HOLDS`, "AF-150").

---

## AF-143 — the GLB drops `finish <array> with:[…]` on a plain array

**Kind:** wrong material in the GLB, with a warning · Rust · (2026-12-28)

**STATUS — DONE (2026-12-28).** The lamps of `indicator_console` came out on
`aitna_default`, with `W-FINISH-DROPPED` ("not ported"). The realizer now records which
triangles each copy of the array made (`Mesh::copies`), and `finish.rs` paints copy `i`
with entry `i % len`, as `realize.py::_realize_group_cycled` does. A `finish all` leaves
these parts alone in both kernels, and of two cycles on one part the last one applies.
A material that an `animate` drives keeps its channel: `--target godot` writes one
channel for each lamp.

The material gate moved: SKIP 12 → 2, PASS 1931 → 1941, FAIL 0. No golden changed.

---

## AF-142 — an image that does not load is silent in the GLB export

**Kind:** silent wrong output · both kernels · (2026-12-28)

**STATUS — DONE (2026-12-28).** `texture(image: "/etc/hostname")` and a path to no file
exported with exit 0 and no message. The design says what the surface shows: the
magenta missing-texture marker (RESEARCH, "A failed image import renders MAGENTA/black").
It did not say that the export must speak.

The export now reports `W-TEX-IMAGE` with the path and the reason: the file does not
exist, it is not a PNG or a JPEG image, or its data is damaged. The export decodes the
whole file, because a good signature with a broken body reached the GLB. It is a warning
in `check` and `review`. In `aitna export glb` it was one too, and since 2026-12-29 it is an
error (DECISIONS, "An export stops at an image that does not load"). Two surfaces
changed: a file that is not an image shows the marker (it was a flat colour), and so does
a WebP or another format that glTF cannot carry. In Python, Blender opened a file that is
not an image without an error, so `_load_image` now reads the size. An image inside a
composed texture had its message already (`W-TEX-TREE`).

---

## AF-145 — an array with a large count ends the process

**Kind:** abort · both kernels · (2026-12-28)

**STATUS — DONE (2026-12-28).** `grid(rows: 100000, cols: 100000, gap: 1) of { cube(.1) }`
ended with "memory allocation of 1360000000000 bytes failed" and an abort. In the browser
an abort ends the wasm instance.

One array now makes at most 10000 copies (`vocab.MAX_COPIES`, both kernels), the arrays
inside it included. The largest corpus array has 210. The checker refuses a constant count
with `E-ARG` and the count. The evaluator refuses a computed count with the same text
before a frame exists: the Rust compile stops, and Python drops the part with a skip row.

Why 10000: 10000 cubes export in 0.8 s and 160 MB, 40000 in 6 s and 620 MB, and 100000 in
31 s and 1.5 GB. A limit on copies is not a limit on memory: 10000 spheres take 22 s and
3.3 GB.

---

## AF-146 — a deep expression ends the parser with a stack overflow

**Kind:** abort · both kernels · (2026-12-28)

**STATUS — DONE (2026-12-28).** 50000 nested parentheses ended the Rust CLI with a stack
overflow, and Python with a `RecursionError`. The two kernels also failed at different
depths: parentheses at 64 in Python and at 1000 in Rust.

Both parsers now refuse a program with more than 64 open brackets, or with an expression
more than 500 operators deep, with `E-PARSE`, the depth and the limit (GRAMMAR_SPEC §1.7).
The deepest corpus program has 12 and 24. A program at both limits must pass every later
stage too. In the wasm module it did not, because the stack was 1 MB, so the module now
links with 8 MB (RESEARCH, "A wasm instance has a 1 MB stack").

**Not fixed.** The Rust checker takes too long on deeply nested `of { … }` bodies (AF-144).

---

## AF-144 — the Rust checker doubles its time with each nested `of { … }` body

**Kind:** slow · RUST · found with AF-146 (2026-12-28)

**STATUS — FIXED (2026-12-28).** `Sem::infer_stamper` infers the body once, with the sort of
the binder. Seven forms took 82 to 214 ms at depth 16 and take 2 ms; depth 28 takes 3 ms. Over
2371 programs no finding is new or lost. In 8 of them the order of two findings changed, and it
is the order of the Python checker now. Before the fix: main at `6ccf1786` gives the same times.
`linear(count: 1, offset: (1, 0, 0)) of { … }` in itself, checked with `aitna check`:
18 levels take 0.6 s, 20 levels 2.5 s, 22 levels 9.4 s. Python takes 0.1 s for 28 levels.
The corpus nests two or three levels.

**Cause.** `Sem::infer_named_and_clauses` infers the body, and then `Sem::block_elem`
infers it again for the element sort, so each level doubles the work.
**Proposed fix.** Infer the body once and keep its type. The order of the diagnostics and
the `Index` sort of the binder (`closure_ordinal`) must not change.

---

## AF-121 — `alpha` does not reach the GLB, so glass is opaque

**Kind:** wrong material, silent · found with AF-120 (2026-12-28) · Rust exporter
(native and browser)

**STATUS — DONE (2026-12-28).** `alpha` is the fourth number of `baseColorFactor`, and it
alone sets `alphaMode: BLEND`. `transmission` rides `KHR_materials_transmission`, with `ior`
in `KHR_materials_ior`. Every `--target` gets both extensions: they are listed as used and
not as required, so a consumer that does not read them shows the surface without the light.
A material with `transmission` and no `alpha` was `BLEND` and is now `OPAQUE`, as glTF asks:
transmission is not coverage. An animated `alpha` still has no channel in the GLB.

```
top = shape {
  part pane = cube(1)
  finish pane with: material(base_colour: (0.7, 0.8, 0.9), alpha: 0.2)
}
```

The GLB material is `"alphaMode": "BLEND"` with `"baseColorFactor": [0.7, 0.8, 0.9, 1.0]`.
The fourth number must be 0.2. `realize.rs` reads `alpha` into a local that only sets
`alphaMode`. The IDE shows this GLB, so a window there hides what is behind it.
`transmission` has no effect either (no `KHR_materials_transmission`).

**What the hatch does instead.** The cover of its mechanism is a grating. `cover: 2` is
the glass, and it is not the default for this reason only.

**Proposed fix.** Write `alpha` into `baseColorFactor[3]`, and write the transmission
extension.

---

## AF-80 — `scale` after `extrude` does not scale the height

**Kind:** both kernels, SILENT · found in the rebuild of `night_runner` (2026-12-28)

**STATUS — FIXED (2026-12-28), with AF-137, the same defect found again.** A `scale` now scales every
length of the value below it, in both kernels (spec §3.2). `extrude`, `thicken`, `shell`, `offset`,
`bevel`, `round` of a solid, `smoothmin`, the `fillet:` of a `weld` and the `gap:` of a `fracture` had
the defect. `scale_lengths.rs` and `test_geo.py::test_scale_lengths` hold one table of 16 programs and
4 scales. Two corpus assets changed: `debris_field` (`rocks`, volume −2.8 %) and `cobble_tile`
(`cobbles`, −0.2 %), because each stone is a beveled solid that `scatter` scales.

```
x = shape {
  part a = quad(1, 1) |> extrude(1) |> scale(0.1)
  part b = quad(1, 1) |> extrude(1) |> scale((1, 1, 0.1))
  part c = cyl(0.5, 1) |> scale((1, 1, 0.1))
}
```

`a` is 0.1 × 0.1 × 1, and its volume is 0.01, not 0.001. `b` keeps its height of 1.
`c` is correct. The scale reaches the profile of the extrude, and nothing scales the
extrude distance. The Blender reference gives the same meshes, so no
differential gate can see it. The checker reports nothing.

**Proposed fix.** Apply a scale to the solid that `extrude` makes, in both kernels.
Before the fix, the way around was to scale the profile and write the distance.

## AF-81 — `finish part.front` on a curved panel paints a part of the front

**Kind:** Rust realizer, SILENT · found in the rebuild of `night_runner` (2026-12-28)

**STATUS — FIXED (2026-12-28), with AF-171.** The whole front of the panel gets the paint: 2.91 m².
The front of `loft([a, b, …])` is `∂p₁ × ∂p₂`. For the ribs below it looks DOWN, so the outer skin
is `hood.back`.

```
x = shape {
  fn rib(x: Scalar): Path = catmull([(x, -0.8, 0), (x, -0.5, 0.6), (x, 0, 0.8), (x, 0.5, 0.6), (x, 0.8, 0)])
  part hood = loft([rib(0), rib(0.4), rib(0.8), rib(1.2)]) |> double_sided(front: outer, back: inner) |> thicken(0.012)
  finish hood with: material(base_colour: (0, 0, 0))
  finish hood.front with: material(base_colour: (1, 0, 0))
}
```

The front face of the slab has about 2.9 m² of area, and 1.6 m² gets the red
material. `select.rs::side` finds the one axis that the faces look along most, and it
keeps a face only when its normal is within 60° of that axis. This is right for a flat
slab. A curved panel has no such axis, so its steep flanks keep the base material, and
the border follows the mesh facets.

An author wants this for a painted panel: only the outer skin needs the texture. The
inner skin of the car takes one half of the texture atlas for nothing.

**Proposed fix.** Let `thicken` record the side of each face, and let `.front` read
the record. Until then, `.front` on a curved slab should be a refusal with a message.

## AF-82 — the first and the last span of a smooth loft are flatter than the design

**Kind:** language gap · found in the rebuild of `night_runner` (2026-12-28)

**STATUS — OPEN, untriaged.** The result is correct per the spec (op-sem §3.4, doubled
end sections). It is a design cost, not a kernel defect.

```
x = shape {
  fn row(x: Scalar): Path = catmull([(x, -0.5, x * x), (x, 0, x * x), (x, 0.5, x * x)])
  part near = loft([row(0), row(0.3), row(0.6), row(0.9)])
}
```

The sections lie on `z = x²`. The surface is up to 11 mm away from it, in the last span.
At an end section the tangent is the chord to the next section. So two panels that
sample ONE surface meet at a shut line with two different normals, and a highlight
breaks there.

**The workaround in the car.** Give a panel one section more than it needs at an edge,
and cut that span away with a boolean. Or make one loft of both panels, and cut the shut
line through it.

**Proposed fix.** Two candidates. A region of a surface as a part
(`S @ (a..b, c..d) |> thicken`, step 2 of the smooth-loft plan) cuts both panels from one
surface with no boolean. Or an optional tangent at the end sections, which §7 of that plan
leaves out.

## AF-83 — `W-OVERLAP` reads a wheel as deep inside a thin skin

**Kind:** review, both kernels · found in the rebuild of `night_runner` (2026-12-28)

**STATUS — FIXED on main by #77**, which confirms the witness. On the default car four false
overlaps are gone, and `body_shell` in `body_sides` falls from 173 mm to 6 mm. The cause was known: RESEARCH, "The parity walk calls a
point in the air inside when the ray clips a corner", and TECH_DEBT.

The body skin of the car is 12 mm thick, so no point can be more than 6 mm deep in it.
In 12 of 26 parameter vectors, `aitna review --tier=animation` reports a wheel part 55 to
274 mm deep in `body_sides`. The ray goes along +Z from a point of the wheel and grazes the
edge of a cut, where less than 0.1 mm of skin remains. A thin panel with many cuts meets
such a ray often. For one version of the car, Blender reported the left wheel and Rust the
right one, and `geo_review_equiv` failed.

**Proposed fix.** Confirm the witness of `W-OVERLAP` with the winding number, as
`W-CLASH` does (`review/clash.rs::winds`).

---

## AF-100 — `max(a, b, c)` drops its third argument

**Kind:** wrong value, silent · found while `solar_concentrator` was rebuilt
(2026-12-28) · BOTH kernels, both checkers

**STATUS — FIXED (2026-12-29).** `max` and `min` take two or more numbers and read them all, in both
checkers and both builds. One argument is `E-ARG`, and so are three for `atan2`. The table test of
`vocab.SIGNATURES` holds it for every head. The text below describes the state before the fix.

```
t = shape {
  part a = cube(max(1, 2, 3))
}
```

The cube has a side of 2. `min(3, 2, 1)` gives 2 as well. Both checkers report no
diagnostic. The cheatsheet lists `min` and `max` and states no number of arguments.

**What it cost.** The first radius of the mirror field was the maximum of three rules.
The third rule keeps the mirrors of one ring apart, and it did not hold. The default was
correct. The first random settings with 12 or 16 mirrors in the inner ring had mirrors that
could meet in the sweep. No review of the default can show this.

**What the asset does instead.** `max(max(a, b), c)`.

**Proposed fix.** Fold over all the arguments, or refuse the third one with `E-ARG`.

---

## AF-101 — one edit evaluates the still parts of a scene 36 times

**Kind:** compile time · found with AF-100 (2026-12-28) · Rust and browser

**STATUS — FIXED for this asset by #83 (2026-12-28).** The first frame no longer waits for the
motion, and one compile serves all the keys. `solar_concentrator` now draws in 0.7 s and moves
after 0.9 s. The text below describes the state before #83.

One edit of `solar_concentrator` in the IDE calls `evaluate`
36 times: once for the IR, 24 times for the tracks and 11 times for the clip. Each call
evaluates the whole shape. `drive` reaches the heliostats as an instance argument, so
`dof_reach::dof_only` refuses the one compile that would serve all the keys. The evaluation
is 80 % of the time to the first frame (2.4 s of 3.1 s, before the merge of #77; see AF-190). The tower, the tanks and the
roads do not read `drive`, and they cost as much in each key as about 25 heliostats.

**What the asset does instead.** It keeps two parts in the heliostat, it puts the still
half of each stand in arrays of the main shape, and its clock rests at both ends of the day.
The rest makes keys equal, and equal keys share one compile.

**Proposed fix.** Let `dof_only` follow a param into the argument of an instance whose own
DOF expressions are the only readers. Three compiles would then serve the edit.

---

## AF-102 — the cost of a part grows with its place in the file

**Kind:** compile time, a surprise · found with AF-101 (2026-12-28) · Rust

**STATUS — OPEN, untriaged.** `source_ref_value` (`compile.rs`) calls `byte_to_linecol` for
both ends of each statement, and that function counts from the start of the text. A copy of a
sub-shape does it again for each of its statements.

The same 12 lines, 50 copies of a shape with one joint, measured with callgrind on
`aitna compile`: 42 M instructions at the top of a file, and 120 M behind 250 lines of comment.
In a 24 KB asset it is about 15 % of each compile.

**What the asset does instead.** The heliostat stands first in the file. A longer header
comment above it would make each edit slower.

**Proposed fix.** Make the table of the line starts once for each source, and search it.

---

## AF-103 — a ring of literal numbers costs ten times a ring of floats

**Kind:** compile time, a surprise · found with AF-101 (2026-12-28) · Rust

**STATUS — OPEN, untriaged.** `place(ring(count: 60, radius: 1)) of { cube(0.01) }` costs
148 M instructions in `aitna compile`. With `start: varpi / varpi - 1`, which is 0 as a
float, it costs 16 M. The exact frames of the ring hold the cosines of 1/60 turn as algebraic
numbers, and each copy multiplies them. The author sees no difference in the source and no
message. `cube((0.3, 0.2, 0.01)) |> align(frame(…, normal: (-0.01, 0.01, 1)))` has the same
cause.

**Proposed fix.** Compute the exact chain of a ring frame only when a reader asks for it
(`W-ZFIGHT`, the wire), or state the float spelling in the cheatsheet.

---

## AF-104 — the GLB holds one mesh for each copy

**Kind:** file size · found with AF-100 (2026-12-28) · Rust GLB writer

**STATUS — OPEN, untriaged.** `linear(count: 50, …) of { unit() }` with one sphere in `unit`
writes 50 meshes and 48 000 stored triangles. The copies differ in their placement alone, but
the writer puts the placement into the vertices. A combinator of plain solids is one part, and
it stores all its copies too. In `solar_concentrator` the reflectors of one ring are one
mesh, and the file holds each of them. An instance in the source is thus not an instance in
the file, and a viewer cannot batch the draw calls.

**Proposed fix.** Write the mesh in the frame of the part, key it on its content, and put the
placement on the node.

---

## AF-105 — `I-SEAM` reads a ring of posts as one face

**Kind:** false positive · found with AF-100 (2026-12-28) · measured in the Rust review

**STATUS — OPEN, untriaged.**

```
seam = shape {
  part base = disc(3) |> extrude(0.1) |> move((0, 0, -0.1))
  part plate = disc(1) |> extrude(0.01)
  part posts = place(ring(count: 8, radius: 2)) of { cube(0.2) |> move((0, 0, 0.16)) }
  attach plate to:((planar(normal: (0, 0, 1)) on base) @ center)
  attach posts to:((planar(normal: (0, 0, 1)) on base) @ center)
}
```

`I-SEAM` says that the plate misses the posts by 0.05 and asks for an `attach` between
them. The plate stands inside the ring and is 0.9 away from each post. The rule compares
the bounding boxes of the two parts, and the box of the ring covers its empty middle.

**What the asset does instead.** Each array has a detail that reaches the ground: an earth
strap, a cable duct, a pipe shoe. The boxes then overlap and the rule does not fire.

**Proposed fix.** Compare the boxes of the connected components.

---

## AF-106 — two parts on one host may overlap, and no review says so

**Kind:** false negative · found with AF-100 (2026-12-28) · measured in the Rust review

**STATUS — OPEN, measured, not planned (2026-12-30).** The suggestion `I-OVERLAP` is written in both kernels on the
branch `fix/guest-overlap` and is not merged. It gives one row for each host, and it never asks about a guest
and its host. The reason to leave it out is at the end, with what would open it again.

```
sib = shape {
  part base = box((-1, -1, -0.1), (1, 1, 0))
  part a = cube(0.4) |> move((0, 0, 0.2))
  part b = cube(0.4) |> move((0.2, 0, 0.2))
  attach a to:((planar(normal: (0, 0, 1)) on base) @ center)
  attach b to:((planar(normal: (0, 0, 1)) on base) @ center)
}
```

`a` and `b` overlap by half of their volume. Without the two `attach` lines, `W-OVERLAP`
reports the pair at a depth of 0.2. With them, no tier reports it. The rule exempts a pair in one
relation component, because a seat may sink into its host. Two guests of one host have no
seat between them. A scene must attach everything to its ground to pass `W-FLOAT`, and then
`W-OVERLAP` checks nothing in it.

**What it hid.** A torque tube through solid bearings (0.016), pipes inside the tanks (0.010),
wheels inside a chassis (0.008). An independent check of the exported mesh found them.

**Proposed fix.** Exempt the pair of a guest and its host, and not the pair of two guests.

**Measured on 2026-12-29** with a prototype in both kernels, at the `animation` tier. The
prototype exempts a pair only when one part is a guest of the other. It covered 334 corpus
files and 13 IDE examples, without `scatter_dist*` and `coral_heat*`.

- 18 assets get 137 new pairs, and the two kernels give the same pairs. An exact boolean in
  Blender finds a shared volume in each pair. No `W-CLASH` row changes.
- 116 pairs are joins that the author made: a brace in a boom, a hose in a clamp, a lens in
  its case. That number comes from a reading of the sources. Five showcases (the harbor
  crane, the hexapod, the solar plant, the sensor tower, the iris hatch) would get a
  `W-OVERLAP` and have no real collision in these rows.
- 2 pairs are small and unclear: the truck wheels of `solar_concentrator` in a painted line,
  and the cables of `sensor_tower` through a flange.
- 19 pairs are collisions or wrong placement, and the assets need a correction:
  - `carousel_lamp`: each shade cuts the next one (4), and each bulb is inside a solid shade (4)
  - `port_carry_probe`: `ground` with `third__base`, `head__base` and `sign`, and
    `third__base` with `head__base`
  - `studded_plate`: `studs` with `fitting_a` and `fitting_b`
  - `desk_fan`: `head__housing` with `head__hub` and `head__blades`
  - `hull_detail_panel`: `vents` with `boxes`
  - `vent_collar_v3`: `bolt_ring` with `fin_ring`
  - `raw_stamp_probe`: `b_linear_on` with `b_ring_on`
- No smaller rule was found. With the parts of one attached instance exempt too, 52 pairs
  stay and 39 of them are joins. The depth and the share of the volume do not separate them.
- The cost: the overlap step in Rust goes from 6.0 s to 8.1 s over all files. In Blender it
  goes from 0.05 s to 6.8 s on `solar_concentrator`.

**`I-OVERLAP` on the corpus (2026-12-30).** The rule asks only about two parts that the author attached to the SAME
host, and the parts of one copy are one guest. It gives 11 rows on 9 assets:

| assets | what the overlap is |
|---|---|
| `studded_plate`, `hull_detail_panel`, `raw_stamp_probe` | a fault |
| `scatter_dist_probe` | a probe that puts its layouts on one plate on purpose |
| `hexapod`, `octopod_strider`, `iris_hatch`, `solar_concentrator`, `portal_harbor_crane` | joins that the author made |

So a correct model gets the row more often than a faulty one does. No tier fits a quiet finding: `check --styles` builds no
mesh, and the four showcases that must review clean run the deepest tier of the review.

**What opens it again:** a signal that separates a join from a fault, for example a source line that states the join.

**Corrected on 2026-12-30:** the seeds of `studded_plate` and `hull_detail_panel`, so that no two pieces touch and none
hangs over the edge. `raw_stamp_probe` stays: it tests the stamp spellings, all its stamps share one plate, and its wire golden
is a contract.

---

## AF-107 — `finish array.part` stops the reference on a nested array

**Kind:** crash · found when `solar_concentrator` went to Blender (2026-12-28) · Blender
backend only

**STATUS — OPEN, untriaged.**

```
unit = shape {
  part body = cube(0.1)
  part cap = cube(0.05) |> move((0, 0, 0.075))
}
nest = shape {
  part bank = map(count: 2) of { row: index -> place(ring(count: 3, radius: 1 + row)) of { k: index -> unit() } }
  finish bank.cap with: material(base_colour: (1, 0, 0))
}
```

`apply_finishes` (`render.py`) sorts the pairs `(copy index, object)`. The copy index is the
outer one, so the three copies of a row have the same index, and Python compares two
Blender objects: `TypeError: '<' not supported between instances of 'Object' and 'Object'`.
Rust paints the caps.

**What the asset does instead.** The heliostat finishes its own parts.

**Proposed fix.** Sort on the whole index path of the name.

---

## AF-108 — a region finish on `array.part` painted the other parts too

**Kind:** wrong output, silent, both kernels · (2026-12-28)

**STATUS — FIXED (2026-12-29).** `finish (planar(normal: (0, 0, 1)) on bank.body) with: red`
painted the top of each `cap` too. The finish is one region for each copy on the wire now, with
the owner `bank::0__body`, … The wire does not change its version: a reader of 7.0 paints them.
The review gives ONE verdict for the authored finish: `W-FINISH-EMPTY` fires when no copy has the
face, and not for a copy that has none.

---

## AF-109 — a region finish on a whole array writes a key that the reference omits

**Kind:** IR divergence · found by `ir_equiv` on `solar_concentrator` (2026-12-28) · Rust only

**STATUS — FIXED (2026-12-30, with AF-235):** both wires have the same form.
The finding: with the shapes of AF-107,
`finish (planar(normal: (0, 0, 1)) on bank) with: red`: the target of the Rust wire has
`"family": false`, and the reference writes no such key. With `on bank.body` the two wires are
equal. The mesh and the materials are equal in both forms.

**What the asset does instead.** It names the part.

---

## AF-130 — a face selector that a `fn` returns is refused as a mount

**Kind:** the checker refuses a program that the kernel builds · found while
`planetary_gearbox` was cut to one page (2026-12-28) · BOTH checkers

**STATUS — OPEN, untriaged.** A relative of AF-46 and AF-47: a name for an expression
must not change the result.

```
fn top(s: Solid): Surface = planar(normal: (0, 0, 1)) on s
d = shape {
  part plate = cube((1, 1, 0.1))
  part studs = radial(count: 4, radius: 0.3) on top(plate) of { disc(0.05) |> extrude(0.1) }
}
```

`E-CAP`: "a closed shell (`∂ solid`) has no single chart — select one face to mount on".
`aitna realize` seats the four studs on the plate. With the selector written in place of
`top(plate)`, both checkers accept the program. The message is wrong too: the
author did select one face. `attach stud to:(top(plate) @ center)` is accepted, but
`W-REL-OPAQUE` says that the stud does not ride the plate.

**What it costs.** `planar(normal: (0, 0, 1)) on X` is the most frequent selector, and an
author cannot give it a short name that takes the solid as an argument.

**Proposed fix.** Read the body of a `fn` that is one selector, as each kernel reads a `let`.

---

## AF-131 — a layout on the face of a moving part does not ride that part

**Kind:** two spellings of one seat, with different motion · found with AF-130
(2026-12-28) · BOTH checkers give the advisory; the motion itself was not measured

**STATUS — FIXED with AF-531 (2027-01-02).** The studs ride the wheel, and they did before: the
advisory was false. Both checkers now read the host of a layout (`seat_host_map`).

```
d = shape {
  param turn: angle in 0..tau = 0
  part wheel = cyl(0.5, 0.1)
  part studs = radial(count: 4, radius: 0.3) on (planar(normal: (0, 0, 1)) on wheel) of { disc(0.05) |> extrude(0.1) }
  joint turning = spin wheel to:axis((0, 0, 1)) -> a = turn
}
```

`I-CARRY`: the studs "won't ride with the rig". The author wrote the layout ON the wheel.
The spelling that rides is a bare `radial` and one more statement,
`attach studs to:((planar(normal: (0, 0, 1)) on wheel) @ center)`. The gearbox pays this
line two times.

**Proposed fix.** `on <face of a part>` states membership, as `attach` does.

---

## AF-132 — the reference needs minutes for a flat boolean with many overlaps

**Kind:** cost in the reference, no wrong result seen · found with AF-130 (2026-12-28) ·
Blender backend

**STATUS — OPEN, untriaged.** A gear can be cut as a machine cuts it: a straight rack
tooth rolls along the pitch circle, and the blank loses the union of its positions. The
source is short, and it gives the exact involute, with the undercut of a small gear.

```
fn gear(z: Count): Surface = {
  let r = z / 2
  fn half(x: Scalar): Scalar = pi / 4 + (x - r) * tan(25°)
  let rack: Surface = polygon([(r - 1.25, -half(r - 1.25)), (r + 2, -half(r + 2)),
    (r + 2, half(r + 2)), (r - 1.25, half(r - 1.25))])
  let space: Surface = weld(map(count: 13) of { k: index ->
    let roll = (k - 6) / z
    result rack |> move((0, r * roll, 0)) |> rotz(-roll) })
  result disc(r + 1) ∖ weld(radial(count: z, radius: 0) of { space })
}
d = shape { part g = gear(14) |> extrude(2) }
```

The Rust kernel needs about 0.1 s. Blender did not finish one gear of 14 teeth in 55 s.
`_planar_boolean` makes a slab of each of the 182 overlapping cutters and gives all of them
to the EXACT solver in one call. No golden can hold such an asset, so the gearbox writes
the points of the involute instead.

**Proposed fix.** Do the flat boolean in 2-D in the reference, or fold the weld in steps.

---

## AF-133 — the reference skips a bevel after a flat boolean, and says nothing

**Kind:** wrong geometry in the reference, silent · found by a trial bake of
`planetary_gearbox` (2026-12-28) · Blender backend

**STATUS — FIXED (2026-12-28).** The reference now has the clamp rule of the port, which reads the
outlines of a flat face and not its inner triangles (RESEARCH, "Blender clamps a bevel by the inner
edges of a flat face").

```
d = shape {
  let plan: Surface = disc(0.489) ∪ weld(radial(count: 8, radius: 0.489) of { disc(0.055) })
  part body = plan |> extrude(0.16) |> bevel(0.004)
}
```

The volume in Blender is 0.12617, which is the volume with NO bevel. Rust cuts the bevel
and gives 0.12614. On a gear profile, some corners also get a spike: one sun gear with
a tip radius of 0.119 reached y = -0.309. The probable cause: the flat boolean leaves
very short edges where two outlines cross, and Blender limits the width of ALL the bevels
of an object to its shortest edge. A bevel of a plain disc agrees in both kernels.

**What it costs.** `profile |> extrude(h) |> bevel(r)` is the natural spelling of a machined
part, and no golden can hold it. The gearbox bevels a round blank first and cuts the teeth
after that. This costs 4 lines (`blank`, `cog` and `boss`).

**Proposed fix.** Merge the points of the flat outline that are nearer than a tolerance, or
report the limited width as a build error.

---

## AF-134 — Rust refuses a boolean on the result of a boolean

**Kind:** a part that builds at one size and fails at another · found with AF-133
(2026-12-28) · Rust realizer (native and browser)

**STATUS — FIXED by #81 (2026-12-28), Rust.** An operand that the kernel itself made skips the
crossing test. This program now builds with 17, 23, 25 and 29. The review gives `I-SELF-CROSS`
with a depth below 1e-9. AF-57 and AF-62 had the same message and another cause.

```
d = shape {
  let star: Surface = disc(0.09) ∪ weld(radial(count: 17, radius: 0.1) of { quad(0.05, 0.012) })
  part a = ((disc(0.11) |> extrude(0.2) |> bevel(0.004)) ∩ (star |> extrude(1))) ∖ cyl(0.05, 1)
}
```

"boolean operand a self-intersects". With 11, 13, 15, 19 or 21 in place of 17, Rust builds
it. With 23, 25 or 29 it fails also. In one version of the gearbox, 23 of 25 designs had a
part that failed this way, and Blender built the parts of the default design.
The probable cause: the result of the first boolean goes to float32, two edges then cross by
a rounding error, and the test of the second boolean refuses its operand.

**What it costs.** The checker is silent, and the default design can build while the next
value of a slider does not. An author must test the full domain.

**What the gearbox does instead.** Each gear takes one solid boolean, with the bore cut in
the flat profile. The housing needs two. Its bosses sit 0.006 higher than the flange, and
with that offset all 25 designs build.

**Proposed fix.** Keep the exact points between two booleans of one part, or repair the
operand before the test.

---

## AF-135 — the reference does not weld a mirrored flat region

**Kind:** wrong geometry in the reference, silent · found with AF-133 (2026-12-28) ·
Blender backend

**STATUS — OPEN, untriaged.**

```
d = shape {
  let half: Surface = polygon([(0.1, -0.01, 0), (0.1, 0.03, 0), (0.2, 0.02, 0), (0.2, -0.01, 0)])
  part a = weld(mirror(axis: y) of { half }) |> extrude(0.1)
}
```

The two halves overlap by 0.02. Rust gives one component with the volume 0.0005. Blender
gives two components with the volume 0.0007, so the overlap counts two times. A `∪` with
one more region corrects the union. But a crown of 57 such teeth with a core disc extruded
DOWN in place of up, and with 15, 21 or 40 teeth it did not.

**What it costs.** `mirror` cannot make a tooth from one flank, so the gearbox writes the
points of both flanks (1 line).

---

## AF-136 — the bevel faces belong to `faces from X` in one kernel only

**Kind:** the kernels paint different faces, silent · found by `material_equiv` on
`planetary_gearbox` (2026-12-28) · Rust against the reference

**STATUS — FIXED (2026-12-28).** The faces belong to the operand, the first one wins between two, and
`made: bevel` selects them alone (DECISIONS, "A bevel belongs to its operand"). AF-253 is the open part.

```
let red: Material = material(base_colour: (0.8, 0.02, 0.02))
let blue: Material = material(base_colour: (0.02, 0.1, 0.8))
d = shape {
  let raw: Solid = cyl(0.3, 0.2)
  part body = raw |> bevel(0.02)
  finish body with: red
  finish (faces from raw) with: blue
}
```

Rust leaves the bevels red. Blender paints them blue. The spec does not say which face
set a bevel belongs to.

**What it costs.** With the Rust reading, a bright worn edge on a coated part is one line.
No other selector gives it: `planar` takes each face up to 33° from the normal, and
`cylindrical` takes each face more than 30° from the axis, so each bevel between a top
and a wall is in one of the two sets. The gearbox coats only the top of its housing, and
the sides stay steel for this reason.

**Proposed fix.** Rule that a bevel face comes from no operand, and give it a selector of
its own, for example `faces from bevel` or a named bevel.

---

## AF-137 — a `scale` does not scale the length of `extrude`, `thicken`, `shell`, `offset`, `bevel` or `round`

**Kind:** wrong geometry, silent · found with AF-136 (2026-12-28) · measured in Rust; the
reference gave the same height on the gearbox

**STATUS — FIXED (2026-12-28)** in both kernels, with AF-80, which has the details.

```
d = shape {
  part a = disc(0.2) |> extrude(1) |> scale((1, 1, 0.5))
  part b = cyl(0.2, 1) |> scale((1, 1, 0.5))
}
```

`a` is 1 high and `b` is 0.5 high. A scale in x and y changes both. A UNIFORM scale has the
same defect. Measured in Rust with `scale((0.5, 0.5, 0.5))`:

| program | result | correct |
|---|---|---|
| `disc(0.2) |> extrude(1)` | 1 high | 0.5 |
| `disc(0.2) |> thicken(0.4)` | 0.4 thick | 0.2 |
| `cube(1) |> offset(0.2)` | 0.9 wide | 0.7 |
| `cube(1) |> bevel(0.2)` | volume 0.0477 | 0.1003 |

`shell` and `round` also keep their length. Both realizers push the matrix down to the leaf
and then apply the length in the world. RESEARCH says so for the uniform scale ("a length
that the matrix does not scale"), as a property of the code and not as a rule of the
language.

**Proposed fix.** When the matrix is not an isometry, build the node in its own frame and
apply the matrix to the result. This moves each golden that has such a scale.

---

## AF-138 — a joint to `pivot(p)` turns the part by 90°, and nothing says so

**Kind:** a surprising default, silent · found by the mechanism review of all 25 designs of
`planetary_gearbox` (2026-12-28) · measured in Rust

**STATUS — FIXED (2026-12-29).** The frame law changed (DECISIONS, "The first direction of a swept profile"):
a frame with the normal +Z and no `up:` is the identity, so `a` keeps its axes. `W-SEAT-TURN`, which
reported the turn, has no subject any more and is gone.

```
d = shape {
  param turn: angle = 0
  part a = box((0, -0.05, 0), (1, 0.05, 0.1))
  part b = box((0, -0.05, 0), (1, 0.05, 0.1))
  joint ja = spin a to:pivot((0, 0, 0.2)) -> qa = turn
  joint jb = spin b to:axis((0, 0, 1)) -> qb = turn
}
```

At `turn` = 0, `b` points along +X as the author drew it, and `a` points along -Y.
`frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))` does not turn the part. So the
default `up` of `pivot` is not +Y for a normal of +Z. The cheatsheet calls `pivot` sugar for
`frame(origin:, normal:)` and does not name the turn.

**What it costs.** Each gear was a quarter turn off. With 4 planets of 21 teeth, all the
counts agreed by chance and the default was correct. Other designs had teeth inside teeth.

**Proposed fix.** Let the seat of a default `up` keep +X and +Y for a normal of +Z, or
report the turn.

---

## AF-139 — what the one-page gearbox pays for in lines

**Kind:** missing features and defects, measured on one asset of 60 lines (2026-12-28)

**STATUS — OPEN, untriaged.** The target was 45 lines. These are the causes, by cost.

1. **A bevel on a cut profile is not reliable** (4 lines): AF-133 and AF-134.
2. **A seat on a face takes one statement per part** (2 lines): AF-130 and AF-131.
3. **A computed list of points does not exist** (2 lines): AF-26. The outline of a tooth
   is eight calls of `flank(…)`, because `polygon` takes no list from `map`. With one, the
   flank gets as many points as the author wants, for no more text.
4. **A base coat hides the finishes of a unit** (1 line). `finish all with: steel` in the
   assembly also paints the parts of each `planet`, so the unit cannot keep its bronze.
5. **Edge wear has no field and no selector** (0 lines, but a limit on the look): AF-136,
   and the geometry fields of the composed-appearance plan, step 6.

---

## AF-160 — an edit that shortens the source can hide its own checker error (2026-12-28)

**Kind:** IDE defect · found while a browser test typed a broken design during a build

**STATUS — FIXED (2026-12-28).** `applyDiags` leaves out each marker that lies past the
end of the document, and `ide/test/browser/live-edit.test.mjs` holds the case. What was
wrong: `applyDiags` (`ide/src/main.js`) sent the checker markers
together with the drop markers and the build markers of the LAST build. When the new
source is shorter, an old marker lies past its end. CodeMirror then threw
(`RangeError: Invalid position 93 in document of length 13`), and `recompile` stopped
before it showed the error. The pill said nothing, and the model stayed marked stale.

Repro: open a design that has a build advisory (`B-*`), then replace the whole source
with `rig = shape {`.

---

## AF-152 — CI does not run the texture gate

**Kind:** gap in the gates · found when `texture_equiv --gate` was red on `main` for `sensor_tower`
(2026-12-28)

**STATUS — FIXED (2026-12-29).** `.github/workflows/gates.yml` runs the material, texture and animation
gates, the generated files, the Python gate, the tests of `aitna-core`, and clippy. No job ran any of
them on a pull request before, except single tests of `aitna-core`. Two generators found a difference and exited 0
(`gen_conformance`, `gen_ast`); they exit 1 now.

The gate compared 15 textures in Python with 19 in Rust. The product was right. The Python harvest
compiled an asset without its folder, so an `import` did not resolve and its parts were skipped. The
harvest now passes `base_dir`. No CI job runs this gate, so nobody saw it.

**Proposed fix.** Run `grammar_freeze/texture_equiv.py --gate` in CI, with numpy installed: without it
the gate takes more than 10 minutes.

---

## AF-200 — Rust: a part that reuses an instanced part loses its parts and its finish

**Kind:** Rust compiler, silent · (2026-12-28)

**STATUS — FIXED (2026-12-28).** `StampScope::follow_parts` follows the name of a part. The
members of `q` take the `mid` scope of `p`, so they share its materials.

```
m = shape {
  part a = cube(0.1)
  part b = cube(0.1) |> move((0, 0, 1))
  finish a with: material(base_colour: (1, 0, 0))
}
x = shape {
  part p = m()
  part q = p |> move((1, 0, 0))
}
```

Python gives `q::a` and `q::b`, and `q::a` has the finish of `p::a`. Rust gave one part `q`
with NO geometry, so the copy was not in the model. The checker accepts the program, and
neither kernel wrote a skip row. The same occurred for `part q = p`, for a `let` of the part,
and for `mirror` and `linear` over `p`. `weld(p)` and `group([p, …])` lost the geometry of
`p` too.

**Cause.** `compile.rs::instance_of` followed the name of a `let` and not the name of a
`part`. The environment then held an empty `Group` for `p`; it now holds the geometry when a
value reads the name.

**Proposed fix.** Follow the name of a part in `instance_of` and in `combinator_of`. Two
points need care. Python evaluates a part once, so `p::a` and `q::a` share one `mid`, and
Rust mints a `mid` for each harvest. A part that has a seat can also move before `q` reads
it (`evaluator.py::_invalidate_moved_memos`). No corpus asset has this form.

## AF-240 — a vehicle that leans the wrong way on its road raises nothing

**Kind:** false negative in the review · the user saw it in a render (2026-12-29) · measured
with the Rust CLI

**STATUS — BUILT, WAITS FOR A RULING (2026-12-29).** Local commits 001992e9, aa610f02 and cae2be36
of the racetrack session. Point 2 is the first point of AF-34, met in a real model.

- **The first rule proposed below is not usable.** 69 of 354 programs hold a jointed part that is
  deep at rest in a part outside its chain, and nearly all are true joins (a pin in a bore).
- **Built instead: `W-LEAN`** (a proposed name), at the `animation` tier. It turns the load of a
  `travel` or `slide` about its direction of motion. It fires when the load cuts the surface and
  the angles that fit are one interval of 20° at most, and it states the correction. It finds the
  car below, and it gives no row on the 55 corpus files with a rail.
- **`not_run` names `W-OVERLAP`** with the reason `tier`, when two unrelated parts meet. The IDE
  then says "1 check incomplete" on about 104 of 348 models at the default tier.
- **The small form below has an error:** `thicken(-0.2)` grows the road UP, so it buries the car at
  each lean. Use `thicken(0.2)`; the table was measured with the wrong sign.

The pace car of `speedway.aitna` (branch `feat/racetrack-showcase`, ce873056) had the wrong
sign on its lean joint. Its slope across the wheels was −0.398 in a turn where the road has
+0.404. The review reported no fault. This is the small form:

```
track = shape {
  param pace: ratio in 0..1 = 0
  let bank: angle = 22°
  part road = loft(polyline([(-20, 0, 0), (20, 0, 0)]), polyline([(-20, -10, 10 * tan(bank)), (20, -10, 10 * tan(bank))])) |> thicken(-0.2)
  let line: Path = polyline([(-15, -5, 5 * tan(bank) + 0.02), (15, -5, 5 * tan(bank) + 0.02)])
  part car = box((-2, -0.9, 0), (2, 0.9, 1.2)) |> rotz(-pi / 2) |> rotx(-pi / 2)
  joint run = travel car to:line -> t = pace
  joint lean = hinge car on run to:(axis(segment((0, 0, -1), (0, 0, 1)))) -> roll = bank   # correct: -bank
  animate pace loop period: 6
}
```

| program | `standard` | `animation` | `mechanism` |
|---|---|---|---|
| the program above | nothing | nothing | no fault (`not_run`: `lean` has no domain) |
| the same, `road` a sheet with no `thicken` | nothing | `W-CLASH`, 0.408 | not measured |
| the same bodies, placed with no joint | nothing | not measured | `W-OVERLAP`, 0.25 |

There are three causes.

1. The `standard` tier does not look for an overlap, and its `not_run` list is empty. So a
   report with no finding reads as "no part goes through another part".
2. `W-CLASH` subtracts the depth at rest, so a part that is as deep at rest as in motion is
   clean. No other rule reports the depth at rest of this part.
3. No rule states contact. A car above its road, or with two wheels in the air, has no overlap
   to report.

**Proposed fix.**

- Report the depth at rest of a jointed part against a part that is not in its joint chain.
- Name `W-OVERLAP` in `not_run` when a tier does not run it.
- Let the author state the contact, and derive the lean from it. `travel` takes a `Path`, and a
  path gives a tangent only. If it takes a path ON a surface, the surface gives the normal, and
  the angle of the lean is not written. This needs a design; it belongs with the rails on a
  surface in the organic-form queue of TODO.md. A static rule for a wrong contact follows from
  that statement and not before it, because a jump or a slide is legal.

## AF-241 — an unknown name gives no hint in Rust, and no checker names the library

**Kind:** weak error message · found while the user proposed the library hint (2026-12-29)

**STATUS — OPEN.** Queued for after 0.2.0.

```
part p = smothmin(cube(1), cube(2), k: 0.1)   # Rust: E-NAME unknown operator or function 'smothmin'
part p = clevis_hinge(1)                      # the file imports the module of that name as `hw`; same message
part p = helix(radius: 0.1)                   # a future library function; same message
```

Python has `_did_you_mean` in `checker.py`: a table of aliases, then the nearest built-in head within two edits.
Rust has no such function, and the CLI and the IDE run Rust. So the readers who need the hint do
not get it.

**Proposed fix.** One rule in both checkers, tried in this order. The message names the first match.

1. The alias table (`subtract` → `difference`).
2. A member of a module that the file imports: "`clevis_hinge` is in `hw`; write `hw.clevis_hinge`".
3. An export of the standard library: "`helix` is in the standard library", with the complete
   `import` line and the call.
4. The nearest name within two edits, over the built-in heads, the names in scope and the exports
   of 2 and 3.

**The names of the library** come from an index: module, export, sort, and other words for the same
thing (`coil`, `spring`, `screw` → `helix`). A build step makes the index from the library source,
and a test fails when the index is stale. The checker thus reads one table and no library file.
The index can also feed the completion list of the IDE and a table in the cheatsheet.

**It needs** the import root that DECISIONS ratified (S6: a standard library under a root that the
language owns). Today `import` takes a path beside the asset, so no message can give a line that
works from any file. Steps 1, 2 and 4 need no library and can land first.

---

## AF-201 — Python: a part that is read above its statement is evaluated twice

**Kind:** Python evaluator, material slots only · (2026-12-28)

**STATUS — FIXED (2026-12-28).** `_eval_assembly_graph` uses the value that a statement above
read already. Found with AF-200. Write `part q = p` ABOVE `part p = m()`. Python evaluates
`p` for `q`, and `_eval_assembly_graph` evaluates it again for its own statement. So `p::a`
and `q::a` get two `mid`s, and one when `p` is above. Rust shares in both orders. The colours
are the same.

**Proposed fix.** `_eval_assembly_graph` uses the cached value of a part. It changes
`evaluator.py`, so each golden index needs `--seed-cache`.

---

## AF-202 — a port two instances deep has two names on the wire

**Kind:** kernel divergence · (2026-12-28)

**STATUS — FIXED (2026-12-28).** Rust writes `::` at each level, as Python does and as a joint
id does. Found with AF-200. `m` has `anchor foot`, `n` has `part inner = m()`, and `x`
has `part p = n()`. Python writes the anchor node `p::inner::foot`, and Rust writes
`p::inner__foot`. No corpus asset has the form.

---

## AF-220 — Rust: a moved Frame or Axis does not move

**Kind:** kernel divergence, silent · found by `generative_laws` (2026-12-28)

**STATUS — FIXED (2026-12-28), Rust.** `apply_mat` poses the two sorts with the laws of
opsem §3.2.1.

```
x = shape {
  part p = cube(0.1) |> align(pivot((0.3, 0, 0)) |> move((0, 0, 1)))
}
```

Python put the cube at z = 1. Rust put it at z = 0, with no message. The same occurred for
each transform, for each source of a Frame (`pivot`, `S @ (u, v)`, `solid @ center`,
`path @ t`), for an `axis(…)`, and in each consumer: `align`, `move`, `rotate`, `attach`
and a joint. `apply_mat` had arms for geometry and for a `FrameSet`, and it returned any
other value as it was. No corpus asset pipes a transform into a Frame or an Axis.

---

## AF-221 — a transform of a Point, a plane, an edge selection or a list

**Kind:** the checkers accept what no kernel builds · found with AF-220 (2026-12-28)

**STATUS — the Point is FIXED (2026-12-29); the rest is OPEN, and loud.**

`let v: Point = (0.3, 0, 0) |> move((0, 0, 1))` did not move the point in Rust, with no
message. A bare vector does not say if it is a position or a direction, so a transform of it
has no one meaning. Both checkers refuse it now (`E-SORT`) and name the arithmetic, `v + d`.
A value whose sort the checker does not know gets the same text from both evaluators: a
closure binder, and `point(x, y, z)`, which the checkers read as a Frame.

| the moved value | state |
|---|---|
| `halfspace(plane(normal: (0, 0, 1)) \|> move((0, 0, 1)))` | an error in both kernels; write `halfspace(…) \|> move(d)` |
| `sweep(…) along (edges(cube(1), normal: (0, 0, 1)) \|> move((0, 0, 1)))` | an error in both kernels |
| `group([a, b] \|> move(d))` | Python builds it; an error in Rust |

**Proposed fix.** Build the three, or refuse them in both checkers with the spelling that
works.

---

## AF-222 — Python: `S @ A @ B` was read as `S @ (A @ B)`

**Kind:** the two parsers build different trees · found by `generative` (seeds 429, 701,
931, 1466; 2026-12-28)

**STATUS — FIXED (2026-12-29), Python.** The grammar says `at_expr ::= unary ('@' at_coord)*`,
and Rust follows it. `parse_at_coord` read the next `@` as part of the coordinate, so
`S @ (a..b, c..d) @ (u, v)` gave no Frame, and `align` skipped the part. With parentheses the
program was right. No corpus file chains two `@`, so `same_source_equiv` did not see it.

---

## AF-223 — Python: `section` of a bored solid fills the hole

**Kind:** wrong geometry in the reference, silent · found when `section` was built in Rust
and measured in both kernels (2026-12-28)

**STATUS — OPEN, Python.** Rust is right.

```
x = shape {
  part p = section(cube(1) ∖ cyl(0.2, 2), plane(normal: (0, 0, 1), at: (0, 0, 0.3)))
}
```

The cut face has the area 1 − 0.125 = 0.875. Rust gives 0.875 and Blender gives 1.125:
`realize._section` calls `edgenet_fill` on the two rims, which makes one face for each rim.
So the face of the hole lies on top of the outer face.

**Proposed fix.** Fill the rims as one region with a hole (`triangle_fill`), or cut the
solid with a half space and keep the faces on the plane, as `realize.rs::section_mesh` does.

---

## AF-224 — `∅` was in the cheatsheet and in no kernel

**Kind:** the checkers accept what no kernel builds · found by `generative` (2026-12-28)

**STATUS — FIXED (2026-12-28), both kernels.** `∅` evaluates to the empty group. A boolean
with `∅` follows its laws: `x ∪ ∅ = x`, `x ∖ ∅ = x`, `x ∩ ∅ = ∅`, `∅ ∖ x = ∅`. Before, a
boolean with an empty group gave `x` for `x ∩ ∅`, and Python gave nothing for `∅ ∪ x`.

Three divergences with the same origin are fixed too. `circle(r) |> fill()` stayed a curve
in Python. A boolean on the copies of a layout (`ring(…) of { … } ∩ x`) did not map over
the copies in Rust (op-sem §3.5). A closure binder with the name of a shape was read as an
instance of that shape in Rust.

---

## AF-225 — a part of a path, `path @ a..b`, is built by no kernel

**Kind:** a documented construct that no kernel builds · found by `generative` (2026-12-28)

**STATUS — FIXED (2026-12-31), both kernels.** A part of a path is a Path with exact pieces
(op-sem §3.7.1, "A part of a path"), and a part of a part composes, also for an edge of a solid.
The laws of `generative_laws` hold for each kind of path, an ellipse and an `elbow` included.

```
x = shape {
  part p = sweep(disc(0.05)) along (segment((0, 0, 0), (1, 0, 0)) @ 0.2..0.7)
}
```

The cheatsheet says `path @ 0.2..0.6 → sub-Path`, and both checkers accept it. Both kernels
refuse it with the same message. Before 2026-12-29, Python returned the WHOLE path with no
message, and a joint in Rust got the z axis. The laws for a repair: `x @ 0..1 = x`, and
`(p @ a..b) @ t = p @ (a + (b − a)·t)`.

---

## AF-238 — Python: `∂ p @ a..b` was read as `∂ (p @ a..b)`

**Kind:** kernel divergence in the parser · found by the piece laws of `generative_laws`
(2026-12-29)

**STATUS — FIXED (2026-12-29), Python.** GRAMMAR_SPEC §9.9 says that `∂ p @ t` is `(∂ p) @ t`,
and Rust reads it so. Python gave the `@` to the operand of `∂`. No kernel built a part of an
edge before, so no result showed the difference.

---

## AF-226 — Python: the bounds of a sweep along an edge set raise AttributeError

**Kind:** a crash message in place of a result · found by `generative` (2026-12-28)

**STATUS — FIXED (2026-12-28), Python.** `chain`, `@ center` and `fracture` read the bounds
of their solid. For `sweep(…) along edges(s)` the reader took `rail.pts`, which an edge set
does not have, so the author saw `'Edges' object has no attribute 'pts'`. The bounds are
now unknown (`None`), as in Rust.

---

## AF-227 — a word with no realizer was in the cheatsheet: `superfrustum`

**Kind:** the checkers accept what no kernel builds · found when the coverage list of the
generator was derived from `vocab.py` (2026-12-28)

**STATUS — FIXED (2026-12-29).** A use is `E-UNBUILT` in both checkers, and the message names
`cone`, `loft` and `hull`. A binding of the name is `E-BIND`. The cheatsheet does not list it.
DEFERRED holds what it is. No committed asset uses it.

---

## AF-228 — a patch of a surface and a selected face are accepted as geometry, and no kernel builds them

**Kind:** the checkers accept what no kernel builds; in Python it is SILENT · found by the
piece laws of `generative_laws` (2026-12-28) · the smooth-loft plan, "a region of a surface
as a part", is the owner

**STATUS — OPEN, pinned in `generative_laws.KNOWN`.**

```
x = shape {
  part p = (quad(1, 1) @ (0..0.5, 0..0.5)) |> extrude(0.1)
  part q = planar(normal: (0, 0, 1)) on cube(1)
}
```

Both checkers accept both parts, because the value is a `Surface`. Python makes no object and
says nothing. Rust refuses the part, and the export names it. So the law "the full range
changes nothing" is false for `quad(1, 1) @ (0..1, 0..1) |> extrude(h)`.

A trap in the spelling: without the parentheses, `S @ (a..b, c..d) |> extrude(h)` pipes the
TUPLE, and the message is "extrude needs a Surface or a Path, got Vec".

---

## AF-229 — the axis of a travel joint on a moved segment differs in the last bit

**Kind:** kernel divergence, 1 ULP · found by `generative` (seeds 1455, 1577; 2026-12-28)

**STATUS — OPEN, pinned in `generative_baseline.json`.** For
`travel p to:(segment((0, 0, 0), (0.87 * 1, 0, 0.44)) |> move((-0.07, -0.15, -0.16)))`
Python gives the tangent 0.8923663639513962 and Rust gives 0.8923663639513963.

---

## AF-230 — an instance as a value in a list is built by Python only

**Kind:** kernel divergence, an error in Rust · found with the jointed `chain` (2026-12-29)

**STATUS — OPEN, Rust.** Both checkers accept each line, and Python builds it. Rust refuses it
with a message that names the way that works.

```
link = shape { part bar = cube(0.1) }
x = shape {
  part a = group([link(), cube(0.1)])
  part b = weld(link())
  part c = hull([link(), cube(0.2)])
  part d = map([link(), link()]) of { l -> l |> move((1, 0, 0)) }
}
```

`scatter(…) on s of { link() }` is the same gap, and with `by: port` the reference builds each copy
at its origin and gives no message. The generative lane pins it (2026-12-31).

An instance as an argument of a `fn` is the same gap. The pipe written in the block builds in
both kernels.

```
fn put(i: index, thing: Shape): Shape = thing |> rotz(i * tau / 6)
part legs = map(count: 6) of { i: index -> put(i, link()) }      # Rust refuses
part legs = map(count: 6) of { i: index -> link() |> rotz(i * tau / 6) }
```

`part l = link()` and then `weld(l)` or `group([l, …])` builds in both kernels. For `group`
and `map` Python also writes its own `Rig` record into the geometry of the wire, which no
reader uses.

**Proposed fix.** `Env::eval_call` compiles the shape and gives the `Group` of its parts.
Remove the `Rig` record from the wire in the same change.

---

## AF-231 — a layout over a list of an instance and plain geometry lost the geometry

**Kind:** a lost part in the reference, silent · found with AF-230 (2026-12-29)

**STATUS — FIXED (2026-12-29), refused in both checkers (RULED).** For
`ring(count: 4, radius: 1) of [link(), cube(0.1)]`, where `link` is a shape, Python built the two
copies of `link` and dropped the two cubes, and Rust refused the part. The mixed list is `E-SORT`
now, and the message names the way that works: put the plain geometry in a shape of its own. No
committed file has the form. DEFERRED holds the question that a build needs answered.

---

## AF-232 — a pipe on a layout of a shape was refused by Rust, and `chain` lost its finishes in Python

**Kind:** the checkers accept what a kernel does not build; and a silent loss · (2026-12-29)

**STATUS — FIXED (2026-12-29).**

- `(ring(…) of { m() }) |> move(d)` gave "unsupported head 'm'" in Rust, for each layout and
  for `chain`. The layout now carries its pipes ([`compile.rs::CombinatorRef`], `pose`).
- A `chain` could not be the body of a layout, and a layout could not be the body of a
  `chain`. `chain` is now one more head of `harvest_comb_level`.
- `_call_chain` in Python dropped each `finish` of the links, so a chain rendered as clay.
- A `mirror` without a binder over a nested layout gave the two sides different materials in
  Rust.

---

## AF-233 — `plane(size: 2)` was a plane of size 1, with no message

**Kind:** an ignored argument, both kernels · found with `square(size:)` (2026-12-29)

**STATUS — FIXED (2026-12-29).** `square` and `plane` had no parameter name. Now both take
`size`, as `cube` does. `square(size: 1)` was refused, and has the IR of `quad(1)`.

---

## AF-234 — a painted face of an instance loses its paint when the instance moves

**Kind:** wrong appearance, both kernels; only the review speaks · found by
`generative_mesh_laws` (2026-12-29)

**STATUS — FIXED (2026-12-29), both kernels.**

```
unit = shape {
  part p = box((-0.3, -0.4, -0.5), (0.6, 0.4, 0.5))
  finish (planar(normal: (1, 0, 0)) on p) with: material(base_colour: (1, 0, 0))
}
x = shape { part q = unit() |> move((1, 0, 0)) }
```

`unit` alone has a red face. `x` has none: the export returns 0, and `aitna review` says
`W-FINISH-EMPTY`. The same occurs for a turn, a scale, `mirror` and `ring`. The plane of the
region (`planarplane`) goes to the wire in the frame of the sub-shape, and the geometry goes in
the frame of the assembly. The face keeps its paint only when the pose keeps its plane, as
`normal: (0, 0, 1)` does under `rotz`. A cylinder wall has the reverse: after a turn the caps
get the paint too. A direct part does not have the defect, because its region is evaluated on
the posed solid.

**Fix.** Each pose of an instance poses its finish regions, in `_pose_rig` and in
`compile.rs::harvest_copy`, and each vector moves by its own law (`_pose_finish_region`): the
plane of a flat face, the axis of a wall, the normal of a family, the rail of a tube, the
footprint of a decal. Three more cases had the same cause:

- An attached instance in Rust kept its plane in the old frame. Python posed that one.
- An attached array posed its parts per copy and not its regions, in both kernels.
- The axis of a wall did not turn with an attached part, in both kernels.

One committed asset changes: `gauge_pod`.

---

## AF-235 — a region finish on a whole array reads another region in each kernel

**Kind:** kernel divergence · found with AF-108 (2026-12-29)

**STATUS — FIXED (2026-12-30):** the user ruled that the direction is that of each copy. `planar` names the
outermost face of each part of each copy, in both kernels (DECISIONS, "The direction of a face selector on
copies is that of each copy"; IR 9.0). The finding: AF-109 is the same finish, seen on the wire. For
`bank = linear(count: 3, offset: (1, 0, 0)) of { unit() }` and
`finish (planar(normal: (0, 0, 1)) on bank) with: red`, Python charts the bounds of the whole
array and paints the ONE highest plane. Rust has no geometry behind the name `bank` in a finish,
so it paints each face that looks up. No committed asset has the form.

**Proposed fix.** Decide the meaning first: a selector on an array names a family, one face for
each part, or it is an error that asks for `bank.<part>`.

---

## AF-236 — `weld` of nested arrays is refused, and the message does not name the way round

**Kind:** authoring friction, both kernels agree · found while a six-leg asset was written
(2026-12-29)

**STATUS — OPEN.** Both forms are `E-SORT`, "weld ∪-folds solids or coplanar planar surfaces, not
Group":

```
weld(place(ring(count: 3, radius: 1)) of { grid(rows: 2, cols: 2, gap: (0.1, 0.1)) of { cube(0.2) } })
weld(group([grid(rows: 2, cols: 2, gap: (0.1, 0.1)) of { cube(0.2) }, cube(0.3)]))
```

`weld` of the inner array in the block builds: `weld(place(…) of { weld(grid(…) of { … }) })`.

**Proposed fix.** `weld` is associative, so let it fold a group of groups of solids. Or name
the way round in the message.

---

## AF-153 — `strut(box, 0.1)` ignored the thickness

**Kind:** silent wrong output, both kernels · found by the generated test of AF-98 (2026-12-28)

**STATUS — FIXED (2026-12-28), ruled by Alex: "strut uses the thickness".** `strut(box, t)` and
`strut(cyl, t)` are a profile and a thickness, and `thickness: t` is legal too. Another profile is
`E-ARG`. A `connect(…) with` something that is no `strut` is `E-ARG` too; it built the default member.
The leg struts of `cargo_crane` go from 0.08 to 0.10.

A call as the profile, `strut(cyl(r, t))`, is `E-ARG` too (ruled the same day): it used `t` and dropped
`r`. The same holds for a name of such a call.

---

## AF-210 — `linear(…) along path` built a straight row, and an unknown `dist:` built the default

**Kind:** silent wrong model · found while the symmetry plan was measured again (2026-12-29) ·
both checkers, both kernels

**STATUS — FIXED** on `fix/silent-layout-words`, on top of the signature table of AF-98.

| Spelling | What it did | Now |
|---|---|---|
| `linear(count: 5) of { cube(0.02) } along seam`, and `along (seam @ 0..1) of { … }` | Python: a straight row on X, and the path had no effect. Rust: the export stopped | `E-ARG`, and the message shows `map` with `align((path @ t))` |
| `linear(count: 5) along seam of { cube(0.02) }` | Python: a part with no geometry | the same `E-ARG` |
| `panel(dist: hex)`, `scatter(dist: banana)`, `fracture(dist: 3)` | the default distribution | `E-ARG`, with the legal words |
| `scatter(yaw: banana)`, `linear(facing: banana)` | the default | `E-ARG`, with the legal words |

`vocab.WORD_ARGS` holds the words, and `gen_signatures.py` writes the Rust twin. A "word" case
tries an undefined word on every named argument of every head, in both languages.

**The parser defect** behind the third spelling is fixed too. The operand of a clause has no
clause and no `@` of its own (GRAMMAR_SPEC, `operand`). The reference parser read the operand of
`along`, `from`, `with` and `of` with `parse_app`, so it gave the `of { … }` to `seam`. It now
uses `parse_postfix`, as for `on`. No corpus file changes its tree. Three probes in
`same_source_equiv` hold it.

---

## AF-211 — twelve named arguments accept a name that nothing defines

**Kind:** silent argument · found with AF-210 (2026-12-29) · both checkers

**STATUS — OPEN.** The "word" cases of AF-210 found them, and `UNSEEN` in
`grammar_freeze/gen_signatures.py` lists them. None takes a word from a fixed set.

- **`by: zzword`** on `grid`, `linear`, `ring`, `radial`, `map`, `place`, `scatter`. With a body,
  the build says that the copy has no such port. A bare `ring(…, by: zzword)` has no body, and the
  argument does nothing.
- `fuse(a, b, fillet: zzword)` is FIXED (2026-12-31): the checkers read `fuse` as `weld`, as both
  builds do. Before, they gave two fused solids the sort of a flat shape.
- **`texture(…, colours: zzword)`**: the checker is silent, and the build stops.
- **`double_sided(front: zzword)`**: both are silent. The names are the author's, so this one may
  be correct.

**Proposed fix.** Resolve each value as an expression. For `by:`, look for the port in the ports
of the stamped shape, and refuse `by:` on a layout with no body.

---

## AF-120 — the GLB holds one mesh for each copy of a stamped unit

**Kind:** size of the export, no message · found while `iris_hatch` was rebuilt
(2026-12-28) · Rust exporter (native and browser)

**STATUS — OPEN, untriaged.**

```
arm = shape {
  param turn: angle in 0..1 = 0
  part foot_plate = cube(0.1)
  part lever = cube(0.05) |> move((0, 0, 0.2))
  joint j = hinge lever to:(axis(segment((0, 0, 0), (0, 0, 0.2)))) -> a = turn
}
top = shape {
  param drive: ratio in 0..1 = 0
  part arms = place(ring(count: 3, radius: 0.3)) of { arm(turn: drive) }
}
```

`aitna export glb` writes six meshes for the two parts of `arm`, one per copy. The
exporter bakes the place of each copy into its vertices, so the buffers differ and no
later step can share them. glTF lets three nodes share one mesh. The cheatsheet calls the
result of `place` an `InstancedMesh`. In `iris_hatch`, the seven blades without the cap
are one shape of 0.33 MB, written seven times.

**Proposed fix.** Keep the mesh of a stamped part in the axes of its unit, put the stamp
into the node, and let equal parts share one `meshes` entry.

---

## AF-237 — the area in a material golden is not stable, and no gate compares it

**Kind:** a gate that does not report a change of the reference · found by a full
`material_equiv.py --bake-goldens` (2026-12-29, Blender 5.2.2)

**STATUS — OPEN.** `fix/bake-check` (62ba8d11) adds an area check after 0.2.0.

The full bake wrote 64 files. `compare_part` reports a change in two of them, and that change
is AF-234. The 61 other asset files differ in fields that `compare_part` does not read, and
most of them differ in digit 8 or 9 of an area. Three differ by more:

| Asset | Part | Committed area | New area |
|---|---|---|---|
| `weld_probe` | `cut` | 1.94859 | 1.43090 |
| `tower_crane` | `base_static` | 46.9472 | 34.2272 |
| `conveyor_curved` | `cleat_7` | 0.0 | 0.01455 |

`portal_harbor_crane` holds the same areas, in the older fields `areas` and not `total_area`.

- **The code did not cause the difference.** With one Blender, the code of 67ab42c9 and the
  code of AF-234 give the same dump for `tower_crane`, `conveyor_curved` and
  `portal_harbor_crane`.
- **`weld_probe` gives another value on each bake**: 3 runs of 67ab42c9 gave 3 dumps. So one
  bake cannot say which area is right.
- **The index names two versions of Blender**, 5.2.0 and 5.2.2, and not which asset has which.

These goldens stay as they were. Repair: find why the reference is not deterministic on
`weld_probe`, then bake all assets with one Blender, then compare the area.

---

## AF-122 — an `attach` of an array with no copies is an `E-DROP`

**Kind:** false report · found with AF-120 (2026-12-28) · measured in Rust

**STATUS — OPEN, untriaged.**

```
top = shape {
  param n: count in 0..3 = 0
  part base = cube(1)
  part arms = place(ring(count: n, radius: 0.2)) of { arm() }     # `arm` of AF-120
  attach arms to:((planar(normal: (0, 0, 1)) on base) @ center)
}
```

With `n` at 0 the review says "part 'attach@12' dropped at eval — attach must name an
already-declared part". `arms` is declared, and it is empty on purpose. A count of 0 is
the only spelling for an optional rigged unit.

The kernels also disagree on the empty array itself, without an `attach`. For a count of 0
the reference writes an empty PART `arms`, and Rust writes an INSTANCE record `arms`
(`ir_equiv`: `$.instances[len]` 1 and 2, `$.parts[len]` 7 and 6, in a shape with two units).

**What the hatch does instead.** The motor is always an instance. Its param `present` empties
the groups inside it, as the tools of the harbor crane do.

**Proposed fix.** One record for an empty array in both kernels. An attach of it does
nothing.

---

## AF-123 — the first frame in the IDE waits for 41 to 65 compiles of the animation

**Kind:** speed · found with AF-120 (2026-12-28) · IDE and Rust

**STATUS — OPEN, untriaged.** A param that is animated and that drives a joint costs one
compile of the WHOLE asset for each of its samples. The IDE runs `session_tracks` with 24
samples and then the GLB clip with 24 keys, both before the first frame
(`pipeline-timings.mjs browser`, `calls.evaluate`). A material that reads the same param
adds 24 more compiles. Measured on one machine:

| asset | compiles | first frame |
|---|---|---|
| `portal_harbor_crane` | 49 | 6.95 s |
| `iris_hatch` | 42 | 4.4 s |
| an early `iris_hatch` whose lamps read `aperture` too | 66 | 6.7 s |
| `iris_hatch` without its `animate` line | 1 | 0.9 s |

**Why the shortcut does not apply.** `compile::joint_rests` serves all the keys with one
compile when `dof_reach::dof_only` accepts the param. It refuses the hatch twice. The
param is an ARGUMENT of an instance (each blade is a stamped unit with its own joint),
and its pose laws are `fn`s, because AF-64 moves the sizes of a law that reads them
directly. An asset that stamps a rigged unit, as the cheatsheet asks, cannot take the
shortcut. The only spelling that can is one hand-written part and joint per blade.

**Proposed fix.** Draw the rest pose first, and bake the tracks and the clip after it.
Then let `dof_only` follow a param through an instance argument into the DOF expression
of the unit, and through the body of a pure `fn`.

---

## AF-124 — each source reference scans the source text from its start

**Kind:** speed · found with AF-123 (2026-12-28) · Rust

**STATUS — OPEN, untriaged.** `compile.rs::source_ref_value` calls `byte_to_linecol`
twice for each part, joint and finish of each copy, and that function counts the lines
from byte 0. In a profile of one compile of `iris_hatch` (`valgrind --tool=callgrind`),
`source_ref_value` is 30 % of `compile_static_in`. The cost is the number of records times
the size of the file, so a comment makes each compile slower. AF-123 multiplies it.

**Proposed fix.** One table of line starts per source, and a binary search.

---

## AF-125 — `W-ZFIGHT` takes 0.1 s for each pair of parts in one plane

**Kind:** speed · found with AF-120 (2026-12-28) · Rust review

**STATUS — OPEN, untriaged.** The eight blades of `iris_hatch` are flat plates in one
plane that never touch. The standard review takes 3.7 s, and 0.4 s without the blades. A
debugger stops in `exact2d::coincident_region` each time. The 28 pairs therefore cost
about 0.12 s each, and sixteen blades have 120 pairs. The bounding boxes of two blades
overlap, so a box test does not reject the pair.

**Proposed fix.** Reject a pair with a float distance test of the two outlines before the
exact sections.

---

## AF-126 — a `move` on a stamped rigged unit fails with "unsupported head"

**Kind:** misleading message, and a gap between the checker and the compiler · found with
AF-120 (2026-12-28) · measured in Rust

**STATUS — OPEN, untriaged.**

```
top = shape {
  part base = cube(1)
  part arms = place(ring(count: 2, radius: 0.2)) of { arm() } |> move((0, 0, 1))   # `arm` of AF-120
}
```

Both checkers accept it. The compile stops with `unsupported head 'arm'`, which does not
name the `move`. The offset belongs in the `at:` of the ring.

**Proposed fix.** Pose the copies, or refuse the pipe in the checkers and name the `at:`.

---

## AF-127 — an optional operand cannot have a finish of its own

**Kind:** missing spelling · found with AF-120 (2026-12-28) · measured in Rust

**STATUS — OPEN, untriaged.**

```
top = shape {
  param capped: index in <0, 1> = 0
  let body: Solid = cube(0.2)
  let cap: Solid = weld(map(count: capped) of { k: index -> cube(0.1) |> move((0, 0, 0.12)) })
  part unit = body ∪ cap
  finish (faces from cap) with: material(base_colour: (1, 0, 0))
}
```

With `capped` at 0 the finish gives `W-FINISH-EMPTY`. The operand is empty because the
author said so. The hatch welds its optional cap to an operand that is always there, and
paints that one.

**Proposed fix.** No advisory when the operand itself denotes the empty solid.

---

## AF-128 — `I-SEAM` reads the bounding box of a ring as a full face

**Kind:** false positive · found with AF-120 (2026-12-28) · both kernels state the rule on
boxes; measured in Rust

**STATUS — OPEN, untriaged.**

```
top = shape {
  part collar = annulus(0.30, 0.34) |> extrude(0.01) |> move((0, 0, 0.03))
  part housing = annulus(0.60, 0.70) |> extrude(0.01)
}
```

"part 'collar' sits 0.0200 apart from 'housing' with aligned, overlapping faces". The two
rings have no point above each other: the collar lies inside the hole. A machine of
layers round one axis meets this for each pair of static rings. The first draft of the
hatch had 94 of these reports.

**Proposed fix.** Test the overlap on the outlines of the two faces, not on the boxes.

---

## AF-129 — `pipeline-timings.mjs browser` skips a program with an import

**Kind:** gap in a tool · found with AF-123 (2026-12-28) · IDE tools

**STATUS — FIXED (2026-12-29), with AF-115.** The crane, the hatch and the sensor tower are the heaviest
programs, and the browser report leaves all of them out ("skipped"). `inline-imports.mjs`
makes one file of a program and its imports, and the report could open that file.

---

## AF-180 — three points on one straight edge make a solid that no boolean accepts

**Kind:** Rust realizer, loud · found by the random settings of `iris_hatch`
(2026-12-28) · Rust (native and browser)

**STATUS — OPEN, untriaged.**

```
t = shape {
  part a = cube(0.02) ∪ (polygon([(0.1781187647900675, -0.06143060165152293),
    (0.29354162937168454, -0.12359822834591748), (0.3704902057594292, -0.16504331280884718),
    (0.05814857753743244, -0.013098526219469997)]) |> extrude(0.01) |> move((-0.86, 0, -0.05)))
}
```

`aitna realize` stops with `boolean operand b self-intersects`. The polygon is simple. Its
first three points lie on one line up to the rounding of `sin` and `cos`: the author
computed them as points along a straight edge. The extrude alone builds, so the author sees
the error only when a boolean reads the solid, and at some sizes only. In `iris_hatch`, 22 of 200
random settings failed this way. With seven decimals in place of seventeen, it builds.

**What the hatch does instead.** Its blade edge has no point inside the straight run.

**Proposed fix.** Drop a contour point that is collinear with its neighbours within the
float32 step, as `csg::drop_noise_vertices` does for the 2-D boolean.

---

## AF-181 — an anchor two instances deep has another name in Rust

**Kind:** IR divergence · found by `ir_equiv` on `iris_hatch` (2026-12-28) · Rust only

**STATUS — OPEN, untriaged.**

```
import "clevis_hinge" as ch
unit = shape {
  part base = cube(0.2)
  part knuckle = ch.clevis()
  attach knuckle to:((planar(normal: (0, 0, 1)) on base) @ center) by:knuckle.foot
}
top = shape { part drive = unit() }
```

The reference names the anchor `drive::knuckle::pin_ax`, and Rust names it
`drive::knuckle__pin_ax`. The `mount` of the joint has the same difference. The poses are
equal. The hatch keeps its library units one level deep.

**Proposed fix.** Join the levels with `::` in the anchor ids of a harvested instance.

---

## AF-182 — each copy of a stamped unit gets the finish slots of all the copies

**Kind:** size, and a kernel divergence · found by `material_equiv` on `iris_hatch`
(2026-12-28) · both kernels

**STATUS — OPEN, untriaged.** A unit with `finish leaf with: a` and `finish (faces from knob)
with: b`, stamped three times, gives each `leaf` four material slots: `a`, and one `b` per
copy. Eight blades with three such finishes have 25 slots each. The provenance key is the
source position of the operand, which all the copies share.

The kernels disagree when the operand is not the same in all the copies. In an early
`iris_hatch`, blade 0 had a cap inside the operand `crest`, and the others had not. The
reference still gave 25 slots to each blade. Rust gave 18 to blade 0 and 24 to the others.
The painted faces were the same. The hatch now keeps the cap out of a painted operand.

**Proposed fix.** Match a `faces from` finish of a unit against the parts of its own copy
only.

---

## AF-183 — a name for a stamped unit changes which finishes share a material

**Kind:** a name changes the result · found by `test_naming_law` on `iris_hatch`
(2026-12-28) · Python reference only; Rust holds the law

**STATUS — OPEN, untriaged.**

```
let grey: Material = material(base_colour: (0.1, 0.1, 0.1))
unit = shape { part body = cube(0.1)  part cap = cube(0.05) |> move((0, 0, 0.1))
  finish body with: grey }
top = shape {
  part units = place(ring(count: 2, radius: 0.5)) of { unit() }
  finish units.cap with: material(base_colour: (1, 0, 0))
}
```

With `let v = unit()` and `of { v }`, the reference evaluates the unit once in place of once
per copy. The finishes of the copies then share one material, and each `material.mid` after
them has a lower number (`$.finishes[45].material.mid`: `m45` became `m43` in the hatch).
Two spellings of one program give a GLB with other material slots.

**What the hatch does instead.** Its two beacons are two parts, not a stamp.

**Proposed fix.** Key the mint of a `mid` by the copy, or evaluate the closure of a uniform
stamp once.

---

## AF-190 — a clock that also feeds a material compiles each key a second time

**Kind:** compile time · found by the browser timing of `solar_concentrator` after the merge of
#77 (2026-12-28) · Rust and browser

**STATUS — FIXED by #83 (2026-12-28)**, with AF-101. The text below describes the state before
#83.

`drive` turns the mirrors, and the glow of the receiver reads it
(`emission_strength: 3.4 - 2.2 * shade_at(drive)`). Since #77 such a coupled channel is a
`material` channel too. `anim::bake_material_clip` then compiles the whole shape at each key,
and it does not read the phases that the tracks already compiled (`ClipCtx::phase_memo`).

Measured in the browser, `node ide/tools/pipeline-timings.mjs browser`, one machine:

| The glow | First frame | `evaluate` |
|---|---|---|
| a constant `3.4` | 3.7 s | 2.9 s |
| reads `drive` | 5.7 s | 4.7 s |

The GLB does not carry the result: glTF core has no material animation (`W-ANIM-MATERIAL`).

**What the asset does instead.** Nothing. A glow that follows the light is the purpose of the
clock, so the asset keeps it and pays 2 s.

**Proposed fix.** Read the materials of a key from the same memo as its joints. The material
pass can also wait until after the first frame.

---

## AF-191 — no gate reads the baked atlas of most assets with a solid pattern

**Kind:** gap in a gate · found when `solar_concentrator` moved from plain textures to solid
patterns (2026-12-28)

**STATUS — OPEN; the first step is DONE (2026-12-29).** `texture_equiv` prints the number of texture
trees whose atlas it does not grade, and names each asset with no graded texture: 78 trees in 15 assets,
and 13 of these have none. The gate that compares the atlas is not built. A solid pattern bakes into an atlas (`aitna_core::atlas`), and
`aitna textures` lists no row for it. So `texture_equiv` grades nothing of such an asset and
prints no message. `solar_concentrator` went from 151 graded textures to 0, and its GLB
holds four atlas images.

Two gates cover parts of the path:

- `texture_equiv` grades the solid kernels and the trees at sample points (`solid_cases`). It
  reads no unwrap and no atlas.
- `test_render_parity.py` compares a render of the GLB with the Blender render, but only for a
  fixed slice of assets.

Of 311 files in `aitna/eval/programs` and `aitna/gallery`, 37 have a texture and 10 of those
have no row at all. Four of the 10 are not in the slice: `solar_concentrator`,
`portal_harbor_crane`, `night_runner` and `rusted_oil_drum`. A file with both kinds of texture
is not in this count.

**What a gate would compare.** For each atlas image of the exported GLB, take points on the
triangles that use it:

1. Read the texel at the UV of the point, bilinear, as a viewer does.
2. Evaluate the texture tree at the position of the point in the pattern space of the part, with
   `sample_tree3`, the Python reference that `texture_equiv` has.
3. Compare the two colours. Take no point near a chart border or a hard edge of the pattern,
   where the texel size decides the answer.

This finds a wrong unwrap, a wrong frame and two charts that share texels. The point
cases cannot find them. The gate needs no Blender. **First step, cheap:** print the number
of solid slots that `texture_equiv` leaves out, so that a loss of coverage is visible.

---

## AF-192 — the IDE viewport ignores `ease:`, so its motion differs from the export

**Kind:** IDE defect · found while the embeddable viewer was built (2026-12-29) · browser

**STATUS — OPEN, untriaged.** `tick` in `ide/src/main.js` calls `sweepValue(st.meta, st.phase)`
and passes no `ease`, although `pose.mjs::sweepValue` accepts a function for it. The clip of the
GLB has the curve (`anim.rs`), so the same model moves in two ways.

Repro: open `iris_hatch` (`animate aperture pingpong period: 4 ease: sine.inOut`) in the IDE.
The blades move at a constant speed and turn round abruptly. In the exported GLB, and in
`<aitna-view>`, they start and stop softly. `sensor_tower` and `solar_concentrator` also have an
`ease:`.

The IR cannot supply the curve today. Its channel record holds the NAME of the head only: for
`ease: clamp(remap(sine.inOut, -0.1, 1.1), 0, 1)` the wire says `"ease": "clamp"`.

**Proposed fix.** `channel_tracks` samples the domain of the driver evenly. Let it also return the
evaluated curve of each channel at even phases, and let the IDE interpolate that list as the
`ease` of `sweepValue`. This changes the tracks envelope and adds to the wasm. `phaseOfValue`
then needs the inverse of the curve, so that a channel still starts at its rest pose.

---

## AF-242 — a patch of a face passes the checker, and the Rust realizer refuses to thicken it

**Kind:** Rust realizer, checker is silent · found in the minimal examples of the README (2026-12-29)

**STATUS — OPEN, untriaged.** The screen of a console is a patch of the console top with a
thickness, so I wrote it like that:

```
s = shape {
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  part pad = (top @ (0.2..0.8, 0.2..0.8)) |> thicken(0.02)
}
```

Both checkers accept the file with no diagnostic. The export fails:
`part failed: pad: "unsupported: Geo::SubSurf"`. The message names a type of the kernel, not
the text of the author. `attach` of a cube to one point of the patch gives the same form, but
the author must compute the size of the cube.

**Proposed fix:** realize a patch of a planar face as a sheet. Until then, a checker error that
names `surf @ (a..b, c..d)` and gives the `attach` form.

---

## AF-243 — the cheatsheet calls the `at:` of a `ring` an axis, and it is a point

**Kind:** docs, wrong · found in the minimal examples of the README (2026-12-29)

**STATUS — OPEN, untriaged.** The `radial` row of the combinator table says: "for a ring in any
other plane use `place(ring(count:6, radius:2, at:(0,0,1)))`, whose `at:` IS the axis". The `grid`
row below it calls the same `at:` a POINT. The kernel agrees with the `grid` row.
`place(ring(count: 4, radius: 1, at: (0, -1, 0))) of { cube(0.1) }` makes a level ring about the
point `(0, -1, 0)`, not a vertical ring about the Y axis. I followed the `radial` row for the
cabins of a Ferris wheel, and the cabins lay flat beside the wheel. `AF-10` caused the wrong
row.

A vertical ring of parts that must stay upright has no short form. `radial … |> rotx(pi / 2)`
turns the parts too, so I computed the places with `cos` and `sin` of the index.

**Proposed fix:** correct the `radial` row. Then consider an `axis:` for `ring`, whose frames
turn the layout and not the parts.

---

## AF-171 — `.front` and `.back` swap when a `double_sided` sheet turns

**Kind:** silent wrong output, both kernels · found in eval round r53, `festival_banner` (2026-12-28)

**STATUS — FIXED (2026-12-28).** Both kernels now read the side from the sheet of the slab (op-sem
§3.4). The text below is the state before the fix.

```
x = shape {
  part p = quad(1, 1) |> double_sided(front: a, back: b) |> thicken(0.1) |> rotx(pi/2)
  finish p.front with: material(base_colour: (1, 0, 0))
  finish p.back with: material(base_colour: (0, 1, 0))
}
```

`rotx(pi/2)` turns the front from `+Z` to `-Y`. The red paint is on the `+Y` side. `_polys_side` in
`aitna/bpy/render.py` and `select::side` in Rust take the side whose WORLD normal is positive on the
thin axis. `rotx(1)`, `rotx(1.7)` and `roty(-pi/2)` give the swap too. The banner has the wrong
colour toward the street, and the check, the build and the review are silent.

**Proposed fix.** The one of AF-81: `thicken` records the side of each face, and `.front` reads it.

## AF-172 — `fill` refuses every closed curve that an author draws

**Kind:** the checker refuses what the reference builds · found in r53 by two of two authors (2026-12-28)

**STATUS — FIXED in both checkers and in both builds (2026-12-29).** The text below is the state before the fix. `path |> fill` also gave no mesh.

`fill(catmull([a, …, a]))`, `fill(polyline([a, …, a]))` and `fill(∂ (disc(0.5)))` are `E-CAP` ("needs
Closed+Planar"). `circle` and `rect` pass, and for those `disc` and `quad` are shorter. The Blender
backend builds a good solid from the refused `catmull`. The third form was the example in the
cheatsheet.

**Proposed fix.** Give a path with equal first and last points, all in one plane, the marks `Closed`
and `Planar`, as `extrude` and `sweep` treat it already.

## AF-173 — a closed `catmull` has a corner at its first point

**Kind:** wrong shape, silent · found in r53 on `pebble_tray` and `kidney_side_table` (2026-12-28)

**STATUS — FIXED (RATIFIED by Alex 2026-12-29).** The law is in op-sem §3.7.1, "The control points of
a `catmull`", and the reason is in DECISIONS. The text below is the state before the fix.

`pathmath.catmull_rom` doubled the end points, also when the first and the last point were equal. So
"one smooth closed curve" had a visible corner: 63° in `catmull_elbow_probe`, 67° in
`conveyor_curved`.

## AF-174 — the GLB does not say that an `animate … once` plays one time

**Kind:** lost statement in the export · found in r53 on `escape_pod_hatch` (2026-12-28)

**STATUS — FIXED (2026-12-28).** The rule is in `spec/aitna_asset_ir.md`, "Baked
animation". Since 2026-12-29, `aitna/bpy/export.py` and the material channels follow it too.
The text below is the state before the fix.

All channels went into one clip with the name `loop`, and nothing in the file said that some were `once`. A player that repeats clips closes the hatch in one frame every 4 s.
glTF has no such flag. **Proposed fix.** Put `once` channels in their own clip, and write the mode in
the `extras` of the animation.

## AF-175 — a tapered prism has no faces that an author can use

**Kind:** missing construct · found in r53 on `clad_reactor_pod` (2026-12-28)

**STATUS — OPEN, untriaged.** The brief asks for an armour plate on each side of a tapered seven-sided
body. `prism` has no taper, and `faces(…)` of a `loft` is `E-CAP`. The author computed
eight corners by hand and used `hull`: 60 lines for one idea.

## AF-176 — a probe of a stamped body left records of copies that do not exist

**Kind:** wrong instance records, Python only · found with `deep_sea_observatory` of r53 (2026-12-28)

**STATUS — FIXED (2026-12-28).** `linear(count: 2) on (spherical on s @ …) of { inner }` evaluates the
body one time to see if it is a mark (`_maybe_distributed_mark`). When `inner` holds an array, that
probe recorded its copies as `b::0`, `b::1` and so on, beside the true `p::0__b::0`. The IDE reads
these records. Rust was right. The probe now runs in `instance_records.suspended`.

## AF-177 — a mount on a closed tube does not use the frames of the tube

**Kind:** wrong placement, silent, both kernels · found with AF-173 (2026-12-29)

**STATUS — FIXED, both kernels (2026-12-29).** The law is in op-sem §3.7.1, "The frames along a rail". The
chart has the closed branch of the realizer, and the tests grade it against the exact surface. The text
below is the state before the fix. One of 24 pads of `inner_track_ring` moves 14 mm, and five of 16 pods
of `orbital_ring` move 1 mm to 5 mm.

The realizer turns the section along a closed rail with
`_section_frames(pts, closed)`: the tangent at the seam reads both neighbours, and the twist that a
loop out of one plane collects is spread along the rail. The chart of the same tube
(`chart._section_frames`, `chart.rs::section_frames`) knows no closed rail. MEASURED, chart against
realizer: on a circle or a flat loop, only the frame at the seam is wrong, by 4° to 6°. On a tilted
loop of five points, the error grows along the rail to 23°. A round tube hides most of it. On a
square section, a stud leaves the face.

## AF-178 — two ring assets do not show what their text says

**Kind:** wrong assets, silent · found with AF-177 (2026-12-29)

**STATUS — FIXED in both files (2026-12-29); the proposed rule is OPEN.** The
text below is the state before the fix. Both files were valid, and no review rule fired.
- `orbital_ring`: 16 pods "around the ring" stand in one clump on 1/16 of it. `spread: (pod_pitch, 0)`
  was a pitch for each axis in r14. When a charted `linear` got one axis (`b7fd150`), it became the RANGE
  from `pod_pitch` to 0. That commit missed this file. Fix: remove `spread:`, since a bare `linear` fills
  the ring.
- `inner_track_ring`: the pads "on the inward-facing wall" are on the outside. Its text says that `v = 0.5`
  is the inner equator, but op-sem §3.8 says that `v = 0` is. Fix: `at: (0.5, 0)` on the whole wall.

**The rule (AF-499, 2026-12-31).** `spread: (a, 0)` on a row is `E-ARG`, and the message gives `spread: a`.

## AF-179 — a chain of `smoothmin` loses volume at each step

**Kind:** shape error, silent, both kernels · found in r53 on `ergonomic_saw_grip` (2026-12-29)

**STATUS — FIXED (2026-12-29).** A chain of `smoothmin` is one function now, and the kernels extract its surface
once (DECISIONS, "A tree of soft operators is one function"). Before that, each `smoothmin` meshed its result on a
voxel of `0.18 k`, and the next one sampled that mesh again. MEASURED against the field formula of the kernels on a 1 mm grid, with
the volume of the faceted operands (`k: 0.012`, solids of 9 mm to 30 mm):

| blends | formula | Rust | Blender |
|---|---|---|---|
| 1 | 73.9 cm³ | -1.0 % | -1.3 % |
| 5 | 228.8 cm³ | -1.5 % | -2.5 % |
| 9 | 303.1 cm³ | -2.2 % | -3.8 % |

The kernels also differed from each other, by 2.3 % after 12 blends. They take the same steps now.
`sdf.rs::a_long_chain_keeps_its_volume` holds it.

---

## AF-193 — a moved `segment` in a `loft` has another wire form in Rust

**Kind:** wire parity · found with the wing of `night_runner` (2026-12-29) · both kernels

**STATUS — FIXED (2026-12-29).** Rust moves the two ends, and `segment_fields_probe` holds the forms. Before: The geometry is the same, and only the form in the IR differs. For
a transformed `segment` as a section of `loft([…])`, Python writes the moved `Path`, and Rust
writes an `Xf` round the segment. `ir_equiv` reports it as a structural FAIL.

```
m = shape {
  part a = loft([segment((0, 0, 0), (0, 0, 1)), segment((0, 0, 0), (0, 0, 1)) |> move((1, 0, 0)),
    segment((0, 0, 0), (0, 0, 1)) |> move((2, 1, 0))])
}
```

`$.parts[0].geo.sections[1].$` is `Path` in Python and `Xf` in Rust.

**What the asset does instead.** `polyline([a, b])` in place of `segment(a, b)`. Both kernels
then write the same bytes, and the GLB does not change.

**Proposed fix.** Rust folds the transform into a `segment`, as it does for a `polyline`.

---



---

## AF-252 — a `Frame` of a swept tube is not orthogonal, so it shears the part it poses

**Kind:** wrong geometry, small and silent · the value layer, both kernels · found with AF-137
(2026-12-28)

**STATUS — FIXED for the swept tube (2026-12-28).** The tube chart keeps `n̂`, makes `û` orthogonal to it
and takes `v̂ = n̂ × û`. `orbital_ring`, `inner_track_ring` and `sweep_tube_probe` moved, and one wire golden.
A LOFT chart keeps its two coordinate directions, which are not orthogonal on purpose (ruled), so
`banked_racetrack` and `console` keep their lean, and `keeps_lengths` keeps its limit.

```
t = shape {
  let h: Surface = tubular on (sweep(disc(0.2)) along circle(1))
  part p = quad(0.05, 0.05) |> extrude(0.1) |> align(h @ (0.25, 0.5))
}
```

The three axes of the frame are unit vectors, but `v̂·n̂` is 0.0654 and `û·n̂` is 0.0043. A frame of a
sphere, of a cylinder or of a plane is exact. 0.0654 is `π/48`, half a step of the 48 steps of a
circle: `v̂` is the chord of a facet, and `n̂` is the normal at its start. `align` then shears the part
by 3.7°, so a box on a tube is not a box. In the corpus, `orbital_ring` (`pods`) and
`inner_track_ring` (`guide_pads`) lean by 0.0654, `banked_racetrack` (`lights`) by 0.0436 and
`console` (`indicator_row`) by 0.0161.

The realizers allow for it: `keeps_lengths` does not read a lean below 0.1 as a scale.

**Proposed fix.** Keep `n̂` and make the two tangents orthogonal to it, where the chart mints the
frame. The matrices of the wire and the goldens of these four assets then move. The limit `LEAN` of
`keeps_lengths` falls to a rounding error.

---

## AF-253 — "the chamfers around this face" has no short spelling

**Kind:** gap in the language · found by a cold author in eval round r51 (2026-12-28)

**STATUS — OPEN, untriaged.**

`faces(p, made: bevel)` selects every chamfer of a part, and `normal:` keeps those within 33° of a
direction. A chamfer of the top face is at 45° from `(0, 0, 1)`, so no single `normal:` selects the
chamfers of one face. `anodized_valve_block` uses 16 `finish` lines: one for each side, each corner and
each 30° of the mouth of the bore.

**Proposed fix.** Let `faces(p, made: bevel)` take the face or the edges that the op cut, for example
`made: bevel` with `on: top` or `of: ∂ top`. A bevel strip already knows its two flanks. The spelling
needs a ruling and an eval round. A smaller step is a `within:` angle on `normal:`.

---

## AF-212 — `edge @ lo..hi` did not work in either kernel

**Kind:** Rust refused it, Blender ignored it without a word · found with the CLI (2026-12-28)

**STATUS — FIXED (2026-12-28).** Rust stopped with "`@` on this value is outside the flat-chart slice".
Blender dropped the range and cut the whole edge. Both now cut the part, with a plain stop at an end
inside the edge (op-sem §5). `bevel_cuts.rs` and `test_geo.py::test_bevel_cuts` hold the same cases.

A range on another path (`sweep(…) along (rail @ 0.2..0.7)`) is now an error in both. Blender ignored it.

## AF-213 — `corner:` and `taper:` of a bevel were accepted and ignored

**Kind:** a silent ignore · found with the CLI (2026-12-28)

**STATUS — FIXED (2026-12-28).** `corner:` and `taper:` are `E-ARG` on `bevel` and `round` (DECISIONS, "Nothing is
ignored").

---

## AF-214 — `∂ (planar(…) on s)` takes the facets of a bore that face the same way

**Kind:** a wrong selection in both kernels, silent · found with 200 random partial edges (2026-12-28)

**STATUS — FIXED (2026-12-28).** `∂` of a `planar` selector takes the ONE face that the chart of the selector
names: the outermost plane along the normal, in the own frame of the solid.

```
t = shape {
  let b: Solid = cube((0.68, 0.4, 0.7)) ∖ cyl(0.1, 3)
  part p = b |> bevel((∂ (planar(normal: (0, 0, 1)) on b)) ∩ (∂ (planar(normal: (0, -1, 0)) on b)), radius: 0.057)
}
```

The chamfer is 0.0018 wide and not 0.057. `planar(normal: (0, -1, 0))` names one flat face, but `∂` of
it reads every facet within 15° of that normal, and the wall of the bore has some. The selector then
holds short edges of the rim of the bore, and the clamp follows the shortest one.

**Proposed fix.** Let `∂` of a `planar` selector take the ONE face that the chart of the selector names,
as `finish` does (`planarplane`).

## AF-215 — Blender ends a round on an inner edge of a triangulated flat face

**Kind:** the kernels differ, small · the reference is wrong · found with AF-214 (2026-12-28)

**STATUS — OPEN, untriaged.**

`(cube((0.35, 0.47, 0.7)) ∖ (cube((0.1, 0.1, 3)) |> rotz(pi / 4))) |> bevel(SEL, radius: 0.034, segments: 4)`
on the top front edge. A boolean returns the top as triangles, and one inner edge meets the end of the
bevel. Blender slides the arc along that inner edge, so its end leaves the plane of the side face. Rust ends the
arc in that plane. `_bevel_limit` found the same cause for the width (AF-133).

Measured on random cuts of a complete edge of a box with a square hole. The kernels differed on nine, and
eight of them have an exact area. Rust has that area to 1e-7 in all eight. Blender is 1.0e-4 to 8.1e-4 too
small. The ninth cut is wider than the wall to the hole (AF-216).

**Proposed fix.** Give Blender a flat face with no inner edge at the ends of the cut.

## AF-216 — a cut that is wider than the wall to a hole folds the face

**Kind:** wrong geometry in both kernels · found with AF-215 (2026-12-28)

**STATUS — OPEN, but no longer silent (2026-12-28).** The review of both kernels gives `W-CUT-WIDE`, with the
largest width that fits. The cut itself did not change.

`(cube((0.34, 0.44, 0.34)) ∖ (cube((0.1, 0.1, 3)) |> rotz(pi / 4))) |> round(SEL, radius: 0.114)` on a bottom
edge. The hole starts 0.099 from the edge, so the new edge of the bottom face crosses it. The clamp reads each
outline alone, and an edge of one outline does not get shorter here, so nothing limits the width. The two
kernels then differ by 0.9 % in area. `bevel.rs` finds the crossing (`boundary_is_simple`) and keeps the old
triangles.

**Proposed fix.** Limit the width by the distance between two outlines of one face, or cut the hole wall.

## AF-218 — `bevel(group([e1, e2]), radius: r)` passed the checker and did not build

**Kind:** capability gap, an error with no remedy · found by two of four authors in eval round r54 (2026-12-28)

**STATUS — FIXED (2026-12-28).** Op-sem §5 permits `Path | Group(Path)` as the selector, and the checker takes it.
Both evaluators took only one `Edges` value, and tried to read the group as a number. Two tests of the fix found
two more defects: ranges of one edge that overlap or touch gave no cut, and two close ranges gave different
solids in the two kernels. `bevel_cuts.rs` and `test_geo.py::test_bevel_cuts` hold the volumes.

A plain chamfer has the defect too. `(cube((0.62, 0.5, 0.42)) ∖ cyl(0.15, 0.63)) |> bevel(0.018)` has 24 corner points
on its faces, and Blender puts 8 of them up to 0.0025 from the exact place. The exact volume of
`made_faces_probe::block` is 0.35019976. The port has 0.35019977 and Blender 0.35025652. `mesh_equiv.py` names the two
parts, and `bevel_cuts.rs` holds the exact values.

---

## AF-219 — a second selective cut at the same corner did nothing, silent

**Kind:** silent no-op in both kernels · found with AF-218 (2026-12-28)

**STATUS — FIXED (2026-12-28): it speaks.** In `post |> bevel(e, radius: 0.05) |> round(f, radius: 0.03)`, with `e`
and `f` two edges of `post` that meet at a corner, the first cut makes `f` shorter. The second cut looks for the
whole `f`, does not find it, and cuts nothing. The review of both kernels now gives `W-CUT-MISS` with the count of
the edges. No corpus asset has it. An edge that follows its solid through an earlier cut is a feature that nobody
asked for yet.

---

## AF-217 — a turn after a selective bevel removed the bevel, or moved it to another edge

**Kind:** wrong geometry in both kernels, silent · found with AF-214 (2026-12-28)

**STATUS — FIXED (2026-12-28).**

`post |> bevel(e, radius: 0.06) |> rotz(0.7)` had no bevel at all, and after `rotx(pi / 2)` another edge had
it. Both kernels found the selected edge on the TURNED solid, and compared its faces with the normal that the
author wrote for the solid before the turn. The same occurred for `edges(s, direction: …)`. The filter now
goes through the pose with the solid. No corpus asset changed: each one only moves after such a bevel.
`edge_selectors.rs` and `test_geo.py::test_edge_selectors` hold the volume that each cut removes.

---

## AF-250 — a rounded rim bulged at each corner whose third edge stays sharp (Rust only)

**Kind:** wrong geometry, small and silent · found with AF-218 (2026-12-28)

**STATUS — FIXED (2026-12-28).** In `s |> round(∂ top, radius: r)` two rounded edges meet at a corner, and the
vertical edge stays sharp. The two arcs must meet in a mitre, so the profile at the corner is an arc stretched by
`1 / sin(θ/2)`. The port put a circular arc there. A box of 1 × 0.2 × 0.2 with r 0.05 had a volume of 0.0387648, and
the exact value is 0.0386475, which Blender has. The port now takes the arc of each edge and moves each point along
the edge to the plane of the corner (`bevel.rs::mitre_point`). `bevel_cuts.rs` holds the exact volume of a box, a
wedge and a prism. 14 corpus assets move, 12 of them by less than 2e-5 of their size.

The corner where ALL the edges are round now has the count and almost the places of the facets of Blender
(`bevel.rs::emit_blocks`, TECH_DEBT). Ten pins of `mesh_equiv.py` went.

---

## AF-251 — Blender rounds an edge that is not at 90° with a curve that is not an arc

**Kind:** wrong geometry in the reference, small and silent · found with AF-250 (2026-12-28)

**STATUS — OPEN, untriaged.** `extrude(polygon([(0, 0), (1, 0), (0.2, 0.5)]), 0.3)` with its three vertical edges
rounded by 0.04 has angles of 68°, 32° and 80°. The arc that is tangent to both faces 0.04 from the edge, in 4 steps,
gives a volume of 0.0746740. The port has that value. Blender has 0.0747249. `bmesh.ops.bevel` stretches a quarter
circle into the angle, so its curve is a piece of an ellipse. The spec says "an exact arc", so the port is right.

**Proposed fix.** Give `bmesh.ops.bevel` a custom profile for each angle, or move the new vertices of each strip onto
the arc after the cut. Say in the cheatsheet that `radius:` is the distance along each face: it is the radius of
the arc at 90° only.

---

## AF-239 — `smoothmin` tests its first operand only

**Kind:** checker hole, both checkers · found with the laws of the field algebra (2026-12-29)

**STATUS — FIXED (2026-12-29).** Each solid is a legal operand on both sides, and a flat shape or a path is `E-SORT` on
both sides. The laws SWAP of `generative_laws.py` hold it. Before that,
`smoothmin(sphere(1), sphere(1) |> scale((1, 1, 2)), k: 0.2)` passed, and the same two solids in the other
order were `E-CAP`. `smoothmin(sphere(1), quad(1, 1), k: 0.2)` passed too, and a flat shape has no inside.

---

## AF-246 — `mesh(s)` and `field(s)` passed the checkers, and no kernel builds them

**Kind:** accepted and not built, loud · found with the laws of the field algebra (2026-12-29)

**STATUS — FIXED: `mesh` and `field` (2026-12-29), `bounds` (2026-12-31).** `mesh(s)` is `E-UNBUILT`, as
`superfrustum` is, and a `let mesh = …` stays legal. `field(s)` is retired (`E-NAME`): it added a tag, and
each solid has what the tag said. `bounds(g)` had the same defect, and
both kernels build it now (DECISIONS, \"`bounds(s)` is exact or an error\").

---

## AF-247 — an animated size passed the checker when the argument had a name

**Kind:** checker hole, both checkers · found with the laws of the field algebra (2026-12-29)

**STATUS — FIXED (2026-12-29).** `cube(g)` with an animated `g` was `E-ANIM`, and `cube(size: g)` passed.
The export then warned and wrote one fixed size. The rule read the positional arguments of a list of heads
and four labels. It now comes from `vocab.SIGNATURES`: each argument of a head goes into the mesh, unless the
head is in `vocab.KEEPS_THE_MESH`. So `bevel(g)`, `offset(g)` and `weld(…, fillet: g)` are refused too. No
committed asset changed. `signature_cases.json` has a case for each place that takes a number.

**What it still does not see:** a value that goes through a shape of the file, `wheel(radius: g)`, and a
rail, `sweep(p) along segment((0, 0, 0), (0, 0, g))`.

---

## AF-241 — an unknown name gives no hint in Rust, and no checker names the library

**Kind:** weak error message · found while the user proposed the library hint (2026-12-29)

**STATUS — all four steps are BUILT in both checkers (2026-12-29).** The library has an import root
(`import std "M"`, op-sem §4.1) and no module yet, so step 3 gives a hint with the first module. No
index is stored: a checker reads the exports from the sources when a name is unknown. Other words for
an export (`coil` for `helix`) are not built; they need the first entries. The rule is `vocab.name_hint`, and its Rust twin is
`signatures.rs::name_hint`. `tests/name_hints.json` holds both to one text. The text below is the state
before the fix.

- **The old table of Python was wrong.** For `subtract` it named `difference`, and `difference(a, b)` is
  an `E-NAME` too. (Since the ruling of 2026-12-29 the call form is legal, and the infix word is not, so
  `union`, `difference` and `intersect` need no hint.) A boolean now shows its call form and its sign, with the
  operands of the author: "write `difference(body, hole)` or `body ∖ hole`". Each replacement is tested: the checker accepts it.
- **A wrong hint is worse than none.** Two names that are equally near give no hint. Nor does a word
  whose first letter differs (`ground`, `round`), a short word with a wrong letter (`tube`, `cube`), a
  name that differs in a digit, a name that another shape declares, or an import that did not load.
- **One doubtful hint is left:** `liner` gives `linear`. It lacks one letter, as `spere` lacks one of
  `sphere`, and no general rule parts the two.

```
part p = smothmin(cube(1), cube(2), k: 0.1)   # Rust: E-NAME unknown operator or function 'smothmin'
part p = clevis_hinge(1)                      # the file imports the module of that name as `hw`; same message
part p = helix(radius: 0.1)                   # a future library function; same message
```

Python has `_did_you_mean` in `checker.py`: a table of aliases, then the nearest built-in head within two edits.
Rust has no such function, and the CLI and the IDE run Rust. So the readers who need the hint do
not get it.

**Proposed fix.** One rule in both checkers, tried in this order. The message names the first match.

1. The alias table (`subtract` → `difference`).
2. A member of a module that the file imports: "`clevis_hinge` is in `hw`; write `hw.clevis_hinge`".
3. An export of the standard library: "`helix` is in the standard library", with the complete
   `import` line and the call.
4. The nearest name within two edits, over the built-in heads, the names in scope and the exports
   of 2 and 3.

**The names of the library** come from an index: module, export, sort, and other words for the same
thing (`coil`, `spring`, `screw` → `helix`). A build step makes the index from the library source,
and a test fails when the index is stale. The checker thus reads one table and no library file.
The index can also feed the completion list of the IDE and a table in the cheatsheet.

**It needs** the import root that DECISIONS ratified (S6: a standard library under a root that the
language owns). Today `import` takes a path beside the asset, so no message can give a line that
works from any file. Steps 1, 2 and 4 need no library and can land first.

---

## AF-254 — `W-CLASH` reports a pin in its eye when a size moves both

**Kind:** a false warning, mechanism tier · found with `octopod_strider` (2026-12-29) · measured in Rust only

**STATUS — OPEN.** The asset has a true hole in the eye now, so it is silent.

```aitna
# A pin in a solid eye, as a ram has. `size` moves the pin and the eye by the same amount.
ram = shape {
  param size: distance in 1..2 = 1
  param swing: angle in 0..1 = 0.2
  part link = group([cube((0.1, 0.1, 0.1)), cyl(0.05, 0.4) |> move((size, 0, 0))])
  part rod = cyl(0.09, 0.1)
  joint turn = hinge link to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a = swing
  joint push = slide rod on turn to:(segment((0, 0, 0), (1, 0, 0))) -> s = size
}
```

It gives `W-CLASH` for `link` and `rod`, 0.05 deep, at `size≈1.62`. But the pin has the same depth in
the eye at each `size` and each `swing`. A build with `size = 1.62` as the default gives nothing.

**Why.** Each pose of the sweep has its own model, with the parts at its `size`. For a pair that only a
size moves, the baseline is the new parts at the joint values of the REVIEW (`review/clash.rs`, "A size
moves the meshes too"). The pin is then at 1.62 and the rod still at 1, so the baseline has no overlap.
The rule is correct for a stroke that stretches a hose, and it cannot tell the two cases apart.

**Proposal.** Take the smaller of two results: the depth over that baseline, and the depth over the rest
depth of the model of the review. An overlap that is as deep at rest is not made by the motion.

**Work-around.** Drill the eye: `annulus(r_hole, r_eye) |> extrude(l)`.

---

## AF-255 — the mechanism golden of one asset takes 47 min to bake, and the bake stops it at 15 min

**Kind:** a tool limit, reference only · found with `octopod_strider` (2026-12-29)

**STATUS — FIXED in the tool (2026-12-29).** The mechanism tier has a limit of 2 h for each asset. A
stopped asset keeps its golden, the bake exits 1, and the next `--changed` bakes it again. A full bake of
the corpus on loaded cores had also stopped `hexapod`, `solar_concentrator` and `portal_harbor_crane`.
The slow review itself is not faster.

`geo_review_equiv.py --tier mechanism --bake-goldens` stops an asset that gives no record for 900 s
(`_ASSET_STALL`), and then writes a golden with an error in it. `octopod_strider` took 2814 s on 4 loaded
cores. Rust takes 23 s for the same review. A full bake of the corpus thus gives a wrong golden for this
asset, and prints one line about it.

**Why.** `stature` changes the shape of most of the 162 parts, so the sweep of `W-CLASH` builds them again
for each size. In a sample of 40 s from the later part of the run, `realize` below `_clash_solids` took
92 %. To key the built parts by their geometry alone, and not by name and geometry, did not help: 2722 s.

**Proposal.** Give a limit for each tier, or let the worker report each model of the sweep as progress. A
stopped asset must not write a golden.

**Work-around.** Set `_ASSET_STALL` to 9000 for that run.

## AF-292 — a texture that a `fn` returns became a number in arithmetic (FIXED 2026-12-29)

**Kind:** a wrong refusal, both checkers · found with the brushed steel material

```
fn h(p: Scalar): Texture = pattern(wave, pitch: p)
let s: Texture = 0.5 * h(0.1)
let m = material(roughness: smoothstep(s, 0.3, 0.7))   # E-SORT: must be a texture
```

**Why.** `ann_type` read the result sort `Texture` as unknown (`Any`), and arithmetic with an unknown
operand gave `Scalar`. The next check read that guess as a fact. The evaluators were correct.

**The repair.** A declared `Texture` stays a Texture, with the facet `TexOpen`: the annotation does not
say if it is a scalar field or a colour, so a product of it is accepted. An unknown operand gives an
unknown result, for each sort. The FUNCTION law of `generative_laws.py` holds it: a value from a `fn` is
the value, with a result sort and with none.

**What it costs.** An operand with no known sort no longer makes a `Scalar`, so an error that only that
guess found is now found by the evaluator.

## AF-293 — a `wave` of `pitch: p` repeats at 0.987 p

**Kind:** a wrong length in each kernel · found with the brushed steel material (2026-12-29)

**STATUS — FIXED (2026-12-30):** the user ruled that a wave repeats at exactly its `pitch:`. The factor is
in `texbake::pitch_scale` and `texfield.pitch_scale`, for `wave` only, and `scale:` keeps its meaning.

The cheatsheet says that `pitch: 0.006` gives a brush line every 6 mm. The period is `p·π²/10`: 5.92 mm.
`pitch: 0.0007` gives 0.691 mm. A `noise` has cells of exactly `p`, so a wave and a noise of one pitch do
not share a period.

**Why.** `WAVE_CYCLES = 10/π²` (`texbake.rs`) is the band frequency of Blender's Wave node. It is correct
for `scale:`, which counts repeats of the node. A `pitch:` is a length, and the factor stays in it.

**Proposal.** Put the factor in the conversion from `pitch:` to `scale`, for `wave` only, so that a period
is `p`. Do it one time, with the other changes of the texture output of 0.3.

## AF-294 — a fine texture falls to a coarse raster with no message

**Kind:** a silent loss · found with the brushed steel material (2026-12-29)

**STATUS — OPEN.** A warning is built on the local branch `feat/finished-materials`; its code name waits.

A roughness of two waves, of 0.7 mm and 0.39117 mm, on a plate of 0.4 m: the default export holds 1.3 %
of the texels that the pattern asks for, and prints nothing. The lines are gone or alias into false wide
stripes. `texture_bake.atlases[].density_held` of the `--json` review holds the number.

**Why.** The raster of a slot stops at 1024 px and covers each part with that material. One wave of one
pitch goes in a 1-D strip and is exact; a sum of waves does not.

**Proposal.** Warn when a raster holds too few texels for one repeat of a pattern, with the name of the
material and `--texel-size`. The output does not change.

# The first environment: `speedway` (2026-12-29)

AF-260 to AF-282 come from `aitna/environments/speedway.aitna`, a whole racetrack in one file. The
times are of one 4-core cloud machine, with a release build of the Rust CLI. The branch
changes no kernel.

Four questions had a good answer, and the asset uses it:

- **A bank that changes along a closed path.** `loft` of two closed rails makes one closed
  sheet. Each rail is a `catmull` through computed points. A `catmull` is linear in its
  points, so rails with the same knots lie exactly on one surface, and neighbour strips share
  their edge. Measured on the GLB at laps of 800, 1600 and 4000 m: no gap, no overlap, no
  triangle that faces down.
- **A real spacing in metres, with direction.** A `fn` that returns a `Frame`, and
  `item |> align(station(…))` in a `map`.
- **A gap.** The strips of the road take a `gap` argument, and the finish line fills it.
- **Presence per copy.** `mod(k * prime, seats)` gives each person a seat of their own, so
  the count of people is the share of full seats and no copy is empty.

## AF-260 — a computed list of points cannot reach `catmull`

**Kind:** language gap · Rust and Python

**STATUS — OPEN, untriaged.** A second witness for AF-26 and for the plan
`2026-08-16-value-returning-map.md`.

```
t = shape {
  part x = sweep(disc(0.1)) along (catmull(map(count: 48) of { i: index -> (cos(i * tau / 48), sin(i * tau / 48), 0) }))
}
```

`E-ARG`: "catmull takes a single LIST of points". The speedway writes `at(0, …)` to
`at(64, …)` in its source, and no parameter can change the number of knots.

**Proposed fix.** The plan above. This asset is a test of it: `rail` becomes one line.

## AF-261 — a clip has 25 keys, so a car on a long path leaves the road

**Kind:** wrong motion in the export, silent · Rust `export glb`

**STATUS — FIXED for the car (2026-12-29).** An export takes 24 keys for each second of a clip now,
so the lap of 36 s has 864 keys. With 10 keys for each second the car was at most 8 mm from the road.
A clip that is long and fast enough can still leave its path, and nothing says so. The report: `anim::DEFAULT_KEYS` is 24 for each cycle, and the keys join
with straight lines. The pace car travels 1600 m in one cycle, so its keys are 68 m apart.
Between two keys in a turn the car is up to 4.0 m from its line, and up to 1.6 m above or below
the road. No message says so. The IDE places the car on the exact path; there only the lean
comes from a table, and it is wrong by at most 1.0° (14 mm at a wheel).

The channels of one clip also share the keys. The flags swing in 3 s and the lap takes 36 s,
so a flag has two keys for each swing. `--clip lap=pace --clip wind=wind` repairs the flags and
not the car.

**Proposed fix.** Choose the keys by an error length, as the engine-ready export plan does
for curves: split an interval until the pose at its middle is within the error. Until then,
warn when a `travel` leaves its path by more than that length.

## AF-262 — a stamp of a `shape` makes a mesh and a material for each copy, and nothing says so

**Kind:** cost with no message · Rust exporter · more evidence for AF-113 and AF-120

**STATUS — OPEN, untriaged.** 4,000 cubes in a `grid`:

| the element | meshes | draws | materials | file |
|---|---|---|---|---|
| a solid, `finish seats with:[a, b, c]` | 1 | 3 | 4 | 2.9 MB |
| a `shape` with one part and one finish | 4,000 | 4,000 | 1,001 | 6.1 MB |

The two spellings look equal to an author. The 1,001 materials are copies of one material.
So the speedway stamps `fn`s that return solids, and has 156 draws.

**Proposed fix.** After AF-113 is fixed, share equal materials too. In the cheatsheet, say
in "Combinators" that a stamp of solids is one mesh, and a stamp of shapes is one for each part of
each copy.

## AF-263 — a procedural pattern on a long surface is one atlas, so it has no grain

**Kind:** missing capability, silent · Rust exporter · **the most important finding of this asset**

**STATUS — RULED 2026-12-29, not built.** Step 1 below comes after release 0.2.0, and step 2 in
0.3. The tile stays behind `uv:chart`, and the default does not change. **CORRECTED 2026-12-29:**
the first text said that an image does not
repeat either. That was wrong: the probe read only `TEXCOORD_0`, and its image had not loaded.

```
road = shape {
  part lane = loft(polyline([(0, 0, 0), (1000, 0, 0)]), polyline([(0, 10, 0), (1000, 10, 0)]))
  finish lane with:texture(pattern: noise, pitch: 0.1)
}
```

The GLB holds one atlas of 1024 texels for the 1000 m, so a texel is about 1 m and the noise
of 10 cm is gone. No message says so. `uv:chart` does not change this on a loft.

| the finish | on a loft | on a flat face with `uv:chart` |
|---|---|---|
| `texture(image:, pitch:)` as colour, roughness or bump | repeats in metres | repeats in metres |
| `texture(pattern:, pitch:)` | one atlas | repeats in metres |
| a composed tree with a `pitch:` leaf, such as `0.6 * img` | loses its pitch (`W-TEX-UNITS`) | loses its pitch (`W-TEX-UNITS`) |

So a real asphalt in this asset needs a picture for each tone, in the source as text, although
Aitna has the noise, the cells and the algebra to make it.

**Six of the seven patterns repeat today.** Measured on a flat face with `uv:chart` and
`pitch: 0.1`. "Seam" is the mean step of grey from the last column of the tile to the first,
beside the largest step inside the tile:

| pattern | tile | seam / inside | repeats |
|---|---|---|---|
| checker | 0.200 m | 107 / 107 | yes |
| grid | 0.100 m | 0.0 / 98.6 | yes |
| dots | 0.800 m | 0.2 / 5.2 | yes |
| voronoi | 0.800 m | 1.1 / 1.4 | yes |
| noise | 0.800 m | 0.8 / 1.0 | yes, its lattice wraps after 8 cells |
| wave | 0.099 m | 1.0 / 2.0 | yes |
| gradient | the whole face | 230 / 23 | no, it is a ramp |

**Proposed fix, in two steps.**

1. **Let a sheet use the tile.** `solid_trees` sends each pattern leaf to the atlas, except with
   `uv:chart`, and a loft has no chart there. Give `uv:chart` on a loft, a sweep and a revolve the
   box projection in metres that an image already gets. The bake (`bake_tile`), the repeating
   sampler and the UV set in metres exist.
2. **Keep the pitch of a composed tree.** When the tiles of all leaves have a common multiple,
   bake that tile one time. With pitches in whole ratios it exists: 8p for noise, dots and
   voronoi, 2p for checker, p for grid and for wave (since AF-293). Limit the ratio, and keep `W-TEX-UNITS` for a
   tree with no common tile.

**One point needs a ruling.** Under `uv:box` a pattern is a solid field (ruling S1), and a 2-D tile
is another field. On a banked road the two differ. So the tile must stay behind a word of the
author (`uv:chart`), and the default stays solid. Then the exporter should warn when the texel of
an atlas is larger than the `pitch:` of a leaf.

**The period must be longer than 8 cells.** `metric_tile` holds 8 cells of noise, dots or
voronoi. Stones of 3 cm then repeat each 24 cm, and a baked sample of the four patterns shows
the repeat at once. The lattice can wrap at 32 or 64 cells: 64 cells of 3 cm are a tile of 1.9 m,
and 1024 texels give 16 to each cell. Without this, step 1 is good for a relief and a soft
colour, but not for the stones of an asphalt.

**What the road uses after each step.** After step 1: `noise` as the colour, one for each tone, and
`voronoi` as the relief. The stones as colour over soft patches are two patterns in one channel,
so they wait for step 2, and the generated pictures stay until then.

**Size of the work.** Step 1 is small: the choice of the path for a slot, the UV writer, and the
same choice in the Blender reference. Step 2 is of medium size: the common tile, a periodic
evaluation of each leaf in `bake_node_tile`, its Python twin, and the op-sem. Both need cases in
`texture_equiv`, and new goldens for the assets that change. Step 1 needs no wire change.

## AF-264 — an image that the exporter cannot decode becomes the marker, with no message

**Kind:** silent wrong output · Rust exporter · compare AF-142

**STATUS — OPEN, untriaged.** This PNG has 2 × 2 texels and a palette of two colours:

```
im = shape {
  part tile = quad(4, 4)
  finish tile with:texture(image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACAQMAAABIeJ9nAAAABlBMVEV7s4aPPo1jcmezAAAADElEQVR4nGNoYGIAAAGIAIOJdezpAAAAAElFTkSuQmCC", pitch: 1)
}
```

`check` reports no error. `export` returns 0, prints no warning, and writes a baked picture of the
magenta "missing texture" marker. Measured:

| the file | result |
|---|---|
| PNG with 8 bits (RGB, RGBA, grey, palette), PNG grey with 16 bits, JPEG | correct |
| PNG with 1 bit, PNG palette with 1 or 4 bits | the marker, **no message** |
| GIF | the marker, with `W-TEX-IMAGE` |

The GIF fails in `embedded_image`, which reads the magic number, and the warning is there. The
PNG passes that test and fails later, where nothing reports it.

**Proposed fix.** Decode the packed PNG forms: paint programs write them to save space. An image
that does not decode is an ERROR of the export that names the file, or the first characters of a
data URI, and the reason. A return code of 0 hides a wrong model.

## AF-265 — the alpha of a base colour image does not cut holes

**Kind:** silent wrong output · Rust exporter

**STATUS — OPEN, untriaged.** An RGBA image as `base_colour:` keeps its alpha in the file, but the
material has no `alphaMode`. So the holes of a wire mesh or of a leaf are filled. A flush decal
does cut its image. The fence of the speedway is geometry for this reason.

**Proposed fix.** Write `alphaMode: MASK` when the image of `base_colour:` has transparent texels.

## AF-266 — each distinct `pitch:` adds a UV set to the meshes of the asset

**Kind:** size of the export · Rust exporter

**STATUS — OPEN, untriaged.** Each tile length gets a UV set for the whole asset, and a mesh also
carries the sets with lower numbers. With eight pitches, a draft of the track was 42 MB and a
vertex had up to nine UV sets. With two pitches it was 32 MB.

**Proposed fix.** Write only the sets that the material of the primitive reads. Or write one set
in metres and let `KHR_texture_transform` hold the scale.

## AF-267 — a `fn` inside a block switches the memo off for all calls below it

**Kind:** compile time, silent · Rust evaluator

**STATUS — OPEN, untriaged.** `Env::memo_key` returns nothing while `local_fns > 0`.

```
s = shape {
  fn wave(x: scalar): scalar = sin(x * 1°) + tan(x * 0.5°) * cos(x * 2°) + max(min(x, 9), 2) * tan(x * 3°)
  fn rail(y: distance): Path = {
    fn k(i: index): Vec3 = (i, y, wave(i))
    result catmull([k(0), k(1), k(2), k(3), k(4), k(5), k(6), k(7), k(8), k(9), k(10), k(11), k(12), k(13), k(14), k(15)])
  }
  part strips = map(count: 60) of { i: index -> loft(rail(i + 1), rail(i)) }
}
```

The evaluation takes 1778 ms. With `fn k(i, y)` beside `rail` in place of inside it, it takes
41 ms, and the mesh is equal. In the speedway the same edit took the evaluation from 3.5 s to
1.4 s.

**Proposed fix.** Switch the memo off only for a call whose body can reach the name of a
local `fn`. `FnFacts` already lists the callees.

## AF-268 — `tan` of a degree value is exact, and about 80 times slower

**Kind:** compile time, silent · Rust evaluator

**STATUS — OPEN, untriaged.** In the program of AF-267, with `k` beside `rail`,
`wave(x) = tan(x * 1°)` takes 843 ms and `tan(x * 0.0174533)` takes 10 ms. `sin(x * 1°)`
takes 26 ms. An angle that a person writes in degrees is the normal case. The speedway now takes
two tangents in all, and eases the slope and not the angle.

**Proposed fix.** Find what the exact tangent does that the exact sine does not. A quotient of
two values that the evaluator already has should not cost 30 sines.

## AF-269 — each copy of a boolean is computed again

**Kind:** compile time · Rust realizer

**STATUS — OPEN, untriaged.**

```
t = shape {
  let b: Solid = box((0, 0, 0), (5.2, 0.05, 0.5)) ∖ weld(linear(count: 9, offset: (0.52, 0, 0), at: (0.52, 0, 0.4)) of { cube((0.06, 1, 0.5)) })
  part x = map(count: 14) of { k: index -> map(count: 60) of { r: index -> b |> move((0, r, r)) } |> move((k * 30, 0, 0)) }
}
```

One `b` takes 4 ms. 840 copies take 3.1 s, although `let` binds one value. So a bench with
slots between its seats is not possible, and the bench of the speedway is a group of quads.

Plain solids pay too. The crowd of the speedway is 10,584 copies of two solids, a torso and a
head. Alone it takes 588 ms: 314 ms to realize and 196 ms to evaluate. A box, a prism or a hull
as the person changes the total by at most 7%, and a constant place for each person saves 9%.
So the number of copies sets the time, and the asset cannot reduce it without fewer people.

**Proposed fix.** Keep the mesh of a solid by its content hash inside one build, and move the
copy. The copies of AF-113 then also have one source.

## AF-270 — `fill` of a path disappears with no message

**Kind:** silent wrong output · Rust

**STATUS — FIXED (2026-12-29).** The export builds the region. The report was:

```
r = shape {
  part field = fill(circle(3))
  part post = cube(1)
}
```

`aitna check` reports nothing. `aitna export glb` writes `post`, does not write `field`, prints
"1 parts" and returns 0.

**Proposed fix.** Build the region, because a closed planar path has one. Or refuse it in the
checker.

## AF-271 — a parameter set that breaks a `where` still builds

**Kind:** silent · Rust `export glb --params`

**STATUS — OPEN, untriaged.**

```
r = shape {
  param size: distance in 1..4 = 1
  where size <= 2
  part post = cube(size)
}
```

`aitna export glb r.aitna --params '{"size": 3}'` writes the file and prints no message. The
cheatsheet says that "an out-of-rule tuning is rejected, not silently built". The speedway has
such a rule, because a stand of more than 900 rows makes an array of more than 10,000 copies.

**Proposed fix.** Evaluate each `where` with the parameters of the build, and refuse with
`E-CONSTR`.

## AF-272 — a rigid motion that an `align` makes is a geometry channel

**Kind:** wrong classification · Rust exporter

**STATUS — FIXED 2026-12-29 in the Rust export and the live view, with AF-303.** The exporter reads
the motion from the compiled part, so an `align` is the same as a `move`. The last sentence of the
proposal (`up:` on `travel`) is not built. The report was:

`car |> align(station(drive))` with an animated `drive` moves a
rigid body. The exporter reports `W-ANIM-GEOM` ("rebuild the mesh per frame") and writes no
motion, and the checker reports nothing. The cheatsheet allows a channel to feed "rigid
transforms". The author then needs `travel` for the place and a second joint for the lean.

**Proposed fix.** Count `align` with `move` and `rot*`. A `Frame` on a path that also gives the
lean would make one joint of the two: `travel car to:rail`, with `up:` from a `fn`.

## AF-273 — the review reads each object of a landscape as a loose part

**Kind:** false reports, and time · Rust review

**STATUS — OPEN, untriaged.** The review of the speedway takes 27 s, and it reports `W-FLOAT`
for 77 parts: trees, a wall, a car park. Nobody attaches a tree to a sheet of grass. An
earlier version also had 19 `W-ZFIGHT`. They were real, and the asset has none now, but an
author must find them between the others.

**Half of it is done (2026-12-29).** The contact of two parts is touch or overlap now, with no limit on
the number of pieces, and `I-LOOSE` gives one row for each host above 100 rows. What stays open is the
ground: a part less than 9.3 m over the lowest point counts as standing (TECH_DEBT, "Two rules still
have a tolerance that grows with the scene").

**Proposed fix.** A part that says that it is the ground (a word on the part, for a ruling).
Things that stand on it or over it do not float.

## AF-274 — the IDE shows nothing for a model of more than about 65 m

**Kind:** the asset is invisible, no message · IDE

**STATUS — OPEN, untriaged.** `ide/src/main.js` makes the camera with `near` 0.01 and `far` 100.
`fitCamera` puts it 1.6 diagonals from the model and does not change them. So all of a model
with a diagonal of more than about 65 m is behind the far plane. The IDE says "model ready"
and draws a black view. The speedway has a diagonal of 1.3 km.

**Proposed fix.** One line at the end of `fitCamera`, tested here in a local build and not
committed: `camera.near = Math.max(0.01, s / 2000); camera.far = Math.max(100, s * 10);
camera.updateProjectionMatrix();`. Do the same when a share link sets the camera. The near
plane also needs to follow the zoom, so that a person can go down to a seat.

## AF-275 — four programs that pass `check` and fail in the export

**Kind:** the checker is too weak · Rust · found by the four modules of the speedway

**STATUS — OPEN in part, untriaged.** The first two lines are fixed: the first is `E-ARG` in the
checker, and the second builds. The last two still pass `check` and fail in the export. The table is the first report: no program had a diagnostic.

| the line | the export says |
|---|---|
| `fn peg(size: distance, tall: distance): Solid = cube((size, size, tall))`, then `peg(1)` | fn 'peg' missing arg 'tall' |
| `let place_at: Vec3 = (1, 2, 3)`, then `cube(place_at.x)` | cannot evaluate Field(…) |
| `let empty: Scalar = 3`, then `cube(empty)` | cannot evaluate Empty(None) |
| `loft(row(0) @ 0.2..0.6, row(1) @ 0.2..0.6)`, where `row` gives a `catmull` | `@` on this value is outside the flat-chart slice |

The cheatsheet documents the last form ("path @ 0.2..0.6 → sub-Path"). An author reads VALID and
finds the fault only in the export, and the text of the second and the third message does not
help.

**Proposed fix.** Report a missing argument as `E-ARG`, as the call of a primitive does. Refuse
the name `empty` for a binding, or let it work. Build `.x` of a `Vec3` and the sub-path, or refuse
both in the checker.

## AF-276 — `offset` of a region with an inner corner is wrong

**Kind:** wrong geometry, silent · Rust

**STATUS — OPEN, untriaged.** `polygon([(0, 0), (2, 0), (2, 1), (1, 1), (1, 2), (0, 2)]) |> offset(0.1)`
puts the outer corners at −0.071 and 2.071 and the inner corner at (0.929, 0.929). A parallel
outline has them at −0.1, 2.1 and (1.1, 1.1). Each corner moves 0.1 away from the middle of the shape, along
its diagonal, so the inner corner moves into the material.

**Proposed fix.** Move each edge along its own normal, and intersect the neighbours.

## AF-277 — a polygon that crosses itself has no diagnostic

**Kind:** silent wrong output · Rust

**STATUS — OPEN, untriaged.** `polygon([(0, 0), (1, 2), (2, 0), (2.15, 0), (1.15, 2), (0.15, 0)]) |> extrude(0.12)`
passes `check`, exports, and fills the wrong area.

**Proposed fix.** A warning at build time that names the two edges that cross.

## AF-278 — `sweep` refuses a triangle where it accepts a square

**Kind:** false refusal · Rust

**STATUS — OPEN, untriaged.** `sweep(ngon(3, 0.044))` along a polyline of six points (the arms of a
spectator) fails with "profile is wider than the rail's turn radius". The same line with
`ngon(4, 0.044)` builds. The two profiles have one radius. The rail is
`polyline([(-0.055, 0.3, 0.43), (-0.255, 0.05, 0.23), (-0.18, -0.01, 0.42), (0.18, -0.01, 0.42), (0.255, 0.05, 0.23), (0.055, 0.3, 0.43)])`.

**Proposed fix.** Measure the width of the profile and not the sample that the message names.

## AF-279 — a smooth curve has one price

**Kind:** cost, language gap · both kernels

**STATUS — OPEN, untriaged.** A `disc` has 48 sides at each size, and a `catmull` has 10 steps for
each span. A disc of 1 cm radius with a height of 1 cm has 188 triangles. `ngon` has the number
that the author wants, but it shades flat. So the crew, the crowd and the cars had to choose
between a visible facet and ten times the triangles. The working escape is a `hull` that contains
one small curve: it shades smooth, and that looks like a side effect and not a promise.

**Proposed fix.** Choose the steps by an error length, as the engine-ready export plan does
("one error length for all curves"). This asset is a test of it.

## AF-280 — `W-LOFT-CROSS` fires on a ring that is closed in both directions

**Kind:** false advisory · Rust review (`review.rs::loft_cross_advisories`)

**STATUS — FIXED (2026-12-29), both kernels.** The review takes the vertices at one position as one
vertex, so the two sides of the seam are neighbours. The Python kernel gave no report for this ring,
because Blender holds f32 positions, but its test had the same gap.

A thin tube around the track is a loft whose sections are closed
curves, and whose last section is the first one again. The review says that its wall passes through
itself. It does not. The mesh of this ring has 240 triangles, each edge has two faces, and the signed
volume is positive:

```aitna
a = shape {
  fn r(o: distance, z: distance): Path = catmull([(o, 0, z), (0, o, z), (-o, 0, z), (0, -o, z), (o, 0, z)])
  part cable = loft([r(5, 1.02), r(4.98, 1), r(5.02, 1), r(5, 1.02)], ruled: true)
}
```

The report goes away when the sections are open curves, and when the last section is left out. The
part `cables` of `speedway` has nine such tubes. Not checked: the Python kernel.

**Proposed fix.** The test must treat the first and the last section as neighbours when they are the
same curve.

## AF-281 — `a.y` on a `Vec3` passes both checkers, and the Rust evaluator refuses it

**Kind:** checker gap · both checkers accept, Rust refuses at build

**STATUS — FIXED (2026-12-29).** The Rust evaluator reads a component of a vector. The report was: This program has no diagnostic, and `aitna export glb` stops:

```aitna
a = shape {
  fn low(a: Vec3): distance = a.y
  part p = box((0, 0, 0), (1, low((1, 2, 3)), 1))
}
```

The message is `cannot evaluate Field(Expr { kind: Name("a"), … }, "y")`. The author needed a cross
product for the frame of a car on the banking. The escape: give `frame` the direction of travel as its
normal, and turn the car into that frame.

**Proposed fix.** Evaluate `.x`, `.y` and `.z` of a vector, or refuse them in the checker.

## AF-282 — a `segment` as a section or a profile has another form on the wire in each kernel

**Kind:** wire parity · equal numbers, different encoding · the same family as AF-193, a moved
`segment` in a `loft`

**STATUS — FIXED (2026-12-29).** A `segment` as a section or a profile is a `Path` in both kernels. Before, one
line showed it:

```aitna
a = shape { part p = loft(segment((0, 0, 0), (1, 0, 0)), segment((0, 1, 0), (1, 1, 0))) }
```

The Python wire holds `["segment", [0, 0, 0], [1, 0, 0]]` for a section. The Rust wire holds
`{"$": "Path", "pts": [[0, 0, 0], [1, 0, 0]]}`. `sweep(segment(…))` and `extrude(segment(…), 1)` differ in the
same way. The points are equal, and the Rust export builds the surface. No program of the corpus
uses `segment` there, so the IR gate is green. A small form of the speedway found it: 9 of its
parts differed, and only in this. The speedway uses `polyline` of two points now, which is a `Path` in both kernels.

`segment_fields_probe` holds the forms in the corpus.
---

## AF-257 — a `bevel` of a whole part gets narrower and says nothing

**Kind:** a silent change of size (measured in Rust; Blender has the same limit) · found with `bombe_chest` (2026-12-29)

**STATUS — BUILT 2026-12-30 (`W-CUT-NARROW`, both kernels).** It speaks from 2 % of the width, and it gives the width that is built. It
names the middle of the edge that sets the limit, in the frame of the part, and its length.

```aitna
t = shape { part p = bevel(sphere(1) ∩ box((-0.4, -2, 0.3), (0.4, 0, 0.9)), radius: 0.03) }
```

The cut is about 0.005 wide, and `radius: 0.01` gives the same part, to the last digit of the volume. `aitna
check` and `aitna review` give no row.

**Why.** One limit holds for all edges of the part (`bevel.rs`, "the clamp"), as in Blender: the shortest
piece of any edge sets it. A plane that cuts a curved solid leaves some very short pieces. The rule
"nothing is ignored in silence" does not hold here.

**Proposal.** `W-CUT-NARROW`, a warning of the review when the limit takes more than 5 % of the width:

> part 'p' has a `bevel` of width 0.03, and it gets 0.005: the edge at (-0.4, -0.86, 0.32) is only 0.007 long.
> All edges of one cut share the smallest width. Make the cut smaller, or name the edges to cut.

The name of the edge comes first when a selector gives one. A later step is a limit for each edge, or no
limit from a piece that continues a longer edge.

**Work-around.** Name the edges with a selector, or cut the solid twice with an inset box.

## AF-295 — two programs of the corpus have a part that floats by a small gap

**Kind:** a defect of two models · found with the contact rule (2026-12-29)

**STATUS — OPEN, untriaged.** The review now reads contact as touch or overlap, so it gives a new and true
`W-FLOAT` for each:

| program | part | nearest part | gap |
|---|---|---|---|
| `aitna/eval/programs/console.aitna` | `display_screen` | `display_bezel` | 5 mm |
| `aitna/eval/programs/gauges.aitna` | `switches` | `switch_panel` | 1 mm |

**Proposed fix.** Move each part to its host, and bake its goldens again. The two rows can also stay as
true examples of the warning.

---

## AF-256 — a `loft` of sections from a `fn` counts as a Surface

**Kind:** a false error in the checker (Python and Rust) · found with `bombe_chest` (2026-12-29)

**STATUS — OPEN.** The asset states the result of the `fn`, so it is clean.

```aitna
fn s(r: Scalar) = disc(r)
t = shape { part p = loft([s(1), s(2) |> move((0, 0, 1))]) ∖ cube(0.2) }
```

It gives `E-SORT '∖' mixes a Surface and a Solid`. The same call with `disc(1)` in place of `s(1)` is clean, and
the evaluators build a solid for both. `extrude(s(1), 0.2)` is clean too.

**Proposal.** Give a section from a `fn` with no stated result the sort of the body of the `fn`, as `extrude` does,
or no sort. A sort that the checker does not know must not become an error.

**Work-around.** State the result: `fn s(r: Scalar): Surface = disc(r)`.

## AF-258 — `aitna review` accepts a flag that it does not know, and `--params` is one

**STATUS — FIXED 2026-12-29 (#139).** Each subcommand refuses a flag that it does not know, and `review`
reads `--params`. Before, `aitna review --json --params '{"open_top": 0.25}' chest.aitna`
exited with 0 and printed the review of the DEFAULT params. `--bogus 3` and `--prams=1` did the same.
`aitna export glb` reads `--params`, so an author expects it here. I compared four settings of the
chest and got four equal reviews. Only the equal text showed that no setting was read.

---

## AF-259 — two far pieces in one part waste the texture atlas, and nothing says so

**Kind:** a trap in the export · found with `bombe_chest` (2026-12-29)

**STATUS — FIXED (2026-12-31), in both kernels.** A chart whose pieces lie apart is cut at the empty strips between
them, and the cut stays only when the raster gets finer or smaller by it. The repro below has texels of 0.22 mm now, as the two
parts have. A cut never goes through a face, so it makes no seam. Held by `far_pieces_of_a_part_are_charts_of_their_own`
(`atlas.rs`) and `rp_far_pieces` (render parity).

One chart also held two surfaces that do not touch and that lie side by side in its plane, and a filter read one in the other
(AF-476). One chart now holds two surfaces only when the margins of both fit between them. Triangles that share a corner of the mesh are
one surface. Held by `surfaces_that_do_not_touch_keep_their_margins`.

The finding: the two sides of a drawer were one part: two boards of 12 mm, 0.77 m apart. `Atlas::layout`
groups the triangles by the part and by the axis of the normal. So the faces of the two boards that point up share one
chart, and that chart spans the empty 0.77 m. With `--texel-size 0.2mm` the raster stopped at 4096 px, and
its texels were 0.59 mm. With a part for each board, and the same surface, they are 0.24 mm.

**Repro.** Export `part p = box((0, 0, 0), (0.012, 0.45, 0.15)) ∪ box((0.77, 0, 0), (0.782, 0.45, 0.15))` with a
`pitch: 0.001` noise and `--texel-size 0.2mm`. The texels are 0.33 mm. Then export the two boxes
as two parts: 0.22 mm.

**Proposal.** The layout packs the separate pieces of a part as charts of their own, so no author has to know it.
The texture work takes this as a change of its own, after the repair of Blender's atlas and the budget rule. It
changes `aitna/bpy/bake.py` too. No lint is necessary then.

**Work-around in 0.2.0.** Make a part for each piece.

---

## AF-244 — `smoothmin(a, b, k: 0)` blended by 0.05

**Kind:** wrong geometry, silent, both kernels · found with the laws of the field algebra (2026-12-29)

**STATUS — FIXED (2026-12-29), ruled by Alex.** Both evaluators read `named("k", 0.05) or 0.05`, and `0` is
false in Python. So a parameter that took `k` to 0 gave a jump: the bulge got smaller, and at 0 it was back
at 0.05. An explicit 0 stays 0 now, and both realizers build `a ∪ b` for it, with no lattice. One part of the
corpus changed, `smoothmin_probe.zero_k`. `generative_mesh_laws.py` holds the two laws: `k: 0` is the union,
and a very small `k` goes to it.

---

## AF-245 — a cut moves a `scale:` pattern on the part that stays

**Kind:** surprising, by the letter of the spec · found with the laws of the field algebra (2026-12-29)

**STATUS — OPEN, untriaged.** Op-sem §3.8 reads `scale: s` as `s` repeats across the bounding box of the
final part. So a cut at one end changes the box, and the grain moves on the other end. `pitch:` reads
metres and does not move. The law CUT of `generative_field_laws.py` shows the two cases.

**Proposed fix.** Say in the cheatsheet: use `pitch:` for a grain that must survive a cut. A box taken
before the booleans is the other way, and it moves goldens.

---

## AF-248 — `weld(…, k: r)` is accepted, and no kernel reads the `k:`

**Kind:** an argument with no effect, silent, both kernels · found with AF-244 (2026-12-29)

**STATUS — FIXED (2026-12-29).** `k:` on `weld`, `fuse` and `elbow` is `E-ARG`: "`k` is spelled `fillet`"
(`vocab.RENAMED_ARGS`). No evaluator read the name, so `weld(…, k: 0.1)` had sharp seams and `elbow(…, k: 0.3)` had a
sharp corner. The checkers gave only the note `I-FILLET`, which is retired. The signature cases did not see it, because
`gen_signatures.HEADS` had `None` for that name. No committed asset used it.

---

## AF-290 — `I-ARRAY` calls two layouts equal when only their `of` bodies differ

**Kind:** wrong advice, both checkers · found with the fixtures of slice 0 of the symmetry plan (2026-12-29)

**STATUS — OPEN, untriaged.** Three parts with the same head and arguments and three different bodies get
"parts a, b, c are structurally identical modulo a transform":

```
t = shape {
  part a = mirror(axis: x) of { cube(0.1) |> move((1, 0, 0)) }
  part b = mirror(axis: x) of { sphere(0.2) |> move((2, 0, 0)) }
  part c = mirror(axis: x) of { cyl(0.1, 3) |> move((3, 0, 0)) }
}
```

The signature that the lint compares (`checker._exact_sig`) does not hold the operand of `of`.

**Proposed fix.** Put the clauses and the blocks of a call into the signature, in both checkers.

---

## AF-291 — `map(count: 4) of [a, b]` checks clean and does not build

**Kind:** the checkers accept what the kernel refuses · found with AF-290 (2026-12-29)

**STATUS — OPEN, untriaged.** `aitna export glb` stops: "`map … of` expects a `{ … }` block or an `[a, b, …]`
list". The message names the form that the author wrote. Each other layout cycles through the list.

**Proposed fix.** Let `map` cycle through the list as `linear` does, or refuse it in the checkers.

---

## AF-302 — a size that reads a joint value passes the checker, and the export has no such name

**Kind:** a check that is not made · both kernels · found with an experiment on moving sizes (2026-12-29)

**STATUS — FIXED 2026-12-29.** With `joint elbow = hinge fore to:… -> q: angle in 0..2 rest: 0`, the line
`part muscle = sphere(1) |> scale((0.03, 0.03 * (1 + q), 0.1))` had no diagnostic. `aitna export glb` then said
`unbound name 'q'`.

**Fix.** Each expression that reads a DOF name is `E-DOF-DRIVER`, and the message gives the repair: one
`param` that drives the joint and the size. No program of the corpus has the fault. A size that follows a
joint is `-> q = bend` and `1 + bend`, and since AF-303 the export carries both motions.

## AF-303 — an animated scale is not in the GLB

**Kind:** a ratified rule that was not built · Rust exporter and live view · found with an experiment on
moving sizes (2026-12-29)

**STATUS — FIXED 2026-12-29.** `DECISIONS.md` says "scale animation → node SCALE channel". The exporter
skipped such a channel with `W-ANIM-GEOM`, and the live view built the model again at 8 frames per second. A
param that drove a joint AND a size, or a material AND a size, lost the size without a message.

```aitna
s = shape {
  param beat: ratio in 0..1 = 0
  part heart = sphere(0.1) |> scale((1, 1, 1 + 0.4 * beat)) |> move((0, 0, 0.3))
  animate beat pingpong period: 1.2
}
```

**Fix.** `part_motion.rs` (`DECISIONS.md`, "Animation lowers to node-TRS + morph weights"). A clip now has
the tracks of each part that a channel moves, turns or scales, about the correct point. The live view gets a
table of the same values, and it draws the parts at the full frame rate.

The bake looks at each key with all channels together, and between the keys. So a short phase of a sequence, a
motion that needs two channels (`q * w`), a quick turn and a step (`floor(4 * q)`) are exact too.

**What stays reported.** The export names the channel, the parts and the reason, and since the moving sizes
(same day) this is the error `E-ANIM-TARGET`. In the corpus it was the walk of `millipede_drone`, whose 20
limbs were one part (4 morph targets are 1.9 mm off). Each leg now has two joints.

## AF-304 — `animate` with the name of a DOF moves nothing

**Kind:** a documented spelling that does not work · both kernels · found with AF-303 (2026-12-29)

**STATUS — FIXED (2026-12-29).** A joint comes first, then a param, then the DOF of one free joint
(`anim.rs::animated_joint` and its twin in `evaluator.py`; semantics §9.3). Two joints with the DOF name, and a
coupled DOF, are `E-NAME` with the line to write. `I-ANIM-NAME` names the joint that does not move when a joint or a
param has the name first. The own loop of a `spin` keeps the name of the DOF, and it has the name of the joint where
another thing has that name too. `--clip` finds a joint by its own name or by that of its DOF. Three clips of the corpus changed: `pipe_gate_valve`, `hull_probe` and `valve_stand` had none before, and each
now turns its joint. **Left:** two `animate` lines for one joint (`animate turn` and `animate q`) are not refused, as
two lines with one name are not; the last one wins.

The cheatsheet says: "`animate <joint>` references the JOINT name (or its DOF
name) — both resolve". With `joint turn = hinge hub to:… -> q: angle in 0..2 rest: 0`, `animate turn` moves the
hub in the export, and `animate q` does not. The checker accepts both. The exporter says `W-ANIM-GEOM`: "`q`
moves no part of the file". The same holds for a `spin` with an explicit clause (`-> turn: angle in …`), because
its own loop has the name of the DOF. Corpus: `pipe_gate_valve`, `hull_probe`, `valve_stand`.

**Proposed fix.** Find the joint by its DOF name in `resolve_channels` (`aitna/bpy/render.py`) and in its twin
in `anim.rs`, in one commit, because `grammar_freeze/anim_equiv.py` compares the two.

## AF-360 — a joint ignores the kind of a `let` that is written with a capital letter

**Kind:** silent wrong motion, with a warning that names another cause · both kernels · found with the strike craft (2026-12-30)

**STATUS — FIXED (2026-12-31).** The cheatsheet says that sort names are case-insensitive. The units of a joint are not:

```aitna
rig = shape {
  param drive: ratio in 0..1 = 0
  let out: Ratio = min(1, drive / 0.07)          # `out: ratio` is correct
  part peg = cube(0.1)
  joint draw = slide peg to:(segment((0, 0, 0), (0, 0, 0.13))) -> s = out
  animate drive pingpong period: 2
}
```

With `out: ratio` the peg moves 0.13. With `out: Ratio` it moves 1.0, and `W-DOF-UNITS` says that the driver has no
kind, although the line gives one. `dof_expr_kind` in `aitna/units.py` compares the annotation with lower-case words.
The same function knows no result kind of a `fn`: `fn reach(a: ratio): length = 0.2 * a` with `-> s = reach(drive)`
gives the warning too.

**Proposed fix.** Compare the annotation in lower case, in both kernels. Then read the declared result kind of a `fn`.

**The repair.** `units.dof_expr_kind` and its Rust twin compare the annotation in lower case. They read the result kind of a
`fn` and the annotation of a `let`, in the shape, in the file and in an import. A prefix minus keeps the kind.

**A second defect, repaired with it.** `-> a = way / 0.03` on a hinge was `E-DOF`, "a `distance`", although a length over a
radius is an angle. The checker now refuses only a conflict that it can prove. `gallery/portal_harbor_crane` has two such
winches, whose lengths come from a `fn`.

`aitna/test_declared_sorts.py` holds it: the joint moves as with the kind written in lower case, in both kernels.

## AF-361 — the sort of a `loft` changes with the place and the annotation of the `fn` that makes its sections

**Kind:** a correct program is refused, and false `I-DOUBLE-SIDED` notes · both kernels · found with the strike craft (2026-12-30)

**STATUS — FIXED (2026-12-31).** All sections are filled, so the loft is a Solid (`GRAMMAR_SPEC`, the cheatsheet's `loft`).

```aitna
fn sec(z: Scalar) = quad(1, 1) |> move((0, 0, z))
s = shape { part a = (loft([sec(0), sec(1)], ruled: true)) ∖ cube(0.2) }     # E-SORT: mixes a Surface and a Solid
```

It passes with `fn sec(z: Scalar): Surface = …` in the same file. It fails again when that annotated `fn` comes from an
import (`m.sec(0)`). Without the boolean the part builds as a Solid, and the checker says that it is "a standalone
one-sided flat".

**Proposed fix.** Give the call of an imported or a not annotated `fn` the type of its body, as for a local annotated one.

**The cause.** `loft` read a section with no known sort as "not a Surface", so it said that the result is a one-sided
Surface. The annotated `fn` of an import already had its sort since AF-436.

**The repair.** With an unknown section and no Path, the sort of the loft is unknown, as AF-292 rules for each operand. The
checker does not compute the sort of a `fn` from its body, because the false error does not need it.
`aitna/test_declared_sorts.py` hides each argument of 70 calls behind a `fn` with no result sort, in 20 places: 3,180
programs. `loft` was the only head with a new error or warning.

## AF-305 — a part on a curved rail turns in steps, in a clip and in the live view

**Kind:** wrong motion, silent · both kernels and the IDE (one shared pose law) · found while a clip was
compared with still exports (2026-12-29)

**STATUS — FIXED 2026-12-30** (DECISIONS, "Motion follows the exact curve, and only an export setting
approximates"). The pose law, the Blender keys and the browser read the exact curve (`PathRead`, `railAt`). In
the example the largest error BETWEEN two keys is now 0.013 rad and 1.3 mm at the default of 24 keys for each
second, 0.0015 rad and 0.15 mm at 60, and 0.0005 rad and 0.04 mm at 120. At a key there is no error. The text
below is the report.

```aitna
s = shape {
  param q: ratio in 0..1 = 0
  let rail = catmull([(-0.4, 0, 0), (0, 0.2, 0.1), (0.4, 0, 0.3)])
  part bed = sweep(disc(0.02)) along rail
  part car = box((-0.05, -0.03, 0), (0.05, 0.03, 0.06))
  joint ride = travel car to:rail -> s = q
  animate q loop
}
```

**What happens.** In a still export at `q = 0.49` the car has the exact direction of the curve. In the clip it
has the direction of the nearest straight piece. The direction stays constant along each piece and then turns
at once. Near the middle knot the car is up to 0.10 rad (5.7°) away from the still export, and a corner of the
car is up to 8.6 mm away.

**More keys do not help.** The worst turn is 0.091 rad with 24 keys for each second, 0.080 with 60, and 0.099
with 120.

**Cause.** There are two laws for one point. The compile reads the exact curve (`aitna/bpy/curve.py`, `@ t`). The pose law
reads `sample_polyline(sample_pieces(path_pieces), dof)` (`rigmath.py`, `rigmath.rs`, `ide/src/pose.mjs`), and
the tangent of a polyline is constant along each segment. The wire already holds the exact pieces.

**The fix.** The pose law reads the exact point and tangent from `path_pieces`, with the function that
`@ t` uses. The still export, the clip and the live view agree at each key, in the two kernels and in the IDE. The
`travel` vectors of `rigmath_golden.json` moved by at most 0.053, and new `rail` vectors pin each kind of piece.

**Found on the way.** The length of a PART of a straight `QuadBez` with a changing speed was `s₀ + s₁`, in the spec
and in both kernels. It is `(s₀ + s₁)·t`. The whole length was right, so `@ t` inside such a piece was wrong. No
corpus file has one.

## AF-306 — a curve under an uneven scale becomes straight pieces, and nothing says so

**Kind:** wrong direction, silent · both kernels · found with AF-305 (2026-12-30)

**STATUS — REPAIRED (2026-12-30).** Each curve takes an uneven scale exactly. An `Arc` holds the ellipse in its `u` and
`v`, and the wire says so (9.0). `@ t`, a length, a `travel` joint and the split of a `loft` section read the ellipse.
Where a path turns back, as `catmull([a, b, a])` does at `b`, its speed is zero. The follower stood upright there for one
instant. Its direction there is now the direction of the path.

```aitna
s = shape {
  param q: ratio in 0..1 = 0
  part car = cube(0.1)
  joint ride = travel car to:(circle(1) |> scale((1, 2, 1))) -> s = q
}
```

`circle(r) |> scale((1, k, 1))` is the ellipse rail that the cheatsheet teaches. No piece held an ellipse, so
`baked_pieces` wrote 48 `Line`s, and `@ t` read the same polyline. The car was up to 0.12 rad (6.8°) from the direction
of the ellipse, and its origin was up to 4.3 mm away on a rail of 2 m by 4 m. More keys did not help, and no message said so.
`W-RAIL-SCALE` covers only a scale of the whole instance.

## AF-307 — the end face of a swept tube leans by half of one segment

**Kind:** wrong geometry, small, silent · both kernels · found with AF-305 (2026-12-30)

**STATUS — FIXED 2027-01-01.** A `Sweep` carries the exact directions of its rail at the two ends, `start` and `end`
(`frame_law.curve_ends`), and each end section is normal to one. The text below is the report. `sweep(disc(0.1)) along arc((0, 0, 0), 1, 0, tau / 4)` must end on faces that are normal to the
arc. In the GLB their normals are `(-0.9995, 0, -0.0327)` and `(0.0327, 0, 0.9995)` in glTF axes, so each face leans by
0.033 rad (1.9°). `_section_frames` takes the direction of the first and the last straight segment, not the
tangent of the curve. A guest on the `cap` reads the exact tangent (`chart.py`), so it does not lie flat on the face.

**What stays.** A section inside the rail takes the direction between its two neighbours. On an arc that is the exact
tangent. Where a short step meets a long one it is not (TECH_DEBT, "A chart's EXTENT is exact; its interior sampler still
walks the polyline"). A sweep along `edges` of a solid reads the facets of the mesh, so its ends keep the lean.

## AF-308 — the live view joins 24 samples of a coupled joint with straight lines

**Kind:** approximate motion, silent · IDE · found with AF-305 (2026-12-30)

**STATUS — FIXED 2026-12-30** by the live view that evaluates each joint at the time of the frame (`anim.rs::Curves`, `slider-link.mjs::followed`): a DOF is
a function of the clocks, and the table proves the function. A joint with no function, such as a DOF with a `hash` of a clock, keeps its
table of 24 samples. The text below is the report. A joint whose DOF is an expression (`-> a = 0.8 * sin(q * tau)`) needs a compile for each
value, so the live view gets a table of 24 samples (`session_tracks`) and draws straight lines between them. For a sine that is
an error of up to 0.86 % of the amplitude (computed from the step of 15°, not measured). The ruling of AF-305 permits an
approximation only as a setting of the export.

---

# The language docs: what the pages found (2026-12-30)

`tools/docs/check.py` runs each program and each wrong line of `docs/language/` in both kernels. These are the
differences between the cheatsheet and the kernels, and the compositions that do not build.

## AF-448 — `animate` of a param is lost in a copy of the shape, with no message

**Kind:** a motion that is absent, with no message · found in the dish of `strike_craft` (2026-12-30)

```
fan = shape {
  param spin: angle in 0..tau = 0
  part hub = cyl(0.1, 0.1)
  part blade = box((0.2, -0.05, 0), (0.6, 0.05, 0.05))
  joint turn = hinge blade to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a = spin
  animate spin loop period: 4
}
top = shape {
  part f = fan()
}
```

`aitna check` says `OK — no diagnostics`. `aitna export glb` writes 96 keys in 4 s for `fan` alone, and no animation for
`top`. An `attach` of the shape gives the same result. AF-416 repaired the `animate` line of a JOINT in a copy. Here the line names the
PARAM that drives the joint.

The cheatsheet says that the `animate` of a sub-shape "on a joint" rides its instances. It does not say that the
`animate` of a param does not.

**What the strike craft does.** Its dish has a DOF of its own, `-> a: angle in 0..tau rest: 0`, and `animate scan` names the joint.

**Proposed fix.** Let the line of a param ride each copy that does not set the param. If that is not wanted, the checker says that the
line has no effect in a copy.

## AF-380 — `map` over the pieces of a `fracture` passes both checkers and does not build

**Kind:** the checkers accept what the kernel refuses · found with the page "An inlay that breaks" (2026-12-30)

**STATUS — FIXED 2026-12-30, by a refusal.** `map` over the pieces is `E-ARG` in both checkers, and the message says to write
`break <part> with: fracture(…)`. That statement gives a consumer each piece, with its place and its mass. The report was:

```aitna
m = shape {
  let shards = cube((0.4, 0.3, 0.1)) |> fracture(dist: voronoi, count: 8, gap: 0.004, seed: 3)
  part p = map(shards) of { s: Solid -> s |> move((s @ center).origin * 0.5) }
}
```

`aitna export glb` stops: "expected a number, got a Solid (line 3)". The checkers type a `fracture` as a
`Group`, and `map(group([a, b]))` builds. The kernel holds one `Fracture` node, and its cells exist only in the
mesh. So `map` reads the value as its count, and the message names the wrong thing.

**Why it matters.** This is the spelling of an exploded view: each piece moves away from the centre. An author has no
other one, because no selector names a piece.

**Proposed fix.** Give the cells to the evaluator (the box of the solid must then be known there), or refuse
`map` over a `fracture` in both checkers, with a message that says why.

## AF-381 — a `fracture` with no `gap:` cannot be cut

**Kind:** the default of a head does not compose · Rust · found with the same page (2026-12-30)

**STATUS — FIXED 2026-12-30.** `∖` and `∩` of a `fracture` cut each piece by itself (`realize.rs::cut_each_piece`,
`tests/breaks.rs`). The report was: `gap:` is 0 by default. The pieces then touch:

```aitna
m = shape {
  let shards: Solid = weld(cube((0.4, 0.3, 0.1)) |> fracture(dist: voronoi, count: 8, seed: 0))
  part p = shards ∖ cyl(0.05, 1)
}
```

Both checkers accept it, and the export loses the part: "boolean operand a self-intersects". This happens for 16 of the
seeds 0 to 19, and for 3 of 40 on a thin board (0.4 × 0.26 × 0.036). With `gap: 0.0001` it does not happen for one of 80. The message
has no line of the program and no repair.

**Proposed fix.** Cut each cell by itself: the operand of the boolean is a list of closed solids that share faces.
Until then, the message can say "give the `fracture` a `gap:`".

## AF-382 — a solid `grid` or `checker` paints a face with one colour, or with speckles

**Kind:** a common program gives a wrong picture, with no message · both kernels · found with the page "Patterns" (2026-12-30)

**STATUS — FIXED (2026-12-30):** a flat face across the cells of a `checker`, a `grid` or `dots` reads the middle of the cell inside it, in both kernels and in the live shader (op-sem, "A face across the cells").
The finding:

```aitna
m = shape {
  part box_a = cube(0.3)
  part box_b = cube(0.3) |> move((0.4, 0, 0))
  finish box_a with: texture(pattern: grid, pitch: 0.1, colours: [(0.8, 0.8, 0.75), (0.05, 0.12, 0.3)])
  finish box_b with: texture(pattern: checker, pitch: 0.1, colours: [(0.8, 0.8, 0.75), (0.05, 0.12, 0.3)])
}
```

`box_a` is blue on all six sides, in the GLB and in the Blender reference. `box_b` has speckles in the
GLB: each texel takes a side of the cell edge by its rounding error. A cell edge of the solid pattern lies at an odd
multiple of half a `pitch:`, so it lies in the face of a centred part whose size is an odd number of repeats. `dots` gives a face with
no dot there. `cube(1)` with `pitch: 0.25` and each `scale:` that was tried are correct, so the examples do not show it.

**Proposed fix.** Evaluate a solid leaf a little inside the face, along the inward normal, by a fixed small part of the
`pitch:` (the reference and the GLB alike). That cures the speckles. For the `grid`, the line of the face itself
must not count: the face is not a cut through the cells but their boundary.

## AF-383 — `uv: chart` on a whole box does nothing, and nobody says so

**Kind:** a silent no-op · both kernels · the cheatsheet does not say it · found with the page "Projection" (2026-12-30)

**STATUS — FIXED (2026-12-30):** a part with no chart of its own takes the 2-D reading over the box projection, in metres for a `pitch:`. A finish that names a set of faces does too.
The finding: `finish box with: tiles uv: chart` on a `cube` keeps the solid pattern. So does
`finish (faces(box)) with: tiles uv: chart`, although the specification says "a `faces …` family textures per-face".
`finish (planar(normal: (0, 0, 1)) on box) with: tiles uv: chart` works. On a whole `cyl`, the wall gets the chart and the two caps do not.

The cheatsheet says "chart = the region's OWN surface UVs" and "falls back to box on tubes/boolean faces". An
author reads that a box is not in that list.

**Proposed fix.** Give each flat face of a whole part its own chart: that is what the author wants. If not, a
warning, and one line in the cheatsheet: "`uv: chart` needs one face or one wall as its target".

## AF-384 — a list of materials on a face of an array uses its first entry only

**Kind:** a silent wrong result · both kernels · found with the page "Patterns" (2026-12-30)

**STATUS — FIXED (2026-12-30):** copy `i` takes entry `i mod len`, and `planar` with a list names that face of each part of each copy. A finish with ONE material does the same since AF-235.
The finding: `finish tiles with: [a, b, c]` gives each copy its entry.
`finish (planar(normal: (0, 0, 1)) on tiles) with: [a, b, c]` paints that face of EACH copy with `a`. Both checkers accept it.
The cheatsheet says that a list "cycles per element over an array part", and that a face selector on an array paints
"that face of EACH part of each copy". An author puts the two together.

**Proposed fix.** Cycle. If not, `E-ARG` for a list whose target is not an array.

## AF-385 — the Rust checker misses `E-TEX-METRIC` when the selector has no parentheses

**Kind:** the two checkers differ · Rust · found with the page "Projection" (2026-12-30)

**STATUS — FIXED (2026-12-30):** `chart_head` reads the bare name. A comparison of 347 programs with and without the parentheses found no other rule with the gap.
The finding:

```aitna
m = shape {
  part ball = sphere(0.1)
  finish (spherical on ball) with: texture(pattern: checker, pitch: 0.03) uv: chart
}
```

Python: `E-TEX-METRIC`. Rust: no diagnostic. `chart_head` in `sem.rs` reads the selector as a `Call` only, and
`spherical` without parentheses is a `Name`. `conical` has the same fault.

**Proposed fix.** Accept `ExprKind::Name` there, and add the bare form to the cases of `gen_sem.py`.

## AF-386 — `filter: nearest` looks smooth when Blender imports the GLB

**Kind:** the file is legal and a common reader shows it wrong · found with the page "Images" (2026-12-30)

**STATUS — FIXED (2026-12-30):** a nearest sampler has `minFilter` 9986, and Blender 5.2 imports the texture as `Closest`.
The finding: The exporter writes `magFilter` 9728 (NEAREST) with `minFilter` 9987 (LINEAR_MIPMAP_LINEAR). The
importer of Blender 5.2.2 then sets the image node to Linear, so pixel art is blurred. `tools/readme/studio.py` repairs it for our pictures.

**Proposed fix.** Write `minFilter` 9984 or 9986 (a NEAREST filter in each level) for `filter: nearest`, and test the import.

## AF-387 — five statements of the cheatsheet that the kernels contradict

**Kind:** the reference is wrong · found with the pages of `materials/` (2026-12-30)

**STATUS — FIXED 2026-12-30.** The cheatsheet says what the kernels do in each of the five places. Points 4 and 5
name AF-383 and AF-384, which are fixed.

1. **The cup has no floor.** `revolve` gives a cup as `polyline([(0.05,0,0),(0.06,0,0),(0.06,0,0.09),(0.053,0,0.09),(0.053,0,0.012),(0.05,0,0.012)])`.
   No point has the radius 0, so the result is a tube with a small lip and a hole of 10 cm in its bottom. The points
   must start and end on the axis: `(0,0,0), (0.06,0,0), (0.06,0,0.09), (0.053,0,0.09), (0.053,0,0.012), (0,0,0.012)`.
2. **`min` and `max`.** One line says that they "take two or more numbers and read them all". Five lines later: "take exactly
   TWO values: a third one is dropped with no diagnostic (AF-100)". The first is true: `cube(max(1, 2, 5))` is 5 m.
3. **A material animation is not in a GLB.** The section "Material channel" says that the renderer pulses the emission, and that a
   button panel waves. `aitna export glb` writes the value at rest and says `W-ANIM-MATERIAL`. The cheatsheet names that code only for a texture leaf.
4. **`uv: chart`** on a whole part: AF-383.
5. **`finish … with: [list]`** on a selector: AF-384.

## AF-388 — `I-DOUBLE-SIDED` on a closed lathed wall gives wrong advice

**Kind:** a false suggestion · both checkers · found with the page "Glass" (2026-12-30)

**STATUS — FIXED (2026-12-30):** no advice for a full turn of a `polyline` or a `catmull` that ends where it starts, or on the axis (`_closed_lathe`).
The finding: The cup of AF-387, also with its first point repeated at the end, gets "part 'cup' is a
standalone one-sided flat — it is invisible from behind". The cheatsheet calls that form "a WATERTIGHT lathed shell
(physically solid-walled)". An author who follows the advice makes a closed body double-sided.

**Proposed fix.** No advice for a `revolve` by a full turn of a path that is closed, or whose two ends are on the axis.

## AF-389 — `fracture` with `dist: voronoi` fails for some seeds, and a slider of the pieces finds them

**Kind:** the kernel refuses a legal program · Rust · found with the page "An inlay that breaks" (2026-12-30)

**STATUS — FIXED 2026-12-30.** One calculation of a cut point serves both faces, and a cell that the kernel still
refuses is the hull of its corners (RESEARCH, "A `fracture` lost its part"). 0 of 7,500 settings fail in
`rust/aitna-core/tests/fracture_sweep.rs`, and 0 of the settings of the page below. Before the repair, the program of
the page, with its `pattern_no` from 0 to 50:

| pieces | the part is lost |
|---|---|
| 9 | 1 of 51 |
| 30 | 19 of 51 |

The message is "boolean operand b is not a closed oriented surface (an edge has no opposite face)". The smallest repro is
`cube((0.4, 0.3, 0.1)) |> fracture(dist: voronoi, count: 8, gap: 0.004, seed: 17)`.

**Cause.** `csg::convex_cell` calculates each cut point two times, one time for each face at the edge, and the two
faces run along the edge in opposite directions. The two results differ in the last bits of the `f64`. The code trusts `weld` to
join them at the `f32` boundary. When the two values are on the two sides of a rounding limit, `weld` does not join them, and
the cell has an open edge. More pieces give more cut points, so the chance goes up.

**Proposed fix, tried on a copy.** Calculate the point in one direction, whichever face asks:

```rust
let ((p, dp), (q, dq)) = if p < q { ((p, dp), (q, dq)) } else { ((q, dq), (p, dp)) };
let s = dp / (dp - dq);
```

With this line, 0 of 51 fail with 9 pieces and 0 of 51 with 30. No golden and no gate was run with it. The Python reference
builds its cells with bmesh and does not have the fault.

## AF-390 — two decals on one cylinder wall land in the wrong place, and a wide one is cut

**Kind:** a silent wrong picture · both kernels · found with the page "Decals" (2026-12-30)

**STATUS — DONE 2026-12-30.** Each mark has its own centre on the developed wall. Held by
`two_decals_on_a_wall_keep_their_places_and_a_wide_one_is_whole` (`decal.rs`).

```aitna
m = shape {
  part tank = cyl(0.1, 0.26)
  surface wall = cylindrical on tank
  surface label = quad(0.12, 0.09) on wall @ (75%, 42%)
  surface dot = disc(0.03) on wall @ (30%, 42%)
  finish label with: material(base_colour: (0.75, 0.2, 0.01))
  finish dot with: material(base_colour: (0, 0.3, 0))
}
```

The label must be on the `+Y` side. It is near `-Y`, under the dot. Without the line of the dot, the label is
correct. With two decals, all of them are drawn relative to the place of the last one. A decal that is wider than half of the way
round, `quad(0.62, 0.03)` here, stops at half, although `quad` accepts it. The GLB and the Blender reference agree, so no
parity gate sees it. Several decals on a FLAT face are correct.

**Proposed fix.** Give each decal its own offset on the wall, modulo one turn. Until then, a warning for a second decal
on a cylinder wall and for a decal that is wider than half of the way round.

## AF-391 — one decal on a patterned face turns the whole face white

**Kind:** a silent wrong picture · the Rust GLB only, the Blender reference is correct · found by the eval r59: 3 of 6 rusted barrels (2026-12-30)

**STATUS — DONE 2026-12-30.** A face with a texture and a decal bakes to an atlas. Release 0.2.0 has the
defect. Held by `a_decal_keeps_the_pattern_of_its_face` and `rp_decal_on_pattern` (render parity).


```aitna
m = shape {
  part drum = cyl(0.1, 0.26)
  surface label = quad(0.08, 0.08) on (cylindrical on drum) @ (75%, 50%)
  finish drum with: texture(pattern: noise, pitch: 0.05, colours: [(0.02, 0.1, 0.4), (0.24, 0.07, 0.02)])
  finish label with: material(base_colour: (0.8, 0.5, 0.01))
}
```

The wall is white round the label in the GLB, and the pattern is lost. A flat face does the same. So does a composed colour
(`mix`). A plain host colour is correct. Three authors of the eval put a hazard label on a rusted drum, and each one lost the
rust. A label on wood, rust or stone is the usual case for a decal.

**Proposed fix.** The stack of the decals must start with the solid bake of the host on that face, not with its plain colour.
Until then, a warning at the `finish` of the decal.

## AF-392 — seven calls that no checker refuses, and that give nothing, garbage or a late error

**Kind:** checks that are not made · both checkers · found with the lists of mistakes of `shapes/` and `place/` (2026-12-30)

**STATUS — FIXED (2026-12-30).** `vocab.NEEDS` lists what a head cannot do without, and `vocab.ANGLE_ARGS` which arguments
are angles; both checkers and both builds read them. A missing `count:`, `offset:`, `on`, `of { … }` or point of an `elbow`
is `E-ARG`, a size that is no number and a wrong profile are `E-SORT` or `E-CAP`, and a plain number beyond one turn is
`W-RANGE`, with both repairs in its text. A rule on 811 files gave one hit, a true mistake (`segment_fields_probe`).
`connect(low, high)` with no `with strut(…)` stays legal: it has a default bar, and `truss_probe` uses it. The last
three have a ruling of 2026-12-30: `ring(count: 6)` with no `radius:` and `mirror()` with no axis are `E-ARG`, and one number where
a vector goes, as in `move(1)`, is `E-SORT` (DECISIONS, "One number is no vector").

As it was: each line is `part p = …` in a shape. Both checkers accept it.

| the call | what the Rust export does |
|---|---|
| `quad(0.1, 0.1) \|> extrude((0, 0, 0.1))` | stops: "expected a number, got a vector" |
| `cube(0.1) \|> revolve(tau)` | loses the part: "revolve: profile has no boundary" |
| `polyline([…]) \|> revolve(tau) \|> revolve(tau)` | writes a flat sheet, and says nothing |
| `scatter(count: 9) of { sphere(0.01) }`, with no `on` | stops: "`scatter(count:9) of …` has no meaning in this position" |
| `linear(count: 4) of { cyl(0.01, 0.05) }`, with no `offset:` | writes four copies in one place |
| `connect(low, high)`, with no `with strut(…)` | writes bars of a size that nobody gave |
| `polyline([…]) \|> revolve(360)`, `cube(0.1) \|> rotz(30)` | reads 360 and 30 as radians |

The last row is the usual mistake of an author from OpenSCAD or CadQuery. `W-RANGE` reports an angle beyond one turn for a `param`, and
not for a literal of a transform.

**Proposed fix.** `E-SORT` for the first three, `E-ARG` for a missing `on`, `offset:` or `with`, and `W-RANGE` for a literal angle beyond
one turn, with "write `30°`".

## AF-420 — two parts with one name pass both checkers

**STATUS — FIXED (2026-12-30).** A second declaration of a name in one file, one shape or one block is `E-BIND` in both
checkers, for each kind: `part`, `let`, `param`, `anchor`, `surface`, `fn`, `shape` and an import name. The last one won with
no message. The joints have names of their own, so `joint lid = hinge lid …` stays legal. No program of the repo has a name
twice.

```aitna
m = shape {
  part body = cube(1)
  part body = sphere(0.1) |> move((3, 0, 0))
}
```

## AF-421 — `cube(0.1) |> double_sided` passes both checkers and does nothing

**STATUS — FIXED (2026-12-30).** `double_sided` of a value that is no Surface is `E-SORT` in both checkers. A solid shows its
outside from each direction, so the repair is to remove the call.

## AF-414 — `.up` of a frame passes both checkers and does not build in a texture

**Kind:** the checkers accept what the kernel refuses · found with the woods of the standard library (2026-12-30)

**STATUS — FIXED (2026-12-30).** `.normal`, `.up` and `.right` of a Frame give their direction where a vector is needed, in
both kernels: in the `frame:` of a texture, in `move`, in `rotate` and in arithmetic. The Rust kernel refused each of them. The
Python kernel read the ORIGIN of the frame in place of the direction, with no message. A joint still reads the whole line.
A prefix `-` of a vector passed both checkers too and did not build. It builds now: `-v` is `v * -1`.

```aitna
let trunk: Frame = frame(origin: (0, 0, 0), normal: (1, 0, 0))
m = shape {
  part a = cube(1)
  finish a with: texture(pattern: noise, pitch: 0.1, stretch: 4, frame: frame(origin: trunk.origin, normal: trunk.up))
}
```

## AF-399 — an axis word in `rotate(angle, x)` passes both checkers and does not build

**Kind:** the checkers accept what the kernel refuses · found with a crate for the page of `break` (2026-12-30)

**STATUS — FIXED (2026-12-30).** The axis of `rotate` is a vector or a Frame; another sort is `E-SORT` in both checkers and
both builds, with the repair for the word: "write `rotx(angle)` or `rotate(angle, (1, 0, 0))`". The same check covers
`rotate(0.25◌, 1)`, which turned about `(1, 1, 1)` with no message. A `let x = (0, 0, 1)` stays legal. `connect` of two
values that are no FrameSets had the same defect: the export stopped, and the checkers said nothing. It is `E-SORT` too.

```aitna
m = shape {
  part a = cube((1, 0.1, 0.1)) |> rotate(0.25◌, x)
}
```

## AF-522 — `planar(normal: …) on s` names one facet of a round wall

**Kind:** a selector that reads the tessellation · both kernels · found with AF-311 (2027-01-01)

**STATUS — OPEN.** A round wall has no flat face, but `∂` of this selector gives the outline of one facet of the mesh, and a cut runs round it:

```
t = shape {
  let s = cyl(0.1, 0.2)
  part p = s |> bevel(∂ (planar(normal: (1, 0, 0)) on s), radius: 0.005)
}
```

The width of that facet changes with the detail of the mesh.

**Proposed fix.** `E-ARG` when the outermost plane holds a facet of a curved face, with the text "a round wall has no flat face: write
`faces(s, normal: n)` for the whole wall". `edges.rs::outer_face` and `realize.py::_outer_face` find the plane.

## AF-311 — `faces(s, normal: …)` also takes the facets of a round wall

**Kind:** a selector that reads the tessellation · both kernels · found with the repair of `edges(direction:)` (2026-12-30)

**STATUS — FIXED (2026-12-31 for a `finish`, 2027-01-01 for geometry).**

**Geometry.** `map(faces(s, normal: …))`, `∂` of it and a cut on that rim take whole faces of the shape, in both kernels, and a curved wall is one
face (DECISIONS, "Building on a curved wall takes the whole wall"). A mesh records which facets sample a curved surface (the normal field).
A hull of curves and a soft blend only guess that record, so there the filter still reads each facet: the flat side of a hull must not be lost.
A filter that names no face stops the build and says why. Before, the part was absent with no message. For one day the filter took flat faces
alone. `flat_faces_only_probe` names its flat face with `planar` now, and its shape is the same.

**A `finish`.** It took each facet within 33°, so it painted a strip of a round wall. It paints whole faces of the shape now, and the
wall of a cylinder is one face (DECISIONS, "Paint by direction takes a curved face whole"). `anodized_valve_block` names the round
chamfer of its bore in twelve pieces; each of them takes the whole chamfer now, and the picture is the same. No program of the corpus
changes.

**What happens.** The filter takes each flat face whose normal is within 15° of the direction. The wall of a cylinder has no flat face,
but its mesh has 48 of them, so the filter takes four:

```
t = shape {
  let s = cyl(0.1, 0.2)
  part p = map(faces(s, normal: (1, 0, 0))) of { f: Surface -> f |> thicken(0.02) }
}
```

The part is four thin slabs side by side on the wall. The count changes with the number of facets, so it changes with the quality of
the mesh and not with the shape.

**Proposed fix.** The rule that `edges` has now: a filter takes a face of the SHAPE whole or not at all. The facets of one curved wall
are one face, and a curved wall has no single normal, so `normal:` does not take it. The call above then names no face, and the author
needs a message that says why. Each asset whose mesh moves is a golden to review.

## AF-310 — a `bevel` or a `round` stops at the end of one facet of a curve

**Kind:** a cut that is narrower than its source says · both kernels · found with the repair of `edges(direction:)` (2026-12-30)

**STATUS — FIXED (2026-12-31), in both kernels.** Where a facet of a curve is in the way, the cut moves the outline of the whole wall
(DECISIONS, "A cut moves the outline of a face of the shape"). The two pipes below get their whole width. The old repair, a short facet
whose end goes to the corner, is the fallback only.

**What happens.** A cut stops at the width where an edge of a face vanishes. That is right for a thin slab. A curve is a row of short
edges in the mesh, and where a boolean cuts a curve, one of them can be very short. The kernel then takes that piece for an edge of the
shape:

```
t = shape {
  let s = cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.15, 0, 0)))
  part p = s |> bevel(0.01)
}
```

The chamfer is 0.0009 wide, on ALL edges of the part, because the limit applies to the whole call. The bar and the cylinder have room for
0.01.

Three parts of the corpus stopped at a facet too:

| the part | in the source | built | the thinnest place of the shape |
|---|---|---|---|
| `scan_pylon_cluster`, `head_assembly` | 0.025 | 0.0018 | the crown stands 0.01 out of the yoke |
| `scan_pylon_cluster`, `dish` | 0.012 | 0.0020 | the wall of the bowl is 0.018 thick |
| `spaceship_patrol`, `hull_body` | 0.02 | 0.0084 | the nose stands at most 0.0375 out of a side of the spine |

It does not help the three parts of the table: a cut goes in from both sides, so each needs twice its width, and none had it. Their
source now has the width that is built.

## AF-312 — a cut beside a narrow strip of a curved wall folds the wall

**Kind:** a wrong surface · both kernels · found with a picture of AF-310 (2026-12-30)

**STATUS — FIXED (2026-12-31), in both kernels,** by the same change as AF-310. 240 random levers have the whole width on both sides of
the seam, with no fold and no message. Before, 15 of 240 had it. One limit stays: a cut that ends inside a curved wall, at the end of a
selection or where a seam gets flatter than 40°, keeps the old rule and its message (AF-482).

**What happens.** The bar is lower than the hub, so its corner ends inside the wall:

```
t = shape {
  part p = (cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) ∖ cyl(0.05, 1) |> round(0.01)
}
```

The corner of the bar is 0.001 from the end of one facet. That facet goes on above and below the bar, so none of its edges vanishes, and
the limit of the cut does not see it. The cut takes the strip between the corner and the end of the facet, and goes 0.009 past it. The
facet then lies on itself, with a part that looks inward: 0.003 of area in Rust, and two black marks in Blender. The mesh is closed, so no
gate reported it. The release 0.2.0 has the same fold, and its review has no row for it.

**How bad it looks.** The entry first said that the fold is almost out of sight in Rust. That was wrong. Beside the seam a thin strip stands
up to 1.1 mm outside the hub for a cut of 20 mm, and it is easy to see. No program of the corpus has such a face.

**What does not work.** The repair of AF-310 cannot be carried over: a point of the smooth edge that goes to the corner of the bar bends
the next facet out of its plane, and the cut then makes a larger and visible fold. A try in Rust showed this (2026-12-30).

## AF-320 — a name can read the value of another scope (Rust)

**Kind:** a panic, and a wrong shape with no message · Rust kernel · found 2026-12-30 by
`test_naming_law --rust --full` on `millipede_declared`

**STATUS — FIXED (2026-12-30),** RESEARCH "Move the scope with the expression". The defects are
older than 0.2.0. The Python kernel was correct.

1. **A layout with a name, moved below a binder.** `let row = linear(…) of { leg() }` and then
   `mirror(axis: x) of { row |> move((d, 0, 0)) }`. The kernel went to the scope of `row`, and
   read the `move` there too. In a shape body this was a panic. For a `row` at the top of the
   file it could be a wrong place: `d` was the one of the file, and not the one of the shape.
2. **A file-level `let`, when the shape binds a name that it reads.** With `let d = 5` and
   `let v = (0, 0, d)` in the file and `let d = 0.3` in the shape, `move(v)` moved by 0.3.
3. **The items of a file-level list of colours** read the shape in the same way.
4. **A named easing curve.** `let mine: Ease = bezier(k, 0, 1, k)` read the `k` of the shape,
   and a curve of an imported file did too.

## AF-415 — a `fn` with no call passes both checkers as a material

**Kind:** the checkers accept what the kernel refuses · found with the names of the standard library (2026-12-30)

**STATUS — DONE 2026-12-30.** A bare name of a `fn` is the call, if each param has a default (DECISIONS). Else it is `E-ARG` in both
checkers, and the message shows the call.

```aitna
fn paint(c: Vec): Material = material(base_colour: c)
m = shape {
  part a = cube(0.2)
  finish a with: paint
}
```

`aitna export glb` stops: "unbound name 'paint' (line 4)". `aitna check` has no diagnostic.

**Proposed fix.** `E-SORT` in both checkers: "`paint` is a function: write `paint(…)`".

## AF-393 — `edges(s, direction:)` takes the rim of a hole, and the cut of every edge becomes almost nothing

**Kind:** a silent wrong result · Rust measured, the reference read and not run · found by an author of round r60 (2026-12-30)

**STATUS — FIXED (2026-12-30).** A filter of `edges` takes an edge of the shape whole or not at all (op-sem, `edges`), and
`W-CUT-NARROW` names a cut that is built narrower than the text.

```
probe = shape {
  let raw: Solid = box((-0.03, -0.02, -0.015), (0.03, 0.02, 0.015)) ∖ cyl(radius: 0.004, height: 0.04)
  part block = raw |> bevel(edges(raw, direction: (1, 0, 0)), radius: 0.0008)
}
```

The author asks for a chamfer of 0.8 mm on the four long edges. The GLB has 0.069 mm. A radius of 2 mm gives 0.069 mm too. `check` says
OK, and `export` says nothing.

| the cut in the block | chamfer |
|---|---|
| no hole | 0.8 mm |
| a round hole, radius 4 mm | 0.069 mm |
| a hole with a rectangular section | 0.8 mm |

**Cause.** `edge_passes` in `rust/aitna-core/src/edges.rs` accepts an edge within 15° of the direction (`> 0.966`). The rim of a round hole is a
polygon, so some of its short sides pass. The clamp of `bevel.rs` is global: the shortest chosen edge sets the width for all of them.
`realize.py:2499` has the same limit of 15°.

**Way round it.** Make the chamfer first and the hole second: `(blank |> bevel(edges(blank, direction: …), radius: r)) ∖ bore`.

**Proposed fix.** The selector must not take a facet of a curved rim: a rim is one curve, and its direction is not constant. A review
warning is also necessary when the clamp makes a cut much smaller than the number that the author wrote.

## AF-394 — four faults of a mechanism that `check` accepts, and two of them have no message at all

**Kind:** checks that are not made · found with the lists of mistakes of `motion/` (2026-12-30) · the Python checker and the Rust CLI; the
Python review was not run

**STATUS — OPEN, untriaged.** `check` says OK for each one. The review ran at `--tier=animation`.

| the program | `check` | the review of the Rust CLI |
|---|---|---|
| `joint open = hinge lid -> a: angle in 0..1`, with no `to:` | OK | nothing |
| a hinged part that stands inside another part at rest | OK | nothing |
| `-> c = open`, where `open` is the name of a JOINT | OK | `E-DROP`: "dof frozen: unbound name 'open'" |
| `attach sphere(0.01) to: body.nothing` | OK | the build stops: the instance has no name |

**The second row.** A post, an arm and a stop; the stop has no relation to the arm:

```
t = shape {
  part post = box((-0.02, -0.02, 0), (0.02, 0.02, 0.12))
  part arm = box((-0.03, 0.021, 0.09), (0.24, 0.035, 0.11))
  part stop = box((0.06, 0.015, 0), (0.09, 0.045, 0.16))
  joint tilt = hinge arm to: (axis(segment((0, 0.04, 0.1), (0, 0, 0.1)))) -> a: angle in 0..1.3 rest: 0
}
```

The stop goes through the arm by 14.6 mm. With no joint, the review gives `W-OVERLAP` for the pair. With the joint, it gives nothing, and
`animate tilt pingpong` does not change that. This is the first half of AF-34, but `arm` and `stop` are not a jointed pair: the joint names only a line.

**Proposed fix.** `E-DOF` for a joint with no `to:`. `E-DOF-DRIVER` for the name of a joint too, not only for the name of its value. The name of
an anchor that a shape does not have is `E-NAME`, whatever the subject is. `W-OVERLAP` for a jointed part against each part that its joint does not name.

**What the last fix would report (measured 2026-12-30, on the corpus before AF-423).** AF-423 reports what a `rest:` value adds, and
not an overlap that is there as drawn, so the `stop` above still has no message. Overlaps at rest with one jointed part:

| what is excused | rows | models |
|---|---|---|
| a declared relation | 209 | 56 |
| the neighbour on the chain, and the part that holds the pivot, too | 76 | 20 |
| each `slide` and `travel` too | 44 | 17 |

To excuse each slide is too wide: it hides the ram of `stamp_press`, which stood 90 mm in the connecting rod. Two of the 42 rows that AF-423
does not have were read by hand, and neither is a part in the wrong place:

- `pin_lower` and `hatch` of `escape_pod_hatch`: the pin of the hinge in its own strap. The pivot line is the axis of the pin, and
  the strap is drawn with no bore.
- `mast_arm` and `jib_boom` of `harbor_crane`: two members of one steel frame. Each has a joint of its own, but all eight joints
  read `slew` about one axis, so no pair of them ever moves.

So a rule needs two more excuses: a part that lies on the pivot line, and two parts that keep their place to each other in each pose.

## AF-396 — `finish [a, b, c] with: m` paints only `a`

**Kind:** a silent wrong result · both kernels, measured (2026-12-30) · found by a look at the drafts of `motion/`

**STATUS — FIXED (2026-12-30):** each entry of the list gets the finish, and a list of materials repeats over it. DECISIONS, "A `finish` takes a
list of parts". Before: `finish [b, c] with: red` checks with no message in both checkers. The GLB has `b` in red and `c` in clay, and the
Blender reference does the same for two parts. The checkers read all the names of the list: an unknown one is `E-NAME`. So an author has every
reason to think that the list works. `aitna/gallery/stewart_platform.aitna` has `finish [cap, strip, screws] with: black`.

**Proposed fix.** Paint each part of the list, as `finish all` does for the shape. If that is not wanted, `E-SORT` with "write one `finish` for each part".

## AF-398 — six wrong values that `check` accepts, and one that only the Python checker refuses

**Kind:** checks that are not made, and a difference between the checkers · found with the lists of mistakes of `controls/` (2026-12-30)

**STATUS — FIXED (2026-12-30).** Each row is an error in both checkers now, but for `let wide: distance = n`: there
the author declares the conversion (DECISIONS, "A count is not a distance"). A computed `sqrt(x)`, `acos(x)` or `asin(x)` with no
value stops the build of the part in both kernels. `cube(acos(x))` wrote a file with no numbers in it, so the export has a last guard:
it writes no file with a value that is no number, whatever made the value.

**One number where a vector goes.** `inset(size: 0.4)` passed both checkers, and the build ignored the number: it took 0.8 of the face. It is `E-SORT`
now, with the repair `size: (0.4, 0.4)`. The idea to read one number as a square, as `cube` does, stays open: an error can get that meaning
later without harm. `texture(stretch: 2)` takes one number only, and a vector is `E-SORT`.

**The result of a `fn` follows the rule of a `let`.** `fn wheel(…): Solid` in `portal_harbor_crane` gave a Surface, and `fn course_strip(…): Surface`
in `speedway` gave a Solid. Both have the correct word now.

The report of 2026-12-30: each line stands alone in a shape. "Export" is the Rust CLI.

| the line | Python `check` | Rust `check` | the export |
|---|---|---|---|
| `param n: count = 2.5`, used by a `linear` | `E-CONSTR` | **OK** | writes 2 copies |
| `param lit: bool = 2` | `E-CONSTR` | **OK** | writes the file |
| `finish p.nothing with: red`, where the unit `p` has no such part | OK | OK | the finish is lost, with no message |
| `finish p.cover with: red`, where `p` is `quad(0.1) \|> double_sided(front: cover, back: inside) \|> thicken(0.002)` | OK | OK | the finish is lost: only `p.front` and `p.back` exist |
| `let wide: distance = n`, where `n` is a `count` | OK | OK | reads 4 as 4 m |
| `fn half(x: distance): Solid = x / 2`, not called | OK | OK | nothing; a call gives `E-SORT` at the caller |
| `part p = cube(sqrt(-1))` | OK | OK | stops: "math domain error" |

**Proposed fix.** The Rust checker takes the rule of the Python one for the first two rows. `E-NAME` for a part that a unit does not have, with the
names that it has. The sort after `:` of a `fn` is checked at the `fn`. `E-CONSTR` for a constant outside the domain of `sqrt`, `asin` or `acos`.

## AF-448 — the `animate` of a param inside a copy is lost

**Kind:** a clip that is empty, with no message · Rust; the Blender reference had a note for a material only · found with the
strike craft (2026-12-30)

**STATUS — FIXED (2026-12-30).** `own_clock_probe`, `rust/aitna-wasm/tests/nested_motion.rs`. See RESEARCH, "A param that a
unit animates is ONE channel of the assembly".

```aitna
gun = shape {
  param flex: ratio in 0..1 = 0
  part barrel = cyl(0.03, 0.2) |> move((0, 0, 0.05 * flex))
  animate flex pingpong period: 2
}
craft = shape {
  part hull = cube(0.4)
  part one = gun() |> move((0, 0, 0.5))
}
```

`gun` alone had 48 keys in 2 s, and `craft` had **no animation**, with no diagnostic. It was the same for a param that
drives a joint (`-> a = flex`) and for one in a material. AF-416 repaired the lines that name a joint.

**Still open:** the live view of the editor plays no channel of a copy, by a joint or by a param.

## AF-450 — the live view of the editor plays no motion of a copy

**Kind:** a view that differs from the export, with no message · editor and viewer · found with AF-448 (2026-12-30)

**STATUS — FIXED (2026-12-31).** `ide/test/browser/part-motion.test.mjs`, "each motion of a copy plays".

A shape that moves by itself stood still in the editor when another shape held a copy of it. It was the same for a joint,
a place, a size and a colour. The export had the motion (AF-416, AF-448).

The editor made its channels from the `channels` of the wire, which has those of the outermost shape alone. The
tables of the core had the copies already. The envelope of a compile now has `copies` beside the asset, with their
`channels` and `params`, and `withCopies` in `ide/shared/session-worker.js` puts them on the asset. The wire format does
not change.

A clock with a value was no clock before: a compile with `gun.flex = 0.7` gave no channel for it, so an export
that follows a paused view would lose the motion. The compile now lists each clock always.

## AF-451 — a ready-made instance of a module stops the export

**Kind:** `aitna check` accepts it and the build refuses it · Rust; the Blender reference built it · found with the test of
AF-448 (2026-12-30)

**STATUS — FIXED (2026-12-31).** `eval/programs/ready_made_probe.aitna`, `rust/aitna-wasm/tests/nested_motion.rs`. See
RESEARCH, "The harvest follows a `let` into the file that holds it".

```aitna
# kit.aitna
gun = shape { part barrel = cyl(0.03, 0.2) }
let g = gun()

# craft.aitna
import "kit" as kit
craft = shape { part one = kit.g }
```

`aitna export glb` stopped with "part `one` is lost: unsupported head 'gun'". It was the same for a layout
(`let row = linear(…) of { gun() }`), for a pipe on the instance, and for a `let` of a module that a module imports.

The checkers did not agree on the type of such a value either: Python has `Rigged` on a layout of a jointed shape, and
Rust left it out. Rust now has it too (`Sem::stamp_is_rigged`), and `import_equiv` holds it.

## AF-416 — the animation of a unit is lost when the unit is two levels down (Rust)

**Kind:** a clip that is empty, with no message · Rust only · found by the picture of `together/turrets-on-one-port` (2026-12-30)

**STATUS — FIXED (2026-12-30).** `rust/aitna-wasm/tests/nested_motion.rs`, `nested_motion_probe`. The cheatsheet says that a
sub-shape's own `animate` rides its instances.

The Rust kernel read the `animate` lines of the shapes that the outermost body names, and then took each joint of the
assembly whose name has the same END. So it had a second fault: with `part q = u()` and `part r = w()`, where `w` has
a joint of the same name and no `animate` line, `r` moved too.

The compile now puts the line on the joint, as the Python kernel does, and each instance copies its joints. Depth, the
scope of a module, a layout and a choice of a shape then need no rule of their own.

No gate saw it, because no program of the corpus had an animated unit at depth two. No committed model changes.

**The finding, as filed:**

```
u = shape {
  part b = cube(0.1)
  part a = cube(0.1) |> move((0, 0, 0.11))
  joint j = spin a to: (axis((0, 0, 1))) -> t: angle in 0..tau rest: 0
  animate j loop period: 2
}
m = shape {
  part p = u()
}
s = shape {
  part q = m()
}
```

| the file ends with | the GLB of the Rust CLI |
|---|---|
| `m`, one level above `u` | 48 keys in 2 s |
| `s`, two levels above `u` | **no animation** |

An `attach`, a `linear` or a param that picks a shape makes no difference: each one works at one level. The Blender reference finds the
channel at both levels (`evaluator.assembly_animations`).

**Cause.** `anim.rs`, the function whose comment says "A sub-shape's own `animate` rides its instance", reads the `animate` lines of the direct
sub-shapes only.

**Proposed fix.** Go down through all levels, as the reference does.

---

## AF-452 — a flat profile on a curved rail that starts straight up can stand edge-on, and nothing says so

**Kind:** a proposal for a diagnostic · found with the frame law of a sweep (2026-12-29)

**STATUS — OPEN, not built.** It waits for a count that is larger than one design.

A profile with no quarter-turn symmetry, for example a ribbon, needs the right side toward the bend. On a rail that starts
level, "Y is up" tells the author which side that is. On a steep start the author sees the section from above, and the bend
comes later. The digits of the `speedway` show the cost. One function draws each stroke in the XZ plane. A digit
that starts sideways was right, and a digit that starts straight up stood edge-on to the reader.

**Proposal.** A `W-` for a sweep with a curved rail, a steep start, a profile that a quarter turn changes,
and no `twist:`.

**The count over the corpus** (364 files, 9058 sweeps, 6808 of them on a curved rail, 2317 of these with a steep start). Only
four authored `sweep` calls have such a profile, in three files:

| File | The call | Was it right as written? |
|---|---|---|
| `speedway` | the stroke of the painted digits, 330 copies | no: it is now drawn flat and stood up |
| `neon_loop` | the deck | no: its profile is now drawn along Y |
| `segment_fields_probe` | the ribbon `fin` | yes |

The other profiles there are a disc, an annulus, a square, or an n-gon that is a thin bar. So the
warning would find two real defects, both made by the change of the frame and not by an author.

`W-FRAME-JUMP` finds the digits: one line made steep and flat starts. It does not find a single ribbon.

**Work-around.** State the direction with `up:`, or draw the rail in the z = 0 plane and turn the result.

---

## AF-453 — a `sweep` of a solid and a `sweep` along a direction pass both checkers

**Kind:** two checks that are not made · both kernels · found with the page "Sweep along a path" (2026-12-30)

**STATUS — HALF FIXED (2026-12-30).** `sweep(cube(0.05)) along mast` is an `E-SORT` in both checkers now. **OPEN:**
`sweep(quad(0.05, 0.05)) along (0, 0, 1)` has no diagnostic, and the export stops: "expected geometry, got a vector". An author means
`segment((0, 0, 0), (0, 0, 1))`.

**Proposed fix.** `E-SORT` in both checkers: a rail is a path or an edge set.

## AF-413 — `(quad(…) |> rotz(…)) on face` is legal in Rust only, and paints the whole part

**Kind:** the two parsers disagree, and a finish goes to the wrong place with no message · found with the crate of the
showcase (2026-12-30)

**STATUS — REPAIRED on `feat/decal-any-shape` (2026-12-30).** The entry closes when that branch lands.

```aitna
let white: Material = material(base_colour: (0.72, 0.7, 0.62), roughness: 0.6)
m = shape {
  part b = cube(1)
  surface front = planar(normal: (0, 1, 0)) on b
  surface dash = (quad(0.05, 0.3) |> rotz(0.125◌)) on front @ (30%, 50%)
  finish dash with: white
}
```

The Python parser refuses the `on` after the bracket (`E-PARSE`). `aitna check` has no diagnostic, `aitna review` has no
`finish_errors`, and the GLB has a white cube with no decal. A union, `(quad(0.2) ∪ disc(0.15)) on front`, does the
same. A plain `polygon(…) on front` gives `E-CAP` in both.

**Proposed fix.** Accept each flat shape as a mark: the mask of a decal needs only an inside test, and an arrow or a
stencil letter needs `polygon`, `∪` and `rotz`. Until then, `aitna check` refuses an `on` after a bracket, as the Python
parser does.

## AF-397 — a picture on a part is mirrored on three sides in the GLB

**Kind:** a silent wrong picture · the Rust GLB only, the Blender reference is correct · found with the letter F (2026-12-30)

**STATUS — DONE 2026-12-30.** Held by `the_box_unwrap_mirrors_no_side` (`texbake.rs`) and `rp_picture_sides` (render
parity). Blender also read a repeated picture from another corner; both read it from the corner of the box now.

```aitna
m = shape {
  part b = cube(0.2)
  finish b with: material(base_colour: texture(image: "F.png"))
}
```

Seen from outside, the F reads backwards on `-X`, `+Y` and `-Z`. It is correct on `+X`, `-Y` and `+Z`. A cylinder shows the
same on the same sides. Blender shows no mirrored F; on the two caps its F has a quarter turn, and the GLB has none. Under `uv: chart` a
flat face is correct in both. `texbake::box_uv` drops one axis of the position and does not read the sign of the normal.

**Proposed fix.** Flip `u` on the three sides, as the image node of Blender does, and give the caps one direction in both.
Add an image that is not symmetric to the render-parity gate: no picture of the corpus shows the defect.

## AF-321 — an edit in the browser can change a number of another scope

**Kind:** a wrong edit of the source with no message · both kernels, `rewrite.rs` and
`rewrite.py` · found 2026-12-30 by a check of the readers that AF-320 left open

**STATUS — FIXED (2026-12-30).** `grammar_freeze/rewrite_ref.py` (`scope_cases`) and
`grammar_freeze/edit_ref.py` hold the cases, and the Rust tests compare both kernels on them.

1. **A name was followed into the wrong scope.** With `let d = 5` and `let v = (0, 0, d)` in the
   file and `let d = 0.3` in the shape, a drag of `cube(d) |> move(v)` changed the 0.3.
2. **Only a `let` hid a name.** For a `param d`, a part `d` or a closure parameter `d`, a drag of
   `move((0, 0, d))` changed the `let d` of the file. The edit now refuses, as it does for each
   name that has no literal.
3. **An operand could leave the closure that binds its names.** With a `let d` in the file,
   `name_operand` on `cube(d)` in `of { d: index -> … }` made a `let` that reads the `d` of the
   file. The edit now refuses. With no `let d` in the file, the checker refused it before.

## AF-322 — a value with the name `x`, `y` or `z` was a number for the checker

**Kind:** a false error · both checkers · found 2026-12-30 with the check of AF-321

**STATUS — FIXED (2026-12-30).** The checker refused this file, and `aitna compile` built it:

```
let z: Solid = cube(1)
s = shape {
  part p = z |> move((1, 0, 0))
}
```

The message was "`move` moves a shape, a path, a surface or a frame, not a number". `infer_name`
(`sem.rs`) and `_inf_Name` (`checker.py`) returned a number for these three names before they
looked for a declaration, because `axis: x` is written so. A declaration now wins. The `axis` of
a `mirror` stays the word, also beside a body or a DOF with that name. No diagnostic of the 1259
`.aitna` files of the repository changed.

## AF-395 — the clip of a freed `ratio` joint ignores its rail

**Kind:** a silent wrong motion · both kernels, in 0.2.0 · found with the page of the joints (2026-12-30)

**STATUS — FIXED (2026-12-30).** Operational semantics, "DOF units by sort".

`slide a to:(segment((0, 0, 0), (0.27, 0, 0))) -> s: ratio in 0..1 rest: 0` with `animate` moved by 1 m and
not by 0.27 m. A hinge with `ratio in 0..0.5` turned by 0.5 rad and not by half a turn. The joint row scaled the rest
value by the rail, and it did not scale the domain or the `over` range. The pose slider of the IDE and the
reachable range of `W-CLASH` read the same domain.

The row now has one factor, `dof_scale`, and all of them take it. An instance with a scale multiplies it. Five corpus
clips change: `beam_scanner`, `desk_drawer_front`, `escape_pod_hatch`, `hydraulic_ram`, `stamp_press`.
`joint_travel.rs` measures the travel against the rail, and compares each `ratio` joint with its twin in metres or radians.

The same change repairs three more:

1. A `distance in 0..rail` domain read the DEFAULT of the param `rail`, also when the build had another value.
2. The clip of a slide in an instance with a scale did not take the scale.
3. A range with no width, or one that goes down (`over 1..0`), became `0..tau`.

**What the review now finds in the corpus.** `beam_scanner`: the scanner goes through `post_right`. `airlock_keypad`
and `keypad_grid_probe`: each key sinks 10 mm into a panel that has no pocket. `conveyor_segment`: the carrier goes into the
far roller. These were faults of the assets, and they are REPAIRED. Two of them came from one trap: DOF 0 is the place of the
part and not the start of the rail. The cheatsheet says so at `slide` now. **OPEN:** the range that covers a rail from
its middle, `ratio in -0.5..0.5`, is correct and gets a `W-RANGE`.

**A value that leaves its domain in motion** (found here, since AF-31). With `param u: ratio in 0..1` in `link`,
`map(count: 8) of { i: index -> link(u: phase + i / 8) }` and `animate phase loop`, `aitna check` says OK. The export
refuses with `E-CONSTR` and writes no file (since AF-395; before, it wrote a file that stood still and said nothing). The
message does not say that the value comes from the clip. **OPEN:** `check` compares the range of each channel, through the
arguments of an instance, with the domain that receives it.

## AF-309 — an `over` range reads the default of a param, and not its value

**Kind:** a wrong motion with a slider value · both kernels · found with AF-395 (2026-12-30)

**STATUS — OPEN.**

`animate j over 0..rail`, with `--params '{"rail": 0.5}'` and a default of 0.27, moves by 0.27. `shape_animations`
evaluates the `animate` line in an environment of defaults, in both kernels. Without `over`, the domain of the joint is
correct since AF-395. Operational semantics §9.3 says that a slider value reaches every key.

**Proposed fix.** Evaluate the `animate` lines with the params of the build. For an instance, use the
arguments of the instance.

## AF-410 — two equal circles overlap when one of them is turned

**Kind:** a limit of the sampled curves · both kernels · found with the inlaid table (2026-12-30)

**STATUS — OPEN, untriaged.** A `disc`, a `cyl` and a `sector` have 48 straight sides to the turn at every size.
Two parts that meet on one circle fit only when their sides stand at the same angles. An array of cells inside
another array turns them:

```aitna
x = shape {
  part field = cyl(0.24, 0.002)
  part border = (cyl(0.28, 0.002) ∖ cyl(0.24, 1)) |> rotz(deg(3.75))   # W-OVERLAP, 0.5 mm deep
}
```

The sides also show on the rim of a table: 48 sides on a radius of 0.3 m are 39 mm long. `aitna export` has no
option for a finer circle.

**In the table.** `wheel` is a `fill(catmull([…]))` through 24 points of the circle, with 240 sides, and the
pieces have a gap of 0.1 mm. A spline through 12 points misses the circle by up to 0.3 mm, so it is not enough.

**Proposed fix.** The exact curves of `agent-plans/2026-08-01-resolution-invariant-denotation.md`, or, before
it, a number of sides that follows the radius.

## AF-411 — `I-HIDDEN` says that a ring hides the disc in its hole

**Kind:** a wrong advisory · review · found with AF-410 (2026-12-30)

**STATUS — OPEN, untriaged.** The program of AF-410 also gives: "part 'field' is fully enclosed inside
'border' — invisible, wasted geometry". The field fills the hole of a flat ring, and its top and its bottom are
in the open.

**Proposed fix.** Not studied. The overlap of 0.5 mm puts each vertex of the disc inside the ring, and the rule
seems to ask only the vertices. The middle of each face can answer it.

## AF-412 — a union under an uneven scale and a turn is lost in the next boolean

**Kind:** a part that is lost, with a message that names no cause · Rust realizer · found with the inlaid table
(2026-12-30)

**STATUS — OPEN, untriaged.** A flat union, made deep with `scale((1, 1, 60))` and turned by 45 degrees, cuts a
pocket. The export says "boolean operand a is not a closed oriented surface (a directed edge is used twice)" or
"self-intersects". It depends on the numbers: 55 of 124 unions of the same five leaves failed.

**The cause.** `realize.rs::authored_frame` runs a turned boolean in its own frame, where shared planes are
exact, only when the matrix is a similarity. The uneven scale is not one, so the union of the leaves runs in the
turned frame. There the two leaves do not agree on the plane of their top, and the result has folds of one f32
step. DECISIONS says "an uneven scale realizes in place".

**Work-around.** Scale each operand, not the union: `deep(a) ∪ deep(b)`. All 124 then pass.

**Proposed fix.** A matrix with orthogonal columns is `R · D`, a turn and an uneven scale. `D` can stay inside
the boolean, as the even scale does. `R` is then the pose.

## AF-425 — a component cannot take a colour that its user chooses, unless it lists each option again

**Kind:** a gap in named choices · found with the inlaid table (2026-12-30)

**STATUS — OPEN, untriaged.** The table has `param inlay: Vec3 in <deep_purple, fresh_purple, aged_purple,
wine_red, padauk> = deep_purple`. Four components use that colour, each with a grain of its own, so each needs it
as a param. `param wood: Vec3 = deep_purple` is `E-DELIM`: a param that picks a `Vec3` needs a choice set. The
same list of five names stands five times in the file, and a sixth wood needs five edits.

**Options.** (a) A param of a component with no choice set takes any `Vec3`, `Material` or `Solid`, and the editor
shows no control for it. (b) A name for the set: `let woods = <deep_purple, fresh_purple>` and `param wood: Vec3 in woods`.

## AF-446 — Blender's boolean returns an open mesh, and the review names it as an overlap

**Kind:** a wrong mesh with no message · Python kernel · found with the inlaid table (2026-12-30)

**STATUS — OPEN, untriaged.** `slice ∩ cutter(…) ∖ cutter(…)`, where the cutter is a `weld` of a vine, leaves, a flower
and a tall leaf, was right at 13 of 15 angles of the ring. At the other two the result had 22 edges with
one face and lost 4 % of its volume. The review said only that the line enters a leaf by 0.16 mm. The Rust kernel
gives the same volume at each angle.

The maple line of a leg gave a second case. `ring ∖ (curl ∪ leaf ∪ leaf ∪ bud ∪ knot)` came back at one of the four
legs with 2.5 times its volume: Blender did not make the cut, and it gave no error.

**Work-around.** One cut for each piece, and no cutter face through the vertices of a curve.

**A third case (2026-12-30).** The sprig of a leg is `curl ∪ blade ∪ blade ∪ bud ∪ knot`, turned to a face of the
leg. All five ended in the same two planes. The union had 48 open edges, and the inlay lost 37 % of its volume.
It showed only in the default size, and only after main built a `weld` in its own frame. No message named it: the
mesh gate found it. Work-around: each piece has its own depth, so no two ends share a plane.

**Proposed fix.** `_boolean` in `aitna/bpy/realize.py` tests the result for open edges, as `csg::boolean` does in Rust,
and says so.

## AF-424 — a hole in a bracket with soft edges stops the build

**Kind:** a build error on a correct program · Rust only, also in the release 0.2.0 · found with an L-bracket (2026-12-30)

**STATUS — FIXED for 99 of 100 random brackets (2026-12-30); the rest is OPEN.**

```
t = shape {
  let l = box((0, 0, 0), (0.06, 0.04, 0.005)) ∪ box((0, 0, 0), (0.005, 0.04, 0.05))
  part p = (l |> bevel(0.0015)) ∖ (cyl(0.004, 0.1) |> move((0.035, 0.02, 0)))
}
```

Both checkers accept it, and Blender builds it. The Rust kernel said "boolean operand a self-intersects".

**Three causes.**

1. **The crossing test rounded** (`csg.rs::edge_through`). A corner of the bevel is on the line of an edge of another face. The two touch,
   and the float signs said that they cross. `goes_through` now proves each hit in exact arithmetic.
2. **An inner corner moves into the face** (`bevel.rs`, "the region's own triangles"). The bevel keeps the triangles of a face and moves
   their points. At the inner corner of an L the outline then goes across those triangles. The code looked for that on a face with a hole
   only. It now looks on each face with an inner corner, and makes new triangles where they cross.
3. **A union leaves points on a flat face.** A point inside the face stays while the outline goes past it. A point on an edge can be on the
   new side of an ear, and the rest of the face then folds (`bevel.rs::ear_clip`). Both cases get new triangles.

Of 900 random brackets (an L, a U, a corner of three plates, a slot, each at two cuts and three poses) 342 failed before and 7 fail now.
`rust/aitna-core/tests/bracket_bevel.rs` holds three brackets at twelve sizes.

**What is left.**

- 5 of the 7 are U-shapes ("a directed edge is used twice", one time "self-intersects"): the union leaves a
  point on the vertical edge of a corner, and the bevel does not move that point. `(cube((0.074, 0.09, 0.0072)) ∪ box((-0.037, -0.045, 0), (-0.0298, 0.045, 0.14)) ∪ box((0.0298, -0.045,
  0), (0.037, 0.045, 0.14))) |> bevel(0.0003)`, and then a hole.
- 2 of the 7 are slots ("self-intersects"): `((cube((0.293, 0.054, 0.29)) ∖ box((-0.293, -0.0135, -0.0725), (0.293, 0.0135, 0.29))) |>
  round(0.0137) |> rotx(1) |> move((0.1, 0.2, 0.3))) ∖ cube(0.013)`. The wall is 0.0135 thick, so the kernel makes the cut 0.00675
  (`W-CUT-NARROW` says so), and the two rounds meet in the middle of the wall. The end face of the slot keeps a triangle with no area: its
  third corner is on its long edge. The rounding of the turn makes it cross its neighbour. A flip of that long edge would remove it.

**4. A cut of half a plate or more (repaired after the three).** `(cube((0.1625, 0.1054, 0.0258)) |> round(0.01548)) ∖ cyl(0.004, 2)`
stopped with "self-intersects", also in the release 0.2.0. The cut is built as half the plate, so the face on the side has no height. Its
points stayed as pairs at one place, with empty triangles between them. `bevel.rs` now joins them. Of 200 random plates 9 failed, and none
fails now. Six programs of the corpus lose empty triangles, and their volumes are the same.

## AF-330 — a layout of round decals shows smears in the GLB

**Kind:** silent wrong output · Rust exporter · found with a table of shapes, hosts and consumers (2026-12-29)

**STATUS — DONE 2026-12-29.** Held by `dist_mark_probe`, and `each_mark_of_a_layout_shows_on_a_face_of_two_triangles` (`decal.rs`).

```aitna
probe = shape {
  let red: Material = material(base_colour: (0.8, 0.05, 0.05), roughness: 0.4)
  part h = box((-0.5, -0.5, 0), (0.5, 0.5, 0.1))
  surface f = planar(normal: (0, 0, 1)) on h
  surface m = grid(rows: 1, cols: 2, spread: (0.3..0.7, 0.5..0.5)) on f of { disc(0.1) }
  finish m with: red
}
```

**Why.** The GLB held one raster of one mark, and each corner of the face took the UV of the mark that was
nearest to it. A flat face is two triangles, so the picture ran across the face between the marks.

## AF-331 — a layout of any other flat shape paints the whole part, or nothing

**Kind:** silent wrong output · both kernels · found with a table of shapes, hosts and consumers (2026-12-29)

**STATUS — DONE 2026-12-29.** Held by `mark_shapes` (`fan`, `band`).

```aitna
probe = shape {
  let red: Material = material(base_colour: (0.8, 0.05, 0.05), roughness: 0.4)
  part h = box((-0.5, -0.5, 0), (0.5, 0.5, 0.1))
  surface f = planar(normal: (0, 0, 1)) on h
  surface m = grid(rows: 1, cols: 2, spread: (0.3..0.7, 0.5..0.5)) on f of { ngon(6, 0.1) }
  finish m with: red
}
```

**Why.** A mark was a `disc` or a `quad` in three places that did not agree. The type of the body decided the
layout, so another shape was a bank of seats, and the finish then named the host. `aitna check` gave no row.

## AF-332 — one decal on a wall draws a stripe on the far side

**Kind:** silent wrong output · Rust exporter · found with a table of shapes, hosts and consumers (2026-12-29)

**STATUS — DONE 2026-12-29.** Held by `a_wall_shows_its_marks_and_nothing_between_them` (`decal.rs`).

```aitna
probe = shape {
  let red: Material = material(base_colour: (0.8, 0.05, 0.05), roughness: 0.4)
  part h = cyl(0.3, 0.8)
  surface f = cylindrical(axis: (0, 0, 1)) on h
  surface m = quad(0.2, 0.12) on f @ center
  finish m with: red
}
```

**Why.** The UV of a corner was its distance along the tangent of the mark, and that distance is 0 again on the
opposite side of the wall. `reactor_drum_label` had the stripe.

## AF-333 — a picture on a flat face is mirrored

**Kind:** silent wrong output · both kernels · found with a table of shapes, hosts and consumers (2026-12-29)

**STATUS — DONE 2026-12-29.** Held by `a_decal_shows_its_picture` (`export_glb_cmd.rs`), whose old numbers held the mirrored picture.

```aitna
probe = shape {
  let red: Material = material(base_colour: (0.8, 0.05, 0.05), roughness: 0.4)
  part h = box((-0.5, -0.5, 0), (0.5, 0.5, 0.1))
  surface f = planar(normal: (0, 0, 1)) on h
  surface m = quad(0.4, 0.3) on f @ center
  finish m with: material(base_colour: texture(image: "letter.png"))
}
```

**Why.** A note asked for a flip on a flat face, and the chart is right-handed there. No picture of the corpus
shows it: each one is symmetric, or its file is absent.

## AF-334 — the marks of a `ring` do not turn when they overlap

**Kind:** silent wrong output · both kernels · found with a table of shapes, hosts and consumers (2026-12-29)

**STATUS — DONE 2026-12-29.** Held by `mark_shapes` (`bars`).

```aitna
probe = shape {
  let red: Material = material(base_colour: (0.8, 0.05, 0.05), roughness: 0.4)
  part h = cyl(0.3, 0.8)
  surface f = cylindrical(axis: (0, 0, 1)) on h
  surface m = ring(count: 3, radius: 0.05) on f of { quad(0.2, 0.06) }
  emboss m depth: 0.01 with: red
}
```

**Why.** Marks that overlap go through one arrangement, and that path did not read the turn of the layout. The
same marks turned correctly as soon as they did not touch.

## AF-335 — `(a ∖ b) on f` parses in Rust and is refused in Python

**Kind:** two parsers disagree · Python reference

**STATUS — DONE 2026-12-29.** Held by `clause_after_paren` in `same_source_equiv.py`.

GRAMMAR_SPEC §3.6 lets a value in parentheses take the clauses of a call. The Python parser took them
after a name in parentheses only, and not after an operator form or a pipe. The error was `E-PARSE` at `on`.

## AF-336 — a `finish` of a mark on a curved host paints nothing

**Kind:** silent in `check` and `export`, a row in the review only · both kernels

**STATUS — DONE 2026-12-29.** Held by four cases of `run_tests.py` ("has no flat development") and by
`a_decal_that_has_no_flat_host_fails_the_export`.

```aitna
probe = shape {
  part h = cone(0.4, 0.8)
  surface f = conical(axis: (0, 0, 1)) on h
  surface m = disc(0.1) on f @ center
  finish m with: material(base_colour: (0.8, 0.05, 0.05))
}
```

It is `E-CAP` now, as it is for `emboss`. The checker refuses `conical`, `spherical` and `tubular`, and
the build refuses the other hosts (a part that is a sheet). How a mark lies on such a host is an open question.

## AF-337 — a decal has the metal, the roughness and the light of its host in the GLB

**Kind:** wrong output · Rust exporter

**STATUS — DONE 2026-12-29.** Held by `a_decal_has_its_own_metal_light_and_bump` and by the render
gate (`rp_decal`).

The GLB wrote the colour of a decal, and the host gave the other channels. So paint on a steel plate
looked like dark metal, and a decal with `emission:` gave no light. The export writes a raster for each channel
that differs. The mean difference from the Blender render went from ΔE00 3.25 to 0.71 for
`warning_placard`, and from 7.44 to 0.35 for `rp_decal`.

## AF-417 — a bare `name = cube(1)` in a shape gets only a parse error from the Rust checker

**Kind:** a message with no repair · Rust · found with the page of the errors of names (2026-12-30)

**STATUS — OPEN, untriaged.**

```
s = shape {
  part b = cube(1)
  body_two = cube(0.1)
}
```

| checker | message |
|---|---|
| Python | `3:3 E-BIND bare assignment 'body_two = …' — use let/fn/part` |
| Rust | `REJECT (3:3) — parse error: expected one of a keyword, an operator or delimiter` |

It is the usual mistake of an author from OpenSCAD or Python. **Proposed fix.** The Rust parser gives `E-BIND` with the same repair.

## AF-418 — `slide p to: route` gives no `I-TRAVEL` when `route` is a name

**Kind:** a name changes the result · both checkers · found with the page of the errors of motion (2026-12-30)

**STATUS — OPEN, untriaged.**

```
s = shape {
  part base = cube(0.02)
  let route: Path = catmull([(0, 0, 0), (0.1, 0.05, 0), (0.2, 0, 0)])
  part rail = sweep(disc(0.001)) along route
  joint go = slide base to: route -> s: ratio in 0..1 rest: 0
}
```

Both checkers say OK. With `to: (catmull([(0, 0, 0), (0.1, 0.05, 0), (0.2, 0, 0)]))` in place of the name, both give `I-TRAVEL`. A slide on a curve moves
straight, so the author sees a wrong motion and no reason. **Proposed fix.** The rule reads through a `let`, as the naming law says.

## AF-419 — the review moves a joint that the clip leaves still

**Kind:** a wrong advisory · both kernels · found by the test of the page "animate" (2026-12-30)

**STATUS — FIXED (2026-12-30).**

`param b: angle in 0..tau` beside `joint raise = … -> b: angle in 0..1.4`, with `animate b loop`: the line drives the
param, and `I-ANIM-NAME` says so. The review gave the joint the value of the param, and reported `W-CLASH` for a pose
that no clip has. At the standard tier, `W-SEAT` and `I-CARRY` took the still hinge for an animated one.

The review had rules of its own for the joint of a channel, older than AF-304. The pose plan now reads the joint
that the clip reads (`anim::resolve_channels`), and the list of the standard tier follows the same order: joint, param,
DOF. No advisory of the corpus changes.

## AF-422 — `W-SEAT` measures from the middle of the axis segment, and not from the line

**Kind:** a false report · `aitna review` · found with the eval round r61 (2026-12-30)

**STATUS — OPEN, untriaged.** Assigned to the work on joints.

```
wheel_test = shape {
  part axle_box = cube(0.05)
  part wheel = cyl(0.05, 0.02) |> move((0, 0, 0.0355))
  joint turn = spin wheel to: (axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in 0..tau rest: 0
}
```

`aitna review --tier=animation` gives `W-SEAT`: "about an anchor 0.45 away from the part". The line goes through the middle of the wheel. With
`segment((0, 0, 0), (0, 0, 0.05))`, which is the same line, there is no message. 0.45 is the distance from the point `(0, 0, 0.5)`, the middle of the
segment, to the box of the wheel. Three of the 12 programs of r61 got the false report. **Proposed fix.** For a hinge and a spin, measure the distance from
the infinite line to the box of the part.

## AF-423 — the review does not report a part that stands inside another one at its `rest:` pose

**Kind:** a report that is not made · `aitna review` · found with the eval round r61 (2026-12-30)

**STATUS — OPEN, untriaged.** Assigned to the work on joints.

```
arm_test = shape {
  part post = cube((0.1, 0.1, 0.2))
  part arm = box((0.0601, -0.02, 0), (0.4, 0.02, 0.04))
  part stop = box((0.3, -0.05, 0.1), (0.35, 0.05, 0.3))
  joint lift = hinge arm to: (axis(segment((0.06, 0.03, 0.02), (0.06, -0.03, 0.02)))) -> a: angle in 0..1 rest: 0.5
}
```

At rest the arm goes through the stop. The table says what `aitna review --tier=animation` reports for the arm and the stop:

| | no `animate` | `animate lift pingpong period: 2` |
|---|---|---|
| `rest: 0.5`, inside the stop | nothing | nothing |
| `rest: 0`, clear of the stop | nothing (the pose at rest is clear) | `W-CLASH` at lift ≈ 0.33 |

The same two solids in the same relation with no joint give `W-OVERLAP`. In r61 the lid of a music box turned down through the box at rest, and the
review was silent. (The review also does not measure the two parts of one joint: AF-34.) **Proposed fix.** Measure the overlap at the pose at rest for a
part with a joint too, and report `W-OVERLAP` with the name of the joint.

## AF-426 — a sort name that does not exist passes both checkers

**Kind:** a check that is not made · both checkers · found 2026-12-30 with the arguments of a `fn`

**STATUS — FIXED (2026-12-30).** `E-SORT` in a `let`, a `fn` and a binder, with the nearest sort. Of the 1,389 files one had such a name:
`camo_supply_crate` wrote `Colour` for `Vec3`. The case of a sort has no meaning now, as the cheatsheet says: `let a: solid = 3` had no check.

```
fn half(n: Foo): Scalar = 1
s = shape { part a = cube(half(sphere(1))) }
```

Both checkers accept `n: Foo`. `ann_type` gives `Any` for a name that it does not know, so `n` takes each
value, and the argument has no sort check. `n: Vector` for `Vec3` does the same. For a `param`, an
unknown kind is `E-SORT`.

**Proposed fix.** `E-SORT` at the annotation of a `fn`, with the nearest sort name. Measure first how
many programs of the corpus have such a name, also in a `let` and in a closure binder.

## AF-427 — `finish p.inner.y` paints all of `p`

**Kind:** a wrong result with no message · found 2026-12-30 with `finish p.nothing` (AF-398)

**STATUS — FIXED (2026-12-30), in both kernels.** The target is `["subpart", "p", "inner__y"]`. The same change repairs `finish q.inner`, where `q` is
an array and `inner` has parts of its own: it painted nothing, with no message.

```
red = material(base_colour: (1, 0, 0))
v = shape { part y = cube(0.3) }
u = shape {
  part body = cube(1)
  part inner = v()
}
a = shape {
  part p = u()
  finish p.inner.y with: red
}
```

The Rust CLI paints `p__body` and `p__inner__y`. `finish_target` in `compile.rs` reads one member of a name,
and each other target gets the paint of its first name. The Blender build is not measured.

**Proposed fix.** Read the path of members: the target is the part `inner__y` of `p`. Until then, refuse a
target with two members, because `finish p.inner` is legal and paints less.

## AF-428 — `linear(…) of f` passes the check and stops the export

**Kind:** a check that is not made · both checkers · found 2026-12-30 with the default values of a `fn`

**STATUS — FIXED (2026-12-30).** `of` takes a block or a written list, and only `scatter` takes one bare element.
`of w`, `of cube(1)` and `of kit` (a `let` that holds a list) passed both checkers for `grid`, `linear`, `ring`,
`radial`, `place`, `map`, `mirror` and `chain`, and so did `map(…) of [a, b]`. The export then stopped. Now each one
is `E-ARG`, with the correct spelling in the text. No program of the corpus had the form.

## AF-440 — the inside corner of a `round` is sunk in Rust

**Kind:** wrong form, visible, silent · Rust · found with the pictures of AF-310 (2026-12-30)

**STATUS — REPAIRED (2026-12-30).** The corner takes a smooth surface through its three arcs (`bevel.rs::Patch`), and its points are those
of Blender to 1e-3 of the width. The largest distance of the part below is 0.00005 for `round(0.02)`.

```aitna
s = shape {
  part p = (cube((0.2, 0.2, 0.2)) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.2, 0, 0)))) |> round(0.02)
}
```

**REPLACED for flat faces (2027-01-01).** A `round` fills the inside edges first now, so this corner is a part of a torus in both kernels
(DECISIONS, "`round(r)` fills the inside edges first"). `Patch` stays for the corners that the decision lists.

**What happened.** At the corner where two outer edges and one inner edge meet, Rust joined the three round strips with a star of flat
triangles. The middle of the star lay deeper than the strips, so a crease showed, with smooth normals too. Blender has a smooth patch.

**How far.** The two surfaces were at different places, and not only cut into other triangles. The largest distance was 0.0039 for
`round(0.02)` and 0.0020 for `round(0.01)`: one fifth of the radius. At a corner of three outer edges it was 0.0001, so only
the mixed corner was wrong.

**Why the mesh gate did not see it.** The gate compares the volume, the box and some probes of each part. The volume of one such corner
grows with the third power of the radius. The part above differed by 1.5e-4 of its volume with `round(0.02)`, which is over the tolerance
of 1e-4, but by 2e-5 with `round(0.01)`. Two parts of the corpus were over the tolerance, `chamber_4` and `chamber_5` of
`nautilus_ornament`. The gate had them in its list of known differences with another cause. The repair removes both rows.

## AF-429 — `I-HIDDEN` calls a visible rod enclosed when it stands between two arms of one part

**Kind:** a false report · both kernels · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

```
frame_with_rod = shape {
  part beams = weld(box((0.05, 0, 0), (0.07, 0.1, 1)), box((-0.07, 0, 0), (-0.05, 0.1, 1)))
  part rod = box((-0.06, 0.04, 0.4), (0.06, 0.06, 0.42))
}
```

The rule asked where the VERTICES of the part are, and the eight of the rod are in the two beams. Now the surfaces of the
two parts must not cross either. 14 rows leave the `animation` review of the corpus, in 8 files, and no row is new.

## AF-430 — `compile` and `realize` build a program that `check` refuses

**Kind:** a wrong success · `aitna compile`, `aitna realize` · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

`param s: Scalar = 1` is an `E-SORT`, and `realize --json` gave a mesh and exit code 0. `export glb` refused it. A FILE
argument now gives `error` and the rows of `check` in `errors`, and exit code 1. Each other error of the whole file gives
exit code 1 too. A DIRECTORY argument is the batch of the differentials: the corpus holds four programs that `check`
refuses, and the goldens hold their meshes. So a directory does not ask the checker, and its exit code is 0.
`review` still measures a refused program. It prints the errors of `check` first, holds them in `errors`, and gives exit code 1.

## AF-431 — one part has two spellings in one IR

**Kind:** two names for one thing · the wire, both kernels · found by a user of the command line (2026-12-30)

**STATUS — FIXED in IR 9.0 (RULED 2026-12-31).** The owner of a finish target is the id of the part that it paints, and `migrate_wire` repairs an older wire.

```
lid = shape {
  part b = cube(0.1)
  finish b with: material(base_colour: (1, 0, 0))
}
unit = shape { part l = lid() }
bank_test = shape { part bank = map(count: 2) of { i: index -> unit() |> move((0.3 * i, 0, 0)) } }
```

`parts` has `bank::0__l__b`, and the target of the finish is `bank::0__l::b`. The two meet only after `::` becomes `__`, which
the realizer and the review do, and a reader of the wire does not know. The golden of `nested_finish_probe` holds both spellings.
`spec/aitna_asset_ir.md` says that a part segment ends in `::` and that an ordinal joins with `__`: the finish follows that
line, and the part does not. The repair was in `finishes`, because that moved the fewest goldens: 11 lines in 2 files.

## AF-432 — a review does not say that it did not sweep a joint

**Kind:** a silent skip · both kernels · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

An arm folded 40 mm into itself. The `animation` review had no finding and an empty `not_run`, because no `animate` line moved
the joint. Only `--tier=mechanism` found it. Below `mechanism`, the review now has a `not_run` row for `W-CLASH` with the reason
`tier`. It names each joint and param with a range that the tier does not sweep: all of them at `standard`, and at
`animation` those that no channel moves. The editor shows a row with that reason in a neutral colour, and not as a fault.

## AF-433 — a joint whose DOF is a formula has no `domain` on the wire

**Kind:** missing information · the wire, both kernels · found by a user of the command line (2026-12-30)

**STATUS — FIXED in IR 9.0 (RULED 2026-12-31).** See DECISIONS, "A joint that a formula drives has its exact range".

With `param open: angle in 0..1.2`, the joint of `… -> a = open` has `domain: [0, 1.2]`, and the joint of `… -> a = open * 1` has
`null`. The evaluators copy the domain of a param when the expression is its bare name, and nothing else. The joints
of `fn_probe`, `hinge_walker` and `maintenance_gantry` with a formula hold `null` in their goldens. `W-CLASH` does not need the field: it sweeps
the param. The first plan gave a range to a monotone formula only. A gait is a sine over a full turn, so `yaw = sin(scan) * 0.5`
of `hinge_walker` and the joint of `fn_probe` kept `null`. The rule now also knows a formula in which each param occurs one time. The
knees of `hinge_walker` stay `null`, because their param declares no range, and so do the two rams of `maintenance_gantry`.

## AF-434 — `compile` and `realize` do not take `--params`

**Kind:** a missing option · `aitna compile`, `aitna realize` · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

`export glb` and `review` take it. `compile` and `realize` now do too, for the entry-point shape, with the same refusals: an unknown
name, a value outside the domain, and a text that is no JSON.

## AF-437 — the message for `1e-05` names the wrong fault

**Kind:** a wrong message · both parsers · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

`param x: distance = 1e-05` gave "unexpected 'e': arguments go in parentheses". A number has no exponent, so the text lexes as a
number and a name. The message is now "`1e-05`: a number has no exponent; write `0.00001`", with the value of the
source. The grammar takes an exponent since AF-445, and this text
is gone. `grammar_freeze/juxtaposition_parity.py` holds
the text in both parsers, and `cargo test` now runs it.

In `--params`, a JSON number can have an exponent: `{"x": 1e-05}` is the same value as `{"x": 0.00001}`. Each JSON number there is an
INEXACT f64, with or without an exponent (DECISIONS, "Q9, `param_values`"). The exact form is the text `"1/100000"`.

## AF-438 — the cheatsheet shows a form of `cube` that the checker refuses

**Kind:** a wrong document · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).**

Three lines had `cube(x,y,z)`, and `cube(1, 2, 3)` is `E-ARG`. The form is `cube((x, y, z))`, and the message now names it:
"`cube` takes `cube(1)` or `cube((1, 2, 3))` (got 3 operands)". `aitna.test_signatures` reads each call of a built-in head in the
cheatsheet, 646 of them, and asks its signature about the count and the names of the arguments. It found no other head. It does not
check the sorts of the arguments. The pages in `docs/language/` were right.

## AF-439 — a review that is stopped loses the rows that it has

**Kind:** lost information · the editor and its agents · found with AF-435 (2026-12-30)

**STATUS — FIXED (2026-12-30).**

The editor stops a review at its time limit. The review was one call with one answer, so the pill said "review not run", and the
rows of the fast rules were lost with those of the slow ones. The agent waited for the end of that call before it could read any row.

The review now gives its rows in steps (`review.rs::Early`). The first step comes before the rules that `animation` adds for the
model at rest, and the second one before the rules about motion. Each step is a true answer: its `not_run` names each rule that is
left, with the reason `unfinished`. It computes nothing two times: in Chromium the `animation` review of the strike craft takes 18 s
with the steps and without them, and the rows are there after 10 s and 13 s.

- **The pill** says "checks done, motion check running…". A review that stops keeps its rows, and the checks that are left count as
  incomplete, with the reason of the stop.
- **`realize` of an agent** answers with the complete review, or after 10 s with the rows that are there. `not_run` says that a
  check still runs (the design on screen) or was stopped (an idea, whose worker ends).
- The first step can take long itself. Before it, the pill says "review running…", and a stop still loses everything.

## AF-443 — the Python parser accepts programs that Rust refuses

**Kind:** two parsers, two languages · `aitna/parser_postfreeze.py` · found by a user of the command line (2026-12-30)

**STATUS — FIXED (2026-12-30).** The case of the report is not on the post-freeze parser.

The report was about `joint … -> t: distance = 0.4`, on an older tree. Both parsers of today refuse it at the `=`, and neither text helped. Both
now say: "a DOF takes no `=`: write its value at rest as `rest: 0.4`, and its range as `in lo..hi`".

`grammar_freeze/token_insertion.py` puts one more token into the corpus programs and compares the two parsers. It found five
places where Python alone accepted the text, all against GRAMMAR_SPEC:

| Text | Before |
|---|---|
| `x [1]`: a subscript is glued to its base | read as `x[1]` |
| `of { i: index x -> … }`, `of { on i: index -> … }` | each extra word became a param of the closure |
| `x ∪ ()` | an empty vector |
| `sweep @ (disc(0.02)) along rail` | the clause went to the coordinate |
| `animate x over loop 0..1` | the word `over` had no range |

In the other direction, Python refused the last comma of a list, `[a, b, ]`, which the grammar allows. Now it does not. No program of
the corpus has one of these forms. `cargo test` runs a sample, and it fails when Python accepts what Rust refuses.

## AF-444 — the Rust checker accepts calls, fields and clauses on a value that takes none

**Kind:** a silent error · Rust, and GRAMMAR_SPEC §3.6 · found with AF-443 (2026-12-30)

**STATUS — FIXED (2026-12-30).**

`aitna check` had no diagnostic for these lines, and the Python parser refused each one:

```
part a = cube(1)(1)
let d: distance = 0.y
let d: distance = 1 from 0.6
part a = cube(1) + 1 on b
```

The rule `postfix ::= atom postfix_op*` is generic, and no evaluator can build one of these. Both parsers now refuse them at the
argument list, the `.` or the word, with one text (`parser.rs::Misplaced`), so a build refuses them too. GRAMMAR_SPEC §3.6 states it.
A label with no type, `fn f(x: )`, is also a parse error in both now. In the lexer of the reference, `1.` was a number; the spec says
that a number has no dot at its end.

In 70,800 programs with one token too many, Rust alone accepted 188 before and accepts a few now: a field after a closure, as in
`mirror(axis: x) of { … }.y`, which the tree cannot tell from the form in parentheses.

## AF-445 — a number can have an exponent

**Kind:** a new form · the lexers, GRAMMAR_SPEC §1.3 · from AF-437 (2026-12-30)

**STATUS — BUILT (2026-12-30).** See DECISIONS, "A number can have an exponent".

`1e-05`, `1.5E3` and `2e+3` are numbers, each with the exact value of its digits. `1e`, `1e-`, `1e2.5` and `1e301` are errors that say
what is right. A drag of a number in the editor moves its last digit: one step of `1e-05` is `0.00001`.
`grammar_freeze/generative.py` writes a quarter of the numbers of its programs in this form, and no result of the 2,000 changes.

## AF-436 — a call of an IMPORTED name gets no check, and only the build stops

**Kind:** a check that is not made · both checkers · found 2026-12-30 with `import std "materials"`

**STATUS — FIXED (2026-12-30), in both checkers.** The call of a local name and the call of an imported name end in ONE
function, `_inf_user_call` in `checker.py` and `user_call` in `sem.rs`. `aitna/test_imported_names.py` writes 150 uses
one time with a local name and one time with an imported one, and wants the same diagnostics from both checkers. Before
the change 29 of 129 forms differed: the call of a value, the result of a `fn` (it had the sort `Any`), `x |> alias.f`,
too many arguments for a `shape`, and an angle in degrees.

```
import std "materials"
t = shape {
  part a = cube(1)
  finish a with: materials.brushed_steel(0.3)
}
```

Both checkers accept it, and `export glb` says "cannot call `materials.brushed_steel` here". The same call of a
local `let` is `E-CALL`. `materials.brushed((0.5, 0.5, 0.5))` passes both too, and the export says that `brushed`
needs `roughness`. The same call of a local `fn` is `E-ARG`.

**Proposed fix.** One path for the call of a local name and of an imported name, so that a later check cannot forget
the imported ones: the kind of the thing, the missing, unknown and double arguments, the sorts, the count and vector
rules and the result of the `fn`. A generated test writes each case one time local and one time imported, and wants
the same codes.

## AF-454 — a material has no name in the exported file

**Kind:** a name of the program is lost · both kernels · found with the robotics work and the standard library (2026-12-30)

**STATUS — FIXED (2026-12-31), DECISIONS "An exported material has the name that the program gives it".**

`finish leg with: mat.brushed_steel` gave the material `aitna_finish.003` in the GLB, and `name: null` on the wire. One more finish gave
each later material another number, so no script could find a material. Only `name:` helped, and 21 of 228 programs had it.

## AF-455 — one material is two in the GLB, when a list on an array and a finish of a part both use it

**Kind:** a needless copy in the file · both kernels · found with the names of AF-454 (2026-12-31)

**STATUS — FIXED (2026-12-31).** Each backend keeps its table of materials from the lists of the arrays to the last finish.

```aitna
s = shape {
  let red: Material = material(base_colour: (1, 0, 0))
  let blue: Material = material(base_colour: (0, 0, 1))
  part row = linear(count: 2, offset: (0.2, 0, 0)) of { cube(0.1) }
  part a = cube(0.1) |> move((0, 1, 0))
  finish row with: [red, blue]
  finish a with: red
}
```

The file had `red`, `blue` and `red.001`, and the program has one `red`. A list on a plain array paints the copies before the join, and
`apply_finishes` cleared the cache of the materials after that, in `aitna/bpy/render.py` and in `rust/aitna-core/src/finish.rs`. So a script that changed `red` changed
one of the two.

## AF-441 — an argument of a wrong sort passes the checker and stops the export

**Kind:** a check that is not made · both checkers · found 2026-12-30 with the cases of AF-436

**STATUS — FIXED (2026-12-30) for the arguments, OPEN for the value of a `part`.** I put a value of each of eight
sorts in each argument of 70 legal calls. The checker accepted 596 of 1,321 programs, and the export refused 342 of
them, for example `cube(1) |> move(lump)`, `ring(count: step, …)`, `s |> scale(steel)`. No table had the sort of each
argument. `vocab.SLOT_SORTS` has it now, and one check in each checker reads it when the special checks of the head
find nothing. `aitna/test_slot_sorts.py` holds the law: the export does not refuse an accepted call for a sort.

| Written | Wanted | Now |
|---|---|---|
| `cube(1) \|> move(lump)`, `segment(line, …)`, `normal: steel` | a vector | `E-SORT` |
| `ring(count: step, …)`, `fillet: lump`, `seed: line` | a number | `E-SORT` |
| `s \|> scale(sheet)` | a number or a vector | `E-SORT` |
| `sweep(p) along lump`, `fill(lump)` | a path, or a surface for its rim | `E-SORT` |
| `group([2, s])`, `of { steel }`, `steel \|> move(…)` | a shape | `E-SORT` |
| `polygon([(0, 0), 2, …])` | a list of points | `E-SORT` |
| `2 @ (0.5, 0.5)`, `line @ step`, `sheet @ 2` | a Surface with a pair, a Path with a number | `E-SORT` |
| `lump()`, `steel()`: a call of a value with no arguments | a `fn` or a `shape` | `E-CALL` |
| `1 \|> unit`, with a `shape` | the build makes no instance from a pipe | `E-CALL`: write `unit(…)` |

**The value of a `part`, FIXED 2026-12-31.** The user ruled that a `part` is geometry (`DECISIONS.md`). `part b = steel`,
`part b = 2`, a place and a list are `E-SORT` (`vocab.part_error`). The annotation `Scalar` was in no table of sorts, so
`part b = n(2)` with `fn n(…): Scalar` had an unknown sort. It is a number now.

**Still open.** A Solid before `@` (a loft has a wall chart, a cube has none), and the elements of `map([…])`.

## AF-449 — the seat of a `revolve` reads two different profile curves in the two kernels

**Kind:** two kernels, two readings · `chart.py`, `chart.rs` · found by reading a merge (2026-12-30)

**STATUS — OPEN.** No program is known that shows it.

`chart.rs::revolve_seat` reads the profile with `meridian_pieces`, which also gives the outline of a FILLED profile.
`chart.py::_revolve_seat` reads `_geo_path_pieces`, which gives nothing for a filled profile. So for a filled profile Rust makes a
seat with the analytic depth, and Python makes none and would report `I-SEAT-APPROX`.

These ways to put a part on such a solid do not reach the difference, on a cylinder and on a cone:

- `attach g to:egg` and `grid(…) on p of { … }` are `E-SORT`: the revolve of a filled profile is a Solid.
- `cylindrical(axis: (0, 0, 1)) on p` and `conical(axis: (0, 0, 1)) on p` give the same IR in both kernels.

**Proposed fix.** `_revolve_seat` reads `_meridian_pieces`, as the other readers of a meridian in `chart.py` do. Add a case to the
twin tests that calls the two functions with a filled profile.

## AF-425 — the `axis:` of a wall selector on copies is a direction of the world

**Kind:** a silent wrong result · both kernels · found with AF-235 (2026-12-30)

**STATUS — OPEN.** AF-235 gave `normal:` on copies the direction of each copy. The ruling speaks of a face
direction only, so `axis:` did not change.

**What a user sees today.** Four copies stand in a ring, and each has a lying peg:

```aitna
unit = shape {
  part peg = cyl(0.03, 0.2) |> roty(90°)
  part b = cube(0.05) |> move((0, 0, 0.1))
}
m = shape {
  part ring8 = radial(count: 4, radius: 0.4) of { unit() }
  finish (cylindrical(axis: (1, 0, 0)) on ring8.peg) with: material(base_colour: (0.8, 0.05, 0.05))
}
```

Copies 0 and 2 get paint on the whole wall (0.0377 m²). The ring turns copies 1 and 3 by 90°, so `+X` lies
across their pegs. They get paint on the two ends and on a part of the wall (0.0308 m²). No message says so.
With a `linear`, all copies are correct.

**What the consistent reading would change.** Copy `i` reads the axis `Tᵢ·a`, the vector law, with the pose `Tᵢ`
that AF-235 uses. Each peg then gets its whole wall, as with the same finish inside the shape of the copy. The
paint of an array changes only where its copies turn, and only for an `axis:` that the turn moves. A
model that names the world direction for one turned copy would have to name the direction of the copy.
A plain array needs one axis for each item on the wire, so the change belongs to an open major.

## AF-458 — a mark on a part of an instance paints nothing, with no message

**Kind:** a silent loss · both kernels · found with AF-235 (2026-12-30)

**STATUS — FIXED (2026-12-31), in both kernels.**

```aitna
unit = shape { part body = cube(0.1) }
s = shape {
  part one = unit()
  finish (disc(0.02) on (planar(normal: (0, 1, 0)) on one.body) @ (0.5, 0.5)) with: material(base_colour: (1, 0, 0))
}
```

Both checkers said OK, and the export had no paint. The same was true for a whole instance, each copy of an array
and a mirror. Only `aitna review` had a row, `W-FINISH-EMPTY` on 'any part'. The name of such a mark was `E-PORT-MISSING`.

**The cause.** A decal is computed from the geometry of its host, and `one.body` has no value in the shape. Now the
mark reads the part in the frame of its copy, and then takes the pose of the copy, as a finish inside of the shape
does. `mark_on_copies_probe` holds the forms.

## AF-464 — a face selector two levels down paints the whole instance

**Kind:** a silent wrong result · both kernels · found with AF-458 (2026-12-31)

**STATUS — FIXED (2026-12-31), in both kernels.** `finish (planar(normal: n) on rig.wing.panel) with: red` read `n` in the
world and painted the whole of `rig`, because a selector kept one member of the path. It now names the part, and an
array on the path stands for each of its copies. `… on rig.wing` names all parts of the wing.

## AF-465 — a row of marks is one stripe in the GLB, with the size and the turn of the first

**Kind:** a second number for one defect · Rust exporter (2026-12-31)

**STATUS — DONE.** It is AF-330: read that entry. `mark_on_copies_probe` holds a row and a ring of marks too.

## AF-480 — `to: (face @ (u, v))` on a curved host leaves the rim of a flat foot off the surface, with no message

**Kind:** a silent gap · both checkers · found on `cyl(0.1, 0.2)` with a bar `cube((0.05, 0.12, 0.2))` (2026-12-31)

**STATUS — FIXED (2026-12-31).** `I-SEAT-TANGENT` covers the `to:` side too, with the repair in the words of the author.

| Written on `to:` | Depth | Rim of the foot |
|---|---|---|
| `(cylindrical(axis: (0, 0, 1)) on hub) at: (0.5, 0.5)` | 3.2 mm | on the hub |
| `((cylindrical(axis: (0, 0, 1)) on hub) @ (0.5, 0.5))` | 0 | 3.1 mm off the hub |

`@` gives a `Frame`, and a `Frame` names no host (opsem §5, "Seat inset"). That does not change. The advice comes when the `by:` face is flat
and the host is known to give an inset: `cylindrical`, `conical`, `spherical`, or a convex `revolve` of a `segment` or a `polyline`. It looks
through a `let`, an `anchor` and a port. When `by:` is projected too, one message has the two repairs. It is silent for a flat host, a
bore, a `by:` that is a frame or absent, a face whose form the text does not show (a `catmull` profile), and a foot wider than the host.

**A `joint` never sinks into its host.** It has no `at:` and refuses a Surface. The old advice told the author to pass the bare face in
`by:`, and that changed nothing. The advice for a joint is now a fixed foot that `attach` seats, with the joint on the foot.

**In the corpus:** `frigate` has three (28 mm, 23 mm and 14 mm at the rim). The two pods of `sensor_boom` lose the advice that they had:
each pod is wider than the mast, so no repair can move it.

**A side effect.** To read the size of a foot, `_static_aabb` now knows a `cube`. `I-HOLLOW` uses it too, and three false reports are gone
(`booster_tile`, and two in `conveyor_tee`): there the inner cube goes through the outer one, and `shell` cannot make that.

## AF-484 — a bevelled foot sinks as deep as the foot without the bevel

**Kind:** geometry that no document states · both kernels · found with AF-480 (2026-12-31)

On `hub = cyl(0.1, 0.2)`, `attach bar to: (cylindrical on hub) at: (0.5, 0.5) by: (planar(normal: (0, 0, -1)) on bar)`:

| `bar` | Depth | Depth that puts its rim on the hub |
|---|---|---|
| `cube((0.05, 0.12, 0.2))` | 3.2 mm | 3.2 mm |
| `cube((0.05, 0.12, 0.2)) \|> bevel(0.01)` | 3.2 mm | 1.1 mm |

So the rim of the bevelled foot is 2 mm under the surface. A `round` does the same.

**The cause.** `chart.py::_peel_xf` looks through a `bevel` or a `round`, so the face has the size from before the cut. The comment there gives
the reason for a HOST: a bevelled wall must stay a place to mount on. For the foot nothing gives a reason. Opsem §5 reads the half sizes
from "the port's own chart" and does not say that the chart ignores the cut.

**To decide.** (a) It is the law: write it in opsem §5. The bevel is then under the surface in part, and no gap can show. (b) The inset reads
the flat face that is left, so the rim is on the surface and the bevel is a small groove round the foot. `F` then needs the width of the
cut on each edge, and each bevelled foot on a curved host in the corpus moves. No repair is built.

## AF-457 — a kind in capital letters is a parse error at a joint, and a wrong motion at a `param`

**Kind:** silent wrong motion · both kernels · found with AF-360 (2026-12-31)

**STATUS — FIXED (2026-12-31).** GRAMMAR_SPEC §3.3 says that the case of a sort name has no meaning (`kind_name`).

| Written | Before |
|---|---|
| `-> s: Ratio in 0..1` | the reference: `E-PARSE`; Rust: accepted, and the slide moved in absolute units |
| `param x: Ratio in 0..1`, `-> s = x` | the reference: correct only after its checker ran; Rust: absolute units, with `W-DOF-UNITS` |
| `param x: Count in 1..9` | Rust: no `W-RANGE` |

**The repair.** Each parser gives the kind in lower case (`vocab.kind_name`, `parser.rs::kind_name`), so no later reader sees the
capital letter. Each kind in three spellings gives the same diagnostics and the same IR in both kernels. No legal program
changes its meaning, because no kind name differs from another one by its case alone.

Rust now refuses `-> s: ratio in <0, 1>` too, as the reference does.

**A DOF with an unknown kind is `E-SORT` too,** as for a `param`, and the message lists the kinds. Before, a slide had only
`W-DOF-UNITS` and a hinge had no message. `loader_arm` and `loader_arm_v2` wrote the name and the kind in the wrong order,
`-> angle: shoulder_angle in …`. They have `-> shoulder_angle: angle in …` now, and their GLB files are the same byte for byte.

## AF-447 — a count that is not whole passes with no message

**Kind:** a silent error · both checkers · found in a review of AF-445 (2026-12-30)

**STATUS — FIXED (2026-12-30).** See DECISIONS, "A count is never rounded".

`radial(count: 1.5, radius: 0.5) of { … }` and `count: 2.4` both built 2 copies. Each head with a count did the same in both kernels:
`linear`, `ring`, `radial`, `map`, `chain`, `scatter`, `grid`, `panel`, `fracture`, `bevel` (`segments:`, `cuts:`), `prism`, `ngon` and
`steps`. `steps(4.5)` cut the fraction off, and the others rounded. `fn row(n: count)` accepted `row(2.5)`, and `count: -3` made no
copies with no message.

An expression that is not known to be whole is now `E-ARG` where a count is expected, with `floor(…)` and `ceil(…)` in the text, or the
declaration that is the cause. The Rust checker did not follow a `let` at the top of the file in such checks, and now it does.

Nine programs needed an edit, and no GLB file of them moved. In six the repair is a more exact declaration, `fn when_is(…): count` for
`: Scalar`. `speedway` gave a param that it declared `index` the value `n + (0.1 + 3 * i) / 12.2`. Two probes tested the rounding. `strike_craft`
has `floor(…)` round the three counts that a `Scalar` helper gives.

## AF-466 — a named pick that goes down through nested shapes makes `check` slow

**Kind:** speed · the Rust checker · found with a large model of nested shapes (2026-12-31)

**STATUS — FIXED (2026-12-31).** The checker checks a shape one time more for each other option of each pick. Each of these runs
held the complete program with each variant of each shape. So the cost grew with the square of (shapes × options).

**The repair.** A run holds the shapes that its shape can read (`picks.rs::Reach`). Each other shape keeps its name, with an empty
body, and an unused variant is not there. A run also makes no rig manifest, because nobody reads it. The rows are the same.

| Program | Before | After |
|---|---|---|
| 16 nested shapes, 8 parts each, one pick with 5 options | 0.324 s | 0.044 s |
| the same with `index in <0, 1, 2, 3, 4>` | 0.006 s | 0.005 s |
| 30 nested shapes, 3 picks with 5 options each | 8.8 s | 0.45 s |

`picks.rs::a_run_of_a_pick_holds_only_the_shapes_that_it_reads` counts the bodies. The Python checker keeps the complete program.

**Not reproduced.** The report said that four `animate` lines made the check of the large model take more than 60 s. Such lines cost
nothing in the models here, and the author has replaced the picks since then.

## AF-467 — each instance of a shape copies each `fn` of its file

**Kind:** speed · the Rust evaluator · found with a large model of nested shapes (2026-12-31)

**STATUS — FIXED (2026-12-31).** An instance evaluates its shape in an environment of its own, and that environment held a copy of the
body of each `fn` of the file. It copies a body at the first call now (`eval.rs::FileFns`). The IR of the corpus is the same.

| 100 instances of a shape with one box, and `n` `fn`s at the file level that nobody calls | Before | After |
|---|---|---|
| n = 0 | 0.015 s | 0.016 s |
| n = 100 | 0.175 s | 0.025 s |
| n = 200 | 0.367 s | 0.035 s |
| n = 400 | 0.747 s | 0.054 s |

The times are those of `aitna compile`, with its check. A build does this for each value of a slider and for each key of a clip.

## AF-468 — a clip evaluates the complete model for each key when a channel changes the geometry of a nested shape

**Kind:** speed · the Rust exporter and the live view · found with a large model of nested shapes (2026-12-31)

**STATUS — FIXED (2026-12-31).** The bake compiled the shape without the parts that it does not read, but only the TOP shape lost
parts. Each instance stayed complete. And one channel that moves joints and shapes geometry needed one compile for each value.

**The repair.** `dof_reach::joints_only` and `parts_only` give a shape AND its file: each nested shape loses its parts too. A nested
shape stays complete where a statement reads the geometry of its instance, or where a channel moves the instance itself. Without the
geometry, one compile gives the joints at all keys. As before, the slim compile must agree with complete ones, or the bake does not
use it. A channel that also shapes geometry has a second comparison, away from the rest pose. The clips of the 121 animated programs
of the corpus are the same byte for byte.

| `aitna export glb`, 15 nested shapes with 6 parts each, 4 s | Before | After |
|---|---|---|
| joints alone | 0.82 s, 2 compiles | 0.80 s, 2 compiles |
| joints, and a cube that grows in the innermost shape | 5.9 s, 331 compiles | 1.6 s, 258 compiles |
| joints, and a cylinder with `scale((1, 1, 1 + drive))` there | 4.6 s, 251 compiles | 1.3 s, 178 compiles |

A shape of an imported file loses its parts in the same way: the compile gets the shorter files through its resolver, and no file on the
disk changes. The same model in two files: 6.0 s, now 1.6 s.

**Left.** A corner of the motion (`min`, `max`) in a part with no joint still makes the
clip dense: 96 keys for 0.4 s, where a key at each corner is enough. AF-471 has it.

## AF-469 — `bevel` leaves a solid open where a cut edge ends at a corner with no other cut edge

**Kind:** an open solid, and the next boolean loses the part · Rust kernel · found with a large model (2026-12-31)

**STATUS — FIXED (2026-12-31).** The fill of a corner took its side from the mean normal of the faces round it. Where the corner sticks
out, that points the wrong way. The walk round the corner gives the side now. Blender's cut was right. A cut that opens a closed solid
is an error now. No mesh of the corpus moves.

```aitna
fn oct(a: Scalar, z: Scalar): Surface = polygon([(a - 0.3, -a), (a, 0.3 - a), (a, a - 0.3), (a - 0.3, a), (0.3 - a, a), (-a, a - 0.3), (-a, 0.3 - a), (0.3 - a, -a)]) |> move((0, 0, z))
bad = shape {
  part body = (loft([oct(0.8, 0), oct(1.1, 0.5), oct(1.3, 2)], ruled: true) |> bevel(0.03)) ∖ (cube(0.5) |> move((0.8, 0, 1.2)))
}
```

The export says "boolean operand a is not a closed oriented surface". Without the boolean, the file is written with the open solid, and
no message tells it.

**The cause.** `bevel` cuts an edge above 40° (`bevel.rs::ANGLE_LIMIT`). The faces of the three octagons lean, so one rib of the loft has
37° below the middle section and 44° above it. The two edges of the middle section have less than 40° too. So at each of the 8 corners of
the middle section ONE cut edge ends, between three edges with no cut. There the mesh has 24 directed edges that two triangles use, and
24 with no partner. That is one end triangle for each corner that faces the wrong way.

| Half widths at z = 0, 0.5, 2 | Rib below, above | The middle section | The mesh |
|---|---|---|---|
| 0.8, 1.1, 1.3 | 37.3°, 44.5° | bulges out | open |
| 0.8, 1.03, 1.1 | 39.99°, 44.9° | bulges out | open |
| 0.9, 1.1, 1.15 | 41.0°, 45.0° | bulges out | closed |
| 0.6, 1.1, 1.95 | 30.0°, 38.0° | bulges out | closed |
| 0.8, 0.9, 1.75 | 43.9°, 38.0° | bends in | closed |

The width does not matter: 0.003 fails too. **Until the repair,** choose the sections so that each rib is on one side of 40° along its length.

## AF-470 — the error of `a |> bevel(0.02) ∖ b` does not say where the parentheses go

**Kind:** a message that hides the cause · both checkers · found with a large model (2026-12-31)

**STATUS — OPEN.** `∖` binds more tightly than `|>`, so the line reads as `a |> (bevel(0.02) ∖ b)`. The message is
"this argument of `bevel` is a shape, got a number", at a place where the author sees a correct `bevel`.

**Proposed fix.** The right side of `|>` is a boolean whose left operand is a call that lacks its subject. In that case the message says:
"`∖` binds more tightly than `|>`: write `(a |> bevel(0.02)) ∖ b`". The same for `∪`, `∩`, `+`, `-`, `*` and `/`. The syntax stays.

## AF-456 — a seed with a fraction passes the checker

**Kind:** a check that is not made · both checkers · found 2026-12-31

**STATUS — FIXED (RULED 2026-12-31).** See DECISIONS, "A seed is a whole number".

`param r: ratio in 0..1` with `fracture(count: 4, seed: r)` passed `aitna check`, and each value of the slider gave an unrelated pattern.
`seed:` of `fracture`, `panel` and `scatter` now follows the rule of a count (AF-447). One program needed an edit: `fracture_probe` had
`seed: 2.5`, a test that the fraction stays, and it has `seed: 2` now. No program has a seed below 0.

## AF-473 — a component of a known vector is refused as a count

**Kind:** a false error of AF-447 · both checkers · found on a model (2026-12-31)

**STATUS — FIXED (2026-12-31).**

With `let a: Vec3 = (2, 0, 0)`, `inner(kind: a.x)` and `map(count: a.x)` were `E-ARG`, and so was `pick.x` for a pick of such vectors.
The type of a vector now says which of its components have no fraction (`types.WHOLE_PARTS`), and a constant component gives its number:
`(2.5, 0, 0).x` says "this is 2.5". The element of a list in a closure has no known sort, so `v.x` is silent there and the build decides.

**Found with it.** `inner(kind: h)` with `let h = 2.5` had no message for a param of a SHAPE. The count rule left each constant to the
check of the domain, and that check does not follow a `let`. It now leaves only what that check reads.

## AF-479 — a contact in one line is `W-FLOAT` in Blender and `I-LOOSE` in Rust

**Kind:** kernel divergence of the review · found with AF-458 (2026-12-31)

**STATUS — FIXED with the contact rule.** See DECISIONS, "Contact is touch or overlap, with no share of a size".

```aitna
line = shape {
  part panel = cube((0.3, 0.2, 0.02))
  part tip = cyl(0.04, 0.1) |> move((0.19, 0, 0))
}
```

The wall of the cylinder meets the end of the panel in one line. The review of Rust gave `I-LOOSE`, and the one of Blender
gave `W-FLOAT` for `panel`. Rust was right.

**The cause.** The line is between the vertices, so the only test that could find it was "do two triangles cross?".
`BVHTree.overlap` of Blender leaves out two triangles that only touch, and `tri_tri_intersect` of Rust took them.
Both kernels now measure the distance of the two triangles (`review/contact.rs`, `aitna/bpy/contact.py`).

**The test.** 15 pairs have one answer in both kernels: a line contact at six places and sizes, an overlap of 1e-8 to
1e-4 m, a contact with a vertex or an edge in it, and four gaps. A gap of 1e-6 m counts as touch, because the meshes cannot
show it. A gap of 1e-4 m counts as apart. The tests are `a_contact_in_a_line_is_a_contact` in `review.rs` and `test_contact` in `test_geo.py`.

## AF-485 — the record of a copy has no call when the copy has a name

**Kind:** a difference between the kernels, in the overlay for the editor only · found by `nested_frames_probe` (2026-12-31)

**STATUS — FIXED (2026-12-31), Python.**

```aitna
u = shape {
  param w: length = 0.1
  part a = cube(w)
}
rec = shape {
  let one = u(w: 0.2)
  part row = linear(count: 2, offset: (1, 0, 0)) of { one }
}
```

Rust gave `callee: u` and `w = 0.2` for each copy, and Python gave them for copy 0 alone. Python keeps the value of a `let`, so the
second copy ran no call. A named row, `let line = linear(…) of { … }`, lost more: the second part that reads `line` had no records at
all. Now a kept `let` that holds instances of a shape runs again for its records when a collector is open (`Env._record_again`). The value,
the material ids and the default wire do not change.

A named row of plain solids still has its records under the first part that reads it, in both kernels.

## AF-486 — two links that bend at rest go into each other, and the review measures too little

**Kind:** a report that is not made, in both kernels · found by a full bake of the test programs (2026-12-31)

**STATUS — FIXED (2026-12-31), both kernels.** The rest pose takes its true depth.

`chain_probe` turns three bars by 0, 0.2 and 0.4. By geometry the pairs overlap by 0.0084 and 0.0149, and the allowance of the tier
`animation` is 0.0066. Rust reported no pair, and Python reported the second one with 0.0097. `overlap_depth` reads the corners and the
midpoints of the pieces of an edge between its proper crossings. The bars share a base, so the diagonal of the end face crosses the other
face exactly at an edge. Rust saw no proper crossing there, and Python had float32 noise. With one bar moved by 13 mm to the side, Rust
reported the second pair too.

## AF-488 — only the Rust review reports that link 0 of `chain_tentacle` goes deeper into the root

**Kind:** a difference between the kernels in `W-CLASH`, tier `animation` · older than AF-486, and pinned as `clash-cap-diagonal`

**STATUS — OPEN.** Rust is right. `arm__0__link` and `root` overlap by 0.0400 at rest, and motion drives them to 0.0541. The allowance is
0.0070. A pose in motion reads the midpoints of the diagonals of a mesh, and the kernels cut a cap into other triangles: Rust reads 0.0494,
and Python 0.0443. AF-486 repaired the pose at rest alone. The exit is the true depth in motion too (TECH_DEBT, "`W-CLASH` reads a lower
bound in motion"), and its cost for each pose is not measured.

## AF-459 — a layout of 0 marks paints one, and `linear(count: 0)` on a face makes one part

**Kind:** wrong output with no message · both kernels · found with the marks of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `export_glb_cmd.rs::a_layout_of_no_copies_makes_nothing_on_a_face` and its twin in `test_eval.py`.

`linear(count: 0, offset: 0.1) on s of { quad(0.6, 0.6) }` painted one decal. The layout of a face made at least one
copy for `linear` and `grid`, also of a part. `ring` and `radial` made none, and then a mark stopped the whole shape. Each
layout now makes no copy.

## AF-460 — `alpha:` of the material of a mark is ignored

**Kind:** wrong output with no message · the GLB and the Blender backend · found with the marks of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `a_decal_has_its_own_alpha_and_its_composed_colour` and the render probe `rp_decal_values`.

The GLB painted a mark with `alpha: 0` in full. The Blender backend gave the number to the shader of the decal and not to its
mask. `alpha:` now multiplies the mask of the mark, and the host shows through.

## AF-461 — a mark with a composed colour is white

**Kind:** wrong output with no message · the GLB · found with the marks of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by the same test and the same probe as AF-460.

`finish m with: material(base_colour: mix(red, blue, mask: …))` painted `(0.8, 0.8, 0.8)`. The writer read a single texture and a
number, and no composed texture, on each channel of a decal.

## AF-462 — a mark cannot wear with the paint below it

**Kind:** a gap in the language · found with the marks of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31), by the ruling of the user** (DECISIONS, "A mark wears with the paint below it"). Held by
`export_glb_cmd.rs::a_mark_wears_where_the_paint_wears` and the render probe `rp_decal_wear`.

`alpha:` took no Texture (`E-SORT`). The channels of a mark read the footprint of the mark, and `frame:` there was `E-ARG`, so no
channel could read the field of the paint, which reads the part.

## AF-478 — a second `animate` of one joint drops the first with no message

**Kind:** a motion that goes away with no message · both checkers · found on a model (2026-12-31)

**STATUS — FIXED (2026-12-31).** The second line is `E-ANIM` and names the line of the first.

```aitna
animate swing_left once period: 2
animate swing_left over 2.4..0 once period: 1
```

`check` accepted the two lines, and the GLB had only the second motion, in a clip with the length of the first. The rule asks which
joint or param a line moves, so `animate swing` and `animate a` are one motion where `a` is the DOF of `swing`. A `spin` with an
`animate` is legal as before: the line replaces the loop of the `spin`. The rule reads one shape, so the lines of an instance do not
count for its host. No program of the corpus had two lines. Two motions of one joint need two clips:
`clip lower = { animate swing_left once period: 2 }`. The rule compares lines of one clip, or lines outside the clips.

## AF-475 — `--params` does not take the name of an option when the param is a number

**Kind:** a missing spelling and two bad messages · both kernels · found with a large model (2026-12-31)

**STATUS — FIXED (2026-12-31).** With `param size: index in <small, large> = small`, the call `--params '{"size": "large"}'` stopped with
`bad rat "large"`. A pick of a colour took the name already.

**The repair.** `picks::prepare` puts the number of the option in the place of its name, in both kernels. Each command and the editor come
through it. A number and a rational text (`"1/3"`) stay legal. A wrong name lists the names, and `--params 'size=large'` says that the
option takes JSON, with an example. `aitna/test_picks.py` holds it: `LAWS` and `VALUES`.

## AF-481 — a clip compiles the model for each key when a `fn` of the shape reads its clock, or when an instance is a mirror image

**Kind:** speed · the Rust exporter and the live view · found with a large model (2026-12-31)

**STATUS — FIXED (2026-12-31).** One compile gives the joints at all keys where the channel reaches DOFs and arguments of instances alone
(`dof_reach::dof_only`). Four things that change no more than this refused it:

- **A `fn` inside the shape that reads the clock.** `fn side_at(x: Scalar): Scalar = x + 0.3 * a`, where `a` is a `let` of the clock, was a
  refusal as such. Now a CALL of it is a read of the clock, and the place of the call decides, as for a `let` (`dof_reach::Reads`).
- **A constant that is no number in a value of the clock**: `pin_z(t) - shoulder.z`, where `shoulder` is a vector. What reads no param is the
  same at each value, whatever it is. A component of a vector that reads the clock is arithmetic too: `(t, 0, 2 * t).x`.
- **A rigid pose that the channel changes**, `cube(0.1) |> rotx(tilt)`. No joint rest reads the place of a part, so the joints need one
  compile, unless something reads that place: a `to:`, a `by:`, an `attach`, a surface on the part (`dof_reach::place_unread`).
- **`arm(bend: b) |> scale((-1, 1, 1))`**, the other side of a machine, and an instance that a `let` holds. The compile for the joints alone
  kept each part of such a shape. A `scale` is a matrix that no geometry decides, so the shape loses its parts now. `align` and
  `rotate(…, about: center)` measure the instance, and it stays complete there.

| `aitna export glb --keys 192`, a machine with two arms | Compiles before | After |
|---|---|---|
| joints alone, a mirrored arm, a `fn` that reads the clock | 197 | 2 |
| and a mount that the clock turns with `rotx` | 588 | 394 |

**A blocker that is real** (a comparison: `(t < 0.4) * t`) still needs a compile for each key. Before, each of them had the full shape. Now
it has the parts that a joint needs and no more, after the same comparisons with full compiles. `--timings` counts them:
`joint_rests.reduced`.

**Left.** A part that the channel moves with no joint needs a compile for each key and one between each two keys. The compile has only the
parts that move. One compile could give those poses at all keys too, because each is a matrix of the arguments of `move` and `rotx`.

## AF-471 — a corner in the size of a part stops the export, and in its place it makes the clip dense

**Kind:** a refusal with no cause in the model, and too many keys · Rust exporter · found with AF-468 (2026-12-31)

**STATUS — FIXED (2026-12-31).** A quick phase such as
`min(1, max(0, (q - 0.2) / 0.3))` starts and ends with a corner: the speed changes at once. No straight way between two even keys follows it.

- **The size of a part.** The fit of the morph targets halves the spans that are too far off, three times at most. A corner needs more
  rounds, and each one costs one key there. So the fit goes on while the number of such spans does not grow. Before, the export stopped
  with `E-ANIM-TARGET`. A cube that grows with 2 quick phases exports now: 24 keys in 0.4 s, and 96 keys in 4 s.
- **The place of a part with no joint.** The bake took the corner for a curve and multiplied the keys of each track: `hexapod` with one
  such part had 385 keys and not 97. Now a corner gets one key of its own. See DECISIONS, "A corner of a part is one key".

## AF-489 — the roller cages of `planetary_gearbox` do not close the loop

**Kind:** a small jump in a showcase model · found with the count of loops that end in another pose (2026-12-31)

**STATUS — FIXED on `fix/gearbox-rollers`, approved by the user (2026-12-31).** The planet takes `ring_teeth`, and the pace of the rollers is the
nearest whole number of places. All 25 choices of the counts close exactly in both kernels. The speed is at most 1.8 % away from a roller that does
not slip (3 planets with 25 teeth), and the review finds no new contact.

The clip of 24 s repeats. The gears land on whole teeth, and nobody sees the repeat. The 17 rollers of each planet land 0.08 of a roller pitch
away from their first place: **2.3 mm** at the default counts. `joint cage` turns by `-turn * 5 / 12`.

**What closes it.** Against the carrier, the cage turns by `turn * (1 - r)`, and a planet makes `T = ring_teeth / teeth` turns in one loop
(2.714 at the default). The loop closes where `17 * T * (1 - r)` is a whole number.

| `r` | gap at the default | |
|---|---|---|
| `5 / 12` = 0.41667 | 2.3 mm | today |
| `0.415` | 0.17 mm | the ratio of a roller that does not slip: the radius of the pin is `0.83 * race` and that of the bore is `1.17 * race`, so `r = 0.83 / 2` |
| `1 - 27 * 21 / (17 * 57)` = 0.41486 | 0 | it is exact for 4 planets with 21 teeth alone |

At the other counts that the model offers, each fixed ratio leaves a gap of up to 18 mm. For all of them, round the number of roller pitches:
`1 - r = floor(0.585 * 17 * T + 0.5) / (17 * T)`. The `planet` then needs `T` as a param.

## AF-483 — the paint on the round wall of a turned part goes to the caps

**Kind:** wrong output with no message · both kernels · found with the probe of a worn mark (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `export_glb_cmd.rs::the_wall_of_a_turned_part_has_its_own_axis` and its twin in `test_eval.py`.

`part drum = cyl(0.16, 0.4) |> rotx(0.25◌)` with `finish (cylindrical on drum) with: red` painted the two end caps and a part of the
wall. A decal on that wall was smeared over the caps. A selector with no `axis:` took +Z in a `finish`, and the chart of a mount took the
axis of the drum. So one selector had two meanings.

With no `axis:` a `finish` now takes the axis of the host too (`geom::wall_axis`): of the first round operand, through its turns, a
`bevel`, a `shell` and a boolean. A host with no round operand keeps +Z. `conical` had the same defect. `spherical` reads no axis, and
`tubular` and `cap` had their planes from the host before.

## AF-476 — a pattern has a cut where two charts of a baked raster meet

**Kind:** a visible artifact · the GLB and the bake of the Blender backend · found on the worn hull of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `atlas.rs::the_margin_of_a_chart_holds_the_field_past_the_edge`.

The unwrap gives each direction of a surface its own chart, so on a rounded body two charts meet in a line. A viewer reads the
raster with a filter, and at the edge of a chart the filter mixes in the texels of the margin. The margin held a copy of the last
texels, and not the pattern. So a patch of rust that crosses the line showed a straight cut, one or two texels wide.

Each margin texel now takes the triangle beside it, and the bake evaluates the pattern in the plane of that triangle, past its edge.
`Atlas::skirt` and `bake.py::_skirt` are the twins. The layout, the sizes and each texel inside a chart stay as they were.

**What a margin cannot repair.** One chart held all triangles of a part that face one way and do not overlap in the plane, also of
surfaces that do not touch. Where the outline of one lay beside the other there was no margin, and a filtered read took a texel of the other
surface. On the worn strike craft this left faint marks of one texel at the seams of the hull. AF-259 repairs that: such surfaces have charts of
their own.

## AF-477 — the search for the size of a raster repeats its work, and a bake reads one pattern many times

**Kind:** time · the GLB writer · measured on the worn strike craft (`condition: 3`, one core, 2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `texbake.rs::a_shared_expression_gives_the_same_bits`. No byte of a file changes.

A `let` that a design uses in three layers is three equal subtrees after the design runs. The worn hull had 36 pattern leaves, and
19 of them were different, but the bake found the value of each of the 36 for each sample. `texeval::Shared` finds each distinct
subtree once. Where a mask is 0, `mix` reads its first operand only.

The search tries the sizes of a raster from the smallest. For each one it made the charts again, with their fold test, and it sorted
the triangles again. `atlas::Unwrap` and `raster_budget::Surface` hold both for all the sizes. The points of the search now go to all
the cores, as the texels of a bake do.

| One core | before | after |
|---|---|---|
| the search | 3.5 s | 1.8 s |
| the whole export | 48.4 s | 37.8 s |

## AF-482 — a cut that ends inside a curved wall keeps the old rule

**Kind:** a cut that is narrower than its source says, or that folds the wall, with a message · both kernels · the limit of the repair of
AF-312 (2026-12-31)

**STATUS — the seams are FIXED (2026-12-31), DECISIONS "A cut takes the whole of a seam". Two cases are OPEN,
below.** The review gives `W-CUT-WIDE` or `W-CUT-NARROW` for each open case.

Measured on 600 random solids: two or three bodies, turned at random, with a random cut of 1 to 20 mm.

| solids | the review, after the repair of the seams |
|---|---|
| 221 | gives no message. Before the repair they were 140, and before AF-312 they were 44 |
| 207 | gives a message: two parts of the new outline of one wall meet, so there is no room. The largest width that fits is built |
| 43 | gives a message: a straight edge vanishes, so there is no room |
| 95 | gives a message, because of the corner rule below |
| 9 | gives a message with the width that is built. The old cut had its whole width there and folded a face |
| 25 | gives a message with the width that is built, and the reason is not known (OPEN 4) |

"No room" is measured, and not read from the message: at the width that is built, two parts of the outline are nearer than half of it.
In the 460 solids with a message after AF-312, 195 were built with less than 1 % of their width. Now there are 51.

**OPEN 1: the corner rule. FIXED on upright posts with flat tops, for `round` (2026-12-31) and for `bevel` (2027-01-01), OPEN for the rest.** The outline of a wall can go
all the way round the end of another face, with an angle near 360°. Two round posts of different heights that touch have such a point where
the lower top meets the higher wall. The new corner of a side and the next one is then far away, or nowhere.

```
t = shape {
  part p = (cyl(0.1196, 0.2878) ∪ (cyl(0.0941, 0.2845) |> move((0.0677, 0.0361, 0.035)))) |> round(0.0046)
}
```

**The rule of the user:** the radius stays the same all along. A form that gets narrower towards the point is out, and so is a step.

**What is built** (`bevel/sheet/pivot.rs`, `bevel/ball.rs`, `sheet.py::Pivot`, DECISIONS "`round(r)` fills the inside edges first"): the ball
of the fill pivots over the rim, and the ball of the round follows it. Measured on 300 random pairs of posts. Only 6 had the whole radius
before.

| pairs | the radius that is built |
|---|---|
| 197 | the radius that is written |
| 92 | more than half of it, with `W-CUT-NARROW`. The low top is too narrow for the ball |
| 11 | 10 % to 50 % of it, with the same message |

**What keeps the old rule and its message:**

- a cut with a selector;
- a top that is not flat, or that leans, and a wall that is not at a right angle to it;
- a crease that is not parallel to the normal of that top;
- a corner with more than three edges.

`cyl(0.1, 0.3) ∪ (cyl(0.1, 0.18) |> move((0.05, 0, -0.06))) |> bevel(0.012)` was built 0.18 mm wide. It has its 12 mm now.

**FIXED: a sharp tip sent a corner of the new outline far away, with no message** (2026-12-31). A post that leans goes round the end of its
flat face with a tip of a few degrees. The new outline had a spike there, 50 widths long, and the solid left its own box:

```
(cyl(0.1, 0.3) ∪ (cyl(0.0706, 0.1122) |> rotx(0.2714) |> move((-0.0089, 0.0442, 0.0148)))) |> round(0.0039)
```

Now a tip where the corner goes more than 10 widths away does not fit, and the older cut with its message stays.

**FIXED: the place of the solid changed the radius that is built** (2027-01-01). Two posts of radius 0.5 with their axes 0.135 apart had
their whole `round(0.0335)` after a `move`, and 0.016 before it. The last ball touches a line between two facets there, and the new outline
goes down on that line and back. Its two edges crossed or not by a rounding. Now such a spike is a triangle of its own in both kernels. The
new case "posts of two heights" of `generative_mesh_laws.py` found it.

**FIXED: a cut of a selection that ends inside a wall** (2026-12-31).

```
t = shape {
  let s = cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))
  part p = s |> round(edges(s, direction: (0, 0, 1)), radius: 0.01)
}
```

The upright seam of the bar has a cut, and the two curved seams at its ends stay sharp. So the cut ends at an edge that stays sharp, in the
middle of the wall. `Sheets` refused such a corner, and the plain cut folded the wall. Now the new outline of a wall stops on the line of
the sharp edge (`sheet.rs::with_chords`), and a flat face ends the cut. The two walls beside one sharp edge can stop at different places on it,
so each of them has both points. A face across the end of the cut gets a new side from the one stop to the other.

In 600 random solids with a cut of a selection, 415 have the whole width (347 before), and 3 fold a face with a message (34 before). The 3 have OPEN 1.

**FIXED: a cut of a selection that folds a face kept its whole width** (2026-12-31). The kernel builds the width that the message named, as it
does for a cut with no selector. In this program the post is 1.8 mm from the edge of the block. The round had 0.013 with a fold, and it has
0.000874 now, with no fold:

```
(cube((0.2246, 0.1839, 0.1256)) ∪ (cyl(0.0661, 0.2645) |> move((-0.0001, 0.0241, 0.0205)))) |> round(0.013)
```

**OPEN 4: not explained.** Two of the 25. The message says that a face has no room, and no two parts of the outline meet:

```
(cube((0.2994, 0.1385, 0.0609)) ∪ (sphere(0.0758) |> rotx(1.3351) |> move((-0.0345, -0.0634, -0.028)))) |> round(0.0072)
(sphere(0.1078) ∪ (cube((0.3461, 0.1487, 0.1174)) |> move((-0.0502, 0.0074, 0.061)))) |> bevel(0.0124)
```

**Way round it.** Cut each solid before the union. With a selector, cut all edges of the part.

## AF-490 — `edges(s)` with no filter names the lines between the facets of a curved wall

**Kind:** a selector that names the mesh and not the shape · both kernels · found with a lever at `--geometry-detail high` (2026-12-31)

**STATUS — FIXED (2026-12-31),** DECISIONS "`edges(s)` names real edges only". No part of the corpus moves: the three programs that use an
unfiltered `edges(s)` have flat faces only.

```
lever = shape {
  let s = cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))
  part hub = s |> round(edges(s), radius: 0.004)
}
```

**What happens.** The round cuts each line between two facets of the hub. The part has 12,528 triangles, and `s |> round(0.004)` has 3,984.
`edges.rs::raw_segments` drops those lines (`whole_edges`, AF-393) only when the selector has a filter.

At `--geometry-detail high` the facets are too narrow for a cut on both sides. The kernel cut 2.181 mm there and folded a face, and its message said
that 0.454 mm fits. Since AF-482 it builds the 0.454 mm with no fold. `round(0.004)` has its whole width at `high`. The export keeps the mesh
of `standard` for this part, and says so.

**The repair.** Both kernels leave out a line where the two facets lie on one smooth surface (`Reader::one_wall`), with a filter and without.
The needle triangles of a boolean go away first, because one of them breaks a seam into parts.

## AF-487 — a flat face of a mirrored solid reads the pattern in the mirrored space, and the solid beside it does not

**Kind:** a visible seam in a pattern, and a kernel divergence · found on the worn hull of the strike craft (2026-12-31)

**STATUS — FIXED (RULED 2026-12-31), in both kernels.** See DECISIONS, "The wall of a cut shows the grain of the solid that is cut". Held by
`grain_of_a_copy.rs` and `test_geo.py::test_grain_of_a_copy`. A
plain `|> move` or turn keeps the rule of today (RULED 2026-12-31). The rest of this entry is the finding.

```aitna
halves = shape {
  part a = weld(mirror(axis:x) of { box((0.1, 0, 0), (0.5, 0.4, 0.4)) }) ∖ box((-0.3, -0.1, 0.2), (0.3, 0.5, 0.5))
  finish a with: material(base_colour: pattern(noise, pitch: 0.2), roughness: 0.7)
}
```

The cut makes a wall at `x = -0.3` in the mirrored half. The top of that half meets the wall in one edge. The table has the point of
the texture space that each face reads there, and at the outer edge of the same top.

| place | face | Rust | Blender |
|---|---|---|---|
| `(-0.3, y, 0.4)` | the top, of the mirrored box | `x = 0.3` | `x = -0.3` |
| `(-0.3, y, 0.4)` | the wall, of the tool | `x = -0.3` | `x = -0.3` |
| `(-0.5, y, 0.4)` | the top, of the mirrored box | `x = 0.5` | `x = 0.5` |

- **Rust** gives each face the space of the operand that it comes from. The pattern jumps at the edge: 0.393 on the top and 0.447 on the wall.
- **Blender** keeps the space for each vertex, and the top and the wall share one. There is no jump. But the top then runs from `0.5` to `-0.3` over
  0.2 m, so its pattern is four times as dense as it should be.

**What the documents say.** DECISIONS, "A texture follows the part's object space" (R13): a `mirror` copy shows mirrored grain, and "a modelling
operation inside the part's definition (`|> scale`, a boolean) makes new geometry in the same frame and leaves the grain alone, as a longer cut from
the same stock would". That supports a third reading, which no kernel has: the wall of a cut shows the grain of the solid that is CUT. The top and the wall
then both read `x = 0.3`, with no jump and no squeeze. R18 marks the transform of the copy and says nothing on which operand gives the space of a cut wall. For `∪`
two solids with different spaces meet, and a jump is then right.

**Where it shows.** On the hull of the strike craft at `condition: 3`: 5 of the 20 largest colour jumps at an edge were checked by their coordinates, and each
one is this.

**Counts (63 programs with a pattern).** The wall of a cut with the grain of the solid that is cut changes 5 (`strike_craft` at `condition: 3`, `inlaid_table`,
`night_runner`, `planetary_gearbox`, `stewart_platform`). One pattern through two mirrored halves would change 8. A plain `|> move` or turn that carries its
grain, against R13 and R18, would change 25. Without a change of the law, Blender still needs a repair: it holds one point of the texture space for each vertex, so a
face between two spaces is stretched.

## AF-491 — flush copies in one `weld` read the pattern of each other

**Kind:** wrong output with no message · both kernels · found with AF-487 (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by the rows "three flush boards" and "four flush boards" of `grain_cases.json`.

```aitna
star = shape {
  part a = weld(place(ring(count: 3, radius: 0)) of { box((-0.2, -0.03, 0), (0.2, 0.03, 0.03)) })
  finish a with: material(base_colour: pattern(noise, pitch: 0.02), roughness: 0.6)
}
```

The tops of the three boards lie in one plane. The second union got the first two as one flat face, and one triangle spoke for the whole face. So 15 of 94
triangles read the wood of another board. Blender fused the faces of two boards in the same way.

A flat face now stays in pieces where two texture spaces meet. In Rust this is so only in a part whose finish holds a pattern (`csg::patterned`), because an edge that
stays costs triangles. A part with a plain colour keeps its triangles.

## AF-492 — a board that `align` puts into a frame leaves its grain behind

**Kind:** a gap in a rule · both kernels · found with AF-487 (2026-12-31)

**STATUS — FIXED (2026-12-31).** See DECISIONS, "`align` is a placement, so the grain goes along". Held by three rows of `grain_cases.json`.

`place(ring(count: 3, radius: 0.5)) of { f: Frame -> plank() |> align(f) }` turned the board, and the pattern stood still in space. So the end of the board
showed long grain. The same layout without `align` was right. Five programs of the corpus use `align`. The look changes in one, and there on one part: the
concrete feet of the light masts of `speedway`.

## AF-463 — a mark vanishes from a turned part that a boolean trims, with no message

**Kind:** a silent error · both kernels · found with the marks of the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** The face of `planar(normal: N) on s` now comes from the shape that is turned, and not from its turned box
(`geom::face_aabb`, `Env._reach`). It is exact for the moves, turns, unions, hulls, extrudes, lofts and revolves of boxes, round primitives and
polygons. A region from `fill` has bounds too: a union with one took the place of its other operand. `mark_place_probe` pins the cases.
**A mark that paints no triangle is never silent**: `W-FINISH-EMPTY` in the review, and now a warning of the export. Before, a mark beside its
face gave no row at all. AF-495 has what is left.

```aitna
a = shape {
  # a wedge that is turned until its top is level
  part p = (polygon([(0, 0), (2, 0), (2, 0.2), (0, 0.3)]) |> extrude(1) |> rotx(0.25◌) |> roty(-atan2(0.05, 1), about: origin)) ∩ box((0.3, -0.9, -1), (1.9, -0.1, 1))
  surface top = planar(normal: (0, 0, 1)) on p
  surface m = quad(0.3, 0.3) on top @ center
  finish p with: material(base_colour: (0.2, 0.4, 0.2))
  finish m with: material(base_colour: (0.8, 0.02, 0.02))
}
```

`check` gives no diagnostic, the export succeeds, and the GLB has no mark. With `0.2997` in place of the last `1` of the box,
which is just above the real top, the mark is there.

**The cause.** `planar_on_solid` (`chart.rs`) puts the plane of the face at the side of the box round the part. That box is an estimate: it
turns the box of the wedge and not the wedge, so it is 0.1 too high here. `select::on_plane` then finds no triangle near the plane. A smaller
error moves the mark from its place, or drops it from some of the triangles.

## AF-474 — a `∪` with an empty shape loses the sort, and the mark vanishes

**Kind:** a silent error in a layout, an export error in the other form · both kernels · found with the marks of
the strike craft (2026-12-31)

**STATUS — FIXED (2026-12-31).** `∅ ∪ x = x`, as op-sem §1 says. Only an empty `Group` counted as ∅, and an empty `weld` did not. The layout
then had no mark, and the finish took the owner of the face: it painted the WHOLE part. Now a bundle or a `weld` of no copy is ∅, also when it
is moved or inside another bundle (`loft::is_empty`). A copy of ∅ is no mark, and a mark of ∅ paints nothing with no message, as `count: 0`
does. A `finish` of a layout of solids on a face is `E-SORT` in the build.

```aitna
fn some(n: Scalar): Surface = weld(map(count: floor(n)) of { i: index -> disc(0.3) })
a = shape {
  part p = box((-0.05, 0, 0), (0.05, 6, 2))
  surface s = planar(normal: (1, 0, 0)) on p
  surface m = linear(count: 1, offset: 0.1) on s of { some(0) ∪ disc(0.2) }      # no mark in the GLB, and no message
  finish m with: material(base_colour: (0.8, 0.02, 0.02))
}
```

`surface m = (some(0) ∪ disc(0.2)) on s @ center` passes `check` too, and the export stops with "`… on …` has no meaning in this
position". `disc(0.2) ∖ some(0)` is correct, and so is the union when `some` has one copy. A `let empty: Surface = …` in the body of
the shape repairs it, and a `let` in the body of a `fn` does not.

## AF-493 — the loss of a texture does not know that the surface is dark or behind glass

**Kind:** a file that is larger than it must be · the export (`raster_budget::loss`) · 2026-12-31

**STATUS — OPEN.** Found with `aitna export glb aitna/eval/programs/glass_paperweight.aitna --texture-detail high`.

The export measures the detail that a viewer loses, and gives a larger raster to a material that loses much. The felt below the paperweight
has a bump of 0.15 noise, and its raster loses 4.6 of 255 at 1024 px. So `high` gives it 2048 px, and the file goes from 2.3 to 9.4 MB. In a render, near
or far, I find no difference: the felt is almost black, and it lies behind glass.

- For a bump, the measure compares the light that a WHITE surface sends back. The base colour of the felt is 0.02, so the light that
  differs is about 2 % of that.
- The measure sees each surface with nothing in front of it.

**Proposed fix.** Weigh the loss by what the surface can show. For a bump: the diffuse part times the luminance of the base colour, and the gloss as it is
now. For a surface behind another part: times the transmission of what covers it from each of a few directions, which needs a
ray for each point. The first one is a small change and answers this case. It also changes sizes at `standard`, so it needs a ruling and new pictures.

## AF-499 — `gap:` on a ribbon does not give the distance that is written

*Since 2027-01-01 `u` runs along the profile and `v` along the rail. The coordinates and the rows below have the order of before.*

**Kind:** wrong placement, silent · both kernels, and both checkers · found with the lights of the race track (2026-12-31)

**STATUS — FIXED, both kernels and both checkers (2026-12-31).**

```aitna
rows = shape {
  let b: Path = segment((0, 20, 0), (15.7, 20, 0))
  let across: Path = segment((-0.1, 0, 0), (0.1, 0, 0))
  let straight: Surface = sweep(across) along b
  part on_line = linear(count: 5, gap: (1, 0)) on straight of { cube(0.1) }     # 3.925 apart
}
```

The ribbon is not the cause. The same row is wrong on each face that has lengths: a flat face, a `disc`, a cylinder wall, a straight
`revolve`, a ribbon, and a region of each. A cone, a sphere, a tube, a loft and a slanted `revolve` refuse `gap:` and `offset:` (`E-CAP`).

| | written | built before | now |
|---|---|---|---|
| 1 | `linear(gap: (1, 0))`, `offset:` too | the band from 1 to 0, so the whole face, from its end | `E-ARG`, with the repair |
| 2 | `gap: 1..5`, a row or an axis of a `grid` | 1 and 5 as FRACTIONS: 16 m apart on a face of 16 m, or all copies at the end of a ribbon | the band from 1 m to 5 m |
| 3 | `linear(5, 1) on s`, `grid(1, 5, 1) on s` | the step is dropped, and the copies fill the face | the step |
| 4 | two spacings; `grid(gap: 1..5)`; `linear(gap: 10%)` | one is dropped; the steps 1 and 5; 0.1 m | `E-ARG`, `E-ARG`, `E-SORT` |

A build has a pair of numbers for `(1, 0)` and for `1..0`. A rule of 2026-07-28 read both as a band. Each of the seven rows in the repo
with a pair meant a step (RESEARCH, "A `Range` and a flat 2-tuple").

**Programs that change:** `console` (the dials on the drum and the lamps on the lip), its small copy `row_on_ribbon_probe`, and `banked_racetrack`
(the stripes and the lamps). They
have the numbers of their authors now, `gap: 0.09`. No program of the gallery and no example of the editor has such a row.
The probe is `row_step_probe`.

**Part 5 — a ribbon that bends in its own plane, FIXED.** The step was measured along the RAIL. A row that lies off the rail had another
distance: on an arc of radius 10 with a ribbon 4 wide, `gap: 1` gave 1.2 at `v = 0` and 0.8 at `v = 1`. At a corner of 90° the
steps of one row differed too. Now the step is the arc length of the line that the copies stand on. A `grid` of more than one row cannot
have that in each row and keep its columns straight, so it is `E-CAP`, with the repair (op-sem §3.8). An arch and an upright wall have
lines of one length, so they stay legal. No program of the corpus changes.

**Part 6 is AF-500.**

*Proposal.* `χ(u, v)` puts the point `v` of the profile, by its arc length, in the frame of the section at `u`, as the sweep itself does. It needs a
number of its own and goes before part 5, because part 5 measures the same line.

## AF-497 — two flat shapes that do not touch give a wrong mesh in the reference

**Kind:** wrong geometry with no message · the reference (Blender) only, Rust is right · found by the first program of
`docs/language/together/border-round-an-edge.md`, in a comparison of the two kernels (2026-12-31)

**STATUS — FIXED (2026-12-31).** Held by `test_geo.py::test_planar_csg_pieces`.

```aitna
s = shape {
  part p = (quad(0.04, 0.01) ∪ (disc(0.0045) |> move((0.062, 0.013, 0)))) |> extrude(0.004)
}
```

The disc got 15 times its area, and the quad got almost none. A boolean of flat shapes takes the outlines of the result and
fills them again with `mathutils.geometry.tessellate_polygon`. That function takes one outline and its holes. With two separate
outlines it can give the indices of another order of the points. Two discs with the same number of points came out right, so the
defect was easy to miss. Each separate piece is now filled by itself, with its own holes (`realize.py::_fill_contours`).

## AF-494 — `annulus(inner, outer)` takes an inner radius that is larger than the outer one

**Kind:** a silent error · both checkers · found with the bounds of AF-463 (2026-12-31)

**STATUS — FIXED (2026-12-31).** `annulus(0.2, 0.1) |> extrude(-0.5)` passed `check`. The face of the ring was then upside down, so the extrude
went up and not down. For two constants, `inner >= outer` is `E-ARG` in both checkers. For a value that the build calculates, `inner > outer` is the same
error there. A ring that a param closes (`inner = outer`) is an empty shape, and the build takes it.

## AF-495 — `planar(normal: N) on s` is not on the shape where a boolean cut the farthest point away

**Kind:** a part that floats with no message · both kernels · what is left of AF-463 (2026-12-31)

**STATUS — OPEN for a cut with no proof (2027-01-01).** A face reads the box of `bounds(s)` now, so it is on the shape wherever that box has a
proof: a post whose top a wider cylinder cuts off has its face at the cut. Without a proof, the bounds of `a ∩ b` are what the bounds of `a`
and of `b` share, and the bounds of `a ∖ b` are those of `a`. Where the cut removes the farthest point, the face is above the shape. The top of this part is at y = 0.205, and the face is at y = 0.540:

```aitna
part p = (sphere(0.4) |> scale((1, 2, 1)) |> rotz(0.5)) ∩ (polygon([(0, 0), (1, 0), (0.4, 1)]) |> extrude(0.7) |> rotx(1))
part q = disc(0.02) |> move(planar(normal: (0, 1, 0)) on p @ center)
```

A MARK on such a face is a warning (`W-FINISH-EMPTY`). A
mount on it is not.

**Proposed fix.** The evaluator has no mesh, so it can not read the vertices. The build has the mesh: it can compare the plane of each `planar`
mount with the mesh of the host, and warn when no triangle lies in it.

## AF-506 — a boolean with an empty boolean gave the other shape

**Kind:** silent wrong model, Rust kernel · found by a random law for `bounds` · 2026-12-31

**STATUS — FIXED (2026-12-31).** `(cube(1) ∩ far) ∩ cube(0.5)`, where `far` does not touch the cube, gave `cube(0.5)`. So did
`(cube(1) ∩ far) ∖ cube(0.5)`. Blender gives nothing for both, as the laws `∅ ∩ x = ∅` and `∅ ∖ x = ∅` say. AF-224 fixed the laws for an
`∅` that the evaluator can see. An `∅` that a boolean leaves exists only in the mesh, and `realize` returned the operand that had one.
`empty_boolean_probe` and the EMPTY laws of `generative_mesh_laws` hold it.

## AF-500 — a copy on a ribbon stands beside it when the profile is not centred on the rail

*Since 2027-01-01 `u` runs along the profile and `v` along the rail. The coordinates and the rows below have the order of before.*

**Kind:** wrong placement, silent · both kernels · found with AF-499 (2026-12-31)

**STATUS — FIXED, both kernels (2026-12-31).** The law is in op-sem §3.8.

```aitna
beside = shape {
  let ribbon: Surface = sweep(segment((2, 0, 0), (3, 0, 0))) along segment((0, 20, 0), (15.7, 20, 0))
  part strip = ribbon |> thicken(0.01)                                     # y = 22 to 23
  part post = cube(0.1) |> move(ribbon @ (0.5, 0.5))                       # was y = 20, in the air
}
```

The chart of a ribbon read the WIDTH of the profile alone, from its first point to its last, and laid it flat across the rail with its middle on
the rail. So `ribbon @ (u, v)`, a row, a grid, a mark and an `attach` were wrong for a profile beside the rail, for an upright one, and for a
curved one (the copies stood on its chord). A profile that is centred on the rail along +X was right, and nearly each program draws that.
The chart now reads the profile in the frame of the section, as the sweep and the chart of a tube do. Two things follow:

- `v` runs along the profile, by its length, and not across the rail.
- The front is rail × profile, as the spec said already. A profile that is drawn backwards has its front on the other side.
- The sweep drops the z of an open profile, so the width does too. A profile along z alone, `segment((0, 0, -0.4), (0, 0, 0.4))`, gives a strip of no
  width: a seat on it is now an E-CAP, and it was a seat on a surface that is not there. One fixed ribbon of the random programs (`fuzz_sorts.py`)
  was such a strip, and it is now an upright one.

**Programs that move:** `sweep_ribbon_probe` alone, whose profile is upright. The IR of the other 411 programs is the same, and so is the GLB, byte for
byte, of each other program with a `sweep`. The new probe is `ribbon_profile_probe`.

## AF-503 — a length on a surface that is stretched unevenly is another length

**Kind:** wrong placement, silent · both kernels · found with AF-499 (2026-12-31)

**STATUS — FIXED, both kernels (2027-01-01).** `grid(rows: 3, cols: 1, gap: 1)` on `quad(4, 4) |> scale((1, 2, 1))` put its copies 2 apart. The chart scaled both of its
extents by the factor of the X axis (`Chart.transformed`). Each extent has the stretch of its own direction now, for a flat face, the
face of a stretched solid, a ribbon, and a cylinder that is stretched along its axis. A cylinder that became an ellipse has no one stretch along `u`, so a
metric spacing is `E-CAP` there, with the repair. An even scale and a mirror give the same numbers as before, bit for bit. No program of the corpus changes.

## AF-504 — `radius:` of a ring on a ribbon that bends is no circle

*Since 2027-01-01 `u` runs along the profile and `v` along the rail. The coordinates and the rows below have the order of before.*

**Kind:** wrong placement, silent · both kernels · found with AF-499 (2026-12-31)

**STATUS — FIXED, both kernels (2026-12-31).** `radial(count: 4, radius: 1, at: (0.5, 0))` on a ribbon 4 wide on an arc of radius 10 put its copies 1.51 and
1.20 apart, and not 1.41. The lines of that ribbon have different lengths, so no circle of one radius lies on it. A `ring` and a `radial` are
`E-CAP` there now, with the repair. A straight ribbon, an arch and an upright wall stay legal, and a wall beside its rail has its true radius
now. No program of the corpus gets the error, and none changes.

## AF-505 — a copy on a tube beside a corner of its rail stands off the tube

**Kind:** wrong placement, silent · both kernels · found with AF-500 (2026-12-31)

**STATUS — FIXED, both kernels (2027-01-01).** At a corner of the rail, the sweep puts a ring on the mitre, and a straight run goes from there to the next ring by
straight lines. The chart of the wall kept the full radius on that run. On a tube of radius 1 with a run of 8 before the corner, the seats were off the surface
by 0.002 at a corner of 15°, 0.02 at 45°, 0.07 at 90° and 0.15 at 135°, and by 0.30 at 135° for a section that lies beside its rail. Now they are on it.

On a smooth rail the rings are samples alone, and the seat stays on the exact tube, as before. The place of a seat does not depend on the
detail of an export.

A raised or cut mark beside such a corner is right now too, because it reads the same chart. On a tube of radius 0.1 with a corner of 90°, an `emboss` of
4 mm stood up to 9.8 mm off the wall, and an `engrave` of 4 mm was as little as 0.5 mm deep. A `finish` was right before.

**Programs that move:** none. `export_detail.rs` holds that a seat has one place at each detail.

## AF-496 — two animated params of one joint: only one of them moves it

**Kind:** a wrong motion with no message · both kernels, the export · 2026-12-31

**STATUS — FIXED (2026-12-31).**

```aitna
two = shape {
  param clock: ratio in 0..1 = 0
  param amount: ratio in 0..1 = 0
  part a = cube(1)
  part b = cube(1) |> move((3, 0, 0))
  let h: distance = amount * (1 + cos(tau * clock))
  joint j = slide b to: (segment((3, 0, 0), (3, 0, 1))) -> s = h
  clip go = {
    animate clock loop period: 4
    animate amount over 0.5..1 loop period: 4
  }
}
```

A wave that grows was a straight line in the GLB. The bake made one track for each param with the other params at rest, and the track of the
last line replaced the others. `aitna anim`, `render --anim` and the Blender export did the same.

- **The export** samples the joint with all params of the clip at their values (`anim/together.rs`), and it looks for jumps on that path.
  The clips of the corpus do not change: no program had such a joint.
- **The live view was right** for a joint with an exact function of its params, which is nearly each one. A joint with none (a `hash` of a param)
  read one table after the other. The view now builds the model again for these params (`ChannelTracks::drop_shared`).
- **The review was right.** `W-CLASH` binds all params of a pose together, so it tested the true motion while the file held another one. That is why no
  rule said a thing.
- **`E-ANIM`** is new for the two cases that no file can hold: a line on the joint and a line on its param, and a `once` line and a line that
  repeats outside the clips. The export has `E-ANIM-TARGET` for the same cases through an instance, which the checker does not see.

## AF-507 — an export with two clocks that meet late does not end

**Kind:** an export that hangs · Rust exporter · found by the random programs (2027-01-01)

**STATUS — FIXED (2027-01-01).** It came with the corner keys of AF-471.

```aitna
a = shape {
  part arm = cube(0.5)
  joint j = slide arm to: (segment((0, 0, 0), (1, 0, 0))) -> slip: ratio in 0..1 rest: 0
  animate slip pingpong period: 2.38
  param t: ratio in 0..1 = 0
  part b = cube(0.5) |> scale((1, 1, 1 + t)) |> move((3, 0, 0))
  animate t pingpong period: 1.51
}
```

The periods meet again only after 359.38 s, and `t` turns back 475 times in this clip. Each turn is a corner. The search for one corner takes about 30 compiles,
and after EACH of them the look at the clip began again at its first key. So the time was the corners times the keys. Now the search asks for
its compiles one by one, and the distance of a corner from the way of a part does not read the other keys again (`part_motion::Way`).

| Periods | Keys | Before | Now |
|---|---|---|---|
| 2.3 and 1.1 s | 640 | 1.0 s | 0.08 s |
| 2.38 and 1.5 s | 2,584 | 44 s | 0.4 s |
| 2.38 and 1.51 s | 2,824 | more than 200 s | 0.5 s |

The files have the same bytes. A clip whose channels turn back more often than the 2,400 keys that a clip can have is refused before the search
(`anim.rs::turns_over_limit`). That message and `W-ANIM-KEYS` name the periods, when they meet, and near ones that meet sooner.

## AF-502 — `fill(∂ region)` and each other use of `∂` of a flat shape as a path does not build in Rust

**Kind:** kernel divergence, an error in Rust · found by the generative lane (2026-12-31)

**STATUS — FIXED (2026-12-31).** The outline of a flat shape is a closed Path with exact pieces in
both kernels (op-sem §3.7.1, "The outline of a region"). A shape with a hole, or with two islands, has
no single outline, and both kernels say so.

## AF-511 — a joint on nested layouts lost its exact pivot in the reference

**Kind:** the two kernels differ in the last digit of a pivot · Python reference · found by the
generative lane, seeds 2026123112841 and 2026123115369 (2026-12-31)

**STATUS — FIXED (2026-12-31).** The product of the layouts gave each number in a larger number field
than the number needs. The degree then passed the limit of 512, and the reference rounded the pivot.
`exactnum.smallest` writes each number in its smallest field, as the Rust kernel does.

## AF-512 — two clocks with a very long common loop make an export slow

**Kind:** time of an export · Rust (`anim.rs`) · found by the generative lane (2026-12-31)

**STATUS — OPEN for a refusal.** A generated program that took 73 s takes 0.7 s since AF-507. An export that ends
in E-ANIM-TARGET can still be slow: here 26 s, and more than 60 s with two clips beside it.

```aitna
a = shape {
  part fan = cone(0.5, 0.83, 0.16)
  joint f = spin fan to:(axis((0, 0, 1))) -> turn: angle in 0..tau rest: 0
  animate f loop rate: 1.33 ease: remap(steps(6), 0.15, 0.64)
  param t: ratio in 0..1 = 0
  part p = cone(0.31, 0.53, 0.09) |> scale((1, 1, 1 + t)) |> move((5.49, -1.41, 0.71))
  animate t over 0..0.5 loop period: 1.63 ease: sine.out
}
```

The periods meet again only after 16300 s, so the clip can never hold the motion.

**Proposed fix.** `turns_over_limit` refuses such a clip before the search, and it counts a channel that starts
again at another value. Here it does not stop the search; find which channel it leaves out.

## AF-513 — a thin tube around a closed rail with a sharp corner is refused as a fold

**Kind:** a false refusal, loud · Rust · found by the generative lane (2026-12-31)

**STATUS — FIXED (2027-01-01).** A crossing that is not deeper than two steps of an f32 is a touch, in the sweep and in
the operand gate. The ruling allows it because the mesh stays watertight, and the tests hold that (DECISIONS, "A `sweep`
that folds through itself is REFUSED, not healed", the amendment).

```aitna
a = shape {
  part q = sweep(disc(0.01)) along (polyline([(0,0,0), (1,0,0), (0,1,0), (0,0,0)]))
}
```

The build stopped with "folds through itself", for each radius and for each start point. The walls at
the corner touch. The predicate is exact, but it read rounded positions, and these crossed by 3e-17 m.

A real crossing at a corner is still refused. At an inward corner the walls cross to 3 % of the radius.
At the 21° corner of `(0,0,0), (0.37,0,0.185), (0,0.94,0), (0,0,0)`, a tube of radius 0.01 crosses itself by
2.7e-6 m from this start point and builds from the other two.

## AF-514 — a `where` that names a false `bool` gives no W-WHERE-REST

**Kind:** a missing warning · both checkers · found by the generative lane (2026-12-31)

**STATUS — OPEN.**

```aitna
a = shape {
  param open: bool = false
  where open                  # false at rest, and no message
  part p = cube((1, 1, 1))
}
```

A comparison of two numbers gives the warning. The fold that decides a `where` reads numbers and
comparisons, and it does not read the default value of a `bool` parameter.

**Proposed fix.** Give the fold the defaults of the `bool` parameters, and `not`, `and` and `or`, in both
checkers (`_scalar_folder`, `scalar_fold_x`). A corpus program can then get a new warning, so read the
review of the corpus after the change.

## AF-515 — `bevel` of two coaxial cones with a very small top is refused

**Kind:** a loud refusal with a way out · Rust (`bevel.rs`, `OPENED`) · found by the generative lane,
seed 2027010200644 (2026-12-31)

**STATUS — OPEN.** `cone(0.26, 0.55, 0.03) ∪ cone(0.3, 0.26, 0.11) |> bevel(0.01)` stops with "its corners
do not fit". A radius of 0.005 builds, and so does a top of 0.05 with the radius 0.01. The cut of the
top rim takes a third of its radius, and no wall of the model is that thin.
Seed 2027010602890 stops with the same text: `loft(ngon(5, 0.1), disc(0.28) |> move((0, 0, 0.53))) ∪ cone(0.38, 0.37, 0.18) |> round(0.02)`.

**Proposed fix.** Find which two cuts do not meet, and name that edge in the message.

## AF-516 — a turned ring of frames differs by one unit in the last place between the kernels

**Kind:** the two kernels differ in the last bit of a matrix · found by the generative lane (2026-12-31)

**STATUS — OPEN.**

```aitna
a = shape {
  part p = place(ring(count: 2, radius: 0.41, start: 0.044◌) |> rotate(30°, (1, 1, 0))) of { f: Frame -> cyl(0.04, 0.1) |> align(f) }
}
```

In `geo.items[0].child.mat.m[1]` the reference has `-0.19022398841925914` and Rust has
`-0.19022398841925917`. The Rust number is the correctly rounded exact value. In the reference the
products in `Mat4.__matmul__` and `xform_point` have the field degree 800, which is over the limit of 512, so the reference
rounds them. The values themselves lie in a field of degree 400. An angle of 0.04 turns, or a
turn about one axis, gives equal bits. Why Rust has the better number here is not found.

**Proposed fix.** Reduce a coefficient to its smallest field before the test of the limit, in both
kernels (`exactnum._cnorm`, `exactnum::cnorm`). Then the answer does not depend on the order of the
operations. A reduction at that degree takes 0.3 s in the reference, 7 s for this program, so it
needs a faster test for a subfield. The limit is normative (op-sem, `DEGREE_CEILING`).

## AF-517 — `break` of two parts stops when one cell only touches a part

**Kind:** an error for a correct program, loud · Rust (`pieces.rs`) · found by the generative lane,
seed 2027010300029 (2026-12-31)

**STATUS — OPEN.**

```aitna
a = shape {
  part cone_a = cone(0.32, 0.55, 0.17) |> move((4.64, 0.26, 0.97))
  part hex = prism(6, 0.41, 0.41) |> move((4.46, 0.54, 0.63))
  break [cone_a, hex] with: fracture(dist: grid, nx: 3, ny: 2, nz: 2)
}
```

The export stops with "a piece of `hex` has no volume: Empty". Each of the two parts breaks alone.

**Proposed fix.** `one_body` leaves out a fragment with no volume, and refuses only a piece in which
no fragment has a volume.

## AF-518 — a tube along an edge has no chart

**Kind:** a loud refusal of a correct program, both kernels · found by the generative lane, seed
2027010302885 (2026-12-31)

**STATUS — OPEN.** `box(…) |> align((sweep(disc(0.02)) along (edge)) @ center)`, where `edge` is the
intersection of the outlines of two faces of a cube, stops with "E-CAP: surface is not charted — sweep
ribbon has a degenerate rail". The edge has a length, and the same tube along `polyline([a, b])` has a chart.

**Proposed fix.** The chart samples the rail of an `Edges` node, as the realizer does. Until then the
message must say that the rail is an edge.

## AF-519 — the `v` extent of a seat on a moved cube differs in the last digits between the kernels

**Kind:** the two kernels differ by 3e-14 in one number · found by the generative lane, seed 2027010501042
(2027-01-01)

**STATUS — OPEN.**

```aitna
a = shape {
  part p = cyl(0.04, 0.13) |> move((planar(normal: (1, 0, 0)) on (cube(1.1) |> move((-0.07, 0.18, -0.17)) |> move((0.02, -0.12, -0.04)))) @ (0.56, 0.45))
}
```

In `parts[0].placement_basis_v[2]` the reference has `1.1000000000000167` and Rust has `1.099999999999989`. The
side of the cube is 1.1. The seeds 608904 and 610212 differ by one unit in the last place of a translation, which can
be another cause. Both kernels seem to take a difference of two rounded points; the cause is not
found.

**Proposed fix.** Take the extent from the chart of the face, which has it exactly.

## AF-520 — a flat region whose hole touches its outline does not fill

**Kind:** a loud refusal with a wrong reason · Rust · found by the generative lane (2027-01-01)

**STATUS — OPEN.** `part p = ngon(3, 0.26) ∩ annulus(0.13, 0.25)` stops with "the fill of a planar region folds
over itself". The circle of 0.13 touches each side of the triangle, so the region falls apart into three
corners that meet in points. With a hole of 0.12 or 0.14 the part builds.

**Proposed fix.** Cut the region at a point where two outlines touch, or say that the hole touches the outline.

## AF-521 — a `loft` of sections that lie in one plane is a solid with no volume

**Kind:** a silent error · both kernels · found in `instrument_console` (2027-01-01)

**STATUS — FIXED (2027-01-01).** `quad(w, h)` lies flat, and a `move` along y keeps it there. So this cabinet was a flat sheet, and no message said so:

```aitna
part cabinet = loft(quad(1, 0.9) |> move((0, -0.35, 0)), quad(1, 0.35) |> move((0, 0.35, 0)))
```

It is `E-ARG` in both checkers where the text shows the heights as constants, and `E-ARG` in the build in each other case. A solid `hull` had the
same rule. A loft of outlines or of open paths in one plane is a flat sheet, and it stays legal.

## AF-530 — a closure parameter with the name of a part gives a false binding cycle

**Kind:** the checker refuses a correct program · found in a probe of `scale:` (2027-01-01)

**STATUS — FIXED (2027-01-01).**

```aitna
t = shape {
  part bar = sweep(quad(0.1), scale: { s -> 1 - 0.5 * s }) along segment((0, 0, 0), (0, 0, 0.5))
  part s = sphere(0.1) |> align(cap(at: end) on bar @ center)
}
```

Both checkers said `E-CONSTR binding cycle through 'bar'`. The `s` of the closure is its own parameter, but the
graph of the bindings read it as the part `s`. With `{ q -> 1 - 0.5 * q }` the program is valid.

**Fix.** The graph of `check_binding_cycles` reads `refgraph.free_names` (`tree.rs::free_names`), which leaves out a name
that a closure, a `fn` or a block binds itself. A block binds its locals in order, so `let b = b` in a block still reads
the `b` outside.

## AF-531 — a layout on a face of an attached part stayed where the part was drawn

**Kind:** silent wrong geometry, in both kernels · found by the proof of `I-HAND-PLACED` (2027-01-02)

**STATUS — FIXED (2027-01-02).**

```aitna
t = shape {
  part bus = cube(0.4)
  part panel = cube((0.7, 0.04, 0.36))
  attach panel to:((planar(normal: (1, 0, 0)) on bus) @ center) by:(planar(normal: (-1, 0, 0)) on panel)
  part cells = grid(rows: 1, cols: 1, gap: (0.08, 0.08)) on (planar(normal: (0, 1, 0)) on panel) of { cube((0.06, 0.06, 0.01)) }
}
```

The panel goes to x = 0.2 … 0.9, and the cell stayed at x = 0, inside the bus. A port of an attached instance did the same. The
cheatsheet says that a selector charts the part where its seat put it. That was true for `attach … to:`, which runs after the seats, and
false for a layout, because the parts are built before the seats. No program of the corpus had the form.

**Fix.** A layout on a face of one host part is a passenger of that part: it takes the seat of the host in the same fold that carries a part
attached to it (semantics section 5, "A face carries a layout"). `layout_carry_probe` holds each kind of host.

## AF-532 — another expression that reads an attached part reads it as drawn

**Kind:** silent, and the two readings are both possible · found with AF-531 (2027-01-02)

**STATUS — OPEN.** `part cap = panel ∩ cube(0.3)`, `cube(0.1) |> move((planar(normal: (0, 1, 0)) on panel) @ center)` and `bounds(panel)` read
`panel` before its `attach` moves it. For a `map` and a `mirror` the checker gives `W-REL-STAMP`. For these forms it gives nothing.

**Proposed fix.** The same warning for each part that reads an attached part in its own geometry, with the repair: `attach` the new part too,
or build it from the `let` that both share. To read the part at its seat instead would change what a name means, so it needs a decision.

## AF-533 — `W-REL-OPAQUE` calls `bounds(s)` a user function, and the seat on it loses its host

**Kind:** a wrong word in a message, and a gap · found with the check of the release notes (2027-01-02)

The cheatsheet tells an author to seat a part on `bounds(rod)`. The attach then gets `W-REL-OPAQUE`:

```aitna
fit = shape {
  part rod = prism(6, 0.1, 1)
  let top = planar(normal: (0, 0, 1)) on bounds(rod)
  part cap = cube((0.3, 0.3, 0.02))
  attach cap to: (top @ center) by: (planar(normal: (0, 0, -1)) on cap)
}
```

`bounds` is a built-in head, and the message says "an opaque user function". `aitna measure` shows no host for `cap`, so the cap does not
ride with a rod that a joint moves. The place itself is right.

**Proposed fix.** `bounds(s)` of one part carries the membership of that part, so the cap rides with it. For a group of parts that
different joints move there is no one host, and the message names `bounds`.

## AF-501 — a cut leaves a face that lies back on the next one, with no message

**Kind:** two faces at one place with opposite normals, which can flicker or look dark · both kernels · found with random solids (2026-12-31)

**STATUS — FIXED (2027-01-01).** The smallest example is the rim of a slot in a round post:

```aitna
t = shape {
  let s = cyl(0.071, 0.26) ∖ (cube((0.2694, 0.054, 0.1025)) |> rotz(1.5707963) |> move((0.0446, -0.0628, 0.03)))
  part p = s |> bevel(edges(s, normal: (0, -1, 0)), radius: 0.0013)
}
```

No program of the repository had one: 4,713 parts of 437 programs. Of 600 random solids with a cut of a selection, 58 had one, and 15 of them gave
no message at all. Of 600 with no selector, 27 had one, and 10 gave no message. Now no solid has one without `W-CUT-WIDE` or `W-CUT-NARROW`.

| cause | kernel | repair |
|---|---|---|
| a cut that ends at an inside corner puts a chord in the outline of the flat face, and the flat end of the cut takes the rest back | Rust | `bevel/flat.rs` fills such a face again from its own outline |
| short steps of a curve vanish beside a corner, and two old points go to one new corner. Each of them built its own arc there | both | the points share one arc |
| a strip has no room, and it folds over its neighbour or leaves the box of the solid | both | the largest width with no such fault, with `W-CUT-NARROW`. Where each width has one, the cut stays, with `W-CUT-WIDE` |

**Also FIXED: an arc left the solid where two cuts with different angles meet.** At the end of a slot, an edge of 14° and an edge of 90° had one
corner. The two tangents of the arc there were 1.2 and 4.9 mm long. No circle has both, and the mean circle left the solid by 14.7 mm, with
no message. Where one tangent is more than 1.5 times the other, the arc is now a conic with the same ends and tangents (`arc_point`). A conic
stays inside the corner.

`W-CUT-WIDE` still says that the cut folds a face, and there the face stays double (11 of the 1,200 solids).

## AF-508 — the checker took `fuse` of two solids for a flat shape

**Kind:** false refusal, both checkers · found by the law BOX of `generative_mesh_laws` · 2027-01-01

**STATUS — FIXED (2027-01-01).** `fuse([sphere(0.5), cube(1)]) ∪ cube(1)` was E-SORT, "mixes a Surface and a Solid". Both kernels build `fuse` as
`weld`, so the two words have one rule in the checkers now.

## AF-523 — a sweep gets thinner at a sharp corner of its rail

**STATUS — FIXED (2027-01-01).** A bar of 0.16 × 0.16 around a corner of 90°:

```aitna
t = shape {
  part p = sweep(quad(0.16, 0.16), up: (0, 0, 1)) along polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)])
}
```

The section at the corner lay in the plane between the two directions, but it kept the size of the profile. In that plane a miter is longer
by `1 / cos(θ/2)`, with `θ` the angle of the turn. So at 90° the bar narrowed to 71 % of its width, and its volume was 0.0262 and not 0.0307.
Both kernels did this (`bm_sweep`, `law_sweep`, `_bm_sweep`, `_bm_law_sweep`). The plan of 2026-08-06 (§10.2) reads the behaviour as a miter,
and "a `sweep` denotes the region that its profile covers" asks for one.

**The fix.** Stretch the section at a corner by `1 / cos(θ/2)` in the direction of the turn. The factor is 1 on a straight rail, and on a
sampled curve it differs from 1 by less than the error of the sampling. It changes the look of each sweep along a `polyline` with a sharp corner.
Both kernels have it (`frame_law.py::miter`, `frame_law.rs::miter`), and `bounds(…)` of such a sweep is the box of the miter (`extent.py`,
`extent.rs`): the far point of the corner was missing there. With `corner: pivot`, `bounds` has no exact box yet and says so. `corner: pivot`
and `corner: fillet(r)` are the choices beside the miter (DECISIONS, "A sharp corner of a `sweep` is a miter").

## AF-524 — a filled profile that turns through a part of a circle is not a closed solid

**STATUS — OPEN (2027-01-01).** The random programs found it (seed 1369). The same program without the `break` exports, and the
review then gives no mass and no message:

```aitna
t = shape {
  part p = quad(0.22, 0.5) |> rotx(90°) |> move((0.5, 0, 0)) |> revolve(1.833)
  break p with: fracture(count: 5)
}
```

The Rust export stops with "part `p` does not break: boolean operand a is not a closed oriented surface (a directed edge is used twice)". The
angle has no influence. The winding of a cap against the wall is the first place to look. Nobody ran the program in Blender.

## AF-525 — a mark over a small corner of a tube with flat sides is cut short at the corner

**STATUS — OPEN (2027-01-01).** A mark can lie over a corner of the rail that turns by at most 0.35 rad. On a flat side, on the outside of
the turn, the relief has no line of points at the corner, so its top runs straight across:

```aitna
t = shape {
  part q = sweep(quad(0.16, 0.16), up: (0, 0, 1)) along polyline([(0, 0, 0), (0.6, 0, 0), (1.17, 0.185, 0)])
  surface m = quad(0.03, 0.05) on (tubular on q) @ (0.875, 0.5)
  emboss m depth: 0.004
}
```

The mark has 70 % of its volume at 18° and 80 % at 12°. The mesh is closed, and the two kernels agree. A round section and a mark
beside the corner are right. Before the miter of AF-523 it was 68 % and 61 %. The fix is a line of points of the relief on each corner
of the rail that the mark crosses, as `Bends.cells` has it for the grid of a decal. A mark beside such a small corner also leans a
little, by 4 mm in 50 mm at most on a bar of 0.16: the miters of AF-526 do not include the small corners.

## AF-526 — a mark on a leg beside a miter is a parallelogram

**STATUS — FIXED (2027-01-01).** A square decal on the top of a bar with a corner of 90° leaned by 38° near the corner and by 25° at the
middle of the leg, and on the outer side it was 13 % too long:

```aitna
t = shape {
  part q = sweep(quad(0.16, 0.16), up: (0, 0, 1)) along polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)])
  surface m = quad(0.05, 0.05) on (tubular on q) @ (0.625, 0.25)
  emboss m depth: 0.01
}
```

The sections of a leg turn from the plane of the miter to the plane across the rail, so a line of one `v` is not square to the rail.
The map of a mark read `v` as a length along the leg. Now it unrolls the leg, which is exact (`_run_lean`, `tube.rs::Run`). The volume
of the mark did not show the fault, because a lean keeps the area.
