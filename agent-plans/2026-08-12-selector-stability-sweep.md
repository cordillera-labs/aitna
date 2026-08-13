# Plan: the selector stability sweep

**Date:** 2026-08-12
**Status:** PARKED (2026-08-12) — surveyed, NOT ratified, NOT started, and NOT
scheduled. Alex ratified the direction and the tier the same day, then parked it:
a nice-to-have, not a priority. Seven decisions (§6) must be settled before anyone
builds it, and D7 (measure the corpus first) comes before all of them.

**Trigger to un-park:** an asset whose selector is provably stable at defaults and
wrong at one end of a declared domain — i.e. the failure this file predicts, met in
practice. Failing that, any work that already rebuilds the corpus across parameter
samples (a resolution-invariance sweep, a profiles pass) makes the marginal cost of
this check small enough to fold in.

**Thesis.** Aitna's selector law is already ratified: a selector names a feature by
MEANING and must survive parameterization (`DECISIONS.md`, "Selectors name a feature
by MEANING"; `spec/aitna_cheatsheet.md`, "Selectors must survive parameterization").
The realizer already CHECKS a weaker version of it — but only at one point in the
parameter space, the defaults. This plan checks it across the domain the author
declared.

**Provenance.** Written out of the subscripting decision (`DECISIONS.md`, "Aitna has
no subscripting", 2026-08-12). The argument FOR subscripting was stability: a
meaning-based selector has tie and degeneracy cases where it silently picks a
different face. The counter-argument that won is that those cases are LOUD
(`B-FINISH-EMPTY` / `B-FINISH-AMBIGUOUS`) where an ordinal's are silent. This plan
closes the remaining half of that argument: today the advisories speak only about
the geometry as built at `param_values`, so a selector that is unambiguous at
defaults and ambiguous at `angle = 0.4` reports nothing.

---

## 1. What exists today

`aitna/bpy/render.py` (`:1335-1370`) emits two advisories while applying finishes:

- **`B-FINISH-AMBIGUOUS`** — a `planar` finish matched N disjoint faces, not one:
  "the normal names a whole family here; narrow it".
- **`B-FINISH-EMPTY`** — matched no faces: "a normal that matches no face is usually
  OFF-AXIS (e.g. `(1,1,0)` on a box)".

Both run ONCE, against the mesh built at the current `AssetIR.param_values`. The
bevel/round selector path has no equivalent advisory at all (§6 D4).

The instrument this plan needs is not new either. `mesh_equiv` already grades a
solid by metric properties rather than by triangulation, and `fuzz_drive` already
runs isolated Blender builds with wall-clock and memory caps. The sweep is those two
patterns pointed at one asset's own declared domain.

---

## 2. The check

For each selector S in an asset, and each parameter P that S's geometry depends on:

1. Sample P's declared domain (§6 D1).
2. Rebuild the geometry at that sample (§6 D2 — what rebuild costs and what may be
   held fixed).
3. Re-resolve S against the rebuilt mesh, and record its RESOLUTION KEY (§6 D3).
4. Report when the key changes across the sweep, naming the parameter VALUE where it
   flips — the thing an author needs to reproduce it.

The cheapest useful version records only the MATCH COUNT, which is exactly what the
two existing advisories already compute. `1 → 2` is the tie; `1 → 0` is the
off-axis drift; `1 → 1` with a different face is the silent swap that motivates
D3's richer key.

---

## 3. Why this is worth building

1. **It checks a ratified law that is currently only asserted.** "Selectors must
   survive parameterization" is in the cheatsheet and `DECISIONS.md`, and no gate
   tests it.
2. **It is the honest completion of the no-subscript decision.** That decision rests
   on "a meaning-based selector fails loudly". Today it fails loudly only at the
   defaults, and this closes the gap rather than leaving the argument half-true.
3. **The failure it catches is expensive to find by hand.** The author sees correct
   geometry at defaults, ships, and the asset paints the wrong face at one end of a
   slider. That is the AF-16 shape of bug: a render/selection fault that looks like
   an authoring fault.
4. **It generalizes past finishes.** The same sweep answers the same question for
   `bevel`/`round` selectors, mounts and `attach` targets (§6 D4).

---

## 4. Where it runs

The **intensive review tier**, never the checker. Resolving a selector needs a
realized mesh, and the sweep needs one PER SAMPLE, so this is minutes of Blender or
`aitna realize` per asset, not milliseconds of inference. The tier already exists
(`standard` / `intensive` in the geometry advisories; the IDE exposes
`standard`/`animation`/`mechanical`, AF-11).

Consequences the design must respect:

- A plain `--gate` run must not get slower. Any sweep is opt-in, matching the
  gate-perf rule the harness already follows (`CONTRIBUTING.md`, the opt-in gate
  paths section).
- The sweep must be interruptible and capped. `fuzz_drive`'s per-seed subprocess
  with a wall-clock kill and a memory cap is the precedent, and the reason for it
  (one pathological build ground an 11GB box for half an hour) applies here.

---

## 5. What it reports

A finding names the selector, the parameter, the value where the resolution
changed, and both resolutions:

```
W-SELECT-UNSTABLE  finish on `planar(normal:(0,0,1)) on lid`
  stable for lid_tilt in 0.00 .. 0.31 (1 face)
  at lid_tilt = 0.35 it matches 2 faces — the normal names a family there
  narrow it: `faces from <operand>`, or a more specific selector
```

The code is a WARNING, not an error: the geometry is legal, and the author may
genuinely intend a family. Severity is D6.

---

## 6. Decisions to settle BEFORE building

### D1 — the sampling rule

Endpoints plus interior samples is the obvious start, and it is not obviously right:
a tie can live in a set of measure zero (exactly the tilt at which two faces become
coplanar) and slip between samples. Options: fixed N per domain; adaptive refinement
around a detected change; endpoints plus the values a `choice` domain enumerates;
or solving for the degeneracy analytically for the selector families where that is
possible (a normal-vs-normal tie is an angle equation). Recommend starting with
endpoints + N interior and reporting the sample count in the finding, so a MISS is
visible as a coverage limit rather than read as a pass.

### D2 — which parameters, and what a rebuild costs

Only params that trigger a geometry REBUILD matter; a DOF poses an existing mesh and
cannot change a face's identity. The op-sem already draws that line. Open: whether a
multi-param asset sweeps each param independently (linear cost, misses interactions)
or a grid (combinatorial), and whether a param that no selector's geometry depends on
can be proved irrelevant and skipped.

### D3 — the resolution key

What counts as "the same face" across a rebuild? Match COUNT alone misses the silent
swap (`1 → 1`, different face). A metric key — outward normal, centroid, area, all
rounded — is the practical answer and has precedent in `mesh_equiv`'s metric vectors
and in `_face_polys`'s own `_fkey` (normal + centroid, rounded to 3 places). Open:
the rounding, and whether a face that legitimately MOVES with the parameter (a lid
face tilting) must be tracked as the same face rather than reported as a swap. That
last one is the hard case and it decides whether the whole check is usable.

### D4 — which selector sites are swept

`finish` is the one with advisories today. `bevel`/`round` selectors, `attach`
targets and mounts resolve the same way and have the same failure. Recommend
designing the sweep over one selector-resolution seam so all four ride it, rather
than growing a second instrument for bevel later.

### D5 — where it runs, and on what

Blender (`render.py`, where the advisories live) or the Rust realizer + `select.rs`
(where the IDE already forward-tests synthesized candidates, `synthesize.rs`)? The
Rust path is far faster and already Blender-free, which matters when the cost is one
rebuild per sample. Open whether both must agree — if the sweep is Rust-only, it
becomes a place the two implementations can silently diverge, which the repo's
differential discipline otherwise refuses.

### D6 — severity and tier

A warning (`W-*`) or a geometry advisory (`B-*`)? The existing siblings are `B-*`
and are produced by the realizer, which argues for `B-SELECT-UNSTABLE`. Open: whether
it fires in the `intensive` tier only, and whether an author can accept a finding in
source (an `# aitna-ignore` for a deliberately family-wide selector).

### D7 — the corpus baseline

Before this can gate anything it must be measured over the corpus: how many existing
selectors are unstable across their own declared domains? An instrument that fires on
half the corpus is a redesign, not a finding. Recommend measuring FIRST, publishing
the count in this file, and only then choosing severity — the same order the B-CARRY
work used (661 pairs measured, then the rule chosen).

---

## 7. Risks

1. **False positives on intended families.** `finish` on a family is legitimate
   (`edges(s, direction:)` selects many by design). The check must key on a selector
   that is SINGULAR at defaults and stops being so, not on plurality itself.
2. **Measure-zero ties slip between samples** (D1). The check can prove instability;
   it cannot prove stability. The finding text must not imply otherwise, and §5's
   wording says "stable for … in the sampled range" for that reason.
3. **Cost.** One rebuild per sample per param. Without D2's irrelevance pruning and
   D4's shared seam, this is the slowest thing in the repo.
4. **A second selector implementation.** If the sweep re-resolves selectors its own
   way rather than calling the realizer's resolver, it will drift from what actually
   paints, and report on a selector nobody runs.
5. **It reads as a lint.** The finding is about a PARAMETER RANGE, not a line of
   source. The IDE surface for it needs the slider value, not just a squiggle.

---

## 8. How this file retires

D1–D7 settle into `DECISIONS.md`; the instrument and its baseline into `TODO.md`
plus `CONTRIBUTING.md`'s gate table; the finding's code into
`spec/aitna_operational_semantics.md`'s diagnostics table. Move to
`agent-plans/completed/` only when the sweep has a corpus baseline and a tier.
