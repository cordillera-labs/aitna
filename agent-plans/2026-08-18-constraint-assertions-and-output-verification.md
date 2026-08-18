# Constraint assertions and compiled-output verification

**Status: DESIGN THREAD STUB, UNRATIFIED (2026-08-18). Not sequenced — a
language-surface question (normative-first: reference + spec + goldens
before any port). This file retires to `completed/` when both surfaces ship
or the thread is explicitly rejected into DEFERRED.md.**

Two related verification surfaces, one story: an Aitna program should be
able to STATE what must be true of its compiled output, and the toolchain
should be able to CHECK it — deterministically, from the artifact.

## 1. Constraint assertions (language/tooling surface)

Machine-checkable dimensional and structural assertions over the program's
own named structure:

- a constraint = **anchor path + measure recipe + comparator + tolerance**
  (e.g. wheel diameter within ±10% of 0.66; exactly 2 fenders; leg count
  = 3; two named faces parallel within 1°),
- measured from compiled output (mesh/scene or GLB) by resolving the same
  named parts/anchors the program declares — no external annotation layer,
- reported with a four-way outcome per constraint: **passed /
  measured-fail / unaddressable anchor / missing artifact** — "couldn't
  measure" must stay distinguishable from "measured wrong",
- aggregate scoring = coverage × conditional accuracy (both reported).

Why this is worth first-class treatment: every external evaluation of
code-native generation reduces to exactly this shape (published state of
the art scores 51/52 against frozen specs with `measure:` recipes over
named scene-graph anchors — and the spec format itself is unreleased).
Aitna already carries the named parts, anchors, and typed dimensions the
recipes need; a system where the constraint spec is part of the authored
artifact rather than a sidecar would be the first of its kind, and the
same machinery doubles as a conformance gate for the kernels.

Open questions: in-language `assert` blocks vs a sidecar spec file (leaning
in-language for authoring + a derived machine-readable export); the measure
recipe vocabulary (distances, diameters, counts, angles, parallelism,
symmetry — start from what the eval corpus actually asserts); whether
tolerances default from the value's declared domain.

## 2. Compiled-output integrity lint (CLI surface)

A deterministic, reference-free battery over compiled output — `aitna`
CLI verify pass and/or IDE panel:

- **mesh census** per part: watertight, manifold, open/non-manifold edge
  counts, wire edges, loose verts (prior art: a working Blender-side
  prototype exists — bucket rules and thresholds are proven; this is a
  fresh implementation over our own mesh types, not a port),
- **joint geometric validity**: rotation axis lies on the moving part;
  the articulated sweep of each joint/DOF over its declared range is
  collision-free against the rest of the asset,
- **primitive residual** (informational, not a gate): best-of
  plane/sphere/cylinder fit per part as % of part size — a cleanliness
  signal for generated or imported structure,
- reported per part and in aggregate; never blocking by default.

Relationship to the constraint assertions: the lint is the fixed battery
everyone gets for free; assertions are the per-asset spec the author adds.
Both read the same compiled artifact and the same named structure, and
both belong to the open toolchain (they verify programs; they carry no
data pipeline).

Sequencing note: the lint needs only the mesh kernel (post-Phase-3); the
assertion checker needs stable anchor resolution in compiled output
(Phase 4's export naming). Neither gates the spine.
