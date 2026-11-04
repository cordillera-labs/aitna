# Parameter-space sampling: one program as a procedural generator

**Status: DESIGN THREAD STUB, UNRATIFIED (2026-08-18, Alex). Unsequenced;
nothing here gates the spine. Retires to `completed/` when a sampling
surface ships, or into DEFERRED.md if rejected.**

## The observation (Alex, 2026-08-18)

An `.aitna` file with declared geometry domains is ALREADY a procedural
generator: sample every declared domain with a vector and realize. One
program denotes a **family** of assets; a point in the unit hypercube picks
a member. The declared typed domains — the animation contract and the
validity bounds on every DOF — double as the sampling measure, for free.

One more interpreter of one surface: the domains already serve posing
(the IDE ranges every joint DOF by its declared domain), checking (values
outside a domain are refused), and physical-plausibility lint (the
reachable configuration space IS the domain product). The **sampler** reads
the same domains as a distribution and explores them for variety.

Nothing new needs declaring. A program with declared domains is sampleable.

## Why this is cheap

Domain expansion already exists on the consumer side (the checker and the
IDE posing panel both range values by declared domain, never by ad-hoc
bounds). A sampler is the same expansion plus a vector→value map and a
build call: `sample(program, v: [0,1]^n) → asset`. The CLI/wasm surface
could be one function.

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
  other. Sampling is thus a design pressure toward well-factored DOF —
  a family whose members all look right is a program whose params are the
  RIGHT params.
- **Scene population** composes with the Phase 5 merge pass
  (`2026-08-18-static-merge-and-scene-budget-export.md`): populate a scene
  with k sampled variants of a program, then budget-merge — procedural
  variety at scene-build time with a bounded runtime cost.

## Demo / IDE surface (Alex, 2026-08-18: strong early-showcase candidate)

The capability implies an interface, and the interface is a thin layer over
shipped machinery: the static IDE already compiles, realizes, and poses
every joint DOF client-side in wasm, exports GLB, and shares by URL
(`2026-08-08-static-serverless-ide.md`, Parts 1–13). A **procedural
generator panel** over an open `.aitna` file:

- one control per declared `param`, ranged by its declared domain (the
  posing panel already does exactly this for joint DOF — same pattern,
  different binding target),
- **randomize** (seed field + dice button; seed → vector via the Q1 fixed
  PRNG so a seed is shareable), **lock/pin** per param (Q3 partial
  vectors: pin the style, roll the sizes),
- a **variant gallery**: k thumbnails realized from k vectors, click to
  adopt one into the editor — the "family, not asset" moment made visible
  in one screen,
- share-by-URL carries program + vector (or seed), so a specific variant
  is a link — the identity story demonstrated, not explained.

Why it's the right early showcase: it demonstrates the algebra's central
claim (one program denotes a family; capabilities are interpreters) with
zero new language surface, it's interactive within seconds of opening an
example, and no neighboring system can copy it cheaply — their assets
don't carry declared domains. Cost is dominated by UI, not core: realize
of k variants reuses the existing compile/realize worker; a coarse
LOD/res cap keeps the gallery responsive.

Sequencing: needs nothing from Phase 3–5. It can ship against today's
mesh path as soon as the Q1/Q2 vector conventions are fixed — worth
fixing those two answers early for this reason.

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
