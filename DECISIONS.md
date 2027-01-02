# Aitna — Design Decisions

Ratified "we decided to do X, because Y" records — the standing rationale behind
choices that aren't obvious from the code. Decisions that are already fully
specified in `spec/` are listed here only as one-line POINTERS (the spec is the
authority; this file is the index + the WHY for everything the spec doesn't own).
Decisions NOT to do something live in `DEFERRED.md`.

---

## Architecture

### The Typed IR is THE contract; backends are mechanical lowerings

Aitna's tooling is a pure core (`lex → parse → AST → check → Typed IR`), and the
Typed IR is the backend-neutral, total, denotational contract. Backends (bpy /
glTF / SDF, and the wasm realizer) are MECHANICAL lowerings that make zero semantic
decisions — they are trusted + golden-tested, never in the proof. Litmus test: if a
backend has to interpret or guess, semantics have leaked out of the core and belong
back in it. "Parse, don't validate" — the Typed IR is a distinct type from the AST.
WHY: it lets multiple backends (and a future wasm realizer) share one meaning, and
lets a soundness theorem target `check(ast)=Ok(ir) ⇒ denote(ir) defined` without
having to prove floating-point mesh equality (mesh == `denote(ir)` is tested within
ε, not proved).

### Rust core, optionally Lean-proved

The production tooling is being reimplemented in Rust (`#![forbid(unsafe)]`) as a
safe/fast core, with an OPTIONAL Lean-proved soundness theorem (Aeneas → Lean; Kani
for parser no-panic). The IR is the contract; the proof is a bonus, not a
precondition for shipping. Repo: `github.com/cordillera-labs/aitna`, dual-licensed
MIT OR Apache-2.0, DCO (no CLA).

### Deployment target: a self-contained web IDE (client compiles + realizes + renders)

The browser does ALL compile + realize + render (core → wasm); the server is
accounts/collab only. The one remaining interactive-path dependency on Blender is
geometry realization (IR → mesh) — a second lowering of the SAME IR, still a
tested-not-proved backend (load-bearing risk = the CSG kernel; candidate `manifold`,
wasm). WHY client-side compile: determinism, which makes collaboration a
CRDT-on-source-text problem rather than a shared-interpreter problem.

### Geometry backend: a MESH kernel (`manifold`) + our sampler + `gltf-json` — NOT a B-Rep CAD kernel

Aitna's geometry MEANING is mesh-boolean, fixed by the reference: primitives → mesh,
`Op(diff/union)` booleans, reliefs as tessellated `MeshData` cut into host geo,
sweep/loft/revolve as OUR OWN curve sampling → mesh. The contract is `mesh ==
denote(ir)` within ε. So any kernel must MATCH that meaning within ε — never redefine
it. Ratified 2026-07-22 (execution ordering in `ROADMAP.md` Phase 3):

- **CSG kernel = `manifold`** (elalish, Apache-2.0, wasm). Robust, deterministic,
  manifold-GUARANTEED triangle booleans — exactly `Op(diff/union)` + relief, and a
  strict upgrade over Blender for the web target (watertight output; robust on the
  co-planar / near-degenerate inputs that hung the reference — RESEARCH.md's 1e-7
  off-line weld). We are NOT bug-for-bug matching Blender's triangulation of planar
  faces (a non-planar quad has one shared split, see "A non-planar quad splits at the
  first corner of its loop"); the ε-gate
  matches the intended SOLID (volume / topology / sampled surface-distance). That is
  WHY the byte-exact→ε boundary sits precisely at mesh baking.
- **B-Rep/NURBS kernels (Truck, Fornjot) = REJECTED for the port.** Adopting one
  re-founds aitna on exact surfaces; the reference emits meshes, so there'd be nothing
  to ε-compare against the corpus — that is redefining the language, not porting it.
  (Exact fillet/chamfer as first-class SEMANTICS is a separate language-design
  question, not a backend swap — don't conflate them.)
- **Curve→mesh sampling = our OWN ported sampler**, not a NURBS lib. Parity means
  porting the existing sampler (Neumaier + bit-exact trig, ROADMAP Phase 2); a
  substitute evaluator would move every sampled point and break ε.
- **Export = `gltf-json`** (low-level), for the precise node-TRS + morph-weight +
  skin + rig-manifest control the animation IR needs (see "Animation lowers to
  node-TRS"). `mesh-tools`' opinionated builder is at most a static-mesh bootstrap.
- **Math = `glam`/`nalgebra`; `pars3d` = a testing aid** (export OBJ/STL to
  diff-render against the Blender goldens).

WHY provisional-until-spiked: the ONE open gate before this is irreversible is a
Phase-3-ENTRY spike proving `manifold`'s Rust binding + wasm build hold up AND its
booleans are DETERMINISTIC across platforms (CI vs browser) — the ε-gate needs a
stable golden. A determinism wobble there is the only thing that reopens the kernel
choice; pure-Rust robust mesh booleans are scarce (most Rust CSG crates fail on
exactly aitna's degenerate inputs).

### The core/server seam is server-calls-INTO-core — NOT a plugin framework

The stable contract is (Typed IR + a small `/api`); the server calls into the core.
Do NOT build an extension/plugin framework where the core calls out to plugins —
freeze the contract and guard its two seams instead:
- **The IR wire is golden-frozen, versioned MAJOR.minor** (glTF-style): `aitna_ir`
  = MAJOR (a shape change bumps it + updates goldens), `aitna_ir_minor` for additive
  fields; the reader rejects only a DIFFERENT MAJOR and ignores unknown fields
  (forward-compat). `test_ir_wire.py` serializes the corpus to committed goldens so
  the golden diff IS the contract change.
- **One import choke point:** all `.aitna` resolution funnels through
  `modules.resolve_path` + `modules.load`; `modules.import_root(root)` confines
  resolution to a root (rejects `../` escapes), OFF by default (local dev unchanged),
  flipped per-request by a multi-tenant server.

### E-ANIM is the load-bearing invariant that makes a browser renderer feasible

> **Amended 2026-12-29:** a rule of the GLB target, not of the language. See "The checker
> takes a target; GLB is the default and the primary one".

Animated params may feed ONLY rigid transforms / material channels, and since 2026-12-29 a size
that keeps the triangles (`vocab.RESIZES`) — meshes NEVER rebuild during animation. Consequence: static meshes + a rig manifest wire over
once, and the client drives joints with ZERO Blender round-trips; only a
geometry-hash change forces a rebuild. This is why the whole web-IDE pose loop can
run client-side. (The frame law is now a pure pose function `aitna/rigmath.py`,
consumed by realize/render and JS-ported for the client — no longer Blender-defined.)

### Animation lowers to node-TRS + morph weights; per-frame rebuild is offline-only

> **Amended 2026-12-29:** a rule of the GLB target, not of the language. See "The checker
> takes a target; GLB is the default and the primary one".

The canonical animation IR is what a game engine runs: node-TRS channels
(translation/rotation/scale) + skinning + morph-target weights + parent edges. The
runtime target (GLB → three/threlte) is the definition, NOT the Blender realizer.
Mapping: joints + isometric transform channels → node rotation/translation; scale
animation → node SCALE channel (glTF-native, not a morph); stable-topology vertex
morph → morph-target weights baked at export; carry → node parenting via a baked
SEAT node, but ONLY for AFFINE host motion (a morphing host emits no node to parent
to → carry-on-a-morph is `cinematic`, not realtime). Per-frame procedural rebuild
(topology-changing morphs, n-gon side count, combinator copy count) has NO realtime
form — it is authoring/preview + offline only.

**Built 2026-12-29 (AF-303, AF-272), in the Rust GLB writer and in both live viewports.**
`part_motion.rs` decides what a node can carry, from the compiled part and not from the source.
A part is a chain of transforms over a core. `M(v)` is the product of that chain at the channel
value `v`. If the core is the same at each value, the motion is `D(v) = M(v)·M(v₀)⁻¹`, where `v₀`
is the value of the build. `part_motion::frame` finds one rigid frame `B` for each part, for which
`D(v)·B = T·R·S`: its origin is the point that moves least, and its axes are the axes of the scale.
The outer node of the part has the tracks of `T`, `R` and `S`. The mesh node below it has `B⁻¹`.
The vertices do not change.

A change of the SHAPE is morph targets (`shape_motion.rs`, built 2026-12-29). The core of the part
is built at the keys, in the frame of the mesh at rest, so the node keeps the motion `D(v)` and the
two compose. The targets are the principal directions of the offsets of the vertices. The export adds
targets, and keys for their weights, until the largest distance from the exact form is inside 1e-4 of
the size of the part. A profile has a largest number of targets: 4 for `generic`, from the eight
morphed attributes that glTF 2.0 asks of each client (position and normal for each target).

`E-ANIM-TARGET` stops an export that cannot show a motion: a distance over that limit, a shear, other
triangles, a size of 0 at rest, a moving joint axis. `--force` writes the file and says it. The live
view builds the model again for such a channel, and there the row is `W-ANIM-GEOM`. The Blender export
skips all of these channels with a note, and a Blender render builds the mesh for each frame.

## Language decisions owned by spec/ (pointers)

- Grammar-freeze batch — parenthesized expression calls (replace juxtaposition;
  whitespace was load-bearing), `rest:` DOF clause (replaces the `=` default-vs-
  coupling pun), the logical-line rule, the 3-tier namespace with **declared-wins**,
  glued postfix `%` + prefix `√`/`sqrt`, and `|>` re-seated as the LOOSEST binary
  (r7, above `..`) — see `spec/GRAMMAR_SPEC.md` (esp. §1 batch list, §"Precedence").
- Reject-via-checker, not grammar (permissive parse + a single shared checker reject,
  so the CFG stays unambiguous and RD ≡ generated parser) — see
  `spec/GRAMMAR_SPEC.md` B1 (§663) and `GRAMMAR_SPEC_REDTEAM.md` B1.
- Coordinate witnesses are build-time (capability rows static, coordinates
  build-time) — see `spec/aitna_operational_semantics.md` §3.3 (§221). See also
  DEFERRED.md "Coplanarity as a static type".
- Transform-direction laws — vector / pseudovector (`det·M·v`) / covector (`M⁻ᵀ·v`),
  an IR/backend contract authors never see — `spec/aitna_operational_semantics.md`
  §3.2.1 (§153). (A grep gate keeps `pseudovector`/`covector` out of author-facing
  docs.)
- DOF units by sort (`ratio` = fraction of the rail/path, `distance`/`length` =
  absolute) — `spec/aitna_operational_semantics.md` §"DOF units by sort" (§837).
- Dimension by SORT not closedness (Path profile → Surface; Surface region → Solid) —
  `spec/aitna_operational_semantics.md` §253/§270; guard `test_dimension_by_sort`.
- Five diagnostic tiers (error > warn > improve > notice > style) —
  `spec/aitna_operational_semantics.md` §1277.
- `Group{Uniform}` is a functor (per-element shape ops distribute; transforms are
  container ops; booleans MAP, never silently fold) —
  `spec/aitna_operational_semantics.md` §387.
- `offset`/`round` are NOT Field-gated (single-shape offset is native to B-rep / 2-D
  contour / SDF — gating an op on one representation is a category error for a
  multi-backend DSL); `smoothmin` takes each solid too (2026-12-29, the last
  entry of this file) —
  `spec/aitna_operational_semantics.md` §234–241.
- Selectors name a feature by MEANING, must survive parameterization (no positional
  `[k]`, no literal world coords) — `spec/aitna_operational_semantics.md` §287,
  `spec/aitna_cheatsheet.md` §"Selecting faces & edges".
- Backend-agnostic appearance: `Material`/`Texture` value sorts + a by-name `finish`
  statement (geometry IR stays pure), per-copy cycling list not subscripting —
  `spec/aitna_operational_semantics.md` §82, `spec/aitna_cheatsheet.md` §"finish".
- Unicode spellings each have an easy-typed ASCII twin (agent-forward language;
  symbols first-class, twins for human keyboards) —
  `spec/aitna_operational_semantics.md` §1269, `spec/GRAMMAR_SPEC.md` §82.

### `Index` is a KIND over the numeric tower, not an integer type (2026-08-13)

Aitna keeps ONE numeric representation. `Index` and `Count` are kinds carried on it —
they promise a value domain (a non-negative whole number), not a machine type. There
is no user-facing `int`, and the backend stores an ordinal as the same number
everything else uses (`_ev_Num` → `float`, `Val::Num(f64)`).

WHY, in the order that decided it:

1. **The promise is already exact.** Every integer up to 2⁵³ is exactly representable
   in the numeric tower, so a provider-minted ordinal (`float(idx)`, a loop counter)
   is exact, not approximate — checked to 100 000 with zero error, and `mod()` on
   integral values is exact too. There is no imprecision for an integer type to
   remove.
2. **For calculation — the ordinal's whole job — an integer backend is bit-identical.**
   Every corpus use combines the index with a non-integer: `stride + i * pi`,
   `0.022 + 0.012 * i`, `rotz(i * 0.4)`, `i / 18`. An int would promote to the same
   double the moment it entered the expression. Verified on `strider_mech`'s own
   expression at i = 0..3: identical bits.
3. **An UNSIGNED int would break a shipped asset.** `orbital_dock` writes
   `(i - 0.5) * gap`, which is −0.15 at i = 0. Centring a pair around zero is an
   ordinary thing to do with an ordinal, and it needs the index to sit in the normal
   numeric tower rather than in a type whose first subtraction underflows.
4. **There is no infix `%`** (it is the ratio suffix; modulo is the function
   `mod(x, n)`), so `/` never has to choose between integer and float division. An
   integer type would ACQUIRE that wart, not resolve one.

Where the promise is held: a provider-minted ordinal cannot be fractional, by
construction. An AUTHORED domain is checked — `_kind_hard` (`checker.py:3446`)
refuses a non-integer `count`/`index` in a param's range, default, or CHOICE SET
(`param k: index in <2,4,5>` type-checks; `<2,4.5>` is `E-CONSTR`).

Known gap, recorded rather than closed: `let k: index = 1.5` checks clean, because
the integrality test runs only on `param` domains. No corpus asset declares a `let`
of either kind, so the rule is unbuilt (DEFERRED holds it with its trigger).

Revisit only for integer SEMANTICS, not integer values: integer division, bit
operations, or an ordinal beyond 2⁵³. None exist in the language. If texture work
wants rounding, the escape hatch is explicit functions — and note that today only
`mod` exists: `floor`, `ceil`, `trunc` and `sign` are all `E-NAME`, and `round` is
the geometry fillet op, so a numeric `round(x)` reports "round needs a Solid or
Surface". TODO carries the addition.

### The closure binder names what the PROVIDER supplies (2026-08-13)

A closure's unannotated binder means one of two different things, and the PROVIDER
decides which — never the binder, and never its annotation:

| provider | one unannotated binder names | its sort |
|---|---|---|
| a count or frame distribution (`map count:n`, `place <frames>`, `ring`/`radial`/`grid`/`linear`, `chain`, `mirror`, charted marks) | the ORDINAL | `Index` |
| a value collection (`map <values>`, `map (faces s)`, `map (edges s)`) | the ELEMENT | the element's own sort |
| an explicit tuple pattern (collections plan) | positional payload | each position's sort |

Both cases already exist in the implementation and the split is deliberate:
`_map_over` (`evaluator.py:3750`) binds "the sole param to the VALUE (not an index
or a frame — the distinction from `_stamp`)", where `_bind_stamp_params` (`:2731`)
binds the ordinal. What was missing is the LAW that selects between them, and the
sort on the ordinal side.

**`{ i -> }` is `Index`-typed.** It is the commonest implicit form in the corpus —
of 28 declared ordinal binders, 27 are referenced, and every reference is ARITHMETIC
(`stride + i * pi`, `0.022 + 0.012 * i`, `(i - 0.5) * gap`), spread over `map` 8,
`place` 7, `linear` 6, `chain` 2, `mirror` 2, `ring` 2. `Index` exists for exactly
this, and 25 of the 27 already annotate `i: index`, so the annotated and unannotated
spellings finally agree. Minting it cannot misfire: nothing in either front end READS
`Index` (unlike `Ratio`, whose four live consumers are why that kind was NOT minted
for a context binder).

**The ordinal selects a combinator INSTANCE**, over an original shape and its copies.
`mirror` makes one copy, a stamper makes n. That is the whole difference between a
mirror side selector and a stamp ordinal, so they keep one spelling. Each combinator
states its own instance sequence, deterministic and never evaluation order: `mirror`
is (original at 0, reflection at 1), a stamper is FrameSet generation order, a
charted layout is one instance per chart anchor.

**One binder receives the ordinal.** A second binder is a static error. Today the
four minting sites disagree — `_bind_stamp_params` gives the ordinal to EVERY
non-`Frame` binder, so `{ i, j -> }` binds both to the same value, while `mirror`
(`:3874`), `chain` (`:3812`) and the charted-mark path (`:3595`) bind `params[0]`
and leave a second binder unbound (a `NameError` at evaluation, not a diagnostic).
No corpus asset declares two binders, so the divergence is latent.

**An annotation CHECKS the sort the provider supplies; it never selects one.**
`{ x: distance -> }` on a count distribution is `E-SORT`, where today `_inf_Closure`
(`checker.py:4690`) types the binder from its annotation alone and the evaluator
binds an ordinal regardless — a type the checker believes and the runtime ignores.
ONE exception survives: a `Frame`-annotated binder on a stamper still SELECTS the
placement frame, and carries a placement law with it (`evaluator.py:2793` — a
closure that REFERENCES its frame binder places each copy itself and is not re-posed,
op-sem §7.1). That overload is the collections plan's to remove, when a frame becomes
an ordinary payload; it is recorded here as the one thing this law does not cover.

**The uniform tier is an OPTIMIZATION, keyed on REFERENCE, not on declaration.**
`I-UNIFORM` (`checker.py:6299`) already tests whether the body references the
ordinal; `_call_mirror` (`:3864`) tests whether a binder is declared. Unify on
reference. Measured unobservable for a pure body, both tiers: a `mirror` closure that
declares and ignores its ordinal realizes a byte-identical mesh to one with no binder
(same sha256 over the realized parts), and a RIGGED body gives the identical joint
ids and part count (`legs::0__knee`, `legs::1__knee`, 4 parts). That is what purity
predicts, and it is why a reference test may decide an optimization here while it may
NOT decide the placement law above — that one changes the output.

WHY the ordinal keeps a binder at all, rather than arriving through
`enumerate`/`zip` like the frame and the fraction: it is the mainstream spelling on
every head, not a carve-out for the two providers that lack a collection. Migrating
those 27 sites to `map (enumerate …) of { (i, f) -> … }` would make the commonest use
the wordiest and would give the ordinal a second spelling.

Sites to change: `_bind_stamp_params` + the three `params[0]` binders,
`_inf_Closure`, and their `sem.rs` mirrors. Retires
`agent-plans/2026-08-11-closure-context-and-derived-bindings.md` §9 J.1.

### Aitna has no subscripting (2026-08-12)

`x[k]` is refused (`E-ARG`) in both front ends. That covers `faces(s)[k]`,
`edges(s)[k]`, a `Group` copy, and a list element. Index arithmetic is untouched:
the ordinal binder (`of { i: index -> f(i) }`) is what `Index` is FOR, and 27 of the
28 ordinal binders in the corpus use it that way — phase offsets, progressive sizing
— while ZERO assets subscript anything.

WHY: subscripting was scoped before the geometric selector vocabulary existed. It
was meant to give a deterministic order on primitives and then index onto it —
"bevel this one edge", "paint this face", and IDE integration. That vocabulary now
does the same work by MEANING: `(∂ top) ∩ (∂ front)` is the one edge two faces share,
`edge @ 0.3..0.7` a partial edge, `faces from <operand>` a boolean-made face,
`ribbon.left_rail` a named boundary. Those name a feature; an ordinal names whatever
happens to be third.

The stability argument runs the OTHER way from the intuition that motivated the
exception. An ordinal is the less stable representation, because its failure is
SILENT: bevel an edge, add a hole or change a `count`, and `[3]` names a different
feature with no diagnostic possible — index 3 always exists. A meaning-based
selector fails LOUDLY at the same moment, and says what to do: `W-FINISH-EMPTY`
("a normal that matches no face is usually OFF-AXIS…") and `W-FINISH-AMBIGUOUS`
("the normal names a whole family here; narrow it"). Ties and degeneracies are an
AUTHORSHIP problem with a diagnostic attached, not a representation problem.

The IDE case is already solved without indices. `synthesize.rs` (Part 13) turns a
click into authorable selector candidates and FORWARD-TESTS each against the same
mesh selector the realizer uses, so no face index travels anywhere. A click that no
candidate can express is a gap in the selector VOCABULARY, and the fix is a new
predicate rather than an ordinal.

Reject-via-checker, not grammar (GRAMMAR_SPEC B1): the grammar still parses `x[k]`,
so the `polyline[(x,y,z)]` one-point confusion keeps its own specific message.
Authors expect indexing, so the cheatsheet answers the question where they will look
for it — "Why there is no indexing", with the table of what to write instead.

Not decided here: whether a selector that is unambiguous at default parameters stays
so across its declared domain. That check is designed in
`agent-plans/2026-08-12-selector-stability-sweep.md`.

### The body rides `of`; the positional slot is the domain (2026-08-12)

A replication combinator (`place`/`grid`/`linear`/`ring`/`radial`/`scatter`/`chain`/
`map`/`mirror`) takes the thing it copies under `of` — `of { … }` for one body,
`of [a, b, …]` to vary the copies. Its POSITIONAL slot is the DOMAIN: a count, a
FrameSet, a collection, the layout numbers. A body in that slot is now an `E-ARG`,
and the retired `with { … }` body block is an `E-PARSE` in both front ends.

WHY: this was already the language in practice, and only in practice. Commit
`55b028d` (2026-07-11) moved every replicator's body from `with` to `of` and the
cheatsheet stated the law, but nothing enforced it. The measured cost was silence:
of the eight violating spellings, four dropped the part with NO diagnostic
(`mirror(axis:x, a)`, `map(count:2, a)`, `place((ring …), a)`,
`chain(count:3, gap:0.1, a)`), and four raised an unreadable realize-time error.
The `with { … }` half was worse — the reference refused it in the parser, the Rust
port accepted it, so a pre-migration file passed `aitna check` and built nothing.

This NARROWS the accepted language, which the frozen grammar otherwise protects.
Ratified anyway: no corpus asset uses any of the eight spellings (measured over 300
files), every one of them is already broken at realize, and the narrowing turns a
vanished part into a sentence naming the replacement.

The rule is per head, not blanket:

- `mirror` names its plane by keyword and has NO positional domain, so any
  positional argument is refused.
- The other eight refuse a positional `Solid`/`Surface`/`Path`. `Group` is
  deliberately absent from that set: a bare frame-laying head types as a Group
  (`radial(count:18, radius:2)` infers Group where `ring(…)` infers FrameSet), so
  `place (radial …) of { … }` — a shipped gallery spelling — passes a Group as its
  domain. That measurement caught the one false positive the first draft produced.
- `group(a)` and `connect a b with strut` are NOT replicators and are untouched:
  `group`'s positional slot IS its content, and `connect`'s are its endpoints.

The gate also catches the PIPED spelling, because inference rewrites `a |> f(b)`
to `f(a, b)` and the subject lands in `pos[0]`. That is intended, not collateral:
`cube(1) |> mirror(x)` reaches the realizer as "unsupported transform 'mirror'".
The refusal names the pipe rather than a slot the author never typed — "`mirror`
is not a pipe stage" — read off a `_piped` tag / `piped_call_depth` counter set by
the pipe inference on both sides. DEFERRED.md records why piped replicators are not
accepted.

Sites: `checker.py::_inf_Call` + `sem.rs` (the gate), `parser_postfreeze.py:867` +
`parser.rs::with_body_block` (the `with` refusal), both reading one speculative
`_infer_quiet`/`infer_quiet` so the question does not double-report the node's own
errors. Discharges AUTHORING_ISSUES AF-18 and AF-19.

## The editor ships as a hosted web page; the desktop application is a separate project (RATIFIED 2026-12-29)

The editor in `ide/` ships as a hosted web page that needs no installation. An installed desktop
application is a separate project outside this repository. **No user starts a web server.** `vite`
stays a tool for people who work on the editor.

The editor is complete by itself. A host may supply more, for example storage in normal files or a
native compiler, through the interfaces in Part E of `agent-plans/2026-08-14-agent-connected-ide.md`.
The branching history of a design ("the edit tree") is part of the open editor.

WHY: one editor that finds out at run time what its host gives needs no second code base, and each
host can develop at its own speed.

## A model connection is an API key in the browser, from one table of providers (RULED 2027-01-01)

The chat has a list of connections, and a wizard adds one. It offers API keys only, and no sign-in. Each provider is
one row of `ide/src/agent/catalog.js`, and the page policy names one origin for each row. The model list is the live
list of the provider, and the repository keeps only a few recommended ids and the Claude prices. A key goes only to
the address that it was entered for.

NVIDIA refuses web pages. The editor therefore accepts a pass-through that its host offers on the same origin
(`/via`, the README of `ide/`), and the page tells the visitor that the key goes through the host.

WHY: a list of models in the source is old after a month. A same-origin path needs no new host in the policy, and
the editor stays complete when the host offers nothing.

## The editor accepts no string as markup, and its workers reach no host (RULED 2027-01-01)

The page policy requires Trusted Types, with ONE policy in `ide/src/trusted.js`. It passes only templates of our own
source and workers of our own bundle, and it has no default policy. The reference documents become nodes
(`src/docs/render.js`), not HTML text. Each worker has a policy of its own with no host in it. A visitor cannot add a host
to the policy of the page.

WHY: visitors put API keys into the page. The list of hosts cannot stop code that runs in it, so the
page must refuse such code. The compiler is the part that reads strange input, and it needs no network.

## The viewer has a compiler bundle of its own, and shares its code with the editor (RULED 2026-12-30)

`<aitna-view>` stands in the pages of other people, so each byte that a visitor cannot use costs them time. The cargo
feature `editor` of `aitna-wasm` holds the entry points that only the editor calls: the live checker, the review, the
outline, the edits of the source, and the search for a clicked face. `build-wasm.sh --viewer` builds without it. The
viewer keeps all that a slider needs, so it has the same instant sliders and live builds as the editor.

`ide/shared/` holds the JavaScript that both use, and it imports nothing of either. A unit test holds that rule.

## Naming & vocabulary

### Joint kinds are hardware-mechanism NOUNS: `hinge` / `slide` / `travel`

`spin` desugars to `hinge`; `pivot` is a Frame CONSTRUCTOR, NOT a joint kind
(renaming `hinge` to `pivot` would fuse the joint with the Frame it rotates about).
Blind naming evals confirmed `hinge` (6/8). The `of`-on-joints alias is RETIRED —
canonical is bare `<kind> <part> to:… -> …`, and `<kind> of` is now a hard E-PARSE.

### Naming decisions on the language surface are eval-validated before shipping

New spellings are validated by cold blind-author probes (a weaker model, on purpose,
to gauge natural intuition) reading only the cheatsheet — e.g. `cap`/`caps`
(unanimous), the head-style `cap on X at:end` matching `planar on`/`cylindrical on`,
`facing:inward|outward` (unanimous), `clip walk: gait, bob`. Keep whichever wins
ADDITIVE; don't remove the loser without a corpus migration.

## Process & authoring conventions

### Language-surface changes must be validated by a cold/blind/one-shot author eval

Any change to the language surface (cheatsheet, a construct, a lint, an error
message) isn't done until a round of the committed authoring eval validates it. The
one thing that must be right: the AUTHOR subagent is cold, blind, and ONE-SHOT — it
reads only the cheatsheet, writes the program ONCE, and runs no checker/render/tools.
If the author iterates against the validator, the round measures persistence, not the
cheatsheet — which is the exact signal-destroying mistake to avoid. The orchestrator
grades afterward and Blender-builds every asset (`valid != correct`). Fixes must be
GENERALIZED (would help an arbitrary asset), and every round is logged.

### Agent-facing docs show ONLY correct positive syntax

The cheatsheet (and any agent-facing reference) states only the correct way to do a
thing — never "don't do X", never a "use this, NOT that" contrast, never invalid
syntax in an example. WHY: showing an agent the wrong pattern (or telling it what to
avoid) primes exactly that mistake — the wrong form is now in-context and gets
pattern-matched. This is doc-surface only; NEG test cases and error-message text
legitimately name the wrong thing.

### IMPROVEMENT lints (I-tier) are "gold" — add one whenever a legal construction has a canonical equivalent

An I-tier lint that steers an author from a degenerate-but-legal construction to its
same-geometry canonical form (I-MIRROR, I-ARRAY, I-REVOLVE-BAND, I-PLANAR-CSG,
I-HOLLOW, …) is high-value: it produces cleaner, cheaper, intent-revealing
constructions and lifts corpus/asset quality at zero geometric cost. Prefer adding
one whenever you find such a pair.

### Fix bugs the Rust port surfaces in the PYTHON reference first

When the port surfaces a genuine bug, fix it in the Python reference FIRST, then
port the fix — so Python stays the authoritative source of conformance and the two
implementations don't diverge through the fix.

## Differential parity (Python reference ↔ Rust port)

### The Rust checker is a STRICT SUPERSET of the reference — not multiset-equal

The `fuzz_sem` differential gate asserts, for every program, `python_codes ⊆
rust_codes` by PER-CODE PRESENCE (a set relation, not a multiset equality). Every
distinct diagnostic code the reference emits MUST also be emitted by Rust — zero
Python-only codes — but Rust may emit MORE (extra codes, or a higher count of a
shared code) and that is *correct by decision*, not a bug to chase. Rationale: the
two are compared on the SAME generated source but through DIFFERENT front ends
(pre-freeze reference parser vs the frozen-PEG Rust parser), and Rust's checker
deliberately descends further into malformed input. Making the gate demand exact
multiset equality would force us to replicate the reference's incidental
error-recovery *stopping points* — behavior the freeze did not bless. The superset
is the honest, enforceable contract: Rust never says LESS than the reference.

### `rust-more-exhaustive` is a KEPT, permanent divergence

Rust descends into an unknown call's arg/named/pipe subtrees that the reference's
error-recovery stops short of, so on undefined-name-heavy input Rust emits MORE
`E-NAME`/`E-SORT`/`E-CONSTR`/… of the same family. This was previously "tracked
tech debt"; it is now a RATIFIED divergence — Rust is the more exhaustive spec.
The superset gate (above) makes it a non-issue by construction (extra Rust codes
are allowed), so there is nothing left to reconcile. Do not add machinery to
suppress it or to make Rust emit fewer codes.

### The `check` STYLE tier is opt-in, per rule or profile; default OFF

The `S-*` (style/taste) tier stays suppressed by default on every check surface —
`sem::check` / `sem::check_in`, `service.py` (`styles=None`), the CLI (`aitna
check` with no `--styles`), and the wasm `check`/`check_module` (`styles=""`). It
is opted in explicitly: a comma-list of rule slugs (`naming`), profiles (`art` =
bevel+smooth, `house` = the six authoring-hygiene rules), or `all`. This keeps the
IDE's default diagnostics quiet (a valid rig alone trips dozens of style lints)
while letting an author (or the differential gate, run styles-ON on both sides)
surface the tier deliberately. `sem::expand_styles` is the single expansion site,
faithful to `checker.py`'s `STYLE_PROFILES`.

## Kept, don't re-litigate

- **Both `annulus` AND `sector` stay.** `annulus` is reducible to `disc ∖ disc` but
  is kept as the checker-recommended ergonomic profile; `sector` is IRREDUCIBLE (the
  planar counterpart of `arc`).
- **`weld`-`fillet:` and `smoothmin` are two distinct ops.** `weld g fillet:r` is a
  ∪-fold to one Solid with a TRUE-radius rolling-ball morphological closing;
  `smoothmin(a,b,k:…)` is a binary SDF smooth-minimum where the join BULGES (`k` is a
  smoothness amount, not a radius, and it is prefix-only). The last entry of this file
  (2026-12-29) has its definition.
- **Primitive/combinator args: one uniform rule.** A named arg ALWAYS uses a colon
  (`cyl radius:0.3 height:1`); a bare word is positional (`cyl 0.3 1` ≡). The old
  space-form labels are gone (they made `cyl radius 0.14` drop height).
- **`move` vs `align` vs `attach` split by INTENT.** `move (frame)` translates and
  DISCARDS orientation; `align (frame)` orients +Z→n̂ and translates but makes NO
  parent edge (an independent resting pose); `attach P to:(frame)` seats AND makes P a
  child (it rides the host). Use `align` for e.g. an animated arm resting on a dock but
  not carried by it.

## Materials/finishes belong IN the asset IR (RATIFIED 2026-07-21)

The asset IR must be SELF-CONTAINED — everything a backend needs to realize an asset
is in the IR — so materials/finishes are being UNIFIED into it. Today only
instance-harvested finishes reach `AssetIR.finishes`; DIRECT / top-level part finishes
and per-part material assignment are NOT in the IR, so each backend re-derives them by
re-scanning source (`service.py::_appearance_key` → `bpy/realize.py`). That split is
accretion, not a considered design (no prior rationale recorded; the spec already
frames `finishes` as "material targets"), and it forces every backend — including the
whole point of the Rust port, the wasm/three.js browser viewer — to re-implement
appearance resolution, duplicating logic an IR exists to eliminate.

Decision: complete the IR so it carries ALL finishes/materials (direct + instanced).
The incremental-rebuild win that motivated the split (a material edit invalidates the
baked GLB without rerunning the geometry/pose path) is PRESERVED by STRUCTURING the
wire hash — hash the material/finish sub-tree separately — NOT by keeping materials out
of the IR. This is a NORMATIVE change: it lands in `spec/aitna_asset_ir.md` + the Python
reference `compile_ir` + conformance goldens first (IR version bump + re-gold), and the
Rust port follows (it already has the C6 finish machinery). See DEFERRED.md's superseded
finish-drop note.

## The Rust IR wire renders floats with CPython's `repr` presentation, and takes its DIGITS from serde_json (2026-07-22)

The canonical `aitna_ir` wire is minted by the Python reference with
`json.dumps(sort_keys=True, indent=2, ensure_ascii=False)`, so byte-exactness
obliges the Rust port to reproduce `float.__repr__` exactly. `serde_json`'s
default formatter does not: CPython goes exponential at `exp10 < -4` while
serde_json holds positional one decade longer (`1e-05` vs `0.00001`), and CPython
zero-pads the exponent to two digits (`1e-06` vs `1e-6`). This was silently
demoting assets from PASS to PROV-ONLY in `grammar_freeze/ir_equiv.py` (whose
PROV-ONLY verdict was then a `strip_prov` STRUCTURAL compare — `==` on parsed
JSON — so a formatting-only divergence was invisible in the headline numbers;
`ir_equiv` now uses a TYPED comparator that retains each number's raw token text,
and this class FAILs). A decal on a FLAT host computes
`ztol = dev + 1e-5` with `dev == 0`, so `1e-05` is reachable from ordinary
authoring, not an exotic corner.

Decision: `aitna-core::pyjson` wraps `serde_json`'s `PrettyFormatter` and
overrides `write_f64` only. The rule (CPython `format_float_short`, `'r'` mode):
positional when `-4 <= exp10 < 16` and ALWAYS with a fractional part
(`Py_DTSF_ADD_DOT_0`, so `1.0` never `1`); otherwise exponential with an explicit
sign and a MINIMUM of two exponent digits.

Corollary, and the non-obvious half: the DIGITS come from `serde_json`'s own
`Formatter::write_f64`, deliberately NOT from Rust `std` (`{}` / `{:e}`).
"Shortest round-trip" is ambiguous when a `f64` sits exactly halfway between two
equally-short decimals (e.g. `0x1.30d74fb55d062p+49`, exactly `…876.25`):
CPython's David Gay `dtoa` breaks the tie to EVEN, Rust `std` breaks it AWAY FROM
ZERO. A 1,004,403-value randomized cross-check against CPython `json.dumps` found
74 such ties with `std`'s digits and zero with `serde_json`'s. Any future
re-implementation of this formatter must keep sourcing digits from `serde_json`.

## `mirror` is a Householder reflection; cardinal planes keep their diagonal bytes (2026-07-28)

`mirror normal:(v)` builds the true reflection `H = I − 2n̂n̂ᵀ` on the normalized
normal — det −1 for ANY plane orientation, so the §3.2.1 pseudovector hinge law
fires and a mirrored rig keeps the correct world sense (the previous diagonal-
scale representation was a det +1 rotation for oblique normals — see the closed
TODO entry). `mirror at:(p)` — a POINT on the mirror plane, valid with both
`axis:` and `normal:` — conjugates it: `T(p)·H·T(−p)`; no `at:` = a plane
through the origin, byte-identical to before. A zero normal refuses loudly (it
picks no plane; never a silent identity).

WHY the dual representation: the CARDINAL fast path (`axis:x|y|z`, or a normal
with exactly one non-zero component) still emits the exact diagonal scale
matrices, bit-for-bit. A naive Householder on a cardinal n̂ produces `−0.0`
off-diagonals (`−2·1·0`), and the sign is observable in the IR wire bytes
(pyjson prints `-0.0`; hinge_walker / mirror_probe goldens) — so the shortcut
is a wire-byte stability contract, not an optimization. One implementation per
side, shared by both tiers (`_mirror_mat` in the reference; `Env::mirror_mat`
in Rust, with the instance tier's `compile::mirror_stamps` delegating to it),
and the Householder arithmetic is spelled identically in both so the wire
agrees bit-for-bit (`oblique_mirror_probe` byte-exact gate).

`at:` accepts a point ONLY. The plane-VALUE spelling (`mirror (plane …)`) is
deliberately NOT implemented — that design is unratified and lives in
`agent-plans/2026-07-26-path-layout-and-frieze.md` B-4/B-b.

## Bare `grid`/`linear`'s `at:`/`spread:` no-op — `at:` honoured, `spread:` refused, a coordinate-space SORT gate both ways, and a new I-tier lint (RATIFIED by Alex, 2026-07-29)

Closes the TODO ESCALATED entry from the 2026-07-28 arg-shape sweep: `COMBINATOR_PARAMS`
lists `at`/`spread` as legal names for bare `grid`/`linear`, but the bare-mode
`_frames_for` branches never read either — a TOTAL no-op, not an arity-truncation bug.
Four decisions, one slice:

1. **Bare `at:` is HONOURED as a full 3-AXIS world-space recentre** — a plain
   TRANSLATE of the already-laid-out FrameSet (lattice/row built exactly as before,
   centred at the origin, then shifted to `at:`), matching what bare `ring`/`radial`
   already do (`_frames_for` reads `at` via `_v3` → `_frames_ring`, which bakes it
   straight into every position). It is a POINT in 3 axes even though the bare
   lattice/row is itself planar/linear — the centre may live anywhere in space, which
   keeps the future `layers:` story (`agent-plans/2026-07-26-path-layout-and-frieze.md` C.3) clean: a
   2-D grid parked off its own plane is exactly what a `layers:` stack will want.
   Orientation (each Frame's `rot`) is untouched. A 2-tuple `at:` PADS z with 0.0 —
   matching what bare `ring`/`radial` already do with a 2-tuple `at:` today (`_v3`'s
   general fill law; consistency with the existing capability wins over inventing a
   new one). Ported to Rust (`compile.rs` `grid_stamps`/`linear_stamps`, the single
   choke point BOTH the raw-geo value tier (`let r: FrameSet = grid …`) and the
   instance-harvest tier route through — confirmed by reading `eval.rs`, no second
   site to port) — folded directly into each stamp's `pos` (this tier builds `Mat4`s
   without an intermediate Frame/pos value to translate after the fact); a
   default-origin `at:` adds `0.0` to every lane, IEEE-exact (`-0.0 + 0.0 = +0.0`,
   the SAME laundering `Mat4::matmul` already performs), so `at:`-absent wire bytes
   are unaffected.

2. **Bare `spread:` is REFUSED loudly (E-ARG)** — free space has no bounded [0,1]
   domain to normalize against (that domain IS the charted chart, χ:[0,1]²→Frame,
   §3.8); the message points at the charted form (`… on <surface> spread:(…)`) and
   the bare alternatives (`gap:`/`offset:`). Purely syntactic (arg NAME + bare mode,
   both always visible at check time) — no evaluator runtime backstop, matching the
   pre-existing ring/radial "spaces by `radius`+`count`" gate (also a name-only
   refusal with no backstop). DESIGN NOTE (unratified): bare `spread:(a..b)` may
   later acquire ABSOLUTE span-fill semantics of its own — see the note added to
   `agent-plans/2026-07-26-path-layout-and-frieze.md`'s Part A/C neighbourhood; if that lands, this
   refusal narrows to whatever shapes it doesn't cover, and the normalized-vs-
   absolute unit pun with charted `spread:` needs care.

3. **Charted `at:`/`spread:` gain a coordinate-space SORT gate**: a component
   inferring to sort `Distance` (a declared `param x: distance` / `dof … kind:
   distance`) is refused (E-SORT) — charted `at:`/`spread:` are normalized [0,1]
   chart coordinates (ratio-space); a distance reads as a metric length but is
   consumed as a fraction. `gap:`/`offset:` (the metric siblings — for `grid`, only
   `spread:` is ratio-space, `gap:` stays legitimately metric even charted) and bare
   (worldspace) `at:` are a real distance's legitimate homes. Plain SCALAR and RATIO
   both pass (banning bare `0.5` would break the corpus). Deliberately NO
   range-check against [0,1] — W-LAYOUT already owns off-chart frames.

   The REVERSE confusion is refused too: bare `at:` (grid/linear/ring/radial — the
   fix widens this to all four heads, since ring/radial's bare `at:` could already
   suffer it) refuses a RATIO-sorted (`%`) component — it reads like a chart
   fraction but is consumed as a worldspace coordinate. Also E-SORT: the checker has
   one uniform severity for a sort-mismatch confusion throughout (no separate
   warn-only tier exists for a "reversed" one anywhere else in this file), so this
   is that same severity, not a new tier.

4. **NEW IMPROVEMENT-TIER LINT, I-RATIO** (Alex, 2026-07-29): when every leaf
   component of a charted `at:`/`spread:` is a literal plain-scalar number, nudge
   toward the ratio spelling (`at:(0.5, 0.3)` → `at:(50%, 30%)`) — numerically
   identical, but only the ratio spelling self-documents as a chart fraction at the
   call site instead of reading like a worldspace distance (the SAME numeric shape's
   meaning in `gap:`/bare `at:`). Rationale: lints are how an author (or an agent)
   gets steered to the sort-true spelling, making normalized-vs-worldspace
   self-documenting without a hard refusal — decision 3 already proved a bare
   scalar can't be BANNED (it's legitimately ambiguous, and the corpus depends on
   it staying legal), so the lint is the improvement-tier answer to the same
   ambiguity. Fires ONLY when every leaf is a literal number (a Name/expr leaf has
   nothing static to rewrite) and NONE are already ratio (an all-ratio tuple has
   nothing left to improve; a MIXED literal set — some `%`, some not — is left
   alone too, conservative, so it never nags a half-converted tuple). Never fires in
   bare mode (no chart, no ratio spelling to suggest). Ported to Rust's improvements
   tier (which already carries 19 other I-codes) with the identical fire discipline.

Corpus impact: the 2026-07-28 sweep's grep (re-confirmed at implementation time) found
NO corpus asset using `at:`/`spread:` on bare `grid`/`linear` — decisions 1/2/3/4's
E-ARG/E-SORT gates fire on ZERO existing corpus assets (`gen_sem.py`'s regenerated
`E_EXPECT`/`W_EXPECT` are byte-identical to the committed versions). I-RATIO DOES fire
on real corpus assets — 11 of them use a plain-scalar charted `at:`/`spread:` today
(console.aitna, dish_sensor_bowl_v2.aitna, vent_collar_v3.aitna, …) — `I_EXPECT` grew
ADDITIVELY (existing rows gained a trailing `I-RATIO:n`, or a new asset gained a new
row; nothing removed, no other code's count moved). This is expected and correct: an
improvement-tier lint newly existing is supposed to newly fire on code that predates
it, exactly like I-MOUNT's 441 corpus fires — it does not change any asset's VALIDITY.

Incidental Rust-port finding while porting decision 3: `sem.rs` bound EVERY `param`/
independent-DOF NAME to a hardcoded `Type::new(SCALAR)` at all four bind sites
(`prebind_member`, the full `StmtKind::Param` handler, and `walk_dof`'s `Dof::Param`
arm — `Dof::Coupled` legitimately has no kind and is unaffected), discarding the
declared `kind:` keyword entirely — so `param x: distance`'s NAME never inferred
`Distance` on the Rust side, unlike the Python reference (`PARAM_KIND_SORT.get(st.kind,
SCALAR)` in both its prebind and full-bind passes). `fuzz_sem`'s strict-superset gate
caught it immediately (decision 3's own new lever, `missing E-SORT` on the Rust side).
This is a GENERAL, pre-existing sort-inference gap — not scoped to `at:`/`spread:` —
so it was fixed at its root (a new `param_kind_sort` table mirroring `PARAM_KIND_SORT`,
wired into all three affected `bind` calls) rather than worked around locally; the fix
is narrow (only the TYPE a param/DOF name's Type carries changes, nothing about domain/
range checking), and the full test suite (including every existing corpus-oracle
regression test) stayed green afterward — every other Rust consumer of a param's Type
only ever tested broad `NUMERIC` membership, which a more specific NUMERIC subtype still
satisfies, so nothing downstream depended on the coarse `Scalar`.

**AMENDMENT (Alex, 2026-07-29 — see "Strict vector arity" below for the full slice this
belongs to).** Decision 1's choice to pad a bare `at:` 2-tuple with z=0.0 ("matching what
bare `ring`/`radial` already do with a 2-tuple `at:` today ... consistency with the
existing capability wins over inventing a new one") is SUPERSEDED: a 2-tuple bare `at:` is
now REFUSED (E-ARG) instead of honoured. The original honour-as-(x,y,0) choice was
justified ONLY by consistency with the general `_v3`/`Val::v3` scalar/vector-coercion fill
law — under strict vector arity that padding capability no longer exists anywhere in the
language, so the consistency argument now points the OTHER way: refusing a bare 2-tuple
`at:` closes the same bare-vs-charted coordinate ambiguity decision 3 (above) already
polices via the SORT gate (a ratio component reading like a chart fraction in a worldspace
slot). Zero corpus usage either way (measured both times). See "Strict vector arity" for
the mechanism and the full accounting.

## `Shape` is the UNION of the geometric sorts, and the annotation is CHECKED (RATIFIED by Alex, 2026-08-17)

`Shape` was a word the docs used and the checker did not. `ANN_SORT` mapped
`"Shape"` to a string no branch read, so `ann_type("Shape")` fell through to
`Any` and `let a: Shape = 0.5` checked clean in both kernels. An annotation that
constrains nothing is worse than a missing one: the author believes a check
happened.

**The union, as already defined.** `types.SHAPE_SORTS` /
`types::SHAPE_SORTS`:

```
Shape ≙ { Point, Path, Surface, Solid, Frame, FrameSet, Group, Empty }
```

This is the set the cheatsheet's Sorts table enumerates under the words "`Shape`
= any of these". `Empty` belongs because `∅` inhabits every geometric type
(op-sem §2, it is ⊥). `Axis` does NOT: a rotation line is a joint handle, split
from `Path` by OPERATION and not by geometry (D7), and the Sorts table the union
is read off does not list it.

**The predicate RECURSES into a `Group` (2026-08-17, same day).** `Group` is a
geometric sort only when what it holds is geometry: a group of solids is a form,
a group of numbers is not. The first implementation tested the outer sort alone,
so `let s: Shape = map(count:3) of { i: index -> i * 0.1 }` passed. It now
reports `E-SORT: … RHS is a Group of Scalar`. An UNKNOWN element passes —
`elem is None` or an `Any` element — because the checker never guesses, and
`ann_type("Group")` mints exactly that unknown. This makes `is_shape` the same
predicate `agent-plans/2026-08-16-value-returning-map.md` needs for its `part`
gate, which is why it is worth stating once here rather than twice later.

**`Shape` is a PREDICATE over sorts, not a sort.** No `Shape` production joins
the op-sem §2 grammar. A `Shape` sort would need cross-sort subtyping, and §2
refuses that outright ("a `Surface` is not a `Solid`"). So the annotation is an
ASSERTION, tested at the one site where the right-hand side's own sort is known:
`check_let_ann` (`checker.py:801`, `sem.rs:4019`) reports `E-SORT` when
`is_shape` is false. The binding keeps the right-hand side's precise type, so no
capability row is erased — `let a: Shape = cube(0.2)` still unions and bevels
like the `Solid` it is.

**What it does NOT do.** A `fn` parameter or return annotated `Shape` stays
permissive, because `ann_type` has no concrete sort to bind and the language has
no union type to bind instead. Return-annotation conformance does not exist for
any sort yet (`agent-plans/2026-07-29-numeric-sorts.md` Part 4 parks it), so
`Shape` inherits that gap rather than inventing an exception to it.

**Measured.** Corpus and conformance diagnostics over 634 sources: ZERO moved —
no asset writes `: Shape` today. `python3 -m aitna.tests --no-geo` (675 checker
assertions), `cargo test -p aitna-core`, `cargo clippy -D warnings`,
`grammar_freeze/oracle.py` (310/310) and `same_source_equiv --strict` (688, 0
novel classes) all pass. Both kernels emit the identical message, pinned by
`run_tests.py`'s `_shape_cases` and `sem.rs`'s
`shape_annotation_is_the_geometric_union` (the same ten right-hand sides).

**Why now.** `agent-plans/2026-08-16-value-returning-map.md` needs this predicate
for its gate set (§3.3 after the 2026-08-17 rewrite; §3.2 in the first draft).
Its law — a `part`, a `surface`, a `finish` target, an `attach` subject and a
`joint`'s actuated part must each be a `Shape` — was unstatable while `Shape`
meant nothing. It is statable now. Note the gate that plan writes needs one
carve-out this entry does not: `is_shape` passes an unknown ELEMENT but refuses a
top-level `Any`, and 5 corpus parts type bare `Any`.

## A named constant carries its numeric KIND — `tau` and `pi` are Angles (RATIFIED by Alex, 2026-08-17)

Closes `AUTHORING_ISSUES.md` AF-27. General inference read every member of
`CONSTS` as a bare `Scalar` (`checker.py::_inf_Name`, `sem.rs`'s `Name` arm).
It now reads the kind out of `units.CONST_KINDS` (Python) /
`units::const_kind` (Rust): `pi`/`π`/`tau`/`τ` mint `Angle`, and the
proportion/growth constants (`phi`, `euler`, `plastic`, `supergolden`,
`varpi`) stay `Scalar`.

**Why.** The old reading produced a diagnostic that refused its own remedy:

```
param f: ratio in 0..1 = 0.25
part p = cube(0.1) |> rotz(f * tau)
E-SORT 'rotz' rotates — its argument is an angle (radians), not a Ratio;
       a fraction needs an explicit turn: `rotz (frac * tau)`
```

With `tau` a `Scalar`, `Ratio × Scalar = Ratio` held the kind, so the rotation
gate (`checker.py:6074`, which refuses `Distance`/`Length`/`Ratio`) fired on the
corrected program. No edit satisfied the message except dropping the `ratio`
kind. With `tau` an `Angle`, `ratio × angle = angle` and the fix works.

**This is rule 4 of the 2026-07-29 decision, applied to a site that predates
it.** `units.py::CONST_KINDS` already held the right answer, and its own comment
already stated the consequence it wanted ("`phase / tau` is angle/angle → a
ratio — the block_and_tackle idiom"). Only `dof_expr_kind` read it. Two
deciders disagreeing about one fact is exactly what single-sourcing exists to
prevent, so the fix is to READ the existing table, not to add a second one.

**Measured.** Corpus and conformance diagnostics over 634 sources, Python
kernel, before vs after: ZERO moved. `python3 -m aitna.tests --no-geo`,
`cargo test -p aitna-core` (659), `cargo clippy -D warnings`,
`grammar_freeze/oracle.py` (310/310) and `same_source_equiv --strict` (688
total, 0 novel classes) all pass. One test row was re-pinned deliberately:
`0..(tau/2)` now infers its Range element as `Angle` instead of `Scalar`, with
no new diagnostic. That is a correction — it is an angle range, and it is the
domain spelling `param x: angle in 0..tau` already uses.

**What still fires, on purpose.** `rotz(f)` on a bare `ratio` and `rotz(f * phi)`
both stay `E-SORT`: a growth constant does not turn a fraction into an angle.
The gate keeps the case it exists for and loses the false positive.

**Unblocks** the `Index / Count → Ratio` rule left open in the entry below.

## An ORDINAL under arithmetic is a MEASURE — `Index` erases its kind (RATIFIED by Alex, 2026-08-17)

Amends the kind-arithmetic algebra ratified 2026-07-29 (the entry below). In
`kind_join` (`aitna/units.py`, `rust/aitna-core/src/units.rs`), an `Index`
operand now erases the result to `Scalar` for EVERY op, on either side. The
arm sits above the `+ - * /` cases, so it also covers `Index + Index` and
`Index / Index`.

**Why.** An ordinal names a POSITION in a run. The typical use of a copy index
is to compute a measure from it, and the measure is what the expression
denotes: `i * 0.18` is a distance, `i * pi` an angle, `i / n` a fraction of the
run. The old algebra read `i * 0.1` as an `Index` (the `Scalar` operand coerced
to the other side's kind), which claims the result is an ordinal. It is not.
The claim also carries a whole-number property the author never stated —
`i * 0.1` is `0.1` at `i = 1` — so the parked integrality rule (`DEFERRED.md`,
"Integrality on an authored `let x: index` / `let n: count`") would refuse a
correct program the moment it ships. The erasure removes that landmine before
the gate that would trip on it exists.

**`Count` is deliberately NOT included.** (`n * 2` CHANGED on 2026-12-30: see "A
count is not a distance".) A cardinal stays a cardinal under
arithmetic: `n - 1` counts things and `n * 2` counts things. Only the ORDINAL
erases, and the asymmetry is the point — a position and a quantity are
different, which is why they are separate kinds.

**Behaviour today is unchanged; the value is preventive.** Nothing in either
kernel reads `Index`-ness to gate anything. The only `INDEX` sites are the
annotation tables and the ordinal binder's mint (`checker.py:4894`,
`sem.rs:7223`); `units.py` never names the kind at all. Measured: diagnostics
over 634 corpus and conformance sources, both front ends, before vs after —
byte-identical. `python3 -m aitna.tests --no-geo`, `cargo test -p aitna-core`,
`cargo clippy -D warnings`, `grammar_freeze/oracle.py` and
`same_source_equiv --strict` all pass. The algebra table is pinned pairwise in
both kernels (`run_tests.py`'s `_kj_cases`, `units.rs`'s
`kind_join_algebra_table`), including the `Count` non-erasure rows.

**The one surviving quotient: `Index / Count` → `Ratio` (RATIFIED by Alex,
2026-08-17, the same day).** A position over a cardinality is a fraction of the
run — the `ramp` quotient, and what a distribution's `fraction` means. It sits
inside the erasure arm, so it holds only in that order and only for `/`:
`Count / Index`, `Index * Count` and `Index / Index` all erase.

**Why it is worth an exception to the erasure it lives inside.** The erasure
removes a false claim; this rule adds a true one. `i / n` is a fraction, and
saying so lets the language DISCRIMINATE at the rotation gate: `rotz(i / n)` is
a fraction used as radians and now fires E-SORT, while `rotz(i / n * tau)` is an
explicit turn and stays clean. Without the rule both read `Scalar` and the gate
sees nothing.

**Ordering, and why the first sweep was not enough.** The rule was trialled
before it shipped. It fires on real code — 8 sites across 4 corpus sources
(`conveyor_straight`, `conveyor_tee` and their two flat twins), all
`belt_speed + i / cleat_count`, a travel fraction — and moved ZERO diagnostics
across 634 sources. A hand probe outside the corpus regressed anyway:
`rotz(i / n * tau)`, a correct program, became an E-SORT. The cause was not this
rule but AF-27 (the entry above) — the circle constants carried no kind, so
`Ratio × tau` stayed a `Ratio`. `rotz(f * tau)` on a plain `param f: ratio`
failed the same way with no index involved. AF-27 shipped first; this rule
shipped on top of it, and its own fresh sweep — 634 sources, before vs after the
AF-27 state — moved ZERO again. Keep the order in mind if either is ever
reverted: this rule is only safe with the constants kinded.

The lesson is worth carrying: a clean corpus sweep proved the rule harmless on
634 files and still missed a breaking case, because the corpus writes `i / n`
into a phase and never into a rotation. The hand probes found it. A sweep bounds
the regression risk on code we HAVE; it says nothing about code an author will
write tomorrow.

The discrimination is pinned in both kernels
(`sem.rs::index_over_count_is_a_ratio_at_the_rotation_gate`, and the
`_kj_cases` / `kind_join_algebra_table` rows including the non-firing
`Count / Index` and `Index * Count` orders).

## Numeric-sort enforcement — kind arithmetic single-sourced, two new §3.8 slot gates, fn-param lowercase mint (RATIFIED by Alex, 2026-07-29)

Closes `agent-plans/2026-07-29-numeric-sorts.md`'s survey question ("now that a `let`'s declared kind
actually reaches inference, what in the language would even notice?") with four
rules, normatively grounded in opsem §3.8 ("Surface placement", the `gap:`/`spread:`
keyword-fixes-the-unit table) and the "DOF units by sort" paragraph (the kind-
arithmetic algebra: unitless literals coerce, `ratio × distance` is a `distance`,
`distance / distance` is a `ratio`, anything opaque is undecidable):

1. **Where the SPEC fixes a slot's numeric kind, a declared kind that contradicts it
   is E-SORT — both directions**, same severity as the existing charted `at:`/
   `spread:` gate (decision 3, 2026-07-29 above). Implemented as two NEW gates this
   slice: `gap:` (grid, bare and charted — a metric pitch, `δ:LENGTH`) refuses a
   RATIO-sorted leaf, pointing at `spread:`; `rotx`/`roty`/`rotz`/`rotate`'s angle
   argument (spec-fixed to an Angle) refuses a Distance/Length/Ratio-sorted leaf.
   Both are the direct dual of an existing gate (`gap:` mirrors the
   distance-in-`spread:` refusal; the rotation gate is the ONLY place besides
   `at:`/`spread:` where the spec names a slot's kind outright). Ranged forms
   (`gap:(a..b, …)`) are walked endpoint-wise, matching the existing gate's
   `_numeric_leaf_types`/`numeric_leaf_sorts` leaf-walk. NOT gated: `offset:`
   (linear's pitch is spec-documented as polymorphic — length AND ratio forms, no
   single kind to enforce), trig/math fns, prim args, comparisons, `move`'s vector
   components — the spec doesn't fix a single kind for any of these (see
   `agent-plans/2026-07-29-numeric-sorts.md`'s Part 4 option space for the full residual list, most of
   which stays deliberately unratified/open — this slice enforces exactly the two
   slots the spec text names, not a general "numeric sorts are now hard-typed"
   policy shift).

2. **Unitless `Scalar` always coerces silently** — banning a bare literal would
   break the corpus, and the spec's own DOF-units paragraph states it as the rule
   ("unitless literals coerce"). No new I-tier lints beyond the existing I-RATIO
   (2026-07-29 above); a nudge for any of Part 4's other slots needs its own
   measured-fire-count justification before it ships, same bar I-RATIO held itself
   to — out of this slice.

3. **Where a kind is undecidable/opaque, emit NOTHING** (or keep the existing
   W-DOF-UNITS where it already applies) — never guess. Ordinary binary arithmetic
   (`+ - * /`) over two numeric operands used to ALWAYS erase to `Scalar`
   regardless of the operands' kinds (`checker.py` 4545, the last row of
   `agent-plans/2026-07-29-numeric-sorts.md`'s Part 3.1 minting survey); it now PROPAGATES a kind
   via the opsem algebra (same-kind `+`/`-` preserves, `ratio × K = K`, `K / K =
   Ratio`, mixed distinct kinds erase) but the erasure itself still raises nothing
   — an author gets no diagnostic for `distance + angle`, only downstream, if that
   Scalar (or a correctly-propagated kind) happens to reach an existing kind-aware
   gate (the charted `at:`/`spread:`/`gap:` gates, the Range kind-compat check,
   W-DOF-UNITS). Cross-numeric-kind `let`/`fn` CONFORMANCE (`let d: Distance = <a
   Ratio>`) remains deliberately UNCHECKED — same "never guess without a design
   call" reasoning, still open (`agent-plans/2026-07-29-numeric-sorts.md` Part 4).

4. **Kind arithmetic is SINGLE-SOURCED through `aitna.units` (Python) /
   `rust/aitna-core/src/units.rs` (Rust), used by general inference — no per-site
   reimplementations.** A new pure `kind_join(op, a, b)` in `units.py`/`units.rs` is
   the one place the opsem algebra lives for ordinary arithmetic; `checker.py`'s
   `_inf_Bin` and `sem.rs`'s `infer_bin` both call it rather than reimplementing.
   Deliberately NOT merged with the pre-existing `dof_expr_kind` DOF-expression
   decider (same file): `dof_expr_kind`'s `+`/`-` arm treats an unresolvable
   sub-expression (a fn call) the same as an untagged literal, a decider-specific
   bias with no equivalent state in general inference (every operand there already
   has a concrete `Type.sort`, never an unresolved AST node) — merging would either
   lose that bias or invent a case general inference never produces. Applying rule
   4 to the SORTED-out finding below (the actual bug this rule caught) is what
   makes rule 4 more than a style preference.

**Implementation order (four phases, one commit each — `git log --oneline` on
`main` for the exact commits):**

- **Phase A — foundational port-gap fixes**, both filed TODO bugs: (A1) `sem.rs`
  carried its OWN independent copy of `dof_expr_kind`/`decide_units`/`const_kind`,
  entirely separate from `units.rs` (which `compile.rs`'s evaluator-side behavior
  already used correctly) — the checker's copy's `Let` arm recursed straight into
  the RHS and never read the `let`'s own annotation, so `let d: distance = 0.3`
  driving a slide DOF diverged: Python (and the Rust EVALUATOR, via `units.rs`)
  read it as decidable/absolute, but the Rust CHECKER read it as undecidable and
  raised a bogus W-DOF-UNITS — a real checker/evaluator disagreement despite the
  "single-sourced, so the warning and behavior can never disagree" claim in the
  code's own comments. Fixed by deleting the duplicate and routing `sem.rs`
  through `crate::units` directly (rule 4, applied retroactively to a mechanism
  that predates this slice). (A2) Rust's general `infer()` never tagged a
  `%`-suffixed literal Ratio (only two gate-local helpers local to the `at:`/
  `spread:` gate did) — `checker.py::_inf_Num` does this globally. Fixed by moving
  the tag into `ExprKind::Num`'s general arm and deleting the now-redundant local
  special case; traced to a real divergence (`infer_range`, so `50%..80%`'s
  Range element tagged Scalar in Rust vs Ratio in Python, reaching the Range
  kind-compat gate).
- **Phase B — kind arithmetic propagation** (rules 3/4 above): the centerpiece,
  described under rule 4.
- **Phase C — the two new slot gates** (rule 1 above: `gap:`, rotation angle).
- **Phase D** — `ann_type` (a `fn` param/return annotation) resolved ONLY the
  capitalized `ANN_SORT` table, so `fn mk(rr: distance)` bound `rr: Any` — the SAME
  two-table casing gap the `let`-mint fix closed for `let`, left open for `fn` at
  the time (that commit's own scope note, and `agent-plans/2026-07-29-numeric-sorts.md` Part 2's last
  row). Closed the same way: try `ANN_SORT` first, fall back to `PARAM_KIND_SORT`
  filtered to NUMERIC kinds only (value-sort resolution untouched).

**Corpus impact: ZERO across all four phases.** Every phase's stop rule (dump every
diagnostic — code, line, column — over all 290 corpus assets, both front ends,
before vs after) came back byte-identical; `diag_surface` confirmed 0 divergent
after each phase too. No corpus asset was rewritten; no phase needed a
STOP-AND-REPORT. `fuzz_sem` gained two new levers for the Phase C gates (rotating
the RATIO/wrong-kind source through a `%` literal, a declared `param`, and a
declared `let`, matching the existing `at:`/`spread:` lever's declaration-form
rotation): isolated measurement over 6000 fresh seeds landed 482 draws on the
`gap:` lever and 458 on the rotation lever, E-SORT firing on BOTH Python and Rust
for 100% of landed draws either way.

## Strict vector arity — `_v3`/`Val::v3` refuse any non-3 tuple, two documented 2-tuple sites pad locally, bare `at:` refuses a 2-tuple, a new checker vec-arity gate, `scatter scale:` capped at 2 (RATIFIED by Alex, 2026-07-29)

Closes both TODO ESCALATED bullets from the 2026-07-28 arg-shape sweep ("The general
`_v3` scalar/vector coercion silently truncates ANY n>3-component tuple" and "`scatter`'s
`scale:(lo,hi,…)` has the identical 3+-tuple truncation").

**The measured basis** (coordinator, 2026-07-29, instrumented `_v3` over all 281 corpus
assets): exactly TWO call sites ever receive a non-3-arity tuple, both a documented 2-tuple
arity — `_chart_layout`'s charted `at:(u,v)` (9 assets) and `_frames_for`'s bare-grid
`gap:(gx,gy)` (3 assets). ZERO corpus usage of padding at any general vector slot, while the
fill law manufactured degenerate geometry silently (`cube((0.4,0.6))` → a zero-thickness
slab, `scale((2,2))` → a flattened plane, `(x,)` padded to `(x,0,0)` inconsistently with
scalar `x` broadcasting `(x,x,x)`).

**Own re-verification (this slice, post-fix):** an instrumented sweep of the (now strict)
`Env._v3` over 263 corpus files (`aitna/eval/programs` + `assets/` + `gallery/`, every
`part` in every top-level shape) recorded 2457 total calls: 2431 exact 3-tuples, 26
frame/axis-anchor tags, ZERO scalars-miscounted-as-tuples, and — the number that matters —
**zero calls of any other arity** (1, 2, or 4+), because the two documented 2-tuple sites no
longer reach the shared helper at all (see rule 2). Zero `EvalError`s of any kind attributed
to vector arity; the run's 103 non-fatal errors are 100% pre-existing harness noise (a
simplified per-shape driver without `eval_shape(sd, params, program=…)` cross-file
resolution — "unbound name"/"unsupported head" from sibling sub-shape references), matching
the brief's own caveat, confirmed by grep (none mention "component"/"3-axis point"/
"3-vector"). NO corpus asset needed rewriting.

1. **`_v3` (Python, `evaluator.py:620`) and `Val::v3` (Rust, `eval.rs`) are now STRICT.**
   Accepted inputs: a scalar (broadcasts to `(v,v,v)`), an exact 3-tuple, and the existing
   tagged Frame/axis unwrap (Python's `("frame"|"axis", …)` tuple; Rust's `Val::Frame`
   origin). Any OTHER tuple arity — 1, 2, or 4+ — raises a loud error: `"a vector has
   exactly 3 components — got N"` (Python `EvalError`; Rust `Val::v3`'s message matches
   word-for-word, since `same_source_equiv`/`fuzz_sem` compare surfaces). The Python `fill`
   parameter is deleted outright — a grep of all ~54 call sites confirmed nothing ever
   overrode it. Every other Python `_v3` call site (52 of the 54) and every other Rust
   `.v3()` call site needed NO change: each already only ever receives a scalar or an
   already-3-tuple value (internal defaults like `(0.0,0.0,0.0)` are already 3-tuples; the
   corpus sweep above is the empirical proof).

2. **The two documented-2-tuple sites pad LOCALLY instead of delegating to `_v3`.**
   `_chart_layout`'s charted `at:` (Python `evaluator.py`, ~2975; Rust
   `compile.rs::chart_anchor`) and `_frames_for`'s bare-grid `gap:` (Python `evaluator.py`,
   ~2707; Rust `compile.rs::grid_gap`) each recognize their own 2-tuple case and build
   `(a, b, 0.0)` directly — z has no meaning in either slot (a chart is 2-D; a bare grid has
   no third axis), so 0.0 is a pure book-keeping value never read past index 0/1. Any OTHER
   arity at these two sites (0, 1, or 4+) still falls through to the strict `_v3`/`.v3()` and
   is refused generically — only the DOCUMENTED arity (2) gets the local carve-out.
   `compile.rs::grid_gap` already built its own `[f64;3]` by hand for the `Val::Vec` case
   (never delegated to `.v3()` for the 2-tuple in the first place) — only `chart_anchor`
   needed a code change on the Rust side. BYTE-IDENTICAL at both sites (verified: `ir_equiv
   --gate`'s 355/355 PASS count and the corpus oracle/diag_surface gates are unmoved — no
   golden/wire movement).

3. **Bare `at:` amendment — supersedes one sub-choice of the 2026-07-28 bare-at:/spread:
   decision** (see the AMENDMENT note on that entry, above): a 2-tuple bare `at:`
   (grid/linear/ring/radial, no `on` host) is now REFUSED — `E-ARG: "worldspace `at:` is a
   3-axis point; chart coordinates take `on <surface>`"` — instead of honoured as `(x,y,0)`.
   The original honour-as-`(x,y,0)` choice was justified ONLY as "consistency with the
   existing capability" (i.e. by the general `_v3` fill law rule 1 removes); under strict
   arity, consistency now points the OTHER way — refusing closes the SAME bare-vs-charted
   coordinate-space ambiguity the existing SORT gate (a ratio-sorted bare `at:` component,
   or a distance-sorted charted one) already polices, just at the arity layer instead of the
   sort layer. Zero corpus usage either way (measured). New checker literal gate
   (`checker.py::_inf_Call`, `sem.rs::infer_call`, both right next to the pre-existing SORT
   gate on the same node) plus a matching runtime backstop for a computed value
   (`evaluator.py::_bare_at3`, `compile.rs::bare_at3` — wired into grid/linear's `_recentre`
   and ring/radial's `at`, both Python and Rust). Updated the ONE test each side had that
   asserted the superseded pad-with-0 behavior (`test_eval.py
   test_bare_grid_linear_at_recentre`, `compile.rs
   bare_grid_linear_at_recentres_the_frameset`) — both repo test fixtures, not corpus assets.

4. **New checker literal gate (E-ARG) for a literal tuple of arity ≠ 3 at a slot the tables
   already type as a 3-vector** — bounded to the two existing chokepoints only, per Alex's
   explicit scope fence (no new per-slot gates invented where none existed; the runtime
   `_v3`/`.v3()` guard covers everywhere else): `_check_prim_arg_sorts`'s `"vec"`/
   `"num|vec"` categories (`box min:`/`max:`, `cube size:`) and the bare `at:` gate from rule
   3. `move`/`scale`/`rotate`'s vector arg deliberately did NOT get a new checker gate (no
   existing chokepoint validates their literal's arity today, only the NUMBER of positional
   args via `vocab.transform_arities` — inventing one would be exactly the "new per-slot
   gate" the scope fence forbids); the runtime guard refuses them identically, just later.

5. **`scatter scale:(lo,hi,…)` capped at 2 components** — its documented form IS the
   `(lo, hi)` pair; a 3rd+ component used to be silently dropped
   (`slo, shi = float(sc[0]), float(sc[1])` never read past index 1 — the exact same
   truncation shape as the bare-grid gap bug, just outside `COMBINATOR_PARAMS`'s closed-set
   validation). Fixed at all three tiers (`evaluator.py::_call_scatter` runtime backstop,
   `checker.py::_inf_Call` literal gate, `eval.rs::eval_scatter` + `sem.rs::infer_call` Rust
   port), landed as its own commit per Alex's brief. Zero corpus usage of a 3+-tuple `scale:`
   (grep-confirmed; the two corpus mentions are both the documented 2-tuple, one in a
   comment).

**A latent Rust-port-only divergence, found and fixed en route (not part of the ratified
decision, a pure bug fix):** `eval.rs`'s `"polygon"` arm routed every point through `.v3()`
— a shortcut that happened to reproduce the right answer under the OLD permissive fill law
(pad-then-truncate degenerately equals "read index 0/1") but was never actually a `_v3`
consumer on the Python side: `evaluator.py::_call_polygon` reads `p[0]`/`p[1]` by plain
indexing, tolerant of ANY length ≥ 2 (`polygon`'s points are a genuine 2-D list, z always
forced to 0 — `geo_prim2d_probe.aitna`'s `blade` part deliberately mixes 2- and 3-tuple
points to pin exactly this z-drop). Strict `.v3()` broke this corpus asset's golden/eval
tests immediately (`geo_prim2d_probe_full_ir_matches_golden_modulo_provenance` /
`…_provenance_matches_postfreeze_golden_byte_exact`); the fix is NOT a third `_v3`
carve-out but making the Rust polygon arm match the Python reference exactly (read `t[0]`/
`t[1]` off the evaluated `Val::Vec` directly, tolerant of any length ≥ 2, never call `.v3()`
at all) — this was always the correct port, the old code's `.v3()` shortcut was latent and
only this slice's strictness surfaced it. No golden/wire movement (the fixed behavior IS the
old behavior, just reached by a route that doesn't collapse under strict arity).

**Fixture/generator flush** (this bug class hid in repo fixtures twice before, per the
grid-gap slice's own precedent): ran `python3 -m aitna.run_tests` (577/0), `python3 -m
aitna.bpy.test_eval` (796/0, one fixture updated for rule 3's amendment), `python3 -m
aitna.test_ir`/`test_ir_wire`/`test_ir_wire_postfreeze`/`test_rigmath` (all green,
unaffected), `cargo test -p aitna-core` (613/0, one fixture updated for rule 3 + the polygon
port fix above), `cargo clippy --workspace --all-targets -- -D warnings` (clean), and both
Python fuzzers (`aitna.fuzz` default mode 2000/2000 checker-valid, `--coverage 400` 76/76
ops, `--soundness 400` 400/400 correctly rejected, `--finish 300` 300/300) — no repo-internal
fixture or generator needed a fix beyond the two test-file updates named in rule 3 above (no
generator in `aitna/fuzz.py` or `grammar_freeze/fuzz_*.py` emitted a wrong-arity vector
literal at a general slot; `gen_degenerate_instancing`'s `grid gap:(0,0)` and `linear
offset:(0,0,0)` are both already the correct documented arity from the prior grid-gap
slice's own fixture fix).

**`fuzz_sem`'s combinator/pipe-op arg-family lever** (`_inject_combinator_probe`, `k in
range(16)`, was `range(13)`) gained three new cases: k=13 bare `at:` 2-tuple (rule 3), k=14 a
literal 2-tuple at `box min:` against a valid 3-tuple `max:` (rule 4), k=15 a `scatter
scale:` 3-tuple (rule 5). Isolated measurement over 6000 fresh seeds: 76/76, 59/59, 66/66
draws landed E-ARG on BOTH Python and Rust (100% fire rate when selected — real teeth, not
just structural presence). Full gate: `python3 -m grammar_freeze.fuzz_sem 6000` — 0 superset
violations, styles OFF and ON. `python3 -m grammar_freeze.fuzz_equiv 2000` — 0 disagreements
(unaffected by this slice; re-run for the gate list regardless).

**sem_cases**: three new boundary fixtures registered in `gen_sem.py`'s BOUNDARY list and
hand-materialized (fixture + MANIFEST row, matching gen_sem's byte-for-byte output, per the
bare-grid-gap/charted-arity-gate precedent — lands without a full `gen_sem.py` regen, whose
corpus glob touches unrelated deferred state): `bare_at_2tuple.aitna`,
`vec_slot_arity_box_min.aitna`, `scatter_scale_3tuple.aitna` — each single-code E-ARG,
verified against BOTH `check_text` and the Rust `aitna check --json` binary before
materializing.

**Gates, full battery:** `python3 -m aitna.run_tests` 577/0; `python3 -m aitna.bpy.test_eval`
796/0; `test_ir`/`test_ir_wire`/`test_ir_wire_postfreeze`/`test_rigmath` all green; `cargo
test -p aitna-core` 613/0; `cargo clippy --workspace --all-targets -- -D warnings` clean;
`grammar_freeze.ir_equiv --gate` 355/355 PASS, ratchet unchanged; `grammar_freeze.oracle`
290/290; `grammar_freeze.diag_surface` 0 divergent; `grammar_freeze.same_source_equiv
--strict` clean (622 total, 0 novel classes, the sole catalogued spin-desugar divergence
only); `grammar_freeze.check_regressions` 34/34 converge; `grammar_freeze.fuzz_sem 6000` 0
superset violations (styles OFF/ON); `grammar_freeze.fuzz_equiv 2000` 0 disagreements. NO
STOP-AND-REPORT triggered — zero corpus assets needed rewriting, zero golden/wire movement,
no `_v3`/`.v3()` call site legitimately needed a non-3-arity tuple beyond the two named sites
(the polygon finding was a port bug, not a third carve-out), no slot's documented arity was
ambiguous.

## Non-finite chart coordinates refuse loudly at their MINT point, both front ends (RATIFIED by Alex, 2026-07-31)

Closes the TODO bug "non-finite chart coordinates are silently clamped — with an
ORDER-DEPENDENT NaN fate." Same house stance as the mirror `normal:` zero-vector
guard and the non-coplanar boolean error: a NaN/±inf value reaching geometry is
never acceptable garbage-out, it is refused loudly, evaluator-tier.

**Measured basis (this slice, 2026-07-31).** The TODO's table was confirmed, with
two corrections found by actually running the front ends rather than trusting the
write-up:

1. **Overflow reproduces, but not via `1e999`.** The lexer's `NUM` token has no
   exponent (`e`/`E`) grammar at all — `1e999` lexes as `NUM("1")` + `IDENT("e999")`,
   a parse error, not a silent `inf`. The real vector is DIGIT COUNT: the parser
   calls Python's `float()` directly on the raw digit string with no range check,
   so a 400+-digit literal silently overflows to `inf` at PARSE time (confirmed:
   `check_text` gives 0 diagnostics for a shape using one — the checker only
   infers a literal's SORT, never inspects its magnitude). `inf − inf` (two such
   literals subtracted) gives NaN the same way. Both reach a `(u,v)` slot with
   zero diagnostics on either front end.
2. **The bound-first clamp's NaN→1.0 fate is real and reachable** — confirmed by
   running a sweep-ribbon `@ (u,v)` with an overflowed literal through both
   `aitna.bpy.evaluator.eval_shape` and `aitna check|compile --json`: before this
   fix, both silently built a part with the ribbon frame pinned to the rail end.
3. **The value-first `_clamp01`/`clamp01` propagation is real but NOT reachable
   today, in either language, for the same underlying reason with an OPPOSITE
   symptom.** Every current call site feeds `_clamp01`/`clamp01` a value derived
   from `hash01`/`vocab::hash01` (jittered/poisson/voronoi scatter), and a
   non-finite SEED/COUNT/DENSITY never survives to the clamp: Python's `_hash01`
   does `int(round(float(a) * 1000.0))`, and `round()`/`int()` on NaN/inf RAISE in
   CPython (`ValueError`/`OverflowError`) before `_clamp01` ever runs; Rust's
   `hash01` does `(a * 1000.0).round_ties_even() as i64 as u32`, and Rust's `as`
   float→int cast SATURATES a non-finite value to a defined finite result instead
   of panicking — so it never raises, but it also never produces a non-finite
   coordinate. Net effect: today, a NaN/inf scatter seed makes Python raise an
   unrelated, uglier error (`"ValueError: cannot convert float NaN to integer"`)
   while Rust silently computes a wrong-but-finite result — a genuine, PRE-EXISTING
   Python/Rust divergence in `hash()`/`rand()`-adjacent float→int conversion, out
   of this slice's scope (it is not about chart coordinates, it is about every
   float-to-count/index conversion in the language — an `agent-plans/2026-07-29-numeric-sorts.md`-adjacent
   question). Recorded in RESEARCH.md; the `_clamp01`/`clamp01` guard added below
   is defense-in-depth for this path, not a live fix.

**The fix: refuse at the MINT point, not inside the chart.** `Chart.sample`/
`Chart::sample` is a single dispatcher, but it is not where a non-finite value is
easiest to stop cheaply — Rust's `Chart::sample` is infallible (`Frame4`, not
`Result`) and threading a `Result` through it would ripple into ~20 call sites
across `chart.rs`/`relief.rs`/`seat.rs`/`eval.rs`/`compile.rs`, including several
that only ever pass a hard-coded, provably-finite `(0.5, 0.5)`. Instead, every
place a `(u,v)` pair is MINTED from a user expression — before it ever reaches a
chart — now calls a shared guard:

- **Python** (`aitna/bpy/evaluator.py`): `_require_finite_uv(u, v)`, raising
  `EvalError(ERR_CHART_COORD_NONFINITE)`. Wired into `_surface_at` (`surf @
  (u,v)`), `_attach_target_frame` (`attach … to:(Surface) at:(u,v)`),
  `_mark_anchor` (`disc r on face @ (u,v)`, the single-anchor mark case), and two
  shared generators wrapped once each: `_chart_layout` (renamed impl to
  `_chart_layout_raw`; the wrapper validates every `(u,v,θ)` — covers BOTH `<grid/
  linear/ring/radial> on S` mounting and `_maybe_distributed_mark`'s marks, since
  both consume the same list) and `_scatter_coords` (validates every distribution's
  output — covers both charted `scatter` and `panel`/`fracture`'s `dist:voronoi`/
  `dist:poisson`, which never touch a `Chart` at all, just a world AABB lerp).
- **Rust**: `require_finite_uv(u, v) -> Result<(), String>` (`eval.rs`), same 5
  call sites — `Env::surface_at`, `mate_target` (`compile.rs`), `Env::mark_anchor`,
  `chart_mark_coords` (`compile.rs`, the shared generator — one guard, same two
  consumers: `chart_stamps` and `Env::maybe_distributed_mark`), and
  `scatter_coords`. `ERR_CHART_COORD_NONFINITE` is byte-identical to the Python
  message (confirmed: `ir.compile_ir`'s skip note and `aitna compile --json`'s
  skip note are IDENTICAL strings, `{shape}:{part}: EvalError: {msg}`, on every
  probe run). `ref_eval_skip` (`compile.rs`) gained the message in its allowlist
  (alongside ÷0/√neg/mod) so `compile_static` degrades the ONE part rather than
  aborting the whole shape — matching the reference's per-statement skip.

**Once non-finite values cannot reach them, the clamps are honest again.**
`chart.rs`'s four arc-length sites (`at_u_ribbon`/`rail_at_tube`/`sec_at`/`mer_at`)
had `#[allow(clippy::manual_clamp)]` plus a "NOT `clamp` — NaN parity" comment;
all four are now a plain `.clamp(0.0, 1.0)`, the `#[allow]`s removed, comments
updated to point at the upstream guard. `chart.py`'s matching four sites and
`_clamp01`/`clamp01` keep their spelling (Python has no clippy lint to satisfy)
but gained a one-line note doing the same job.

**A pre-existing, unrelated gap surfaced by testing, NOT introduced by this fix:**
`compile_static`'s `Attach`/`Finish` statement handling is a SEPARATE pass from
the per-`part` loop (`ref_eval_skip`-gated); an error from EITHER pass — this
one's message included, but ALSO any other, e.g. the pre-existing "cap cannot
reach inside a sub-shape instance" or "a stamped/instanced subject distributes its
seat — not ported" messages, confirmed on the already-accepting corpus asset
`relay_mast_kit.aitna` — is FATAL for the whole shape in `compile_static`, where
the Python reference always grants a graceful per-statement skip. This is an
existing `compile_static` architecture limit (attach/finish recovery granularity),
not something this slice's message causes or should fix; noted here so it is not
mistaken for a new front-end divergence.

**Fixtures.** No `fuzz_sem` lever: `fuzz_sem` diffs `check_text`/`aitna check
--json` — the CHECKER, a purely static pass that infers a literal's SORT and
never its magnitude — so a checker-level differential fuzzer has no observable
signal to fuzz here; this bug is evaluator-tier by construction, and the checker's
behavior (0 diagnostics for an overflowed literal) is correct and unchanged on
both sides. Regression coverage instead lives where the bug lives, in the
evaluator test suites on both sides: `aitna/bpy/test_eval.py::test_chart_coord_
nonfinite` (6 assertions: the 4 live mint points end-to-end through `eval_shape`,
a same-shape finite-out-of-range non-regression check, and a direct monkeypatched
probe of `_scatter_coords`'s defense-in-depth guard) and `eval.rs::chart_coord_
tests` (4 unit tests: both infinities + NaN refused, an ordinary finite
out-of-range value passes, the message is pinned byte-for-byte, and the
scatter/hash-saturation finding above is pinned so a future `hash01` fix doesn't
silently reopen this path without a test noticing). Not a corpus change — the
accepting corpus stays 290/290 (grep-confirmed: no asset uses an overflow-scale
literal).

**Gates, full battery:** `python3 -m aitna.run_tests` 577/0; `python3 -m
aitna.bpy.test_eval` 802/0 (796+6); `test_ir_wire`/`test_rigmath` green; `cargo
test -p aitna-core` 364+11/0 (360+4 lib unit tests, plus the other suites
unaffected); `cargo clippy --workspace --all-targets -- -D warnings` clean;
`grammar_freeze.ir_equiv --gate` 355/355 PASS, ratchet unchanged (355/355/0/12/0/0);
`grammar_freeze.diag_surface` 290/290, 0 divergent; `grammar_freeze.oracle`
290/290 positives, 9/9 negatives, 4/4 boundary; `grammar_freeze.same_source_equiv
--strict` clean (622 total, 0 novel classes); `grammar_freeze.import_equiv` 290/290;
`grammar_freeze.fuzz_sem 1500` and `5000` both 0 superset violations, styles
OFF/ON. NO STOP-AND-REPORT triggered by the fix itself: zero corpus movement,
zero golden/wire diff, the refusal is unreachable from any currently-valid corpus
asset (grep + full-corpus `eval_shape` sweep over all 281 non-parametrized shapes:
zero occurrences of the new message). The `compile_static` attach/finish
recovery-granularity gap (above) is flagged, not fixed — pre-existing, out of
scope.

## `W-POLYGON-FLAT` promoted to `E-POLYGON-FLAT` — a HARD error, not a warning (RATIFIED by Alex, 2026-07-31)

Alex's verbatim reasoning: "bump W-POLYGON-FLAT to error tier (it makes no sense
to accept nonsense numbers we just drop anyway)." On scope: "accepting a 0 in z
is fine, since it's technically more clear."

**The predicate does not change, only the tier.** `polygon` lays its points in
the XY plane and forces z ≡ 0. `_lint_polygon_flat`/`lint_polygon_flat`
(`checker.py`/`sem.rs`) already fired on a point whose z is non-zero OR
non-literal (the narrow "is it SAFE" test — a name or expression counts as
unsafe even if it might evaluate to 0, since the checker never evaluates it).
That exact predicate now raises a HARD error, renamed `E-POLYGON-FLAT`; the
tier is encoded entirely in the code's prefix (`checker.py`'s `HARD` set / a
`sem.rs` `HARD_SEV`/`HARD` membership) and the string the test harnesses key
their expectation on, so promoting it was a rename plus two set-membership
adds, not new logic.

**Why `(x, y, 0)` stays legal and clean, not just accepted.** Writing the
literal zero *states* the planarity rather than leaving it implied — Alex
considers that clearer, not sloppier, so it is not merely tolerated but the
*documented* spelling for a 3-tuple polygon point. A bare 2-tuple (no z at all)
is equally legal, unchanged. What is refused is only a z the author cannot have
meant: a **non-zero** literal (the profile was authored with real height and
`polygon` would have silently thrown it away), or a **non-literal** z (a name
or expression) — the checker cannot prove a non-literal is zero without
evaluating it, and it deliberately doesn't (this is a static, syntactic test,
not a symbolic-evaluation one), so the escape hatch for a value that legitimately
computes to 0 is to write it as a bare 2-tuple instead, which carries no z claim
to fail to prove.

**The message's teaching content is kept, phrasing moved from silent-drop to
refusal.** It still steers to a `polyline`/`catmull` of `(radius, 0, height)`
points in the XZ plane for a profile that genuinely wants height — that advice
was always correct and doesn't change — but it now says the profile is REFUSED
outright, not that it "silently flattens", because acceptance no longer happens
at all. Both front ends emit the identical string (verified byte-for-byte via
`check_text` and `aitna check --json`).

**The `W-REVOLVE-FLAT`/`polygon` deferral changes MEANING, not behavior.**
`_lint_revolve_flat`/`lint_revolve_flat` already special-cased a `polygon`
profile that trips the z-check: it returns without adding `W-REVOLVE-FLAT` (or
the `I-REVOLVE-BAND` advisory), commented "W-POLYGON-FLAT owns this one" — a
dedup against double-warning. The CODE PATH is unchanged (still bails the same
way, same test), but the comment at both sites now explains why bailing is
still correct once the owner is an error: the program is already refused for
that profile, so an advisory on top would be noise on an invalid build, not an
independent second finding. This is a semantic reframing of an existing branch,
not new logic — no test's expected verdict changes as a result.

**`polygon` stays deliberately OUTSIDE the strict-vector-arity contract**
(`eval.rs` ~2838, the 2026-07-29 "strict vector arity" decision above) — this
slice does not touch that boundary. `polygon`'s points are a genuine 2-D point
list read by plain indexing tolerant of any length ≥ 2, not a 3-vector
coercion through `_v3`/`.v3()`; a bare 2-tuple point is legal precisely because
`polygon` never was a `_v3` consumer. This slice only refuses a z value that
cannot have meant what it says — it does not newly require exactly 3
components, and a 2-tuple point remains just as legal as it was before.

**Corpus fallout: exactly one asset, wire byte-identical.**
`aitna/eval/programs/geo_prim2d_probe.aitna`'s `blade` point list carried the
corpus's ONLY trip of this predicate: `(0.1, 0.35, 0.9)`. Rewritten to the bare
2-tuple `(0.1, 0.35)` (the non-zero z the profile never used dies with it), and
— so the mixed 2-/3-tuple point-list coverage this asset exists to exercise
doesn't evaporate — the previously-clean 2-tuple `(0.5, 0.3)` became the
literal-zero 3-tuple `(0.5, 0.3, 0)`, the newly-documented planar spelling.
Verified BYTE-IDENTICAL: serialized both the pre- and post-edit source through
`ir.compile_ir`/`asset_to_json` and diffed — every field matches except the two
`source_ref`/`placement_source_ref` `end_col`s on the `blade` part's own
source line (112→110), an unavoidable, purely-textual consequence of the line
getting two characters shorter, not a geometry change; with `source_ref` fields
stripped the two IR objects compare EQUAL. This is the whole point of the
rewrite being safe — the `0.9` was being dropped by the evaluator either way,
so replacing it changes nothing the build ever saw. The other three `polygon`
call sites in the corpus (`ornithopter_drone` ×2, `guard_rail`) use all-zero-z
3-tuples and were already legal; grep + `diag_surface`'s full-surface sweep
confirm no second asset trips the new error. The asset's header comment (the
`polygon` bullet in the 2-D-prim gate table) and the `blade` part's inline
comment were rewritten to say what's true now: a literal-zero 3-tuple is the
documented planar spelling, a non-zero z is refused.

**Regenerated, not hand-edited, everywhere a generator owns the file**:
`grammar_freeze/gen_conformance.py --update` (the flat corpus twin, verbatim —
1 file), `grammar_freeze/gen_ast.py --update` (the `corpus_ast` structural
golden for the rewritten `blade` line — 1 file), `python3 -m
aitna.test_ir_wire_postfreeze --update` (the post-freeze golden's provenance
columns for the same line — 1 file), and `grammar_freeze/gen_sem.py` (updates
`sem_cases/MANIFEST`'s `polygon_dropped_z.aitna` row to `E-POLYGON-FLAT` and
drops `geo_prim2d_probe` from `W_EXPECT` entirely, since it no longer carries
any W-code; `SEM_EXPECT`/`I_EXPECT` are untouched — no corpus asset carries
`E-POLYGON-FLAT`, so the new `SEM_CODES` membership adds a gate with nothing
to gate yet). Every one of these diffs is confirmed to touch ONLY the one
asset — no other corpus row moved.

**`SEM_CODES` registration (`grammar_freeze/gen_sem.py`) — the blind-spot this
repo has been bitten by before.** `E-POLYGON-FLAT` is added to the `SEM_CODES`
tuple that gates the corpus E-tier multiset (`SEM_EXPECT`); an E-code left out
of that list is invisible to the per-asset E-SORT/E-DOF/E-CAP/E-ARG comparison
the same way `W-POLYGON-FLAT` once sat unrecorded in a stale `W_EXPECT` before
`diag_surface.py` existed to catch exactly this class of gap (`sem_parity.rs`'s
own history comment). `diag_surface.py`'s FULL, unfiltered surface comparison
is the backstop regardless (290/290, 0 divergent, confirmed this slice), but
`SEM_CODES` is the narrower, faster-to-read gate and should not silently
exclude a live E-code.

**Negative fixture, in the tier where refused programs live.** Python:
`run_tests.py`'s `NEG` dict (moved from `LINT`, since a `LINT` entry asserts
`r.valid` — which is now false) — `NEG["polygon point carries a non-zero z
(E-POLYGON-FLAT)"]`, plus a new `POS["polygon_explicit_zero_z"]` fixture
pinning the literal-zero 3-tuple side clean. Rust: `sem_cases/MANIFEST`'s
`polygon_dropped_z.aitna` row (regenerated to `E-POLYGON-FLAT` above) already
serves as the `sem_parity.rs` `boundary_positives` fixture for the refused
form; its membership match-arm list moved from the W- to the E- group.
`sem.rs`'s own unit tests (`epolyflat`, renamed from `wpolyflat`) pin the same
boundary directly, plus the revolve-deferral test
(`polygon_dropped_z_revolve_yields_to_epolyflat`, renamed) and a new
`severity_tiers_match_reference` assertion (`E-POLYGON-FLAT` → `"error"`).

**Fixture/generator flush.** `aitna/fuzz.py::_polygon` already never emits a
non-zero z (its own comment said so, for the warning; now updated to say
"refuse" instead) — no generator anywhere mints a wrong-z polygon point, so no
lever needed adding to `fuzz_sem`.

**Gates, full battery:** `python3 -m aitna.run_tests` 578/0; `python3 -m
aitna.bpy.test_eval` 802/0; `test_ir_wire`/`test_rigmath` both green; `cargo
test -p aitna-core` 617/0; `cargo clippy --workspace --all-targets -- -D
warnings` clean; `grammar_freeze.ir_equiv --gate` 355/355 PASS, ratchet
unchanged (355/355/0/12/0/0); `grammar_freeze.diag_surface` 290/290, 0
divergent; `grammar_freeze.oracle` 290/290 positives, 9/9 negatives, 4/4
boundary; `grammar_freeze.same_source_equiv --strict` clean (622 total, 0 novel
classes, the sole catalogued spin-desugar divergence only); `grammar_freeze.
import_equiv` 290/290; `grammar_freeze.fuzz_sem 8000` 0 superset violations,
styles OFF/ON. NO STOP-AND-REPORT triggered: exactly one corpus asset trips the
new error (the pre-authorized `blade` point), the IR wire is byte-identical
modulo the rewritten line's own provenance columns, no second asset trips
`E-POLYGON-FLAT`, and the diagnostic never fires on a 2-tuple or a
literal-zero 3-tuple (both front ends, live-probed).

## `W-SELECT-EMPTY` — one build-time code for any selector that matches nothing (2026-07-31)

A selector that resolves to the empty set is one author error. Today it has four
outcomes, measured 2026-07-31:

| consumer | selector matches nothing | the author gets |
|---|---|---|
| `finish` on a region | `W-FINISH-EMPTY` | a build advisory, and the IDE shows it |
| `finish` on a part / subpart | — | a `print()` at three sites, invisible to the IDE |
| `bevel` / `round` with `edges` | — | nothing; the unmodified solid |
| `emboss` / `attach` on an unchartable face | `E-CAP` | the statement is dropped |

Ratified (Alex): **`W-SELECT-EMPTY` is the name, and it covers geometry and
finishes alike.** A miss is a fact about the selector, not about what consumes it.

The existing code already agrees. `W-FINISH-EMPTY` branches on the SELECTOR kind
(`normal` / `planarplane` / `provenance`) and writes its hints about selectors: an
off-axis normal, a provenance operand that is fully carved away. Only the code name
and the phrase "painted nothing" are consumer-shaped. So this renames a diagnostic
to match the analysis it already performs, rather than inventing one.

**What stays separate.** `E-CAP` "surface is not charted" is a different fact: the
selection succeeded and the geometry cannot carry a chart. A `hull` of two spheres
has no flat face to find, and `E-CAP`'s steer is what makes that useful. Do not fold
it in. Its defect is that eval DROPS the statement instead of refusing, which is
tracked separately.

**The tier is per-consumer, by what the miss costs.** A `finish` that paints nothing
leaves correct geometry and wrong appearance, so an advisory is right. A `bevel`
that matches nothing returns geometry the author did not ask for — measured
identical to writing no bevel at all (16 verts / 24 edges / 10 faces either way) —
so that is a refusal. One analysis and one code; the severity follows the cost.

**Rename scope** (build-tier only, so no `gen_sem` manifest and no Rust emission):
`aitna/bpy/render.py` (the emit site and `FINISH_MISS`), `aitna/bpy/evaluator.py`
(3 comments), `aitna/bpy/ide_worker.py`, `aitna/bpy/test_geo.py` (5 fixtures),
`ide/src/main.js`, `spec/aitna_cheatsheet.md`, `spec/aitna_operational_semantics.md`,
and one comment in `rust/aitna-core/src/compile.rs`. `W-FINISH-AMBIGUOUS` is a
different condition and is unaffected.

`FINISH_MISS` also carried `W-DECAL-DIST-CYL` (retired 2026-12-29), which is an unsupported-feature
notice and not a selector miss. The channel wants a name that is not `FINISH_MISS`
once it carries a general code.

## An `Axis` anchor stores a UNIT direction in the wire (RATIFIED 2026-07-31)

`AnchorNode(kind='axis')` stores an unnormalized direction whose magnitude is the
source segment's length. Measured:

```
anchor hinge_ax = axis(segment((-0.06, 0, 0.08), (0.06, 0, 0.08)))
→ AnchorNode(kind='axis', origin=(0, 0, 0.08), axis=(0.12, 0, 0))
```

So extent rides inside a field named for a direction. A consumer that normalizes
discards it; one that does not uses it. One field, two readings, no diagnostic.

**Ratified (Alex): normalize in the wire.** An axis with bounded extent is a
segment, and `Path` already covers that — so `Axis` is a LINE: dimension 1, empty
boundary, unbounded rather than looped. `axis(segment(a, b))` reads as a
constructor argument: the segment supplies origin and direction, and the axis is
not the segment.

**Behaviour is unchanged, measured.** No reader in `evaluator.py`, `rigmath.py` or
`realize.py` uses the magnitude, and `rust/aitna-core/src/rigmath.rs:169`
(`norm_axis`, applied at `:181`) normalizes it already — `:80` documents the
rotation as "auto-normalized". The magnitude is dead information the one real
consumer discards.

Author-facing syntax does not change. The wire does, so the goldens move for the
110 axis anchors in the corpus's 273 — a reviewed contract diff, not a regold.

## Numeric sorts are LOAD-BEARING; a bare `Scalar` is read by context (RATIFIED 2026-07-31)

**Ratified (Alex): the sorts should become load-bearing.** A consumer reads the
numeric kind of what it is given and behaves accordingly, rather than calling
`float()` and discarding it.

**A bare `Scalar` stays context-polymorphic (Alex).** Load-bearing does NOT mean
every literal must be tagged. The rule is:

- an untagged `Scalar` is interpreted by the SLOT — distance or ratio as that slot
  requires;
- a TAGGED kind that contradicts the slot is `E-SORT`;
- an untagged literal in a slot with a preferred spelling gets the improvement-tier
  nudge, not an error.

Measured 2026-07-31 on charted `at:`, which already implements it:

| `at:` component | result |
|---|---|
| `0.5` — bare Scalar | `I-RATIO` — a nudge |
| `w` where `w: distance` | `E-SORT` |
| `w * 0.5` | `E-SORT` — the tag survives arithmetic |
| `w + w` | `E-SORT` — likewise |
| `w / w` | clean — `Distance / Distance → Ratio`, which is what the slot wants |

**The arithmetic prerequisite is already met**, contrary to a stale line in
`agent-plans/2026-07-29-numeric-sorts.md` Part 3 that still reads "binary
arithmetic ALWAYS ERASES to Scalar". `_inf_Bin` calls
`_units.kind_join(e.op, lt.sort, rt.sort)` (`checker.py:4621`), ported at
`rust/aitna-core/src/units.rs:43`, and `kind_join` makes `Scalar` the identity
element — `Scalar * X → X`, `Scalar + X → X` — which is precisely what keeps an
untagged literal polymorphic while a tagged value carries its meaning through an
expression. Fix that stale line when the plan is next touched.

**What this settles.** Two places where a `Distance` and a `Ratio` sit unmarked in
one call now have an answer:

1. Charted `radius:` is a world distance and `at:` is a chart fraction, with
   nothing in the source saying so (`_chart_layout_raw` divides by `ch.E_u`/`E_v`).
   `radius: 30%` parses today and means exactly `0.30`, because every consumer
   reads through `float()`. Under this decision the sort decides the coordinate
   system.
2. The two region forms (`agent-plans/2026-07-31-seating-and-frame-consumers.md`
   §A0.7) — `top @ (0.2..0.8, 0.2..0.8)` in chart coordinates versus
   `(quad(0.2, 0.1) on top) @ (0.5, 0.5)` in world units — become one region
   concept whose extent may be given in either system, with the sort saying which.

**A corpus asset that changes is not a blocker (Alex).** Accepting a `Ratio`
properly in a consumer is correct behaviour; an asset whose geometry moves because
it wrote a fraction into a metric slot was relying on the slot ignoring the sort.
Review the diff as a reviewed semantic change, per the golden-file rule, and take
it.

**The blast radius is near zero anyway, measured 2026-07-31.** All 67 `%` literals
in the corpus sit in `@ (u%, v%)` chart coordinates, in `param … : ratio`
declarations, or in comments. Not one is in a slot whose meaning this decision
changes — `radius:`, `gap:`, `spread:`, `offset:` carry no `%` literal anywhere in
the corpus. So this mostly makes a currently-meaningless spelling meaningful
(`radius: 30%` parses today and means exactly `0.30`) rather than reinterpreting
existing source.

**Scope note.** The consumers, not the checker, are the work: the checker already
infers and propagates these kinds (see the corrected §3.3 of
`agent-plans/2026-07-29-numeric-sorts.md`). Each `float(...)` on a sorted slot is a
site that must read the kind instead. Land it slot by slot so each diff is
reviewable.

## Extent lives at dimension ≥ 1, and it is BAKED into the sort (RATIFIED 2026-08-01)

Source: `agent-plans/2026-07-31-seating-and-frame-consumers.md` §A0.1–§A0.3.

> A value carries extent if and only if its dimension is ≥ 1.

Not a new invention. `aitna/types.py:33`'s `DIM` is already a total function on the
geometric sorts, and `checker.py:3481`'s `anchor_dim` already evaluates it
statically — for joint DOF accounting at `:4094`, then discards the answer. The
static machinery exists; nothing carried it forward.

A `Frame` is dimension 0. Its basis is **orientation, not extent** — three
directions at a point, with no measure along any of them. That is why every
projection onto a frame loses extent, and why the loss only shows on curved
geometry: at dimension 0 a first-order sample is exact, and curvature is the
second-order term it drops.

**Extent is baked into the sort, not carried as a facet.** The existing facet
vocabulary shows why: `Closed` says the boundary is empty, `Planar` says the extent
lies in a plane, `Charted` says it carries coordinates, `OneSided`/`TwoSided` say
which sides are real, `Incident` says it attaches to a host's boundary. Every one
qualifies an extent that already exists; none says whether extent exists. Dimension
does. A facet that tried to add extent to a dimension-0 value would name a loss
rather than undo it.

WHY it matters: three silent-geometry defects (that plan's §0) are one fault — a
value with extent projected onto a value without it, with a consumer downstream
needing what was dropped. This rule decides where extent may live, so the fix is
one law rather than three patches.

## `Anchor` is parameterised by what it names — `dim(Anchor(T)) = dim(T)` (RATIFIED 2026-08-01)

Source: §A0.5. `ANCHORV` is a sort (`types.py:16`) and is absent from `DIM` — a
geometric sort whose dimension is unspecified, which a primarily-static geometric
type system cannot have.

The container was designed to hold a frame as a mount point, a bounded region of a
surface as a port, or both. The frame half shipped; the region half is accepted by
the checker and implemented nowhere.

**"Both" is derivable, not stored.** A region yields a frame; a frame cannot yield a
region; and `@ coord` is the projection operator, which already exists. Measured: of
273 corpus anchor declarations, 44 already end in an `@` projection plus 41 more in
the parenthesised `(planar … on X) @ …` form — sites where the region existed in
the source and was collapsed at the declaration, because the container could not
hold it. No case needing both stored was constructible.

So parameterise it the way `Group(elem)` already is via `Type.elem`:

> a port serves a consumer needing extent **iff** `dim(Anchor(T)) ≥ 1`, and a
> seating-depth consumer **iff** `dim ≥ 2`.

`AnchorNode(kind='frame')` becomes correct only for `Anchor(Point)` and
`Anchor(Frame)`. It predicts the measured evidence without being fitted to it: a
Surface-valued anchor emits nothing today precisely because the representation has
no room for a dimension-2 payload.

It is **opt-in**: a port holds a region only where the author declares a
Surface-valued anchor. An anchor ending in `@ center` stays `Anchor(Frame)` with
today's behaviour and today's wire.

## Marks consume a Surface; a `FrameSet` is a set of frames and nothing more (RATIFIED 2026-08-01)

Source: §A and §B. Two halves of one boundary — what needs a surface, and what a
set of frames may claim to be.

**A mark needs its source surface.** A frame is a first-order point sample of a
surface, which suffices for a rigid body, whose geometry does not depend on the
host. A mark has extent ON the host, so on a curved surface its geometry depends on
the surface across the whole footprint.

**A `FrameSet` carries no provenance facet.** It is an aggregate of dimension-0
values, so it has no extent, and no facet can give it one — §A0.3's row, derived
rather than argued. A provenance facet would also be non-local: it makes a
consumer's behaviour depend on how its operand was built, so a refactor that
preserves the frames changes the geometry. Anything consuming a `FrameSet` uses it
without caring how it was generated, and anything consuming a single `Frame`
distributes over a set by `map`.

## The seat is declared on the mounted object; the default stays origin-at-frame (RATIFIED 2026-08-01)

Source: §C and §E. Where a body meets its frame is a property of the BODY, declared
once as a port, not restated at every mounting site.

**The default, where no port applies, is the body's own origin on the frame.**
Three reasons, and the third is general:

1. Overlap into a curved host is frequently what the author wants — a cylindrical
   stud on a curved wall should sink in.
2. An authored part that should seat by its base can put its origin there, which is
   what a port already does.
3. **Prefer the default whose failure mode is observable.** Origin-at-frame fails
   toward overlap, and `W-OVERLAP` already detects and grades it by depth. Base
   seating fails toward a hairline gap on a curved host, and the lint that would
   catch it is `I-SEAM` — which SKIPS already-attached pairs by design, because
   attachment is supposed to guarantee contact. Making base seating the default
   would break that guarantee and then require `I-SEAM` to make a tolerance
   judgment on exactly the pairs it currently trusts. Overlap needs no such
   judgment: volumes either interpenetrate or they do not, and the depth is a
   number.

## The seating-depth law — inset is the max standoff over the seating face's boundary (RATIFIED 2026-08-01)

Source: §D. Let `F` be the seating face named by the port, `∂F` its boundary, `H`
the host surface, `n̂` the frame normal, and `g(p)` the signed distance from a
boundary point `p ∈ ∂F` to `H` along `−n̂` — positive when `p` stands off the host.

> **inset = max(0, max over `p ∈ ∂F` of `g(p)`)**

Push in until no boundary point stands off the host, and never pull out. The
boundary alone suffices wherever the host does not bulge through the interior of
`F`, which holds for every host in scope.

**Two well-formedness conditions, both found by probing the rule rather than by
writing it.** Without them it is silent rather than wrong.

- **W1 — the seating face must be a bounded patch.** A closed surface has `∂F = ∅`
  and `max` over an empty set is undefined. The language already refuses the mirror
  image on the host side (`checker.py:452`, "a closed shell (`∂ solid`) has no
  single chart"); the same fact holds for the mounted side and the `Closed` facet
  already carries it.
- **W2 — an overhanging face keeps the boundary points that hit.** If `F` overhangs
  `H`, the ray from some `p` misses and `g(p)` is undefined. Do not refuse — an
  overhanging plate on a post is legitimate. Take the max over boundary points
  whose ray hits, and fall back to origin-at-frame if none do.

The curvature matrix falls out of the definition rather than being its own rule.
Two rows deserve naming: **flat on concave is inset 0** (no placement of a flat
face inside a bore touches everywhere, so the rim buries and `W-OVERLAP` reports
the depth), and **convex on concave with matching radii is conforming** — `g ≡ 0`,
which the definition gives without knowing it is a special case.

**Scope is set by reproducibility, not by cost.** The inset becomes part of the
mounted part's transform and that transform rides the IR wire. An inset sampled
from a mesh is a function of tessellation, not of the source: two backends at
different resolutions would emit different wires from identical source. So the law
applies where the inset is ANALYTIC and falls back to origin-at-frame elsewhere —
the line `W-DECAL-DIST-CYL` already draws.

Two sub-questions stay open in the plan's §F and neither reopens the law: §F.9
(exactly which hosts are analytic — a property of the host primitive, not of the
chart) and §F.1 (whether declining to compute an inset owes the author a lint).

**Where the two tiers are written.** Tier 1 (`plane`, `cylinder`, `cone`,
`sphere`) is normative in `spec/aitna_operational_semantics.md` §5, "Seat
inset". **Tier 2 — a general `revolve` host, read from the profile's EXACT
pieces and solved by a fixed-count bisection — is normative in §5.4** (the
axial-plane gate, the descriptor, the window, the convex-monotone gate, the two
residual arms, `N = 64` with `K = 16` sub-brackets, the smallest-`t` rule and
the fallbacks). The WHY lives in the seating plan's §F.9 and in step 8's draft;
§5.4 owns the arithmetic, down to the order. The constants are IMPLEMENTED and
await formal ratification.

## A non-rectangular chart region is defined by its BOUNDARY, not by a `(u, v)` predicate (RATIFIED 2026-07-31)

Source: §A0.8. Every chart has a rectangular `(u, v)` domain today, which is why
`ChartedMark.kind` stops at `disc | quad`, why a mark cannot be sub-restricted, and
why a Voronoi partition was blocked.

A spherical chart's `u` wraps and is undefined at `v = ±90°`, where a `Δu` has zero
length. **Any region described as a `(u, v)` predicate inherits that**, so a cell
containing a pole, or straddling the seam, has a degenerate description even when
the region itself is perfectly well behaved.

> A non-rectangular chart region is defined by its closed boundary `Path` on the
> host surface.

Three things fall out. The singularity stops mattering, because a boundary is
intrinsic and a pole is an ordinary point on it. `∂F` comes for free, which is
exactly what the seating law reads. And the vocabulary unifies: `disc`, `quad`,
`ngon`, `polygon` and a Voronoi cell stop being five kinds and become one thing,
differing only in which curve their constructor produces.

## The chart metric tier — exact geodesics where closed-form, chart-space elsewhere with a lint (RATIFIED 2026-08-01)

Source: §A0.9. A region construction uses geodesic distance where geodesic distance
is closed-form, and chart-space distance elsewhere. The fallback emits a lint. The
language does NOT solve geodesics numerically.

| tier | charts | construction | diagnostic |
|---|---|---|---|
| developable | `planar`, `cylindrical`, `conical`, sweep / ribbon | unroll, then Euclidean — exact | none |
| spherical | `spherical` | great-circle distance; cells bounded by great-circle arcs — exact | none |
| general | general `revolve`, `loft`, swept tube | chart-space — approximate | `I-REGION-APPROX` |

**The sphere is not the hard case.** It is not developable, but its geodesics are
great circles, so distance is closed-form and a spherical Voronoi diagram is an
exact construction. The general surface of revolution is the hard case: Clairaut's
relation gives a conserved quantity, but the geodesic path is a generally
non-elementary integral.

**A general revolve is a real host but a rare one for this construction**, so it
degrades with an announcement rather than being refused — one lint, against a whole
class of shape being unavailable.

**Numeric geodesics are refused for determinism, not cost.** `ROADMAP.md:33-56`
puts the verification boundary at mesh baking: placement baking stays floats and
transforms and stays byte-exact portable. A region boundary and a seat inset are
placement-tier — they ride the wire as coordinates and transforms. An ODE solver
there makes the wire a function of solver tolerance rather than of the source, and
breaks it invisibly: identical source, two backends, two different wires. The
roadmap already flags `atan2`/`hypot`/`math.dist` as bit-exactness-UNPROVEN at the
curved tier; an iterative solve is far past that.

What makes the degradation acceptable is that **the tier is a static property of
the chart**, so the checker states it before anything runs. The author is never
silently approximate.

## `Chart.metric` is DERIVED — `Orthogonal ∧ ConstScale` — and developability is a third property (RATIFIED 2026-08-01)

Source: §A0.10. `Chart.metric` (`aitna/bpy/chart.py:71`) is not a primitive
property. Every consumer that reads it divides a real length by a scalar to get a
chart-space step: `gap:`/`offset:` layout (`evaluator.py:3075`), distributed marks
(`:3276`), a single relief (`:4036`), the IR footprint (`:5219`), and
`_relief_footprint`'s `0.5 * w / E_u`. That division is correct exactly when `E_u`
and `E_v` are CONSTANTS.

On the first fundamental form `ds² = E du² + 2F du dv + G dv²`:

| facet | condition | what fails without it |
|---|---|---|
| `Orthogonal` | `F ≡ 0` | `E_u` and `E_v` are not separable — a `u` step also moves you in `v` |
| `ConstScale` | `E`, `G` constant over the domain | separable, but not scalars |
| `Developable` | `K ≡ 0` | the patch does not unroll, so chart distance is not surface distance |

> `metric ≡ Orthogonal ∧ ConstScale`

Checked against every constructor in `chart.py`, this reproduces the stored flag
exactly, `revolve`'s `metric=straight` included. **`Developable` is absent from the
conjunction**, which is the landmine: the cone IS developable and is NOT
`ConstScale` (`E = r(t)²` varies), so the boolean answers False to a question it
was never asked. The sphere is `metric=False` too and has exact great-circle
geodesics.

**Naming.** `ConstScale`, not `Uniform` — `UNIFORM` (`types.py:50`) already means a
Group whose elements are all one type (`checker.py:5856`, "weld needs a UNIFORM
group"), and reusing it would break one-word-one-meaning. `PLANAR` is taken too.

**Why this is the static-analysis fix and not a rename.** `Orthogonal` and
`Developable` are pure functions of the constructor, so the four `E-CAP` gates move
from eval time to check time. And it retires `straight = (rmax - rmin) < 1e-6`
(`chart.py:892`) — an ε test on SAMPLED geometry deciding a categorical property —
in favour of reading the profile: a revolve is `ConstScale` iff its meridian is a
vertical segment, and `Developable` iff the meridian is straight at any slope.

Two cells are inferred rather than measured and are marked MEASURE in the plan: the
swept tube's `F` under a rotation-minimizing frame, and the loft's `F` behind its
"generally warped" reason line.

## The 2-D primitive vocabulary is the surface-anchor constructor (RATIFIED 2026-08-01)

Source: §A0.11. The way a primitive is declared in chart space is also how a
non-rectangular surface anchor is spelled. A circular port is `disc(r) on S`.

Measured 2026-08-01, `anchor port = <prim> on top`: `disc` and `quad` are **VALID
today**; `ngon`, `annulus`, `sector` and `polygon` are `E-CAP`. So half of it
already works, and `Anchor(T)` needs no new syntax — `disc(0.02) on top` types as
`T(SURFACE, ONESIDED, CHARTED)` and the anchor wraps what it names.

**The gate is on the producer and scoped to the wrong consumer.**
`checker.py:494`, in `_inf_charted_embed`, types the EXPRESSION `<prim> on <face>`,
so its vocabulary restriction fires whatever consumes the result — an `anchor`
declaration is refused with "charted marks take a `disc` or `quad` profile". That
restriction is justified by relief and decal, which need footprint tessellation and
UVs. **A port needs neither** — only the boundary curve, which each refused
primitive already implies. So the port consumer unblocks by MOVING the gate to the
consumers, before relief and decal do their own work.

Also measured: that function's docstring claim that the value "is NOT a free
operand (booleans/attach/transforms refuse it)" is stale. Both `anchor port =
disc(0.02) on top` and `attach post to:spot at:(0.5, 0.5)` are VALID with no
diagnostic. A stale scope comment is what let a mark restriction reach a port
unnoticed.

## A chart-space primitive is in WORLD UNITS; the `Ratio` form is refused (RATIFIED 2026-08-01)

Source: §A0.12. `disc(0.02) on top` is in world units, because the language already
has an explicit marker for a ratio and this is not it. `spec/GRAMMAR_SPEC.md:135`
fixes `%` as the glued ratio suffix (`20% = 0.2`), a stray `%` is a lexical error,
and the suffix sorts the literal as `Ratio`. "Unmarked means world units" therefore
reads a distinction the grammar already draws rather than inventing a convention —
an author who means a fraction has a way to say so, and did not use it.

**The `Ratio` form is refused rather than defined.** `disc(20%) on top` requires the
radius to be computed FROM `top`, and `top` is any chartable surface of arbitrary
shape. The nearest generalised referent is something like the longest chord in chart
space — unpredictable from the source, and on a general revolve not even a surface
length. The intent already has an exact spelling: `let pad_r: Distance = body_r *
0.2`. One `let` buys a referent that never surprises; a defined-but-unpredictable
`%` would cost silent geometry.

**Measured defect closed:** `disc(20%) on top` is VALID today with NO diagnostic and
silently means radius 0.2 world units — wider than the 0.10-radius face probed. The
kind is minted and enforced nowhere (`let x: Distance = 20%` is also VALID).

**Corpus measured: zero bare-`Ratio` size arguments, so the gate is E-tier.** The
three `%` hits (`aitna/eval/programs/control_pedestal.aitna`) are
`disc(column_radius * 78%)` and kin — and `kind_join('*', Distance, Ratio)` is
`Distance`, so the gate accepts them. `%` as a SCALE FACTOR against a named host
dimension is the endorsed computed-relative spelling; what is refused is a size
argument whose own kind is `Ratio`.

**What stays a `Ratio`:** `top @ (0.2..0.8, 0.2..0.8)` — chart coordinates. The
asymmetry is principled, not conventional: a chart's domain is normalized by
construction, so a fraction of it has an exact referent, while a primitive's size
has no host-relative referent until one is invented.

Per numeric-sort rule 1, gating a slot needs a spec citation fixing its kind —
**this decision is that citation**, so it lands in the spec before the gate. It does
NOT settle numeric-sorts Part 4 generally; prim size args elsewhere (`cyl(0.10,
0.04)`) keep taking a bare `num`.

## The site override is spelled `by:`, in both grammatical categories (RATIFIED 2026-08-01)

Source: `agent-plans/2026-07-31-seating-and-frame-consumers.md` §C, §F.2. Mounting
one part two ways needs the call site to name which declared port seats:

```
part studs = place(seats, by: rim) of { stud() }
```

`by:` is statement grammar (`spec/GRAMMAR_SPEC.md:898`), parsed by `parse_attach`
and `parse_joint`. Using it as a named argument on a combinator call puts one
spelling in two categories, which is what made this a question.

**Measured, and it settles it: `at` and `facing` are ALREADY dual-category.**
Checking `vocab.COMBINATOR_PARAMS`/`PIPE_OP_PARAMS` against the statement clause
words returns both — `attach post to:spot at:(0.5, 0.5)` and `grid(… at:(u,v))`
both ship today. So `by:` is the third instance of an existing pattern, not a new
kind of thing.

**A second word was refused.** With `seat:`, an author would declare `anchor foot`
and then write `by:foot` in a statement and `seat:foot` in a combinator — one
meaning, two words. That is a worse cost than the dual category, and position
disambiguates anyway: inside the parentheses it is an argument, after the statement
it is a clause.

## A single-frame consumer does NOT lift over a `FrameSet`; the stamping family registers the relation (RATIFIED 2026-08-01)

Source: §B, §F.5. **The explicit distribution syntax already exists and it is
`place`.** Measured 2026-08-01: `place(seats) of { cyl(0.005, 0.02) }` is VALID
with no diagnostic, and `_call_place` → `_stamp(frames, closure)` poses one copy
per frame. `map` is deliberately not that — `_map_over` binds "the VALUE (not an
index or a frame — the distinction from `_stamp`)". `map` is a value functor,
`place` is a poser, which `agent-plans/2026-07-11-collections-and-zip.md` D6
already keeps distinct by input contract.

So `map(<FrameSet>)` refusing is CORRECT. What is a defect is the STAGE:
`map(seats) of { f: Frame -> … }` type-checks clean and dies at eval, and `attach
stud to:seats` does the same. Both refusals move to the checker — correctness, not
a design choice.

**Automatic lifting was refused because `joint` shares the `to:` grammar.** Lifting
it would make the DOF count a function of a set's cardinality, so adding one seat
to a layout would silently change a shape's parameter surface — against the
language's guarantee that DOF come only from explicit `param`s (§3.8, §12).

**The real gap was the relation edge, not the lifting.** `place` poses N copies and
registers no `attach_parent` edge, so `I-LOOSE` fires on correctly seated geometry.
`AUTHORING_ISSUES.md` AF-2 measured the cost on a real asset: an author rewrote a
bolt bank from `grid … on` to a hand-centred bank plus an explicit `attach` purely
to satisfy the linter, and "the exported geometry is byte-identical". When the fix
for a lint is bookkeeping rather than geometry, the lint measures the wrong thing.
So the stamping family registers its edge. This closes AF-2, needs no grammar, and
cannot touch the DOF surface because `place` mints no joints.

## The seating law's analytic hosts — quadrics, plus a monotone `revolve` by fixed-iteration bisection (RATIFIED 2026-08-01)

Source: §D, §F.9. The seating depth `g(p)` is a RAY CAST along one fixed direction,
so it needs neither `Orthogonal` nor `ConstScale` — it needs the host surface to be
analytically intersectable. That is a property of the HOST PRIMITIVE, not of the
chart, which is why `Chart.metric` was the wrong flag to reach for.

**Tier 1 — quadrics, exact.** `plane` (a `cube`/`box`/`prism` face), `cylinder`,
`cone`, `sphere`. A closed-form quadratic root, and the host constructor is
syntactically visible. This is exactly the list §D.3 already writes formulas for.

**Tier 2 — a general `revolve` with a MONOTONE profile, by a 1-D root find.** The
metric-tier decision refused a numeric geodesic, and that answer does not transfer:

> It refused an ODE because the result becomes a function of SOLVER TOLERANCE
> rather than of the source. A bisection with a spec-fixed iteration count and a
> spec-fixed arithmetic order has no tolerance parameter. It is a pure
> deterministic function of the source — approximate, but reproducibly so, with a
> statable error bound.

An adaptive integrator chooses its own step count from the data; a fixed-iteration
bisection does not. **So the bracket, the iteration count and the arithmetic order
are NORMATIVE** — two backends must agree bit-for-bit, and a backend that
"improves" the solve diverges the wire. Monotonicity is what guarantees the bracket
holds exactly one root; a non-monotone profile falls back to origin-at-frame.

**The torus was NOT taken.** A `revolve` of a closed meridian is a quartic whose
closed form suffers catastrophic cancellation near tangency — precisely the grazing
case a seating inset hits. "Closed form" would stop implying "stable". A torus is
reached through tier 2 where its profile is monotone over the span, and falls back
otherwise.

## `map … on S` is refused — `map` has no chart layout (RATIFIED 2026-08-01)

Source: the seating plan's build step 2, corrected in a pre-implementation review.
The first draft extended `_distributed_mark_type` to `map`, so `map(4) on S of
{disc}` would TYPE as a distributed mark. The evaluator can never honor that type:
`_stamp_or_frames` gates the mark path on the four layout heads, `_frames_for`
routes only those four through `_chart_frames`, and `map`'s own arm mints N
identity frames at the origin and never reads `on`. The draft would have created a
new check/eval divergence — the class of defect build step 6 removes.

The refusal follows from what `map` IS. `map` is the per-instance VALUE tier
(collections D6): it binds a value, not a chart coordinate, so it has no chart
layout to define. `place` over a `FrameSet` is the idiomatic array author. So
`map … on S` is `E-ARG` for solid bodies and profiles alike — both are silently
host-ignored today — with the steer naming `grid/linear/ring/radial`. The corpus
carries zero `map … on` calls, so the gate is neutral by measurement.

The same review found `sem.rs` carries none of `_distributed_mark_type`'s
diagnostics — a parity gap invisible to `sem_parity.rs` because the corpus is
clean of the negative forms. The port lands with the gate, not later.

## A region port is `AnchorNode.kind="region"` with payload fields on the SAME record; the `Anchor(T)` parameter is inferred (RATIFIED 2026-08-01)

Source: seating plan §F.0 item 3, resolved from the three wire shapes the plan
lists. The wire form of a Surface-valued anchor is shape (a): `AnchorNode.kind =
"region"` plus nullable payload fields on the same `AnchorNode` record
(`region_form` — "subsurf" now, "disc"/"quad" reserved for §A0.7's chart-region
forms; `region_host`; `region_u0..region_v1` in root chart coordinates). Shapes
(b) — a top-level `regions` list — and (c) — a side table keyed by anchor id —
were rejected.

WHY (Alex): `AnchorNode.kind` is the long-term shape, and we design for
long-term clarity. §A0.5 types the container as ONE thing parameterised by its
payload (`Anchor(T)`), so the wire mirrors the type structure. Shapes (b) and
(c) buy a smaller golden diff today at the cost of a wire that misrepresents
the type structure permanently: a reader of (c) must join two tables to know
what an anchor is.

The subsumption row rides the same record: `origin/axis/up/right` hold the
region's CENTRE frame (chart sample at the window midpoint, axis = outward
normal), so every existing frame consumer reads a region anchor unchanged, and
a pre-2.2 decoder sees exactly that frame. Normative detail:
`spec/aitna_asset_ir.md` (wire 2.2).

**§F.0 item 4 closes with it: the `Anchor(T)` parameter is INFERRED from the
selector, never written.** The author's selector already names the kind —
`point(…)`, `axis(…)`, a frame projection (`… @ center`), or a Surface-valued
selector — so a written type parameter would repeat what the source says.

## A joint `to:` target must be frame-like; a region port is refused, never defaulted (RATIFIED 2026-08-01)

Source: seating plan §F.0's subsumption row and §F.8's implicit-territory
argument, closing the question the row leaves open.

A region determines its centre frame but NOT a motion axis. The counterexample
that closes it: a hinge's natural pivot is an edge of `∂F`, and a rectangular
region has two natural hinge lines plus a normal — the region cannot choose,
and the plausible default differs per joint kind (`spin` suggests the centroid
normal; a hinge suggests an edge). Any default is a silent assumption about
author intent.

§F.8 rejected implicit territories, and the seating slice reused the argument
for extent ("nothing acquires extent implicitly"). A pivot acquired implicitly
from an extent is the same failure in the other direction. Subsumption (§F.0)
serves consumers that ask "where is the face?" — mate/seat, where the centre
frame is the right datum. A joint asks "where is the motion axis?", which the
face does not answer. The subsumption row does NOT extend to joints.

Composition already covers every intent with no new syntax: in-shape,
`anchor pad = wall @ (0.2..0.4, 0.3..0.7)` then `anchor hub = pad @ center`
then `joint swing = spin rotor to:hub -> a: angle in 0..tau rest: 0`;
cross-instance, `joint spin_r = spin rotor to:(w.pad @ center) -> …` over
`part w = widget() |> move((0,0,0.2))`. One selector yields as many ports as
the author has intents: the region carries extent (inset, a future `∂F`
consumer), `@ center` / `@ (u, v)` mints the pivot frame EXPLICITLY.

A region `to:` target is now refused, both front ends, byte-identical steer:
"a region port is a face — a joint needs a pivot frame; project it:
`to:(<port> @ center)` (or `@ (u, v)`)" — `E-SORT`, at `check_joint`
(`checker.py`) / `check_joint_dof` (`sem.rs`) for a literal
`to:<region-anchor-name>`, which the checker sees statically; a runtime
backstop (`eval_joints`/`_eval_direct_joints` in `evaluator.py`,
`eval_joint_target` in `compile.rs`) catches the computed/cross-instance case
(`to:w.pad`) the checker cannot see. `travel` is untouched — it already
refuses a Surface target with its own (correct) "needs a Path" message, and
the region steer would misdirect a travel author toward a frame instead of a
rail. Before this change the reference silently defaulted an unseen region
target to pivot (0,0,0)/axis +Z (measured); nothing consumed it, so the fix
carries no golden diff.

## A part's seating relation seats it — `attach`, `joint … by:` and a bare `joint … to:<Frame>` all mount identically (RATIFIED 2026-08-01)

**Decision.** A part's SEATING RELATION seats it. `attach … to:<Frame>`,
`joint … by:<port>` and — this is the change — a bare `joint … to:<Frame>` all
mount through the identical Seat construction (`spec/aitna_operational_semantics.md`,
§ "Seat construction"): bare takes the orient-out row `M = mat(T)`, `by:` takes
the mate row. `attach ⊆ joint` now holds on every rung. The keyword says how many
degrees of freedom survive, and nothing else. A joint then frees its DOF about
pivot = the target frame's origin, axis = its normal — the same `(pivot, axis)`
the pre-flip reading gave, so a part authored at its own origin articulates
exactly as before, once it is placed.

Four targets stay PIVOT GEOMETRY and never seat: a STACKED joint (`on <joint>`),
an Axis or Path target, `travel`, and a target derived from the subject itself.
The carve-out table in the spec owns the reasons.

**Why, argument 1 — the keyword ladder.** The difference between `attach` and
`joint` should be purely about the DOF. Syntax and behavior are otherwise as close
to identical as is reasonable, so an author converts an attachment into a simple
animated joint on a keyword change alone. Before this decision that held only on
the `by:` rung: a bare `to:<Frame>` silently changed PLACEMENT under the same
keyword change. One rung of a ladder that behaves differently from the others is
the defect, not the feature.

**Why, argument 2 — parts-library click-together.** A library asset must mount
consistently, because the same asset makes sense as a static mount in one consumer
and as a joint in another. The asset cannot know which, so its mounting behavior
must not depend on which relation the consumer reaches for.

**What the old behavior had going for it: no argument.** The old reading — "a
joint pivots in place; the part is authored at its rest pose" — was spec text with
NO DECISIONS entry behind it. It described implemented behavior. The ladder is the
argued principle, so it wins.

**Measured trigger.** Eval round r44: a cold author wrote
`spin X to:(top @ center)` expecting it to mount `X`, and got silently buried
geometry — the failure class the seating plan hunts. The corpus was migrated ahead
of the flip (`f32ae7a` for 15 sites; 2 more found by the flip itself), so the law
lands with zero geometry movement anywhere in the corpus.

**Consequences.** A seating joint takes the same host edge in the parenting graph
an `attach` would, so its seat rides the host's final placement, and it emits an
`attach`-kind assembly edge. A part carries exactly one seat: a second seating
relation on one part is refused (`E-RESEAT` / `W-REL-OVERRIDE` statically where the
checker can see it, a loud `EVAL_SKIPS` row at lowering where only the evaluated
sort decides). The dispatch reads the EVALUATED target's sort, so it is denotational
— the checker cannot decide it and does not try.

## The language denotes the EXACT curve — sampling is a realizer act (2026-08-01)

**Ratified (Alex).** A Path value means its exact pieces — line, arc, cubic,
with coefficients. The sampled polyline is a realizer product, made at a
resolution the backend chooses through compilation options. No sample count is
semantics: not in values, charts, extents, placement, validity, or the wire.

**Why.** The intent has always been multiple backends — mesh today, direct SDF
eventually — and style agnosticism (not just low-poly). Both require the exact
curve as the denotation: an SDF backend has no tessellation to agree with, and
a style knob (resolution, tessellation options) must be free to turn without
moving geometry, placement, or wire bytes. Today `circle` MEANS a 49-point
ring wherever the value layer looks (`@ t`, chart extents, `spread` spacing,
`JointNode.path` on the wire) — so a resolution knob would be a semantics knob.

**What this accepts.** One corpus-wide golden review when extents move to
closed forms (today's `E_v` is an inscribed-polygon perimeter; a 48-segment
circle's is 0.0714 % short of 2πr — `sin(π/48)/(π/48)`, measured 2026-08-02,
correcting the 0.14 % first written here). A wire-format change for travel paths and mount bases. And
the §F.9 pattern for the two spots with no closed form (cubic arc length, the
turn integral): fixed-NODE quadrature with normative constants — deterministic
and source-pure. Since 2026-12-31 the arc length also splits a panel until its error is below a bound ("`length(path)`").

**Survey, phases and open riders:**
[agent-plans/2026-08-01-resolution-invariant-denotation.md](../agent-plans/2026-08-01-resolution-invariant-denotation.md)
(the measured consumer inventory; the riders — regold staging, the wire form
for paths — stay open there until their phases).

## D3's exact-curve arithmetic, and the line between an EXTENT and a SAMPLER (2026-08-02)

**Pointer.** The arithmetic itself is normative in
`spec/aitna_operational_semantics.md` §3.7.1, "Exact curve arithmetic": the four
piece parameterisations, the three closed forms with their degenerate branches,
the Gauss-Legendre constants and count, the safeguarded-Newton law, the
similarity rule and the two refusals. This entry owns only what the spec does
not: WHY the phase stopped where it did.

**The line.** A chart EXTENT moved to the exact curve; a chart's INTERIOR
SAMPLER did not. An extent is denotation — it is what a metric coordinate
divides by, what `spread` spaces along, what `contains` bounds — and it must not
read a sample count. A sampler places a mounted part, and a part must sit on the
geometry the realizer actually built, which is still tessellated at the D2
constants. Moving the sampler first would float every mounted part off the
surface by the sagitta, in the name of exactness.

So the denotation is exact and resolution-free NOW, and the evaluation
approximates it with an error that goes to zero as D5's resolution parameter
rises. The reverse ordering — an exact sampler over a sampled extent — has no
convergence story: the two would never meet. Carried in `TECH_DEBT.md` with D5
as its exit.

**Why the quadrature constants are DERIVED, not transcribed.** The 5-node
Gauss-Legendre rule is written as closed forms over integer literals and `sqrt`
(`sqrt(5 − 2·sqrt(10/7))/3`, `(322 + 13·sqrt(70))/900`, …) in both front ends.
IEEE-754 `sqrt` is correctly rounded, so the two compute bit-identical values
from the same expressions. A pasted 17-digit table cannot make that guarantee,
and a one-digit transcription slip in a table is invisible in review and fatal
to a bit-for-bit port. Prefer this form for any future numerical constant that
has one.

**Survey and phases:**
[agent-plans/2026-08-01-resolution-invariant-denotation.md](../agent-plans/2026-08-01-resolution-invariant-denotation.md)
(riders 2 and 6 answered here; 1, 3, 4, 5 stay open there).

## The wire carries pieces only; the canonical sampler is spec text (2026-08-02)

**Ratified (Alex), closing the resolution plan's §E.3.** A curve on the wire
is its exact piece list — never a sampled polyline, and never a declared
sample count beside the pieces. The canonical sampling recipe lives in the
normative spec (an extension of opsem §3.7.1), not on the wire: the
denotation stays exact, and backends that want one consistent polyline have
a published target to hit.

**Why.** A declared count on the wire is the evicted constant reborn with
false authority: readers treat wire numbers as normative, so a realizer
style change would move wire bytes again — the exact coupling the
exact-curve decision removed. A spec-published sampler gives dumb readers
bit-determinism without putting a resolution number in the format's most
permanent layer. `JointNode.path`'s 49 baked circle points are the recorded
warning for how sample-carrying starts.

## D4's wire form: baked WORLD pieces, and a MAJOR bump to 3.0 (2026-08-02)

**Pointer.** The canonical sampling law and the bake rule are normative in
`spec/aitna_operational_semantics.md` §3.7.1; the field itself is documented in
`spec/aitna_asset_ir.md`. This entry owns the two calls the spec does not argue.

**The wire carries WORLD pieces, not local pieces plus a matrix.** Pieces are
LOCAL in the value layer, and D2 kept them that way on purpose. The wire is not
the value layer: `pivot`, `axis` and every part transform on it are already
world-space, and a reader that had to compose a matrix to place a rail would be
the only consumer doing so. So the emitter bakes. A circle under an uneven scale is
an ellipse, and an `Arc` holds it in the conjugate semi-diameter form: its `u` and `v`
are then not orthonormal (wire 9.0, AF-306). Before 9.0 the emitter wrote the sampled
polyline as one `Line` per span, and a follower turned in steps on it.

**MAJOR to 3.0, not a minor with a new field.** The additive-shaped route —
leave `path` in place, add `path_pieces`, bump the minor — was rejected on what a
same-major reader DOES with the result. Removing `path` under a minor leaves a
v2.2 reader with `_get(j, "path") or []`, which `sample_polyline` answers with
`None`, which `joint_local` turns into the IDENTITY: the part sits at the shape
origin instead of on its rail, silently, with no diagnostic. That is precisely
the "must reject, not mis-render" case the v2 record set as the standard. Keeping
BOTH fields was rejected for a different reason: the sampled polyline is the
thing this thread exists to evict, and a wire that still carries it hands every
reader a reason not to migrate. The major gate makes the break a refusal.

**What the bump costs, measured.** 103 wire goldens changed; 98 by the version
line alone, 5 by the version line plus the path field. Zero other structural or
numeric change. `rigmath_golden.json` did not move. The canonical sampling of
every emitted piece list is BIT-EQUAL to the polyline wire 2.2 carried, so the
realized geometry is identical, not merely close.

**Survey and phases:**
[agent-plans/2026-08-01-resolution-invariant-denotation.md](../agent-plans/2026-08-01-resolution-invariant-denotation.md)
(D4 done; D5 and D6 stay open there).

## D5's knob: `--quality`/`--tess-scale`, realizer-only by construction (2026-08-02)

**Pointer.** The profile design, the CLI surface, the byte-identity proof and
the invariance proof (IR fixed, mesh vertex counts moving) are in the plan,
phase D5. This entry owns the one call the plan states but does not argue: WHY
the profile stops at `realize.py`'s boundary instead of reaching `chart.py`.

**Ratified (by construction of D1–D4).** A resolution profile is sound
EXACTLY when nothing denotation-coupled can read it — that was the whole
argument for building the exact-curve pieces (D2), the exact extents (D3) and
the pieces-only wire (D4) BEFORE this phase, rather than bolting a resolution
parameter onto the sampled-polyline world directly. D5 collects on that: the
profile lives as one module-global in `realize.py`
(`Quality`/`set_quality`/`_QUALITY`), and every consumer that reads it —
`_cyl_seg`/`_sph_seg`/`_mesh_pts` — is realizer code with no path back to a
value, a chart, the checker, or the wire. `evaluator.py::_faces_count`/
`_edges_count` are the one place the boundary needed active defence, not just
absence: they realize a solid to size a `Group`, which makes them a
denotation read routed through the realizer. `realize.canonical_quality()`
pins them to "standard" for the call's duration.

**Why three profiles plus a multiplier, not just a multiplier.** A bare
`--tess-scale 1.7` answers "how much," never "for what" — a preview render and
a hero shot want different points on the curve, not just different distances
along it, and naming the two endpoints the way `preview`/`fine` do is what a
render pipeline actually calls for. The multiplier stays as the escape hatch
for the case a named profile does not cover, layered on top rather than
replacing the named set.

**Survey and phases:**
[agent-plans/2026-08-01-resolution-invariant-denotation.md](../agent-plans/2026-08-01-resolution-invariant-denotation.md)
(D5 DONE-with-residue: the chart interior sampler stays fixed, narrowed in
`TECH_DEBT.md` rather than closed; D6 DONE; riders 1, 4, 5 stay open).

**Renamed 2026-12-31 (RULED by Alex).** The names are `low`, `standard` and `high`, the same words as `aitna export glb --geometry-detail`.
They were `preview`, `standard` and `fine`. The text above has the old names.

## Tier-2 smooth-piece roots: exact isolation replaces the fixed `K = 16` split (2026-08-02)

**Decision.** The seat inset's tier 2 (opsem §5.4) finds the roots of a smooth
candidate's residual by EXACT root isolation, not by a fixed count of equal
sub-brackets. A positive multiple of the residual is a polynomial (degree ≤ 6);
its derivative chain isolates every sign-change root, and the value bisection
(`N = 64`, unchanged) runs on the raw residual inside each isolated bracket.
The polynomial decides the topology; the raw residual decides the value.
`SEAT_BRACKET_SPLITS` is deleted from both front ends.

**Why.** `K = 16` was scheduled for ratification and failed the adversarial
probe first (RESEARCH.md, "NO fixed sub-bracket count survives a steep
meridian"). The root pair's separation shrinks without bound as a smooth
meridian steepens, so every fixed `K` silently loses real hits on legal,
gate-passing seats — measured at 2.8% of random gate-passing Cubic seats, worst
case the whole inset (84% of the host radius). A constant whose safety depends
on a separation the INPUT controls cannot be ratified at any value. The
derivative chain is complete at every steepness, costs the same (parity at
~5.9 ms/inset, prototype-measured), keeps every count a pure function of the
source, and reproduced every pinned tier-2 float bit-for-bit — where `K = 16`
was right, the replacement converges on the identical float, so the goldens
keep their bytes.

**What stays.** `N = 64` and its no-early-exit, no-epsilon doctrine; the gate;
the window; the arms; the `Line` closed forms; the selection and tie rules.
The `Arc` path adds a `u = tan(θ/2)` substitution with a branch split at odd
multiples of `π` — spelled normatively in §5.4.

## §F.1 closed: the depth law declines WITH an `I-SEAT-APPROX` advisory (RATIFIED 2026-08-02)

**Decision.** When the depth law declines to compute an inset for an attach
that names a seating face, the seat still falls back to origin-at-frame (§E,
unchanged) — and the build now emits an `I-SEAT-APPROX` advisory naming the
CAUSE. The advisory is Blender-lint tier (`B-*`), like `I-LOOSE`/`W-ZFIGHT`:
geometry stays valid whichever way it goes. A bare frame attach with no face
port takes no inset and no lint — the law was never asked for depth there.

*Amended 2026-08-13:* the clause "no Rust port, no gate" was true of the whole
`B-*` ladder when this was ratified, and is no longer. `TODO.md` item 3 ports
the ladder so a static IDE can review without Blender, and `I-SEAT-APPROX` went
with `W-ZFIGHT` in that port (`rust/aitna-core/src/review.rs`, graded by
`grammar_freeze/geo_review_equiv.py`). Nothing about the DECISION changes —
degrade with a lint, not silently — only where the lint is computed.

**Why now.** §A0.9 set the precedent (degrade-with-a-lint over silent
degradation), and §D was the odd one out: it degraded silently, leaving
`W-OVERLAP` to fire on the SYMPTOM with no way to say "this host has no
analytic inset". The lint became shippable when the declined set became small
and nameable — tier 2 (step 8), then exact root isolation, then the Cauchy Arc
rule each shrank it. Every remaining decline is one actionable sentence:

1. the host kind has no analytic inset yet (swept tube, mesh-derived solid);
2. the profile is off the `+x` axial half-plane, or crosses the axis;
3. the seat window fails the convex-monotone gate;
4. the port face is not flat;
5. W2 — every corner of the seating face overhangs the host.

**Scope shrinks over time, by design.** Each new analytic inset branch
converts a fire into a computed depth — the swept-tube descriptor is the
first known one (TODO). The lint's fire set is exactly the law's declined
set, so narrowing one narrows the other for free.

## The pre-freeze fallback is removed — one grammar judges every file (RATIFIED 2026-08-02)

**Decision.** `aitna/parse_any.py` — the migration shim that tried the
post-freeze parser and fell back to pre-freeze — is DELETED. Every caller
parses with `aitna.parser_postfreeze` alone and catches its error classes.
The pre-freeze `aitna/parser.py`/`aitna/lexer.py` stay in-tree only as the
standalone legacy modules the migration tool (`grammar_freeze/
emit_postfreeze.py`) reads old sources with; nothing on a production path
imports them.

**Why.** The shim accepted the UNION of the two dialects, decided per file —
which produced non-local behavior no parser had: adding one post-freeze-only
statement to a file that secretly parsed as pre-freeze flipped the whole file
to an error (RESEARCH, "The 'cross-statement parse corruption' was the
pre-freeze fallback"). One legacy-spelled line also silently changed which
grammar judged every other line. The shim sat outside the conformance
perimeter — `oracle.py` and `same_source_equiv` compare parsers, not the
router — so the union language was never measured. Its own docstring
scheduled this deletion for migration stage 4; the corpus went fully
post-freeze at the S4 flip (2026-07-28). Alex ratified the removal
2026-08-02.

**Consequence for authors.** A legacy spelling now fails LOUDLY everywhere
with the post-freeze diagnosis (the juxtaposition steer names the fix). The
two IDE smoke fixtures were the only in-repo sources still on the fallback;
both are converted. The archived r44 eval submissions stay as-is — they are
preserved E-PARSE failure artifacts.

## Vector arithmetic: the documented table is the language; the accidental arms are refused (2026-08-02)

**Decision.** The value layer defines exactly four vector-arithmetic forms:
`Vec + Vec` and `Vec − Vec` (component-wise), `Scalar × Vec` / `Vec × Scalar`
(scaling), and `Vec ÷ Scalar` (scaling). The checker types them `Vec`
(`_inf_Bin` gains a Vec arm; today it under-types them Scalar). The other
four shapes the runtime accidentally computed — `Vec × Vec`, `Vec ÷ Vec`,
`Vec ± Scalar`, `Scalar ÷ Vec` — are REFUSED with `E-SORT`, and the
evaluator's generic broadcaster (`_num_or_vec`) narrows to match, so the
checker and the runtime state the same law.

**Why.** The runtime's broadcaster was op-blind, so it silently computed a
component-wise `Vec × Vec` (a Hadamard product), `Vec + Scalar` (a
coordinate shift), and their kin. None of these is documented; the spec and
cheatsheet name only the four forms above. A measured census (every corpus
file — 293 — evaluated at default params, every arithmetic Bin producing a
tuple counted) found ZERO vector arithmetic of ANY shape executing, so
refusing the accidental arms breaks nothing. Blessing them instead would
give `*` two meanings on the same sorts (scale and Hadamard) — the failure
mode the writing standard names, in the operator grammar. If a
component-wise product is ever wanted, it should arrive as a NAMED op with
its own entry, not as a pun on `*`.

**Ruled in Alex's absence** on the zero-usage measurement; revisable — the
refusal is loud, so any author who wants an accidental arm will surface
immediately with a clear E-SORT in hand.

## A prefix minus is a multiplication by -1, and it touches its operand (RULED 2026-12-30)

The rule holds for each sort that has the multiplication, and not for vectors alone, so an author learns it once.
The sign always touches its operand.

- **One law.** `-x` is `x * -1` on each sort that `*` scales by a number: the numeric sorts, `Vec`, `Range`
  and `Texture`. Both kernels lower it to the multiplication, so no sort has a second rule. Another sort is
  `E-SORT` in the checker. Before this, `-v` and `-cube(1)` passed the checker and stopped the export.
- **This changes ruling R5 of the texture sort** for one point: `-t` was `E-SORT`, with `-1 * t` as the repair.
- **It adds no arm to the table of vector arithmetic** (the entry above): `Vec × Scalar` is in it.
- **The operand is glued.** The parser refuses `- x`. An infix minus takes each spacing. A space never
  selects one of two meanings: with a left operand the sign is infix, and with none it is prefix.
- **Measured.** The repo has 1,275 `.aitna` files with 10,797 prefix minuses, and none has a space. So no
  program moves.

## One number is no vector, a `ring` has a radius and a `mirror` has a plane (RULED 2026-12-30)

A call that builds something other than what it says, with no message, is an error with its repair.

- **One number is no vector.** `move(1)` moved by `(1, 1, 1)`, and `frame(normal: 1)` had the diagonal as its
  direction. `vocab.VECTOR_ARGS` lists each vector of a built-in head, and one number there is `E-SORT` in both
  checkers. In both builds `_v3` and `Val::v3` refuse a number, so no argument can bring the rule back in silence.
- **One number stays legal where it is a uniform size or step:** `scale(2)`, `cube(1)`, the `gap:` of a `grid`,
  and each length or coordinate of a layout on a face or along a path.
- **`ring` needs `radius:`** (`E-ARG`). Without it each copy was in one place. A `radial` with no radius is legal:
  its copies turn about the axis.
- **`mirror` needs its plane** (`E-ARG`). `mirror()` and `mirror(1)` reflected in `x`, a plane that nobody gave.
- **Measured.** No program of the repo uses one of the three, so no program moves.

## The lean build tier is retired — one crate, one build, serde required (RATIFIED 2026-08-02)

**Decision.** `aitna-core`'s `serde` feature is deleted; `serde`/`serde_json`
are required dependencies; every module and test gate on the feature is
stripped. `cargo build -p aitna-core` builds the whole crate.

**Why.** The lean tier existed to prove a layering claim — the
lexer/parser/checker front end stands alone — for a hypothetical
checker-only consumer. Two things ended it. First, wire 3.0 dissolved the
layer ON PURPOSE: the pose core reads exact curve pieces
(`Joint::path_pieces`), because resolution-invariant posing needs the exact
curve — so the lean build stopped compiling, and no gate noticed
(TECH_DEBT, retired entry; `cargo test` unified the feature in through the
self dev-dependency). Second, the strategy has exactly one wasm consumer:
the client-side IDE, which must FULLY REALIZE a model in the browser — no
server Blender, which cannot ship through the browser in any case — so it
needs the whole tier plus the future mesh kernel (DEFERRED,
"Geometry-kernel direction for mesh unwrap"). A build tier whose one
measured property is false and whose one intended consumer needs the
opposite serves nobody; keeping it would mean feature-forking `rigmath`'s
semantics and its golden contract.

**What guards the lesson.** The feature-gated test files carried
`#![cfg(feature = "serde")]`; with the feature deleted those would have
SILENTLY skipped — the same suite-vanishes failure mode as the `test_ir`
regression — so the gates were stripped from the tests in the same motion,
and the suite total (690) is the number to notice shrinking. If a genuine
checker-only embed ever appears, reintroduce a tier from measurement of that
consumer, not speculatively.

### Realizer port: five Part-7 rulings ratified; the entry spike is the remaining gate

Ratified by Alex, 2026-08-03, on the open questions of
[agent-plans/2026-08-03-realizer-port.md](agent-plans/2026-08-03-realizer-port.md)
Part 7. The plan file holds the full evidence; this entry holds the rulings.

- **Q-b — bevel and solidify come from first principles**, written against
  `realize.py`'s observable behavior and `test_geo`'s invariants — never
  ported from Blender source (GPL). One condition: the spike's sizing pass
  (Part 5, output 4) must not come back "huge"; if it does, the ruling
  reopens.
- **Q-c — the SDF trio** — SUPERSEDED 2026-12-29 (the last entry of this file): no grid holds a
  distance, and `fast-surface-nets` is gone. The old ruling: (`weld fillet:`, `smoothmin`, closed-solid
  `offset`) runs on **our own SDF grid + `fast-surface-nets`**
  (MIT OR Apache-2.0), not Manifold `LevelSet`, mirroring the reference's
  own Geometry-Nodes SDF pipelines.
- **Q-d — the ε mesh differential commits METRIC-VECTOR goldens** (volume,
  AABB, genus/component count, sampled nearest-surface distances), not baked
  meshes — the `ir_equiv_baseline.json` shape. CI and contributors need no
  Blender to run the gate.
- **Q-e — both front ends vendor the Rust `libm` crate's transcendental
  algorithms** for the few functions the geometry uses. CPython's `math`
  delegates to the platform libm, so it cannot be the normative side. The
  switch takes one deliberate regold of trig-dependent goldens, gated by a
  byte-exact probe, and lands BEFORE any kernel work.
- **Q-f — the wasm bundle budget is ≤ 1 MB brotli, SOFT.** The IDE is a
  substantial browser application; the realizer bundle can lazy-load after
  the interface is functional, because a user does not usually render a
  model at load time. An overshoot is a finding to review, not a rejection.

**Q-a stays open by design**: `manifold-rust`'s bit-parity claim is settled
by the spike's measurement (Part 5, output 1 — C++ v3.5.0 built once,
triangle-for-triangle comparison), not by argument. The FFI binding
(`manifold-csg`) is the documented fallback; if the fallback is taken, the
ε-gate runs against both builds.

### The realizer kernel is `manifold-rust`, adopted on measurement — with a quantize-and-force integration contract

Settled 2026-08-03 by the entry spike (record:
[agent-plans/2026-08-03-realizer-port.md](agent-plans/2026-08-03-realizer-port.md)
Part 5a; rerunnable via the spike crate's `repro.sh`). This closes Q-a of
the plan and completes the 2026-07-22 "Geometry backend" decision's one open
gate. The measurement: 25 scenarios against upstream C++ v3.5.2, built
locally — bit-identical output on 21/25 and geometrically identical on
25/25, native↔wasm hash-identical on all 25, all coplanar classes correct,
no panics on any malformed input.

**The integration contract (each item is a MUST for the aitna-core port):**

- Quantize every input coordinate to f32 before the kernel, deliberately —
  the crate downcasts on import regardless. This is the same precision
  regime as Blender, so the ε-gate reasoning is unchanged.
- Force evaluation per boolean operation. The C++ kernel is lazy and
  re-associates; the Rust port is eager. Parity holds in the forced regime.
- Do not use `is_empty()` as an emptiness test (coplanar `∩` yields a
  non-empty zero-volume shell); test `volume()`.
- Do not use `volume()` to detect inversion — it returns `.abs()`.
- Reject self-intersecting and zero-thickness inputs BEFORE the kernel;
  it accepts both with `NoError` and a wrong or empty answer.
- Do not use `batch_boolean` for n-ary unions — it is a left fold and
  measured 3.5× slower than sequential subtraction on disjoint operands.
- Vendor or CI-fetch the `elalish/manifold` submodule so the crate's 15
  C++-reference tests run; the crates.io tarball excludes their fixtures.

**Size and speed close Q-f in practice:** ~78 KB brotli (booleans+hull,
opt-level=z) to ~147 KB (kitchen sink, opt-level=3, before wasm-opt) —
~7× under the 1 MB soft budget; wasm runs at ≈ native speed.

**Bevel confirms Q-b's ruling** — spike sized bucket 2 at ≈3–4 weeks
equivalent (MEDIUM, not huge) via the cutter-CSG route, in which corner
miters and termination fall out of the exact boolean. The SDF route is
rejected FOR BEVEL specifically (voxel count at corpus radii; destroys the
flat faces `faces normal:` selection needs).

**Upgraded to 0.10.0 on 2026-12-28.** 0.9.2 folded each face that had two or more
holes (RESEARCH, "`manifold-rust` before 0.10.0 folds a face that has two or more
holes"). 0.10.0 is the first release with the fix, so it is the smallest step.

**Residual risk, carried knowingly:** one-author crate (adopted at 0.9.2), 340
downloads; upstream `test_cpp_perturb3` is a known open divergence. The
bit-parity claim is now verified by our own measurement rather than the
crate's README, which is the risk posture the plan required.

### One transcendental algorithm for both front ends — `libm` vendored, Rust mints the golden

Implemented 2026-08-03 (ruling Q-e of the realizer plan). Rust routes every
parity-relevant `sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2` through the
`libm` crate (0.2.16, MIT, `default-features = false` so no
architecture-specific dispatch). The reference routes the same sites through
`aitna/fmath.py`, a pure-Python port of the same algorithms — every constant
`float.fromhex` on its IEEE bits, the full `rem_pio2_large` reduction
included. A 65 554-case randomized differential against the crate matches
bit-for-bit. `aitna/golden/fmath_golden.json` (1373 triples, hex bit
patterns) pins the contract; the RUST side mints it because the crate is the
normative algorithm source — never regold it from Python, a disagreement
means the Python port drifted. The probe carries a searched WITNESS input
for each of the 35 constants a 1-ULP perturbation can affect; the ~54
low-order polynomial tails are unobservable by any probe and rest on the
machine-checked transcription (RESEARCH).

**Two deliberate exclusions.** `sqrt` — a hardware/wasm instruction,
correctly rounded everywhere, measured 0-divergent. `hypot` — libm's is NOT
correctly rounded while CPython's `vector_norm` is, so routing it through
libm would make Rust worse; `vecnorm.rs` already ports CPython's algorithm
(RESEARCH has the entry; TODO carries the residue of 12 raw `f64::hypot`
call sites to move onto `vecnorm`). Float `pow` stays platform for now:
`eval.rs::py_sq` pins CPython's `**` behavior, which cannot be rerouted
without changing the reference's own values.

**The one deliberate regold** that landed with the switch: 17 ir_wire
goldens, `rigmath_golden.json` (signed-zero flips only), one IDE fixture —
largest movement 4.44e-16, all ULP-scale, Python and Rust moving TOGETHER
(`ir_equiv` held 388/0/0, `diag_surface` 0 divergent).

### The premigration travel golden stays byte-frozen; libm's 4 moved points are pinned exactly

Decided 2026-08-03, same change. `travel_path_premigration.json` records
what the 2.2 wire SHIPPED — a historical fact baked with glibc trig — so
the transcendental switch must not regenerate it. Instead
`aitna/golden/travel_path_libm_deltas.json` pins the 4 Arc-sampled points
(of 259) the switch moves, each by exactly one ULP: the frozen bits it
replaces AND the libm bits that replace it, per (asset, joint, index).
`check_path_migration` accepts a point only bit-equal to the frozen file or
bit-equal to its pinned delta — tolerance-free in both arms, and a delta
entry whose point still matches the frozen bits fails as stale. Neither
file regenerates. Sabotage-verified: a 1-ULP corruption of one delta exits
non-zero at the named point.

## A `sweep` denotes the region that its profile covers (RATIFIED 2027-01-01)

A tube that runs into itself is one solid: the union of its parts. Before, the realizer refused each
tube whose wall crossed itself, and a coil with a small pitch was as wrong to it as a pipe with a fold.
The direction is `agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md` §10. Built is its first
row, the overlap of parts that are not neighbours on the rail.

- **One test decides, and a sweep with no overlap keeps its mesh.** Each triangle of the wall belongs to
  a step of the rail. No crossing: the plain skin, bit for bit. A crossing of two neighbour steps: the
  refusal of the entry below. Each other crossing: the realizer cuts the rail into the longest runs with
  no crossing inside (`sweep_law.py::runs`, `sweep_law.rs`), closes each run with two caps, and unites them.
  A cap can cross the walls of its own run at a sharp corner. Then the realizer halves the run, and where one
  step is left that crosses itself, it refuses the sweep.
- **The condition is a watertight mesh.** After the rounding to f32, each edge has its opposite. Measured
  on 240 coils, knots and flat loops, with five profiles and with `scale:` and `twist:`, alone and after a
  `∪`, `∖` and `∩` with a cube: each result is watertight, and both kernels give one volume.
- **The union is one step in the kernel** (`csg.rs::union_in_kernel`, `realize.py::_union_closed`). A
  boolean for each run rounds to f32 between two runs, and this tears the mesh (RESEARCH, "The turns of a
  coil have coplanar sections").
- **The review says so with `I-SWEEP-MERGE`** (RATIFIED 2027-01-01). It is information and no warning, because an overlap is
  a legal form and the author has nothing to change. So no spelling for "this is intended" exists.
- **Not built:** a round tube that is wider than its bend, and a planar rail that folds.

**A hollow pipe around a closed rail keeps its hole.** Such a pipe has no cap, so the wall of the hole is a
surface of its own. Both kernels turned that wall out, and the pipe was full. `sweep_law.py::holes` names
the loops that are holes, and the two realizers turn their walls in.

## A sharp corner of a `sweep` is a miter, and `corner:` names the two other forms (RATIFIED 2027-01-01)

`corner: miter` is the default, and `corner: pivot` and `corner: fillet(r)` are the others (op-sem §3.6, "A corner of the rail").

- **A miter keeps the width of the bar.** Before, the section at the corner had the size of the profile in the plane between the legs. So a
  bar narrowed to 71 % of its width at 90° (AF-523). The stretch is `1 / cos(θ/2)` along the turn. This changes the look of each
  program with a sharp corner. The wire can still hold the old form, as a `Sweep` with no `corners`.
- **A miter that does not fit is REFUSED**, and the message names the corner and the two other forms. The kernel does not choose another form,
  because then a small change of a leg would change the shape of the corner.
- **`pivot` is the region that the turning profile covers.** It is a union of the legs and a wedge for each corner (`pivot_law.py`), and that
  includes a profile that goes over the axis. So it takes a filled profile alone.
- **`fillet(r)` is a change of the rail** and no third builder: the evaluator puts an exact arc at each corner (`rounded.py`), and the sweep
  reads that rail. So each rule for a curved rail holds.
- **The wire names the corners** (`Sweep.corners`, `Sweep.pivot`, IR 10.0; release 0.4.0 closed 9.0). A realizer that guesses a corner from the angle between two steps takes
  a coarse curve for a row of corners (RESEARCH, "A rail on the wire does not say where its corners are").
- **A path with a transform keeps its exact curve** when it is a rail. Before, `edge |> scale(…)` gave only its samples, and each sample
  would be a corner now. So copies `along` such a path move to the exact curve too (`together_border_round_an_edge`, by about 1 mm on a length of 0.72 m).
- **A trace along an edge set has the miter with no test.** It is decoration, and no edge of a solid becomes an error of its trace.

## A `sweep` that folds through itself is REFUSED, not healed (2026-08-06)

**Amended 2027-01-01** by the entry above: the refusal now holds only where NEIGHBOUR steps of the rail
cross, or where a section goes back along the rail.

A swept tube whose profile is wider than the rail's turn radius folds
through itself: the inner wall sweeps past the centreline, and the single
lofted skin self-intersects. Until now the Blender reference HEALED that
skin — `realize.py::_heal_sweep` detected the overlap and rebuilt the part
with a VOXEL REMESH at `min(bbox dimension) / 14`. Both sides now REFUSE it
instead, at the sweep, with the profile and the rail's tightest turn radius
in the message.

The heal was not a denotation. Its voxel size came from the object's own
bounding box, so the SHAPE — not merely its tessellation — depended on a
realizer grid. `buoy_cleats` measures the cost exactly: six cleats identical
up to a rigid rotation about the float's axis baked to Euler characteristics
8, 11, 11, 5, 10, 11, and NONE of the six was closed. One program, one
`shape`, six different topologies, decided by where the voxel lattice fell.
A form the author cannot predict from the program is worse than a refusal
the author can act on.

The predicate is exact and shared. `csg.rs::self_crosses` (published from
the kernel's own operand gate) and `realize.py::_tri_crosses` are the same
proper-crossing test: a strict sign change of an edge's endpoints against
the other triangle's plane, with a strictly interior hit. A tangent touch is
not a crossing, so a tube that merely grazes itself still builds. (There was
no tolerance in the decision until 2027-01-01; see the amendment below.) The turn radius in the message is ADVISORY —
a discrete circumradius over the sampled rail, printed so the author can see
the margin, never consulted by the refusal.

**The test runs on the WALL faces, before the end caps join them.** That is
not a convenience; the caps make the predicate wrong. A cap lies in the plane
of its own boundary ring only up to rounding, so an exact predicate reads
that rounding as a strict sign change and reports a crossing that is not
there. `guard_rail::beam` measures it: wall-against-wall clean, wall-against-
end-cap "crossing", and the Blender reference disagreed only because it
stores the same coordinates in f32 and the rounding vanishes. The wall is
where a fold is real, and it is where the two backends agree.

Three exemptions:

- a sweep with NO end caps — an OPEN ribbon — bounds no volume and cannot
  fold through itself in this sense;
- the end caps themselves, for the reason above;
- an `Edges` rail — an edge TRACE — is decoration, not an operand. At a
  closed rim's 90° corner the thin tube overlaps by a hair. That path
  already skipped the heal, and it skips the refusal for the same reason.

This ends a port divergence that had no honest exit: the reference's answer
was a voxel approximation the Rust kernel could not reproduce to the ε
gate's 1e-4 relative volume, and the raw skin the port emitted instead was
refused by the kernel as a boolean operand (the 6 `buoy_cleats` SKIPs). The
swept VOLUME remains the defensible alternative denotation, and it stays
open: it needs an exact union of the per-segment slabs, which needs a robust
convex hull neither backend has today (DEFERRED).

**Amendment (RATIFIED 2027-01-01): a crossing of the depth of the rounding is a touch, and the
mesh stays watertight (AF-513).** At a sharp corner of a closed rail the walls of a tube touch. The
predicate is exact, but the positions that it reads are rounded. Two walls of a tube of radius 1 cm
then crossed by 3e-17 m, and the realizer refused a correct solid. A crossing now counts if it is
deeper than 2⁻²² times the largest coordinate, which is two steps of an f32. The operand gate of the
CSG kernel has the same limit, because the gate itself rounds each position to an f32
(`csg.rs::TOUCH_REL`, `realize.py::_TOUCH_REL`). The tolerance decides only if the program builds,
and never the denoted shape.

- **The condition of the ruling** is a watertight mesh: after the rounding to f32, each edge belongs
  to two faces, in opposite directions. Measured on 1,500 tubes around closed rails: 482 build only
  with the tolerance, and each of them is watertight, alone and after a union or a cut with a cube.
  `a_thin_tube_around_a_closed_rail_with_sharp_corners_is_watertight` holds it.
- **A real fold is still refused.** The direction for it is the covered region, where the overlap
  of the pieces is merged. Built for parts that are not neighbours on the rail ("A `sweep` denotes
  the region that its profile covers").

## Animation export: N keys always, one stated periodless duration, raw joint names (RATIFIED 2026-08-06)

The Rust animation baker (`aitna-core/src/anim.rs`) and the wasm glTF writer
(`aitna-wasm/src/realize.rs::build_glb`) settle three questions the survey
left open. Each is a small divergence from what the Blender export path does
today, taken on purpose.

**A constant channel still gets its keys.** Blender's glTF exporter runs with
`export_optimize_animation_size=True`, which DROPS a property whose sampled
values never change. This writer always emits each key of the clip per
animated property and reports `W-ANIM-DEAD` beside the file instead. Two
reasons. Blender's "is this constant" epsilon is an undocumented internal
that drifts between versions, so a port has nothing to reproduce. And the
optimization does not survive its own consumer: the multi-clip path REQUIRES
a rest-hold curve on every joint a clip does not drive, and those values are
literally constant, so the reference already defeats it where it matters.

The advisory reads the SAMPLED values, not the declaration. A channel can
declare a domain, a mode and a period and still resolve to one number — a
zero-width domain, an `ease` that flattens it, a coupled DOF expression that
ignores its driver. `checker.py:2450`'s static heuristic has a false-flag
history for exactly that reason; the numbers do not.

**A periodless clip lasts `rigmath.DEFAULT_PERIOD` seconds per cycle.** The
single-clip export path used to inherit whatever Blender's scene fps happened
to be (`nframes / 24`), and the multi-clip path used a literal `1.6`. Neither
number comes from the source program, and they disagreed with each other.
`rigmath.clip_duration` is now the one reader of the one constant, in both
languages, and every export path calls it. The Python reference is fixed in
the same change — a reference bug, in the spirit of the earlier ones.

**No render-time knob overrides `DEFAULT_PERIOD`; the checker steers an
author to the real knob instead.** A CLI flag or an env var that rescales a
periodless clip would let two renders of the same program disagree on speed
for a reason the source does not state — the opposite of a stated duration.
The real knob already exists: declare `period:` (or `rate:`) on the channel.
`checker.py::_check_period_declared` / `sem.rs::check_period_declared` add
`W-ANIM-PERIOD`, an advisory that fires on a `loop`/`pingpong` channel with
neither and names the assumed duration and the fix. A `once` channel never
fires it — it plays its domain exactly once regardless of period (§9.5).

An empirical render pass (candidate periods 0.8/1.6/3.2 s over six corpus
asset classes — a gear hub, a gripper claw, a radar turntable, a clock hand,
a quadruped stride, a decorative carousel) confirms there is no universal
"natural" value: a mechanical snap (gripper, gear hub) reads best under 1.6 s
and a slow environmental sweep (radar, carousel) reads best over 1.6 s, so
no single constant serves both without reading wrong for one class. That is
the argument FOR the advisory over a bigger default: the real fix is a
period the author states for THEIR channel, not a better universal guess.
`DEFAULT_PERIOD` is now `1.6` (RATIFIED 2026-08-06, the A6 empirical pass
above). The six-asset render pass at 0.8/1.6/3.2 s found no single value that
reads right across classes; 1.6 s is the best compromise across the set. A
per-asset `period:` declaration remains the real answer, steered by
`W-ANIM-PERIOD` (§9.5).

**A joint node carries its RAW joint id; a part node keeps `__`.** glTF
addresses nodes by index, so playback is unaffected either way. Naming is
not: the rig manifest publishes joints BY NAME, and a runtime that binds a
channel to a joint reads that name. Part nodes keep the `::` → `__` export
name they already had, which is what the IDE's mesh-to-part walk matches.

One consequence worth stating, because it looks like an inconsistency: the
`aitna anim --json` DUMP used to speak the `__` form for joints as well,
because it was graded against the value-level rig
(`evaluator.py::eval_assembly`), which spelled the instance boundary `__`,
while the IR spelled it `::`. **A8/R7 (2026-08-06) unified this**: the
value-level rig now keeps `::` for a joint's own identity (`name`/`parent`/
`dof`, and the joint-side of `part_owner` and the C5 edges) — the SAME
spelling the IR always used — and `AnimBake::into_export_names` (the one
place the `::`→`__` map was applied) is deleted. A joint's `part` field is a
PART reference and still flattens to `__`, matching the part-node export
name unchanged above. `rust/aitna-core/src/compile.rs`'s nested-instance
harvest (`ns_joint`) got the same split, which also repairs a masked bug: a
DOUBLY-nested joint's mount metadata used to come out null, because the
`::`-split lookup (`ir.py::_inst_joint_meta`) missed against the
then-flattened sub-asset id — see RESEARCH.md.

## The rig's rest pose moves from the vertices onto the glTF node tree (RATIFIED 2026-08-06)

`aitna-wasm`'s GLB writer used to bake each part's REST-POSE WORLD matrix
into its vertex data and emit one flat, unparented node per part. That
document cannot take an animation channel: a channel drives a NODE's TRS, and
there was no node between the world origin and the vertices to drive.

The writer now emits the JOINT TREE — one node per joint, named with its raw
id, carrying `T(-pivot_parent) · joint_local_rest(j)` as an explicit
translation and rotation (never a `matrix`, which glTF forbids animating) —
and parents each part mesh under the joint that moves it with
`T(-pivot_owner)`. That is the same structure `realize.build_rig` gives the
Blender export.

The vertices are unchanged geometry in the part's OWN frame, and composing
the node chain reproduces `rest_part_worlds` — the matrix the old writer
baked. `ide/test/wasm-smoke.mjs` checks exactly that: it walks the node tree,
composes each mesh node's world matrix, and requires the result to equal
`aitna realize --json`'s world-space positions to within the f64 → f32 cast.

The IDE needed no change. It re-roots every mesh flat and applies its own
`pose.mjs::partWorlds` matrices, ignoring the glTF node transforms — which is
correct only if the vertex data is un-posed. The old rest-baked vertices
satisfied that by accident, because a hinge or slide at DOF 0 poses at the
identity; a joint with a non-zero `rest:` was posed twice. This makes it
exact.

## Procedural textures, decals and flow BAKE to rasters in the GLB; the gate grades intent, not Blender (RATIFIED 2026-08-06)

**Ruling R1 said these are real language features and the OUTPUT model must give
the same basic visual result, with an image-similarity gate rather than a
byte-identical one. This records what that turned into, and the one measurement
that decided the reference.**

`glTF` has no shader graph. The six procedural patterns, the flush decal's Mix
Shader, and the `flow:` trace are all node graphs in the Blender reference, so
none of them can ride into a GLB as a graph. Two representations were available:
drop them and record the intent in `extras`, or RASTERIZE.

The choice is not a taste call, because Blender's own exporter already answers
the "drop it" version and the answer is measurably bad. `RESEARCH.md` carries
the measurement: the reference GLB for `tex_patterns_probe` has no images and no
`baseColorFactor` at all, which a viewer shows as flat white; the reference GLB
for `decal_placard` keeps 2 of 6 material slots. A baked raster carries strictly
more of the author's intent than that. So the port rasterizes.

**Three consequences follow, and each is load-bearing.**

*The reference for the gate is the INTENT, not Blender.* If Blender's GLB
carries less than the port does, grading against it would pin the port to a
defect. `grammar_freeze/texture_equiv.py` bakes its reference in pure Python
from the `TextureDef` the IR wire carries, and the pattern contract is written
once — in `rust/aitna-core/src/texbake.rs`'s module documentation — and
implemented twice. `material_equiv` still grades the material VECTOR against
Blender, because the exporter reports names, order, area and the PBR scalars
faithfully. One backend is the reference for one question and not for another.

*The metric is SSIM with an MAE guard, at 0.995.* Both implementations run the
same algorithm, so a re-bake scores exactly 1.000000 and the whole corpus scores
exactly 1.000000 — the threshold's headroom is for a platform whose `libm`
differs by an ULP, not for a difference we tolerate. The measurement that sets
it is in `P-tex-report.md`: every real defect the sabotage selftest injects
scores 0.87 or below, and most score near zero. SSIM alone is nearly blind to a
uniform tone shift — a +6 code-value lift scores 0.99936 — so a mean-absolute-
error guard of 2 code values runs beside it. That pairing is why the selftest
keeps the lift case: it fails the gate on MAE and would PASS on SSIM.

*`flow:` becomes a SNAPSHOT plus its extras.* glTF core carries no material
animation, so there is nothing to animate a trace with. The writer bakes the
trace's spatial profile — `ambient + (1 − ambient)·band` along U, the
reference's own graph — as an `emissiveTexture`, and records `flow`,
`flow_width`, the peak strength and the axis in `extras.aitna_flow`. A viewer
shows the trace where the author put it. A runtime that reads the extras scrolls
it. What is NOT carried is the motion, and no representation available to glTF
core carries it; `KHR_animation_pointer` is the same exit the material-animation
entry in `TECH_DEBT.md` names.

## GLB export lowers per TARGET CONSUMER PROFILE (RATIFIED 2026-08-06)

The aitna program is the canonical semantics. A GLB is a LOWERING of that
semantics for one consumer. Where the glTF ecosystem is fragmented — a
ratified extension one engine reads and another ignores — one universal GLB
cannot exist, and pretending otherwise silently degrades the asset in the
weaker consumer.

The decision: the CLI and the IDE export take a TARGET profile (for example
`three`, `babylon`, `unity`, `unreal`, `godot`, `blender`, `generic`). The
exporter selects the lowering per feature from what the target verifiably
supports, and it reports what the output requires of its consumer. This
matches the point of aitna: a high-level declaration with multiple backend
realizers, agnostic to the consumer until the moment of export.

The first instance is `flow:`. The 2026-08-06 support survey (16 sources,
scratchpad A5) measured the fragmentation: `KHR_animation_pointer` is
ratified, and Babylon/UnityGLTF read it, but three.js core does not, Unreal
does not, Godot 4.4 has a live UV-offset import bug, and Blender import is
experimental. The lowerings for `flow:` are therefore:

- NATIVE: `extras.aitna_flow` carries the full semantic record (direction,
  rate, width, strength, axis). The IDE and the reroute engine read it.
- POINTER: `KHR_animation_pointer` + `KHR_texture_transform` channels,
  emitted for targets that read them.
- BAKED: the static emissive snapshot (today's output), the floor for a
  generic viewer. A morph-target riding-geometry tier is the one
  core-spec-only path to real motion everywhere; it is future work, not a
  commitment.

The semantic record ALWAYS ships. The pointer and baked forms are
implementation artifacts derived from it, never the only copy of the
meaning. We do not build every profile today; where standards are
fragmented, the profile system is the long-term shape. Design thread:
agent-plans/2026-08-06-target-consumer-profiles.md.
## Material identity is a token on the IR wire, not a value the backend re-derives (RATIFIED 2026-08-06)

**Decision.** A geo `MaterialDef` carries `mid`, a compile-time identity token
(wire 3.1). Two finishes share ONE backend material — and therefore ONE GLB
material slot name — exactly when their `mid`s are equal. Both backends derive
the slot name from that partition. The normative contract is
`spec/aitna_asset_ir.md` § "Material identity".

**Why.** The IR exists so a backend can render an asset from the IR alone. The
reference partitioned the finishes by `id(mdef)` — Python object identity — which
no other backend can observe, so the Rust port reconstructed the partition from
the materials' VALUES. Two classes of program are provably invisible to any
function of the value: a binder-free `mirror` shares one MaterialDef across its
copies while an indexed stamper does not, and `finish p with:<Texture>` wraps a
fresh MaterialDef per finish statement. Both produce byte-identical wire values.
58 of 1527 parts got the wrong slot name, and the slot name is the by-name
re-binding contract a consuming engine depends on.

The alternative was to make the two materials EQUAL — to declare that identical
channels mean one slot. We rejected it: two `material(…)` calls with identical
arguments are two materials, and an author who edits one expects one slot to
change. Identity is authored, so the wire must carry it.

**Consequences.**

* The token is OPAQUE and COMPILE-LOCAL. A consumer compares it for equality and
  never parses it; tokens from two IRs have no relation.
* The token's WIRE spelling is canonical — `m0`, `m1`, … in first-appearance
  order over `finishes` — and is therefore a function of the partition alone.
  A producer's internal minting is its own business. This is what keeps
  `ir_equiv` byte-exact across the two implementations (388/388).
* The `uv mode` leg of the material cache key stays. One material box-projected
  and chart-projected is two slots, because the texture coordinate source
  differs. That is a property of the SLOT, not of the material.
* Measured: `material_equiv` PASS 1404 → 1460, FAIL 113 → 57, and ZERO remaining
  `slot names/order` failures. Every residual FAIL is a surface-AREA difference,
  which `RESEARCH.md` records as a mesh differential wearing a material label.

## Zero-lint is an achievable goal — every W names its silence (RATIFIED 2026-08-06)

Agent authors report that a zero-warning build is a challenging but
achievable target, and they steer by it. The language was not designed
with that intent; it is now a design rule:

- **A `W-` lint must name the authoring edit or declaration that silences
  it.** Declaring `period:` silences `W-ANIM-PERIOD`; removing the dead
  drive silences `W-ANIM-DEAD`. A warning with no silence path traps the
  author at nonzero.
- **A finding with no reasonable silence path is not a warning.** If the
  construction is legitimate as authored and the message only reports what
  the build did (a measured distortion, a specified-but-surprising
  consequence of an explicit choice), it is `I-` tier — the improve/info
  tier that `I-REVOLVE-BAND` already established — or it rides the build
  report, not the diagnostic stream.
- **Where a legitimate construction would otherwise warn forever, add the
  declaration** (the `W-SWEEP-MERGE` plan entry does this: an explicit
  overlap declaration is the zero-lint path for an intentionally fused
  helix), or reclassify to `I-`.

The test on any proposed lint: can a correct, intended asset reach zero
warnings without contorting? If not, the lint is mis-tiered or the
language is missing a declaration.

## I-CARRY and the bearing: silence on a body of revolution, and on a declared host (RATIFIED 2026-08-07)

`I-CARRY` says "this part is seated on a rotor and the rig does not carry it".
A BEARING breaks that reading: a fixed part passes through, or stands on, a
rotating one, and the stator must NOT ride the rotor. The remedy the message
prints (`attach lamp to:(… on optic …)`) is then wrong. `AUTHORING_ISSUES.md`
AF-12 records the case; `tower_crane.aitna` raised it four times on its on-axis
beacon. The advisory now stays silent on two arrangements.

**A — a bearing is a BODY OF REVOLUTION about the rotor's axis, and it carries
nothing.** The rotor turns about the line (pivot, axis) that `eval_rig` already
puts on every joint record. A solid S is a body of revolution about that line
when `R_θ S = S` for every angle θ. When the candidate satisfies that law, the
rotor's motion moves no point of the candidate that a viewer can see, so the
sentence "it stays put when the joint moves" states nothing.
`realize.py::_axisymmetric` tests the law on the realized mesh: it rotates a
sample of the part's own vertices by two generic angles and measures how far each
rotated point lands from the part's surface (`_bvh_world` + `find_nearest`),
divided by the part's radius R (the largest distance from the axis). A part with
another joint further along the same axis is a LINK, not a bearing
(`_carries_a_chain`) — it holds that joint's sub-chain still, and the sub-chain
turns about its own axis, which the rotor's motion does move.

**C — an explicit mount already answers the question.** `I-CARRY` asks who
carries this part. When the author named a host — `attach`, a `by:` port, a
`let`-hosted or stamped host (`render.py::_explicit_hosts`) — the question has an
answer and the advisory does not ask again.

**The tolerance, measured.** For a regular n-gon prism the worst miss under a
generic rotation is the chord sag `R(1 − cos(π/n))`, so the threshold names the
facet count at which a mesh reads as round. `AXISYM_TOL_FRAC = 0.03` ⇔ n ≥ 13.
Measured on the corpus and the fixtures: the AF-12 lamp 0.00214, the crane's
beacon housing 0.00214, its beacon lens 0.00473 — against the `CARRY_SEATED`
square flag at 0.28925. The margin is 6.3× below the threshold and 9.6× above it.
The coarsest mesh the resolution profiles produce (`preview`, 24 facets) sits at
0.0086, still 3.5× clear; a hexagonal post sits at 0.134, 4.5× clear the other
way.

**Why not the z-span fraction we first proposed.** The first form of A was "the
candidate straddles the axis AND its z-overlap with the rotor exceeds a large
fraction of the rotor's z-extent". The corpus refutes it. The z-overlap ratio of
every `I-CARRY` hit, measured before the change: the AF-12 lamp 1.00, but the
crane's beacon 0.0032 / −0.0033 / 0.0224 (its lens does not even touch — see the
`eps` entry in `RESEARCH.md`). Hits the fix must KEEP sit at 1.00 as well —
`radar_sentry` arm (a genuine broken rotor chain), `drawer_cabinet` carcass,
`boom_crane` boom section, `tilted_mount` base — and the `CARRY_SEATED` fixture
sits at 0.00. The two false positives sit at opposite ends of that axis and the
hits to keep sit on top of both, so no fraction separates them. A ratio tuned to
clear the crane silences four working hits.

**Why not silence-only, and why both parts.** A `-- aitna-ignore I-CARRY`
comment on the pair is AF-3's suppression-scope gap in a second instance, and it
buries a legitimate arrangement under a directive an author must repeat. A
bearing is a recognisable geometric shape and a declared host is a recognisable
authoring act; the advisory can read both. The two halves are independent — the
new `CARRY_BEARING` fixture does not straddle the mount test and `CARRY_MOUNTED`
does not straddle the axis test — so each is pinned on its own.

**What this costs.** Both halves suppress, and suppression hides the true
positive that looks the same: a coaxial part that SHOULD ride the rotor and does
not. `DEFERRED.md` ("A coaxial stator that should ride the rotor") holds the open
question and the shape a note for it would take.

## I-CARRY reads contact exactly, at zero DOF, and does not name the host as the rider (RATIFIED 2026-08-08)

`I-CARRY` asks "is this part seated on a rotor the rig does not carry?". Before
this change it answered with `eps = max(0.02, (tmx.z − tmn.z) · 0.5)` — a contact
tolerance scaled by the ROTOR's own height — and it read the scene at each
joint's authored `rest:`. A measurement over all 661 (joint, candidate) pairs in
the 293-file corpus graded every firing from its source (`RESEARCH.md`, the two
`I-CARRY` entries). With the AF-12 exemptions in place the advisory reported 5
true positives against 16 false ones at the animation tier. Three calls follow.

**A — contact is an EXACT comparison of two faces.** `realize.py::_carry_contact`
is `cmn.z ≤ tmx.z`: the candidate's underside does not clear the rotor's top.
There is no tolerance to scale, so the rule reads a 0..1 model and an 11 m jib
identically. That is what `eps` reached for and what `max(0.02, …)` destroyed.

*Why one half and not two.* The obvious companion — "or the two meshes
interpenetrate", `len(BVHTree.overlap) ≥ 2`, the count `attached_pairs` uses —
adds nothing, and the reason is a proof rather than a corpus count: a mesh
intersection implies a bounding-box intersection, which implies `cmn.z ≤ tmx.z`.
The OR can only repeat a firing the box half already makes. The box half is also
the only half DEFINED at exact flushness: `overlap` decides a coplanar triangle
pair by the triangulation, and three zero-gap probes returned 4, 4 and 0 pairs.
`attach` and the seating law produce exactly coincident faces, so the common case
is the undefined one. A face-level flush test on `_world_faces` remains the
principled way to ask a sharper contact question; a triangle count is not.

**B — the rotor is read at ZERO DOF, on a chain of hinges.** A hinge's rest
rotation is an OFFSET from the pose the author wrote, so it can open the very gap
the advisory measures. `loader_arm` authors `gripper_palm` flush on the forearm's
top and never chains it onto `elbow_joint`; `rest: 0.4` swings the forearm out
from under the palm and hides the defect. `realize.py::_zero_dof_bbox` reads the
part through `matrix_basis` instead of `matrix_world`, which is DOF 0 because
`realize` bakes each part's transform into its vertices and the rig reaches the
part only through its joint empty. The exact contact test loses both `loader_arm`
hits at the rest pose and keeps both at zero DOF.

*Why hinges only.* A `slide` rest DOF is a PLACEMENT, not an offset:
`stamp_press` models its ram with the local zero on the ram's own top face and
lets `rest: 1` carry it up the rail. A `travel` empty seats its follower
absolutely on the curve frame. Reading either at zero DOF gives a pose the author
never wrote, and the corpus charges two new false positives for it.
`realize.py::_hinge_chain` therefore requires every joint from the rotor's joint
up to the root to be a hinge.

**C — the candidate must not be the HOST.** 15 of the 23 firings measured before
AF-12 were the advisory reading the host as the rider: a `carcass` "seated on"
the drawer that slides inside it, an `upper_block` on the sheave in its throat, a
`cabinet` on the vane it encloses. The remedy the message prints for them —
`attach carcass to:(… on drawer_bottom …)` — would invert the assembly.
`realize.py::_wraps_footprint` silences the pair on two exact conditions: the
candidate's XY footprint PROPERLY contains the rotor's, and the candidate's
underside lies strictly below the rotor's top.

Both conditions carry their weight. Containment is proper because a part seated
on a rotor of exactly its own footprint — a box on a box — is the true positive
the rule exists for. The underside condition separates "the rotor is nested in
the candidate" from "a wide part rests on a small rotor": a table top on a
turntable contains that turntable's footprint too, and I-CARRY must still fire on
it. At exact flushness the advisory fires, which is the safe side and the pose
`attach` produces. `CARRY_WIDE_TOP` and its ablation twin pin that boundary.

*Why not "the candidate spans the rotor in z".* That variant was measured on the
same table. It silences 5 false positives and costs a true positive —
`radar_sentry`'s mast is taller than the turntable it stands in. "Who surrounds
whom in the plane" separates a host from a rider; "who is taller" does not.

**Measured, over 661 pairs.** Ground truth is each firing's ruling from its
source. All three calls together, against the shipped rule with AF-12:

| tier | fires | TP kept | FP kept | FP removed | TP lost | new firings |
|---|---|---|---|---|---|---|
| animation | 21 → 12 | 5 of 5 | 16 → 7 | 9 | 0 | 0 |
| standard | 6 → 4 | 1 of 1 | 5 → 3 | 2 | 0 | 0 |

The nine assets that change are `archive_drawers` (two shelves with a 6 mm
clearance), `bare_seat_probe` (its cabinet, twice), `boom_crane` (the outer
telescope section), `hanging_chain` (the ceiling beam), `parked_tool_arm` (the
cradle pads), `stamp_press` (the connecting rod) and `tilted_mount` (the plinth).
No other `B-*` output moves anywhere in the corpus.

**What this costs.** The seven false positives that remain are all the same
shape as C and out of its reach: the candidate is the host, but it does NOT
contain the rotor's footprint. `drawer_cabinet`'s drawer front stands proud of
its carcass, `gondola_line`'s gondola hangs below its cable, `hanging_chain`'s
chain swings clear of its eye. A bbox containment test cannot see those.
`TECH_DEBT.md` ("I-CARRY still reads two hosts as riders") holds the residual
and the shape of the next step. Five of the seven went silent on 2026-08-13 —
see "I-CARRY reads the rotor's solid, not its box".

## I-CARRY reads the rotor's solid, not its box (RATIFIED 2026-08-13)

`I-CARRY` asks "is this part seated on a rotor the rig does not carry?". The
orientation guard that answers "no, the candidate is the HOST" was a BOX test:
`realize.py::_wraps_footprint` asks whether the candidate's XY footprint
properly contains the rotor's. Seven false positives survived it, and every one
of them was a host whose rotor STANDS PROUD on one axis — a drawer front past
its carcass, a sheave rim past the block's cheeks, a handwheel wider than its
pipe. A box cannot express "the rotor turns INSIDE the candidate" when either
part protrudes.

**The law.** The rotor lies inside the candidate when at least a tenth of the
rotor's SOLID falls in the candidate's CONVEX HULL. `realize.py::_lies_inside`
tests it. `_solid_points` samples the rotor's solid on a 14³ grid over the
rotor's own box, keeping the cell centres a parity ray puts inside the rotor's
own mesh, at the pose the shipped rule already reads (`_zero_dof_bbox` /
`_hinge_chain`). `_hull_bvh` builds the candidate's hull with
`bmesh.ops.convex_hull` and deletes the interior geometry, so the tree holds the
hull surface alone; `_in_hull` counts the crossings of a +Z ray, the pattern
`_inside` uses. The branch runs only after the cheap tests pass — about 12 times
over the whole corpus — so the grid costs nothing measurable.

**Why the SOLID and not the surface or the vertices.** Both cheaper readings
answer a different question, and the corpus says so on the same pair. A VERTEX
sample reads the tessellation: a box contributes 8 corners and a 48-facet handle
contributes 96, so a small protruding feature outvotes the whole body. A polygon
CENTROID sample reads the lathe: a disc carries its top as one ngon whose
centroid sits on the axis. Both put `radar_sentry`'s 29 cm turntable inside a
3.5 cm mast — 74% by polygon centroid, 31% by triangle centroid — and that pair
is a true positive the rule must keep.

**Measured, over the same 661 pairs.** `tools/measure_carry.py` rebuilds the
table under Blender and `tools/carry_labels.py` holds the ruling for each of the
28 firings, read from the asset source. The measurement ran on 2026-08-13 with
0 FAILs and graded the 12 firings the shipped rule made — 5 true positives and 7
false ones. The two populations separate cleanly on `vol_frac`:

| population | `vol_frac` band |
|---|---|
| every true positive | ≤ 0.0260 |
| every false positive this silences | ≥ 0.2647 |

The window is a factor of 10.2. θ = 0.1 stands 3.85× above the highest true
positive and 2.65× below the lowest false one. The gap survives grid refinement:
at n = 9, 14 and 22 the worst case is still a true-positive maximum of 0.0260
against a false-positive minimum of 0.2647. The threshold is READ OFF that gap;
it is not fitted to the false positives, which is what killed the 2026-08-08
scale-relative ratio (`RESEARCH.md`, "A scale-relative contact ratio does not
separate I-CARRY's populations").

**What it silences.** Five of the seven: `archive_drawers` slide_bottom ←
`carcass`, `block_and_tackle` upper_wheel_spin ← `upper_block`, `coolant_loop`
valve_spin ← `pipe_run`, and `drawer_cabinet` slide_bottom and slide_middle ←
`carcass`. It costs no true positive and it adds no firing. The advisory now
reports 5 true positives against 2 false ones at the animation tier.

**What it does not silence, on purpose.** Two residuals stay, and each waits on
something this change must not invent. `gondola_line` ride ← `cable` is a RAIL
relation that no containment measure sees (`vol_frac` 0.0057). `hanging_chain`
chain_sway ← `hanger_eye` is a pair of interlinked rings whose volume, vertex
and area fractions are all 0.0000. `TECH_DEBT.md` ("I-CARRY still reads two
hosts as riders") holds both, with the exact clause the first one wants and the
reason no constant ships for the second.

**Why the two host guards both stay.** `_wraps_footprint` and `_lies_inside`
read the same relation on two different measures, and the box test is exact and
free. Where both apply they agree, so `test_geo.py` ablates them together —
dropping one alone proves nothing, because the other still silences the pair.

## The IDE computes in Rust and paints in JavaScript

**Ratified 2026-08-08 (Alex).** The static-IDE survey
(`agent-plans/2026-08-08-static-serverless-ide.md`, Q1) asked whether the
span-driven endpoints — `outline`, `probe`, the 18 `rewrite_*` routes, `edit`
and `synthesize` — should be ported into `aitna-core` or written again in
JavaScript, since a static page has no Python service to call.

The answer is Rust, and the rule is general. This is an IDE. It will keep
growing, and its hot paths need high-performance execution. JavaScript is the
right tool for the user interface and for anything that must touch the DOM.
Heavy computation does not belong there, whatever the endpoint.

Two supporting reasons, both from the survey:

- **A JS implementation has nothing to grade against.** This repo's test
  discipline is Python↔Rust differential — `same_source_equiv`, the four
  equivalence gates, the `sem_parity` and conformance suites all compare the
  port against the reference. A third implementation in JavaScript would sit
  outside every one of those gates. That matters most for `rewrite_*`, which
  splices a span into the buffer the user is editing: a wrong splice corrupts
  the user's source, and no gate would catch it.
- **The port must carry spans anyway.** `ast.rs` (13-15) deliberately excludes
  spans from AST serialization, so the wasm `parse` export returns a span-free
  AST. Every one of these endpoints is span-driven, so a JS route would need
  spans crossing the wasm boundary in a second serialization that nothing
  grades. Carrying spans in the AST serves the port itself.

**What this costs.** Direct modelling — the gizmos, the number scrubbing, the
face-paint panel — stays on the server path until those modules are ported.
The static build reaches its LAN milestone at Part 5 without them, so this
ruling delays the online showcase's INTERACTIVE half, not the showcase.

## Export, share-by-URL and bundled docs land as Parts 6, 7, 8 (2026-08-08)

**Shipped.** `agent-plans/2026-08-08-static-serverless-ide.md` Parts 6–8. Three
independent changes, each self-contained, in `ide/src/main.js`,
`ide/src/share.js` (new), `ide/src/docs/` (new, generated), and
`ide/tools/sync-docs.mjs` (new).

**Export (Part 6).** `#export-glb-btn` builds the current design through the
SAME browser realizer the preview uses, at the profile `#target-select` holds,
and downloads the bytes. The stated profile comes from the realizer's own
`review.target.profile`, not an echo of the dropdown — `core-worker.js` now
passes `review.target` through, where it used to strip it. WHY: a dropdown
read races an in-flight build; the review is what the bytes actually are.
Export refuses, stating why, on three conditions: a build already running
(`building`), a checker error, or no compiled model yet — never a stale or
partial file. `.aitna` export (`exportSource`, Part 2) now supplies the
filename from the design's own name for BOTH formats, via one `displayName()`
helper shared with the share-link and fork paths.

**Two dormant bugs surfaced and got fixed alongside this, both dead code from
Part 5's worker refactor:** `Mod-s` called an undefined `saveFile` (now
`exportSource`), and the `__ideTest.getWasmWorkerState`/`respawnWasmWorkerTest`
hooks referenced globals (`wasmWorker`, `wasmGen`, `respawnWasmWorker`) that
Part 5 replaced with `buildClient`/`compileClient`. Neither was covered by an
existing smoke, so neither had failed yet.

**Share by URL (Part 7), following plan §6 exactly** — fragment payload
(`#a1.<base64url>`), `CompressionStream('deflate-raw')`, the 8,000-char cap
refusing rather than truncating, the version prefix read before decoding. The
view object (§6.4) carries camera, profile, params and animation phase always;
joint DOF overrides travel only behind a checkbox in the share modal ("share
this pose") — ANSWERING Q6: the checkbox IS "the one place a ruling can
change" the plan asked for, defaulting unchecked. A shared link opens as a
`shared:`-prefixed transient buffer — the same copy-on-write shape as an
example — with one deliberate DIFFERENCE from an example: an example
auto-forks into the workspace on its first edit, but a shared design does NOT
(§6.7 point 3 is explicit that a first edit "does not silently save"); it
forks only on an explicit "save a copy" click. The build budget for a
just-opened shared design is tighter (`SHARE_BUILD_TIMEOUT_MS`, 6 s vs the
normal 30 s) until the visitor's first real text edit — ANSWERING Q9 as a
judgement call, not a measurement: the plan named the shape of the number, not
the number.

**Docs panel (Part 8).** `ide/tools/sync-docs.mjs` copies
`spec/aitna_cheatsheet.md` and `spec/aitna_operational_semantics.md` into
`ide/src/docs/`, the same copy-and-check discipline `sync-examples.mjs`
already uses for the showcase. `ide/src/docs/index.js` exposes them through
`import.meta.glob` WITHOUT `eager: true`, so each document is its own chunk,
fetched only the first time its tab opens — the two documents add 273,373 B
raw / ~96 kB brotli to the page's total distributable weight, but NONE of it
to the first-paint critical path. `loadDoc` in `main.js` no longer checks
`serviceUp` or fetches `/api/docs` — the panel now works identically with or
without a service.


## The serialized AST stays span-free; a span consumer is a Rust module

Ratified 2026-08-08, with plan Part 9 (`outline`). This is the design call the
span-driven ports needed, and it is the OPPOSITE of what the plan expected.

`rust/aitna-core/src/ast.rs` (13-15, 154-156) hand-delegates serde on `Expr`
and `Stmt` to their `kind`, so the span never reaches the wire. The static-IDE
plan called that "the cross-cutting blocker" for `outline`, `probe`, the 18
`rewrite_*` routes, `edit` and `synthesize`, and asked for spans on the wire.

**We keep the exclusion, and we add nothing.** No serialization flag, no
parallel span table. A span-driven endpoint is a Rust module that reads
`Stmt.span` and `Expr.span` off the typed AST in memory.

Three findings decide it.

- **The spans are already there.** `crate::parser` threads a real byte span onto
  every `Expr` and every `Stmt` (`span_of`, `merge`, `apply_post`). The
  exclusion binds the WIRE, not the tree. `outline` reads `st.span` directly and
  reproduces the reference's `{line, col, end_line, end_col}` on all 306
  parsing corpus assets.
- **The exclusion protects a LIVE contract, and it is not the AST goldens.**
  `grammar_freeze/same_source_equiv.py` feeds ONE source to three parsers and
  reads the Rust tree from `aitna parse --json` — the serde form. Inline span
  fields would change that document and the canonicalizer that compares it, for
  no consumer that wants them. The goldens under
  `rust/aitna-core/tests/corpus_ast/` are NOT at risk either way:
  `tests/ast_parity.rs` canonicalizes the typed AST with its own `cx`/`cs`
  functions over `&e.kind` and never calls the serde impl.
- **Only a JavaScript consumer needs a span on the wire**, and "The IDE computes
  in Rust and paints in JavaScript" (above) already ruled JavaScript out for
  exactly this work. Putting spans on the wire would serve a route we do not
  take.

**What this costs.** An out-of-process consumer of `aitna parse --json` still
cannot see a span. Nothing consumes it that way today except
`same_source_equiv`, which does not want one. If a span-driven consumer outside
the process ever appears, it takes a NEW endpoint that answers the finished
result — the shape `outline` and `ir_wire` already have — not a spanned AST.

**The one parser change this needed.** The `animate <dof> loop` channel the
parser appends to a bare `spin` is SYNTHESIZED: it has a source position but no
source extent. `desugar_spins` now marks it `Span { start: <the joint's start>,
end: 0 }`, where it previously carried `Span::default()`. `end == 0` is
unambiguous, because a parsed statement always ends after at least one token.
The reference says the same thing a different way: it builds the node with the
joint's `(line, col)` and never runs `_finish`, so `end_line`/`end_col` keep the
dataclass default of `0` (`parser_postfreeze.py:217`).

## The IDE runs TWO Web Workers over one wasm module: a compile worker and a build worker

Ratified 2026-08-08, with the static-IDE port (plan Parts 1 to 5).

A wasm module is single-threaded, and the IDE's two kinds of work have opposite
shapes. The compile loop — `check_module`, `ir_wire`, `channel_tracks` — runs on
every keystroke and must answer in milliseconds. A mesh build runs
`realize_glb_with_overlays` and takes seconds on a sweep- or boolean-heavy
asset. One worker serving both means every keystroke during a build waits for
that build, and the editor stops feeling live exactly when the user is watching
it hardest.

So `ide/src/core-worker.js` is ONE file instantiated TWICE. The binary is
fetched once (the HTTP cache serves the second worker) and instantiated twice;
the compile worker never runs the mesher, so its memory stays small. The build
worker keeps the 30 s budget and the terminate-and-respawn rule it always had;
the compile worker takes a tighter 15 s, because a check that has not answered
in that time is wedged, not slow.

WHY NOT one worker with a priority queue: a queue cannot preempt a running wasm
call. The only way to answer a check during a build is a second instance.

## The design workspace is `localStorage` behind a five-function seam

Ratified 2026-08-08 (plan §2, Q3). The IDE stores designs in
`localStorage`, reached only through `ide/src/workspace.js` — `list`, `read`,
`write`, `remove`, `lastFile`, plus `freeName`, `usage` and `onExternalChange`.

The data is small text: 0.7 to 17 kB per design, 640 kB for the whole 275-file
eval corpus, against a ~5 MB origin quota. The derived binary is NOT stored —
the GLB is a pure function of the source, the params and the profile, and the
wasm realizer rebuilds it — which removes the one argument that would force
IndexedDB. `localStorage` is also SYNCHRONOUS, which matches the IDE's existing
synchronous `bufferSources` map.

Every seam function is `async` even so. That is the whole point of the seam: the
day the IDE caches build output, ships user textures, or keeps whole-buffer undo,
IndexedDB becomes right and ONE file changes.

Two consequences are accepted, not designed around. Clearing site data deletes
every design, because there is no server copy by direction — the UI says so
beside the file list and export is the durable copy. Two tabs on one design
race, because `localStorage` has no transactions — the IDE warns on the
`storage` event rather than silently reloading over the user's edits.

Naming is flat (`NAME.aitna`, one level), matching the service's own name space,
and a collision SUFFIXES (`gem-2.aitna`) rather than overwrites. Overwriting a
design is the one unrecoverable action in a store with no backup.

## A bundled example is READ-ONLY and forks on its first edit

Ratified 2026-08-08 (plan §2). The showcase examples are inlined at build time
and open read-only. The first edit copies the buffer into the workspace under a
free name and switches to it. The pristine example is therefore always
available, and a visitor cannot destroy the showcase for the next visitor.

The set lives in ONE place — the `EXAMPLES` table in
`ide/tools/sync-examples.mjs` — which copies the sources into `ide/src/examples/`
and generates the caption manifest beside them, the way `gen_conformance.py`
keeps the Rust corpus. `import.meta.glob` then inlines whatever is in the
directory, so a missing file is a BUILD failure rather than a runtime 404. The
eight-asset set itself is PROVISIONAL: plan Q4 is unruled.

## The `/api/check` envelope keeps `shapes` and `rigs`, and the Rust rig manifest carries all four handle fields (plan Q8)

Ratified 2026-08-08. The wasm `check`/`check_module` envelope omitted `shapes`
and `rigs`, so it was not the envelope `/api/check` returns. The question was
whether to add them or to drop them from the Python side.

They are added, on the RUST side. Two reasons. The envelope is a published
contract that a porter reads as one thing; an envelope that differs by
deployment is a trap, and the cost of carrying two more fields is one pass over
the top-level statements. And `rigs` is the geometry-free precursor to the §4.10
backend manifest — dropping it from the reference would remove the only place
that record is currently produced.

`sem::RigHandle` therefore grew from the one `coupled` bit to the reference's
four fields (`name`, `kind`, `coupled`, `cyclic`), `RigIface` grew `instances`,
and `_handle_cyclic` is ported. `sem::check_full` publishes all three fields from
a SINGLE check pass — running the checker twice would double the cost of every
keystroke. `rust/aitna-core/tests/ide_envelope_equiv.rs` grades `shapes` and
`rigs` against `checker.py` byte for byte.

## The `/api/tracks` reshape happens in RUST, not JavaScript (plan Q7)

Ratified 2026-08-08. `anim::bake` samples the animation PHASE; the IDE's
`{rig_key, samples, channels{domain, values, joints}}` envelope samples the
DRIVER's own domain, because the IDE scrubs a driver slider. The two are not the
same axis, so this is a reshape, not a projection.

It lives in `anim::channel_tracks`, beside the bake it shares its re-entrant
compile with. WHY not JavaScript: a JS reshape has nothing to be graded against,
and the repo's whole test discipline is Python↔Rust differential. In Rust it is
graded — `ide_envelope_equiv.rs` reproduces `service.py::channel_tracks` exactly,
including the `rig_key` cache digest.

This is the same rule the span-driven endpoints follow (see "The IDE computes in
Rust and paints in JavaScript"): JavaScript is for the user interface and for
what must touch the DOM.

## Every server call in the IDE is FEATURE-DETECTED, and an unavailable affordance disables itself visibly

Ratified 2026-08-08 (plan §7, "interim state"). The IDE probes `GET /api/files`
once at start-up and sets `serviceUp`. Nothing on the compile loop consults it —
that runs in wasm either way. Everything else does.

With no service the direct-modelling gizmos, face paint and the structure-tree
toggle are DISABLED with a title that says why, the hover probe stops asking,
and the docs panel states where the documents went. None of them throws, and
none of them silently does nothing.

The rule matters more than the current list: it is what lets the online showcase
ship before the span-driven ports (Parts 9 to 13) exist. A gizmo that moves and
then snaps back is worse than no gizmo.

## The core carries its own SHA-256 rather than a crate

Ratified 2026-08-08. `service.py::_geo_hash` and `service.py::channel_tracks`
both key on `sha256(json.dumps(payload, sort_keys=True))`, and the browser must
reproduce both digests exactly or the mesh cache misses forever. Two callers,
one algorithm fixed by a public standard, about one page of code
(`aitna-core/src/hash.rs`), gated by the FIPS 180-4 vectors.

A crate would add bundle weight to a wasm module already at 84 % of its brotli
budget and a license row, for behavior we would still have to write a gate for.

The companion is `pyjson::dumps_compact` — CPython's DEFAULT `json.dumps`
presentation (`", "`, `": "`, `ensure_ascii=True`), which is NOT the pretty one
`dumps_pretty` produces for the IR wire. The separators differ in every
position, so one function cannot serve both.

## Every golden generator verifies by default; only an explicit flag writes

Ratified 2026-08-13. `gen_conformance.py` and `gen_ast.py` already hold this
contract; `gen_sem.py` violated it silently and a bare "check" run pruned 21
committed fixtures (RESEARCH.md, "`gen_sem.py` WRITES by default"). The rule
is now family-wide: a generator's DEFAULT invocation compares what it would
produce against what is committed and exits non-zero on a diff; only
`--update` touches the tree, and only after every artifact verifies in
memory. WHY the default matters: a verify run is how an agent probes an
unfamiliar workflow, so the default must be the safe probe — it surfaces the
workflow issue before a destructive step exists to take. Implementation on
`gen_sem.py` pending.

## The checker refuses an unbound DOF-name driver

Ratified 2026-08-13, IMPLEMENTED 2026-08-13 as `E-DOF-DRIVER` (both kernels,
byte-identical text: `checker.py` `_check_dof_driver`, `sem.rs`
`check_joint_dof`). The paragraphs below record the state it replaced.

Today the checker ACCEPTS a
joint driver that references another joint's DOF name (`-> s = slew` where
`slew` is only some joint's inline DOF), because a DOF name is a legal driver
reference at check time. The value environment never binds that name, so the
joint freezes at rest with a loud `eval_skips` row — the contract
`dof_frozen_probe` pins. The asymmetry — silent at check, frozen at eval —
is what let two broken rigs (`harbor_crane`, `tower_crane`) into the corpus
unnoticed (`TECH_DEBT.md`, "known-broken corpus rigs").

The ruling: the checker refuses the reference with a diagnostic that names
the unbound driver and the legal repair — bind the value under a `param`.
When `derive` ships (the closure-context plan), the steer text upgrades to
name it, because a follower reading another joint's DOF is exactly a derived
value. The freeze-at-eval path stays for whatever still reaches eval unbound;
`dof_frozen_probe` reworks into a checker-diagnostic conformance case, and
its freeze goldens retire with it. WHY refuse rather than bind the DOF name
into scope: a joint's DOF is not a value binding (RESEARCH.md, "A joint does
NOT bind its name"); making it one would mint an implicit cross-joint
dependency channel the dependency model (closure-context plan §6) is being
designed to carry explicitly.

What landed: `E-DOF-DRIVER` fires when a coupled driver reads a name that ONLY a
joint DOF declares (the checker builds that table right after the prebind pass,
so a name a `param`/`let` also carries stays legal). The two broken rigs are
repaired — each driver is now a `param` both the primary joint and its followers
read — and `dof_frozen_probe` is retired: the spelling it pinned is now the
`dof_driver_names_sibling_dof` boundary case in `sem_cases`. No corpus asset can
reach the evaluator's freeze path from source any more, so that path is
DEFENSIVE-only (TECH_DEBT.md records the stale baked goldens the retirement
leaves for the next Blender bake wave).

**2026-12-29 (AF-302): the rule covers each expression.** The size of a part that reads a DOF name
passed the checker, and the build then stopped with "unbound name". The checker gives the same code
for it, at the name.

## W-ZFIGHT coplanarity is an exact predicate; the rounded key is a filter

Ratified 2026-08-13, IMPLEMENTED the same day (`aitna/coplanar.py`,
`rust/aitna-core/src/exact2d.rs`, both read by
`aitna/bpy/realize.py::zfight_advisories` and
`rust/aitna-core/src/review.rs`). The
current rule buckets a face by `(round(n̂, 2), round(n̂·c, 3))` and lets the
bucket DECIDE coplanarity. A design value on a bucket edge is then decided by
the last bit of a float: `conveyor_tee`'s cleats share the exact offset
`−0.1775` and land one bucket apart in f64, together in f32
(`grammar_freeze/geo_review_equiv.py`, the `plane-key-tie` pins).

The ratified rule: two faces are coplanar iff every vertex of one satisfies
`orient3d = 0` against three non-collinear vertices of the other, evaluated
EXACTLY. A Python float is a rational, so `fractions.Fraction` computes the
determinant's sign with zero error, stdlib-only; the Rust side uses exact
adaptive predicates. The rounded key survives only as the candidate filter,
and the filter must probe its neighbor buckets so a tie cannot hide a pair.
The verdict then matches what the advisory message claims — "coincident
coplanar faces" — the same repair the port made for the `1e-4` centroid grid.

The residue is honest: two expressions that denote one plane can evaluate
`3e-16` apart, and the exact predicate answers "not coplanar". That is an
upstream determinism question, not a rule question. The destination — a face
carries the plane it was generated from, and coplanarity compares design
values — is recorded as rider 7 of
`agent-plans/2026-08-01-resolution-invariant-denotation.md`.

**How it landed, and the one place the mechanism differs from the wording.**
A face carries the CANONICAL exact plane `(A, B, C, D)` — integers with
`gcd = 1`, `(A, B, C)` a positive multiple of the winding normal — so equal
tuples mean coplanar AND co-facing. That makes the ratified predicate a HASH,
not a pairwise walk, because a reduced plane equation is unique: if every
vertex of `A` lies on `B`'s plane then `A` is planar and its own reduced
equation IS `B`'s. Grouping on the exact tuple is therefore the limit of the
ratified filter — a candidate filter that cannot hide any pair at all — so the
rounded key survives only in the advisory MESSAGE, which still names the plane.
The neighbor-bucket probe the ruling asks for has nothing left to do.
`aitna/test_coplanar.py` and `rust/aitna-core/tests/coplanar_parity.rs` grade
the two kernels against one committed fixture,
`grammar_freeze/coplanar_cases.json`.

## W-ZFIGHT exposure reads the exact coincident region, not one probe per face

Ratified 2026-08-13, IMPLEMENTED the same day
(`aitna/coplanar.py::coincident_region` and its port
`rust/aitna-core/src/exact2d.rs`). The current exposure test lifts
each MESH face's centroid `1e-3` along its normal and asks whether that one
point is buried. The verdict is then a property of the triangulation:
`tower_crane`'s two superstructures share one plane in both kernels, and the
reference (1 polygon against 4) reads the region as buried while the port
(46 triangles against 80) finds an exposed pair (`probe-per-face` pin). The
in-plane overlap test is also only a 2D bounding-box check today, which can
match faces that do not overlap.

The ratified rule: per part, take the union of its faces in the shared plane —
that region is the solid's boundary restricted to the plane, so it is
solid-invariant however a kernel triangulated it. Intersect the two parts'
regions with an EXACT 2D polygon boolean (rational arithmetic on the float
coordinates). An empty intersection ends the question and retires the
bounding-box approximation. A non-empty intersection is probed for exposure
per connected component, at interior points of the component's own CANONICAL
triangulation — deterministic given the region, independent of either
kernel's mesh. Burial stays a sampled 3D question on purpose: subtracting the
covering solids exactly is not worth building, and the samples are now
anchored to a canonical decomposition, so both kernels probe the same points.

**How it landed.** The region is never BUILT, and no polygon boolean is needed.
Everything the rule asks of `R = A ∩ B` is answered by its VERTICAL
CROSS-SECTION at one abscissa: each triangle cuts one interval on the line,
each part's intervals are UNIONED into maximal intervals, and the two parts'
lists are met. Taking the union per part first is what erases the
triangulation — an interior edge of either mesh disappears into its own part's
union — so the cross-section is a function of the two SOLIDS. The 2-D
coordinates cost nothing either: the plane's dominant axis is dropped, so a 2-D
coordinate is a float coordinate copied verbatim.

The canonical decomposition is the VERTICAL SLAB decomposition, and it is built
in two steps. CANDIDATES: every corner of `R` lies on `∂A ∪ ∂B`, so its abscissa
is the `x` of a triangle vertex of either part or of a proper boundary-edge
crossing between them — a SUPERSET that still carries every interior vertex of
both triangulations. THE CUT DOWN TO THE REGION: over a gap with no region
vertex in it, `R` is a stack of trapezoids, so every interval end is a LINEAR
function of the abscissa. A candidate is a region vertex exactly when the
interval COUNT changes across it, or when an interval end at the candidate
leaves the line through the two neighbouring gap mid-abscissae. A candidate
that came from an interior mesh edge passes that linear test and is dropped, so
what survives is a function of the REGION. That test is the whole canonicality
argument.

The probe of a slab is the midpoint of each maximal interval of the
cross-section at the slab's mid-abscissa. A slab is a trapezoid whose two
triangles carry the same interior, so the midpoint IS the canonical interior
point a triangulation would probe; the trapezoid form is the one that is
computable exactly WITHOUT building the region's boundary. The same
construction gives the area exactly, because the interval ends are linear
across a slab: the mid-abscissa length is the slab's average length. The
advisory names it.

`PROBE_CAP` (4096) bounds the ray casts. It is a VERDICT, not an optimization,
so both kernels apply it to the same canonical sequence; no corpus region comes
near it.

**The measured consequence is a LARGE drop in the corpus `W-ZFIGHT` count, and
every advisory it removes was a false positive.** The retired bounding-box test
matched two faces that meet along a LINE. Measured on `conveyor_tee`:
`base_slab`'s `−X` face spans `y ∈ [−0.5, 0.5]`, `z ∈ [0, 0.06]` and
`out_rail_a`'s `−X` face spans `y ∈ [0.14, 0.165]`, `z ∈ [0.06, 0.1]`. The two
share the plane `x = −0.5` exactly and touch at `z = 0.06` only, so the boxes
overlap and the AREA is zero. Measured on `vent_collar_v2` too: `collar_band`'s
underside reaches radius `0.7` and `bolt_ring`'s bolts start at `0.76`, so their
`−Z` faces share the plane `z = 0` and no area at all.

Over the whole corpus the port drops 51 such advisories on 18 assets
(`grammar_freeze/geo_review_equiv.py` against the pre-change goldens,
2026-08-13), led by `conveyor_tee` with 12. A shared edge is not a z-fight, and
both kernels lose the same advisories, so the differential closes again at the
bake.

## A flush contact that only coordinates know is an advisory, and the corpus fix is to seat it

Ratified 2026-08-13. Three corpus assets place a part exactly flush on
another by hand-computed literals, with no seat, no attach, and no joint:
`conveyor_segment`'s rollers, `gantry_arm`'s carriage on its track,
`stamp_press`'s anvil on its tie. The language has seating precisely so that
"resting on" is a declared relation; a flush contact that exists only as an
arithmetic coincidence breaks silently the moment a parameter moves.

The ruling: when a review rule learns to read declared relations, such parts
READ AS FLOATING, and the response to a pre-existing corpus case is to
re-author the asset with the seat idiom — not to carve the rule, and not to
add a tolerance that blesses the coincidence. The advisory must say the
repair: the part is flush by coordinates, not by seating; seat it. Corpus
re-authoring is quality-critical work: the fix must keep the realized
geometry equivalent and must read as an exemplary use of the idiom, because
the corpus teaches cold authors.

## A same-slab extrusion group composes in 2-D, not in the 3-D kernel

Ratified and implemented 2026-08-13, closing the `fold_union` re-entry-gate
entry in TECH_DEBT. When a weld or union group's leaves are all extrusions
over ONE shared slab, `realize::compose_same_slab_group` unions their 2-D
profiles exactly (`manifold_rust::cross_section::CrossSection`, clipper2) and
extrudes the union ONCE. The 3-D kernel then never sees the degenerate
coplanar seam between two overlapping leaves.

**Why the fix sits upstream of the kernel.** A pairwise 3-D fold of such
leaves produces an accumulator that fails `csg::check_operand` as the next
step's operand — measured on `desk_fan`'s three-blade rotor. Three first-line
exits were measured and refuted the same day (re-clean the accumulator, change
the fold order, test the operand in the kernel's f32 domain), and a
differential against upstream C++ Manifold v3.5.2 settled it: crossing-freedom
is not part of EITHER kernel's contract (RESEARCH, "The boolean kernels
guarantee topological validity, NOT crossing-freedom"). So the gate is right
and the kernel is right; the input class is what must change. `check_operand`
stays exactly as it is, on every operand. **AMENDED 2026-12-28:** see "The kernel's
own output skips the crossing test".

**The recognition is in the GROUP's frame, and every test is exact.** Each
leaf must be an `Xf` chain over a `Geo::Extrude`, every matrix in the chain
must couple nothing into or out of `z`, and the leaf's realized profile must
carry ONE bit-identical `z`. All leaves must then agree bit-for-bit on the
slab base, the height and the winding sign. The caller's own matrix is common
to every leaf and is applied once at the end, so a part attached at an angle
— `desk_fan`'s head sits on a 15° mount — is recognized just the same. A false
negative costs one profile realize and the old fold runs unchanged; a false
positive would be a correctness bug, so every test is `==`, never a tolerance.

**The standalone weld path gets it too, since 2026-12-30** ("`weld` makes one solid"). Before, it was a
concatenation of meshes, and the recognition was for an operand alone.

**Provenance is reproduced by REGION, not triangle for triangle** — no
re-triangulation can do the latter. A cap triangle takes the provenance of the
leaf profile triangle containing its centroid, which is the id the fold's own
cap fragments carry; a rim triangle takes the id of the `Extrude` node of the
leaf whose profile boundary it stands on, which is the id `realize_in` stamps
on that leaf's walls. So `faces from <leaf>` and `faces from <profile>` select
the same SURFACE REGION on both paths.

## A later joint replaces an earlier attach because a joint is a placement law, not a rider

**Ratified 2026-08-14 (AF-20 closes into this entry; the successor design is
[agent-plans/2026-08-14-joint-seat-and-travel.md](agent-plans/2026-08-14-joint-seat-and-travel.md)).**

`analyze_shape_relations` (`aitna/relation_resolution.py`) drops an `attach`
when a later joint names the same part. AF-20 read this as a defect and
proposed to keep the attach when the joint does not seat. We refuse that
route. The drop is deliberate, and the reason is semantic, not mechanical.

An `attach` asserts a static fact: the part rests on a host face. A joint
moves the part across a DOF domain. The truth of the attach fact then
depends on the DOF value: under a `spin` the contact holds at every angle,
under a `slide` on a rail the part leaves the host entirely, under a `hinge`
the contact region grows and shrinks as corners swing. A relation that is
true at only some DOF values is not a relation the IR can record as a
standing edge. So a part carries exactly ONE placement law: its build
coordinates, or an `attach`, or a joint — and a joint subsumes an attach
(the Frame-target and `by:`-mate forms already seat exactly as `attach`
does, then free the DOF).

Two consequences, both filed:

- The kinematic parent (who moves you) is the joint's edge and is already
  recorded. A contact seat that stays true across the whole DOF domain is a
  PROPERTY to check, not a relation to declare — the animation-tier review
  can grade it (the shrinking-contact advisory in the successor plan).
- The real residual of AF-20 is an expressiveness gap in the JOINT: a slide
  whose seat normal is perpendicular to its travel direction (a carriage on
  a rail) cannot state both directions in one target. The successor plan
  owns that design; an eval round decides the spelling before anything
  ships.

## `rot*` keeps the world-origin pivot; `about:` is the explicit opt-in; a lint guards the revision path

**Ratified 2026-08-15 (Alex; evidence: eval round r46, FINDINGS §r46).**

The default does not change: `rotx`/`roty`/`rotz`/`rotate` rotate about the
world origin, as matrix composition reads. r46 measured the default against
cold authors: 4/4 pivot-correct, zero move-then-rotate bugs, four different
correct strategies. The intuition probes split 50/50 on the expected pivot,
but both probes wrote orient-then-place pipelines — the order the origin
default rewards. The default matches cold authoring; we keep it.

Three additions, ratified together as one package:

1. **`about:` on `rot*` takes a POINT.** `about: origin` states the default
   explicitly and silences the lint below. `about: center` rotates about the
   solid's own centroid and retires the manual pre-centering idiom
   (`move(-c) |> rot |> move(c)`). Any point expression is legal.
2. **`rotate(a, F)` with a Frame** rotates about the frame's origin along its
   normal — the same `(pivot, axis)` reading a joint gives a frame. This
   answers the r46 desk_fan gap: "seat here, tilted N degrees off the face
   normal" becomes one call instead of hand-built trig.
3. **`I-PIVOT`, a syntactic lint.** A `rot*` with no `about:` applied after a
   `move` in the same pipeline draws the advisory. The measured bug class
   (the stamp_press flywheel, 1.76 off its crosshead) lives in the REVISION
   path — a late rotation added to an already-placed part. No default change
   reaches that path; a lint does. `about: origin` or `about: center` states
   intent and silences it.

The counter-signal on the record: a newcomer may first guess a verb like
`spin` for "rotate in place". The `spin` joint already owns that word; the
cheatsheet steers.

## The relief identity rides the wire in `spans` — and the wire carries the DENOTATION, never a side channel (RATIFIED 2026-08-15)

`aitna_operational_semantics.md` §3.9 states a law: `finish <mark>` on a raised
mark paints the relief solid's boolean provenance, and a provenance id is a pure
function of the relief statement's SOURCE SPAN. The wire could not carry that
law. The Python reference stamped the span on `stub._prov`, a plain Python
attribute, and `geo_to_json` serializes dataclass FIELDS only. A relief-sugar
finish target therefore reached a wire consumer as
`{"$": "MeshData", "verts": [], "faces": [], "spans": []}` — the same nine bytes
of identity for every mark on every part.

The Rust port could not narrow, so `finish.rs` answered with the part-wide union
of relief faces. On a part with two or more reliefs the LAST finish applied took
every relief face and the earlier ones read zero. Four assets measured the gap
in `grammar_freeze/material_equiv.py`, and the arithmetic closed exactly:
`tread_plate::plate` (reference `bright` 0.00926 + `dark` 0.02694; port 0 and
0.03620 = the sum), `stamp_seal::puck`, `cargo_drum::drum_body`, and
`control_pedestal::column`.

**The decision: the identity rides `spans`, the field that already exists.** A
solitary relief's `MeshData` now carries a per-face `spans` array, and a
relief-sugar finish target's stub carries the relief statement's span in the
same field. No new field, and no new encoding: the interaction-group relief path
(`_apply_relief_group`) already wrote per-face spans, so the group path was the
working model — `control_pedestal`'s relief mesh carried 252 spans before this
change. A consumer resolves the target by span equality against the target's OWN
spans. Wire 3.1 → 3.2 (additive: an older reader that ignores `spans` sees the
verts and faces it saw before). The law is in `spec/aitna_asset_ir.md`
§ "Relief identity".

The reference's realized output does not move. `realize.py` stamps a solitary
relief face with `prov_id(span)` where it stamped `prov_id(_prov)`, and the two
spans are the same statement's span, so the ids are identical. `_prov` stays: it
is what the reference's own selector reads.

**The general ruling this instance serves (Alex, 2026-08-15).** The IR wire
carries the FORM, under two conditions:

1. **The wire is ANALYTIC.** It represents exact primitives and compositions,
   closed-form unless mathematics forbids a closed form. It does not carry a
   baked approximation of something the language states exactly.
2. **The wire is BACKEND-AGNOSTIC.** No realizer's sample count, mesh detail, or
   capability leaks into it.

The relief identity is an instance of both. The identity is a serialized field
of the denotation — a source span, which is what the opsem's law is written over
— and not a Python-attribute side channel, and not something a consumer must
recover by measuring realized triangles. The same two conditions govern the
travel rail (the wire carries pieces, the sampler is spec text) and the
resolution-invariant work; see the 2026-08-15 status note in
`agent-plans/2026-08-01-resolution-invariant-denotation.md`.

The durable lesson is in RESEARCH.md: when a spec law names an identity, check
that the identity is a SERIALIZED field. A Python attribute that is not a
dataclass field is invisible to `geo_to_json`, the reference keeps working, and
nothing in the Python matrix reddens. The gap appears only at a port, and it
appears as a plausible-looking geometry divergence.

## A zero-area polygon is invisible to plane selection (RATIFIED 2026-08-15)

**The predicate.** A face takes part in a plane selection when the MAGNITUDE of
its unnormalized normal is above `1e-9`:

    ‖(b − a) × (c − a)‖ = 2·A > 1e-9

Both kernels compute exactly that number. `render.py::_has_normal` reads it as
`p.area * 2.0 > FACE_NORMAL_MIN`, because Blender's `p.area` is the only
accessor that still carries the magnitude. `select.rs::on_plane` reads it as
`norm(f) > 1e-9` on the cross product itself. The constant lives in
`render.py::FACE_NORMAL_MIN` and is the port's existing selector constant.

**Why a face with no area has no normal.** The normal of a face is the direction
of `(b − a) × (c − a)`. When that vector is zero there is no direction: no
orientation is more true of the face than any other. Blender does not say so.
`Polygon.normal` is already NORMALIZED, and for a degenerate polygon it returns
the default `(0, 0, 1)` with length 1 — a unit `+Z` the face never had. Every
test written on `p.normal` alone therefore reads a fabricated direction, and a
`+Z` plane test accepts a face that lies nowhere near the plane.

**The evidence.** `solar_concentrator`'s reflector is `cube |> bevel(0.018)` on a
plate 0.035 thick. The reference's bevel leaves 8 zero-area quads with duplicated
vertices at the plate's MID plane, `z = 0.62` (measured: `polygons[16] =
[2, 13, 12, 0]`, area 0.0, normal `(0, 0, 1)`, both vertex pairs coincident). The
real top face is at `z = 0.6375`, and `0.0175 < dtol = 0.02 · 0.92 = 0.0184`, so
`_polys_on_plane` took the ring of ghosts AND the top face. They share no vertex,
so `_face_components` answered 2 and `W-FINISH-AMBIGUOUS` fired on all 36
reflector copies — which was the whole of that code's corpus evidence. The Rust
port refused the zero-area triangles and answered 1. RESEARCH.md's zero-area
entry holds the full measurement; its open question is settled here.

**Why the REFERENCE moves, not the port.** The advisory claimed the author had
written an ambiguous selector. The author had not: the ambiguity was mesh
garbage from a bevel, and no other reading of the solid supports it. A port
cannot reproduce that verdict without fabricating the same garbage, so the rule
was wrong rather than the port. This is the `mesh-not-solid` divergence class
answered by fixing the rule instead of pinning it.

**Why `1e-9` and not exact zero.** Exact zero is the honest mathematical
boundary, and it is the wrong engineering choice here for two reasons. The
threshold already governs the port's whole selector layer, so picking exact zero
would change `by_normal` and every sibling selector to no benefit; and a sliver
a kernel rounds to `1e-18` of area is not a face either — nothing consumes it,
and its direction is noise. One predicate, one constant, both kernels.

**Scope.** `_polys_on_plane` only. `_polys_by_normal` carries the same latent
artifact in the reference and the same guard in the port, and no corpus asset
exercises it today; widening the guard is a separate change with its own bake,
not a rider on this one.

**The asset stays as authored.** `bevel(0.018)` on a 0.035 plate is legal — the
bevel is large relative to the thickness, and that is the author's call. Only the
selector rule changed.

---

## The W-OVERLAP probe set is a function of the surface, not of the vertex order (RATIFIED 2026-08-15)

**The ruling.** `render.py::_surface_probes` keeps EVERY vertex of the mesh and
tops the set up to the budget with area-weighted low-discrepancy points inside
the faces. It no longer DECIMATES the vertex list. `review.rs::surface_probes`
drops its own decimation in the same change. The rule `depth > eps` is
unchanged; only its input becomes well defined.

**What the decimation did.** The function used to answer `pts[::step]` with
`step = len(pts) // 220` as soon as a mesh carried 220 vertices. The kept points
were therefore a function of Blender's vertex NUMBERING, which no second kernel
shares. `_probe_depth` takes a MAXIMUM over the probes, so a subsample can only
lose depth, and a lost depth below `eps` is a lost PAIR.

**The evidence.** Measured on `carousel_lamp`: the reference reported 8 pairs at
`sub=220` and 12 at `sub=20000`. The four housing-to-housing pairs (depth 0.061
to 0.062) were invisible to the smaller probe set alone. The `post`-to-housing
depths moved with the budget as well, 1.0129 at 220 against 1.0177 at 20000.
RESEARCH.md holds the measurement.

**Why the REFERENCE moves.** The advisory claims two solids interpenetrate. That
claim is about the solids, and a verdict that moves when an asset edit renumbers
vertices — with no change to the solid — is a defect in the rule, not a
tolerance to chase. The port cannot reproduce the reference's pair set by
construction, whatever probe set it builds, so no pin could ever retire. This is
the same shape as "A zero-area polygon is invisible to plane selection" above:
the reference read a Blender artifact, and the exit is to fix the rule.

**The cost is bounded.** The budget still governs the TOP-UP, which is what a
low-poly solid needs; a mesh that already carries 220 vertices needs no
synthetic interior points. The probe list grows only for dense meshes, and
`_probe_depth` runs its parity gate on the few probes that would raise the
maximum (below), so the sweep does not grow with it.

**What still cannot agree to the last digit.** The probe SET, across kernels.
Blender hands the reference a welded mesh and the reference tops up over
POLYGONS; the Rust realizer emits triangles, so the port welds by position and
tops up over TRIANGLES. Both sides now guarantee the same property — the set is
a function of the surface — without the sets being identical. The DEPTH stays
logged rather than graded for that reason.

---

## A probe measures penetration only from INSIDE the other solid (RATIFIED 2026-08-15)

**The predicate.** `render.py::_probe_depth` and `review.rs::probe_depth` count a
probe `p` only when the ray parity walk says `p` lies inside the solid it is
measured against. For such a probe the depth is unchanged: the component along
the winding normal of the offset to the nearest surface point,
`pen = n̂ · (loc − p)`, maximized over the probes and over both directions.

    depth = max { n̂(p) · (loc(p) − p) : p a probe, p inside the solid }

The parity walk is ONE predicate on each side — `realize.py::bvh_parity_inside`,
which `_inside` now calls as well, and `review.rs::inside`.

**What the missing gate did.** `n̂ · (loc − p)` is a penetration depth only when
`loc` is the perpendicular foot of `p` on the surface. For a point OUTSIDE the
solid and past a rim, the nearest surface point is an edge or a corner a long
way off, and the normal component of that long offset is an arbitrary positive
number.

**The evidence.** `hazard_pad_tile`. The plate spans `z ∈ [0, 0.1]` and each
stripe spans `z ∈ [0.1, 0.108]`, so the two solids TOUCH and do not overlap. The
reference reported four pairs at depth 0.104 and 0.064. The worst probe is the
plate's own bottom corner `(0.44, −0.44, 0)`: its nearest point on `stripe_east`
is `(0.4399, −0.0820, 0.104)`, a distance of 0.3728 away, carrying the normal
`(0, 0, 1)` — and `n̂ · (loc − p) = 0.104`, the plate's own thickness. With the
gate the asset reports NO pair, which is what "flush contact is depth 0" says in
the rule's own words. Same class: `gondola_line`, `conveyor_straight`,
`pile_driver`.

**Where both kernels measure.** WORLD space. `overlap_pairs` used to map each
probe into the other part's LOCAL frame and probe a local BVH; it now uses the
world BVH it already built for the candidate filter. A distance and the
component of an offset along a unit normal are invariant under a rigid map, so
the depth is the same number — but the parity ray is NOT direction-invariant at
a grazing face, so the two kernels must cast the same one. World `+Z` on both
sides is that ray. `W-CLASH` keeps its per-pair rest frame, because its parts
move per sample; the walk then casts that frame's `+Z`.

**Why the gate and not a tolerance on the offset.** "The offset must be nearly
along the normal" would need a new angle or a new ratio, and would still answer
by degrees at a bevel. "Inside" is the word the rule already uses, both kernels
already compute it, and it is exact.

**Cost.** The parity walk runs only on a probe whose `pen` would RAISE the
running maximum. The answer is identical — the maximum only ever takes a value
from a gated probe — and the ray cast lands on the few probes that reach the
answer.

---

## The review grades the FULL joint set, at every nesting depth (RATIFIED 2026-08-15)

**The ruling.** `render.py::geo_review` builds its joint list from
`E._full_assembly_graph(sd, …).assembly_joints`, not from `E.eval_joints`.

**What the direct list left out.** `eval_joints` says so in its own docstring:
"Instanced sub-shape joints are NOT here — they ride the `Group{rig}` value and
are harvested in `eval_assembly`." The rig BUILDS from the full set, so the
parts pose correctly; the REVIEW read the direct set, so it graded a rig it had
not built. The two lists differ on any asset whose rig lives in an instanced
shape, and they moved two shipped codes in opposite directions:

* `W-SEAT` never asked about an instanced pivot. On `chain_probe` the reference
  emitted no advisory at all, because its direct joint list is empty, while the
  hinge `spine::N__flex` seats at the anchor segment's midpoint `(0.5, 0, 0)`.
  Same class: `chain_tentacle`, `mirror_scan_rig`, `frigate`, `mining_crawler`.
* `I-SEAM` graded parts the rig articulates. `I-SEAM` exempts an articulated
  part, because the rig governs its pose and `I-CARRY`/`W-DETACH` cover it. On
  `hexapod` the `thigh` hinge lives in the instanced `leg` shape, so the
  reference graded `body` against `legs__N__thigh` and fired on a part its own
  rig moves.

**Why `assembly_joints` and not a second harvest.** `aitna/ir.py` writes exactly
that list to `AssetIR.joints`, which is what the Rust port reads. The review, the
IR and the port therefore name one joint set, and a joint that poses a part is a
joint the review can see. Nothing new is computed: `geo_review` already builds
the same graph for `I-SEAM`'s `attach_parent`.

**Scope.** The standard rung still filters that list to the ANIMATED channels
before `W-SEAT` and `I-CARRY` read it. Widening the source widens what the
filter can select from; it does not change the filter.

---

## The hull answers a halfspace test, not a parity ray (RATIFIED 2026-08-15)

**The predicate.** `realize.py::_hull_planes` returns the convex hull's face
planes, each as a point and its OUTWARD unit normal, and `_in_hull` answers

    p ∈ H  ⟺  n̂ᵢ · (p − aᵢ) ≤ ε   for every face i,    ε = 1e-12 · max(scale, 1)

with `scale` the largest absolute coordinate of the cloud. A convex body IS the
intersection of the halfspaces of its faces, so the test needs no ray and no
nudge. It is total and boundary-inclusive, and it is `hull.rs::Hull::contains`
predicate for predicate, tolerance for tolerance.

**What the parity ray did.** `_in_hull` cast `+Z` and re-launched at
`loc + d · 1e-4` after each hit. The re-launch is what made the walk terminate
on a coincident face, and it SKIPS every surface within `1e-4` of the previous
hit. A convex body gives at most two crossings, so the skip turns an even count
into an odd one:

    thickness along the ray  t <  1e-4  →  the exit face is skipped  →  1 hit → "inside"
                             t >= 1e-4  →  both faces counted        →  2 hits → "outside"

The reference therefore called every point in the `+Z` column below a part
thinner than `1e-4` a point INSIDE that part. The column is unbounded, so this
is a wrong answer at any distance, not a tolerance-scale error.

**The evidence**, through the real pipeline, on the three probes in
`rust/aitna-core/tests/hull_probes/`. `_lies_inside` reads the fraction of the
rotor's solid sample inside the candidate's hull; `CARRY_INSIDE_FRAC` is 0.1.

| probe | what it is | fraction, ray | fraction, halfspace | port |
|---|---|---|---|---|
| `p1_shim` | a 0.05 mm shim on a turntable | 0.6410 | 0.0000 | 0.0000 |
| `p3_thick` | the same shim at 1.1e-4 | 0.0000 | 0.0000 | 0.0000 |
| `p4_taper` | a cover rising 0.5 mm over 0.28 m | 0.2564 | 0.0000 | 0.0000 |

`I-CARRY` was SILENCED on `p1_shim` and `p4_taper` and now fires on both, which
is the port's answer. A dished lid that rises half a millimetre over a quarter
metre is ordinary authored geometry, so the defect is not reachable only by a
pathological input.

**Degeneracy.** The port answers `false` everywhere for a cloud that encloses no
volume. `bmesh.ops.convex_hull` emits a two-triangle SHEET for a coplanar cloud,
so `_hull_bvh` returned a tree and the ray read the whole half-space below the
sheet as inside. `_hull_planes` now classifies the CLOUD by the port's own
dimension walk (`_cloud_is_flat`: the farthest point, the farthest from that
line, the farthest from that plane) and returns `None` for a point, a segment or
a sheet. `_lies_inside` reads `None` exactly as it read a missing tree.

**Orientation.** Each plane is turned outward by the hull's own vertex centroid,
which is strictly interior for a convex body. The sign is therefore exact and
does not depend on the winding `bmesh` chose.

**Why the REFERENCE moves.** The port is the measured-correct side: the
halfspace answer is what "inside a convex hull" means, and the ray's answer is
an artifact of a step size. This is the same call as the zero-area entry above.

**What is NOT changed.** `_solid_points` still asks the parity walk, because it
samples the part's OWN mesh, which is not convex. That walk carries the same
`1e-4` step and the same thin-body caveat; no consumer reaches it today, and the
exit is the same halfspace treatment applied per convex piece, not here.

---

## The `W-OVERLAP` candidate filter has two clauses — a surface crossing OR containment (RATIFIED by Alex 2026-08-15)

**The ruling.** A part pair is a `W-OVERLAP` candidate when the two world
surfaces INTERSECT, or when an ISLAND of one part lies inside the other's solid.
The second clause is new, it is SYMMETRIC, and both kernels compute it the same
way — `render.py::overlap_pairs` and `review.rs::overlap_pairs`, clause for
clause. A containment-admitted pair then runs the EXISTING depth measure,
unchanged, against the existing `eps`.

    candidate(a, b)  ⟺  surfaces(a) ∩ surfaces(b) ≠ ∅
                        ∨  (box(a) ∩ box(b) ≠ ∅ ∧ (a ⋔ solid(b) ∨ b ⋔ solid(a)))

where `x ⋔ S` reads "some vertex of some island of `x` is inside `S`", through
the ray parity walk `realize.py::bvh_parity_inside` / `review.rs::inside` —
the same predicate `_probe_depth` already gates each probe on. The world-AABB
test guards the clause, and a vertex outside the other's box is skipped before
it costs a ray.

**Why the one-clause filter was wrong.** "The two surfaces intersect" is not
what "the volumes interpenetrate" means. A part wholly inside another crosses no
surface at all, so step 1 refused a pair whose depth the rule's own measure
reports. Whichever kernel's tessellation happened to poke one triangle through
decided the verdict. That is a defect in the RULE, and it is the same shape as
the four reference fixes above it: the reference read an artifact of a
representation, and the exit is to fix the rule rather than to pin the
disagreement.

**The evidence.** `softened_console` is two parts and one bevel:

```
part cabinet = cube((1.2, 0.5, 0.9))
part console = cabinet |> bevel(lip_edge, radius: 0.06)
```

`console` is `cabinet` with one edge rounded away, so the two solids differ by
the bevel and coincide on five faces. `BVHTree.overlap` answers FALSE. The
reference's own probe depth is **0.027836** against `eps = 0.000791`, thirty-five
times the threshold. With the second clause the reference now reports the pair at
that depth, and the port reports it at 0.022918 — the two probe sets are
different by construction, which is why the depth is logged and the PAIR is
graded. Same shape, `nested_finish_probe`: `arm__rib`+`wings__1__rib`, reference
0.019737 against port 0.019970.

**ONE VERTEX DOES NOT DECIDE AN ISLAND, and the measurement is why.** The
clause was first written to test the island's FIRST vertex, on the argument that
with no surface crossing an island is wholly inside or wholly outside. That
argument holds only where the two surfaces are DISJOINT. The pairs this clause
exists to catch are the opposite case — two solids that share faces and differ
in the volume between them — and a vertex ON the other's surface has no defined
parity. Measured on `softened_console`: of `cabinet`'s 8 vertices the parity walk
calls 2 inside, and the first of those is index 6; of `console`'s 10 vertices it
calls 6 inside, the first at index 4. Both kernels therefore SCAN the island and
stop at the first vertex the walk calls inside.

**A false admission is free; a false refusal is not.** The clause only widens
the CANDIDATE set. The depth measure and `depth > eps` are unchanged, so a pair
the clause admits fires only on measured interpenetration. That asymmetry is
what makes a scan safe where a single-vertex test is not.

**The edge semantics the rule keeps.**

* **Flush-fit containment stays silent.** A part seated exactly in a cavity
  measures depth ~0 and falls below `eps`. This is the docstring's own law:
  `attach` is the composition primitive, and counting contact would make it
  lint-dirty by construction.
* **A buried part fires `W-OVERLAP` and `I-HIDDEN` together.** That is correct
  and intended. `W-OVERLAP`'s docstring claims buried parts ("a part buried
  inside another"), and the two codes name different remedies: `I-HIDDEN` says
  the part is not visible, `W-OVERLAP` says the volumes are not physical.

**What moved.** The reference gained **46 `W-OVERLAP` pair rows across 19
assets** on the animation golden tree, and lost none. Every one is a part
embedded in another — studs in a plate, dials in a panel, a lens in a housing, a
chip in a body. The `standard` tree did not move at all: `W-OVERLAP` does not
run below the animation rung. The animation grading went 20 FAIL to 19 FAIL.

**What this does NOT close.** The animation rung still carries no baseline. Its
survivors are a DIFFERENT question, and the measurement that describes them is
RESEARCH.md, "Every surviving `W-OVERLAP` row is ONE class".

**Where the contract lives.** `spec/` does not state `W-OVERLAP`'s predicate. It
names the code twice as an observable consequence — `aitna_operational_semantics.md`
§5 "Seat inset" and `aitna_cheatsheet.md`'s seating note both say a rim buried in
a bore makes `W-OVERLAP` report the depth. Both sentences stay true: the second
clause only WIDENS what fires, and it never removes a pair the first clause
admits. **This entry owns the predicate**; the two `spec/` sentences own the
consequence.

---

## `I-HIDDEN` reads the OPEN interior — every vertex STRICTLY in (RATIFIED by Alex 2026-08-18)

**The ruling.** A part is hidden when EVERY vertex of it lies STRICTLY inside
another solid. A vertex exactly ON the host's surface does NOT count as inside.

    hidden(x, y)  ⟺  box(x) ⊆ box(y)  ∧  ∀ v ∈ verts(x) . classify(y, v) = In

`classify` is three-valued and decides `On` FIRST, exactly, before any parity is
read: `y` carries `v` when some triangle of `y` has `v` in its plane
(`orient3d = 0`) and inside its edges. Both kernels compute it —
`review.rs::classify` on Shewchuk expansions, `realize.py::tri_carries` on exact
rationals — so `On` is one answer, not two.

**Why a boundary vertex is not a burial.** Two parts that share a face put every
vertex of that face exactly on the host's surface. The part is not invisible:
one of its faces is the host's face, and whatever is outside that face sees it.
`W-ZFIGHT` is the code that describes exactly this arrangement, and it tests
exposure explicitly — it fires only when the shared region's outward side is
AIR.

**The witness is the reference contradicting itself.** `boom_crane`'s
telescoping `boom_section_b` and `boom_section_c` nest inside `boom_section_a`
and all three start at `x = 0.0`, so four vertices of each inner section lie
exactly on the outer section's minimum-`x` face. The reference emitted BOTH:

```
boom_crane    I-HIDDEN [boom_section_b]  I-HIDDEN [boom_section_c]
              W-ZFIGHT [boom_section_a, boom_section_b]   (+2 more)
```

The part cannot be both invisible and shimmering. `tilted_mount` and `map_probe`
carry the SAME shape — a box sunk flush into a bigger box — and the reference
gives them `W-ZFIGHT` alone. What separated `boom_crane` from them was not a
rule: `_all_inside` cast the object's local `+Z`, `boom_crane`'s shared face is
VERTICAL so the ray never crossed the sheet it started on, and the count came
out odd. The reference's boundary answer was a by-product of the shared face's
orientation against a ray direction that is not a contract.

**The closed reading was tried first and the corpus refused it.** Ruling C
("a point on a solid's surface reads as inside") was approved, built and graded
on 2026-08-18. It closes `boom_crane`'s two rows and opens 28 new ones across 14
assets — 19 FAIL to 31 FAIL. No per-vertex rule can reproduce the reference,
because `boom_crane`'s `boom_section_b` (4 in, 4 on) and `tilted_mount`'s `face`
(4 in, 4 on) are the same numbers with different reference verdicts. RESEARCH,
"An axis-aligned parity ray needs an EXACT tie-break", holds that measurement.

**What moved, measured on the re-baked animation tree (298 assets).** The
reference lost `boom_crane`'s two `I-HIDDEN` rows and NOTHING else: `new 0,
changed 2`, and the second changed asset (`raw_stamp_probe`) moved only in
`W-OVERLAP`'s ungraded depth EVIDENCE, by one part in 1e9, with its row set and
its pair set identical. `W-ZFIGHT` still names all three `boom_crane` pairs
(`boom_section_a`+`b`, `a`+`c`, `b`+`c`), which is the advisory the arrangement
earns. The animation rung went **19 FAIL to 18 FAIL** and the `standard` tree is
BYTE-IDENTICAL (`new 0, changed 0`; 281 pass, 0 fail, `GATE: on baseline`) —
`I-HIDDEN` does not run below the animation rung.

The port already read the open interior by accident of its exact parity walk;
this ruling makes it the stated law on both kernels and makes it independent of
the ray direction.

**Cost, and where each kernel pays it.** The exact `on_surface` runs only on a
vertex the parity walk already calls inside — a strictly interior point always
has odd parity, so an even parity ends the question with no exact work, and that
is the first vertex of most pairs. The reference builds its triangle index
LAZILY for the same reason: `tri_soup` fills Blender's own triangulation cache,
and a mesh triangulated at a different point in the pass moves `_probe_depth`'s
evidence numbers by an ULP.

## The `W-OVERLAP` depth is an EXACT, ORDER-FREE measure — the verdict keeps `depth > eps` (RATIFIED by Alex 2026-08-18)

**The ruling.** `W-OVERLAP` still fires on `depth > eps`. What changes is how the
depth is computed: it becomes an exact function of the two welded meshes, with no
probe set and no sampling. `render.py::_overlap_depth` and
`review.rs::overlap_depth` are the one definition, on both kernels.

```text
depth(A, B) = max( pen(A, B), pen(B, A) )

pen(X, Y)   = max over c ∈ C(X, Y) of  d(c, ∂Y) · [ c ∈ int Y ]

C(X, Y)     = V(X)  ∪  M(X, Y)
```

* `V(X)` is the VERTEX SET of `X`.
* `M(X, Y)` is the MIDPOINT SET. For each edge `e = (p, q)` of `X` in the CONTACT
  BAND, the breakpoints `0 = t₀ < t₁ < … < t_k = 1` are the segment's PROPER
  crossings of `Y`'s triangles (`seg_crosses_tri`, four exact `orient3d` signs),
  and `M` takes the midpoint of each `[tᵢ, tᵢ₊₁]`.
* `d(c, ∂Y)` is the Euclidean distance to `Y`'s surface (`Bvh::nearest`,
  `BVHTree.find_nearest`).
* `[ c ∈ int Y ]` is `Y`'s own BOX and then the exact three-valued `classify`,
  admitting `Side::In` alone.

**Why the verdict keeps its threshold, and this is the PORTER-LEVEL law.** A
review verdict that turns on a knife-edge geometric predicate cannot be
reproduced by a second kernel, however exact both kernels are. Exactness is a
property of a predicate over ONE set of coordinates, and the two kernels hold two
solids a few ULP apart: `mesh_equiv` grades them against an ε envelope, and the
reference then rounds its world coordinates to f32 through `mathutils`. The
predicate was built in full and graded on 2026-08-18: it took the animation rung
from 19 FAIL to 34 FAIL, and 61 of its 62 divergent rows measured a penetration
depth of ZERO on the side that fired. RESEARCH, "An EXACT interior predicate
cannot converge across two kernels", carries that measurement. `depth > eps` is
not a tolerance covering for a weak predicate — it is the term that makes the
verdict CONTINUOUS in the geometry, and continuity is what makes it portable.

**The four properties the measure was built for, each with its witness.**

1. **ORDER-FREE.** `C` is a function of the vertex and triangle SETS of the two
   meshes: every vertex is read, and a midpoint is named by the geometry of its
   own edge. There is no probe PLACEMENT for two kernels to disagree about. The
   witness is the class this retires — RESEARCH, "Every surviving `W-OVERLAP` row
   is ONE class": 43 rows of the 2026-08-15 tree where one kernel's probes landed
   in the intersection volume and the other's did not, so one depth was a real
   number and the other exactly 0. **Every row of that class is now closed.**
2. **CONTINUOUS.** `d(·, ∂Y)` is 1-Lipschitz, and the interior indicator adds no
   jump: a candidate crossing the boundary carries `d → 0` as it goes. An
   f32-against-f64 difference of `2⁻²³·scale` therefore moves the depth by about
   the same, which vanishes against `eps`. The witness is `banked_racetrack`,
   whose `marker_light` `post` spans `z ∈ [0, 0.14]` and `end_cap` spans
   `z ∈ [0.14, 0.18]`, flush by construction and stamped along a banked ribbon:
   the refused predicate made the reference report 14 such pairs at
   `1.1921050198739937e-07`, exactly the f32 mantissa step, and the port none.
   Under the measure both kernels report 0 and both stay silent.
   `the_measure_is_continuous_across_a_flush_seat` pins the property.
3. **ZERO ON CONTACT.** Two solids that share a face have no common interior: no
   vertex of either is strictly inside the other, and a coplanar edge properly
   crosses no triangle, so `C` holds no interior point and the maximum is EXACTLY
   0. The docstring's own law — "flush contact is depth 0 and does not count" —
   is now a theorem of the measure rather than a hope about a threshold. The 260
   corpus pairs that measured depth exactly 0 on both kernels under the refused
   predicate stay silent. `flush_contact_measures_exactly_zero` pins it.
4. **COMPLETE.** A bar piercing a plate with NO vertex of either inside the other
   is the vertex-only measure's named blind spot, and `M` closes it. Measured on
   the synthetic case (`a_bar_through_a_plate_is_not_the_vertex_measure_blind_
   spot`): a 1.0-wide bar through a 0.4-thick plate reports 0.5 — half the bar's
   width, at the plate's own face chord on the bar's axis — where the vertex term
   alone reports 0.

**THE BOX TEST IS PART OF THE INTERIOR PREDICATE, not an optimization.** The
interior of `Y` sits inside `Y`'s own box, so a candidate outside that box is
outside `Y` whatever a parity walk says. A walk cast from a point that lies on a
degenerate incidence answers arbitrarily, and both kernels were bitten by it.
Measured on the former `sensor_tower` (replaced 2026-12-28): `mid_ring` is
`annulus(0.28, 0.55)` and `shaft` is
`prism(8, 0.28, 4.2)`, so the shaft's vertical edges run EXACTLY along the
annulus's inner wall. The `+Z` ray grazes that wall, Blender's `ray_cast` walk
called a point 1.62 BELOW the ring inside it, and the reference reported a depth
larger than the whole ring. This port's own EXACT walk lost the same way on
`beam_scanner`, reporting 0.2967 between `post_right` and
`scanner__sensor_head`, two parts whose boxes are 1.2e-07 apart. The guard
belongs to the measure and not to one kernel's ray, and it closed both rows.

**Why the interval MIDPOINT and not the interval's true maximizer.** Along an
inside interval `d(·, ∂Y)` is the lower envelope of one convex function per
triangle of `Y`, so its maximizer sits at a breakpoint of that envelope.
Enumerating those breakpoints exactly costs a per-triangle-PAIR solve — `O(|Y|²)`
per edge — and `W-CLASH` inherits the measure once per swept sample. The midpoint
is the interval's own canonical point: exact, order-free, and it reads the same
interior distance the maximizer would to within the interval's own curvature. On
the case the term exists for — a bar through a plate — the deepest point of a
straight chord IS its midpoint.

**The search is BEST-FIRST, and that does not move the number.** Both terms take
a maximum over candidates whose distance to `Y` is cheap and whose interior test
is not, so both read the candidates in DESCENDING distance and stop at the first
strictly interior one. An edge is ranked by its midpoint distance plus its half
length, which bounds every point of it because `d(·, ∂Y)` is 1-Lipschitz along
the edge. Without it the reference does not finish `solar_concentrator`.

**What moved, measured on the re-baked animation tree (298 assets).** With the
measure alone, before the relation exemption: the rung went **18 FAIL to 12
FAIL** and the unpinned divergent rows went **57 to 25**. Every `W-OVERLAP` row
of the `gauges`, `gondola_line`, `harbor_crane`, `mining_crawler`,
`nested_finish_probe`, `orbital_dock`, `pan_tilt_sentry`, `pile_driver` and
`truss_probe` group left. The `standard` tree is BYTE-IDENTICAL: `W-OVERLAP` does
not run below the animation rung, and the re-bake reports `new 0, changed 0`.

**What still cannot agree to the last digit.** The reference's edge set comes
from Blender's `loop_triangles` and this port's from its own realizer, so the two
hold different diagonals across a planar quad and `M` differs by those midpoints.
The difference reaches the VERDICT only where every candidate is shallow, which
is exactly where `eps` absorbs it. The depth NUMBER stays evidence: the
differential logs it and never grades it.

**Cost.** The reference's whole-corpus animation bake carries the measure at
about twice its former wall time, which the ruling accepts: the bake is offline
and committed. The port pays it inside `review`, where the release gate
(`geo_review_equiv_gate`) runs both rungs in 224 s.

## `W-OVERLAP` asks UNRELATED pairs only (RATIFIED by Alex 2026-08-18)

**The ruling.** `W-OVERLAP` skips a pair when either part is articulated, or when
the two share an attach component. That is `I-LOOSE`'s own exemption set, read
off the ONE relation map `logical_relations` / `_logical_relations` builds — the
map that already carries the group-level attach edge.

**Why.** The seat law PRESCRIBES cross-part penetration on a related pair. A flat
bottom seated on a curved host sinks by the sagitta (opsem §5), which is ~0.0101
on `seat_inset_probe`'s own numbers — twenty times that pair's `eps`. So a
related pair's contact discipline belongs to the seating law, not to this rule.
`attach` is the composition primitive, and `W-OVERLAP` must not make it
lint-dirty by construction. A future `I-OVERSEAT` can compare the MEASURED
penetration against the PRESCRIBED inset, which the IR knows exactly; DEFERRED
carries it.

**Amended 2026-12-30 (AF-423).** The skip of an articulated part holds for the parts AS
DRAWN. What a `rest:` value adds to that is a warning, and `W-CLASH` gives it: see the next
entry. This rule and its rows do not change.

**What moved, measured in isolation.** The exemption was built and graded as its
own step, on top of the measure and before the box guard, so the row movement is
its alone. The rung went **12 FAIL to 7 FAIL** and the unpinned divergent rows
went **25 to 12**. Thirteen rows left and NONE arrived, and every one of them is
a declared relation:

| rows | asset | pair |
|---|---|---|
| 4 | `sphere_grid_probe` | `grid_studs__{4,5,6,7}__stud` + `orb` |
| 3 | `conveyor_curved` | `cleat_{0,4,7}` + `entry_lip` / `tile_base` |
| 2 | `tower_crane` | `beacon_housing` / `beacon_lens` + `yellow_super` |
| 1 | `conveyor_straight` | `cleats__1__bar` + `cleats__5__bar` |
| 1 | `conveyor_tee` | `out_cleats__3__cleat` + `out_cleats__7__cleat` |
| 1 | `desk_fan` | `head__blades` + `head__rotor` |
| 1 | `sensor_mast_array` | `lower_pod__pan_base` + `mast` |

Corpus-wide the exemption halves the rule's traffic: the shared pair count the
differential logs went from **903 to 451**. The unrelated embeddings stay — no
row was added anywhere in the corpus.

## The rest pose is the first pose of `W-CLASH` (ruled by the user 2026-12-30)

**The rule.** The pose plan of `W-CLASH` starts with the rest pose, and its baseline is the parts AS DRAWN: each
DOF at 0. A `travel` joint keeps its rest there, because its part has no other place than the one on the rail. The rule
holds with and without `animate`. Where `W-LEAN` explains the same pair, only `W-LEAN` speaks.

**Why it is not `W-OVERLAP`.** That rule leaves out a jointed part (above), because a seat can prescribe an overlap. That
ruling stays. But a `rest:` that is not 0 has moved the part from where it is drawn, and what the MOVE creates is no seat.
It is the measure of `W-CLASH`, so it has the name and the level of `W-CLASH`.

**An elbow counts too.** Two square links that are bent at rest go into each other at their corners. The user ruled that
this is a warning, at the same level as in motion. The way out for an author: a gap of `w · sin θ` for a link of half
width `w` and an angle `θ`, or ends that taper.

**The depth at rest is the true one (AF-486, 2026-12-31).** The rest pose is one pose, so both kernels search its deepest point by branch
and bound. The points of `W-OVERLAP` missed the elbow: `chain_probe` has 0.0084 and 0.0149, and Rust read 0.0066 or less. Of 379
programs, the rule adds the two pairs of `chain_probe` and changes no other verdict.

**An overlap that no motion changes is silent.** The user ruled: a wheel that is slightly inset in a surface and that turns
is no fault. As drawn, that overlap is in the baseline. Where a `rest:` makes it, the warning goes when the poses of the
tier move the pair and each pose keeps the depth to the surface tolerance (0.05 % of the smaller part). The
allowance of 2 % is too wide here: the corners of the digger arm of `mining_crawler` change by 1 to 2 %, and they are a
fault. A pair that nothing moves keeps its warning. At the `mechanism` tier a slide that can lift the wheel changes the overlap.

**What moved.** 30 pairs in 11 programs, and one more at the `mechanism` tier. `orbital_dock` and `stamp_press` had parts in the wrong place, and they are
repaired. These keep their rows, and none of them is in the gallery or in the examples of the editor:

- elbows of programs that authors of the eval wrote or that show a rig: `chain_tentacle`, `tentacle_lash`,
  `loader_arm`, `loader_arm_v2`, `frigate`, `strider_mech`, `mining_crawler`, `sensor_mast_array`;
- `port_carry_probe`, a fixture whose places serve its test;
- `damper_valve` at the `mechanism` tier only: its plate rests a quarter of the way through a housing that has no slot.

## Zero errors and warnings is an achievable state (RATIFIED by Alex 2026-08-19)

A correctly authored, high-quality model reaches ZERO errors and warnings.
An error or a warning asserts a defect. A finding that a correct model can
still receive is not a defect report — it is a suggestion, and it must rank
below the warning bar: info, improvement, or style.

**Why.** A rule that fires on correct work trains the author to ignore the
channel, and an ignored channel hides the real defect. The review's value is
the silence of a clean run: "zero advisories" must be a state an author can
reach and hold, or the advisories carry no information.

**What follows from it.**

- A severity axis is now part of an advisory's contract. Today an advisory is
  `{code, parts, msg}` with no severity field; the field is work that follows,
  on both kernels and the wire. Tiers (`GEO_TIERS`) stay what they are — a
  gate on which rules RUN — and do not become a severity.
- Every B-code must be auditable against the bar: for each rule, name the
  correct model that could trigger it, and either exempt that model
  structurally (as `W-OVERLAP`'s relation exemption does) or demote the rule
  below the warning bar. `W-CLASH` is the first rule designed under this test:
  a correctly seated travelling carriage must stay silent, so its baseline is
  the depth CHANGE over rest, and the constant seat-inset depth belongs to
  `I-OVERSEAT` (TODO, "Next work").
- A budget skip is not a pass. When a refusal ceiling skips a measurement,
  the skip is announced on the command line and carried as a structured field
  in the JSON return, so "not measured" never reads as "clean".

## A diagnostic code names a DEFECT CLASS, and its prefix is the SEVERITY (RATIFIED by Alex 2026-08-19)

The `B-` prefix is deleted. It named the stage that produces a finding — the
geometry review, after realization — while every sibling prefix (`E-`, `W-`,
`I-`) names a severity. Two axes shared one prefix position, and `B-` held the
wrong axis. The author who fixes a model cares what the finding ASSERTS, not
which stage computed it.

**The rule.** A code names a defect class. Its prefix is the severity: `E-`
(the model is refused), `W-` (the model has a defect), `I-` (a suggestion —
info, improvement, style). The stage that produced the finding, and the tier
that enables it, are METADATA on the advisory record and in the JSON return —
not part of the name.

**The witness that forced it.** `W-DETACH` and `W-DETACH` are ONE defect — a
mount that slides off its body — caught twice: the checker proves it
symbolically, the review measures it geometrically. They merge into one code
with a stage field. The defect is the invariant; the detector is
implementation detail — the same portability law the `W-OVERLAP` arc
established across kernels ("the verdict must be continuous in the geometry"),
applied across stages.

**What follows.**

- Every `B-*` code is renamed under its true severity. The per-code severity
  assignment IS the audit that "Zero errors and warnings is an achievable
  state" (above) demands; the rename is its forcing function. The severity
  FIELD that entry named as follow-on work is superseded by this — the
  severity lives in the prefix, as it always did for `E-`/`W-`/`I-`.
- What `B-` genuinely encoded — "this finding needs realization, so a lower
  tier never computes it" — moves to the tier and skip metadata in the JSON
  return, where the refusal-ceiling ruling already put it.
- The rename lands BEFORE the clash rule is built, so that rule is born
  `W-CLASH`. It lands pre-launch, while the names are pinned only in private
  goldens, the differential, the two kernels and the IDE — a deliberate
  re-bake now, a breaking contract change forever after.

## A texture expression rides the IR wire as a NEW node tag, under a MAJOR bump (RATIFIED by Alex 2026-10-18)

A composed texture needs a wire node that a `TextureDef` leaf cannot hold. Two
encodings were open. The first adds optional fields to the existing
`TextureDef` tag under a minor bump. The second adds a new tag under a major
bump.

The first is rejected because of how the readers treat unknown data. Both
`geo_from_json` (`aitna/ir.py`) and the Rust serde codec ignore an unknown
FIELD on a known tag and refuse an unknown TAG. So a 3.x reader given the
optional-field form would render the first leaf and drop the composition with
no diagnostic. That is a misleading fallback that reports success.

A new tag under a minor bump is also rejected, because it breaks the minor
contract that a reader accepts any minor. So the texture-expression node is a
new tag, and the IR goes from 3.x to 4.0. A 3.x reader then refuses the file at
the header. Every wire golden re-golds for the header, as a reviewed change.

This ruling covers the encoding only. The texture sort itself is unratified:
[agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md).

## `Colour` is an ordinary sort; `*` lifts to textures; material absence is `∅` (RATIFIED by Alex 2026-10-18)

Three rulings on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md)).
They set direction for its design. They do not ratify the plan.

- **`Colour` is an ordinary sort, minted by context; `UV` stays in the closure
  block.** This amends the 2026-08-02 direction in `DEFERRED.md` ("Channel-vector
  sorts"), which kept both in the block. A `UV` coordinate exists only where
  something abstracts over it, so the block is its only binding site. A
  `Colour` needs no block: the sort itself keeps the Hadamard product off
  spatial `Vec`, which was the reason for the restriction. The spatial-`Vec`
  refusal ("Vector arithmetic: the documented table is the language") does not
  change. The sort name is spelled `Colour`.
- **The point-by-point ring product on textures is spelled `*`.** An operator
  that dispatches on sort keeps one meaning across sorts, which is a purpose of
  a sorted algebra. This is not the pun the vector decision refused: that pun
  gave `*` two meanings (scale and Hadamard) on the SAME sort.
- **Material absence is the existing bottom value `∅`, per channel, not a new
  sort.** An omitted channel holds `∅`, and each operation states what stands
  in for it: the default for realization and full `mix`, the base channel for
  `layer`. `∅` is already the identity of `∪` and absorbs under `∩`, so an
  operation-specific law for `∅` has precedent. The plan's §6 holds the laws.

## The `colour` spelling is the language's one spelling; luminance is the `Y` of the working space (RATIFIED by Alex 2026-10-18)

Two more rulings on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md),
§2.8 and §2.9).

- **The keys take the `colour` spelling.** `base_color:` becomes
  `base_colour:`, and `colors:` becomes `colours:`, so the keys agree with the
  `Colour` sort. The language is experimental, so a hard rename is acceptable.
  Accepting both spellings is rejected, because it makes two words for one
  meaning. An old key is `E-ARG` with the exact replacement, because an
  authoring agent's prior favours the American spelling and the refusal must
  make the repair one edit. The wire field names rename under IR 4.0 too.
- **A colour on a scalar slot reduces by luminance, and luminance is defined by
  the working space.** All `Colour` arithmetic happens in one scene-linear,
  unbounded working space, a spec constant (today linear Rec. 709 / D65).
  Luminance is the `Y` row of that space's RGB → XYZ matrix; for today's space
  that is `0.2126 r + 0.7152 g + 0.0722 b`. A future working space changes the
  weights and keeps the meaning. Leaves carry an input transform and realizers
  an output transform, so HDR and wide-gamut inputs are extensions at the two
  ends, not changes to the algebra. Only an output transform to a bounded
  encoding clamps.

## A texture has ONE 2-D domain, `pitch:` is a frequency unit, and a slot converts both ways (RATIFIED by Alex 2026-10-18)

Two rulings on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md),
§2.4 and §2.5).

- **One domain.** Every non-constant texture is a function of the 2-D surface
  coordinate that the finish's mapping supplies. `pitch:` states a leaf's
  repeat frequency per metre and `scale:` per region; they are two units on
  one coordinate, as `texbake.rs` already computes them (`s = scale` or
  `1 / pitch`). The plan's first draft treated them as two domains and refused
  to mix them. That refusal is withdrawn. The one refusal left is at the
  finish: a `pitch:` leaf needs a mapping with a constant factor from region
  units to metres, which `uv:box` and a metric chart have and a non-metric
  chart does not. A solid (3-D) texture is a different domain and is parked in
  `DEFERRED.md`.
- **The slot converts; an operation argument does not.** At a material slot, a
  colour on a scalar slot reduces by luminance, and a scalar on a colour slot
  embeds as grey. Both are linear, so the order of reduction and mixing does
  not change the result. Both occur in the corpus today. `E-SORT` stays for a
  value with no conversion. An operation argument with the wrong resolved
  payload is `E-SORT`, because a non-linear operation over a converted value
  would make the order matter.

## `Texture` is a sort: a field over one 2-D surface coordinate, mapped once at the finish (RATIFIED by Alex 2026-10-18)

Ruling R2 on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md)).
The plan's §2.0 table is the ratified statement. In summary:

- A texture denotes a function `t : D → P`. `D` is the 2-D surface coordinate
  that the finish's mapping supplies, or `Const`. `P` is `Scalar` or `Colour`.
  The checker carries `D` and `P` as internal facets on `Texture`, so the
  annotation grammar does not change.
- The finish applies its mapping ONCE, to the root of each channel's
  expression. A blended mapping (triplanar) commutes only with operations that
  are affine with constant coefficients, so a mapping inside the expression
  would make a mask's meaning depend on the `uv:` mode.
- The operations lift point by point. `mix` uses only the module structure and
  is basis-free, so it is legal on every payload; a colour-by-colour product
  waits for the `Colour` sort.
- `colors:` and `range:` are instances of the algebra (`mix` and `remap`), as
  the `texbake.rs` pattern contract already computes them.

The earlier rulings of the same day (IR 4.0, the `Colour` sort, lifted `*`,
`∅` channels, working-space luminance, the `colour` keys, one domain, the slot
law) are parts of this sort.

## An image's reconstruction filter is denotation; minification is export (RATIFIED by Alex 2026-10-18)

Ruling R6 on the texture-sort plan (§2.6). An image leaf is a grid of samples,
so it needs a rule for the value between samples. Two filters were confused in
the question "can the filter be an export setting":

- **Reconstruction** (nearest, linear, cubic) defines the function between the
  pixels. It is a per-leaf property with default `linear`. It cannot be an
  export setting, because it changes the meaning. A discrete mask under
  `linear` gains values the data does not hold, and a non-linear operation
  such as `smoothstep` turns a filter difference into a shape difference. An
  export setting would then give one source different shapes per export, which
  the rule "a quality profile is never a source semantic change" forbids.
- **Minification** (mipmaps, trilinear, anisotropic) and the bake resolution
  decide how well a realizer approximates that function. They are export
  settings with the target profiles. A filter the target cannot store (glTF has
  no cubic magnification) lowers by a higher-resolution bake and is reported.

## A texture follows the part's object space (RATIFIED by Alex 2026-10-18)

Ruling R13 on the texture-sort plan (§2.4). The mapping, and the metres a
`pitch:` leaf counts in, are measured in the part's object space: the frame the
part is defined in.

- A PLACEMENT transform (an instance, a stamper copy, a joint pose) moves that
  frame, so it carries the grain with the geometry. A copy at twice the scale
  shows twice the grain; a `mirror` copy shows mirrored grain.
- A MODELLING operation inside the part's definition (`|> scale`, a boolean)
  makes new geometry in the same frame and leaves the grain alone, as a longer
  cut from the same stock would.

The alternative, measuring in scene space, was rejected: an instance's
appearance would then depend on where it sits, and an animated joint would make
its part's texture move across the surface, which would also force a bake per
pose against E-ANIM.

## The wall of a cut shows the grain of the solid that is cut (RULED 2026-12-31)

The user saw three pictures for each question and said "Grain improvements look good". The coordinating session relayed it.

- **A cut.** `∖` and `∩` make new surface inside the solid on their left. That surface shows the grain of this solid, also where the tool is a
  copy that a layout turned or a mirror made. It is what R13 says of a boolean: "as a longer cut from the same stock would".
  Before this, the wall read the texture space of the tool, and the pattern jumped at the edge of the cut.
- **A union.** Each piece keeps its own grain. Two mirrored halves keep the mirrored pattern (R13).
- **How a wall finds its solid.** A solid can hold copies with several texture spaces. Each flat face of the wall takes ONE space:
  the one that lies beside the greatest length of its rim. Between equal lengths it is the space of the piece that no combinator moved. A face of the
  wall with no face of the solid beside it takes the space of the walls beside it, in the same way.
- **Why one space for a flat face (2027-01-01).** The first build passed the space on from triangle to triangle. A cut through a block with turned
  pins then showed wedges of the grain of a pin in the area of the block, and the wedges moved with the triangulation. The x-ray of the IDE did not
  show them, and its pixel test found the difference. The pictures that the user saw hold no such case. The refinement is ours.
  Its limit: a flat cut across two flush pieces with different spaces shows the grain of one of them.
- A plain turn of a solid (`|> rotz(90°)`) is not part of this ruling. An evaluation comes first.

### `align` is a placement, so the grain goes along (2026-12-31)

The user said: "something that feels like it should work is combinators turning planks with end grain staying with the plank". Each
combinator did so already, but `place(fs) of { f: Frame -> plank |> align(f) }` did not: R18 names the pose of an instance, the seat of an
`attach` and the copy of a stamper, and not `align`. `align(frame)` puts a finished solid into a frame, as those three do, so its `Xf` has
the mark `place` too (AF-492). The words of the user are about combinators, and the reading
for `align` was ours. The user then saw the pictures and approved it (relayed by the coordinating session, 2026-12-31).

## `range:` remaps the pattern's [0,1] value; the grey defaults are a default range (RATIFIED by Alex 2026-10-18)

Ruling R14 on the texture-sort plan ([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md), §2.7). The cheatsheet says
`range:(lo,hi)` remaps the pattern's [0,1] output. All three implementations
apply it after the grey defaults instead, for `checker`, `grid`, `dots`,
`voronoi` and `wave` with no colours, so an authored `(0.22, 0.4)` gives about
0.25 to 0.36, inverted. The cheatsheet's meaning wins, because authors wrote
their ranges against it.

The grey defaults become a DEFAULT RANGE: `(0.75, 0.18)` for those five
patterns and `(0, 1)` for `noise` and `gradient`. `mix(0.75, 0.18, p)` equals
`remap(p, 0.75, 0.18)`, so a colourless leaf with no `range:` keeps its exact
look, and only leaves that state a `range:` change. Step 0 of the plan fixes
the code and re-baselines those assets as one reviewed change.

## An image leaf owns its decode; the checker infers it per file (RATIFIED by Alex 2026-10-18)

Ruling R15 on the texture-sort plan ([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md), §2.6). The plan's first draft let
the slot choose the decode, so one named image denoted two functions (byte 128
reads ≈ 0.216 through sRGB and ≈ 0.502 as data). Decoding is not linear, so no
later law could repair that. The PR #9 design review found it.

The decode (`srgb` or `linear`) is a property of the leaf. When the author does
not state it, the checker infers it from the leaf's uses in its own file: all
colour uses give `srgb`, all scalar uses give `linear`, and mixed uses are an
error that names the setting. An image with no use in its own file defaults to
`srgb`. A scalar use of such a DEFAULTED leaf in an importing file is an error
that names the setting at the library (amended 2026-10-19, after the second PR
#9 review round: as a warning, moving a working `linear` image into a library
would change its pixels with only a `W-`).
The inference is per file so that a library's value never changes meaning with
its importer. The alternative, `srgb` everywhere plus a lint on every scalar
use, was rejected because it forces a declaration on every roughness map.

## IR 4.0 is ONE release commit (RATIFIED by Alex 2026-10-19)

Ruling R16 on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md), §8).
`spec/aitna_asset_ir.md` says a reader accepts any minor of its own major. So
once a 4.0 reader exists, a later incompatible change under 4.x would be
misread silently: an unknown `TexOp` refused, a new `decode` field ignored, a
`null` channel misread. That is the failure the major bump exists to prevent.

So every incompatible wire change of the texture thread ships in one commit,
the first 4.0 emission: the `colour` key rename, the `TexOp` node, the image
leaf's `decode` and `filter` fields, and nullable material channels. Both
producers emit 3.x until that commit; earlier work stays behind a development
switch that is off by default, and the wire goldens re-gold once, in that
commit. After 4.0, a later incompatible addition takes a new major, unless a
must-understand header list (plan R17, open) is ratified first.

The alternatives were separate majors per release, or unpublished intermediate
revisions with a compatibility matrix. One boundary is simpler, and it gives a
porter one contract to implement.

## A placement transform carries a mark; the mapping reads the texture-space position (RATIFIED by Alex 2026-10-19)

Ruling R18 on the texture-sort plan
([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md), §12.1).
R13 needs a realizer to tell a placement transform from a modelling
transform. The step 1 survey found that the IR writes both as the same `Xf`,
and both realizers bake both into the vertices before the mapping reads them.

The evaluators mark each `Xf` they make for a placement (the instance pose,
the attach seat, the stamper copy) with `"place": true` on the wire. A
realizer walks the geometry with two matrices: `M`, the full transform, and
`M_tex`, which skips every marked `Xf`. Each vertex gets its position `M·p`
and a texture-space position `p_tex = M_tex·p`. Every mapping (the box
projection, the chart fit, the metric extent `E`) reads `p_tex`. The mark
ships in the 4.0 release commit (R16), so the wire goldens re-gold once.

The alternative, a separate placement node, was rejected: it changes the
geometry tree that every consumer walks, and the mark is a one-field addition
that a reader which ignores it renders as before.

## The step 1 spellings, the explicit `∅`, and the 4.0 build order (RATIFIED by Alex 2026-10-19)

From the texture-sort plan, §0:
- An image leaf states its decode as `decode: srgb` or `decode: linear`, and
  its reconstruction filter as `filter: linear` (the default) or
  `filter: nearest`.
- The raw pattern field is `pattern(<kind>, scale: …)` or
  `pattern(<kind>, pitch: …)`. It denotes the pattern's raw `[0,1]` value.
- An author omits a material channel to get `∅`. No source spelling for `∅`
  exists until a consumer needs one (R8).
- The five 4.0 wire changes land behind a development switch that is off by
  default. The release commit turns it on and re-golds the wire goldens, as a
  separate commit for review.

Each spelling may change in review; the rename then is a codemod.

## `W-ZFIGHT` answers with an exact gap from the denotation and a visibility model from a render target (DIRECTION RATIFIED by Alex 2026-10-19)

The question `W-ZFIGHT` answers is "will this model show z-fight artifacts in
the renderer I target". The answer has two owners. The denotation owns the
gap: how far apart two co-facing surfaces are. The render target owns the
threshold: the smallest separation it resolves at a view distance, including
the precision of the exported positions. The rule before this decision decided
coincidence on realized mesh floats and had no consumer model. Failure 1
(`test_geo.py`, `ZF_DECAL`, fixed by #13) and failure 2 (the radial seeds)
show that no rule that reads only the mesh can answer the question.

The decision: the exact layer computes the gap from each face's GENERATING
plane. That is the prim's face plane, mapped by the placing operations, and
the exact layer never fits a plane to vertices. Each comparison ends EQUAL,
APART with a proved interval, or UNDECIDED with a stated bound. The exact
layer reads no tolerance. A render target, a separate input from the GLB
consumer profile, supplies the visibility model. The advisory reports the gap
and the view distance beyond which the target stops resolving it. A face with
no generating plane carries inexact provenance and is reported as a
mesh-level comparison.

Not decided here: the number type, the exact value chain, plane provenance
through booleans, the render-target input, and the advisory text. Each is a
Part of `agent-plans/2026-10-19-zfight-visibility-precision.md` and is
ratified on its own. Until Part 5 ships, the interim rule ("W-ZFIGHT
coplanarity is an exact predicate") stays in force.

**Ruled with it: the within-part rule does not change until it is designed
(Alex, 2026-10-19).** The plan's Part 0.2 (positive in-plane overlap area
inside one part) was measured on the corpus. It catches the radial fixtures
(40/40) and finds real overlaps today's identity test misses (`kerb_stripes`,
`orbital_ring`, `studded_plate`, `console`'s lenses). It also fires on boolean
residue with overlap areas from `1e-33` to `2.3e-8`, which only a tolerance
could separate from real overlap, and it costs about 23 times more over the
corpus. So the rule is BLOCKED until it is designed to meet the goal of a
useful authoring lint. The four radial `test_geo.py` seeds stay red until then.
Since 2027-01-01 `test_geo.py` lists them as known (`KNOWN_DEGENERATE`): the suite runs each day, and it is red
for a new case and for one of the four that is right again.

## The value layer is EXACT; a float is a lowering (DIRECTION RATIFIED by Alex 2026-10-20)

A numeric value in the language is its exact design value: a rational, an
element of the number field of the `W-ZFIGHT` plan's algebraic tier, or an
explicitly INEXACT value where no exact form exists (a sample, a solve, a
quantity read from a realized mesh). The evaluator computes with exact values.
A float appears only when a backend LOWERS the denotation: the realizer, the
GLB writer, the renderer. Every lowering rounds the same exact value once, so
two kernels that lower the same denotation store the same float.

**Why.** The denotation is renderer-agnostic. A float is a property of one
consumer's arithmetic, not of the form the program denotes, so a value layer
that computes in f64 puts a backend's rounding inside the denotation. The same
principle is ratified for curves ("The language denotes the EXACT curve —
sampling is a realizer act"); this entry applies it to every number. It is the
long-term direction of the language.

**Chosen over** (`agent-plans/2026-10-19-zfight-visibility-precision.md`,
Part 2, Q10): an exact SHADOW beside an f64 value layer, which keeps the
kernels' f64 path noise and can only REPORT a discrete operation that decides
differently from the design value; folding exact values from the AST at review
time, which is a third interpreter that cannot see through instancing; and a
separate exact evaluator, which doubles the evaluators in each kernel.

**Consequences, each measured or ratified on its own.** A discrete operation
(`floor`, `round`, a count, a comparison, `where`) decides on the exact value,
so a program whose f64 arithmetic decided differently changes meaning; the
corpus count of such ties is measured before implementation. Lowering from
exact values changes the bits of most goldens once, as one deliberate regold.
The cost of exact evaluation is measured before implementation. The first
scope is the algebraic tier (literals, constants, field arithmetic, transform
parameters, prim sizes, ring and radial steps); everything else is an explicit
INEXACT value until it moves into an exact tier.

## Rulings on the exact value layer and the `W-ZFIGHT` inputs (RATIFIED by Alex 2026-10-20)

These rule open questions of `agent-plans/2026-10-19-zfight-visibility-precision.md`
(§F). The plan keeps the evidence; this entry keeps the rulings.

- **Q7, a tie in the migration.** A program whose f64 arithmetic decided
  differently from the exact value changes meaning. The regold commit lists
  each such change. No advisory reports it. **Why:** the corpus has no
  language-level tie, its three internal ties each move toward the documented
  intent (§J.4), and the repo has no outside authors yet. An advisory would
  keep the f64 decision path alive in both kernels, which is the path the
  exact value layer removes.
- **Q12, inexact by design.** A computation over realized mesh data (a loop
  per vertex or per triangle, such as the relief arrangement) is a LOWERING.
  It computes in floats and decides exactly on those floats, as §C.6 already
  does. Where a decision inside it has a documented intent (the equal-area
  "ties go to the later span" rule), that decision uses a float filter in
  front of an exact predicate. **Why:** the line follows "a float is a
  lowering", and §J.4 puts 9.4× of the rational cost inside such loops.
- **Q9, `param_values`.** A parameter value crosses the API as a rational
  STRING, the same encoding as the IR wire's `rat` node. This change is part
  of the plan's Part 2, not a later change. **Why:** a JSON number is an f64,
  so a slider value of `0.1` would otherwise need a rule to recover the
  author's decimal.
- **Q9, frames.** A frame read from a realized mesh is INEXACT. A frame that
  the IR names by an exact reference stays exact: an `@` anchor on a prim face,
  for example, resolves from the exact prim parameters and the exact `Xf`
  chain, not from the mesh.
- **Q9, an undecidable discrete operation.** When a discrete operation gets a
  constructive value it cannot decide (a value above the degree ceiling, or a
  constructive value within `p` of the decision point), it decides on the f64
  lowering of that value, as it does for an INEXACT operand.
- **Q2, the constants.** The evaluation precision is `p = 2⁻⁶⁴`, absolute. The
  degree ceiling is 512, provisional. The depth cap on a constructive tree is a
  normative node count, the same in both kernels; Part 1 sets its value. With
  no render target, the review reports a pair that fires on at least one
  built-in target, and names that target. **Why:** with `p = 2⁻⁶⁴` the
  validation `near < 2p · 2ᵇ` refuses no realistic target. A value above the
  ceiling goes to the constructive tier, which still proves `APART`, so the
  ceiling changes the precision of a message, not its verdict. The report floor
  then comes from the target table and is not a free constant. The
  measurements that can revise the ceiling are parked in DEFERRED.
- **Q3, the render target is a setting of the IDE and the CLI, never source.**
  The denotation is renderer-agnostic, so no source names a renderer. **An
  export records the settings that made it:** the render target, the export
  profile and the other export settings go into the export file as metadata
  (in a GLB, the `extras` of `asset`). A format with no metadata field carries
  them in a comment. The built-in targets and the default maximum view
  distance stay open.
- **Q4, intentional coplanarity is IMPLICIT in the authoring constructs.** An
  author does not declare an intentional coplanar layer. The constructs that
  imply coplanar geometry already carry the author's intent, and the compiler
  resolves each one to a correct output:
  - a mount seats by the seating-depth law, so the seated part does not lie
    coplanar with its host;
  - `emboss` and `engrave` raise or sink a relief by an authored depth;
  - a flush decal is painted into the host's material, in source order, and
    has no geometry of its own (operational semantics §3.9).

  `W-ZFIGHT` therefore reports coplanarity that NO construct explains: two
  parts that the author placed into one plane by hand. Where a construct
  implies an order but its realization still leaves co-facing coplanar faces,
  that is a defect of the compiler, and the construct's own advisory reports
  it (for example `I-SEAT-APPROX` when the depth law declines). **Why:** a
  declaration would make the author restate an intent that the construct
  already states. A hidden offset is the ambiguous authoring §A reports.

**Second round (Alex, 2026-10-20).**

- **Q3, the rest.** The built-in targets are NAMED consumers: Unreal, Unity,
  Blender (EEVEE and Cycles), Maya (the viewport and Arnold), and the web.
  **Why:** an author knows which engine renders the asset, not its depth
  format. A consumer whose defaults differ by pipeline gets one target per
  pipeline. Each target's parameters are measured or read from the consumer's
  documentation, with the source recorded. The default maximum view distance
  is the distance where the asset's extent covers less than one pixel, from the
  target's resolution and field of view: past it, no z-fight is visible.
- **Q8, `θ_max`.** No free constant. A nearly parallel pair with an overlap
  diameter `L` at angle `θ` is a candidate only if `L · sin θ ≤ Δ_T(z_max)`.
  With no target, the built-in targets give the bound.
- **Q9, the rest.** The exact layer reads the rest pose. The library IR carries
  the exact `Xf` chain. A constructive tree keeps its construction order, with
  no normalization beyond the algebraic tier: IR Invariant 4 needs
  determinism, not a canonical form, and equality of constructive values is
  not decidable anyway.
- **Q5, curved coincident walls.** Parked in DEFERRED; the trigger is a corpus
  count of equal-radius coaxial walls above zero.
- **Q6, angle units.** `turns(q)` is ratified as the ASCII twin of `deg`.
  **The `◌` suffix (U+25CC) is ratified too** (Alex: the two probe rounds of
  §G.1 and §G.2 measured it enough). `°` and `◌` are glued POSTFIX unit
  operators: the operand is a `NUM` or a parenthesized expression; they bind
  tighter than every binary operator and prefix `-`; a unit operator in a
  divisor is an error (`1/7◌`, with the message suggesting `(1/7)◌`); a name
  operand is refused (`frac◌`); the lexer takes one suffix code point. The
  canonical exact value is turns: `q°` is `q/360` turns. **Why `◌`:** a whole
  circle with nothing marked reads as one full turn, it shows no direction
  (a `mirror` cannot make it wrong), it is a base character that never
  combines with the character before it, and `turns(q)` covers an
  environment whose font lacks it. BUILT 2026-12-27: GRAMMAR_SPEC §1.3, §3.6,
  §4, §6 and §9.1, the three parsers, both checkers and both evaluators, and
  `cospi`/`sinpi` in the `fmath` golden. **The divisor error is the checker's
  (`E-UNIT-DIV`), not the grammar's:** `1/7◌` is the complete tree `1/(7◌)`, so
  a refusal in the grammar is error-forcing (GRAMMAR_SPEC §9.1). It covers a
  unit at ANY depth of the right operand of `/`, a call argument included
  (`1/cos(30°)`), because the ruling says "anywhere in a divisor". The function
  spelling (`1/cos(deg(30))`) stays legal, and the message names it. The
  `aitna-eval` round on the full cheatsheet (the plan's §G.2) is still to do.
- **Q11, the within-part rule: the direction only.** First, overlaps between
  the instances of one instancing operator, decided from the exact instance
  transforms; later, pairs from distinct generating planes. Boolean residue
  shares its operand's plane, so neither step needs a tolerance. Part 0.2
  stays BLOCKED until the rule is designed.
- **Part 3, plane provenance: the direction only.** Rust carries a plane id
  per triangle through the kernel if the kernel keeps a reference from each
  output triangle to its input triangle. Blender tests each output face against
  the candidate planes within the stated realizer error. Otherwise the face is
  INEXACT, and the review says so.
- **The uniform f32 quantization ruling** is deferred to Part 2: the review
  reads exact planes, so the final mesh precision touches only the in-plane
  region residue. Re-measure the `mixed-precision` class first.
- **The Rust comparison gap** closes in Part 2: a comparison is a discrete
  operation on an exact value, and `eval_bin` evaluates it as the reference
  does.

## The exact value layer's wire form and its frames (RULED by Alex 2026-10-21)

These rule the three questions the `W-ZFIGHT` Part 2 build opened
(`agent-plans/2026-10-19-zfight-visibility-precision.md` §F, Q13 to Q15).

- **Q13, an inexact value on the 6.0 wire is a bare JSON number.** The
  `inexact` node leaves the closed node set. **Why:** no exact expression can
  hold an inexact leaf (an operation with an inexact operand is inexact), so a
  tagged `["inexact", f]` would stand only where a bare number already says the
  same. A reader tells the two apart by the JSON type: a number is an f64, a
  list headed by a node name is exact.
- **Q14, one canonical form: a value is written in its smallest field.** Before
  a producer writes an irrational value, it reduces each coefficient to the
  smallest field of the family that holds it, so equal values write equal
  bytes whatever field they were computed in. **Why:** the 6.0 wire must not
  depend on the construction path of a value, and Part 5 needs the same
  reduction to hash a plane.
- **Q15, a frame the IR names exactly stays exact.** First the stamp `Frame`
  binder (its matrix is exact already), then `@` on a prim face (the exact
  bounds of the prim through the exact `Xf` chain). **Why:** ruling Q9 says so,
  and the rotation-pivot law ("byte-identical to the manual spelling") then
  holds on the 6.0 wire, not on the lowering only.
- **Q16 (RULED by Alex 2026-10-22), a joint's exact pivot, axis and rest go
  BESIDE the f64 fields,** in a record `x`, and the fields hold the lowering.
  The same rule holds for an `axis` or `frame` anchor node. **Why:** the
  lowering is unique (correctly rounded), so every rig consumer, the IDE's
  JavaScript pose port among them, reads one f64 and needs no exact reader.
  The consumers that need the exact value (the review, a later `W-ZFIGHT`
  Part) read the record. It is the pattern the `Xf` already uses: the exact
  chain beside one rounded matrix. The cost is the bytes of the record.

## The texture maps take a FIELD first; a constant is refused (RATIFIED by Alex 2026-10-21)

`smoothstep(t, lo, hi)`, `clamp(t, lo, hi)` and `remap(t, lo, hi)` are scalar
maps lifted point by point over a field. The first argument is the field, and
the result has its sort. A number or an `(r, g, b)` colour in first position is
`E-SORT` in both checkers (`_inf_tex_fn`, `infer_tex_fn`), and both evaluators
raise the same refusal (`_tex_fn`, `tex_head`).

- **Why the constant is refused.** The map of one value is a constant, so the
  call does no work. A number that varies already has a construct that owns
  its variation: a `param` declares its domain (a `remap` over a param is a
  linked-parameter problem, one driver for several values), and an animated
  value takes an Ease. The scalar spellings stay available: `min(max(x, lo),
  hi)` and `lo + (hi - lo) * x`.
- **Why the field stays first.** Every surveyed tool puts the value first for
  `clamp` and for remap (`fit` in VEX, Map Range in Blender, Remap in Unity and
  Unreal). For `smoothstep`, the shading languages put the edges first (GLSL,
  HLSL, OSL, Metal, WGSL, VEX `smooth`, Godot); Blender's Map Range in Smooth
  Step mode puts the value first. One rule for the three maps, the Ease
  `remap(e, lo, hi)` and the pipe form `t |> smoothstep(lo, hi)` outweighs the
  habit for one function.
- **What the refusal buys.** With a constant refused, the GLSL order
  `smoothstep(0.4, 0.6, t)` is an error for every `t`: a number first is
  `E-SORT`, and a texture in a bound is `E-SORT`. Accepting numbers would let an
  all-number GLSL-order call check clean with the wrong value.
- **The same lift over time (shipped 2026-10-21).** `clamp(e, lo, hi)` and
  `smoothstep(e, lo, hi)` on an Ease join `remap(e, lo, hi)`: the sort of the
  first argument selects the lift in both checkers (`_inf_ease_map`,
  `infer_ease_map`), and the curves are `easing.clamp` / `easing.smoothstep` in
  both kernels. An Ease crosses the wire as a label (`ChannelRec.ease`), and
  every consumer samples the curve before the wire, so the IR does not change.
  Opsem §9.2 holds the denotation.

**Amended 2026-12-29 (ruled by Alex): the three maps take a number too.** A closure of a position binds
a number, `scale: { s -> smoothstep(s, 0, 0.12) }`, and the call then does work. `clamp` keeps the
sort of its value. The danger that this entry names is real, so `smoothstep(0, 0.12, s)` is `E-ARG`: a
literal value with a bound that is no literal. A colour in first position stays `E-SORT`.

## `W-SHADOW-HEAD` fires on a capture, not on a name match (RATIFIED by Alex 2026-10-21)

> **Superseded in part the same day** by "A callable binding may not take a
> head's name" (below). The part that stands: a NON-callable binding named after
> a head captures nothing and gets no diagnostic. The part that goes: a callable
> binding no longer captures the head with a warning. It is `E-SHADOW-HEAD`, and
> `W-SHADOW-HEAD` no longer exists.

The lint fires on a binding exactly when the binding captures an operation head
(`checker.py::_shadow_head`, `sem.rs::flag_binding_shadows`). Two forms capture:
a `fn` (a call `h(…)` runs it) and a file-scope `shape` (a call `h(…)` instances
it). The message names which, identically in both kernels.

- **Why only these two.** In call position only a callable binding can replace
  the built-in. Both evaluators try a shape call first and a user `fn` next
  (`call()` → `_resolved_subshape_call`, `_maybe_fn`). A `part`, `let`, param,
  anchor or fn argument is not callable, so `hull(…)` beside `part hull` is
  still the built-in. The old message, "`hull` reads as a call to that head",
  was false for these forms.
- **What it cost.** Three of ten r49/r50 assets renamed a `part cap` for no
  effect, and `beam_scanner` and `gantry_dolly` warned on `anchor clamp`. The
  rename also hid a real resolution defect (RESEARCH, the `part cap` entry).
  The corpus `W_EXPECT` drops seven rows, all non-captures; no corpus asset has a
  `fn` or `shape` named after a head.
- **Not covered.** A value binding named after an easing family (`let linear`,
  `let quad`) captures the bare easing word (`ease: linear`) in both kernels.
  That is a capture of a value, not of a head, and no lint names it yet
  (RESEARCH, the capture survey entry). Resolved by the entry below: the
  easing word is symbol-blind in an Ease position.

## A callable binding may not take a head's name (RATIFIED by Alex 2026-10-21)

A CALLABLE binding named after an operation head is `E-SHADOW-HEAD`, an error at
its binding site in both checkers (`checker.py::_shadow_head` and its value twins,
`sem.rs::flag_binding_shadows` and twins). Both evaluators refuse the same
bindings with the same message (`vocab.shadow_head_msg`, `sem::shadow_head_msg`).
This SUPERSEDES the declared-wins-for-callables part of the `W-SHADOW-HEAD`
entry above. A non-callable binding keeps a head's name with no diagnostic, as
that entry ruled. The head set is `vocab.OPERATOR_HEADS` = `sem.rs::OPERATOR_HEADS`
(`run_tests.py` compares them; Rust lacked `chain` until this change).

- **Why.** The capture survey (RESEARCH, "Which binding captures a head") found
  that every checker/evaluator split it left open exists only because a `fn` or
  `shape` can take a head's name: a pipe runs the built-in while a call runs the
  fn; a finish target reads the selector while a mount runs `fn cap`; a fn passed
  as a value runs in one evaluator and not the other; a Rust stamp ignores `fn
  ring`. No corpus asset and no `aitna/assets/lib` module has a callable named
  after a head (swept before the change), so the rule removes the splits and
  costs no program.
- **The callable forms.** A `fn` at any scope and a file-scope `shape` (the
  declarations); a `let` whose value is a fn, directly or through another `let`;
  a fn parameter that receives a fn at a call; a `map` closure binder over a list
  literal of fns (the values). The Python evaluator calls through each one
  (`_maybe_fn` reads a `FnVal`). A library callable is refused in the library,
  and the importer sees `E-IMPORT`: the rule is HARD, so it does not stop at the
  import boundary as the warnings do.
- **The evaluators.** `evaluator.py::_refuse_callable_head` and
  `eval.rs::refuse_callable_head` raise `E-SHADOW-HEAD: <message>`. The Python
  evaluator refuses a `fn`/`shape` declaration when it builds a scope
  (`Env.__init__`, `_ev_Block`), a fn value when a `let` or a parameter takes it
  (`_resolve_def`, `call_fn`), and a binder holding one at a call or a pipe
  (`_maybe_fn`, `apply_transform`). The Rust compile refuses a declaration before
  any part evaluates (`refuse_callable_decls`), and `eval_call`,
  `apply_transform` and `call_user_fn` refuse at a use
  (`refuse_callable_shadow`). The Rust evaluator has no fn value, so it reads the
  syntax (`Env::fn_valued`). One form keeps another refusal there: a list of fn
  names does not evaluate at all (`cannot evaluate List`), so the closure-binder
  form fails before a binder exists. The Rust `maybe_fn(name).is_none()` guard on the
  `grid`/`linear`/`ring`/`radial` stamp path is deleted: no user fn can have
  those names now.
- **Kept.** The checker's DECLARED-WINS typing of a call (`_head_shadowed`)
  stays: after the refusal, the check types the program as written, so one error
  at the binding does not cascade into sort errors at each call. The evaluators'
  `_maybe_fn`-before-builtins order stays, because a fn named after a NON-head
  word (`fn sin`) still shadows it.
- **The forward-compatibility cost.** A new head can now break a program that has
  a fn of that name, at the check (GRAMMAR_SPEC §1.4 says so). A release that
  adds a head sweeps the corpus for a callable of the name.

### Easing words are symbol-blind in an Ease position (RATIFIED by Alex 2026-10-21)

An easing-family word at an Ease position names its curve whatever binding has
its name: the root of an `ease:` value and, inside it, the base of a variant
view, the Ease operand(s) of `reverse`/`remap`/`clamp`/`smoothstep`/`then`, and
the subject of a pipe into one of the maps (`easing.py::ease_position_words`,
`anim.rs::ease_position_words`). Before, `let quad = 0.3` made `ease: quad.out`
an `E-SORT` in both checkers and an absent ease in the Python evaluator.

- **A `let` hop is not an Ease position.** `ease: tame` reads `tame`, and
  `tame`'s value scopes as usual. So the rule is local to the `ease:` syntax, and
  `clamp(linear, …)` in a material channel still reads a texture named `linear`.
  The Rust evaluator read the family first through EVERY hop
  (`anim::eval_ease`); it now does so at an Ease position only
  (`eval_ease_at`), and reads a binding first below a hop, as the reference does.
- **The binding gets a warning only where it loses.** `W-EASE-WORD` fires at an
  easing word in an Ease position when a binding of that name is in scope: the
  binding exists and the word does not read it. A binding of an easing name that
  no `ease:` reads (`gauge_pod`'s `anchor back`) gets nothing — a warning at
  every such binding would flag names that have no conflict. The binding-site
  form (warn on every `let quad`) was rejected for that reason.
- **The pipe hint.** `ease: back.out |> clamp(0, 1)` stays `E-PARSE` (a clause
  value is one operand), and both parsers name the two spellings that parse:
  `ease: (back.out |> clamp(0, 1))` and `ease: clamp(back.out, 0, 1)`
  (`parser_postfreeze.pipe_after_clause_msg`, `parser.rs::PipeAfterClause`).

## Composed surface appearance: a channel reads the surface sample (RATIFIED by Alex 2026-10-21)

The render-parity measurement (`tools/render_parity_REPORT.md`) found that 12 of
14 textured assets render visibly different in the Blender reference and in the
GLB. The causes are the projection (Blender's 3-D `Generated` coordinate against
`texbake::box_project`) and the pattern function (Blender's nodes against
`texbake::sample`). The bake size makes no visible difference at 4× zoom. Alex
ruled S1–S11 of `agent-plans/2026-10-21-composed-surface-appearance.md` (§13)
as proposed. The plan holds the reasons; this entry is the record.

- **S1.** A procedural leaf takes its coordinate from the finish. Under
  `uv:box`, `generated` and `triplanar` it is SOLID: a function of object-space
  position. Under `uv:chart` and on a decal it is 2-D.
- **S2 (amends R2 of the texture-sort plan).** A channel is a function of the
  surface SAMPLE `σ(x) = (pos, uv, n, g₁, …)`. Each leaf reads one view, and the
  finish supplies the sample once, at the root. The domain facet is the set of
  views a tree reads.
- **S3.** A leaf may name its own coordinate with `uv:`, including `uv:solid`.
- **S4.** A solid leaf takes `frame:` (a `Frame`). A directional pattern varies
  along the frame's normal. The default frame has normal `+X`, so today's
  direction does not change. (Since 2026-12-31 a leaf on a mark takes it too: "A mark wears with
  the paint below it".)
- **S5.** Three tiers: kernels on the wire, each with ONE Aitna-owned normative
  definition (not Blender's GPL code); a library in Aitna source; author code.
- **S6.** A standard library under a language-owned import root, versioned with
  the language, with a sample golden per entry. A blind-author eval round on
  Sonnet sets the parameter names before they freeze.
- **S7.** Geometry fields of classes G0 (pointwise), G1 (differential) and G2
  (feature distance) now: per part, at the rest pose, from the denoted edges,
  each with a length scale. G3 (visibility) waits for an asset.
- **S8.** Material `mix` and `layer` ship now (R7 and milestone L). Every
  channel mixes linearly, `ior` included.
- **S9.** The new wire constructs join IR 6.0 with `W-ZFIGHT` Part 2 if Part 2
  is not yet released when they are ready; otherwise they take the next major.
- **S10.** The GLB bakes per part on a unique unwrap. The Blender reference
  bakes the same raster. Procedural zoom in Blender is a later, optional port.
- **S11.** The pointful block reads every view of the sample. Its spelling is a
  separate ruling (texture-sort plan step 3).

## A sheet winds to its FRONT, and a sheet op grows along the front (RATIFIED by Alex 2026-10-21)

The front of a revolved open sheet is `∂p₁ × ∂p₂` (op-sem §3.4), where `p₁` is the
sweep angle, right-hand about +Z, and `p₂` is the meridian parameter. Both
realizers now wind an open lathe that way: `θ̂ × ∂meridian`, whatever the sign of
the angle. An upward meridian faces outward. A downward meridian faces inward.
A CLOSED lathe is a solid and winds outward (RESEARCH, "A revolved solid winds
OUTWARD").

- **A sheet op grows along the front.** `thicken`, `extrude` of a sheet, `offset`
  of a curved sheet and `shell` of a sheet move the surface along the front
  normal by the signed value. A positive value grows to the front. A negative
  value grows to the back. The author who wants inward growth writes a negative
  value. The sign belongs to the source, not to the winding of one backend.
- **Why not keep the SCREW winding.** The SCREW winding is the opposite of the
  spec front for a positive angle. A rule that holds in the spec and fails in the
  realizer is a defect in the realizer. A sheet op then grows to a different side
  in the two backends of a port that follows the spec, which the differential
  would not catch.
- **The cost.** A thickened open lathe that grew inward before the change grows
  outward now. Three corpus assets and four `thicken` calls carried the old side:
  `revolve_seat_probe` (two), `facing_probe` and `dish_sensor_bowl_v2`. Each source
  now writes the negative value, so the asset keeps its shape (TECH_DEBT
  and the commit that regolds them hold the table).

## The live-edit pipeline target and order (RATIFIED by Alex 2026-10-22)

Alex ruled P1–P5 of `agent-plans/2026-10-22-live-edit-pipeline.md` (§8). The
plan holds the reasons.

- **P1 (amended).** The target is a new render less than 1 s after an edit, at
  the 95th percentile of the corpus, in the IDE's wasm build, timed from the
  END of the edit debounce to the first frame of the new mesh. The debounce is
  UX timing, outside the target. The reference machine is the self-hosted
  runner `phobos` (`zebes` is the alternative). Heavy classes (SDF meshing,
  large bakes) get their own stated budgets.
- **P2.** Analysis runs beside the render on ONE exact arithmetic. The
  lowering rounds each exact value once; there is no second float arithmetic.
- **P3.** A blocking defect found after the render started: the live preview
  keeps the last good render and marks it stale; a file export is withheld.
- **P4.** Parallelism uses a pool of workers first; wasm threads only where the
  host can set cross-origin isolation headers.
- **P5.** The order: instrument and ratchet, cheap wins, caches at the stage
  boundaries, the worker pool, the heavy kernels, then query-based
  incremental compilation only if the target is still missed. A cached or
  parallel build equals a clean serial build bit for bit.

## Rulings on `W-ZFIGHT` Part 3, plane provenance (RATIFIED by Alex 2026-10-22)

Alex approved the recommendations of Q17 to Q25 in
`agent-plans/2026-10-19-zfight-visibility-precision.md` (§F, design in §K).
The plan holds the reasons.

- **Q17.** A kernel coplanar face that holds two exact planes gets one MERGED
  record of candidate planes, and the review resolves each triangle against
  them. The face is not split, so the kernel output does not change.
- **Q18.** The side facets of `cyl`, `cone`, `sphere` and a full `revolve`
  carry exact planes in `Q(ζ_N)` of the segment count, flagged as facets.
  Different tessellations stay parked with Q5.
- **Q19.** The realizer lowers each RATIONAL leaf vertex once from its exact
  value first; the cost of irrational vertices is measured before they follow.
- **Q20.** The in-plane region is decided exactly for exact leaf polygons.
  Elsewhere an overlap narrower than the stated realizer error (Q24) does not
  fire and is reported as mesh-level.
- **Q21.** The Blender reference stamps the plane at the leaf (`aitna_plane`)
  and verifies it at review time.
- **Q22.** The `align_z` near-vertical snap is a defect: it is made exact in
  both kernels, with its own regold, before strut cap planes are built.
- **Q23.** The second sheet of an `extrude` or `shell` gets its own plane
  record; `prov` does not change.
- **Q24.** The stated realizer error is, in Rust, the kernel export tolerance
  plus one f32 step, and in Blender, the `_clean_coincident` weld radius plus
  one f32 step.
- **Q25.** The slice that carries planes through the kernel lands with or after
  the Part 0.2 exposure test, so a sealed cavity does not become a Rust false
  positive.

## A clip bakes under the build's current param values (RATIFIED by Alex 2026-10-24)

Alex ruled it a defect that the animation keys ignored the IDE's slider values
(PR #42). The rule is in `spec/aitna_operational_semantics.md` §9.3: a baked
clip, a tracks table and a material clip bind the build's current param
values, then the channel at the key value. The channel wins over a build value
for the same name. A build that states no value, such as the CLI, binds the
defaults. The reason: the clip must describe the design that the build
realizes. A slider value that does not reach the keys makes the exported
animation belong to a different design than the one on screen.

## The fixed wasm budget is replaced by a size ratchet (RATIFIED by Alex 2026-10-25)

Ruling Q-f of the realizer port set a soft budget of 1 MiB brotli for the IDE wasm bundle. The bundle sits at 1,241,766 B, and the first frame under 1 s at p95 has priority over the download size. A budget that is always exceeded guards nothing. The ratchet replaces it: `rust/aitna-wasm/wasm-size-baseline.json` holds the measured size, and `check-wasm-size.py` fails a build that grows by more than the larger of 1 % and 8 KiB. The same tree gives the same bytes, so the margin only has to absorb honest change, and a growth is then a reviewed number in the PR diff. A change of toolchain makes the sizes not comparable, so the check warns and does not fail.

## A non-planar quad splits at the first corner of its loop (RATIFIED by Alex, 2026-12-28)

A quad whose corners are not coplanar has no surface of its own. Each of its two
diagonals gives a different one. The Blender reference and the Rust realizer did
not always choose the same diagonal, so one program had two shapes. On an early
`night_runner` the volume of one part differed by 1.35e-4 relative, and a surface
distance by 1.6 mm.

**The rule, for both realizers.** The quad `[p0, p1, p2, p3]` splits on `p0–p2`.
If that diagonal folds the quad back on itself, it splits on `p1–p3`. "Folds" is
`(p1−p0)×(p2−p0) · (p3−p0)×(p2−p0) > 0`. The code is `realize.rs::quad_folds` and
`realize.py::_quad_folds`.

**Why this rule.** It is the rule that Blender already applies, in its tessellator
and in its EXACT boolean (RESEARCH, "Blender splits a quad at the first corner of
its loop"). Thus Rust moves to Blender, and the reference surfaces stay.

- It compares no lengths. A rule that takes the shorter diagonal must decide
  equal lengths, and each symmetric twisted loft has them. There f32 and f64
  noise would select the surface.
- The fold test can only flip on noise when the two normals are perpendicular.
  The nearest quad of the corpus has a cosine of 0.0038 between them, out of
  67 454 non-planar quads. A quad with three collinear corners also gives a dot
  product near zero, but it is planar, so both splits give the same surface.
- A reversal that keeps the first corner keeps the diagonal. So a mirrored part
  has the mirrored surface.
- A concave planar quad folds on its outside diagonal, so it needs no other case.

**The cost: the loop is part of the contract.** A loop that starts one corner later
gives the other surface. Two constructors make non-planar quads, and each states
its loop:

- `sweep`: the wall quad is `[a[p], a[q], b[q], b[p]]`, with `p → q` along the
  profile loop. `_profile_loops` / `profile_loops` fix the direction of that loop.
  A prim walks its vertex indexes down for `disc`, `ngon` and the inner rim of an
  `annulus`, and up for the rest. Any other region follows its face winding.
- `loft`: the band quad is the one of `bmesh.ops.bridge_loops`, `[b, b_next,
  a_next, a]`. `realize.rs::bridge_rings` states the direction of the walk. The
  sheet between two OPEN paths does not use that operator. Its quad is
  `[a, a_next, b_next, b]` in both realizers, whatever the direction of the loft.

**A boolean must keep the diagonal.** The EXACT solver removes the diagonal of a
quad that it cuts. `realize.py::_split_twisted` makes that diagonal an edge of the
operand first.

**What we did not do.** Blender could emit triangles by the old Rust rule, or both
sides could take a new geometric rule. Both change the reference surfaces. We
measured the smallest such change, one winding-based direction for all profile
loops: it moved the metrics of parts in 36 assets. The rule above moved two.

`aitna/golden/quad_split.json` pins the rule. `rust/aitna-core/tests/quad_split.rs`
and `aitna/bpy/test_geo.py` read it.

## A loft through three or more sections is smooth; `ruled: true` is the straight one (2026-12-28)

Ruled by Alex. The design, its evidence and its build order are in
[agent-plans/2026-12-28-smooth-loft-and-surface-regions.md](agent-plans/2026-12-28-smooth-loft-and-surface-regions.md).
Step 3, `loft([…])`, is built (IR 7.0; op-sem §3.4).

- **`loft([a, b, c])` denotes one smooth surface through its sections.** At each
  fixed section parameter, the points of the sections are the control points of a
  `catmull`. `loft([a, b])` equals `loft(a, b)`, which stays ruled.
- **Why smooth is the default.** Open CASCADE, CadQuery and build123d smooth a loft
  by default and call the other choice `ruled`. An author who knows one of them
  reads our form correctly.
- **Why not a chain of two-section lofts.** The author must then choose a strip
  count, and an authored count is denotation, so no resolution setting refines it.
- **`skin` retires.** No corpus file uses it, and glTF uses the word for bone
  deformation.
- **The spacing is uniform**, as in `catmull`. Sections with equal piece counts pair
  piece by piece. The compiler first splits other sections at the arc-length
  fractions of each other's joints, so that every backend, a shader included,
  evaluates a closed form and needs no arc-length table.
- **A body panel is a region of one surface** (`S @ (a..b, c..d)`), so two panels
  agree along their shared line with no continuity constraint.

The paragraphs below record choices made while step 3 was built. Alex has not ruled
on them.

- **The wire carries the matched curves.** `LoftN.curves` holds the exact pieces after
  the split, in the frame of the node. The evaluator is the compiler of ruling P1, so a
  reader of the wire needs no arc length. `Path.pieces` is not on the wire, and only
  points could not say that a section is a curve.
- **The front of a closed tube is profile × ruling**, as for a sheet (plan §3.3). A
  solid faces outward.
- **`ruled:` takes the word `true` or `false`.** A computed value would let a parameter
  change the topology of the edges.

## The sections of a loft: rounded regions, any polygon, and an automatic start (2026-12-28)

Ruled by Alex: a loft supports rounded rectangles and arbitrary polygons as sections, and
sections with different starts line up automatically, if that does not change the model too
much. The rule is op-sem §3.4, "Closed sections line up". The wire does not change:
`LoftN.curves` carries the selected start and direction.

The choices below fulfil the ruling. Alex has not ruled on them one by one.

- **A whole circle always lines up.** A turned circle is the same curve, so its start is no
  intent of the author. `disc |> rotz(a)` beside a square gives one result for all `a`. An
  earlier form kept a circle that started up to 45° away, with a twist, and the wall jumped
  at 45°. No corpus asset and no golden depended on that window (measured 2026-12-28).
- **A section with corners keeps a small turn.** It moves only when the earlier test refused
  the list, so a deliberate twist stays. A section that turns through the limit of that test
  changes its corner there.
- **The misfit is an integral over exact curves**, so no sample count can change the
  start. For a whole circle the best start has a closed form. The other option was the
  quarters of the circle, and a square then keeps up to 45° of twist.
- **A section with corners starts at a corner.** Two outlines with the same number of
  corners then join corner to corner. The start is one of a finite set, so it changes at a
  tie. A rectangle that turns through half a corner step has two best starts, and no rule
  without memory avoids that.
- **The first section with a corner is the anchor**, and not the first section. A circle
  has no start of its own, so it adapts to its neighbours. The anchor keeps `u = 0` where
  the author put it.
- **`round(r)` of a region is an arc of radius `r`.** The `round` of a SOLID starts `r`
  from the edge (the setback) at every angle. The two agree at 90° and differ at other angles.
  A radius is what a 2-D fillet means in a CAD program.
- **`bevel` of a region has no effect**, so a loft takes the outline without it (the ruling
  "A `bevel` of a flat region is a warning" below). A `polygon` states a cut corner.
- **A boolean of regions stays `E-CAP`.** An exact outline needs the exact intersection of
  lines, arcs and cubics, and a rule for a result of two pieces.
- **`loft(a, b)` reads the rounded outline too**, so that the two forms agree. The realizer
  still aligns its two rings on their samples.

## `hull` takes any set of points, and the text decides if it is flat (2026-12-28)

**Status: RATIFIED (Alex, 2026-12-28).** Alex ruled that the rule for the sort is right, and
that `flat: true` must exist. The details of `flat:` below are choices of the
implementation. Alex asked for `hull` in the Rust kernel and over simple shapes: "It's
the convex hull of a set of points, and any object which is defined as simply a set of points
[...] you should be able to compute a hull." The normative text is op-sem §3.6.

- **Both forms work (RULED by Alex 2026-12-28):** "both forms of hull syntax should work."
  `hull(a, b)` is `hull([a, b])`, as `weld` takes loose operands or a group.
- **The rule for the sort.** `hull` gives a flat region when the program text shows that every
  item lies in one plane `z = c`, and a solid in every other case. The text shows it when each
  z is a number. So two discs side by side are a slot, and `extrude` takes it. Two discs at two
  heights are a cylinder. A height that is a `param` always makes a solid.
- **Why not the rule of `weld`.** `weld` and the 2-D booleans type all flat operands as a flat
  region, and the build refuses operands in different planes. That rule would refuse two discs
  at two heights, which is the first thing an author expects of `hull`.
- **Why the text, and not the values.** The sort must be known at check time. A sort that
  followed the values would change when a param reaches 0. A param never changes the sort here.
- **The build refuses the rest.** A flat point set that has the sort `Solid` is an error, and so
  are points on one line. Before, Blender gave a mesh with volume 0, or nothing at all.
- **What the rule does not see.** A flat region that comes in through a `Surface` parameter of a
  `fn`, an imported `fn`, or a tilted plane has no level, so its hull is a solid. The author
  writes `flat: true` there, or draws the slot in z = 0 and then moves the hull.
- **`flat:` states the sort.** `flat: true` gives a flat region in any plane, and the build
  refuses points that are not in one plane. `flat: false` gives a solid. The value is a word and
  not an expression, as in `ruled:` of `loft`, so a param never changes the sort. A solid and a
  `section` are refused with `flat: true` (DEFERRED, "`flat: true` of a `section`").
- **The front does not depend on the order of the items.** It has a positive z, as a `disc` has.
  A vertical plane has no such side, so the sign comes from y, and then from x.
- **One reader.** `aitna/level.py` and `rust/aitna-core/src/level.rs` read the text once, after
  the parse, and mark the operand. The checker reads the mark for the sort, and the evaluator
  reads it for the error. The evaluator does not know the types of the checker.
- **The kernel.** Rust uses `aitna-core/src/hull.rs`, the hull of `I-CARRY`, and not the hull of
  `manifold-rust`. It keeps the input points bit for bit, its answer does not depend on their
  order, and the browser bundle holds it already. The new step joins its triangles into planar
  facets. Blender uses `bmesh.ops.convex_hull`.
- **Shading.** The angle rule of 28° holds for a hull with a curved solid, a curved outline or
  a curved path (see "The shading normal is the normal of the denoted surface"). A hull of
  polygons and points has flat facets.
- **The wire does not change.** The Python codec of wire 7.0 writes the node `Hull` already. The
  loose points of a call are one `Path`.

## A geometry head refuses a wrong number of operands (2026-12-28)

Alex approved the fix of `hull(a, b)` (AF-94), so that no argument is ignored in silence. (He ruled
later that `hull(a, b)` is legal; see the entry above.) This change
applies the same rule to the geometry heads of `vocab.OPERANDS` (AF-96) and to the flat primitives and
paths (AF-97). Alex has not ruled on those one
by one.

The table `vocab.SIGNATURES` replaces `OPERANDS` ("Nothing is ignored", below).

- **One table** gives the fewest operands, the most, and the legal form that the message shows. The
  checker and the build raise one text, in both kernels.
- **The subject of a pipe is an operand**, because `x |> f(a)` is `f(x, a)`.
- **A named parameter is an operand** of a primitive or a path: `disc(1, radius: 2)` has two.
- **An optional value stays optional**: `thicken(s)`, `shell(s)`, `offset(s)`, `round(s)`,
  `revolve(p)` and `section(s)` keep their defaults. So `lo` counts operands and not settings.

## A `bevel` of a flat region is a warning, and the region stays (2026-12-28)

Ruled by Alex: a bevel of a flat shape "might just warn that it's doing nothing, and then maybe
recommend a round" (AF-95).

- **`W-BEVEL-FLAT` in both checkers, and no error.** The type and the value of the region do not
  change, so the program builds. The message recommends `round(r)` for the corners of the region,
  and `bevel` after `extrude` for the edges of the solid.
- **Before, the type became `Solid`.** So `quad(1) |> bevel(0.1) |> extrude(0.1)` and a `loft` of
  such a region were `E-SORT`, and a part with it was accepted in silence.
- **A cut count changes nothing.** `bevel(0.1, segments: 3)` of a region also has no effect.

`round(x, r)` and `bevel(x, r)` now build. The checker accepted the call form, because it reads
`x |> f(…)` as `f(x, …)`, and `offset(x, d)` always built. The same rule now holds for `move`,
`scale`, `rotx`/`roty`/`rotz`, `rotate` and `align`, which had the same defect.

## `round(r)` of a flat region is one exact outline for every reader (2026-12-28)

Ruled by Alex: `round` works everywhere on a flat shape (AF-90). The rule is op-sem §3.4,
"Rounded corners of a flat region". Alex has not ruled on the choices below one by one.

- **No exact outline is `E-CAP`.** Before, both kernels kept the sharp corners in silence.
  No corpus asset used `round` on a region (450 shapes measured), so no result is lost.
- **The wire does not change.** The `Bevel` node stays, and each reader asks `loft.rounded`
  for the outline. A lowering to a `polygon` of samples was the other option. It loses the
  arcs, so the walls get facets and a finer mesh has nothing to refine.
- **A region with no corner is its own result.** `disc |> round(r)` is that disc, and it can
  still be a charted mark. A second `round` finds no corner.
- **The chart takes the box of the rounded outline**, with the axes of the sharp region. A
  `quad` keeps its chart. The box of an `ngon` or a `polygon` can become smaller.
- **A region less holes rounds each contour.** The hole must be inside, and no contour can
  touch another one. The evaluator lowers it to a boolean of rounded regions. Every other
  boolean stays `E-CAP`: its corners are intersections of arcs, and an author who rounds each
  region first states which corners get the arc.
- **The proof of "touches no other contour" is a bound** on sampled outlines. So a gap below
  the sampling error (about 2e-3 of an arc radius) is refused, and never accepted by mistake.
- **A distributed charted mark refuses a rounded profile.** Its footprint is a `disc` or a
  `quad` (§3.9), and a rigid flat seat in its place would be a different thing.

## The shading normal is the normal of the denoted surface (2026-12-28)

**Status: RATIFIED by Alex 2026-12-28.** The table of the
constructors is in
[agent-plans/2026-12-28-smooth-normals.md](agent-plans/2026-12-28-smooth-normals.md) §2.

**The rule.** A realized mesh samples a surface. The shading normal at a corner of a
face is the unit normal of the surface that the program describes, at that corner, on
the piece of the surface that the face samples. It points to the side the face winds
to. A face of a flat piece has its own geometric normal.

**One definition.** `aitna-core/src/shade.rs` holds it, and `aitna/bpy/shade.py` is the
twin. The GLB `NORMAL`, the IDE and Blender read it. The planned `facing(…)` and
curvature fields (composed-surface-appearance plan §7) must read it as well. They are
not built.

**Smooth is a recorded fact, and sharp is the default.** A constructor records the
exact normals of the curved surface it samples. A face with no record is flat. So
`prism(32, …)` keeps 32 flat sides, and `cyl` is round at every segment count. The
author chooses facets with `prism`, `ngon`, `polygon`, `polyline` and `chamfer`.

**Why not a crease angle.** An angle cutoff reads the mesh and not the program. It
cannot tell a fine `prism` from a coarse `cyl`, it blends a shallow chamfer into the
faces beside it, and its answer changes with the resolution. The angle rule remains
only where an op destroys the source surface: the voxel remesh of `weld fillet:`,
`smoothmin` and a solid `offset`, the relief meshes, the band of a `bridge`, and a
`hull` of curved solids. The cutoff there is 28°, so a regular 12-gon stays sharp.

**Why the record is a set of facets and not a normal per vertex.** The boolean kernel
merges coplanar faces by face id, so a new id for each facet changes the mesh. This
work moves no vertex. A piece of a cut face still lies in the facet it came from, and
`shade::corner_normals` finds it there by position.

**A row of lofts is a row of bands.** `map(…) of { i -> loft(ring(i), ring(i + 1)) }`
denotes ruled bands that meet at an edge, and a `polyline` ring has corners. Both stay
sharp. The smooth-loft plan of the same date states the same: "a normal from the
denotation is correctly faceted". The body of the NIGHT RUNNER car is such a row, so
it stays faceted until it uses `loft([a, b, c])` with smooth sections.

**What the wire does not say.** `Path.pts` does not say whether the points sample a
curve or are the corners of a polyline. The compiler hands the exact pieces to the
realizer in memory (`PartNode::curves`). The IR wire format does not change.

## The mechanism library: port names, derived sizes, a held motion (2026-12-28)

**The port names are `foot` and `pad`** (ruled by Alex). `foot` is the end that
stays put, `pad` is the end that moves. Every mechanism in `aitna/assets/lib` has
both, so `attach next to:last.pad by:next.foot` joins any two of them. A mechanism
adds a port only where it needs one. An older port name stays as a second name
for the same place.

**What you attach to a port rides it** (ruled by Alex, 2026-12-28). A mounting point
on a mobile part is the point of a port: the author attaches to it and does not think
about the motion again. The spec said the opposite, because it was written before an
instance exposed its anchors. The recorded parent stays the instance, so no wire
record changed; only the joint that carries the member is resolved through the port.
A port that names no single part belongs to the instance as a whole.

**A joint on a whole assembly carries the joints inside it** (ruled by Alex,
2026-12-28). It is the same expectation: what is fixed to a moving thing moves with it.

**The ram's eye and its rod are one solid piece** (ruled by Alex, 2026-12-28). The
default eye used to touch the rod along a line.

The paragraphs below record choices made while the library was built. Alex has not
ruled on them.

**A mechanism derives, it does not refuse.** Its sizes are `param`s with a
domain, and every combination inside the domains is a valid mechanism: the bore,
the walls, the ears and the stroke are `let`s over those sizes. The alternative
was a `where` per relation. It fails, because a `where` is folded at the shape's
own defaults only and does not reach a caller (AUTHORING_ISSUES AF-31).

**The shape holds its own motion.** The clear range is a `let` over the sizes, and
the joint reads the motion parameter clamped into it. The declared domain stays
the range of the default sizes. The clear range counts the mechanism and the face
it stands on. It does not count a payload on `pad`, which the shape cannot see.

**A hold may shorten a declared domain.** The declared domains did not change, and
two of them reach poses where the original parts collided. `double_clevis` now holds
`lift` at -0.406 (declared -0.5, a 1.5 mm bind). `u_joint` holds `rock` at 0.395 and
`sway` at 0.45, and gives less `rock` to a large `sway` (declared 0.5 for both, a
2.1 mm clash). The demos stay inside the new ranges.

**A constant-radius track is a hinge.** `rail_carriage` and `cleat_belt` turn their
blocks about the arc's centre. An instance with a `travel` joint broke when it was
moved or attached (AF-39, now repaired).

**A material is a composition-site `finish`**, not a parameter: `finish
my_hinge.tongue with:brass`. The part names are therefore part of the interface.
The language has no parameter of sort `Material` (AF-33).

**The three fixtures stay as they are.** `hinge_walker`, `rail_carrier` and
`belt_curve` feed the wire goldens, so `walker_leg`, `two_joint_arm`,
`rail_carriage` and `cleat_belt` are new files with real pins, bores and stops, and
not edits of the fixtures.

## The front of a `loft` sheet is profile × ruling (2026-12-28)

Ruled by Alex. Op-sem §3.4 stated `(p₁, p₂)` = (ruling, profile) for `loft`, so the
front was `(b − a) × T_profile`. Both realizers and both charts build the opposite
side, `T_profile × (b − a)`. The spec now states the side that the code builds.

- **Example.** `loft(segment((0,0,0), (1,0,0)), segment((0,1,0), (1,1,0)))` has its
  front on +Z. `thicken(0.1)` puts the material at `z` in `0..0.1`, in both kernels.
- **Why the spec changes and not the code.** Two independent backends agree, and
  authored `thicken`, `extrude` and mounted marks depend on that side. The other
  repair turns each of them inside out.
- **Scope.** The rule is for a loft of two open Paths. A closed tube has no ruled
  front yet; RESEARCH records how the two realizers differ there.

## An exact number is cheaper, not different: literals once, small operands on the stack (2026-12-28)

The Rust evaluator spent about half of its time on exact numbers. Four changes
in `aitna-core` remove most of that cost. No value, exact form or wire byte
changes, and the Python reference does not change.

- **`Env::literal` keeps the value of each literal text**, one slot for each
  unit (none, `°`, `◌`). It is a table in the `Env`, not a field of the AST
  node: a cell in `ExprKind::Num` holds an `Rc`, changes the derived traits of
  the AST, and touches each of its readers.
- **`rat_to_f64` is one f64 division when both integers fit 53 bits.** Both are
  then exact in an f64, and IEEE 754 defines the quotient as the correctly
  rounded value of the real `n / d`, ties to even. That is the definition of
  the lowering. The exact zero returns `+0.0` before the division.
- **`+ - * /` and the comparison use `i128` when all four parts fit an `i64`.**
  `canonical` gives the form of `BigRational::new`. A wider operand takes the
  bigint path.
- **`squarefree_split` divides on machine words** when the cofactor fits 64 bits.

An inline small rational inside `Exact` was not taken. `Exact::Q` and
`as_rational` expose a `&BigRational`, so the form of the type would change for
each reader. The profile of the car puts less than a tenth of the remaining
instructions in the allocations that it would remove.

## A repeated `fn` call is kept only where its key is complete (2026-12-28)

A program that models a surface as a `fn` calls it for the same point many
times: 86 % of the 474,000 calls of one car repeat. `aitna-core/src/fn_memo.rs`
keeps the result of a call inside one `Env`. Its module docs give the key and the
invalidation rule. The choice was to narrow what it keeps, so that each rule is
short and complete:

- **It keeps scalar and tuple calls of pure bodies alone.** The body is an
  allow-list: arithmetic, comparisons, tuples, `let` blocks, the scalar builtins
  and other such `fn`s. A body of this kind has no branch, so the names it reads
  are known from its text, and a kept call can note the same dependencies
  (`Env::note_dep`) as an evaluated one. A `fn` that gives geometry or a
  material is evaluated each time, because the call can mint a `mid`, file a
  note or file an instance record.
- **The key holds values, not a claim that a scope is lexical.** `Env::lookup`
  walks the caller's frames, so a free name can resolve to a caller's local. The
  key holds that value, or the fact that no frame binds the name.
- **A block that declares a `fn` turns the memo off** while it is in scope,
  because the declaration can shadow the callee of an inner call.
- **`seat`, `unseat`, `invalidate_moved_memos` and `memo_restore` drop the kept
  calls that read a free name.** An epoch in the key would keep dead entries.
- **The kept entries of a thread hold at most 24 MiB**, by estimate. A full memo
  starts again; it does not rank its entries.

The memo is a cache of the Rust evaluator and no part of the language. The
Python reference does not have it. `AITNA_FN_MEMO=off` turns it off in the CLI,
and `AITNA_FN_MEMO=verify` evaluates each kept call again and panics on a
difference.

## `W-CLASH` in the Rust core: what the port fixes about the contract (2026-12-28)

Alex approved the port, and approved it BEFORE the code rename. The three rulings
of 2026-08-19 (TODO, "`W-CLASH`") hold. The port had to choose the details below.
Alex ruled on items 2, 3 and 5 on 2026-12-28. The normative text is the module note
of `rust/aitna-core/src/review/clash.rs`.

1. **The order changed.** "A diagnostic code names a DEFECT CLASS" puts the rename
   before the clash rule. The port came first, with the old prefix, and the rename
   swept the code with the others (2026-12-28).
2. **The baseline is the TRUE rest depth (RATIFIED).** The ruling says that the
   baseline is the depth change over rest. `overlap_depth` reads vertices and chord
   midpoints, so it is a lower bound, and the bound moves when a mesh only turns.
   The difference of two lower bounds reported 72 pairs of `solar_concentrator` at
   `mechanism`, where most forks keep one depth. With the true rest depth, 4 remain.
   The baseline is therefore the supremum, by branch and bound (`rest_depth`). The
   depth in motion stays the lower bound.
3. **The sample count shares no factor with a cycle count (RATIFIED).** A channel
   that runs `c` cycles in the shared loop is read at `n / gcd(n, c)` phases. Both
   kernels take the least count from 12 up that shares no factor with any `c`
   (`fair_count`). It costs one more pose on 15 corpus assets. `harbor_crane` goes
   from 9 pairs to 20, because 12 samples held its spreader still.
4. **The ceiling counts contact triangles**, 250 000 at `animation` and 1 600 000 at
   `mechanism` (400 000 until 2026-12-31, when the samples went from 16 to 64): about twice the heaviest corpus asset. A clock would give two
   answers on two machines. Only the Rust core has a ceiling: it runs in a browser.
5. **The browser runs the review (RATIFIED, with the 9 % larger bundle).** It ran
   none before, at any tier. A worker of its own runs it after the final frame, so
   no build and no check waits for it.

**A part inside a SOLID that comes out is a clash (AF-498, 2026-12-31).** The baseline is the overlap at rest, because a pin sits in its hole. It
also excused a part that is drawn fully inside a solid and slides out through the wall, and the same model with another default value had a
`W-CLASH`. A part that is fully inside a solid is no pin: the solid has no opening. So a pose where it cuts the surface is a row (`clash.rs::escape`,
`render.py::escape`). Measured first: "each pair that is clear in some pose" gave 25 pairs on the corpus and 7 in the gallery, 6 of them gears
that are no fault. This rule gives 5 on the corpus, all true, and none in the gallery. A pair that crosses at rest already is still excused. The
review gives their number, and `overlap_at_rest` in the JSON has the names.

**A review states what it did not measure.** `Review::not_run` holds one row for
each rule that the tier asks for, that has a subject, and that gave no complete
answer: `no-source`, `budget`, `no-domain` or `error`.
The CLI prints each row on stderr and sends it in the JSON, and the IDE shows it.
A rule with no subject gives no row, so an empty list means a complete review.

## `W-DETACH`: shared VOLUME is the evidence of a joint, and exactly one part moves (2026-12-28)

## A pose of the clash sweep has its own meshes (2026-12-28)

**Ruled:** a false collision warning is not acceptable. A fix must not hide a real one. So
when a param feeds the geometry AND a joint, `W-CLASH` builds the parts again at each pose
(AF-64). It does not leave the param out of the sweep.

The sweep moved the joint to the new size and kept the meshes of the default size. A car
that travels `turn * reach` then went through a wall that the program puts at `reach`.

THE BASELINE IS IN THE SAME MODEL. A pose of the domain box is compared with the sizes held
and the other drivers at rest. A seat that gets deeper with the size is therefore silent. A
param that is a size and the only motion of a pair has no such rest, and a declared
animation is motion. There the baseline has the new meshes at the DOFs of the review, so a
stroke that stretches a hose still clashes. The contract is in `review/clash.rs`.

THE COST is counted per shape of a part, not per pose. Over the 328 corpus and library files
the mechanism review took the same time (260 s and 261 s of one core). The harbor crane is
the one file that got slower, from 10.5 s to 17 s: with AF-36 its sizes are swept for the
first time, and 2546 part shapes are built. No limit on the number of sizes is set. An asset
with a slow part whose size also drives a joint would need one, and the review must then
name what it left out in `not_run`.

## The keys of an exported clip follow its length (2026-12-28)

**Ruled:** the author can set the number of keyframes, in the command line and in the IDE.

`rigmath::clip_keys` is the one rule, and `aitna/rigmath.py::clip_keys` is its twin. An
export takes 24 keys for each second of a clip, and 24 at least. `--keys-per-second N`
changes the rate and keeps the minimum. `--keys N` is an exact count for each clip. The two
together are refused. The wasm exporter takes the same option as JSON, and the Blender
exporter has the same flags. A clip has 2400 keys at most (100 s at the default rate), and
`W-ANIM-KEYS` names a clip that the limit cuts. The key that closes the loop comes on top,
and so do the keys of the jumps (next entry).

A RATE ALSO KEEPS EACH TURN BELOW 30° (2026-12-28). A player turns the short way, so above
180° between two keys it turns backward, and an eased turn is wrong well before that. The
bake multiplies the keys of a clip until no joint turns more than 30° between two of them.
Three corpus conveyors, `block_and_tackle` and `solar_concentrator` need it. An exact count
stays as the author gave it.

A CORNER OF A PART IS ONE KEY (derived 2026-12-31, AF-471). Where the speed of a part with no joint changes at once (`min(1, 3 * q)`),
a clip with a rate gets a key at that moment, and not more keys everywhere. This follows from the limit that the clip has already: a part
is at most 2 % of its way from the exact motion. A player is farthest from it AT the corner, so the limit is tested there, also where an
even key is near. A corner that keeps the limit with no key gets none. An exact count (`--keys N`) gets none either. The search finds the
corner to 5e-6 of the clip, 20 µs in 4 s. That is about 80 steps of the float32 time, and it moves the part by less than 0.02 % of
a way that takes 3 % of the clip.

No corpus clip has such a corner, so their files do not change. Three corpus models with one small part added, 0.3 m up and down:

| Model | Phase | More keys everywhere | A key at the corner |
|---|---|---|---|
| `hexapod`, 4 s | 3 % of the clip | 385 keys, 1,698.3 kB, error 2.1 % | 100 keys, 1,441.8 kB, 1.3 % |
| `stewart_platform`, 6 s | 3 % | 576 keys, 6,783.6 kB, 1.4 % | 148 keys, 6,627.8 kB, 0.0 % |
| `maintenance_gantry`, 12 s | 3 % of the domain | 2,304 keys, 3,814.6 kB, 2.2 % | 300 keys, 3,598.1 kB, 1.2 % |
| `hexapod` | 25 to 33 % | 97 keys, 1,439.1 kB, 1.0 % | the same |
| `stewart_platform` | 25 to 33 % | 144 keys, 6,626.3 kB, 0.6 % | the same |
| `maintenance_gantry` | 25 to 33 % | 288 keys, 3,596.8 kB, 2.1 % | 292 keys, 3,597.3 kB, 0.9 % |

Not chosen: dense keys for the track of that part alone. The clip then has more than one list of times, and the file is larger.

A RATE GOES UP TO THE GRID when that costs a quarter more at most. The grid is the least
count with a key on each extreme of each channel: a `pingpong` with `c` cycles turns at
`(2k + 1) / 2c` of the loop. An exact count is never changed.

THE LIVE VIEW KEEPS 24. A build session bakes `PREVIEW_KEYS` for a clip of any length, with
no search for a jump: the search held the motion of `solar_concentrator` back. The session, and
the view plays the channel tables. The export and the staged preview run on a worker of
their own, so a long export does not hold an edit.

What the default costs, over the 88 corpus and gallery assets with a clip: the files grow
from 35.8 MB to 37.5 MB in total, the median clip goes from 24 to 72 keys, and the harbor
crane from 24 to 576. The time hardly grows, because one compile gives the rests at all the
keys (#83): the crane exports in 4.6 s at 24 keys per second, 4.4 s at 12 and 5.9 s at 60.

WHY 24 AND NOT 12. Over 80 assets with a continuous motion, against 60 keys per second, the
largest error is 0.70 % of the size of the asset at 24, 1.36 % at 12 and 2.45 % at 8 (median
0.003 %, 0.013 % and 0.031 %). The time and the size give no reason to take less.

## A jump in an exported clip is two keys (2026-12-28)

**Ruled:** at a jump of a channel the clip has one key with the value before and one with
the value after, as close in time as f32 key times permit. The rule reads the denotation and
no threshold on the sampled motion (AF-112).

- **The end of a loop.** The closing key has the value at the END of the domain, not the one
  at its start. Where both are one pose (a full turn) nothing changes. Where they differ the
  player jumps at the loop point, which is what `loop` says.
- **Inside a clip** a jump can be in three places only: a `loop` that starts its next cycle, a
  function that changes its branch, and a corner of a `travel` rail. `branch.rs` notes the
  branch that each `mod`, `floor`, `ceil`, `tan`, `atan2`, comparison and stepped ease takes.
  Where two neighbour keys have different notes, `anim.rs::find_jumps` cuts the stretch
  between them down to neighbouring f64 moments and compares the poses there. A continuous
  motion has one pose at that distance, whatever its speed.
- **A rail corner** counts from 30° up. A smaller one is a facet of a sampled curve, and a
  line through it is nearer to the curve.
- `hash` and `rand` are noise, so they note nothing.
- **The search compiles the joints alone.** `dof_reach::joints_only` leaves out each part, finish and
  relief that no joint reads, where the clock reaches nothing but DOFs. Each such compile also gives
  the rests at one value that a full compile gave. If one bit differs, the full shape answers. The
  speedway (167 parts) exports in 26 s in place of 98 s, with the same bytes.
- **The live view of the IDE** poses a coupled joint from a table of 24 samples. After the
  build, when the author is idle, `Motion::jump_step` puts two more samples into the table at
  each jump. It stops at 1/2²⁰ of the domain and not at neighbouring f64 values: a sample of a
  table is always a true one, so nothing depends on the last bits. One step takes 0.5 s at
  most on the corpus, and a newer edit waits for one step. Until the search ends (3 s at most
  on the corpus) the joint slides across one sample.

The largest error of the twelve assets that change, in % of their size, against a clip with 240 keys per
second: `belt_curve` 91 to 2.3, `cleat_belt` 51 to 0, `orbital_dock` 41 to 0.04,
`conveyor_straight` 41 to 0, `gantry_dolly` 40 to 0.005, `block_and_tackle` 79 to 0.8,
`planetary_gearbox` 15 to 0, `conveyor_tee` 15 to 0, `hexapod` 10 to 0.008, `conveyor_curved`
7.7 to 0.9, `solar_concentrator` 0.39 to 0.06 (from the 30° rule), `radar_sentry` 0.004 to 0.
The other 97 of 109 animated assets export the same bytes. The search costs under 1.5 s for
each asset but `block_and_tackle`, which goes from 0.1 s to 3 s: 13 links on one rail.

## The kernel's own output skips the crossing test, and a review rule reports it (RATIFIED by Alex 2026-12-28)

This amends "A same-slab extrusion group composes in 2-D", which kept
`csg::check_operand` strict on every operand.

- **The exemption.** An operand that the CSG kernel itself made skips the crossing
  test. It still must be closed, consistently wound, and not zero-thickness. Every
  other operand passes the full gate. `Mesh::kernel_mark` holds a fingerprint of the
  positions and the triangles, so an edit after the boolean ends the exemption.
- **The result is checked.** `csg::boolean` proves that each result is closed. The
  next boolean did that before, and a last step has no next boolean.
- **The evidence.** With `manifold-rust` 0.10.0, 31 of 120 random weld chains were
  refused. Without the test all 120 gave a closed result, and the volume agreed to
  1e-5 for two orders of the union. The strict ruling rested on 0.9.2, which also
  folded each face with two holes.
- **It is not silent.** Alex asked for a report with the depth or the volume. The
  review states the depth, an upper bound on the volume, and the number of triangle
  pairs. The depth is the least move that undoes the crossing.
- **Two severities (the implementer's choice, not ruled).** A crossing deeper than
  1e-6 of the part's box diagonal is `W-SELF-CROSS`. A shallower one is rounding, which
  a correct model can receive, so it is `I-SELF-CROSS` ("Zero errors and warnings is an
  achievable state"). Six corpus parts have one, and all six are rounding: at most
  4.6e-8 deep.
- **Only a review measures it (2026-12-28).** `csg::to_kernel` runs `csg::crossing` on
  a kernel output inside `csg::measuring` alone, and `review::realize_parts` is its one
  caller. A build gives the same mesh without the test, for three reasons. `crossing`
  reads the operand by shared reference and returns a value, so it changes no input of
  the boolean. The value goes to the thread-local `ADMITTED` and to nothing else, so it
  refuses no operand. `ADMITTED` has one reader, `realize_parts`, which clears it before
  each part, so no value of an earlier build reaches a review. The closed test on each
  operand and the full gate on every other operand stay. MEASURED: the realize of
  `sensor_tower` went from 1573 ms to 822 ms (native). The rows of the corpus all come
  from finished parts, so a unit test holds the case of a crossing that only an operand
  has.

## A part is realized in its own frame (2026-12-29)

The `Xf` nodes on the outside of a part say where it is, and the nodes below say what it
is. `realize_part_in` (`rust/aitna-core/src/realize.rs`) realizes the shape in its own
frame, and then the pose moves the finished mesh. `own_frame` makes the split
`place = pose · s·I`, with `s` the uniform scale. The scale stays inside, because a shape
can hold a length that no matrix scales (`round`, `shell`).

- **WHY.** The boolean kernel reads f32 positions. When a boolean ran at the place of the
  part, each place rounded the operands in its own way, and one shape got other triangles
  at another place. `round` made that visible: `round(0.025)` on a box with a cone gave
  1836, 1816 or 1796 triangles at the heights 0, 1 and 2.02, and the surfaces differed by
  up to 0.019. Now each place has the mesh of the shape. Equal shapes also share one
  realize.
- **Two kinds realize in place, as before:** an uneven scale, and a shape that the SDF
  mesher can run in (`Smin`, `Offset`, a filleted `Weld`). Its sampling grid stands in the
  frame that it runs in.
- **A mirror goes into the shape (2026-12-30).** `place = pose · diag(-s, s, s)`, so the
  pose is a proper motion and the mirrored copies of one shape have one key. A border of 15
  mirrored pairs has two meshes and one texture atlas; before, each mirrored copy had its own
  mesh, and some had other triangles.
- **A pose that keeps the axes rounds a kernel output to f32 again.** Two parts can share a
  plane, for example the top of a mount at 1.35 + 0.04 and the top of a mast at 1.39.
  In place, the kernel gave both one f32 height, and `W-ZFIGHT` compares exact planes. A
  move of the finished mesh in f64 is 1e-9 away from it, and `sensor_mast_array` lost two
  true rows. A turned boolean has no such positions and keeps its f64 ones.
- **What moved.** No surface moves by more than 1e-6, except where `round` depended on the
  place (`scan_pylon_cluster`, 0.0011). Some parts have another triangle list. No golden
  changed. One baseline did: the generated program 340 holds a cone of height 0. In place,
  the rounding of the move gave that cone a volume, and the boolean accepted it. The
  boolean now refuses it at each place, as it did at the origin.

## Equal items of an array realize once (2026-12-29)

An array in one part is a `Group`. Before, the realizer cut each copy of a boolean again
(AF-216). Now `realize_item` (`rust/aitna-core/src/realize.rs`) applies the section above to
an item: it realizes in its own frame, and a later item with an equal shape and scale is a
copy of that mesh. 840 copies of a slotted bench take 0.2 s, and they took 3.0 s.

- **Only an item that holds a boolean, a bevel, a hull or a fracture.** Its mesh depends on
  the f32 positions of the kernel, or it costs more than a copy. A plain solid realizes in
  place with the bytes of before: a copy of it is not faster than a new one.
- **The equality is `==` on `Geo`,** with no tolerance, and it reads the curves and the
  places inside the shape too. It takes 0.0 and -0.0 as equal, which moves no point. A group remembers 64 shapes, because the search is linear.
- **A copy gets the face ids of its own item.** `select::part_ids` gives equal nodes of two
  items two ids, so `faces from` can name one item. `ids_of_copy` walks both items and maps
  each id of the first one, with the ids of its bevelled and rounded faces.
- **The output is one merged mesh, as before.** The GLB cannot share the items of one mesh
  (`agent-plans/2026-12-29-copies-inside-a-part.md`).
- **An uneven scale and an SDF realize in place,** as for a part.

## Copies of a part share their vertices in the GLB (2026-12-29)

Equal parts write their vertices one time (AF-113). The first copy writes them in the frame
of the shape, each later copy points to the same accessors, and the node of each part holds
its place (`rust/aitna-wasm/src/realize/share.rs`).

- **The rule reads the source.** Two parts are copies when `ShapeOf::key` is equal, the key
  of the section above. The bytes cannot say it: two placed copies differ in their last
  bits. A tolerance is not necessary, because the IR states numbers exactly.
- **Each part keeps its node, its name and its materials.** A tool finds a part by these.
  Copies whose materials differ, also by the name only, share the accessors and have two
  mesh entries. A merge of equal materials is a separate option.
- **A UV set and the tangents are shared only when they are equal.** Each copy computes its
  own, in the frame of the shape, and the writer compares them with those of the first copy.
  So no rule must say which projection reads the shape alone. A rule did, and it missed that
  two copies can have two `uv:` words. A chart and a decal read the placed positions, and a
  solid atlas has a region for each part, so there a copy writes its own.
- **A part with no equal is written as before,** in place, with the same bytes.
- **The node is the only source of the place.** Any glTF reader gets the part from the node
  transforms, and no extra repeats it. The IDE poses parts itself and reads geometry in
  world coordinates at dof 0, so it moves the vertices of a copy when it loads the file. It
  gets the place from the node and the pivot of the owning joint.
- **A mirrored copy is another shape.** Its mesh is written mirrored, so no node has a
  negative scale. The mirrored copies of one shape share with each other.
- **What it does not do.** Each part is still one draw call. Copies INSIDE one part (an array
  in a `part`) stay one mesh, because a mesh of core glTF has no copies in it.

## Equal corners of a textured part are one vertex (2026-12-29)

A textured part wrote one vertex for each corner of each triangle. Now two corners are one
vertex when every attribute has the same bits: position, normal, tangent and each UV set
(`rust/aitna-wasm/src/realize/merge.rs`). A reader that follows the indices gets the same
bits at each corner, so no picture changes. With the short indices below, each of 346
programs has a smaller file; the largest gain of a showcase is `night_runner`, 14.2 to
9.0 MB.

- **No tolerance.** A tolerance moves a surface or a texture, and it must be ruled for each
  attribute. 0.0 and -0.0 are different bits, so they do not merge.
- **An index has 16 bits** when the largest index of its primitive is below 65,535, and 32
  bits if not. 65,535 is the restart value of a 16-bit list, so it is never an index.
- **The vertices of a part without a texture do not change.** It had an indexed vertex array before, which
  splits a vertex where the normals differ by more than `SAME_NORMAL`.
- **A copy (section above) uses the vertices of the first copy** when its own UV sets and
  tangents have one value at each of them. If not, it writes all its vertices.

## The mesh cache keys a shape by its whole payload (2026-12-29)

The build session of the IDE keeps the realized mesh of a shape from one edit to the next
(`rust/aitna-wasm/src/realize/mesh_cache.rs`, live-edit plan step 3).

- **The key is the input, not a hash of it.** `shape_key` holds each value of the shape's
  `geo`, its uniform scale and its exact `curves`, and a hit compares all of it. So the
  cache needs no invalidation, and a hit is the mesh that a new realize gives.
  The mesh holds its record of array copies (`Mesh::copies`), so the paint of a material
  list reads the same record after a hit. The copy limit refuses the program in the
  evaluator, before a part exists, so it puts nothing in the store.
- **The face ids are a function of the shape too.** `select::part_ids` tells equal nodes of
  two operands apart, and it reads the shape alone, because the shape occurs one time in its
  part. So equal shapes have equal ids, and a paint finds its own copy.
- **The shading normals have an entry of their own.** They read the placed mesh, so their key
  is the whole payload of the part.
- **The place is not in the key** (the section above). A part that only moves is a hit, and
  equal parts of one asset are one entry, so a first build gains too.
- **Two limits.** An entry leaves when the last 2 builds did not use it, which serves an
  edit and its undo. The store holds at most 128 MB, and an entry larger than that is not
  stored. The memory of a wasm instance never shrinks.
- **Only the session reads it.** The one-call entries, the CLI and the review realize each
  part. The review measures each boolean as it runs, so a hit would hide a crossing.
- **A second store sits below it, for the cuts** (`rust/aitna-core/src/csg_store.rs`,
  2026-12-30). A slider that changes a body misses the mesh cache for each part that the body
  cuts, and those parts share the body and often whole cuts. This store holds shapes,
  prepared operands, cuts and lofts, for each thread, up to 64 MB by an estimate, and the
  entry of the oldest use leaves first. A hit compares the whole mesh. Each entry of the
  kernel reads it, the CLI too, and a review does not.

## `bevel` is flat faces and `round` is the exact arc (RATIFIED by Alex 2026-12-28)

A facet count that an author writes is a form, not a detail level. An author can want a
bevel of exactly three flat cuts, as on a gem.

- `bevel(r)` is one flat cut. `bevel(r, segments: 3)` is three flat faces with sharp
  edges. No quality setting changes the count.
- `round(r)` is the exact arc. The export chooses its facets.
- `round(r, segments: n)` is an error that names `bevel`. An arc with three faces
  contradicts itself.

WHY: today a `bevel` with more than one segment is shaded smooth, so the count means a
rough arc in one reading and flat faces in the other. This keeps the rider of 2026-08-15
that an authored count is denotation. No program in `aitna/` writes a count.

BUILT 2026-12-28 for `bevel` and `round`; the detail options of the export are not built. On the wire a
`Bevel` with more than one flat cut has `faces: "flat"` (IR 7.0). The flat faces of a `bevel` meet
in a mitre, and the arcs of a `round` meet in a ball. No argument chooses the corner.

**An export with no option keeps today's detail.** A lower detail and a higher detail are
both options. The merge of meshes is a separate option, off by default, and it combines
materials with equal values. The plan is
[agent-plans/2026-12-28-engine-ready-export.md](agent-plans/2026-12-28-engine-ready-export.md).

## The severity of each `B-` code (RATIFIED by Alex 2026-12-28)

The table is in
[agent-plans/2026-12-28-review-code-severity.md](agent-plans/2026-12-28-review-code-severity.md).
`B-FLOAT` becomes `W-FLOAT`, with an exemption for a part that stands on the ground
plane of the scene. BUILT 2026-12-28.

- **The stage is metadata.** Each record of the JSON has `stage`: `check`, `build` or
  `review`. The IDE reads it, not the prefix. The names `W-DETACH`, `I-CARRY` and
  `E-DROP` each have two sources now.
- **The ground is the lowest point of the scene, plus the contact tolerance** (the
  implementer's choice). Many assets do not have their base at `z = 0`: that reading
  left 56 assets with a `W-FLOAT`, and the lowest point left 46 of 77.
- **`W-FLOAT` stays a warning.** Of the 46, 25 are probes that lay out loose pieces.
  The other 21 have a part that touches nothing and stands on nothing.
- **There is no alias.** `# aitna-ignore: B-…` in a source has no effect.

## The material gate grades the total area of a part at 5 % (RATIFIED by Alex 2026-12-28)

This amends R5 (2026-08-06), which removed area from the grading of
`grammar_freeze/material_equiv.py`.

- **The rule.** `compare_part` fails a part when its total area differs by more than 5 %
  between the golden and the Rust kernel. The area of one slot stays ungraded, as R5 says.
- **Why.** R5 removed the area because two correct kernels differ on a curved surface. That
  difference is at most 2.8 % on the corpus. With no bound at all, `tower_crane::base_static`
  and `weld_probe::cut` kept goldens that were 27 % wrong, and the gate was green.
- **What it does not do.** It is a gross check. `mesh_equiv` owns the shape of the mesh.

## The checker takes a target; GLB is the default and the primary one (DIRECTION RATIFIED by Alex 2026-12-29, NOT BUILT)

The exact pose function defines an animation: a shape at a pose, and a pose at a time. A GLB
is a lowering of it. "GLB export lowers per TARGET CONSUMER PROFILE" already says this for
materials. This entry extends it to motion, and it amends the two entries on `E-ANIM` and on
node-TRS under "Architecture".

**GLB stays the primary target.** Game engines read it. So the checker takes a target, and it
still refuses a program that the target cannot carry.

- **Two kinds of error** (brief §3.4). An *intrinsic* error is wrong for each target, such as
  a distance plus a colour. A *target* error is right as a meaning, and the target cannot
  carry it, such as a count of parts that changes with the time in a GLB.
- **`E-ANIM` on a geometry argument is a target error of GLB.** So is `W-ANIM-MULTI` for the
  target that has the limit.

The details below are the implementer's proposal. Alex has not ruled on them.

- **With no target, the checker uses GLB.** Each program and each message stays as it is
  today, and no author learns about a limit at the export.
- **The word is `--target`**, as in `aitna export glb --target PROFILE`. The IDE has the same
  choice.
- **A target error names the target** and the nearest form that the target carries.
- **An accepted program must have a kernel that builds it.** A target with no realizer is not
  in the list. So the rule moves only when a first target can show an animated dimension.
- **GLB can grow.** A dimension that keeps the topology can become a scale channel or morph
  targets, with a measured error. Then GLB accepts it. A change of topology stays refused.

## A shape that only a simulation can give is out of scope (2026-12-29, Alex)

A crumpled can or a heap of cloth depends on its history: the forces, their order and the
contacts. Alex ruled that this is the work of a physics engine and not of a modeling language.
A program denotes a form, and such a form has no statement shorter than the run that made it.

A form with a stated law stays in scope: a catenary, a taut or an elastic thread, a membrane
between bones. The program states the constraint, and the form follows from it
([filament plan](agent-plans/2026-08-14-filament-connectors.md),
[soft-tissue plan](agent-plans/2026-08-14-soft-tissue-envelopes.md), both not ratified).

Aitna can still give a physics engine what it needs, for example the rest length and the
attachment points of a cable. The engine then does the simulation.

## A mark accepts any flat shape (RATIFIED by Alex, 2026-12-29)

An inlay and an engraving accept any flat shape: a curved outline, a shape with holes, and a
group of shapes, and not only a polygon. The question comes from Part F of the
[symmetry plan](agent-plans/2026-07-26-path-layout-and-frieze.md), which owns the design and the
error for a mark that does not fit its host. The marquetry of the furniture showcase needs this.

**BUILT 2026-12-29** (op-sem §3.9): any flat region stands before `on`, alone and in a layout, for
`finish`, `emboss` and `engrave`, on a flat face, a cap and a cylinder wall. Three choices of the
build, each with its reason:

- *One footprint function.* The mask is the sign of `d(x, y)`, the signed distance to the outline
  in the development of the face (`outline2.distance`). The Blender shader, the GLB raster and the
  direct viewport read that one number, so an edge is sharp at each texture size and the triangles
  of the host have no effect. The first build tested the corners of triangles instead.
- *The shape carries its own turn.* An outer `move` or `rotz` places the shape, so a picture or a
  pattern in it turns with it.
- *A host without a flat development is an error of the build,* `E-CAP`, for a decal as for a
  relief. It was a row of the review, and the export painted nothing. `W-DECAL-DIST-CYL` retired with
  this, because its case builds. On a cone and a sphere a mark is a sticker (below).
- *A decal covers each channel of its host* in the GLB too: metal, roughness, light and bump, and not
  only the colour. A channel that is one value on both writes no texture, so the file grows only
  where the materials differ.

## The direct viewport is the default, and an export is as sharp (RATIFIED by the user, 2026-12-29)

The user: "Direct preview looks better and runs faster, so I think we should make it as a default. And
exports should get bigger textures for finer patterns. It would be silly for the preview to look better
than exports."

- The IDE shows the direct Three.js viewport (PR #52) by default. The viewport of the GLB stays as a
  choice, because it shows the file as an engine gets it.
- The size of a texture atlas in an export follows the finest pattern on it. This is the default, and not
  only an option. The largest size and the cost for each asset are not ruled; the measurement comes first.

## Bodies that bend and sizes that move are in the language, and each target says what it can carry (RATIFIED by the user, 2026-12-29)

The user approved both, with one condition: "if it's something that can't be animated in GLB, we need to
reserve it for a non-GLB animation export, which just renders frame by frame or something. [...] we need to
explicitly not support that in a GLB to export target. Unless we can find a way to fake the GLB to make it
look like the shape is changing size without actually changing size. Using the morph weights or
displacement or something like that it does support."

- **The denotation has no limit from a target.** A size can follow a clock or a pose, and a body can bend.
- **The GLB target carries what node channels, morph weights and joints can show.** The export measures the
  error of that lowering. It does not write a motion that it cannot carry, and the error names the motion
  and the reason. So the message is about the target and not about the program.
- **A second target renders the motion frame by frame,** because it can build the model again for each
  frame. It accepts each motion. It suits an offline render, and it is not built.
- A player never builds a mesh, so this keeps the property that `E-ANIM` protects.

The designs are `agent-plans/2026-12-29-posed-form-denotation.md` and
`agent-plans/2026-12-29-moving-sizes.md` (on `experiment/posed-form`). Moving sizes come first.

## The words for wood: `rings`, `stretch` and `phase` (RATIFIED by the user, 2026-12-29)

The user: "rings, stretch and phase approved". They are the spellings of the wood grain in the draft of the
bombé chest (`feat/bombe-chest`).

## `weld(…, fillet:)` takes each solid (RATIFIED by the user, 2026-12-29)

The user: "The rounded fillet for smooth min is approved. It looks good." So a weld with a rounded seam
takes each solid, as `smoothmin` does, and the tag `Field` has no use left in a head.

## A composed texture on `normal:`, and the first brushed steel (RATIFIED by the user, 2026-12-29)

The user: "Version B looks good enough to be the first material. Combined textures are acceptable, and
it's perfectly reasonable to me. Like, that's the whole reason that we are unifying the field algebra,
because doing a composed field is very straightforward and useful."

- `normal:` accepts a composed texture, and reads it as the height of a bump.
- Version B of the brushed steel is the first material of the standard library. Other metals follow.
- The grade of that steel is the bar for the others. The user said that the brass "looks really low res
  in comparison to that steel now".
- The names in the library still wait for the blind eval that S6 asks for.

## Nested blends share one reach: rule C (RATIFIED by the user, 2026-12-29)

The user: "The new shapes on the blending work look good. The blends should use the smooth version
without the jump, option C."

- The reach that two nested calls of `smoothmin` share blends all their pieces as one. Only the rest of
  the larger reach belongs to its own call. So the form is continuous in each `k`. The formula, the laws
  and the times are in `agent-plans/2026-12-29-soft-form-one-field.md` §4 on `feat/rust-motion-clash`.
- The new meshes of the four changed corpus files are approved, so their goldens may be baked again.
- `weld(…, fillet:)` takes each solid too (its own entry of 2026-12-29).
- `superfrustum` stays reserved (DEFERRED).

## The sweep of a point is a path, and `helix` is a library function (RATIFIED by Alex, 2026-12-29)

`sweep` of a point along a rail denotes a path, by the same law of scale and twist as any other
profile. The language gets no `helix` or `screw` operator. A `helix` is common enough to have a
name, so a library module defines it in Aitna from that sweep, and an author imports it, as for
`pinwheel` and `flower`. The law and its limits are in
[the field plan](agent-plans/2026-12-29-field-sort.md), "The scale of a sweep is a field on its
path". It is built with the scale and the twist, after 0.2.0; the spelling waits for the blind eval.

## The standard library ships finished materials (RATIFIED by Alex, 2026-12-29)

The library of S6 holds complete PBR materials and not only pattern functions: brushed steel,
concrete, wood and others, each with its colour, roughness, metallic and bump channels set. Alex
set the bar: they must look very good, at the grade of a 4K asset. A material is a function where
that reaches the bar. An image is allowed where it does not. The file format of an image is open:
it is whatever the game engines read well. A large image need not be in the binary.

The library has ONE module for finished materials, `import std "materials"`, for metals, woods and
the rest: each of four blind authors wrote that name. The user ruled it, and approved the six brushed
metals, on 2026-12-30 (relayed by the coordinating session).

What this record does not settle is in TODO.md, "Finished materials in the standard library".

## Instancing and lossy compression are export options, and the target decides (RATIFIED by Alex, 2026-12-29)

An export can write equal copies once (`EXT_mesh_gpu_instancing`) and can compress the geometry
with loss. Both are off by default. A named export target
([the target plan](agent-plans/2026-08-06-target-consumer-profiles.md)) knows what its engine
reads, so a target for an engine that does not read one of them has it off.

Three rules follow from "no silent wrong model":

- An option that the named target does not support is an error, and the message names both.
- An instanced file lists the extension as REQUIRED. If the file lists it as used, a reader that
  does not know it draws one copy of a crowd and reports nothing.
- Lossy compression takes a bound on the error in metres. The defaults of the usual tools moved
  points of the racetrack by 12 to 94 mm.

The merge of equal vertices is not an option: it is exact, and each export has it.

### A boolean has a call form: `union(a, b)`, `difference(a, b)`, `intersect(a, b)` (2026-12-29)

RATIFIED by the user on 2026-12-29: "Yes, function style should be accepted as well." The sign
(`a ∖ b`) stays the canonical form in the docs and in the output of the rewrites.

**The infix words retire in the same change** (RATIFIED by the user on 2026-12-29). `a union b`,
`a difference b`, `a intersect b` and the prefix word `boundary a` become errors. Each error
shows the two forms that stay: "write `union(a, b)` or `a ∪ b`", "write `boundary(a)` or `∂ a`".

The call form has no meaning of its own. The parser lowers it to the same tree as the sign, so
the wire is equal byte for byte:

- `union(a, b, c)` is `a ∪ b ∪ c`, `intersect(a, b, c)` is `a ∩ b ∩ c`, and `difference(a, b, c)`
  is `a ∖ b ∖ c`. The fold goes from the left.
- It accepts each sort that the sign accepts, and it gives the same errors.
- It takes two or more positional arguments. One argument, or a named argument, is an error.
- The pipe puts its left side first, as for each head: `body |> difference(hole)` is `body ∖ hole`.

Why: other languages write a boolean in this way, so authors and agents try it, and it can mean
one thing only. It was an error before, so no program changes its meaning.

Why the infix words go: each sign then has one written twin, and that twin is a function, as
`sqrt`, `deg` and `turns` are. `a union b intersect c` binds the `intersect` first, and nothing in
the text shows it. The 741 `.aitna` sources held 715 boolean signs and one infix word
(`desk_fan.aitna`).

**The four words are free as the names of values** (RATIFIED by the user on 2026-12-29). The spec
reserves a word only when it continues a line, and these words no longer do. So
`param union = 0.02` is legal. A shape, `fn` or other callable with such a name stays an error
(`E-SHADOW-HEAD`), because it would hide the function.

## A side of a slab belongs to its sheet, and not to the world axes (2026-12-28)

**Status: a fix of a defect (AF-171, AF-81). The spec already defined the front of a sheet.** Alex
has not ruled on the details.

- **The rule** is op-sem §3.4, "`.front` and `.back` of a slab". Each kernel realizes the sheet with
  the transforms of the slab, and compares each face with the sheet at the nearest point.
- **Why not a mark on each face.** A solidify can mark its faces, but a boolean kernel makes new
  ones. The nearest point works after a cut and after a `bevel`.
- **What changed.** No committed asset of `main` used `.front` in a `finish`, so no golden moves. A
  curved panel now gets paint on its whole side. A side can also change its name there: the front of
  a loft follows the order of its sections.

## A closed `catmull` is a smooth loop (RATIFIED by Alex 2026-12-29)

**Status: BUILT, both kernels.** The law is in op-sem §3.7.1. A list whose last point is its first
point takes its tangents across the seam (AF-173).

WHY: the author writes one closed curve, and the text has no mark that asks for a corner. The old
rule put a corner of 60° or more at the point where the list started. So two lists of the same loop
gave two shapes, and the author could not see why. A `polyline` still gives a corner.

COST: every closed `catmull` moves. The corpus has two, `catmull_elbow_probe` and `conveyor_curved`,
and Alex saw both before the ruling.
The frozen polyline of the D4 migration stays frozen: `travel_path_closed_catmull_deltas.json` pins
the 18 points of one loop that the law moves.

## A moved layout lands where the author put it (RATIFIED by the user, 2026-12-28)

`F |> M` poses each frame of the `FrameSet` `F` as `(M · pos, linear(M) @ rot)`. Each
reader (`place`, `connect`, a frame binder) sees one move. Before, `place` of a moved ring
moved it twice in both kernels, and `connect` in one (AF-61).

WHY a law and not only a comparison: the two kernels had the same defect, so no
comparison of them could find it. `grammar_freeze/generative_laws.py` checks
`C(X |> M) = M · C(X)` in each kernel by itself.

## A program with an E- code is not exported (RATIFIED by the user, 2026-12-29)

`aitna export glb` runs the checker first. With one or more errors it prints each one as
`file:line:col: CODE message`, writes no file, leaves an older output file as it is, and
returns 1. `--json` puts the same rows in `errors`. Warnings do not stop an export, and
`--allow-partial` does not permit an error: that option is for a lost part. The IDE and the
Blender exporter (`aitna/bpy/export.py`) refuse in the same way.

WHY: `grid(rows: 4, cols: 4, spacing: (0.5, 0.8))` has no argument `spacing:`. The export
ignored the word, wrote a wrong model and returned 0. `compile` and `realize` stay without
the gate: the conformance suites read a wire from programs that the checker refuses.

## An export that loses a part is an ERROR (RATIFIED by the user, 2026-12-28)

`aitna export glb` writes no file and returns a nonzero status when a part that the source
declares cannot be written. It names the part, the line and the reason.
`--allow-partial` permits the other parts, and then each lost part is a warning. The IDE
refuses the same export, shows the same rows, and has one button for the partial file.

- **∅ is not a loss.** A part that a parameter turns off denotes `∅`, and the author chose
  that (`night_runner` and `portal_harbor_crane` have eleven such parts). A boolean that
  leaves no material of two real operands IS a loss.
- **A part that is a curve is a loss** (the implementer's reading): a file of meshes cannot
  hold it.
- **A seat that failed is a warning, `W-SEAT-DROPPED`** (the implementer's reading). The
  part is in the file, at the place where it was built.
  **One case is an error** (RULED 2027-01-01): a seat on the side of a sweep with `scale:` or `twist:`, which is not
  implemented yet. The author gets a clear refusal there and no file.

WHY: the export printed nothing and returned 0, so an incomplete model looked finished.
Two committed assets lose a part: `parts_drawer`, which RESEARCH keeps broken on purpose,
and `edges_probe`, which declares six curves as parts.

## A bevel belongs to its operand, and `made:` selects it (RULED by Alex 2026-12-28)

A `bevel` after a boolean makes faces that lie on no operand. Rust gave them to nobody, so they kept
the finish of the part. Blender gave each one to the face on one side of the edge, and the side
changed with the pose of the part and with the order of the operands (AF-136).

- **The default.** The faces that a `bevel` or a `round` makes belong to the operand whose edge they
  replace, so `faces from X` includes them. "By default I would assume the cut faces get the same
  texture and you use a cut selector if you want them different."
- **Between two operands the FIRST one wins**: the left side of a boolean, the first item of a
  `weld`. A corner takes the first operand around its vertex. The order of the source is the one
  order that a pose, a param and a kernel do not change.
- **The selector is `made:`**, with the words `bevel` and `round`: `faces(s, made: bevel)`,
  `faces from raw(made: bevel)`. It combines with `normal:`. Another word is `E-ARG`, and a filter
  that matches no face is `W-FINISH-EMPTY`.
- **How it is stored.** A new face has the id `made_id(owner, op)`, one number that names both. The
  provenance layer keeps one number per face through a boolean, so no second layer is necessary.
  `faces from X` matches the ids of X and the ids made on them.
- **The wire.** A provenance target gets the optional key `made`, in IR 7.0 and not in a new major. A
  reader that ignores it paints the whole operand, which is a wrong render, so the rule asks for a
  major. But no release holds 7.0: the last one, `cli-v0.1.0` of 2026-10-18, is older than IR 4.0.
  Incompatible changes gather in one major before it ships, as for 4.0. The major closes with the CLI
  release 0.2.0, so a later key of this kind needs 8.0. A reader refuses an unknown word.
- **Not covered.** The seam of `weld(fillet:)` and the blend of `smoothmin` come from a remesh, which
  drops the operands. `made:` has no word for them.

No corpus asset changed: the finishes of all 334 files have the same areas as before.

## Nothing is ignored: one table of arguments, and full words for sizes (RATIFIED by Alex 2026-12-28)

Alex: "Silent ignore is awful [...] should be rejecting bad unknown keywords." This replaces the
table of AF-96, which counted operands only.

- **One table, `vocab.SIGNATURES`.** A row gives the operands, the options, the clauses and the legal
  form of one built-in head. `gen_signatures.py` writes the Rust twin. A head with no row is an error
  in a test, so a new head cannot start as silent.
- **One gate, before the branch of the head**, in both checkers and both builds. An unknown name, a
  surplus operand, an unknown clause, or one value given twice is `E-ARG`. The message gives the
  legal names and the nearest one.
- **The same rule for a user `fn` and a `shape`**, by name and by position (AF-114). A `let` or a
  `part` that gets arguments is `E-CALL`, also when all of them have names.
- **The rule has a test.** For each row, a generated test makes the wrong calls, as a call and
  through a pipe. For each listed name it makes two calls that differ in that name alone, and the
  results must differ. So the table cannot list a name that no kernel reads.
- **`x |> f(a)` IS `f(x, a)`, for every head.** The builds had a second list of heads for the pipe. In
  it `a |> weld(b)` lost `b`, and `p |> sweep() along r` lost the sweep.
- **`corner:` and `taper:` of `bevel` and `round` are gone.** The spec listed them since the first
  version, and no kernel ever read them. A bevel has one corner form, the one that the realizers
  build. To accept a word and build the same shape is the defect that this ruling forbids. If a
  second corner form comes, the name comes back with it.
- **`min` and `max` read every argument** (AF-100). Alex: "The max issue is severe and should be fixed
  before 0.2." They take two or more numbers. The constant folds of the checkers read them all too,
  so a lint and the build decide on one value.
- **A list is the only operand of `stops` and `skin`.** `stops([0, 1], 0.5)` lost the `0.5`.
- **One value has one name in a call.** `edges(direction:, normal:)`, `mirror(axis:, normal:)` and
  `pivot(about:, normal:)` used one of the two and dropped the other. `planar` takes `normal:` only.

**The names of sizes are full words.** Alex: "The size name changes are approved. And both forms of
hull syntax should work."

- `quad` and `rect` take `width:` and `height:`, not `w:` and `h:`. `cone` takes `radius_base:` and
  `radius_top:`, not `r_base:` and `r_top:`. An old name is `E-ARG`, and the message gives the new one.
- New names: `extrude(height:)`, `thicken(thickness:)`, `shell(thickness:)`, `offset(distance:)`,
  `revolve(angle:)`. The position stays legal. Both at once is `E-ARG`.
- The wire keeps its own parameter names (`w`, `r0`), so the IR does not change.
- `hull(a, b, …)` is legal beside `hull([a, b])`, as `weld` has both forms.
- `size_rename.py` renames a source file and keeps its lines.

**A `strut` is a profile and a thickness.** Ruled by Alex on AF-153: "yes to both, [...] strut uses
the thickness".

- `strut(box, t)` and `strut(cyl, t)` build a member of the thickness `t`. The cheatsheet had this form,
  and both kernels ignored `t`.
- A profile other than `box` or `cyl` is `E-ARG`. It was a box, without a message.
- A call as the profile is `E-ARG`, and the message names `strut(cyl, <thickness>)`. Alex: "yes, make
  the strut form an error". `strut(cyl(r, t))` used `t` and dropped `r`.
- The profile is a word, as it is written. So `let v = cyl(r, t)` and `strut(v)` is `E-ARG` too.

## An export stops at an image that does not load (RATIFIED by Alex 2026-12-29)

Alex: "Yes, the glb export command should stop with an error when an image can't be loaded. Maybe
it could get a force option to export it without the broken image. [...] But you're not going to do
that by accident. And even with force, it would still give a big warning."

This replaces the part of AF-142 that made the export warn and return 0.

- **`aitna export glb`** lists every image that the model uses and that does not load, with the
  reason and each part and channel. It returns a non-zero exit code, and it does not touch the
  output file. This covers a channel, a decal and an image inside a composed texture.
- **`--force`** writes the file and prints the list as a large warning. The missing-texture marker
  stays in place of the image. A channel holds a texture or a plain value and not both, so there is
  no plain value to use. A `normal:` channel is left out.
- Each option covers its own fault. `--force` does not permit a lost part, `--allow-partial` does
  not permit a broken image, and neither permits an error in the source. A program with both
  faults lists both.
- **The IDE** shows the same list before the download, and "Export anyway" is its `--force`.
- `check` and `review` keep `W-TEX-IMAGE` as a warning: they write no file.
- `crate_double_label` and `tex_image_probe` name images that are not in the repo, so an export of
  them needs `--force`.

## `linear(…) along path` (RATIFIED by Alex 2026-12-29, BUILT the same day)

A row of copies follows a path, with +X of a copy along the path and +Z up (R2 of the symmetry plan). The
op-sem has the law ("A row on a path").

- **Only `linear`.** `map` binds a value, and `grid` and `ring` need two dimensions. Each of them
  refuses `along` and shows the `linear` form.
- **One law with `sweep`.** The turn of a copy is that of the ribbon that `sweep` makes, so a row on the
  path and a row on the ribbon have the same places and the same `Z`. The direction is the exact tangent, as in `path @ t`.
  Since 2027-01-01 a copy on the ribbon has the path along its Y ("`tubular` names the sides …"), and a copy on the path along its X.
- **`offset:` is the distance along the path.** Nothing snaps: a row that is longer than its path is an
  error, because a silent change of a stated length is worse.
- **Open, for the next steps of slice 1:** one frame law for `path @ t` and `travel` (R1), which changes
  the wire; a warning for an `offset:` that does not divide a closed path; one row for each edge of an
  edge selection. (`path @ a..b` as the path builds since 2026-12-31, AF-225.)

## A tree of soft operators is one function, with rule C for a nested blend (RATIFIED by Alex 2026-12-29)

Alex, on the pictures: "The new shapes on the blending work look good. The blends should use the smooth
version without the jump, option C."

- **One field, one extraction.** `smoothmin`, `weld(…, fillet:)` and `offset` of a solid evaluate as one
  function of space (`rust/aitna-core/src/sdf.rs`, `aitna/bpy/soft.py`). A leaf has its true
  distance, by a formula or by a search of the nearest triangle. The old kernels made a mesh after
  each operator and sampled it again. A chain of 12 blends took 141 s and lost volume at each step
  (AF-179); it takes 0.2 s now.
- **The blend** of `n` pieces is `B = min over w of Σ w_i d_i − (k/2)(1 − Σ w_i²)`. For two pieces it is
  the polynomial of before. It is symmetric, `B ≤ min`, a piece acts only within `k`, and `|∇B| ≤ 1`.
- **A nested blend (rule C)** blends all the pieces by the reach that the calls share, and only the rest
  of the greater `k` belongs to its own call (op-sem §3.2 has the formula). Two other rules lost. To pass
  the value of the inner blend to the outer one makes the order count. To do so only for
  different `k` makes the form jump, by 1.1 % of the volume in the test, where two `k` become equal.
- **The gate near the surface is gone.** It copied a Blender node graph, and it had no reason in the
  definition. A blend grows a little: 1.7 % of the volume in `smoothmin_probe`, which includes the volume that the
  old kernels lost.
- **`smoothmin` takes each solid,** because each solid has a distance: a stretched sphere is a good
  piece. A flat shape or a path is `E-SORT` (AF-239).
- **Open:** the ring that a blend makes on a straight limb.

Evidence: `agent-plans/2026-12-29-soft-form-one-field.md`.

## A `finish` takes a list of parts, and a list of materials cycles over it (2026-12-30)

`finish [a, b, c] with: m` painted `a` only, in both kernels, and no checker spoke (AF-396). The user
ruled it (relayed by the coordinating session): "finishing every part [in a] list should work", with a
cycle of materials that wraps, "if you had 6 parts and 3 materials … ABC material, ABC material".

- **A list always counts its entries.** An array in the list is one entry, and `finish [bank] with: [a, b]`
  gives `a` to the whole bank. The form with no brackets keeps its meaning. One rule for each length of
  list is less surprising than a special case for a list of one.
- **A part that comes two times takes the last material**, as two `finish` lines do, and
  `N-FINISH-OVERRIDE` names it. An error would make the two spellings differ.
- **An entry that finishes nothing is an error that names it.** So is a `finish` on a `let` solid that is
  no part, which was silent before for one target too.
- **The wire does not change.** Each entry is a finish of its own, with one material.
- **A joint moves one part.** `hinge [a, b]` moved nothing and said nothing; it is `E-REL-SUBJECT`.

## `uv:chart` on a loft, a sweep or a revolve is a tile in metres (RATIFIED by Alex 2026-12-29)

A procedural pattern on a long surface was one atlas of at most 1024 texels, so a grain of 10 cm on
a road of 1 km was lost. An image with a `pitch:` already repeated there.

- **`uv:chart`** gives a pattern on such a part the projection that an image has: the box projection
  in metres, with a tile that repeats. The op-sem has the law ("The metre tile").
- **The default does not change.** With no `uv:` word a pattern is a solid field (ruling S1). On a
  banked road the two readings differ, so the author asks for the tile.
- **A part counts when a loft, a sweep or a revolve is anywhere in its value**, so a hole in a road
  does not change the texture of the road.
- **Widened 2026-12-30: each part counts, a plain box included.** The user answered yes to "Should
  `uv: chart` work on every part, plain boxes included?" (relayed by the coordinating session). Before,
  `uv: chart` on a whole box or a whole extrusion did nothing, with no message (AF-383). An author who
  writes `uv: chart` asks for a pattern on the surface, so each part, and each region with no chart of
  its own, now takes the box projection in metres. The default with no `uv:` word stays solid.
- **Later:** a composed texture that keeps its pitch and bakes one tile when its leaves have a
  common tile (0.3), and a period that is longer than 8 cells.

## Definitions nest at most 256 deep, and a `fn` with no end is an error (2026-12-29)

**Status: a fix of a crash (AF-118).** Alex has not ruled on the number.

- **Why a count and not the stack.** Two kernels must accept the same programs, and their stacks
  differ. 256 is six times the depth of the deepest corpus program, and each kernel can hold it.
- **Why the checker refuses only a use on every path.** The language has no conditional, but a
  stamp can make zero copies. So `map(count: min(n, 1)) of { i -> tree(n - 1) }` ends, and it stays
  legal. A use outside a closure and an `of` runs each time, and such a program has no value.

## `W-LEAN`: a load on a rail that is turned the wrong way about its direction of motion (RATIFIED by Alex 2026-12-29)

Alex approved the name, on the condition that the rule is not specific to the racetrack where the
defect was seen. It is a rule about a path and the rotation of what moves along it.

- **The subject** is the load of each `travel` and `slide` joint. The rule knows no vehicle, no
  wheel and no road. A tray that slides on a tilted deck gives the same row.
- **The verdict** is the correction and not the depth: the load cuts the surface, and one narrow
  interval of turns about the direction of motion makes it fit. RESEARCH, "The depth at rest does
  not find a vehicle that leans the wrong way", holds the measurement.
- **It is a `W-`,** because no correct model of the corpus gets it.
- **Not covered:** a wrong turn about the two other axes, and a load that cuts nothing.

The contract is the module note of `rust/aitna-core/src/review/lean.rs`.

## The `standard` tier names the overlap that it does not measure (RATIFIED by Alex 2026-12-29)

`W-OVERLAP` runs from the `animation` tier up. When two unrelated parts meet, a review at `standard`
has a `not_run` row for it, with the reason `tier`. Without the row, a report with no finding reads
as "no part goes through another part". The row is on about 3 of 10 corpus models, and the IDE then
shows "1 check incomplete" at its default tier. Alex accepts that.

## The section of a sweep is a function of the position on the rail (RATIFIED by Alex 2026-12-29)

    sweep(p, scale: { s -> … }, twist: { s -> … }) along rail

- **The spelling is a closure of `s`,** and an `Ease` or a constant is legal in the same place. The three
  denote one function of `s`. The blind round r63 compared three spellings (`aitna/eval/FINDINGS.md`). A closure is the
  only one that says a pair of different laws, or a law with a maximum in the middle, directly.
- **`s` runs from 0 to 1,** a fraction of the length, as in `rail @ s`. There is no second variable in metres.
- **`clamp`, `remap` and `smoothstep` take plain numbers,** so a closure can use them. See the amendment of the
  entry about the three maps.
- **No `screw` operator.** A `twist:` on a straight rail is the screw.

Op-sem §3.3 has the law, its limits, and the samples that the IR holds.


## The first direction of a swept profile: as drawn on a steep rail, Y up on a flatter one (RATIFIED by Alex 2026-12-29)

Alex: "For the direction rule, I guess the jump rule is acceptable as long as any situation where it
does jump is given a warning that steers towards the up vector. To resolve it explicitly."

- **The rule.** A rail that starts within 25.8° of vertical keeps the profile as drawn, tilted by the
  shortest rotation. A rail that starts flatter has the Y of the profile up. So a sweep straight up
  equals an extrude, and a level road never lies on its side.
- **`sweep(p, up: (0, 1, 0)) along rail`** states the direction. The Y of the profile then follows
  `up:`. The rule does not apply, and only a rail along ±`up` has no answer. That is an error.
- **Each case where the rule jumps gets a warning.** One source line that makes rails on both sides of
  the limit jumps: a param over its range, a clip, or the copies of a layout. The warning names the
  param and the value (or the two copies), and it gives the line with `up:` to write.
- **Why a jump and not a smooth rule.** Round the compass, the angle between "Y up" and "as drawn"
  makes one full turn at each steepness. So no continuous rule gives both. The gradual rule has the
  fewest bad directions, but it gives each rail between 25° and 50° a roll that nobody wrote.

What the build adds to this record (2026-12-29):

- **The wire.** `Sweep.law`, `Sweep.up`, `Sweep.start` and the frame law are part of IR 9.0. `start` is the exact start
  direction of a curved rail: the first section reads it, and the points on the wire do not hold it. The migration does not turn a
  profile.
- **The formula and the plain sentence** are in op-sem §3.7.1, "The frame of a direction". A `frame(normal: n)` and a `path @ s`
  with no `up:` read the same function as a sweep, one time at the start of a rail. `generative_mesh_laws.SAME_FORM`
  holds the two laws that follow: a sweep straight up is an extrude, and a copy at `rail @ s` stands as the section stands there.
- **The warning is `W-FRAME-JUMP`**, a rule of the review in the Rust kernel at each tier. The contract is the module note of
  `review/jump.rs`. The Python reference has no twin, because the rule compiles the program many times: 2 to 18 times for a model
  with no crossing. `geo_review_equiv.py` lists the code as Rust-only, with that reason. The IDE runs the review in its own
  worker, and no build waits for it.
- **`up:` holds at each point of the rail**, and not only at its start, as in `linear(…) along path`. A rail that runs along
  `up:` somewhere is an error with the place, and a rail that comes close to it gets the same warning.
- **`W-SEAT-TURN` is gone.** It reported that a `pivot` with no `up:` turns the part by a quarter turn (AF-138). The
  new frame of +Z is the identity, so the part does not turn.

## Game-engine targets start with smaller textures, and the author can set the size (RATIFIED by Alex 2026-12-29)

Alex: "exports should get a lower texture limit default, but the other thing about game engines is that
they often have texture quality settings themselves. So a game engine might even want multiple export
settings. So game engine export probably wants a configurable texture resolution setting."

- A named target of a game engine (`unity`, `unreal`, `godot`) has a lower default limit of the
  texture size than an export with no target. An export with no target keeps the full detail.
- The limit is an option of the export, in the CLI and in the IDE, for each target. A value that the
  author gives wins over the default of the target.
- The default numbers, the name of the option, and one command that writes more than one quality level
  are open. An engine makes the smaller levels from the largest one itself, so the plan must say what
  a second level in the file set gives that the engine does not.

## A copy of a shape with a `travel` joint moves as one piece (RATIFIED by Alex 2026-12-29)

An instance that is moved, turned or attached takes its track AND the part that rides on it, once. The
part stays on its own track, and the param of each copy still drives it. Before, the pose counted
twice for the riding part (AF-39). The wire changes for such a part, so the change opened IR 9.0: a
reader of 8.x would accept the file and roll the carriage wrongly.

- **What the carriage holds stays in its frame:** its parts, the child joints with their parts, the paint
  and the ports on them. From the pose they take the scale and the reflection alone. The law is opsem §5,
  "The pose of a travel rig".
- **`rail_turn` is a 3×3 matrix and not a quaternion.** A quarter turn is exact in a matrix. A quaternion
  holds the root of a half for it, and `W-ZFIGHT` then missed real pairs by one ulp.
- **An uneven scale of a rail that bends** has no right answer over the whole rail. The model is built, right
  at its rest pose, and `W-RAIL-SCALE` says so.

## A flush seat gets an inset only if a measurement shows flicker (RATIFIED by Alex 2026-12-29)

Alex: "inset only if there's real flicker. Since Blender does it, it might be worth considering if
it's a best practice." The seating-depth law leaves a flat face on a flat host exactly in contact. The
Blender backend then lifts the part by 5e-4 of the host (`realize.apply_seat_lift`, which is our code
and not a feature of Blender), and the Rust exporter does not. The measurement decides which of the two stays.

**The measurement (2026-12-29).** GLBs of the Rust core in three.js, 24-bit depth, near plane 0.1 m, a
model 1 m wide that fills 900 × 650 pixels, the worst of 6 views and 2 drawing orders. The number is the
count of pixels that show the wrong part.

| guest | placed | 3 m | 10 m | 30 m |
|---|---|---|---|---|
| block on a face | flush | 0 | 2 | 17 |
| | 1 mm in | 1 | 8 | 57 |
| plate level with the rim of its recess | flush | 424 | 1744 | 1047 |
| | 1 mm in | 0 | 5 | 292 |
| disc on a face | flush | 8157 | 9600 | 6284 |

- **A seat puts two faces against each other, and no viewer sees either of them.** So a flush seat does not
  flicker, and an inset makes its edge slightly worse. The lift left the Blender path, and both kernels now
  export the same place.
- **What flickers is a pair of faces that look the same way.** In 361 corpus programs `W-ZFIGHT` has 143
  such pairs of two parts. None of them is a guest and its host: 125 have no relation and 18 are two guests of one host.
- **See-through parts:** the GLB does not set `doubleSided`, and glTF then draws the front side alone.

## `W-ZFIGHT` reads the numbers that the file holds (2026-12-29)

**Status: built.** The Rust review rounds each world vertex to float32 before it asks for the exact plane of
a face. A renderer reads float32, and so does the reference in Blender.

- **Before,** a part that met the boolean kernel was in float32 and its neighbour in float64. One plane then
  had two values, and the review missed a pair that flickers, such as a plate level with the rim of a recess.
  A sum of two rounded numbers did the same.
- **The result:** the 12 pinned rows where the two kernels differed are gone from the `standard` and the
  `animation` tier. Five of the six wrong verdicts of `grammar_freeze/zfight_probes.py` are now the truth. The
  sixth, `sealed_cavity`, fires as the reference does; one ulp hid it before, and Part 0.2 owns it.
- **What stays for Part 3** (plane provenance): a plane that float32 itself cannot hold, as in `strut_caps`.

## A flat sheet on a face gets the lines of a decal (2026-12-29)

**Status: built.** Alex: "A flat disk on a surface feels like maybe it should just be a decal though?", and
"Other flat shapes on a surface should get the same treatment, not just circles."

- **No export changes the sheet.** A part keeps its name, its selectors and its joint, so a silent change into
  paint is wrong. The row of `W-ZFIGHT` gives the lines of the author's own program: the `surface` line that
  replaces the `part` line, and the `finish` that stays or the one to add.
- **The review never shows a line that the checker refuses.** It writes the new program, checks it, compiles
  it, and compares the parts. The mark must also paint the points that the sheet covered
  (`Decal::covers`). An `attach` uses the axes of the face and a mark stands upright, so on the walls `-X`
  and `+Y` of a box the line has `|> rotz(180°)`.
- **A thickness is the advice where paint cannot do the work:** an edge past the face, a see-through material,
  another part on the sheet, a `roll:`, a joint, or a shape that no mark takes, such as an `offset`. The review
  has no list of mark shapes: it tries the shape, and the checker answers.
- **The corpus has no such sheet** (0 of 361 programs), so the tests are written programs.
- The Blender review gives the same pair with the common text. The differential grades the pair.

## Fields: the name, what an author sees, and `k: 0` (RATIFIED by Alex 2026-12-29)

Alex: "yes, accept all four field sort recommendations". The page is
`agent-plans/2026-12-29-field-sort-rulings.md` on `feat/field-sort-foundation`.

- **What a field reads and gives shows only in a message.** An error or a warning says it in plain
  words: "this texture changes with the time, and a GLB material cannot". An author never writes a
  list of inputs.
- **`Field` is the name of the sort**, in the spec and in the compiler. `Texture` stays the word that
  an author reads for a field that a material uses. The tag `Field` on solids goes first.
- **`distance(s)` and `inside(f)` are words of the spec only.** The present words cover each case that
  has a build, and a free `inside(…)` can give a solid that is empty or has no end. The question opens
  again after the first experiment with soft bodies, with a blind test of the words.
- **`smoothmin(a, b, k: 0)` is the plain union.** Both kernels read 0 as the default 0.05, so a join
  that gets sharper as `k` goes to 0 jumped back to soft at 0.

## A flat shape that lies on a face is a decal (RATIFIED by Alex 2026-12-29)

Alex: "A flat disk on a surface feels like maybe it should just be a decal though?", and then: "Other
flat shapes on a surface should get the same treatment, not just circles. This is also a general
problem with decals. I think the decal implementation is like not actually fully done because it
doesn't support more complex geometry."

- No kernel lifts a flat sheet off its host. `W-ZFIGHT` gives the lines of the decal for that program,
  for each flat shape. The compiler does not rewrite the sheet, because a part has a name, a joint and
  selectors that a decal does not have.
- The decal gets the rest of its build: each flat shape ("A mark accepts any flat shape" above), its
  own metal and roughness in the GLB, and layouts on a cylinder wall. How a decal lies on a surface with
  two curvatures is open.

## Only a solid that flickers sinks, and only in the export (RATIFIED by Alex 2026-12-29)

The question was: "is it okay to sink solid parts a tiny amount at export, only where they really
flicker?" Alex: "yes to both". It completes "A flush seat gets an inset only if a measurement shows
flicker".

- A solid guest whose face lies in one plane with a visible face of its host sinks by a tiny amount in
  the exported mesh. Both kernels use one rule. The IR, the review and the measurements keep the exact
  model.
- Each other part keeps its exact place. The lift of each flush guest in the Blender backend
  (`realize.apply_seat_lift`) goes.
- The author gets a row that names the pair. The export does not move a part in silence.
- **Not built yet.** No corpus program has such a guest and host (DEFERRED, "An export that sinks a solid").
  The lift of the Blender backend is gone, and `W-ZFIGHT` now finds a plate that is level with its recess.

## Two symmetry changes go to main: #119 and #135 (RATIFIED by Alex 2026-12-29)

Alex: "yes to both, merge #119 and #135 once green". #119 gives warnings for symmetry that an author
writes by hand and that has an error or a shorter form. #135 gives `linear(…) along path`.

## Contact is touch or overlap, with no share of a size (RATIFIED by Alex 2026-12-29)

The question was: switch to the "really touching" rule and fix the two models it caught? Alex:
"1, 2, 4, 5 approved".

- Two parts are in contact when their meshes touch or overlap. The only tolerance is what the meshes
  lose there: the chord error of the curved faces that meet, plus the rounding. It is not a share of the
  scene (0.003 of its diagonal, since `f1ba6db3`) and not a share of a part. RESEARCH, "`I-CARRY`'s
  contact tolerance scaled with HALF the rotor's z-extent", has the case against a share of a part.
- Measured on 357 programs: 99 rows of `I-LOOSE` go, and each was false. The result is the same at scale
  0.01, 1 and 100. The write-up is `agent-plans/2026-12-29-contact-tolerance.md`.
- The ground rule of `W-FLOAT` keeps its tolerance for now. It is known to be too large on a landscape.
- The copies of one part that one joint moves give one row of `W-FLOAT`, with their count, one example and
  all their names (relayed by the coordinating session, 2027-01-01). WHY: `inlaid_table` with its inlay
  raised has 166 parts in the air for one reason, and 166 rows hide each other warning.

## `field(s)` retires (RATIFIED by Alex 2026-12-29)

Each solid has a distance, so the word has no effect. It gives an error that says to remove it. In 0.2.0
the checker accepts the word and the build refuses it, so no working program loses anything.

## `--texture-size N` is exact, for all materials or for one (RULED 2026-12-31)

The user: "We might eventually also add a specific texture resolution size. So if somebody wanted 8K for some reason, they could ask for it",
and then: "Sure, we can have all these export options." This replaces the ruling of 2026-12-29, where `N` was the largest size. WHY: the
rule for the detail stops the growth and not `N`. On `bombe_chest`, "at most 4096" gave the same 12 sizes as no option, so a person
who asked for more got nothing.

- **`--texture-size N`** is the width of each picture that the export bakes, up to 8192. A solid material can have half as many rows, when they hold
  its charts. A plain colour has no picture, a picture with `image:` keeps its size, and a pattern in a 1-D strip keeps the strip.
- **`--texture-size walnut=4096`** is one material, by the name that the author wrote. It goes before each other choice. A name that no
  material with a pattern has is an error that lists the names.
- **`--max-texture-size N`** is the old meaning: a limit for the sizes that the export chooses. It never raises the limit of a target.
- **`--texture-memory 64MB`** is the graphics memory of ALL pictures of the model, in place of 128 MB, or of 64 MB for an engine. The unit is needed. An
  `image:` and a pattern that repeats along a surface keep their size and count first, and the solid patterns share the rest. Below
  the usual sizes, the step that costs the least visible detail for its memory goes first, down to 256 pixels. Without the option no size
  goes below the usual one. More memory lets the file grow too, one byte for eight.
- **The budget counts an exact size and never makes it smaller.** The report says when the total is over the budget.
- **Two choices for one material are an error:** an exact size of all with `--texture-detail` or `--texel-size`, and an exact size above the limit.
- **A browser refuses 8192.** `kingwood=8192` on the chest took 4.0 GB of memory and 260 s in the command, on a busy machine.

### The IDE keeps every version of a design, and one action is one version (2026-12-29)

`ide/src/history/` records a tree. A version is a complete state and never changes: the program,
its imported workspace files and the slider values. WHY complete states, and not differences:
each version stands alone, so a damaged one costs no other, and equal texts are stored once.

- **An action makes a version, not a keystroke**, and only when the program compiles. A tree
  with a card for each keystroke or each error has no use as a map of ideas.
- **A look is not a move.** The viewport shows another version read-only until the user chooses
  "Continue from here". A second state that a person can edit would need a rule for conflicts.
- **The versions name their own parents, and the current version belongs to a tab.** Two tabs, and
  later two agents, therefore write without a lock and lose nothing.
- **The rules are pure modules with JSON cases, over a storage interface of one function.** Another
  host of the editor brings its own storage and runs the same cases.
- **The file is a contract**: `ide/HISTORY_FORMAT.md`.

### Checkpoints are the map, and the small edits are between them (2026-12-30)

The user ruled it: the end of a request to an agent is a named checkpoint, and each edit between two
checkpoints, of the agent or of a person, is nameless and collapsed. This replaces "one request is one
version".

- **The versions stay equal, and `checkpoint` is a mark.** WHY: the end of a request is known after its
  last version exists. A second version with the same state would say nothing. Compare, star,
  archive and "Continue from here" therefore work on a small edit too.
- **A star or a name makes a checkpoint without a write of `checkpoint`.** WHY: a star that the user
  removes then leaves no trace, and a file from before the field opens in the same way.
- **`turn` marks the versions of one request, and a row does not go across its start.** WHY: the edits
  that a person made before the request stay apart from the edits of the agent.
- **An agent never writes over a text that it did not read.** Each write names a revision, and a stale
  one is refused with the present text and the changes. WHY no automatic merge: two edits on
  different lines can pass the checker and still make another form than either author meant.
- **A drag is one edit, made at the release.** The editor goes back to its state before the drag and
  then takes one change. WHY not a drag outside the undo list: CodeMirror moves the older undo steps
  through each such change, and a step on the same number then restores the wrong text.

## The size of each exported texture comes from what a viewer can see (RATIFIED by Alex 2026-12-29)

Alex: "yes, the new texture rule and limits are good". The rule gives texels where the picture gains by
them, and a limit stops the total. Over the 25 models that change, the files go from 100 MB to 104 MB and
the graphics memory from 1,283 MB to 1,256 MB. So the rule does not save in total. The largest model goes
from 235 MB of graphics memory to 107 MB.

- The normal export has a limit of 128 MB of graphics memory for one model.
- A game engine target has a limit of 2048 pixels for one side and 64 MB. Both are settings of the export.
- The gloss of a material counts in the loss of its bumps. Without that, a polished plate gets soft.

## A value outside the declared domain of a param is an error (RATIFIED by Alex 2026-12-29)

Alex: "Range error is approved." The code is `E-CONSTR`, as the operational semantics say. It holds for an
instance call, for `--params` of `export` and `review`, and for a clip that drives a param past its domain.

- There is no rule that a full turn admits any angle. A param that counts turns, or a phase that wraps,
  declares no domain: `param phase: angle = 0`. MEASURED: 7 of 74 params with a full-turn domain change the
  form when the angle grows by one turn, and one of them was a real fault (`block_and_tackle`).
- The message names the domain, and says to leave out `in` if the param takes any value.

## A mark on a curved body lies like a sticker (RATIFIED by Alex 2026-12-29)

Alex: "And yeah, decals should be like stickers." The mark keeps its shape and size on the surface: a point of
the mark goes to the surface along the geodesic from the anchor. On a flat face and on a cylinder wall this is
what the language does now, so no model changes. No new syntax. A projection in a direction can get a word of
its own later; that is not ruled.

The other way was the grid of the surface. On a ball it gives a badge from 46 % to 139 % of its size.

**BUILT 2026-12-30 for a cone, a sphere and a swept tube** (op-sem §3.9), for `finish`, `emboss` and `engrave`, alone
and in a layout. **BUILT 2027-01-01 for the sides of a loft, an `extrude` and a `prism`**, which `tubular on` names now. The plan is `agent-plans/2026-12-29-marks-on-curved-hosts.md`. A projection is not
ruled (DEFERRED).

## Motion follows the exact curve, and only an export setting approximates (RATIFIED by Alex 2026-12-29)

Alex: "animations and a live view should both follow the exact curve. Like the language is exact
curve denotations and exact geometry denotations. [...] the only time there should be any kind of
snapping there is an intentional export proceeding parameter. [...] that's an authoring decision. Not
even authoring, that's an export decision, right? About what you were actually using the model for."

- **One law for a point on a path.** The pose of a part that travels along a path is a function of the
  exact curve, in the still export, the clip and the live view. Before, the pose law (`rigmath.py`,
  `rigmath.rs`, `pose.mjs`) read a flattened polyline, and the two answers differed by up to 0.099 rad
  (AF-305). The `travel` vectors of `rigmath_golden.json` and section 5 of the operational semantics
  change with this ruling.
- **An approximation is a lowering, and a setting of the export names it.** A file format with keys or
  triangles cannot hold a curve, so an export samples it. The number of samples is a choice of the
  person who exports, for the use of the file: a model far from the camera can take a coarse path.
- **No other stage approximates.** A checker, an evaluator or a view that flattens a curve and does not
  say so has a defect.

## A finish fills a solid and covers a face; `density:`, `inside:`, `break` (RATIFIED by Alex 2026-12-29)

Alex: "definitionally finishing a face is not volumetric", then, after the blind eval r57: "yes, approve
the wording and both defaults, start building". The evidence is in
`agent-plans/2026-12-29-inside-material-density-breakable.md`.

- **The dimension of the target decides.** `finish T with: m` fills `T` if `T` is a `Solid`: `m` gives the
  look of each point of the body, and its weight. If `T` is a `Surface`, `m` covers those faces and adds no
  weight. This is the behavior that a `finish` had before; it is now the law.
- **`density:` is a key of `material(…)`**, in kg/m³. It is not a clause of `finish`, because one material
  must not have two weights.
- **`inside:`** is a clause of `finish` and a key of `material(…)`, with one meaning:
  `finish P with: a inside: b` is `finish P with: b` and `finish (faces(P)) with: a`. There is no head `coat`.
- **`break P with: fracture(…)`** is a statement. `P` stays whole in the view. An export for a consumer that
  can use them holds the whole part and its pieces.
- **Default 1:** the `gap:` of a break is 0, so the pieces fit together in the shape of the whole part.
- **Default 2:** the old faces of a piece keep their finish. Only the faces that the break makes show the
  inside. A hole that the author cuts keeps the surface finish (ruling of 2026-12-28).
- **No guess for a mass.** An export that needs a mass stops with an error that names the part whose material
  has no density.

## `break [a, b, c] with: fracture(…)` breaks several parts with the same cracks (RATIFIED 2026-12-30)

The box of all the parts together gives one set of cells. A piece is all that lies in one cell, of all the parts:
one rigid body, with the materials and the mass of each part in it.

**Why.** The cells of a `fracture` come from the box of its solid. So an inlaid table that breaks part by part
cracks in one pattern in the board and in another in the inlay, and no cross section shows the layers. Parts with a
joint between them are an error in one break, because a piece cannot hold two parts that move.
Plan: §8 of [agent-plans/2026-12-29-inside-material-density-breakable.md](agent-plans/2026-12-29-inside-material-density-breakable.md).

## A model that breaks exports as two files (RATIFIED by Alex 2026-12-30)

Alex, by dictation: "Breakable models exporting as 2 files is improved" (approved), in answer to that question.

`aitna export glb crate.aitna` writes `crate.glb`, the whole model as before, and `crate.pieces.glb`, the pieces at their
places. Each piece is a node at its centre of mass, with the dynamic body of `OMI_physics_body`, a convex shape, and
`extras.mass`. The whole model has only its look: a body on it would make each model fall.

**Why.** Measured with Godot 4.5 and Blender 5.2: Godot drops a second scene with no message, and both show the pieces of
`KHR_node_visibility` on top of the whole model. A second file is correct in both, and Godot reads each piece as a
`RigidBody3D`. The cost is that each file has its own textures. Unity and Unreal are not tested.
The measurement is in [agent-plans/2026-12-29-inside-material-density-breakable.md](agent-plans/2026-12-29-inside-material-density-breakable.md).

## A param can pick a named thing: `param x: Shape in <a, b> = a` (RATIFIED 2026-12-30)

The kind of a param can be a sort: `Material`, `Vec3` (a colour), `Solid` or `Shape` (any geometry, also an
assembly with ports and joints). Its choice set lists values of that sort, and the default is one of them.

**Why.** Designs numbered their options and tested the number (`map(count: when_is(wheel_style, 1))`), so the
number had no meaning for a reader, and the editor could show only a number. The meaning is substitution: a
build with the option `v` is the program in which the param is `v`. There is no new value and no new syntax,
because the grammar accepts the form already.

**Evidence.** Eval r58: 4 of 4 cold authors used it correctly. Without a description, 1 of 4 wrote exactly this
form and 3 wrote `choice in <names>`, so that spelling gets a hint.
Plan: [agent-plans/2026-12-30-named-choices.md](agent-plans/2026-12-30-named-choices.md).

## An ignore names its warning, and an ignore that does nothing says so (RATIFIED 2026-12-30)

`# aitna-ignore: CODE` answers one kind of warning. Three rules:

1. A directive that silences nothing gives a warning, "this ignore matches nothing". A rule that did not run in
   this command does not count as a miss.
2. A directive with no code is an error.
3. A row reports one finding. `W-OVERLAP` gives one row for each pair of parts, so an answer for one pair does not
   hide another.

**Why.** Silence must be a choice that an author made and can read. A typo that does nothing, a directive that hides
each code, and one row for many findings all hide a finding that nobody looked at (AF-37).

## `weld` makes one solid (RULED 2026-12-30)

One mesh that is not one solid has no meaning for an author. The spec said `∪`-fold, and both kernels put the meshes together instead. The kernels
follow the spec now. Before, glass showed the walls inside, a mass counted the overlap twice, and a
seam had no edge to bevel.

- **The rule.** `weld(a, b, …)` is `a ∪ b ∪ …`. Walls inside are gone. Items that do not touch stay two
  bodies in one part, as `∪` gives them. Each face keeps the material and the name of its item.
- **An open surface has no inside,** so a `weld` of one is refused (`E-SORT`, `E-CAP`). `group` keeps
  things apart in one part.
- **This ends the ruling of 2026-08-05** ("`_join` parity"), which made the port follow the reference and
  not the spec.
- **What moved.** Of 48 files with a `weld`, six: `desk_fan`, `turnstile`, `spiral_conduit`,
  `millipede_declared`, `woodland_camo_jerrycan` and `weld_probe`, with 29 parts in all. Volumes fall by
  0.3 % to 39 %, by the overlap that counted twice. The black areas on two of them are gone. The
  pictures of the six were approved on 2026-12-30.

## `finish [a, b, c] with: …` paints each entry, and a list of materials cycles (RATIFIED by the user, 2026-12-30)

One material paints each entry of the list. With a list of materials, entry `i` gets material `i mod n`: six parts
and three materials give A B C A B C. This is the cycling law that `finish` has over the copies of an array. An
entry that is an array counts as one entry.

A list in `inside:` follows the same law, on its own count: `finish [a, b, c] with: m inside: [p, q]` fills
`a` with `p`, `b` with `q` and `c` with `p`. This reads the ruling above for `inside:`; it is not a second ruling.

**Why.** Before, only the first entry got the material, with no message (AF-396).

## A decal stands upright on each wall (RATIFIED by the user, 2026-12-30)

The top of a decal points up on each of the four sides, as for a picture in a material. Before, a decal on +Y, −X
or the bottom stood on its head until the author turned it. A `rotz` turns it from the upright position.

## A design that breaks exports as two files (RATIFIED by the user, 2026-12-30)

One file holds the whole design and one holds the pieces.

**Why.** The pieces carry the inside material on each broken face, so their file is much larger (a painted crate:
35 KB whole, 3.2 MB in pieces). A game loads it only when something breaks.

## The names of the material library, and one module (RATIFIED by the user, 2026-12-30)

The user approved the look of the metals and the woods ("the woods and metals look good to move forward"), and then, on the
names below and on default values for the params of a `fn`: "yes to both, new names and default values for functions".

- **One module**, `import std "materials" as mat`. There is no module `metals` or `woods`.
- **The name of the thing is the material:** `mat.brass`, `mat.walnut`, `mat.oak` (white oak). A finish stands in front, `mat.brushed_brass`.
- **A coat has ready values and a function:** `mat.anodized_blue`, and `mat.anodized_aluminium(colour: …)` for any colour.
- **A wood takes its trunk as a param with a default**, `fn walnut(trunk: Frame = along_x)`. So `mat.walnut` has its grain along X,
  and `mat.walnut(trunk: …)` turns it.
- **A brushed metal is a finish ON a metal:** `mat.brushed(colour, roughness, metal: mat.brass)`. The lines cover the metal, and the
  metal gives the weight and the look of a broken face. With no `metal:` it is steel, and the page says so.

**Why these names.** They are what four cold authors wrote (round r62, 2 Haiku and 2 Sonnet, one shot each), who knew only that a library exists:

| | what the authors wrote | the first draft |
|---|---|---|
| module | 4 of 4: one module `materials`, alias `mat` | `metals` and `woods` |
| brass | 4 of 4: `mat.brass` | only `brushed_brass` |
| oak | 4 of 4: `oak` | only `white_oak`, `red_oak` |
| wood | two: `mat.walnut`; two: `mat.walnut(trunk: frame(…))` | only the call |
| blue anodized | two: `mat.anodized_aluminium(colour: …)`; one `mat.anodized_blue`; one `mat.blue_anodized_aluminium` | `anodized(anodic_blue)` |

**Limit.** The cheatsheet of that day had an example `import "lib/materials" as mat` with `brushed_steel` and `brass`, so these two names and
the name of the module are not clean guesses.

## A mark stands upright (RATIFIED by Alex 2026-12-30)

Alex: "Decals should stand upright by default."

- **The rule.** The `y` of a mark is `+Z` projected on the face. On a face that is nearly level the mark
  keeps the axes of the chart, on the limit that a picture in a material has.
- **Why not the axes of the chart.** The `v` of a wall runs down on `+Y` and `−X`, so a label on the front
  of a model stood on its head. The warning signs of `hazard_rail` did.
- **The chart does not change.** `@ (u, v)`, the layouts and the seats of parts read the same axes as
  before. Only the profile turns.
- **The rule is in the mark,** so `emboss` and `engrave` follow it too. A letter must not turn when an
  author changes `finish` to `emboss`.

## The param of a `fn` can have a default value, and a bare name calls the `fn` (RATIFIED by the user, 2026-12-30)

The user's words, on the question of the default values of a `fn`: "yes to both, new names and default values for
functions".

    fn walnut(trunk: Frame = along_x): Material = …
    finish shelf with: mat.walnut
    finish leg with: mat.walnut(trunk: mat.along_z)

A `fn` behaves as a `shape` does. A bare name of a `fn` whose params all have a default is the call with no
arguments, as `part a = w` is `part a = w()` for a shape `w`. The rule is §4.3 of the semantics.

**Why.** Four authors used the materials library with no help. Two wrote the bare name and two wrote the call.
Before, the bare name passed both checkers and stopped the export (AF-415).

**No place has two readings.** A `fn` is not a value in Aitna: both checkers refuse a call through a `let`, an
argument or a binder that holds one. The one place that takes a function by its bare name is the right side of a
pipe, and there the name stays the function.

**Why a pass on the AST.** A variant of the `fn` stands beside the `fn`, so the default has the scope of the `fn`
with no rule of its own. Each reader of a call (the evaluators, the rig, the lints) sees a plain `fn`, and the IR does
not change. The other way, a default at the call, would need a rename of each name that the caller hides.

## A `wave` of `pitch: p` repeats every `p` metres (RATIFIED by the user, 2026-12-30)

The coordinating session asked the user "Should wave patterns repeat at exactly the size you write? I
recommend yes", and relayed the answer: yes.

- **The rule.** The conversion from `pitch:` to the scale of the kernel holds the factor `π²/10` for `wave`
  (`texbake::pitch_scale`). A `scale:` keeps the count of the Wave node of Blender.
- **Before.** The period was `p·π²/10`, which is 0.987 p, so a `wave` and a `noise` of one pitch did not
  share a period (AF-293).
- **The cost.** Each picture with a `wave` of a `pitch:` moves by 1.3 %.

## A count is not a distance (the user ruled, 2026-12-30)

Two rules that go together, in both checkers. The list of the cases is §3.4 of the semantics.

1. **A count in the place of a distance is `E-SORT`:** at a param of a `fn` or a `shape`, and in each built-in slot
   that is a distance (`cube(n)`, `move((n, 0, 0))`, `gap: n`). The reason of the user: both are types, so one is not
   the other, unless the author converts it on purpose.
2. **A count times or divided by a number is a plain number.** The user: "Count times bare number could convert to
   the simple number type". This changes the kind arithmetic of 2026-07-29 and 2026-08-17 for the count, where a
   plain number kept the kind.

**Why rule 2.** `0.2 * n` is the size of `n` things, and it was still a count, so rule 1 alone refused the correct
program. A first form of rule 2 kept the count for a whole number. It refused `box((-3 * bays, …), (3 * bays, …))` in
`speedway.aitna`, where a bay is 6 m wide, and accepted the same line with a bay of 6.5 m.

**A count times a count stays a count.** The words of the user do not cover it. By the principle, "is the result a
number of things?", `rows * cols` is one.

**One table says which slots are distances:** the column `distances` of `vocab.SIGNATURES`. A generated case puts a count
in each numeric slot of each head and compares the answer with the column, in both languages.

**The type holds the integer and not the text.** `Whole` (a plain integer) and `Counted` (a vector with a count in it)
are facets of the type. So `let k = 1` and `n - k` give the same answer as `n - 1`.

**Measured.** No program of the 1,303 `.aitna` files needed a repair.

**Not in the rule:** a bare copy index, `move((i, 0, 0))`, and the other pairs of numeric sorts at a param.

## One number is no vector at a param of a `fn` (RULED 2026-12-30)

One number, or a count, for a param that is a `Vec`, `Vec2` or `Vec3` is `E-SORT` at the call, and so is such a default.
The repair is `(1, 1, 1)`.

**Why.** `move(1)` is an error, because one number has no direction. In `fn f(v: Vec): Solid = cube(1) |> move(v)` the
checker reads `v` as a vector, so `f(1)` passed both checkers and stopped the export. A check of the body alone is not
sufficient: `move(2 * v)`, or a `v` that goes through a second `fn`, stays late. The sort of the param is the
contract, and the call is the place where the author can repair it.

**What it refuses that did build:** `fn g(v: Vec): Solid = cube(v)` with `g(1)`. No program of the 1,385 `.aitna` files
gives a number to such a param.

**Not in the rule:** a built-in slot that takes one number or a vector (`scale`, the size of `cube`, the `gap:` of
`grid`, `offset:` and `at:` of a layout on a face or a path).

## A word after `:` that names no sort is an error (2026-12-30)

`let tan: Colour = (1, 0.5, 0)` passed, and the value had no check of its sort. `E-SORT` now names the nearest sort. `Colour` gives `Vec3`,
because the language has no such sort today. A new sort makes its name legal at that time.

The kind of a `param` and the kind of the DOF of a joint follow the same rule (AF-457): `-> s: wibble in 0..1` is `E-SORT`.

## No file with a value that is no number (2026-12-30)

The export has one guard at its end: each float of an accessor and each number of the JSON chunk is a number that a 32-bit float
holds, or no file is written. `--allow-partial` does not change that.

**Why at the end.** `acos(2)` was the case that somebody found. A check of `acos` alone leaves each other way to such a value open (a very
large size, a very large strength of a light), and a viewer shows an empty scene with no reason. The checker and the build still refuse
the cases that they know, because there the message names the expression.

## An exported material has the name that the program gives it (RULED by the user, 2026-12-31)

"Materials should always be getting their actual names." A material with no `name:` was `aitna_finish.004` in the GLB (AF-454), also
one of the standard library. It now has the name of the `let` or the `fn` that makes it: `brushed_steel`, `oak`, `file_red`.
`spec/aitna_asset_ir.md`, "Material identity", has the rule.

- **The outermost name wins.** `brushed_steel` calls `brushed`, which calls `material`. The author wrote `brushed_steel`.
- **A second name changes nothing.** `let b = a` is one material with two names, and one material has one slot. So the slot has the name
  that makes the material. A material of the library that is a `fn`, such as `mat.walnut`, is new at each use, so `let top = mat.walnut`
  is `top`.
- **A material in a finish has the name of its part,** `lid_finish`. It has no name of its own.
- **`label` is a field beside `name`.** `name` is what the author states, and the naming law compares it. The label is the one place where
  a `let` round an expression changes a file, so the law leaves it out.
- **The plain name goes to a material that has a face.** Before, a finish that another one covers took `aitna_finish`, and the file
  began at `.001`.

**What it costs.** A script that looks for `aitna_finish.004` finds nothing. That number changed with each new finish.

## A number can have an exponent (RULED 2026-12-30)

`1e-05` is a number (AF-445). Before, it was a parse error.

- **The value is exact.** `1e-05` is the rational 1/100000, as `0.00001` is. No float is on the way, so the two texts give the same IR.
- **The exponent goes from -300 to 300.** A larger one makes long integers in the exact layer. Measured with a few products and sums of
  one number: 300 digits cost nothing, 1,000 cost 0.1 s, and 10,000 cost 5 s. A float ends near 308, so no model needs more.
- **A bad exponent is an error of the lexer,** with the text of the correct form. `1e` was a number and a name before, and no program
  could have the two side by side, so no accepted program changes its meaning.
- **What we write does not change.** A slider and an edit write the digits as before.

## The direction of a face selector on copies is that of each copy (RATIFIED by the user, 2026-12-30)

The coordinating session asked the user "Should a face direction on repeated parts mean each copy's own
direction? I recommend yes", and relayed the answer: yes.

- **The rule.** `finish (planar(normal: n) on bank)` reads `n` in the frame of each copy, before the array
  places it, and paints the outermost face of each part of each copy. The operational semantics,
  § appearance, has the text.
- **Before.** The cheatsheet said this, and neither kernel did it. Both read the direction in the world: in
  a ring of 8, four copies had paint, each on another side. A stair had paint on its highest step only. On an
  array of assemblies Blender painted the highest part, and the Rust kernel painted each part (AF-235).
- **Why.** Equal parts in a ring look equal, and a finish inside the shape of the copy already gave this
  picture.
- **`planar` is one face, also on `bank.cap`.** Before, `planar` on a member of an array painted every face
  within 33° of the direction. `solar_concentrator` used that for a mirror of several facets. It now says
  `faces(…)`, and its export has the same bytes.
- **The wire is IR 9.0.** The backend needs one direction for each copy, and an older reader would paint a
  turned copy wrong with no message.
- **Not in this decision.** The `axis:` of a wall selector on copies stays in the world (AF-425).

## A `part` is geometry (RULED 2026-12-31)

`part b = 2`, `part b = steel`, `part b = point((0, 0, 1))` and `part b = [cube(1), sphere(1)]` are `E-SORT`. Before, both checkers
accepted them, and only the export stopped.

- **What stays legal.** A Solid, a Surface, a group of them, `empty`, and a value whose sort the checker does not know. No program of
  the corpus gets the error.
- **A Path and a FrameSet keep their warnings.** `W-PATH-PART` and `W-FRAMESET-PART` name the repair already.
- **One mistake has one message.** A part whose value has an error of its own gets no second one.
- `surface` and `finish` with a group of numbers stay with `agent-plans/2026-08-16-value-returning-map.md`.

## A clip is a block, and one clip plays at a time (RULED by the user, 2026-12-31)

`clip NAME = { animate … }` names the motions that play together. Operational semantics §9.3.1 has the rules.

- **Why the program names its clips.** Before, only `--clip` did, an option of one command. So the review played all motions
  at once, and it reported a clash for two arms that no motion moves together. Authors put factors in their formulas to switch
  one motion off while another one plays. The review and the export now read one list of clips.
- **Why a block and not a list.** Four cold authors once wrote `clip walk: gait, bob`, a list of channels. In a list a joint has
  one `animate`, so it has one timing in all clips: "close, then lift" and "lower, then open" have no spelling. In a block each clip has
  its own range, period and curve. In round r59, three of four authors with no hint wrote a block.
- **A joint that a clip does not name is at rest.** It is the rest-hold that `--clip` always had ("Animation export: N keys always").
  A player can then go from any clip to any other one, and no joint keeps a pose. `ide/test/clips-player.mjs` plays the 25 pairs of
  `clip_probe` in three.js.
- **One `once` line makes the clip play one time,** and a line that repeats runs until it ends. With the common period of all lines,
  a wave of 2 s with a breath of 4 s would play the wave two times.
- **A joint does not move in a clip and outside the clips.** A player starts `loop` with each clip, so such a joint would get two motions.
  The error can become a rule later. A rule cannot become an error.
- **`gripper__grab` is the clip of an instance,** and the copies of one layout share it. Nobody named the copies apart. The merge of draws has
  the same rule.
- **`clip` is no reserved word.** A part can be a clip. The statement needs a name after the word, so the two are never mixed up.
- **The body stays flat in the AST.** Each line of the block is an `animate` statement with the name of its clip. The readers of
  the `animate` lines, about thirty in each kernel, see the lines with no change.

- **A clip that moves a `param` of an instance needs one instance.** A param that a shape animates has one value for all its instances
  (`anim.rs::Clock`), so `left__grab` would close the right gripper too. The build refuses two such instances, and names the repair:
  give each its own param. A motion that nobody asked for is worse than an error, and an error can become a rule later.

## An error is for what must not render, and a tier says which poses are checked (RULED by the user, 2026-12-31)

The user, on a jump between two steps of a `sequence`: "Definitely not an error because it's renderable, errors are things which we don't,
can't, or shouldn't render because they are mathematically incoherent." And: "yes, keep the tiers and mark intended snaps per line with an ignore."

- **An error** is for a program that the kernels do not, cannot or must not render, because it is mathematically incoherent. A program that
  renders gets a warning at most. This is the rule for a new code. Nobody went through the old codes yet.
- **A tier says WHICH poses the review checks**: the poses of the clips (`animation`), or the whole range of each joint (`mechanism`). It does
  not say how strict the review is.
- **`W-ANIM-JUMP` is one warning, and no tier changes it.** `check` gives it, and `check` has no tiers.
- **A snap on purpose is marked on its own line**, with `# aitna-ignore: W-ANIM-JUMP` on the line of the step that jumps. A model can be exact
  inside and snap in a game. The comment hides that one jump, and the text of the warning names it.

## A `sequence` plays clips one after the other, and each joint starts at its first value (RULED by the user, 2026-12-31)

`sequence extend = [{ animate door once period: 1 }, { animate leg over 90°..0 once period: 2 }]`. Operational semantics §9.3.3 has the rules.

- **Why the word.** `clip grab = [close, lift]` was read as "at once" by one of two cold readers, and nobody read `sequence` so (round r62).
- **The rule of the starting value.** A landing gear that extends has its leg folded while the door opens. With the rest value before the first
  move, the leg stands out and then jumps in. Three of four authors with a list stopped at this question.
- **A step with no name.** Two free authors wrote `then` between lines, and a block in the list is nearest to that. It makes no animation of its
  own, so a file does not fill with halves of a motion. A NAMED clip is always one.
- **The lowering makes one ordinary line for each joint.** Its `ease:` runs the steps. So no reader of the lines, about twelve in each kernel, has a
  case for a sequence, and an instance, a clock and a part that moves worked with no change. The `domain` is the hull of the ranges, because the
  tables of a view and the test for a dead line read it.
- **A jump is a warning.** A cut can be wanted, and it renders: see the ruling on errors above.

## A `rangeset` states which joints move together (RULED by the user, 2026-12-31)

`rangeset cut = [blade_out, lift over 45°..90°]`. Operational semantics §9.3.2 has the rules.

- **Why.** The `mechanism` review tested the box of ALL axes and said `W-CLASH`. For a body with two arms that is false. Authors
  wrote interlocks into their formulas for the tool alone, and one changed the rest pose of a model to pass.
- **Why a list.** Each cold author who had to guess wrote one (rounds r59 to r61).
- **Why the word `rangeset`** (RULED by the user, 2026-12-31). A pose is ONE fixed position, and this is a set of ranges that a machine uses
  together. The first word was `poses`. The words `mode`, `joint_group`, `motion` and `moveset` were looked at. The word is new to a reader, and
  that is accepted: an author meets it late and can look it up. `poses`, `motion`, `mode` and `moveset` in its place give an error that names it.
- **A pose that no set states is `I-REACH`, and not silence.** The range of a joint says that the parts can meet there. The row says so
  one time, with a count, because the pairs outside the sets can be many. `--list-reach` groups them by the two joints where the chains of the
  two parts divide, so two arms are one entry and not one for each pair of fingers. The user: "the foundational check collisions on every single
  slider in every single parameter range is still useful". So the box of all axes is searched with the same poses as without a set.
- **The review searches each pair, and the samples are its starts** (2027-01-01). RESEARCH, "A search down the distance of two parts", has the
  numbers. What it finds in a set is `W-CLASH`, and outside the sets `I-REACH`. It only ADDS poses, and each pose takes the same test as a sample.
- **An axis in a set is not tested alone.** The blade hits the rack with the boom at rest, and the brief of that model calls it normal. A joint
  with a wrong range is still found, because its set takes the full range. An axis in no set is tested alone, over its range and not at its ends only.
- **A model with no set is tested as before.** So a new model loses no test, and no golden moved.
- **The names are those of `animate`:** a joint, a param or a DOF. A joint that follows a formula is an error with the param to write. To take
  it in silence would test one joint and leave its param at rest.
- **A value outside the declared range is an error.** The set states what happens, and the range states what can happen.

## `left.swing` names a joint of an instance (2026-12-31)

Operational semantics §9.3.4 has the rules. The user wants clips, sequences and sets on a large machine, and such a machine is made of sub-shapes.

- **Why the dot.** It is the spelling of a port, `gun.tip`, and of a target, `finish left.arm`. So no new syntax.
- **Joints, and no params.** A param of an instance belongs to its call. A line from the outside would be a second value for it. All instances
  that leave a param out share one clock too, so `animate left.flex` would move the right gun. A coupled joint is the same case, and the message
  gives the repair.
- **The name of the joint only.** `animate a` in the own shape takes a DOF name too, and that made `I-ANIM-NAME` necessary. The new place starts without it.
- **An array is all of its copies**, as in `finish legs.shin`. One copy alone has no spelling: the number of a copy can move with an edit.
- **The host has the last word** on a motion outside the clips. The clips of the instance stay, because one clip plays at a time.
- **The wire does not change.** The rows have the id of the joint, as the rows of an own joint do.

## An export merges the copies inside a named part (RULED 2026-12-31)

`aitna export glb` gives an engine few draws. `--merge parts|all|none` says how far, and `parts` is the default. This replaces the
ruling of 2026-12-28, where the merge was off by default.

| level | the key of one draw |
|---|---|
| `parts` | the nearest moving node, the names from the root to the part, the material by value and by the name that the program gives |
| `all` | the nearest moving node, the material by value |
| `none` | the part itself: the file of the writer, byte for byte |

**Why `parts`.** Two body panels of one steel are one solid piece for a mechanic, and two things for an author who gave them two
names. The copies of a layout have one name, and nobody named them apart.

- **The names come from the compiler.** `PartNode::names` holds the names and the indices of the copies, written where the id is
  made. The text cannot say it: `arm__2` can be a name. The instance records cannot either, because a `mirror` with no binder has none.
- **A merged node** has the name of its parts, with only the indices that all of them have: `legs__post`, or `legs__1__screws`
  below the joint of leg 1. At `all` it is `merged` or `JOINT__merged`. A name that is taken gets `_2`.
- **Nothing merges across a moving node.** That is a joint, the node of a part that moves with no joint, and each target of a clip.
  So no pose changes. Joint nodes keep their names and transforms.
- **What stays alone:** a transparent material (`BLEND`, transmission), because a viewer sorts those draws; and each form that
  the pass does not know (a morph target, a skin, a node with an extension).
- **The value of a material** is all that a viewer reads, with the bytes of its pictures. The record
  `aitna_texture` is none either, so two copies of one wood in two frames combine when their pictures are equal. `aitna_flow` is a value,
  and a material that a clip drives combines with no other.
- **A name that the program gives does not go at `parts`.** Two such names with one value stay two materials, because a game looks for
  a material by its name and recolours one without the other ("An exported material has the name that the program gives it"). `steel`
  and `steel.001` are one name. A name from a part, `lid_finish`, and `aitna_clay` are no given names: such a material goes into the
  first given one with its value. At `all` each equal value becomes one, and a given name stays before a made one.
  `AssetIR::material_names` holds the given names, and it is not on the wire. The rule costs no draw in the seven models that I measured
  (2026-12-31), and two materials: `hexapod` has 18 at `parts` and 16 at `all`.
- **Nothing goes silently.** `extras.aitna_merged_parts` lists the parts of a node with the triangles of each one.
  `extras.aitna_merged_materials` lists the names that went, with each texture record that differs. A part that keeps some of its triangles
  names the other node in `extras.aitna_merged_into`.
- **What does go:** a UV set that no texture reads, and a picture that no material reads.
- **The pass reads a finished GLB and writes another** (`rust/aitna-wasm/src/realize/draws.rs`). The writer, the viewports and the export
  button of the editor do not know it. The pieces of a `break` do not merge: each one is a body.

**The limit of 32 KiB for a copy waits for a ruling.** Copies share their vertices in the file, and a merged mesh cannot. So a draw that
goes costs the bytes of one copy, and a larger copy stays apart. Only one model of the measurement grows much without a limit,
`inlaid_table` (292 draws, 10.8 MB): with 32 KiB it has 126 draws and 11.3 MB, with 128 KiB 29 draws and 21.2 MB, and with
no limit 20 draws and 31.0 MB. Instancing (above) is the way to have both.

Draws and size, measured 2026-12-31:

| model | none | parts | all | materials |
|---|---|---|---|---|
| `inlaid_table` | 292, 10.78 MB | 126, 11.30 MB | 126, 11.30 MB | 217 → 17 |
| `night_runner` | 58, 10.14 MB | 58, 10.13 MB | 22, 10.24 MB | 38 → 20 |
| `bombe_chest` | 31, 9.89 MB | 31, 9.89 MB | 16, 9.88 MB | 17 → 14 |
| `stewart_platform` | 70, 6.18 MB | 65, 6.29 MB | 46, 6.29 MB | 53 → 8 |
| `iris_hatch` | 76, 3.11 MB | 76, 3.11 MB | 62, 3.27 MB | 44 → 22 |
| `hexapod` | 154, 1.30 MB | 149, 1.36 MB | 128, 1.39 MB | 49 → 18, `all` 16 |
| `speedway` | 238, 155.7 MB | 238, 154.8 MB | 124, 157.9 MB | 141 → 114 |

## `--decals layers` gives each mark its own mesh and material (RULED 2026-12-31)

`aitna export glb --decals baked|layers`. `baked` is the default: a decal is in the pictures of its host, the file is as before byte for
byte, and it is the fastest to draw. With `layers` a game changes the colour of a mark with one number and an emblem with one picture,
and the host keeps its own material, so its pattern can repeat.

- **One decal on one part is one node, one mesh and one material.** The node is a child of the node of the host, so it moves with it. It has the
  name `HOST__SURFACE`, and its material has the name of the `surface`: `door__badge` and `badge`. `extras.aitna_mark` holds
  the name on both. The compiler keeps the name in the record of the finish. The wire does not carry it, because a name is no
  part of the denotation.
- **The mesh is the faces of the host below the mark**, so a flat mark covers no hole and a mark on a drum bends with it. A rectangle, a
  disc and each other convex outline of one loop and at most 64 edges CUTS those faces, and then the mark needs no
  transparency. For each other outline the faces are cut to the box of the mark, and the alpha of a picture holds the
  outline. The same holds for a decal whose cut outlines have more than 4,096 edges together.
- **A picture holds only what a number cannot say.** One colour is `baseColorFactor`. An outline in one colour is a white picture with an alpha,
  so the number still changes the colour. The metal, the roughness, the light, the light through the body and the bumps are the mark's own.
  A `flow:` band runs across the box of the mark, on a UV set of its own.
- **No value goes silently.** `baked` cannot hold `transmission:` and `flow:` of a decal, and says so with `W-FINISH-DROPPED`.
- **A mark on a part whose size moves has morph targets of its own**, with the weights of its host. A mark has a size in metres, so on a
  flat face that keeps its direction the targets slide the mark and keep that size (`decal/carry.rs`). On a wall that
  changes its radius or its height, on a face that turns, or where an edge of the face cuts the mark, the mark follows its face and stretches. A mark in a
  picture always stretches. The export measures the distance against the program at each key, and names the decal with
  `W-ANIM-GEOM` when it is more than the tolerance of the part.
- **The picture has one cell for each shape of mark, not for each mark.** 120 equal dots share one cell. An atlas over all decals would save
  no draw, because each decal is one draw already and two decals have two materials that a game can change.
- **The distance from the host is `2 · max(z² / (n · 2²⁴), size / 65535)`**, with a view distance `z` of 20 m, a near plane `n` of 0.1 m and the
  largest side `size` of the host. The first term is the model of `W-ZFIGHT`. The second is the step of an importer that
  rounds positions to 16 bits, as Godot does. That is 0.48 mm up to 15.6 m. A mark on a mark stands one more step away.
- **A mark on a cone, a ball or a bent tube is the same sticker as in a picture.** Each corner of a face goes through the chart of the mark. A
  pattern with a `frame:` has another look at each place, so such a decal has one cell for each mark.
- **`alphaMode`:** a mark with no hole is `OPAQUE`. A mark with holes below another mark is `MASK`. Each other mark with holes is `BLEND`. Two
  `BLEND` meshes on one face are wrong, because a viewer sorts them by their centres: the upper mark was gone in 3 of 8 views.
  With the rule it is there in all 8, in three.js and in Godot 4.4.1.
- **The merge** (above) takes marks as it takes parts, with one exception: `BLEND` marks may merge when their hosts are opaque. Two such marks
  that cover each other have an opaque host between them, so their order does not matter. On a transparent host they stay apart.

Costs, measured 2026-12-31 with `--merge parts`, baked / layers:

| model | draws | triangles | file, kB | texture memory with mipmaps, MiB |
|---|---|---|---|---|
| `warning_placard` | 2 / 2 | 300 / 302 | 35.0 / 14.1 | 0.67 / 0.33 |
| `breakable_crate` | 9 / 9 | 19192 / 19204 | 3730.6 / 3754.5 | 22.67 / 24.00 |
| `reactor_drum_label` | 2 / 2 | 188 / 240 | 13.2 / 9.4 | 0.67 / 0 |
| `decal_placard` (5 decals) | 2 / 6 | 44 / 238 | 93.1 / 21.4 | 10.67 / 0.67 |
| `bullseye_target` | 2 / 3 | 188 / 388 | 85.6 / 15.0 | 10.67 / 0 |
| `mark_shapes` | 10 / 11 | 7196 / 7971 | 703.2 / 340.5 | 53.33 / 7.33 |
| a wall with a checker and one mark | 2 / 2 | 12 / 76 | 118.9 / 135.5 | 16.00 / 21.33 |
| 8 flaps with a hinge and a mark each | 16 / 16 | 96 / 608 | 23.1 / 16.7 | 0.67 / 0 |

A baked mark costs a draw also, because its faces have a material of their own.

## A count is never rounded (RULED 2026-12-30)

The user: "an error for a fractional count instead of a silent [rounding] is much better" (AF-447).

- **The checker decides, and not the build.** An expression where a count is expected must be known to be whole. So the author sees the
  error at once, and a slider for `length` never stops a build that worked at another value.
- **The type carries the proof.** `Integral` is a facet of a number that has no fraction, as `Whole` is for a plain integer. It goes
  through a `let`, a block and a closure. `Whole` could not do it: `n + k` with a `Whole` k is a count, and `n + 2 * n` is not.
- **`count` and `index` are a promise,** so each value that gets one of the two sorts is checked too: an argument, a default, a `let`
  and the result of a `fn`. Without that, `fn half(n: count): count = n / 2` was a hole.
- **`Scalar` proves nothing.** A helper `fn when_is(…): Scalar` that serves as a count needs `: count`. The alternative was to look into
  the body of the `fn` at each call. Then a change inside a `fn` can break a program far from it, and the message has no clear place.
- **The build refuses too,** where the checker has no sort to read: the element of a list.
- **The `W-CLASH` sweep asks for whole values of a `count` and an `index`.** Before, it asked `iris_hatch` for 14.541 blades: the ring had 15
  copies at the step angle of 14.541, a model that no user can build.

## A seed is a whole number (RULED 2026-12-31)

The ruling: a fraction in `seed:` is a static error, "the same way it does for counts" (AF-456).

- **A seed picks one of a list of arrangements,** so no value lies between two of them. With `param r: ratio in 0..1` and `seed: r`, each
  small move of the slider gave an unrelated pattern, and no message said that the param had the wrong sort.
- **It is the count rule, and not a second one.** `vocab.WHOLE_ARGS` has the three heads that read `seed:`, and one check reads the table.
- **For a param, the text names the sort first.** `floor(r)` of a share is 0 at each value but the last, so it is legal and does not help.
- `hash(i, k)` and `rand(lo, hi, i, k)` stay as they are. Their arguments are inputs of a hash and have no slot `seed:`.

## Conformance tests the kernels and not the models (RULED 2026-12-31)

The user, 2026-12-31: "Compiler conformance testing is not meant to run on modeling at all, and should be fast even on
compiler development, with an intentional deeper conformance job run periodically (daily? Our development pace is high
enough that seems reasonable, weekly could be too long)". So there are three speeds:

1. **A change of a model** runs no comparison with the reference kernel, and it moves no golden. `models.yml` runs our own
   kernel on the changed models: checker, export, GLB validator, review, and the test of the model in
   `rust/aitna-cli/tests/models`.
2. **A change of the compiler** compares the FIXED set: each program of `aitna/eval/programs` but the names in
   `grammar_freeze/daily_only.txt`. Only the fixed set has goldens in the repository, and a golden is a contract for it alone.
3. **Each day** `conformance-daily.yml` compares every program on `main`: the fixed set, `daily_only.txt` and the gallery.
   The reference side lives in a store in the cache and not in the repository.

`grammar_freeze/corpus.py` is the one place of the rule. `corpus.py --check` runs in the Python gate: a program is in the
fixed set or in the daily run, a name in the list exists, and no golden belongs to a program outside the fixed set.

WHY the models leave: the gallery took 62 % of the time of the eight gates, and it alone reached 677 of the 41,900 lines
of `aitna-core`, 1.6 %. Each change of one model also cost a bake of the reference, up to an hour. A test
program of more than 8 s left too, unless it holds a past difference that no short one holds. Five small programs hold
differences that only a large model showed before: `face_identity_probe`, `nested_frames_probe`, `pick_probe`,
`break_probe`, `rare_forms_probe`. The daily set reaches 351 lines of `aitna-core` that the fixed set does not.
The eight gates
took 186 s on 4 cores on that day, and 950 s before.

### The fixed set is small programs, each aimed at one thing (RULED 2026-12-31)

The user, 2026-12-31: "Regular PRs should be running a focused suite of dedicated regression test models aimed at specific
features, compositions, and interactions", and on the programs of the eval rounds: "they were written to exercise the syntax of
a specific feature and are typically quite minimal. So they are actually a much better source of focused test models. Granted, a
real test model could be potentially even more focused and small."

So the eval programs stay. The measure showed where the cost was: 24 of 334 programs took 241 of 411 core-seconds, and the programs
that repeat others took 17. The slow ones moved to the daily run in two steps, and small programs reach the same code. The 24 alone
reached 1879 lines of `aitna-core`. About 280 of them have no small program now, and 80 of these are patterns, which the cases of
`texture_equiv.py` compare one by one:

- `soft_chain_probe`, `soft_offset_probe`, `soft_shrink_probe`, `soft_weld_probe`, `baked_paint_probe` and `mark_row_probe` replace them.
  Two past changes of the kernels moved only slow programs: one function for a tree of blends (#133), and marks of any flat shape.
  Both move the new programs, which was the condition for the change.
- Twelve programs hold what nine models showed of the language: `clock_through_fn_probe`, `clock_in_nested_paint_probe`,
  `held_ease_probe`, `port_on_moving_part_probe`, `hung_from_curve_probe`, `tram_on_bend_probe`, `chain_on_clock_probe`,
  `two_kinds_on_a_ring_probe`, `row_on_ribbon_probe`, `turn_about_own_middle_probe`, `mount_on_elbow_probe` and `coral_arms_probe`.
- `together_*` is the first program of each page of `docs/language/together`. The PAGE is the source (`gen_docs_programs.py`), so
  an interaction that the docs promise is one that both kernels agree on. The first run found a fault of the reference (AF-497), and
  a small program for a fault that only `sensor_tower` showed: Blender's exact solver drops faces, here where a cutter ends flush.
- One program for each of seven repaired defects. Coverage does not prove that a defect is SEEN: with an old defect put back, the
  complete fixed set of that day stayed green for six of ten. For five of the six a Rust test went red. For AF-310, a cut that
  stops at a facet, no `aitna-core` test did, and none of the ten `aitna-cli` test files of the check.
- `rust/aitna-core/tests/small_programs.rs` has numbers that geometry gives and no build, because a comparison of two kernels is
  blind to a defect that both have.

The time went down less than the recorded seconds promise. On one machine with 4 cores the eight gates took 204 s with the set before,
186 s after the first step, and 142 s after the second. Most of what is left is the start and the reference side of each program,
so a further cut of programs is not the way to a faster gate. The gain is what the set sees.

A new program shows ONE thing, and its first line says what. Measure its time: a small program is not always a fast one. The first
`baked_paint_probe` took 30 s, because the comparison calculates each texel of a noise in Python, and it takes 2 s with a `wave`.

WHY the reference side of the daily run is baked and not trusted: the first full bake of the fixed set found a golden of
`chain_probe` that was older than the reference kernel, and it hid a difference (AF-486). `--seed-cache` had recorded it as new.
So a row of the index says which inputs its golden was really baked from (`baked`), and the daily run bakes a row where that is old.

Four past differences have no program in the fixed set. Each was found at one placement in a large model, and nobody has written a
small program that shows it. The daily run alone holds them, and a small program for one of them is welcome:

- A turn breaks the coincident faces of a boolean (`octopod_strider`; RESEARCH).
- A cutter whose mesh lines run along those of the skin leaves an open edge in Blender (`night_runner`; RESEARCH).
- The Blender mesh folds a flat face when an operand has faces on one plane (`stewart_platform`; TECH_DEBT).
- The first corner of a non-convex face can point the wrong way (`sensor_tower`; RESEARCH).

What we pay: a difference that only a large model shows appears up to one day after the change, not in the pull request.
A red daily run opens one issue with the programs and the commits since the last green run.

**The repair of such a defect comes with a small program (RULED 2026-12-31).** The gallery stays in the daily run, because a large
model is a rich source of edge cases that nobody expects. When the daily run finds a defect on a large model, the repair adds a small
program that shows the same defect. The program goes into `aitna/eval/programs` and joins the set that each pull request compares. Do
not add the model.

**The reference does not review the motion of six large models (2027-01-01).** They are `strike_craft`, `inlaid_table`,
`portal_harbor_crane`, `hexapod`, `octopod_strider` and `solar_concentrator` (`corpus.NO_MOTION_REVIEW`).
The tiers `animation` and `mechanism` build the parts again at each pose and each size. For one model that took the
reference 40 min to 2 h, and the run was as long as the slowest model, so more machines did not help. A release waits for that
run. Everything else of these models stays in the run: shape, material, texture, clips, wire, and the review at rest. The past
differences that only a large model showed were all in the shape. Our own kernel still reviews the motion, in
`rust/aitna-cli/tests/models`. What we pay: a difference of the two kernels in the motion review of such a model is not seen,
unless a smaller program shows it too. The report names the six models each day. A model goes
on the list only when it has such a test, so `stewart_platform` (25 min) stays in the run.

A program that the daily run cannot compare is not green. The report names it, and `daily_known_gaps.json` gives the reason
of each known one. A new one makes the run red.

No gate measures time against a limit: a hosted runner is too uneven. `corpus.py --check` prints a warning for a program of
the fixed set above 8 s, from the recorded times.

### No showcase model in the tests of a pull request (RULED 2026-12-31)

The user, 2026-12-31: "Complex models, like showcase models, like the Octopod, should not be running in testing on regular
PRs anyway. Regular PRs should be running a focused suite of dedicated regression test models aimed at specific features,
compositions, and interactions". So a test has one of two places:

- **It tests one model:** `rust/aitna-cli/tests/models`. The daily run takes it, and so does a pull request that changes the
  model, a library that the model imports, or the test.
- **It tests the compiler:** it gets a small program of its own that shows the feature. The same holds for a check that
  walks over all programs: `corpus.tested` gives it neither the gallery nor `daily_only.txt` in a pull request.

`model_files.rs` holds the first half. A model test that no file compiles, that names no model, or that has no path in
`models.yml` is red. A test that only a release build runs is red when no job makes that build.

What we pay: a change of the compiler that breaks a mechanism of a showcase appears in the daily run, up to one day later.

### A pull request renders only the assets whose export changed (RULED 2027-01-01)

The render parity compares a Blender render with a render of our GLB, on 25 assets. A pull request renders the assets whose
GLB differs from the one of `main`, and none when no GLB differs. The daily run renders them all. A push to `main` exports the
25 GLBs and keeps their hashes in the cache (`tools/ci/parity_exports.py`). With no hashes, each asset renders.

WHY: the three jobs took 27 minutes of machine time for each push, and the GLBs were the same as before in 51 of 59 commits.

What we pay: a change of the reference side alone (`aitna/bpy/`) renders nothing in its pull request, so a fault there appears
in the daily run, up to one day later. A manual run of `blender.yml` on the branch renders each asset before that.

### A release needs a green daily run on its tree (RULED 2026-12-31)

The user, 2026-12-31: "yes, block releases until the daily run passes". `release-cli-deb.yml` publishes only when a green
run of `conformance-daily.yml` exists for the same TREE. A promotion makes a new commit with the content of `main`, so the
commits differ and the trees do not. With no such run the job stops and prints the command that starts one. It does not
start one itself: the run can take hours, and a job that waits for it holds a second machine.

## A finish names its part by the id of the part (RULED 2026-12-31)

The user: "yes to both, use the better rule for joint limits" (AF-431, AF-433).

- **`finishes` follows `parts`, and not the other way.** For a shape inside a shape the finish had `arm::stud::dome` and the part
  `arm::stud__dome`. The id of a part is what each reader holds, and this side moved 11 lines in 2 goldens.
- **The compile writes it at its end,** in one place in each kernel, from the list of the parts. The migration of an older wire uses the
  same function.

## A joint that a formula drives has its exact range (RULED 2026-12-31)

- **The range is exact, or it is `null`.** A reader takes `domain` as a limit. A bound that is wider than the range would show a slider
  that moves a part to a place where the program never puts it. Interval arithmetic gives such a bound for `a - a`.
- **The rule is a rule for two parts of a formula,** and not two rules. Parts that share no param combine exactly. Parts that share a
  param combine exactly when the param moves the result in one direction through both. It covers "each param occurs one time" and "the
  formula is monotone in each param".
- **A function that jumps has no range.** The values of `floor(3 * a)` have gaps, and the end of `mod(a, 1)` is not reached.
- **A migration leaves `null`.** The wire has no formula, so an older file cannot give the range.
- `cyclic` reads the declared range alone, as before.
- The proof is `aitna.test_dof_range`: over a grid of the params no value is outside, and both ends are reached, for a table and for
  random formulas. The Rust test reads the table and wants the same bits.
- **One range for all builds of a shape.** The options of a pick are in the program before the evaluator reads it, so a formula
  that read `tint.y` had the range of the current option, and the wire called it exact. `picks.py` and `picks.rs` now mark a joint
  whose formula reads a pick, and it has no range. The tests hold the law and not the cases: `domain` is equal with each option and
  at the ends of each param, and it holds `rest`.

## Paint by direction takes a curved face whole (RULED 2026-12-31)

The user: "paint by direction towards the cylinder wall should probably just select the whole cylinder wall. [...] it's meant to be an
exact denotation, and [...] segments of a cylinder wall are a precision issue, not actually something that the language specifically
refers to" (AF-311).

- **`finish (faces(s, normal: n))` names faces of the shape.** A flat face looks along its normal, within 33°. A curved face is one face
  and is taken whole when it looks along `n` somewhere, within the same 33°. So on a block with a bore, a side takes the wall of the
  bore too, because a part of that wall looks the same way. Before, it took a strip of it.
- **A touch at a seam does not count.** A rounded edge looks along +Z only where it meets the top. There the face along +Z is the top, so
  paint on the top does not run over the rounded edges. A direction that is a little off +Z lies inside one rounded edge and takes it.
- **What one curved face is:** the facets that one operand made, joined where the exact normal goes on. The band of a `bevel` or a
  `round` along an edge is a face, a smooth rim has one band, and each corner of a `round` is a face. Without that, the twelve edges of
  a rounded cube are one face, and paint on one edge paints all of them.
- **A hull of curves and a soft blend** have no exact normals, so there each facet is still judged by itself.
- **As geometry too:** the next entry.

## Building on a curved wall takes the whole wall (RULED 2027-01-01)

The user, about `faces(s, normal: n)` as geometry: "if you were attaching something, it would be attached to [...] multiple sections of the
curve mesh, because the mesh is just an approximation. It is meant to be a single curve." (AF-311).

- **A member of `faces(s)` is a face of the shape,** in a `map`, under `∂` and in a `finish`. `map(faces(cyl(0.1, 0.2)))` has three members. So
  the count does not change with the detail of the mesh.
- **`normal:` takes a curved face by the rule of paint.** It is taken whole when it looks along `n` somewhere that is not only a seam. On a
  block with a bore, the side takes the wall of the bore too. `planar(normal: n) on s` names the one flat face.
- **The angle stays 15° for geometry and 33° for paint.** The ruling is about what one face is. It does not change which flat faces a selector
  takes.
- **A slab on a face keeps the exact outline of the face.** The rim of a cap is a circle, so the side of `f |> thicken(t)` is smooth there.

## The detail of an export: geometry and textures are two options (RULED 2026-12-31)

The user: "I think we want to have separate geometry detail and texture detail export settings."
`aitna export glb --geometry-detail` and `--texture-detail`, each `low|standard|high`. The first one was `--quality` for a day, in
no release, so there is no alias. The design and the measurements are in
[agent-plans/2026-12-31-export-quality.md](agent-plans/2026-12-31-export-quality.md).

- **The geometry** is one error. A facet of `low` is at most 0.02 % of the size of the model away from its curve, and one of `high` 0.005 %. `standard` is the
  default and keeps the fixed counts, byte for byte. A count that the author wrote is form, and no detail changes it.
- **The textures** are one loss: the limit of `raster_budget.rs`, which a viewer sees in a view of 1500 pixels: 10 steps of 255 at `low`, 5 at
  `standard` and 2.5 at `high`. The user saw five models at each level and said "The levels look fine." `low` also lets a raster be smaller than its first size. The budget of the file stays, and the report names each material that it holds back.
- **Neither changes the other.** An automatic texture size reads the mesh, so the textures come from the mesh of `standard`.
- **A size that the author gives goes first.** The detail chooses up to `--max-texture-size N`. With `--texel-size`, or `--texture-size N` for all, there
  is nothing to choose, so the two together are an error.
- **A part that a geometry detail would damage keeps `standard`,** and the report names it with the reason. Never a silent change.
- **A contact of two parts counts when it is deeper than the error,** because the detail promises an error up to that. Two faces that come into one
  plane flicker, so they count at each depth.

## A cut moves the outline of a face of the shape (RULED 2026-12-31)

The user said "start the bevel fix" to `agent-plans/completed/2026-12-30-exact-offset-of-a-cut.md`, after a picture of a lever: 20 mm asked, 10.6 mm
built, and a thin strip that floats over the hub.

- **A curved wall is one face.** A cylinder wall is a row of flat facets in the mesh. The outline that a cut moves is the one of the whole
  wall, so it can go over the line between two facets.
- **Both kernels do it (Q1 = a).** The reference has its own cut for this case, `aitna/bpy/sheet.py`, because Blender's bevel works on
  facets. The other choices were a reference that is the worse picture, or a reference that needs the Rust binary.
- **One pull request, not two (Q2).** The plan wanted the lever first and the crossing pipes later, because edges of the outline can vanish
  there. A lever with a cut of 20 mm needs that too, and it is one rule: a step of a curve can vanish, a straight edge cannot.
- **The new cut runs only where the plain cut has trouble** with a facet of a curve. Everywhere else the mesh is the one of before, to the bit.
- **When the new outline does not fit,** the old cut and its message stay.

## A mark wears with the paint below it (RULED 2026-12-31)

The user: "The decal item is an easy yes" (AF-462).

`alpha:` of a mark takes a Texture. On each channel of a mark, a pattern with a stated `frame:` reads the PART, at the point of the host
below, and a pattern with no `frame:` reads the footprint of the mark. This lifts a part of ruling S4, which gave `frame:` to a SOLID
leaf only: a mark refused it.

- **The `frame:` says which space the author means.** A label with its own grain and a label that wears with the hull are both
  common, and one mark can have both. So the choice is at the leaf, and not on the `finish` or on the channel.
- **The alternatives:** `alpha:` that always reads the part needs no frame, but one channel then reads another coordinate than the others. A
  word on the `finish` makes the whole mark read the part, and then no grain of its own is possible.
- **`alpha:` of a part stays a number.** A part with holes in its cover is a question of its own: the order of the
  transparent surfaces, and what is behind them.
- **`stretch:` with no `frame:` on a mark is `E-ARG`:** it stretches along the normal of the frame.
- The host of a mark is flat or a round wall, so each texel of the raster of a mark has ONE point of the part (`Host::point` in
  `decal.rs`), and the raster holds the worn mark in each viewer.

## A cut takes the whole of a seam (RULED 2026-12-31)

The user, on pictures of three ends of a cut (it goes on round, it fades to zero, it stops with a face): "go with the whole seam for
bevels" (AF-482).

- **The rule.** A `bevel` or a `round` with no selector takes each edge that turns by more than 40°. The seam of two curved bodies can go
  through 40° on its way. When the cut takes a part of a seam, it takes the whole of it, also where the seam is flatter than 40°.
- **The 40° stay for every other edge.** A seam that is flatter over its whole length gets no cut.
- **A seam is a chain of edges between the same two walls,** and a wall is a flat face or one smooth surface. The angle does not find it: a
  wall with few facets turns more at a facet line than two bodies do that nearly touch.
- **A selection does not grow.** `edges(…)` names whole edges of the shape already (AF-393), and a range `edge @ lo..hi` has its own stops.
- **With no room, the kernel builds the largest width that fits,** and the message names the place. Before, it built the width at which the
  first facet vanishes, and that was often under 1 % of the width.
- **A clean cut goes before a wide one.** Where the old cut was wider but folded a face, the new one is narrower and has no fold.
  This holds for each cut, with a selector and without one, also beside a hole or at the edge of a flat face, where the message was
  `W-CUT-WIDE`.
- **A cut that ends at an edge that stays sharp stops with a flat face.** The line of that edge goes on, and the cut ends on it.
- **The narrow width is a stopgap and not the meaning.** The user on the corner of two posts: "the fillet radius should remain the same.
  First of all, that is unquestionable because that's actually authorial intent." The radius that is written is the goal. A ball of the
  full radius has an answer where a face has no room too: it pivots over the edge of that face. Until the kernel builds that, a clean
  narrow cut with its warning is better than a folded face (AF-482).

## `bend(along: path)` bends a straight solid, and its material with it (RULED 2026-12-31)

The user saw three ways to give wood a grain along a curve and chose this one: "go straight to bend". The study with its pictures is
`agent-plans/2026-12-31-grain-that-follows-a-bend.md`. The meaning is op-sem §3.6, "The bend".

- **It is an operation on a solid and no option of a material.** A wood that follows a rail without a bend would be a lie about how the
  part is made. A `sweep` is a piece that is sawn from a plank, and its grain goes straight through. A `bend` is steam-bent or laminated.
- **`x = 0` lies at the MIDDLE of the path,** because a `cube` is centred. A `move` along X before the bend slides the solid.
- **A longer solid goes on straight** beyond each end, and `I-BEND-LONG` gives both lengths. A chair bow has straight ends.
- **It does not stretch.** A size that fits is `length(path)`. A silent stretch would change a size that the author wrote.
- **No `Faces` and no `Edges` on the result.** A selector by direction would name another set of faces for each path.
- **The wire holds the exact pieces of the path.** The first build held its points, as a `Sweep` does. A reader with the points alone made
  other steps than the export, and it refused a hoop whose ends meet.
- **The fold test reads the exact curvature.** The first build read the steps of the mesh, so a cone was built at one detail and refused at
  a finer one.
- **A mesh takes more steps than a sweep where the path turns tightly.** A thin pipe hides a turn of 16° in one step, and a board does not.

## `length(path)` is the arc length of ONE path (RULED 2026-12-31)

The user: "use length(…) for curves", and "a wiggly catmull rom has a length that we want to be able to measure".

- **The word is `length`.** `arc_length`, `arclength` and `len` give an error that names it.
- **Each path has one,** and none is too complex. Where there is no closed form, the kernel integrates the exact curve until the error is
  below 1e-12 of the length. The old rule had a fixed count of steps and no bound: a very sharp turn was wrong by 2e-6. `@ t` and the
  charts use the same function, so a place on a path and its length agree. A value that was good before keeps its bits.
- **No sum and no silent first one.** Several paths are an error, and so is a list: `length` does not count.
- **An edge of a solid counts when its form is known without a mesh.** That is a box, and the rims of a `cyl` and a `cone`. A number from a
  mesh would change with the realizer, and the two kernels would not agree. For another edge the author binds the path that makes it.
- **The number is INEXACT** in the value layer. π and an integral are no numbers of the exact field, and one rule is simpler than a rule for
  each kind of path.
- **The arithmetic is in the crate `aitna-measure`** (the user: "the measurement functions feel like they deserve their own crate"). It takes
  numbers and gives numbers. Its one dependency is `libm`, because the sine of an arc must have the same bits on each platform.

## `edges(s)` names real edges only (RULED 2026-12-31)

The user: "Edges should only return real edges." (AF-490).

- **A line between two facets of one smooth surface is no edge.** The facets are the precision of the mesh, as for paint and for
  `faces(normal:)`. It holds for a selector of a cut, a rail of a `sweep` and a target of `map`. A wire frame of a cylinder is its two rims.
- **A real edge can be flat.** The seam of two bodies is an edge at each angle, also under the 40° at which a cut with no selector stops. So
  `round(edges(s), r)` cuts it and `round(r)` does not.
- **No edge at all is an error,** and not an empty result: a cube that is rounded all over has none. The text says how to draw a wire frame.

## `round(r)` fills the inside edges first, and then rounds the outside edges (RULED 2026-12-31, built for posts and for flat faces)

## A written distance is built, or it is refused (RULED 2026-12-31)

It follows from the rule that a program denotes what it says (AF-499).

- **The spacing of a layout on a face is the distance that the text gives, or the call is an error with a repair.** No reading gives another
  distance without a message.
- **`(a, b)` is a vector and `a..b` is a range, and the checker decides by the sort.** A build has one pair of numbers for both. Before, a row read
  `gap: (1, 0)` as the band from 1 to 0. Each of the seven rows in the repo with a pair meant a step. *Rejected:* to read `(d, 0)` as the
  step `d`. A row has one axis, so the second number has no meaning, and `gap: (0.1, 0.9)` would stay a guess.
- **A length range starts at the edge, `u = 0`.** §3.8 said so already, and the builds read it as fractions.
- **A step by position is the step by name**, as in free space.

## `round(r)` fills the inside edges first, and then rounds the outside edges (RULED 2026-12-31, built for two posts)

The user, on pictures of the corner where the top of a low post meets a higher one: "yes, make fill first then round the rule".

- **The meaning.** A ball of the radius r first fills every inside edge of the solid. Then the same ball rounds every outside edge of that
  result. These are the closing and then the opening of the solid with the ball. The parts of the solid have no order, because the ball rolls
  over the finished shape.
- **The radius that is written is the radius that is built.** The user: "that's actually authorial intent". So a round does not get narrower
  towards a corner, and no step stays there.
- **Why this order.** Where the ball of an inside edge leaves a face, it pivots over the rim of that face. The rim beside the fill then gets
  flatter up to the point, and a ball of the same radius touches a narrower and narrower band of it. So the strip of the rim runs out by
  itself. For two posts of radius 100 mm with their axes 50 mm apart and r = 12 mm, the edge turns by 90° where the pivot starts and by 0° at
  the point.
- **What was refused.** The average of both orders: its corner is no surface of a ball. The plain sum of the two fields: it leaves a notch.
  The other order, rim first, stays possible as an option of the corner. It is not built and has no spelling.
- **A crease that a fill runs into is filled on,** also where it turns by less than 40°. This is "A cut takes the whole of a seam" once more.
  Without it a small ledge stays at the end of the fill.
- **`bevel` has no ball.** In the pivot it takes the flat strip between the two contact lines of the ball. Everywhere else its width is
  measured on each wall, as before. So a bevel has the written width on each wall, and where the free top of a low post runs out, the two
  bands run together into a point where the walls meet (RULED 2027-01-01 on pictures: "Right side bevel is good.", BUILT).
- **The construction is a function of (place on the edge, angle).** Each strip and the pivot are exact surfaces from the path of the ball
  centre. The search for the place where a strip starts and ends is apart from it. So a shader can evaluate a point later, with no iteration
  where a closed form exists.
- **The way there.** BUILT for `round` with no selector (2026-12-31), and for `bevel` (2027-01-01): the corners at which the present cut finds no new corner (AF-482,
  OPEN 1), for a flat top and walls at a right angle to it. Also the end of such a crease at a flat base. No model of the corpus moved.
  Also BUILT (2027-01-01): each corner of three flat faces with three cut edges, two of them inside or one, where one face stands at a
  right angle to the edge between the two others. The question was asked with pictures, and the answer was "Yes, fill first, then Round."
- **The front of a step** (one inside edge, two outside). The ball of the round goes round the axis of the fill, so the corner is a part of a
  torus, and the sharp inner corner on the front becomes an arc.
- **A tower on a plate** (two inside edges, one outside). The ball of the fill goes round the edge of the tower: a part of a torus with no hole.
  The ball of the round comes down between the two fills until its centre is on that edge. There it touches the whole torus at once.
- **Each crease keeps its width there.** The fill of a crease with another angle than 90° has the ball that makes it as wide as the cut.
- **What keeps the old corner:** a wall that is curved beside the corner, a corner where no face stands at a right angle to the edge of the
  other two, more than three edges, and a `bevel` of one step. In the corpus, 6 of the 14 mixed corners of `scan_pylon_cluster` are like that.
- **One pass, and not two.** The first plan was a mesh of the fill, and a second cut of that mesh. The second cut moves outlines on walls that
  lie flat when they are unrolled, and the surface of a ball does not. So the kernel computes both balls together: the centre of the fill ball
  goes round the rim, and the centre of the round ball is two radii away from it.

## A mark that is not on its face is a warning, and a mark of nothing is silent (derived 2026-12-31, AF-463, AF-474)

- **A lost mark never stops the build.** It is `W-FINISH-EMPTY`, as each other finish that paints nothing (`spec/`, §3.9). The review had the
  rule already, but only for a face with no triangle. The export now prints the row too, because an author who exports does not read the review.
- **The box of the mark decides,** and not its outline: a ring round a corner of the face counts as painted. One copy of a layout on the face is
  enough. `W-LAYOUT` speaks for a copy that is over the edge.
- **`∅` on a face says nothing.** `count: 0` had this rule already: a param that removes a badge is a choice of the author. An empty shape is the
  same choice in another spelling.
- **A `finish` never falls back to the owner of the face.** A layout of solids is no mark, and the fallback painted the whole host.
- **`planar` reads bounds and not vertices.** The evaluator of both kernels runs with no mesh. They are the box of
  `bounds(s)` where it has a proof, and a limit that can be too wide where it has none (AF-495).

## `aitna measure` reads the mesh, and it is a question and not a value (RULED 2026-12-31)

`aitna measure` prints where each part is (AF-8). Its boxes come from the mesh at the detail `standard`, at rest or at the
values of `--params`, and the output says so. A program cannot read them: the size of a shape in the language is `bounds(s)` and
`length(…)`, which are exact and depend on no mesh. The place of a seat comes from the compiler, so it is exact.

`--params` takes the params of the shape and the free values of its joints, because an author who asks for a clearance asks at a
pose. A joint that follows a param refuses a value of its own. A name or a value that is wrong is an error, and never the answer
for the defaults (AF-258).

**Two parts (derived 2027-01-01).** `--from A --to B` gives the distance between the two surfaces and the two nearest points
(`aitna_measure::triangles`). For parts that share volume there is no distance, and the answer is the depth of the deepest shared point, as
`W-CLASH` measures it. So the two tools never give two depths for one pair.

**The names.** The output writes `legs.0.tip`, as an author does, and not the `legs::0__tip` of the IR.

## A length on a ribbon is measured where the copies stand (2026-12-31, NOT RULED)

The user has not ruled this. It is derived from "a written distance is built, or it is refused" (AF-499).

- **The step of a row along a ribbon is the arc length of `v ↦ χ(u, v)` at the `u` of the row.** (`v` runs along the rail, see "One order
  for each body with a profile and a length".) On a ribbon that bends in its own plane, the rail is one line of
  many, and a row on the outside of the bend had a step up to 20 % too long in a ribbon 4 m wide on a radius of 10 m.
- **A `grid` with more columns on such a ribbon is `E-CAP`.** Its columns share their `v`, so its rows lie on the rulings of the sweep, and the
  columns cannot all have one step. *Rejected:* to give each column its own `v`, because the rows are then crooked and the word `grid` is wrong.
- **The test is the lengths of the lines that the columns use.** So an arch and an upright wall stay legal, and no angle or tolerance on the shape
  of the rail decides.

## A regular polygon stands on a flat edge (RULED 2026-12-31)

This closes AF-442: one rule for a polygon, wherever it stands.

`ngon(n, r)` and `prism(n, r, h)` have an edge that is parallel to X on the −Y side. Op-sem §3.1 has the law. Before, the plain shape and
`prism` had the first corner at +Y, and `round`, `∂`, a mark and a loft of three sections had it at +X. So `ngon(6, r) |> round(0.01)` was turned
by 30° from `ngon(6, r)`, and one more section turned a loft.

- **The alternative was a corner at +X,** as angle 0 of a `disc`. An author thinks of a polygon as a thing that stands on its edge, and
  `ngon(4, r)` then stands as a `quad`.
- **One function in each kernel gives the corners,** and each reader calls it: the mesh, the outline and the chart.
  The angle is measured from −Y, so the two ends of the bottom edge have one y to the last bit.
- **The chart of a flat side lies ON the side.** `planar(normal: (0, -1, 0)) on prism(6, 1, 1)` was at the distance 1, and the side is at 0.87. With
  a side toward −Y for each polygon, that is the first thing an author mounts on.
- `radius` stays the distance from the centre to a corner.
- **An existing file can turn.** A plain polygon and a `prism` with an even number of sides turn by half a step (`pi / n`), and one with an
  odd number does not. A rounded one, a mark and a loft of three sections had the corner at +X: 6 sides do not turn, 4 and 8 turn by half a step, and
  3 and 5 by a quarter turn. `|> rotz(pi / n)` gives an even polygon its old look.
  33 programs of the repo turn, and seven of them visibly. They were looked at before and after.

## The grain of a wood stands still in its part, and the review names a board with its lines across (RULED by the user, 2026-12-31)

The user: "yes, keep the grain rule and add the note. Not sure if info or warning tier".

`plank |> rotz(90°)` turns the solid, and the pattern stays in the space of the part. The other rule was that each piece carries its grain.

- **Why the rule stays.** Round r63 (`aitna/eval/FINDINGS.md`): 18 programs of authors who saw only the documentation, under both rules. The other rule repaired
  none and broke two good ones, because an author names the trunk in the directions of the finished model. It also gave a welded hull a visible join.
- **Copies and instances carry their grain**, as before (R13).
- **`W-GRAIN-ACROSS`** is for the fault that no rule repairs: a leg, a post or a rail with no trunk of its own. A piece counts when it is at least
  4 times longer than wide, with its long side more than 45° from the trunk.
- **Why 4.** 605 pieces of wood in 45 programs. At 4 there are 20 across, and all are mistakes. At 3 there is also the crossband of the inlaid table (3.7),
  which is across on purpose. The 4 comes from the same programs that it was tested on.
- **A part made with `fracture` has no row.** Its pieces come from one block, as the border of the broken inlay in the docs.
- **Why a warning.** `W-` means "it builds, and it is probably not what you want". **Trigger to make it a note, `N-`:** more programs with crossed grain on purpose at 4 or more.
- **Why the review and not `check`.** The rule needs the built size. `check` reads the text only.
- **A comment on the `finish` line hides it too** (`vocab.LOOK_CODES`), because the repair goes there.

## On a phone the editor is the model with a drawer, and the code has no tab (2027-01-01)

A phone shows one row at the top, the model, and a drawer at the bottom with the tabs Agent, Parts,
Sliders, Motion and History. The agent is the main way to make a model, so it has the first tab and is not in
the menu. The drawer is closed, half or full. The three buttons for model, split and code are
gone. The code does not work well on a phone, so it is in the menu and behind "Show the code" of a part.

A tap on a part, in the list or on the model, SELECTS it: the part is marked in the model, and the drawer
shows its properties and its tools. It does not go to the line of the code. A desktop has the code beside
the model, so there a tap still goes to the line.

The editor has the look of the site and of the demo pages: the tokens of `ide/site/brand`, and one hot
colour for what is selected or is the main action.

## `I-LOOSE` gives one row for each two kinds of part (2026-12-31)

Each contact gave a row, so the marquetry of `inlaid_table` gave 1551 rows and hid the other advice. Now the pairs whose names differ only in the
numbers of the copies are one row. It names the first pair, the number of pairs and the two kinds of part.

- `parts` in the JSON holds the first pair and then each other part of the group, so an editor can show all of them.
- **The pairs are still all found.** The row groups them and does not sample them. A group of one pair has the text that it had.
- `inlaid_table` keeps 44 rows, one for each two kinds of part that touch. The advice for each is a different edit.

## `tubular` names the sides of every body that an outline makes, and a direction picks one side (RULED 2027-01-01)

`tubular on s` is the surface between the two ends of a `sweep`, a `loft`, an `extrude`, a `cyl`, a `cone` or a `prism`. The outline can be
round or have corners. Square tubing is a stock of the metal industry, so the word is not for round pipes alone. Before, `tubular` took a
sweep only, and the sides of a loft and of an extrude had no name.

- **One word and not two.** The alternative was a second word, `wall`, for the bodies with corners. The checker knows the outline, so the author
  does not have to. `wall` is a free name: a `part`, a `let`, a `surface` and a `fn` can have it.
- **`u` goes round the profile and `v` goes along the length, on each body.** A cylinder, a cone, a `revolve` and a loft had this order already, and it is
  the usual one for a texture on a cylinder. A swept tube and a ribbon had the other one, so the same call gave another place when an author changed
  a `cyl` into a `sweep`. They change. **A program that has `@ (u, v)`, `linear`, `grid` or `at:` on a swept tube or a ribbon changes.** To keep the
  look, exchange the two numbers. A `linear` along the rail becomes a `grid` with one column. Each copy also turns by a quarter, because its Y is
  along the body now: add `|> rotz(90°)` to the part. On a ribbon this gives the old look. On a swept tube the old axes were left-handed, so each
  placed part was mirrored. The new axes are right-handed.
- **The cost: an older program gets no message.** Both orders are legal numbers, so no check can find the old one. The release notes and the page
  "Put a part on a face" give the repair.
- **The front of a ribbon does not change.** So the X of a copy on a ribbon points against the X of the profile. The alternative was to turn
  the front over, which changes what an author sees of each one-sided ribbon.
- **`@` on all the sides goes by arc length.** The first number is the fraction of the length of the first outline, from
  its start. A longer side takes a larger part of it, as on each path. The alternative was an equal part for each side. It keeps the middle of a
  side at one number, but then the percentage has a second meaning.
- **A direction picks a side.** `tubular(direction: d) on s` is the side that the ray from the middle of the first outline along `d` meets. The sides
  of a polygon have no names. `d` is in the frame of the body, as `normal:` of `planar` is, so a body that turns takes its sides with it.
- **A side is a surface of its own.** Its `(u, v)` runs from corner to corner, so `@ center` is its middle at each size of the body. The way to a fixed
  place is: first the side, then a place on it.
- **Where one side ends.** At a corner, and where a straight part of the outline goes into a curve. So a rounded rectangle has four flat sides and four
  round ones. An outline with no corner has one side, and a direction there is an error.
- **A mark over a corner folds round it.** It is a sticker there as on a ball: each length on the surface is exact. A relief has a mitre at the corner.

The laws are in op-sem §3.8 ("The sides of a body") and §3.9.

## A `loadout` is a named set of values for the params (RULED by the user, 2026-12-31)

`loadout scout = [leg_length = 1.4, armour = 0.1, livery = glacier]`. Operational semantics §4.4 has the rules. The user: "it gives us a way for a
file author to give a bunch of like presets that you can flip between in the viewer and editor".

- **A param that the list does not name takes its DEFAULT** (RULED). The other reading keeps what the sliders show, and then the model
  depends on the order of the clicks.
- **The list is that of `rangeset`, and the parsers have one rule for both.** A `rangeset` says what can move together, and a `loadout` says what the
  model is. An author who mixes them gets an error that names the other word. `preset`, `variant`, `config` and `configuration` name `loadout`.
- **The IR holds what `--params` takes.** So a tool needs no new path: a loadout is the values of a build, and values from the caller go on top.
- **The review looks at each loadout without a question.** They are few, and each one is a model that somebody ships. Its rows stand with those of the
  other options of a pick, and name the loadout. A review with values of its own (`--params`) leaves them out.
- **`--loadout all` has the defaults too, and the name is in the file name** (`walker.scout.glb`), so no build writes over another.
- **A value reads no param.** A value that reads one gives another model when that slider moves, and then the name says nothing.
- **No loadout takes the values of another**, and an instance cannot ask for one yet (the plan, sections 2 and 4).
- It moves no geometry, so no golden moved.

## The reader chooses which clip a view plays (2027-01-01)

A view plays ONE clip and the loops outside the clips, because a joint has one line in one clip. It was always the first clip, so an author saw the
others only in the exported file.

- **The name goes into the compile session,** and not into the page alone: the tables of the joints, the preview and the instant sliders are of one
  clip (`anim.rs::in_view`). Another clip is a new session with the same values.
- **A name that an edit took away gives the first clip,** with no message: the row of buttons shows which one plays.
- **The choice is not in the program and not in a share link.** It is a place to look at, as the time of the clock is.
- **The GLB of a page with sliders has the first clip alone.** The compiler makes the others when the reader asks.

## `bounds(s)` is exact or an error (RULED 2026-12-31)

`bounds(s)` gives the box of the denoted shape as a `box` solid. To use one size, select an edge of the box and take its length. There is no
`width_of(s)`, because the box already has faces and edges with names.

**It never estimates, and it reads no mesh.** A box that is a little wrong makes a part that nearly fits, with no message. A box from the
mesh changes with the tessellation, and a value of the language does not. So each of the six sides has a proof, or `bounds` is an error
that names the side and the repair. The proof is a support function with the points that reach it (`extent.rs`): a cut that leaves one
of those points leaves the size.

**An instance is as its shape builds it (derived).** `bounds(a)` reads the value that `a @ center`, `planar(…) on a` and `weld(a)` read, and
that value is before a joint moves it, also when the joint has a `rest:` that is not 0. Two readings of one name would be worse than one.

**A bent board or rod has a proof (derived 2027-01-01).** On a path in one plane the axes of a `bend` turn with the path, so the farthest
point is at an end, at a joint of the path, or where the path is square to the direction (`bent_extent.rs`). A box or a `cyl` along X, with
a cut, a `round` or a `∪` before the bend, has such a proof. A path in space does not: its axes come from the steps of the mesh.

**A place reads the same box (derived 2027-01-01).** `@ center`, `about: center`, a face, a layout on a face and the next copy of a `chain`
read the proven box. For a shape with no proof they read limits that can be too wide (`extent::place_box`), because these words had an
answer for each shape before, and an error would refuse programs that are right. No model of the corpus moved by more than the last bits.

## A gap between two parts is a fact, and not a fault (2027-01-01)

A part that touches nothing and that nothing holds gives one of three codes.

- **`W-FLOAT`**, a warning: nothing is near the part, so it hangs in the air.
- **`I-GAP`**, information: it stands beside another part. The row gives the distance and says that a clearance
  is correct. WHY: the old row told the author to close each seam and each running fit. A message that calls a
  correct mechanical part wrong is the worst kind of error, because an agent believes it.
- **`W-BURIED`**, a warning: it is inside another solid. "It floats free" was false there. The row takes the
  place of `I-HIDDEN` for this part. `I-HIDDEN` stays for a part that an `attach` or a joint holds, such as a
  mechanism in a closed housing. A part behind a clear material is in sight, and gives no row.
- **Three codes, and not one code with two letters.** An `# aitna-ignore` for one fact must not hide another.
- **Near is a gap of at most 5 % of the longest side of the smaller of the two parts** (`review.rs::GAP_REL`).
  On the corpus the gaps have no empty band, so no limit separates a clearance from a fault. For that reason the
  row of `W-FLOAT` names the nearest part and the distance too.
- Two neighbours at the same distance (1e-4 of it) give the first one in the program, so the two kernels agree.

## A place typed by hand gets the lines that bind it (derived 2027-01-02)

`I-HAND-PLACED` is information of the animation tier. A part meets another one only because the literals of its `move` fit the two
sizes of today. The row takes the place of the `I-LOOSE` of that pair.

- **The proof is a program.** The review writes the `attach` line, compiles the new program, and compares the part vertex by vertex
  (`review/placed.rs`). It speaks only if nothing moved (1e-5 of the part). So the advice is a line to paste and not a guess.
- **Equal numbers in the text are no proof.** A count over the corpus gave 53 pairs of equal literals in a shape and a placement, and
  most were equal by accident. The geometry gave 15 rows in 450 programs, and each is a true contact.
- **Silent for a `move` with a name in it.** The name can be a size that both parts share, and then the contact is computed.
- **The guest is the part that stands on the other one.** A plate that its author lifts to z = 0 is the host. A part between two others
  gets one seat, on the lower one.
- **Both parts need a flat face in the plane.** A cylinder that lies on a plate meets it in a line, and no face seats it.
- **Only the Rust kernel has it.** The reference gives the `I-LOOSE` of the same pair, and the differential compares the two as one fact.
