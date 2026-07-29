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
  off-line weld). We are NOT bug-for-bug matching Blender's triangulation; the ε-gate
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

Animated params may feed ONLY rigid transforms / material channels — meshes NEVER
rebuild during animation. Consequence: static meshes + a rig manifest wire over
once, and the client drives joints with ZERO Blender round-trips; only a
geometry-hash change forces a rebuild. This is why the whole web-IDE pose loop can
run client-side. (The frame law is now a pure pose function `aitna/rigmath.py`,
consumed by realize/render and JS-ported for the client — no longer Blender-defined.)

### Animation lowers to node-TRS + morph weights; per-frame rebuild is offline-only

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
  multi-backend DSL); `smoothmin` IS Field-gated —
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
  smoothness amount, not a radius, and it is Field-gated + prefix-only). Blender has no
  native smin node — the SDF recipe is the hard-backend implementation; an SDF backend
  gets it natively.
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
`PATH_LAYOUT_AND_FRIEZE_PLAN.md` B-4/B-b.
