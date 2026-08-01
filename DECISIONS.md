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

## `B-SELECT-EMPTY` — one build-time code for any selector that matches nothing (2026-07-31)

A selector that resolves to the empty set is one author error. Today it has four
outcomes, measured 2026-07-31:

| consumer | selector matches nothing | the author gets |
|---|---|---|
| `finish` on a region | `B-FINISH-EMPTY` | a build advisory, and the IDE shows it |
| `finish` on a part / subpart | — | a `print()` at three sites, invisible to the IDE |
| `bevel` / `round` with `edges` | — | nothing; the unmodified solid |
| `emboss` / `attach` on an unchartable face | `E-CAP` | the statement is dropped |

Ratified (Alex): **`B-SELECT-EMPTY` is the name, and it covers geometry and
finishes alike.** A miss is a fact about the selector, not about what consumes it.

The existing code already agrees. `B-FINISH-EMPTY` branches on the SELECTOR kind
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
and one comment in `rust/aitna-core/src/compile.rs`. `B-FINISH-AMBIGUOUS` is a
different condition and is unaffected.

`FINISH_MISS` also carries `B-DECAL-DIST-CYL`, which is an unsupported-feature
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
