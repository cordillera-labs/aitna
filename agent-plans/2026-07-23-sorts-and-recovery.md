# Plan — path sorts (`segment` as a facet) + diagnostic recovery modes

**Date:** 2026-07-23
**Status:** design agreed, not implemented.

Two linked design changes spanning the **reference**, the **spec**, the **Rust
port** and the **CLI**. They are tracked together because the second is a
prerequisite for the first: the `segment(…)` coercion's failure mode is only
well-defined once the recovery policy is.

**Status:** design agreed, not implemented. **Normative-first** — reference +
spec + re-minted goldens land before the port follows. Nothing here is a port
bug; do not "fix" the Rust side first.

**How this file retires:** each part moves to `DECISIONS.md` when ratified and
implemented, or to `DEFERRED.md` with a trigger if it is parked. Delete the
section when it lands.

**Provenance.** Found 2026-07-22/23 while landing the tail-port campaign. The
`weld`/`segment` slice modelled `segment` as `Geo::Path{pts:[a,b]}` because the
reference's value is the bare tuple `("segment", a, b)`, which serialises as a
bare JSON array and cannot round-trip through serde's internally-tagged `Geo`
enum. Asking whether that collapse was *correct* — rather than merely
convenient — surfaced everything below.

---

## Part A — `segment` is a facet of `Path`, not a sibling sort

### A.1 The finding

**The type system already says a segment IS a path.** `checker.py:5074` types
`segment` as `T(PATH, FRAMED)` — the same sort as any other path — and
`_PATH_ANCHOR_HEADS` (`checker.py:3425`) lists it alongside `polyline`,
`catmull`, `arc`, `circle`, `rect`, `elbow`, `path`. The distinct tuple
representation is an artefact sitting *underneath* a type system that never
asked for it.

The governing question is therefore: **what can a segment do that is
geometrically impossible for a general path** — which may be curved, and may be
closed? Only those differences are legitimate. Everything else is an accident of
representation.

### A.2 What is genuinely segment-only

**1. Axis coercion (a real geometric law).** `_call_axis`
(`evaluator.py:981-989`) accepts *only* a segment: `axis(segment a b)` →
`("axis", midpoint, chord)`. Anything else falls through to a bare vector
through the origin. Its inverse `_call_path(<axis>)` (`evaluator.py:966-977`)
**returns a segment**. So a segment is precisely the bridge between the `AXIS`
and `PATH` sorts — a rotation line and a translation domain are the same two
points read two ways. This follows from "one constant direction", which no
curved path has.

**2. Never closed (a structural invariant).** A segment cannot close.
`circle`/`rect` Paths can; closedness tests are meaningful for them and vacuous
for a segment.

**Not a third law:** `chord == arc length == extent`. That does not make a
segment *behave* differently in `@ t`, `_profile_width` or ratio-DOF scaling —
it makes the shared formula exact rather than approximate.

### A.3 What is NOT segment-only (verified branch-by-branch)

Every consumer that branches on the `segment` tag computes an identical result
for a 2-point `Path`:

| site | segment branch | 2-point Path branch |
|---|---|---|
| `evaluator.py:1421` `_geo_path_pts` | `[a, b]` | `[a, b]` |
| `evaluator.py:4619` vs `:4627` joint pivot/axis | midpoint, `b−a` | `pts[0], pts[-1]` — same arithmetic, same expression order |
| `chart.py:634` `_profile_width` | `_len(b−a)` | `_len(pts[-1]−pts[0])` |
| `realize.py:302` vs `:306` sweep profile | `([a,b], [([0,1], False)], [])` | identical |
| `realize.py:346` `_open_profile_obj` (revolve) | `pts=[a,b]` | `pts=[a,b]` |

In particular the faceting concern is already handled: `realize.py:311` computes
`closed = len(pts) > 2 and …`, so a 2-point Path **cannot** close into the
"2-vert loop → double-sided strip that slabs under `offset`" failure the segment
special-case was written for. That special-case is now redundant and its comment
at `realize.py:299` is **stale**.

Discretisation is *not* a distinction either: a `catmull` stored as N sampled
points is a realization-fidelity concern that converges with N and is uniform
across backends. `<shape> @ 0.5` on a curved rail has clear intent at any N.

### A.4 The accidental divergences (defects, not laws)

**D1 — pose transport.** `_pose_anchor_value` (`evaluator.py:1783-1787`)
transports only the tuple shapes `("frame"|"axis"|"segment")` and leaves
"anything else as-is". So a `catmull` animation rail does **not** ride an
instance pose while a `segment` does. Nothing about straightness justifies that.
**All path-like anchors should transport.** (`_apply_mat`,
`evaluator.py:1690-1692`, bakes a segment's endpoints in place; a Path would
instead ride as `Xf(mat, Path)` — geometrically equal, different wire shape.)

**D2 — wire exposure.** Three nodes carry a raw `profile` field — `Extrude`
(`geo.py:294`), `Revolve` (`:300`), `Sweep` (`:312`) — plus `Loft`/`Skin`. Any
of them can hold a bare segment tuple. `revolve (segment a b)` is genuinely
authorable (`_open_profile_obj` exists precisely to screw an open profile). No
corpus asset does this today, so the port's Path modelling is currently
unobservable — but it is not sound.

### A.5 The design

**Straightness is a FACET on `PATH`, not a new sort.** The checker already types
as `T(sort, *facets)` — `T(PATH, FRAMED)` for `segment`, `T(SURFACE, PLANAR,
ONESIDED, EDGES)` for `fuse` (`checker.py:5495`), `T(SURFACE, ONESIDED, EDGES,
SPINE)` for a sweep along a path (`:5342`). A new top-level sort would force explicit widening
everywhere and multiply the lattice; a facet keeps widening automatic by
subsumption (a segment passed to `travel` just works, no coercion).

**Joint target sorts** — `hinge`/`spin`/`slide`/`travel` are the four kinds
(`GRAMMAR_SPEC:542`); `spin` is sugar for `hinge` + cyclic DOF + auto-`loop`
(`GRAMMAR_SPEC:893`), so only three primitives need rules:

| kind | `to:` admits | status |
|---|---|---|
| `hinge` / `spin` | `AXIS`, `FRAME` | **already enforced** — hard `E-SORT` on a Path (`checker.py:3607-3614`) |
| `slide` | `AXIS`, `FRAME`, `PATH & STRAIGHT` | **to do** — currently admits any Path |
| `travel` | `PATH` (curved or straight, open or closed) | **already correct** — arc-length sampled, closure handled (`evaluator.py:4710`) |

**`segment(<path>)` — the Path→Straight coercion**, completing the D7 ladder:
`AXIS ↔ SEGMENT` lossless both ways, `SEGMENT → PATH` free (subsumption),
`PATH → SEGMENT` checked. `hinge` gets the escape hatch by composition —
`axis(segment(foo.rail))` — with no new machinery, matching the `E-SORT` message
that already steers to `axis(segment …)`.

**Straightness predicate — exact and tolerance-free.** Recommend
`len(pts) == 2 && pts[0] != pts[1]`. Rationale:

- It is decidable and needs **no ε**. An ε-collinearity test would put a
  tolerance constant into a *correctness gate* — the first ε in the analytic
  tier, in a pipeline whose thesis is byte-exact determinism.
- **One predicate enforces both invariants**: a closed rail has
  `pts[0] == pts[-1]`, so it is either two identical points or more than two —
  rejected either way. Never-curved and never-closed fall out together.
- Cost: a straight-but-redundant `polyline [a, mid, b]` is rejected. Accept that
  and relax deliberately if a real case appears.

### A.6 What this fixes

The degeneracy is **dissolved rather than diagnosed**. Today a closed `rect`
rail on a `slide` passes the checker completely clean — `_curved_path_anchor`
(`checker.py:3495-3507`) matches only `arc`/`catmull`/`elbow`/`polyline`-with->2
-points and **says nothing about closedness**, so `circle`/`rect` slip through —
then degenerates to `axis = (0,0,0)` and a silently frozen DOF. (Observed: the
`segment` probe's closed `rect(0.5)` slide rail yields `rest: 0.0`.) Under the
new sorts that becomes a sort error pointing at `travel`, and `I-TRAVEL`'s
conservative syntactic curve-sniffing stops being load-bearing.

### A.7 Open questions

1. **Does `path(<axis>)` keep its name?** It already returns a segment, so it is
   `segment(<axis>)` in disguise.
2. **Undecidable straightness at the boundary.** `_curved_path_anchor`'s
   docstring notes it was left conservative because "a `.rail` may be straight".
   A rail reached through a field access cannot be proven straight
   syntactically — hence the coercion. Confirm the intended authoring pattern is
   `slide … to:segment(foo.rail)` and that the diagnostic steers there.
3. **Corpus cost.** Count `slide … to:` targets that are statically
   segment-shaped vs reached through a name/field, to size the breaking change
   before committing.

---

## Part B — diagnostic recovery: one evaluation semantics, two exit policies

### B.1 Requirement

An interactive IDE/modelling environment edits incrementally: the source is
*transiently invalid* while the user types. The whole model must not drop
because one part is mid-edit. An asset-generation pipeline wants the opposite —
any failure stops the build.

### B.2 Three recovery tiers, three states

| tier | today | IDE impact |
|---|---|---|
| **parse** | file-level all-or-nothing (`PARSE REJECT`; `ir_equiv` records one `parse_error` per file) | **worst** — mid-edit invalidity drops *every* shape in the file |
| **shape** | already resilient — "a per-shape compile error SKIPs, never aborts"; only I/O faults flip the exit code (`rust/aitna-cli/src/main.rs:88`, `:212`) | fine |
| **statement** | reference records into `EVAL_SKIPS` → `AssetIR.skips` (`ir.py:315-319`) and continues; the Rust port propagates (e.g. `env.eval_reliefs(…)?`) and kills the whole shape | editing one statement drops the whole shape |

**Measured 2026-07-31 (chart-coordinate slice):** the statement-tier gap has a
SECOND site, and it is structural, not an oversight in one call. `compile_static`'s
per-`part` loop does gate eval errors through `ref_eval_skip` — but `Attach` and
`Finish` are explicit no-ops in that same loop (`StmtKind::Attach {..} => {}`)
because they resolve in a LATER pass (`statement_attach_mat`/`world_attach_mat`;
the `reliefs` block), and that pass propagates with a bare `?`. So any attach- or
finish-tier error is shape-FATAL in Rust where the reference grants a per-statement
skip — confirmed on the already-accepting `relay_mast_kit.aitna`, which hits it via
the pre-existing "a stamped/instanced subject distributes its seat — not ported
(C4b)". Whatever B.3 lands must gate the attach/finish pass, not just the part loop.

**The parse tier is the one that hurts most and is least started** —
statement-boundary error recovery in the parser is a genuinely separate piece of
work, larger than the evaluator policy.

This reframes the existing debt item "Rust hard-errors where the reference
records a `skips` row". It is not parity book-keeping: **statement-tier recovery
is a prerequisite for the IDE mode to be useful at all.**

### B.3 The design

**Always evaluate resiliently; always record into `skips`; let the driver decide
whether a non-empty `skips` is fatal.** Strict mode becomes a policy over data
that already exists, not a second code path.

- **Never two evaluators.** That would make the IR mode-dependent and the
  differential could only ever gate one of them.
- The resilient path is **already the gated one** — `skips` rides the wire and
  is compared byte-exactly by `grammar_freeze/ir_equiv.py`. (The `dof frozen`
  FAIL cleared in the tail-port campaign was exactly that contract being wrong:
  `evaluator.py:4650-4656` records 17 rows for `harbor_crane` where the port
  recorded none.) So the IDE mode inherits existing coverage and strict mode is
  a thin wrapper over a tested path, rather than the reverse.

**Strict mode must not emit a partial wire.** The false all-clear that motivated
the whole differential campaign happened precisely because partial output was
indistinguishable from complete output — the port emitted a wire with dropped
anchors and edges and 36 curated goldens called it green. `skips`-non-empty is
the machine-checkable "this asset is incomplete" signal; strict mode must refuse
to hand a consumer an artifact carrying one.

**Consequence for Part A:** a failed `segment(…)` straightness proof records a
statement-level skip like anything else — the IDE shows it inline and keeps the
rest of the model; the pipeline fails the build at the end with that skip named.
No special case.

### B.4 Open questions

1. **Flag surface.** `--strict` / `--keep-going` on `aitna compile`, and which
   is the default per entry point (pipeline vs `ide_worker`).
2. **Skip ordering** must stay deterministic and byte-exact — it is wire data.
3. **Parser error recovery** — resume at the next statement boundary. Size
   separately; this is the large piece.

---

## Work breakdown (normative-first)

1. **Reference + spec**, Part A: `STRAIGHT` facet; joint target sorts;
   `segment(<path>)` coercion + predicate; fix **D1** (transport all path-like
   anchors). Re-mint affected goldens.
2. **Reference + spec**, Part B: statement-tier recovery wherever the port
   currently hard-errors; pin the `skips` contract.
3. **Port** follows both, gated by `ir_equiv` + minted probes.
4. **CLI**: the two exit policies; strict mode suppresses partial output.
5. **Parser error recovery** (separate, largest). Not required for 1–4.

## Debt items this reframes or retires

- *"`segment` modelled as `Geo::Path` (bare-tuple wire form)"* — retired by
  Part A: it becomes a real node with the `STRAIGHT` facet. Note the exposure is
  three `profile` fields plus `Loft`/`Skin`, not `Sweep.profile` alone.
- *"Rust hard-errors where the reference records a `skips` row"* — reframed by
  Part B as an IDE prerequisite, not parity book-keeping.
- *`_curved_path_anchor` misses `circle`/`rect`* — retired by Part A.6; the sort
  does the work instead of the syntactic sniff.
