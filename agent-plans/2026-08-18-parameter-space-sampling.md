# Parameter-space sampling: one program as a procedural generator

**Status: DESIGN THREAD STUB, UNRATIFIED (2026-08-18, Alex). Unsequenced;
nothing here gates the spine. Retires to `completed/` when a sampling
surface ships, or into DEFERRED.md if rejected.**

## The observation (Alex, 2026-08-18)

An `.aitna` file with declared geometry ranges for an optimizer is ALREADY a
procedural generator: sample every declared domain with a vector and realize.
One program denotes a **family** of assets; a point in the unit hypercube
picks a member. The declared typed domains — which exist so a numeric
optimizer owns bounded DOF — double as the sampling measure, for free.

Two consumers of one surface:

- the **optimizer** searches the space toward a reference (fit),
- the **sampler** explores the space for variety (generate).

Nothing new needs declaring. A program that is optimizable is sampleable.

## Why this is cheap

Bounds-from-declared-types derivation already exists on the consumer side
(the optimize loop expands a part's params to ranges from their declared
domains, never from ad-hoc bounds). A sampler is the same expansion plus a
vector→value map and a build call: `sample(program, v: [0,1]^n) → asset`.
The CLI/wasm surface could be one function.

## What makes it more than a toy

- **The vector is the variant's identity.** Deterministic realize means the
  vector (plus program hash) is a stable, content-addressable name for the
  variant — reproducible across machines, cacheable, diffable. A scene can
  store "program + n vectors" instead of n meshes.
- **Constraint assertions prune the space** (sibling thread:
  `2026-08-18-constraint-assertions-and-output-verification.md`): a sampled
  variant that violates a declared assertion is rejected — rejection
  sampling gives "all variants are valid" without narrowing the authored
  domains by hand. The assertions become the generator's validity oracle.
- **Authored priors, not just uniform.** Domains today imply uniform
  sampling; an author may want a variant distribution (mostly-medium crates,
  rare huge ones). A per-param prior (or just a documented convention that
  the vector is pre-warped by the caller) keeps the language surface
  minimal. Leaning: sampler stays uniform; distribution shaping is the
  caller's job.
- **Correlated variation** falls out of the language, not the sampler: if
  two dimensions must covary, the program authors one param and derives the
  other — which is exactly how the optimizer wants it too. The
  sampler-vs-optimizer duality is a design pressure toward well-factored
  DOF.
- **Scene population** composes with the Phase 5 merge pass
  (`2026-08-18-static-merge-and-scene-budget-export.md`): populate a scene
  with k sampled variants of a program, then budget-merge — procedural
  variety at scene-build time with a bounded runtime cost.

## Open questions

- Q1 — surface: CLI (`aitna sample prog.aitna --vec …` / `--seed …` /
  `--count k`) vs library/wasm call vs both. Seed → vector needs one fixed,
  documented PRNG so seeds are portable across implementations.
- Q2 — is the sample vector ordered by declaration order or by name? Name-
  keyed is robust to program edits; ordered is compact. Leaning: name-keyed
  wire form, ordered only as a convenience.
- Q3 — partial vectors: fix some params, sample the rest (the "family
  within a family" case — sample sizes but pin the style params). Probably
  yes and trivial.
- Q4 — interaction with discrete/count domains (integer counts, enum
  choices): sampling those changes topology, not just proportions. In
  scope — that's most of what makes variants read as different — but the
  identity/caching story must hash the realized structure, not assume
  fixed topology.
