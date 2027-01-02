# Aitna — Technical Debt

Known shortcuts, coverage gaps, and things that work today but should be cleaned
up. Distinct from `TODO.md` (planned features), `DEFERRED.md` (decisions NOT to do
something), and `RESEARCH.md` (surprising-but-correct behaviour). An entry here is
debt we are carrying on purpose, with the reason and the eventual exit.

---

## `bounds(s)` refuses shapes that have an exact box

On the 3,502 parts of the corpus, `bounds` proves 3,126 boxes and refuses 376. The refusals:

- **93 bevels** that take the outermost edge: a bevelled hexagonal prism, or a bevelled box that is turned.
- **131 cuts and intersections**, nearly all with a smooth `loft` or a sphere in them. Solids that stand on one axis have an exact
  answer (`columns.rs`), and so has each boolean that leaves one of the farthest points.
- **54 smooth lofts, 28 `thicken` of a curved sheet, 38 sweeps** (a profile that is not round along a curve, or `edges(…)` as the rail),
  and 32 others: `fracture`, a flat `offset`, `smoothmin` inside its `k`, `shell` of more than one primitive, `bridge`.

**Exit**, by gain: the chamfer of a straight edge between two planes, whose new corners are known; then a smooth `loft`, whose patches are
polynomials, so its extremes are roots.

## Overlapping marks give more triangles than they need

`arrange.py` (`arrange.rs`) divides the whole group of marks at the x of each vertex. Two vertices that almost agree in x give each cell
a strip of 1 micrometre. The raised solid of `sticker_marks::globe` has 509 points, and 237 in a trial that ends a cell only where its
lower or its upper edge ends. The meshes are closed, so this costs size and not correctness. **Exit:** that division in both kernels, and
a place of the strips (`_STRIP_PHASE`) that stays clear of the corners of the marks. Each relief with a region gets a new golden.

## `aitna measure` lists the seats of the outer shape only

An `attach` inside an instance has no row under `seats`. The boxes of its parts are right, so an author still sees where they are. The
compiler writes a seat (`AssetIR::seats`) for the statements of the shape that it compiles, and the harvest of an instance does not pose
those of the inner shape. **Exit:** pose them with the parts of the instance, as `pose_finishes` does with the region of a finish.

## Two instances of a shape cannot each have a clip that moves a `param` of it

`left = gripper()` and `right = gripper()`, where `clip grab = { animate close … }` moves a param: `E-ANIM`. A clock is a value that a
compile takes by the name of the SHAPE, `gripper.close`, so it has one value for both. The author gives each gripper a param of the host.
**Exit:** a clock with the path of its instance, `left::gripper.close`. The Rust compile knows the name of the instance at the call. The
Python evaluator does not: it evaluates a part to a value, and gives it the name later. A `let` can also hold one value for two parts.

## Named choices: the instance records leave out the pick

An instance record (`spec/aitna_asset_ir.md`, "Instance-context records") lists the arguments of the call.
For `drawer(handle: lever, w: 2)` it lists `w` and not `handle`, because the substitution of the pick
(`picks.py`, `picks.rs`) removes that argument before the evaluator. The source span of the call is right.
**Exit:** let the variant carry its chosen names, and add a record `{name, kind: "option", option}`.

## A copy of a named instance has no call in the Python instance records

`let one = flap()` and `radial(3, 1.2) of { one }`: the record of copy 0 names `flap`, and copies 1 and 2 name no
shape. When a part above reads `one` too, no copy names it. The Python evaluator keeps the value of a `let` after the
first read (`Env.cache`), so a later read makes no call and `instance_records.note_call` does not run. The Rust core
names the shape in each record, and that is the answer an author needs. The two agree on the geometry. The
corpus has no such program, because `instance_records_equiv.rs` would fail.
**Exit:** keep the call beside the value in `Env.cache`, and write it to the record on each later read.

## ~~An open `revolve` sheet winds against the spec front~~ — CLOSED 2026-10-21

An open lathe kept the `SCREW` winding, `∂meridian × ∂angle`, which is the
opposite of the spec front for a positive angle (`spec/aitna_operational_semantics.md`
§3.4). Alex ruled on 2026-10-21: "a sheet op grows along the front; inward is a
negative value" (DECISIONS, "A sheet winds to its FRONT"). Both realizers now wind
an open lathe `θ̂ × ∂meridian` (`realize.py::_orient_lathe`,
`realize::bm_revolve`), so `turned_vase::vase_body` faces outward in the GLB.

The four `thicken` calls on an open lathe in the corpus grew to the old side. Each
now writes a negative value on the same line: `revolve_seat_probe` (`wall`,
`frustum_wall`), `facing_probe` (`wall`) and `dish_sensor_bowl_v2` (`bowl_wall`).

**Closes two entries on PR #25.** The entry "The GLB ships an inward-wound
`revolve` single-sided" is closed for every corpus lathe, closed and open. The
paragraph "`aitna export glb` does not refuse" is closed as a warning: the
export reports `W-FINISH-DROPPED` on stderr and in the review `advisories`. The
array cycle itself is ported since AF-143.

---

## The gate sweeps realize the flat corpus copies too, then never grade them

Found while building the `--timing-table` per-asset evidence for the harness-perf
slice (2026-08-07). `mesh_equiv.rust_meshes` (and `material_equiv`'s and
`anim_equiv`'s equivalents) pass `REPO` — the WHOLE repository root — to `aitna
realize --json`, `materials --json`, `anim --json`. The CLI walks every `*.aitna`
file under that root, which includes `rust/aitna-core/tests/corpus/` — the flat,
verbatim copies `gen_conformance.py` keeps in sync with `aitna/eval/programs/`
(`CLAUDE.md`, "Layout"). Each gate's OWN `target_files()` only globs
`aitna/eval/programs/` and `aitna/gallery/` (`TARGET_GLOBS`), so every corpus
asset gets realized TWICE per gate — once under its real path, once under its
flat-copy path — and the flat-copy pass is graded by NOBODY.

Measured directly: the `--timing-json` per-asset table shows `coral_heatsink`
(the corpus's most expensive realize, ~47s) and `smoothmin_probe` (~35s) each
appear twice, once per path, in `mesh_equiv`'s `--timing-table` output —
`aitna/eval/programs/coral_heatsink.aitna` and
`rust/aitna-core/tests/corpus/eval__programs__coral_heatsink.aitna` cost
essentially the same `rust_ms` each. For the corpus's two most expensive assets,
half of every mesh/materials/anim sweep's realize time is pure waste.

**Not fixed in this slice.** `rust_meshes`/`rust_materials`/`rust_anim` passing
`REPO` (rather than the gate's own `target_files()` list) is EXISTING default
behaviour, not something this slice introduced, and Rule Zero for this slice
("every speed-up is opt-in, the default sweep is untouched") argues against
changing a default-path argument to fix it here. `grammar_freeze/shared_dump.py`
(this slice's opt-in shared-realize-dump path) inherits the same over-scoped
`REPO` argument for consistency with what it replaces — it does not make the
waste worse, since it collapses realize+materials into one pass regardless.

**Exit:** point `rust_meshes` / `rust_materials` / `rust_anim` (and
`shared_dump.py`'s `aitna dump` / `textures` / `anim` calls) at the gate's own
`target_files()` list rather than `REPO`, as a small, separately-reviewed default
change (it changes what gets realized on every ordinary sweep, so it wants its
own commit, not a bystander line in a bigger change). Cuts a meaningful fraction
of the two most expensive assets' cost, and likely more corpus-wide.

---

## Q1 flat vector args are only half-implemented (`point` coerces; the rest don't)

GRAMMAR_SPEC §3.7 / §8 Q1 (RESOLVED 2026-07-13) says two-or-more positional
scalars filling a single vector-typed parameter coerce to a vector —
`move(0, 0, 1)` ≡ `move((0, 0, 1))` — and claims the codemod flattens 1,005
single-vector call sites. **None of that shipped.** The committed corpus is 100%
tuple-form (0 flat vector calls; e.g. 38 `move((…))`, 0 `move(N,N,N)`),
`emit_postfreeze` does NOT flatten (it emits `frame(origin: (…))` etc.), and the
evaluator/checker reject or mis-handle the flat form:

- `move(0, 0, 1)`: BOTH checker and evaluator raise `E-ARG` (arity: takes 1, got
  3). Loud, at least — a wrong-but-not-silent failure.
- `point(0, 0, 1)` (before 2026-07-24): the checker accepted it CLEAN but the
  evaluator silently dropped y,z → `(0, 0, 0)` (`_v3` broadcasts the lone `pos[0]`
  scalar). A silent-correctness trap.

**FIXED for `point` only (2026-07-24).** `_call_point` (`bpy/evaluator.py`) and the
two Rust point paths (`eval.rs` `"point"` head + `compile.rs` `eval_anchor`) now
coerce exactly three positional scalars to `(x, y, z)`; the lone-arg form
(`point((x,y,z))` / `point(pos)`) is unchanged. Locked by `eval_geo`'s
`flat_point_args_coerce_like_the_tuple_form` + `anchor_probe` (which now authors the
flat form, so the whole differential covers it byte-exact). Other flat counts
(`point(0,0)`, `point(0,0,1,2)`) are `E-ARG` since 2026-12-28 (`vocab.SIGNATURES`).

**Still debt:**
- Q1 is unimplemented for every OTHER vector head (`move`, `scale`, `cube`, …) —
  they require the explicit tuple (they `E-ARG` on the flat form).

**Exit — SEQUENCED (agreed 2026-07-24). The general fix splits in two with different
timing/risk; do NOT do it as one corpus-wide pass, and there is NO forcing function
(`point`'s silent trap is closed; every other head fails loud), so this is
schedule-when-convenient.**

1. **DONE 2026-12-28: `vocab.SIGNATURES` is that table (DECISIONS, "Nothing is ignored").**
   **Helper extraction (behaviour-preserving refactor; safe to start FIRST, after the
   S3 retirements settle so it doesn't collide with in-flight gate retargets).**
   Consolidate the scattered per-head arity/sort checks into ONE table-driven
   validator keyed on the SAME param spec the evaluator reads (`vocab.PRIM_PARAMS` /
   `_pargs`; the checker already has a partial version in `check_prim_args`). Root
   cause of the whole "`point` vs `move` disagree" class is that arity/sort is
   checked per-site: `move` routes through arity validation, `point` through neither.
   One table = checker, reference eval, and Rust `sem::check`/eval can't diverge per
   head. Zero golden impact — pure refactor. This is what turns step 2 into a
   localized edit instead of 20 sites.

2. **The capability: accept + coerce flat vector args for EVERY head (its own PR,
   post-S3, does NOT need to wait for S4).** Add the scalar→vector coercion at the
   shared helper + matching reference/Rust eval per head. **Corpus-NEUTRAL:** existing
   tuple-form assets evaluate identically, so every current golden stays
   byte-identical — the whole differential IS the safety net. Because it doesn't touch
   the corpus it is decoupled from the migration; slot it in at any at-rest
   checkpoint. Also add the `point` arity validation from "Still debt".

3. **The corpus reflow to flat form (OPTIONAL).** Rewriting the ~1,005 sites to
   the flat end-state is the ONLY part that churns goldens (source-ref columns)
   and is purely cosmetic — tuple form stays valid regardless. The S4 flip
   (2026-07-28) landed WITHOUT it, so the ride-along option lapsed: the choice
   left is a dedicated reflow pass, or skip entirely and amend the spec to
   record that tuple-form is canonical and the flat form is an accepted-but-
   not-preferred alias. Either resolves the "spec says X, corpus does Y" split.

---

## The pre/post-freeze parser split (Python reference vs Rust core)

The Python reference parser is **pre-freeze** (`--` line comments, the richer
hand-rolled RD grammar); the Rust core is **post-freeze** (`#` comments, the frozen
grammar). The two cannot parse each other's dialect. Since the S4 corpus flip
(2026-07-28) the CORPUS side of that split is gone — one post-freeze corpus,
every gate same-source — and what remains of the split is the runtime seam:
the test tier's inline pre-freeze sources still parse through `aitna.parser`,
`parse_any` keeps both dialects readable, and parser-disjoint forms are
unit-tested rather than corpus-exercised. That residue is a deliberate
transitional state, not the end state (S7 below).

**The remaining prerequisite to closing it is a Python-reference migration codemod**
— porting the reference (and its corpus) onto the post-freeze grammar so a single
parser is authoritative. Until that runs, expect: two comment syntaxes, twin
corpora, and parser-disjoint forms (E-CALL, W-REL-STAMP, E-INSTANCE, E-PORT
variants, glued-vs-spaced `place(X) of {…}`) unit-tested against reference twins
rather than exercised by the shared corpus.

**Migration underway (staged) — 2026-07-23.** The swap is being done in reversible
stages, each proven behaviour-preserving. It is safe because everything DOWNSTREAM
of the parser consumes `aitna.ast` only — `ir.py`, `rigmath.py`, `bpy/evaluator.py`,
`bpy/geo.py` import no parser — and both parsers share the signature
`parse(src) -> List[A.Node]`. (Correction to an earlier claim: the **checker**
DOES import the parser, via a relative `from .parser import parse` that an
`from aitna.parser` grep missed; so do `modules`, `rewrite`, `outline`, `cli`,
`service`. Those are the parse hub, migrated in stage 2 — but the checker's
DIAGNOSTIC logic is still pure-AST, so routing its parse through `parse_any`
changes nothing but which spellings it can read.)

* **Stage 1 — DONE.** The batch Blender render/export entry points (`bpy/render.py`,
  `bpy/export.py`) now parse via `aitna/parse_any.py` — a transitional
  dialect-tolerant shim (post-freeze first, pre-freeze fallback) that renders BOTH
  spellings, so the pre-freeze corpus keeps rendering while post-freeze becomes the
  primary path. Proof: `grammar_freeze/parser_swap_ir_equiv.py` compiles every
  render-corpus shape twice (pre-freeze source vs post-freeze twin) all the way to
  the wire IR and asserts identity modulo provenance — **322/322 shapes identical,
  23 post-freeze-native probes compile clean**. End-to-end Blender check:
  `banked_racetrack` renders to the same 39 parts / 13 pieces via both the fallback
  (pre-freeze original) and the primary path (post-freeze twin). NOTE the SwiftShader
  VM renderer is nondeterministic run-to-run, so PNG-hash comparison is invalid here
  — the IR-identity gate is the deterministic proof, part-count is the spot-check.
* **Stage 2 — DONE.** The check / edit / IDE runtime hub now parses via `parse_any`:
  `checker.py`, `rewrite.py`, `modules.py`, `outline.py`, `service.py`,
  `bpy/ide_worker.py`. So `check_text` / `check_file` and the `edit.py` insertion
  gate accept post-freeze source. `bpy/synth.py` (the face-paint selector
  synthesizer) now AUTHORS post-freeze selector text — its four juxtaposition
  templates became `planar(normal:(…)) on X`, `f(axis:(…)) on X`,
  `faces from N(normal:(…))`, `faces(N, normal:(…))`, obtained from the codemod and
  proven to yield target ASTs structurally identical to the pre-freeze spellings
  (so the forward resolver `_finish_target`/`_select_polys` is untouched). The two
  synth Blender tests that WRITE source (`test_selector_synth`, `test_naming_path`)
  got post-freeze fixtures; the read-only synth tests were unaffected. Verified: all
  6 synth Blender tests pass; 489 checker tests, `oracle`, `negatives_check`,
  `check_regressions` (py==rust), `diag_surface` (0 divergent), `ir_equiv` (ratchet
  holds) all green; test_geo 156/159 (the 3 fails are PRE-EXISTING material-anim
  issues, identical on clean HEAD). Edge left for stage 4: `add_finish` into a NOT-yet
  migrated pre-freeze source produces a MIXED-dialect file `parse_any` can't read —
  harmless once the corpus is post-freeze.
* **Stage 3 (runtime cleanup) — DONE.** The remaining runtime entry points parse
  via `parse_any`: `cli.py` (`--ir` / `--manifest`), `fuzz.py` (`finish_coverage`),
  `bpy/dump.py`, and `library_compat.py` — whose six inline fixtures were re-spelled
  to post-freeze (`cube(0.2)`, `move((0,0,…))`, `planar(normal:(…)) on X`, …).
  Verified: `library_compat` 19/19; `cli --ir` reads both a post-freeze twin and a
  pre-freeze original (fallback); `fuzz.finish_coverage` clean; 489 core + oracle +
  ir_equiv still green. Every non-test runtime module in `aitna/` now reads
  post-freeze.
* **Still pre-freeze BY DESIGN (the safety net):** the geometry/rig oracles
  (`bpy/test_geo.py` ~545 inline pre-freeze source lines, `bpy/test_eval.py`,
  `bpy/test_rig_parity.py`, `bpy/fuzz_build.py`) and the core test suites
  (`test_ir.py`, `test_rigmath.py`, `test_ir_wire.py`, `run_tests.py`) keep their
  own `from aitna.parser import parse` — they are the pre-freeze reference the
  differential leans on, retired last.
* **Stage 4 — 4a/4b DONE (2026-07-28, the S4 flip; see the slice execution log
  below):** the canonical corpus IS post-freeze (all 288 sources flipped in
  place, codemod-faithful, comment-preserving), the twin-corpus tooling is
  collapsed (`corpus_postfreeze/` + `apply_codemod` + `comment_preserve` +
  `structural_equiv`/`stmt_equiv` gone; every gate reads the one corpus), and
  the differential is same-source end-to-end. **4c remains (= S7, optional,
  expensive):** retire `parser.py` + `parse_any`, blocked by ~2,300 inline
  pre-freeze source lines in the test tier (`run_tests` ~1,130, `test_geo`
  ~540, `test_eval` ~531) — convert, or keep `parser.py` dormant as a
  `legacy_parser` fixture reader.

  **The differential-script retire/keep/retarget table (VERIFIED 2026-07-23, corrects
  an earlier over-claim).** "Redundant" means a NAMED keeper absorbs the coverage and
  is proven green on same-source — never assumed. Retire a script only after that
  proof; two below have NO keeper and must be retargeted, not dropped.

  RETIRES — coverage vacuous (two-parser agreement) or provably subsumed:
  - `migrate_check` — two-parser AST agreement → vacuous with one grammar.
  - `vertex_oracle` — two-parser IR agreement → vacuous.
  - `parser_swap_ir_equiv` — the stage-1 proof; same shape → retires.
  - `apply_codemod` — twin MATERIALIZATION, unneeded when source IS post-freeze (its
    emitter `emit_postfreeze` survives separately).
  - `import_check` — two-parser module-graph agreement; the "every lib loads" exercise
    is preserved by `import_equiv` over the same files.
  - `structural_equiv`, `stmt_equiv` — SUBSUMED by `same_source_equiv` (lossless
    three-way RD/PEG/Rust; it inverts their canon-hides-divergence trap). Verify
    same_source green on same-source before deleting.
  - `comment_preserve` — codemod comment-fidelity; its only emitter-consumers
    (`gen_conformance`, `apply_codemod`) are themselves retiring machinery.

  STAYS / RETARGET — real coverage with no other keeper (earlier WRONGLY bucketed as
  retiring):
  - `import_equiv` — Python↔Rust import-surface byte-exactness (`export_types`,
    `shape_sigs` vs Rust `module-info`), NOT a two-parser check. Retarget the Python
    side to post-freeze; keep.
  - `clause_binding` — SPEC-anchored clause-vs-arg invariant that catches a class
    round-trips can't; `same_source_equiv` only catches it if the three parsers
    DISagree (a shared blind spot slips through). Retarget the anchor to
    `parser_postfreeze`; keep.
  - `emit_postfreeze` — the AST→post-freeze printer; load-bearing for `fuzz_equiv`,
    `fuzz_sem`, `same_source_equiv`, `oracle`. Keep.
  - `fuzz_equiv`, `fuzz_sem` — post-freeze-native fuzzers, NO pre-freeze dependency;
    keep. `fuzz_sem`'s common-subset sanitizer WIDENED at S6 (2026-07-31, see the
    dated bullet below): every surviving rule re-measured at N=8000×2, rule 8
    retired (its masked parser defect fixed), rules 2/3/5/6 kept with refreshed
    per-rule evidence.

  RETARGETS & simplifies (Rust byte-exactness, permanent — now same-source, no twins):
  `ir_equiv`, `gen_conformance`/`conformance`, `gen_sem`/`sem_parity`,
  `gen_ast`/`ast_parity`, `diag_surface`, `check_regressions`/`gen_regressions`.
  KEEP as-is: `grammar_peg` (executable spec grammar), `same_source_equiv`, `oracle`
  (retargeted to read post-freeze source directly). Each retargeted gate's provenance
  handling (span-canonicalization / PROV-ONLY logic that excused pre↔post line/col
  shifts) tightens once both sides read one source — rework per gate.

  **Slice sequencing (the execution order — start here).** Guiding principle: make
  the ONE irreversible step (the corpus flip) as small as possible by doing all
  reversible prep first, and prove each keeper green BEFORE deleting anything it
  subsumes. `parse_any` stays until the very end — it is what keeps both dialects
  readable mid-transition. Prereqs every gate run: `AITNA_RUST_BIN=rust/target/release/aitna`
  + rebuild after any Rust edit (stale-binary guard).
  - **S0 Baseline.** Snapshot every gate's green state (ir_equiv ratchet, conformance
    counts, sem_parity, diag_surface). Non-destructive.
  - **S1 Retarget the Rust byte-exactness keepers to same-source, one gate/commit.**
    Python-reference side `aitna.parser`(pre-freeze original) -> `parser_postfreeze`(the
    committed post-freeze twin in `rust/aitna-core/tests/corpus/`), collapse the
    provenance-excusing (same-source ⇒ no line/col shift, comparison tightens). Order:
    `ir_equiv` FIRST (anchor, richest PROV logic), then `conformance`, `sem_parity`,
    `ast_parity`, `diag_surface`, `check_regressions`, then `import_equiv`.
  - **S2 Retarget `clause_binding`** to anchor on `parser_postfreeze`; perturb to confirm teeth.
  - **S3 Prove-then-retire the subsumed scripts, one/commit**, keeper's green run in the
    message. Order by dependency: `migrate_check`, `vertex_oracle`, `parser_swap_ir_equiv`
    first (no dependents); then `import_check` (after `import_equiv` green);
    `structural_equiv`/`stmt_equiv` (after `same_source_equiv` green); `comment_preserve`;
    `apply_codemod` LAST (loses callers only once S1 stops materializing twins through it).
  - **S4 THE FLIP (4a, point of no return, now tiny).** Every gate already reads
    post-freeze: replace `eval/programs` (+ gallery/assets/showcase/lib) with their
    post-freeze twins in place, repoint gates twin-path -> `eval/programs`, delete
    `corpus_postfreeze/` + gitignore + materialization. One coordinated commit.
  - **S5 Retire last machinery + docs.** `oracle`/`gen_conformance` read post-freeze
    corpus directly (no emit); rewrite the CONTRIBUTING "author pre-freeze + codemod"
    recipe (steps 1-2) to "author post-freeze."
  - **S6 Bonus: widen `fuzz_sem`.** Relax the now-conservative common-subset sanitizer;
    prove Rust stays strict-superset on the full grammar.
  - **S7 (optional 4c, last, separable) Retire `parser.py`.** Convert test-tier inline
    sources smallest-first (`test_ir` ~84 -> `test_geo` ~540 -> `test_eval` ~531 ->
    `run_tests` ~1,130) OR rename `parser.py`->`legacy_parser` for the test tier only;
    then rename `parser_postfreeze`->`parser`, `lexer_postfreeze`->`lexer`, and DELETE
    `parse_any` (revert the stage 1-3 imports). Full suite green after each rename.

  **Execution log — 2026-07-24 (autonomous session).** S0 + the mechanical parts of
  S1/S2 landed; the destructive retirements (S3), the corpus flip (S4), and the
  decisions below are NOT done.
  - **S0 DONE** (`fc4c4d2`): baseline snapshot of all 20 gates in
    `grammar_freeze/STAGE4_BASELINE.md`. 18 green; the one finding (gen_sem +14/-0)
    is a decision below.
  - **S1 mechanical retargets DONE.** Only two gates actually carried a pre-freeze
    `aitna.parser` coupling of the ir_equiv shape; both retargeted:
    - `ir_equiv` (`ff969a2`): Python side reads the materialized post-freeze twin via
      `parser_postfreeze`. PASS 6->351, PROV-ONLY 304->0, ref-fail 23->0. PROV-ONLY
      now gated at 0. The is_prov/_canon_spans MACHINERY stays (parser_swap_ir_equiv
      still imports it) — remove at S3 when that scaffold retires.
    - `import_equiv` (`0d3f054`): `reference_surface` reads the twin via
      `parser_postfreeze`. 265/265 -> 288/288.
    - `diag_surface`, `check_regressions`, `gen_ast` need NO retarget — they read
      post-freeze already via the stage-2 `check_text`->parse_any swap / grammar_peg.
      Verified green.
  - **S2 DONE** (`69e405f`): `clause_binding`'s corpus sweep anchored on
    `parser_postfreeze` reading the twin; teeth reconfirmed by perturbation. Probes
    keep their pre_parse cross-check until S7.
  - **Stage-3 runtime leftovers swept to parse_any:** author tools
    `tools/author/{measure,preview}.py` (`0d1bd9c`); core IR file-parsers
    `test_ir`/`test_ir_wire`/`test_rigmath` (`cd32e9f`); `test_eval` corpus loop
    (`b0eb054`) — the last FIXED 21 pre-existing fails (pre-freeze parser LexError'd
    on the `#`-comment post-freeze-native probes; 736/21 -> 757/0).
  - **S3 (partial) — `vertex_oracle` RETIRED** (this commit). Surfaced by a full
    regression re-run: `vertex_oracle` exits 1 (pre-existing, file byte-identical to
    baseline — S0 MISREPORTED it green because the subagent captured exit via
    `… | tail; echo $status`, which reports tail's exit, not the gate's; the other
    S0 exit-0s carry the same caveat, though re-running the battery confirmed all
    others genuinely green). Its coverage (pre-freeze IR == post-freeze-twin IR) is
    subsumed byte-for-byte by the green `parser_swap_ir_equiv` (322/322, wire-level,
    tolerates the 23 probes) + `ir_equiv` (351/351, twin↔Rust) + `migrate_check`
    (AST-identity). No importers, no Rust/CI wiring — only doc refs, updated. This
    is the S3-first-batch retire; `migrate_check`/`parser_swap_ir_equiv` (both green,
    also pre-freeze users) remain for the rest of S3.
    FULL REGRESSION BATTERY otherwise green (17/17): ir_equiv 351/351, import_equiv
    288/288, clause_binding 288/288, parser_swap 322/322, same_source 0-novel,
    structural/stmt 0-mismatch, oracle/negatives/diag_surface/check_regressions/
    gen_ast clean, both fuzzers 0-divergence.
  - **S3 (partial) — `migrate_check` RETIRED (2026-07-24).** The AST-level
    construction gate (pre-freeze source AST == post-freeze twin AST, per stmt;
    last 262/262, EXIT 0). Verified green immediately before removal; keeper
    `parser_swap_ir_equiv` re-verified green (322/322, wire-IR identity — strictly
    stronger, the same pre↔post equivalence one level up) and `ir_equiv` (twin↔Rust,
    351/351) is the permanent ongoing guard. Its coverage was construction-time
    scaffolding (validating that the committed twins match their pre-freeze sources);
    the twins are now committed artifacts guarded by ir_equiv, so the proof is spent.
    No code imported it, no CI/Rust wiring — doc refs updated (`parser_postfreeze.py`
    docstring, README gate list + `import_check`/`negatives_check` cross-refs,
    CONTRIBUTING run-list + gate enumeration). **Remaining S3 (in order):**
    `parser_swap_ir_equiv` (retire WITH the `ir_equiv` `is_prov`/`_canon_spans`
    provenance machinery it still imports); `import_check` (after `import_equiv`
    green — it is); `structural_equiv`/`stmt_equiv` (after `same_source_equiv` green);
    `comment_preserve`; `apply_codemod` LAST. These are the trickier calls (the
    provenance-machinery coupling; the same-source prerequisites) — take them
    deliberately, not as a batch.
  - **S3 (partial) — `import_check` RETIRED (2026-07-24).** The py-vs-py IMPORT
    construction gate (`modules.load` resolves each file's recursive import graph
    through both front-ends, asserted identical; last 257/257, EXIT 0). Same spent-
    scaffolding pattern as `migrate_check`: keeper `import_equiv` re-verified green
    and SUBSUMES it — it exercises the same import-resolution machinery over a
    SUPERSET of the corpus (288 files, 13 import-edge files vs import_check's 5) and
    asserts the ongoing contract (Python post-freeze import surface == Rust
    `module-info`), not the spent pre↔post comparison. No importers, no CI/Rust
    wiring. Docs updated (README entry, `import_equiv` docstring, CONTRIBUTING run-
    list + enumeration, CLAUDE.md `corpus_postfreeze` note — which also dropped the
    stale `migrate_check` mention). **Remaining S3:** `parser_swap_ir_equiv` (+ the
    `ir_equiv` provenance machinery), `structural_equiv`/`stmt_equiv` (after
    `same_source_equiv` green), `comment_preserve`, `apply_codemod` last.
  - **S3 (partial) — `parser_swap_ir_equiv` RETIRED (2026-07-24).** The stage-1
    proof that `parse_any` renders both dialects to identical wire IR (pre-freeze
    source vs post-freeze twin, 322/322 provenance-only) plus a compile smoke-check
    of the 23 post-freeze-native probes. Two coverage legs, both accounted for:
    (a) the pre↔post IR identity is construction scaffolding, spent (twins committed
    + authoritative); (b) the 23-probe compile check is subsumed BYTE-EXACT (stronger)
    by `test_ir_wire_postfreeze` — VERIFIED all 23 carry a postfreeze golden (23/23),
    and that gate passes 86/86. Ongoing guards: `ir_equiv` (twin↔Rust) +
    `test_ir_wire_postfreeze` (twin↔golden) + `same_source_equiv`. Clean leaf (no code
    imported it). **CORRECTION to the earlier plan note:** the `is_prov`/`_canon_spans`
    machinery was expected to be removed here — it is NOT, because `ir_equiv` uses it
    INTERNALLY (its own PROV-ONLY partition at `ir_equiv.py:292`/`:580`/`:160`), so it
    is live code, not parser_swap scaffolding. Whether those internal uses are now
    vestigial post-same-source is a SEPARATE question (touches the permanent keeper's
    compare logic) — not bundled here. This retires the LAST pre↔post equivalence
    gate; that whole property is now spent construction scaffolding. Docs reframed
    accordingly (parse_any / parser_postfreeze docstrings, README, CLAUDE.md,
    CONTRIBUTING, negatives_check). **Remaining S3:** `structural_equiv`/`stmt_equiv`
    (after `same_source_equiv` green), `comment_preserve`, `apply_codemod` last.
  - **S3 BLOCKER found (2026-07-24) — `structural_equiv`/`stmt_equiv` cannot be
    DELETED; they need a canon-extraction refactor first.** Their GATE role IS
    subsumed — `same_source_equiv --strict` is green (614 divergences, 0 novel, EXIT 0;
    lossless three-way RD/PEG/Rust, strictly stronger than the canon-collapsed pairwise
    check). BUT the two files also DEFINE the shared canon machinery (`canon_ast`,
    `canon_peg`, `SKIP` in structural; `canon_ast_stmt`, `canon_peg_stmt`, `_first_diff`
    in stmt), imported by **`fuzz_equiv` (a KEEPER — 5000 programs, 0 disagreement)**,
    `apply_codemod` (retires LAST), `canon_completeness`, and stmt_equiv←structural.
    Deleting the files breaks the keeper. So retiring these is NOT a deletion:
    (1) extract the canon into a permanent shared module (e.g. `grammar_freeze/
    ast_canon.py`), repoint the four importers; (2) then delete the gate `__main__`
    logic (subsumed by same_source_equiv). It is coupled to `apply_codemod`-last (still
    a consumer) and forces a rethink of `canon_completeness` (whose whole PURPOSE is
    auditing THAT canon's completeness).
  - **S3 (partial) — canon extraction DONE (2026-07-24, Option 2a); gate deletion
    still deferred.** Step (1) above is landed: `grammar_freeze/ast_canon.py` now
    holds the whole canon (`canon_ast`/`canon_peg` + call/local helpers,
    `canon_ast_stmt`/`canon_peg_stmt` + dom/dof/opt helpers, `_first_diff`, and the
    shared `SKIP`). All four importers repointed there — `fuzz_equiv` (keeper),
    `apply_codemod`, `canon_completeness`, and `stmt_equiv`←(was structural). The two
    gate files keep ONLY their corpus walk + `main()`, importing canon from the module.
    **canon_completeness KEPT and repointed (the 2a call):** it audits a property
    `same_source_equiv` does not (that the canon fuzz_equiv relies on drops no
    geometry-affecting field), so it survives as long as the canon + fuzz_equiv do.
    Verified green post-move: structural_equiv 33336/0, stmt_equiv 521/0,
    canon_completeness COMPLETE, fuzz_equiv 5000/0, apply_codemod faithful.
    This deliberately did NOT delete the gate `__main__`s — that step (2) stays
    coupled to the S4 flip (see below), because it's an irreversible retirement best
    taken with `apply_codemod`/`comment_preserve`/`corpus_postfreeze` in one motion.
    The extraction was the safe, never-wasted prefix (`ast_canon.py` is the canon's
    permanent home regardless of when the gates die); it removes the bad inversion
    where a keeper imported canon from a doomed gate file.
  - **Remaining S3 after the above:** the gate `__main__` DELETION for
    structural/stmt (step 2 — subsumed by same_source_equiv), `comment_preserve`, and
    `apply_codemod` LAST are a single COUPLED tail (codemod + comment fidelity + the
    two now-thin gates), not clean leaves — take as one deliberate step alongside the
    S4 flip that removes `corpus_postfreeze` entirely. `ast_canon.py` and
    `canon_completeness` are PERMANENT and stay.

  **Execution log — 2026-07-28 (autonomous session): S4 + the S3 tail + the S5
  doc half are DONE.** Four commits, full battery green before each; S6 (widen
  fuzz_sem) landed 2026-07-31 (see its own dated bullet below) — what remains of
  this campaign is S7 (retire `parser.py` / `parse_any`), optional.
  - **S4 THE FLIP DONE.** All 288 corpus sources replaced in place with their
    post-freeze form. 264 took their COMMITTED twin's bytes (verified faithful
    per file: canon-tree-identical to the pre-freeze AST + comment-multiset
    equal); `airlock_keypad` took a fresh materialization because its committed
    twin was semantically STALE (predated the 3-material keypad evolution) —
    the one twin the retargeted `gen_conformance --update` then synced. The 23
    post-freeze-native probes were already their own twins. `corpus_postfreeze/`
    + its gitignore entry deleted; `ir_equiv`/`import_equiv` materialize by
    VERBATIM COPY (tempdir kept only so the batch subprocess walks exactly the
    corpus); `clause_binding`/`same_source_equiv` read the sources directly.
    Ratchet HELD byte-exact across the flip: ir_equiv PASS 351 / PROV-ONLY 0 /
    SKIP 12 / FAIL 0 / ref-fail 0 — no baseline change. The ONE `aitna/golden`
    touch: `golden/ir_wire/*.json` (minted FROM the corpus sources) shifted
    provenance-only (strip_prov-identical all 9, span partitions preserved) and
    was regenerated via its own `--update` flow — flagged in the flip commit
    for review; the post-freeze golden set was untouched (86/86).
  - **S4 REGISTRATION DONE (both resolved decisions landed).** All 38
    unregistered twins (not just the 23 post-freeze-authored — the 15
    regenerable ones a plain `--update` would have taken by accident went in
    the same deliberate motion) got MANIFEST ACCEPT rows: 263 -> 301 = whole
    corpus + negatives/boundary. `gen_sem` re-run (the previously forbidden
    regen): +14/-0 additive, sweep_tube green on arrival (the ported
    `check_mount_host` E-SORT held). `gen_ast --update`: +38 goldens, 254
    untouched. conformance 292 ACCEPT / sem_parity / ast_parity green;
    diag_surface 288 compared, 0 skipped, 0 divergent. DEFERRED's "Registering
    the 38 unregistered corpus twins" is closed.
  - **gen_conformance/oracle RETARGET DONE (decision 1 + the S5 machinery
    half).** `gen_conformance` is no longer a twin producer — fixture = source
    verbatim, verdict still frozen from `grammar_peg`; `oracle` grades each
    source's exact bytes (288/288 accept). Teeth re-proven by perturbation (a
    juxtaposed line reddens oracle exit 1 + shows as gen_conformance drift,
    dry-run writes nothing).
  - **S3 TAIL DONE.** `structural_equiv` + `stmt_equiv` (subsumer
    `same_source_equiv --strict` green: 296 sources, 0 novel, 0 parse-errors),
    `comment_preserve` (its subject — the migration's comment conversion — no
    longer exists; comments live in the corpus, oracle-parsed directly), and
    `apply_codemod` LAST (lost its final caller at the flip) all deleted;
    `ast_canon.py` + `canon_completeness` remain PERMANENT (fuzz_equiv keeper
    green, 2000/0 smoke; canon_completeness COMPLETE).
  - **S5 docs DONE** (this file, CONTRIBUTING both halves — run-list + the
    "author post-freeze" recipe, grammar_freeze/README, CLAUDE.md).
  - **S6 DONE (2026-07-31) — the common-subset sanitizer re-measured, one rule
    at a time, N=8000×2 (both style modes) per rule.** Surviving rules 2/3/5/6
    were each relaxed and re-run: all four STILL earn their keep — none of it a
    superset violation (`missing`/`rust-reject` measured ZERO on every relax) —
    but each leaks real non-fatal residue when relaxed: rule 2 (closures as
    values) generator-gap 4094/8000 (51.2%); rule 3 (`param name: Sort`)
    generator-gap 1986/8000 (24.8%); rule 6 (`-> d: Sort` joint DOF) generator-gap
    639/8000 (8.0%); rule 5 (nested clauses/of-blocks) an EMIT CRASH 1045/8000
    (13.1%, `AttributeError: 'Name' object has no attribute 'params'` — rule 2's
    Closure->Name rewrite reaching an of-block body once rule 5 stops stripping
    it first). All four kept, comment block refreshed with the measured numbers
    (`grammar_freeze/fuzz_sem.py`). Full magnitudes and the branch-probability-
    vs-residue surprise are in RESEARCH.md ("A per-branch generator probability
    does NOT predict a sanitizer rule's relaxed residue").
    **Rule 8 RETIRED** — its masked `parser_postfreeze` defect (a singleton
    `{ result X }` fn-block body mis-parsed as a `result(...)` juxtaposition
    call, RESEARCH.md) turned out to be a small, self-contained fix: 4 lines in
    `parse_block_inner` (`aitna/parser_postfreeze.py`) consuming a leading
    `result` keyword whenever present, not only when locals exist. Purely
    widening (unchanged behavior for both `{ X }` with no `result` and any block
    with locals); verified against the full battery before and after (run_tests
    577/577, oracle 290/290 + 9/9 negatives + 4/4 boundary, same_source_equiv
    --strict 300 sources / 1 known class / 0 novel, diag_surface 0 divergent,
    ir_equiv ratchet held 355/355). Relaxing rule 8 post-fix measured CLEAN (0 of
    any kind) at N=8000×2 — retired, comment updated to a `RETIRED` line per the
    1/4/7 convention.
    **Argv hardened**: `fuzz_sem.main()`'s positional-count parsing used to
    silently ignore any unrecognized argument and fall through to the 5000
    default (`args[0].isdigit()` guard, no else branch) — the exact
    false-all-clear class this repo watches for. Replaced with a strict
    `_parse_args` that accepts a bare positional N, a `--count N` alias, or
    `--seed N` (replay, unchanged), and raises a loud `SystemExit` on anything
    else (unrecognized flag, non-numeric value, N given twice). Verified:
    `--seed` replay still works, `--count 200`/`200` both run 200×2, `--bogus`
    and duplicate-N now exit 1 with a message instead of silently running 5000.
    Full gate battery green post-change (see this slice's report); the S6 bonus
    line is closed. **Remaining: S7** (retire `parser.py`/`parse_any`, optional,
    unchanged by this slice).
  - Known pre-existing red — RESOLVED 2026-07-28 (reviewed REGOLD): `test_rigmath`'s
    "port IR fixtures match compiled IR". Triage: the four `ide/test/fixtures/*.ir.json`
    were last minted at `c1d9c68` under IR v1 and were MISSED by the v2
    materials-unification re-gold (`6ef0dfc`) — the drift decomposed exactly into
    the reviewed v2 changes (version 1→2.1, populated `finishes` payloads) plus
    provenance from source evolution; NO joint/pose metadata moved
    (`rigmath_golden.json` regenerated byte-identical). The JS replay reads only
    `joints`/`parts[].owner` (no version guard, finishes ignored), so the regold
    is contract-safe; `pose-conformance.mjs` green post-regold (worst error 5e-10).
    (`ide/test/interactive-smoke.mjs` fails environmentally — needs a built IDE
    bundle; unrelated to fixtures.)

  **Two decisions — RESOLVED 2026-07-24, LANDED 2026-07-28 with the flip (see
  the execution log above).** Recorded here so the resolution rode the flip
  instead of being re-litigated. Both were bound to MANIFEST registration,
  which was the S4 decision; both landed exactly as written below.
  1. **`gen_conformance` retarget → FOLD INTO S4 (deferred, do not do early).** It is
     the twin PRODUCER (`pre_parse` + `emit_postfreeze` -> writes `rust/.../corpus/`).
     "Same source" for it means reading the committed twin as authoritative instead
     of regenerating from pre-freeze — that is the S5 move ("reads post-freeze corpus
     directly, no emit"), coupled to the S4 flip. Retargeting it early is throwaway:
     the flip forces this exact change, and the alternatives (register-now with an
     exclusion list, or rewrite the 23 back to pre-freeze juxtaposition) are both work
     the flip would undo. Left for the flip.
  2. **`gen_sem` 6-probe expansion → OWNED BY the sem_parity retarget step, LANDS at
     S4.** gen_sem already reads post-freeze, so the six (cap/loft/map/planar_cut/
     revolve/sweep_tube) produce SEM/W/I verdicts today — but they are a subset of the
     23 unregistered post-freeze-authored twins, and **`sem_parity.rs` iterates the
     MANIFEST** (`corpus_accepts()` reads ACCEPT rows; SEM_EXPECT is a lookup, so rows
     for unregistered files sit inert). So the expansion cannot execute without a
     MANIFEST row, and a MANIFEST row registers a file into `conformance.rs`,
     `sem_parity.rs` AND `gen_ast` at once — i.e. it *is* the decision-1 registration.
     The expansion therefore rides the S4 flip's registration, not a separate early
     regen. **DO NOT `gen_sem.py --update` before S4** — it globs `aitna/**/*.aitna`
     (not the MANIFEST) and would silently add all six rows, taking the deferred
     registration by accident.

     **Prep DONE 2026-07-24 (so S4 registration is mechanical).** Measured
     Python-reference vs Rust `sem::check` over each twin (the exact codes
     `sem_parity` compares):
     - **5 of 6 already byte-exact** (`cap_probe`, `loft_probe`, `map_probe`,
       `planar_cut_probe`, `revolve_probe`) — register + `gen_sem`/`gen_ast` regen and
       they go green on arrival.
     - **`sweep_tube_probe` BLOCKER — RESOLVED 2026-07-24 (Rust gap ported).** The
       reference emits **2× E-SORT**: `23:3` "'tube' annotated Surface but RHS is
       Solid" (the `let tube: Surface = sweep(…) along rail` annotation mismatch) AND
       `24:15` "`… on S` mounts on a Surface; got Solid" at the downstream `part band =
       grid(…) on tube of {…}` use. Rust emitted **only the first**. The root cause was
       NOT the annotation cascade (the doc's earlier guess) — `walk_member` already
       binds `tube` to the actual inferred RHS sort (Solid), same as the reference.
       The real gap: Rust's `sem::check` never ported `_check_mount`'s HOST-sort
       E-SORT at all (proven by `grid … on cube(…)` — no let, no annotation — where
       ref emits E-SORT and Rust was silent). **Fix:** `Sem::check_mount_host` +
       `host_is_faces_prov` (sem.rs), wired into exactly the reference's gated heads
       {scatter, radial, grid, linear, map, ring}; ports the E-SORT host-must-be-a-
       Surface branch and the `faces from X` provenance exemption (one let/surface
       hop; the base head is a bare `Name`, read via `peeled_head`, not `ref_call_head`
       which only sees Call heads). The downstream E-CAP branches (closed-shell /
       holed-flat / metric curvature) remain unported — a pre-existing common-subset
       gap, NOT widened. Verified: sweep_tube twin now 2× E-SORT + 2× I-LET (matches
       ref); `diag_surface` 250 assets 0 divergent; all 293 non-negative corpus twins
       0 divergent; `cargo test -p aitna-core` green (sem_parity 47) + 2 new unit
       tests. Registering the probe in MANIFEST remains the S4 mechanical step (do NOT
       `gen_sem --update` before S4).

  **Test-tier conversions DONE (2026-07-24, verified):** the Blender tests
  `bpy/test_geo.py` (82 imports, `156/3` under Blender 5.2.0 — the 3 are the
  pre-existing geometry fails), `bpy/test_rig_parity.py` (ALL PASSED), and
  `bpy/fuzz_build.py` (--degen/--uvchart clean) route through `parse_any`
  (`74e4fb0`, `902f356`). `run_tests.py`'s 8 downstream eval feeds and `test_eval`'s
  ANIM_MODES-identity test (now on `parser_postfreeze`) done (`fa6b470`, `28bddba`).
  Every test that parses source only to FEED the checker/evaluator now reads
  post-freeze-first; `run_tests` 489/0, `test_eval` 757/0, `test_ir*` green.

  **Parser/lexer-BEHAVIOUR tests — RESOLVED 2026-07-24.** Each was checked
  individually (a blanket parse_any swap would be WRONG — its fallback accepts
  freeze-rejected input, inverting a REJECT assertion). Verdict per test:
  - RETARGETED to post-freeze (they assert the FROZEN grammar's own contract, so
    post-freeze is the more-correct target; each verified case-for-case identical):
    `run_tests` L4056 `%` ratio (source -> `cube((…))`), L4113 range kinds, L4243
    animate clause-order (-> post-freeze source), L4282 bare-domain reject set
    (-> parser_postfreeze + its ParseError), L4324 pipe-lexer (-> lexer_postfreeze);
    `test_eval` L4166 ANIM_MODES identity, L4146 bogus-joint-kind reject. run_tests
    now has ZERO pre-freeze imports; both suites green (489/0, 757/0).
  - STAYS on pre-freeze BY DESIGN (retires with the parser at S7): `test_eval` L4184
    compound-arg parenthesisation-hint — pre-freeze juxtaposition-splitting error UX
    with NO post-freeze analog. **Message updated 2026-07-31** (widened-trigger
    juxtaposition-message slice, TODO.md): post-freeze now rejects a bare-word/
    number/spaced-bracket run-on with `unexpected 'X': arguments go in
    parentheses — write \`head(a, b)\` or \`head(k: v)\`.` (head-agnostic, one
    message for `IDENT`/`KEYARG`/`NUM`/`SORT`/a spaced `(`/`[`) — including the
    "canonical" `rotate (pi/2) (…)` form, which now gets the SAME unified
    message instead of its own "juxtaposed arguments are retired" text. Still no
    post-freeze analog of the pre-freeze test's *tailored, head-specific* hint
    (`_ARG_SPLIT_HINT`/`_lookback_head`/`_compound_arg_error`, retired from
    `parser_postfreeze.py` this slice along with the old message) — that
    per-head machinery is deliberately gone, not un-ported. Byte-identical to
    the Rust core's message too (`parser.rs::juxtaposed_token`,
    `grammar_freeze/juxtaposition_parity.py` gates it both ways). Marked in the
    pre-freeze test's docstring. The last direct pre-freeze-parser test in the
    tree.

    **The measured gap this leaves, until S7:** `check_text` (and so
    `aitna/fuzz.py`, the IDE worker, every runtime entry point still routed
    through `parse_any`) still accepts the ENTIRE pre-freeze grammar —
    juxtaposition included — because a post-freeze parse failure falls back to
    `aitna.parser` (pre-freeze) and only raises if BOTH reject. Measured:
    `check_text("t = shape { part p = radial count:4 radius:0.49 of { cube(1)
    } }")` and `check_text("t = shape { part p = cube(1) |> rotate (pi/2)
    (0,0,1) }")` both give `parsed=True, valid=True, 0 diagnostics` — the
    reference front end never shows an author this message for either row,
    despite `parser_postfreeze` (and Rust) rejecting both. So the two front
    ends disagree on the ACCEPT SET itself, not just on wording, and nothing in
    the gate battery sees it: `oracle`/`negatives_check` assert only
    `parser_postfreeze` rejects (true here), `diag_surface` compares codes only
    over the ACCEPT-only corpus, and `fuzz_sem` generates via `emit_postfreeze`
    (AST-shaped), which cannot emit a paren-less call at all — it would
    classify this gap `rust-reject` (Python parses, Rust doesn't) if it ever
    saw one, but it structurally never does. The exit is S7 (`parse_any`/
    `parser.py` retirement): once `check_text` is post-freeze-only, this
    message becomes the entire user-facing surface of the language for every
    juxtaposed/paren-less spelling, not a Rust/`parser_postfreeze`-only
    curiosity.
  - **`aitna/fuzz.py` — emits pre-freeze source, 91 juxtaposition spots across ~8
    generators + shared helpers** (`_solid`/`_body_solid`/`_solid_prim`/`_edged_prim`/
    `_mount_layout` + inline f-strings: `cube (x)`, `box (a) (b)`, `cyl a b`,
    `halfspace (plane normal:… at:…)`, `hull (group […])`, `sweep (…) along (…)`).
    VERIFICATION HARNESS proven: for each generator, generate N seeds and assert
    `parser_postfreeze.parse` + `check_text` accept — any missed/mis-spelled spot
    reddens it (all 8 are 0/N post-freeze today). Two conversion routes, both
    S7-scale: (a) rewrite the 91 templates to post-freeze by hand (risk: wrong
    spelling for `halfspace`/`sweep`/`group` degrades coverage silently — the harness
    catches it but it is a lot of fiddly edits); (b) wrap each VALID generator's
    output through the codemod `emit_postfreeze(pre_parse(src))` (exact spelling,
    low-risk, harness-verifiable, but adds an `aitna -> grammar_freeze` dependency and
    keeps a pre_parse caller until S7 — same tier as `apply_codemod`). `generate_invalid`
    (malformed-input fuzzer) can't codemod and stays. NOT done — needs a focused
    session with full fuzz_build (Blender) + checker-validity verification. Its valid
    output is already consumed fine via `parse_any`, so nothing is broken meanwhile.
    (`fuzz_equiv`/`fuzz_sem` are already post-freeze — they build AST + emit_postfreeze.)
  - Legit KEEPS (not to convert): `checker/modules/outline/rewrite` import only
    `ParseError`/`LexError` classes (parse_any raises the pre-freeze ones on
    double-failure — the caller contract; renames at S7); `parse_any`, `parser.py`,
    and the differential keepers `same_source_equiv`/`oracle`/`apply_codemod`/
    `emit_postfreeze`/`clause_binding`-probes/`migrate_check`/`parser_swap_ir_equiv`/
    `import_check`/`structural_equiv`/`stmt_equiv`/`comment_preserve`/`harness` use
    pre_parse by design until S3-retire / S4-flip / S7.

## `structural_equiv` is being retired in favour of `same_source_equiv`

The old parser-equivalence oracle `structural_equiv` compares through `canon_ast`
(which erased the very fields the parsers disagreed on) and is EXPRESSION-ONLY
(statement-level fields like `ReliefStmt.kind` / `AttachStmt.flip` are never
compared there). `same_source_equiv` (lossless whole-statement schema) is the
replacement and is wired as a `--strict` **whole-corpus** gate in
`rust/aitna-cli/tests/same_source_gate.rs` (promoted from `--probes-only`: the
full sweep is 267 sources in ~3s and was already green, and probes-only was blind
to the statement layer — `ReliefStmt.kind` has no standalone probe).
`structural_equiv` / `stmt_equiv`
survive only as the PRECEDENCE oracles; the debt is the two-oracle overlap until the
precedence checks are folded in or clearly scoped.

## ~~`Num.ratio` representation residue in the same-source ALLOW list~~ — CLOSED 2026-07-23

All five load-bearing parser-divergence classes (param sorts, first-class range, let
annotation, unary op-spelling, √/sqrt sugar) were reconciled and removed from ALLOW.
`Num.ratio` (the `%` flag on a numeric literal) was the last representation-class
residue. **Removed from ALLOW; `joint/spin-desugar` is now the sole entry, and it is
permanent by design.**

It needed no amendment — all three parsers already agreed on every `%` literal in
the corpus and on the enriched `ratio_percent` probe. It was in ALLOW un-audited,
which is precisely why removing it was worth doing: while the entry existed the
class was EXCUSED, so forcing `ratio=False` in `parser_postfreeze.py:998` diverged
at 126 sites and `--strict` still printed CLEAN and exited **0**. Without the entry
the same perturbation is 1 novel class and exit **1**. The flag is load-bearing —
the checker's `_inf_Num` returns RATIO vs SCALAR off it.

## No Python↔Rust IMPORT differential in the gate battery

`import_check.py` is py-vs-py (`parser` vs `parser_postfreeze`) only; Rust import
parity rests on unit tests + inspection. The import layer is fully ported, but the
gate coverage has a hole here. (Adding the gate is tracked in `TODO.md`.)

## `harbor_crane` and `tower_crane` — REPAIRED; their baked goldens await a re-bake

The two rigs drove their followers off another joint's DOF NAME
(`slew`/`trolley_pos`/`hoist`), which the value environment never binds, so every
follower froze at rest. Repaired 2026-08-13: each driver is now a real `param`
that the primary joint and every follower read, and the `animate` statements
drive that param. The rest pose is unchanged — `aitna realize --json` is
bit-identical per part on both assets — so only the ANIMATED pose moves, and it
moves from broken to correct (harbor_crane 5 → 22 driven joint curves,
tower_crane 3 → 13). The checker now refuses the spelling outright
(`E-DOF-DRIVER`, DECISIONS.md), so this defect class cannot re-enter the corpus.

What stays debt is the BLENDER-BAKED goldens, which this repair cannot regenerate
without Blender:

- `aitna/golden/geo_review/`, `mesh_equiv/`, `material_equiv/` — the two cranes'
  per-asset goldens still carry the obsolete `eval_skips` rows (the freeze that no
  longer happens), and their `index.json` still lists `partial` rows for them.
- The same three `index.json` files still name the retired `dof_frozen_probe`
  asset (its per-asset goldens are deleted; only a Blender bake rewrites an index).

The metrics themselves grade the REST pose, which did not move, so the gates stay
honest. The exit: the next Blender bake wave (`--bake-goldens` on each of the
three instruments) drops the stale `eval_skips`/`partial` rows and the retired
probe's index rows in one pass.

## The evaluator's `dof frozen` path has no corpus pin

`dof_frozen_probe` pinned the wire's `dof frozen: <error>` `eval_skips` rows —
their ORDER and their byte-exact text. `E-DOF-DRIVER` made its spelling illegal,
so the probe retired (DECISIONS.md). The freeze path itself is still REACHABLE
from legal source, so this is a coverage gap, not a dead path. Two spellings
check clean today and freeze at eval:

- a driver that names a SHAPE (`-> a = helper`) — the value environment binds no
  shape, so the wire carries the identical `dof frozen: unbound name 'helper'`
  text the retired probe pinned;
- a driver that names a non-numeric VALUE, e.g. an anchor (`-> a = pivot2`) →
  `dof frozen: unsupported head 'axis'`.

A replacement probe is one small asset away, but a NEW corpus asset needs its
mesh/material/geo-review goldens BAKED, so it waits on the same Blender bake wave
as the entry above. Author it there, from the shape-name spelling.

## `"rust-more-exhaustive"` — RATIFIED, no longer tech debt (see DECISIONS.md)

The Rust checker descends into unknown-call subtrees that the Python reference's
error recovery stops at, so Rust can emit MORE diagnostics on malformed input.
This is now a RATIFIED permanent divergence (DECISIONS.md → "Differential parity"):
the `fuzz_sem` gate enforces a strict SUPERSET (`python_codes ⊆ rust_codes`), so
extra Rust codes are allowed by design and there is nothing to reconcile. Kept
here only as a pointer; the entry is no longer debt.

---

# Found during the tail-port campaign (`a173ed3`→`8bd4195`)

Each was found while porting something else, reported rather than fixed in-slice
(the campaign's rule was: do not fix unrelated pre-existing bugs mid-slice), and
verified against the reference at the file:line given. None is currently
reachable by a corpus asset unless noted.

## `eval_v3` is stricter than the reference `_v3` at ~15 non-stamp call sites

The reference `_v3` pads a short tuple with `0.0` and resolves a
`("frame"|"axis", …)` value to its origin/pivot. Rust's `compile.rs::eval_v3`
does neither: it rejects a short tuple outright. Only the four **stamp-local**
readers were fixed (which is what flipped `console_deck` green); anchors
(`point`/`axis`/`frame`), `move`/`rotate` transforms and `sweep`/`loft`
endpoints still use the strict path. Blast radius spans the anchor/joint/
transform layers, which is why it was left alone.

Related and reachable: `move (<axis anchor>)` errors with `unsupported builtin
'axis'` because the general evaluator has no `axis` arm at all — so `_v3`'s
`("axis", o, d) → origin` rule is unreachable from that direction.

## `hash01`'s float→int conversion diverges: Python RAISES, Rust SATURATES

A non-finite `seed:`/`count:`/`density:` fed to a hash-seeded generator takes two
different paths. `_hash01` (`aitna/vocab.py`) does `int(round(float(a) * 1000.0))`
and CPython's `round()`/`int()` **raise** on NaN/inf (`ValueError`/
`OverflowError`); `vocab::hash01` (`rust/aitna-core/src/vocab.rs`) does
`(a * 1000.0).round_ties_even() as i64 as u32`, and Rust's `as` float→int cast
**saturates** to a defined finite value (NaN → 0, +inf → `i64::MAX`) and never
panics. Net: the reference aborts the statement with an ugly-but-loud error where
the port silently computes a wrong-but-finite result. Measured 2026-07-31 while
proving the chart-coordinate `_clamp01` path unreachable (full detail in
`RESEARCH.md`).

Not chart-specific — it is the general shape of every float→count/index
conversion in the port, which is why it was left alone rather than patched at one
site. No gate catches it: the divergence needs a non-finite seed, and no corpus
asset has one.

**Exit:** decide the conversion contract once (an `agent-plans/2026-07-29-numeric-sorts.md`-adjacent
question — a count/index slot arguably should refuse a non-finite or fractional
value at the checker, upstream of both), then make `hash01` and its siblings
enforce it identically. Until then, do not "fix" the Rust side to raise in
isolation: the reference's message is an accident of CPython's `int()`, not a
contract worth porting.

## `cube`'s scalar fallback masks the strict-arity message in Rust

A wrong-arity vector that reaches `cube` **non-literally** reports Rust's *scalar*
error instead of the arity error. With `let sz = (0.4, 0.6)` / `cube(sz)`:

| | |
|---|---|
| reference | `EvalError: a vector has exactly 3 components — got 2` (part skipped) |
| Rust | `expected a number, got Vec([0.4, 0.6])` (shape errors) |

Cause: `eval.rs:2758` spells `cube`'s scalar-or-vector admission as
`a.v3().or_else(|_| a.as_f64() → broadcast)`, so the `or_else` swallows `v3()`'s
arity diagnostic and surfaces `as_f64()`'s. The reference's `_v3` broadcasts the
lone scalar *inside* itself and never loses the message. `cube` is the only site
with this shape (`grep 'v3().or_else'`).

**Bounded, not silent:** both front ends still refuse the program, and *literal*
call sites are caught upstream and identically by the checker `E-ARG` added in the
strict-vector-arity slice (2026-07-29) — this residue only shows for a value that
arrives through a binding. No gate covers it: `diag_surface` compares checker
diagnostics, and `ir_equiv` treats a structured Rust error as SKIP, so evaluator
error *text* is ungated in both directions.

**Exit:** fall back to `as_f64()` only when the value is not a `Val::Vec` (re-raise
`v3()`'s error for vectors). Worth doing as part of any wider decision to put
evaluator error text under a parity gate — until then the divergence costs an
author one confusing message on a program that is refused either way.

## `aitna realize` does not show the wire `skips`

`geom::geo_aabb` had no `Revolve` or `Loft` arm (the `Group` arm came
earlier). The r49 `rusted_oil_drum` mount on a revolve dropped, and the
CLI said nothing. The compile wire carried the `E-CAP` skip row. `aitna
realize --json` has no `skips` field and writes nothing to stderr, so the
mesh gate saw only parts at the origin. Rust now ports every `_geo_aabb`
arm for a Geo variant it carries (RESEARCH, the `geo_aabb` coverage entry).

**Exit:** carry the wire `skips` in the `aitna realize --json` envelope, or
print them to stderr. Then a dropped seat is visible to the mesh gate.

## `apply_transform` does no arity checking

The reference gates every piped transform through
`_vocab.transform_arities(h)` and raises `E-ARG` on a mismatch. Rust's
`apply_transform` has no such check for **any** transform. Pre-existing, not
introduced by the `offset`/`fracture` ports that sit next to it.

## Piped BUILD-op vs user-`fn` precedence

Rust's `apply_transform` folds the piped build ops (`extrude`/`revolve`/`loft`/…)
in with the `_xf_*` transforms; the reference orders transforms → fn → build ops
(`evaluator.py:1650-1654`). A user `fn` named `extrude` would WIN in the
reference and LOSE in Rust. No corpus collision. Fixing it means splitting that
match.

## The Rust checker resolves `dist:` enum words as name references

`part poisson = x |> fracture dist:poisson` makes `sem.rs` emit
`E-CONSTR: binding cycle through 'poisson'`. The reference never can: `_enum_word`
(`evaluator.py:2787`) reads the literal AST `Name` and never touches the
environment. Worked around while authoring `fracture_probe` by renaming the part.

## `_face_rect`'s tie-break is a landmine pre-planted for `panel`

`evaluator.py:1810` picks `axis = max(range(3), key=lambda i: abs(n[i]))`, and
Python `max` keeps the FIRST maximum where Rust's `max_by_key` keeps the LAST —
the same inversion already fixed twice in `compile.rs` (part-owner and
joint-parent edges). `_face_rect` is **not yet ported**; whoever ports `panel`
must not reintroduce it.

## `|> bridge` is ungated because it is dead code in the reference

`_build_piped`'s bridge branch (`evaluator.py:2084`) is unreachable: `bridge` is
absent from the piped-build allow-list at `:1650-1654` and there is no
`_xf_bridge`, so the reference raises `unsupported transform 'bridge'`. The Rust
pipe arm was ported anyway (a harmless superset, `fuzz_sem`-clean) but **no
golden can be minted for it**. Only the call form is gated.

## Non-finite floats never reach the wire formatter

CPython `json.dumps` emits the non-standard `NaN`/`Infinity`/`-Infinity`;
`serde_json` coerces a non-finite `f64` to `null` **before** the formatter is
reached, so `pyjson::py_repr_f64`'s non-finite branch is unreachable on the wire
path. It is implemented to CPython's spelling anyway. If an IR ever carries a
NaN, the `Value`-level coercion upstream would still diverge.

## `IR_DIFFERENTIAL_TRIAGE.md` is stale — now wholly so; RETIRE it

It documents the 60-FAIL state. At least one row is known wrong: the
`bullseye_target` REAL-BUG entry (`:88`, RC4a finish-target host-part) is fixed —
that asset's only remaining divergence was the two `ztol` float-format lines, now
also fixed. The instruction used to be "re-triage against the current 10 FAILs or
retire the file"; with C4a complete **`ir_equiv` FAIL is 0**, so there is nothing
left to re-triage against and the file is pure history. Delete it (the campaign it
records is summarised in ROADMAP's status section), or move it under a dated
`archive/` if the RC1–RC7 breakdown is worth keeping.

## The conformance corpus is inconsistent with itself (surfaced by making `gen_conformance` safe)

Fixing `gen_conformance.py`'s destructive regeneration turned it into an honest
reporter, and it immediately reported three pre-existing problems. None is
caused by the fix; all were previously masked by the fact that nobody dared run
the script.

1. ~~**38 twins on disk have no `MANIFEST` row**, so `conformance.rs`,
   `sem_parity.rs` and `gen_ast.py` have never seen them.~~ **RESOLVED
   2026-07-28 — all 38 registered at the S4 flip** (DEFERRED.md entry closed;
   the semantic question about post-freeze-authored probes dissolved once the
   whole corpus became post-freeze source). (Read 28 until 2026-07-23;
   `gen_conformance.py` computed the bucket in a branch that only
   non-regenerable twins reached — see (4).)
2. ~~**13 committed twins differ from what `emit_postfreeze` now produces**, and
   the difference is an EMITTER BUG…~~ **FIXED — and the diagnosis was wrong on
   two counts.** (a) It was not the emitter: `emit_postfreeze` reads
   `JointStmt.dof_default` and writes `rest:` correctly (`emit_postfreeze.py:463`).
   The mis-binding happened one stage earlier, in the PRE-FREEZE reference
   parser: `aitna/parser.py`'s `_gather_args` had no stop for `rest:`, so the
   domain's trailing atom juxtaposed the clause into itself
   (`0..tau rest: 0` → `Range(0, tau(rest: 0))`, `dof_default=None`) and the
   emitter faithfully re-emitted the mis-bound tree. `parser_postfreeze` had
   the stop (`parser_postfreeze.py:876`); `parser` did not. (b) Only **1 of the
   13** was this bug (`joint_probe`). The other 12 are ordinary staleness —
   evolved sources (`airlock_keypad`, `anchor_center_probe`), emitter formatting
   (`origin: (` spacing, `pi / 2` spacing, `sqrt` → `√`, a blank line between
   top-level statements) and a trailing-newline difference. All 12 are
   semantically inert; none flips a MANIFEST verdict.
   Fix: `parser.py` now stops argument gathering at `rest:` and reads BOTH DOF
   default spellings (`= v` pre-freeze, `rest: v` post-freeze) — the two
   references are no longer parser-disjoint on the DOF default, which also
   gives regression fixtures a common spelling for a DOF *with* a default.
   Guarded by `grammar_freeze/clause_binding.py`. **Note for anyone re-deriving
   this: `stmt_equiv` cannot catch this class.** It round-trips
   `pre_parse -> emit -> grammar_peg.parse`, and a mis-parse of the INPUT is
   reproduced identically by the re-parse, so the round trip closes green on
   the wrong tree.
3. ~~**The oracle has grown a negative (`_neg_08`, `cube(1)`) that was never
   committed** — so one "must reject" case has no fixture.~~ **FIXED.**
   `rust/aitna-core/tests/corpus/_neg_08.aitna` + its `REJECT` row are committed;
   `conformance.rs` now pins 9 of 9 negatives (260 fixtures, 251 accept, 9
   reject). Rust already rejected it, so the fixture went green on arrival.
   Teeth: adding a bare-expr alternative to `parser.rs`'s `toplevel()` makes
   `conformance` fail with exactly `[_neg_08.aitna] parsed OK but reference
   REJECTS` (exit 101); with the row removed the same perturbation passes.
   **Contract question — now DECIDED (2026-07-23):** `parser_postfreeze` used to
   ACCEPT `cube(1)` at top level as an `ExprStmt` while the frozen grammar has no
   top-level `ExprStmt`, so `negatives_check.py` sat at 8/9. Decision: a bare
   top-level expression is meaningless in the DSL (nothing binds or renders it),
   so the freeze's rejection is correct and gets back-ported into the migrating
   RD parser. `parser_postfreeze.parse_toplevel` now raises `ParseError` for a
   naked expression instead of the `ExprStmt` fallback — RD, PEG and RUST all
   reject it, closing `negatives_check` at 9/9 and dropping the `1 + 2` class
   from `same_source_equiv` (now 1 permanent class: spin-desugar). The
   PRE-freeze *source* parser (`aitna/parser.py`) still accepts it — that is the
   historical source language, not the frozen contract (see the oracle NEGATIVES
   `'bare top-level expr'` note). Teeth: re-adding the fallback flips
   `negatives_check` back to 8/9 (exit 1).
4. ~~**A FOURTH problem, surfaced while fixing (2): 10 REGENERABLE twins also have
   no `MANIFEST` row**, and `gen_conformance.py` never REPORTED them as
   unregistered.~~ **The reporting half is FIXED; the registration LANDED
   2026-07-28 with the rest of the 38.** The ten were `anchor_probe`, `anchor_center_probe`,
   `channel_probe`, `finish_probe`, `inst_finish_probe`, `instance_probe`,
   `joint_probe`, `overlap_relief_probe`, `slide_probe`, `travel_probe` — the
   C1/C3/C5/C6 layer probes. They are NOT the post-freeze-authored group in (1):
   the pre-freeze reference
   reads them fine, so `gen_conformance` mints rows for them and `--update` will
   REGISTER all 10 in one go, widening the `conformance` / `sem_parity` /
   `gen_ast` sweeps. Run `gen_sem.py` in the same sequence so their expectation
   rows exist. The dry run now names them in the unregistered bucket, tags each
   `--update` WOULD register this one`, and itemises the MANIFEST diff by
   row added / removed / verdict flipped. `--update` also RE-SORTS the file: the
   committed `MANIFEST` is not sorted (`gallery__*` sits before
   `eval__programs__*`), so expect a large but purely-ordering hunk.

Exit: DONE in full — (2)/(3) fixed, (4)'s reporting hole closed, and the (1)/(4)
registrations landed together at the S4 flip (2026-07-28) with the EXPECT rows
generated alongside. The whole entry is history now; kept for the diagnosis
record (the `rest:` mis-binding + the bucket-shadowing lesson).

**Update 2026-07-23** (the diagnostic-parity widening below): the count in (1) is
now **38**, not 28 — more post-freeze probes have landed. A `gen_sem.py` re-run
already emitted the EXPECT rows for three of the (4) group, which sit inert until
their MANIFEST rows exist: `anchor_probe` and `slide_probe` each carry a reference
`E-SORT`, `overlap_relief_probe` an `I-LET`. The two E-SORTs are real authoring
faults in committed probes, not port bugs — `anchor_probe`'s `tip` anchor is a
`Vec` where §10 wants Frame/Axis/Path/Surface, and `slide_probe`'s `ride` joint
rails on an `axis(…)` where a slide wants a translation `Path`. Registering those
twins turns both into live corpus verdicts, so fix the assets in the same pass or
the rows freeze the fault.

**Update 2026-07-24 — the two E-SORT authoring faults are FIXED.** `anchor_probe`'s
`tip` is now `point(0, 0, 1)` (a Point anchor; the checker accepts Point, and eval
resolves the point value — so the wire IR is unchanged bar the `tip` source-ref
`end_col`). It uses the Q1 FLAT form (three scalars, no inner tuple parens), which
required the point-coercion fix below — see "Q1 flat vector args are only
half-implemented". `slide_probe`'s `rail` is now `segment((0,0,0),
(2,0,0))` (a Path — the checker's own hint), so the slide rides a translation Path;
the joint's geometry is unchanged (axis `[2,0,0]`, pivot `[1,0,0]`, rest `0.5`, car
at ratio 0.25 → x=0.5), only the standalone `rail` anchor drops out of the wire
`anchors[]` (paths aren't among the emitted anchor value-shapes — see `ir.py`
`direct_anchors`; general pre-existing behaviour, geometry is carried in the joint
mount). Both check VALID; goldens regenerated from the reference
(`ir_wire{,_postfreeze}`); Rust `eval_geo` byte-exact; the two now-stale inert
`E-SORT` rows removed from `tests/corpus/SEM_EXPECT`. `overlap_relief_probe`'s
`I-LET` is an improvement hint, not a fault — left as-is. So when these two twins are
registered at S4 their rows will reflect clean assets, not a frozen fault.

**Update 2026-07-23b — the "28 `#`-commented probes" were never one class.**
Converting them to `--` was assumed to be a marker swap that would hand the whole
group back to the pre-freeze reference. It is not. Measured by converting the
comments in memory and re-parsing pre-freeze: **5 of 27 parse; 22 do not.**
The 22 (plus `sample_probe.aitna`, which carries no comment at all and was
already known-different) all fail on the SAME construct — a **parenthesized call
followed by a clause**: `cap(at:end) on post`, `grid(rows:2, cols:6) on wall of
{ tile }`, `sweep(disc(0.2)) along rail`, `mirror(axis:x) of { leaf }`. The
pre-freeze RD parser (`aitna/parser.py:216`, `unexpected 'on'/'of'/'along' in
shape body`) has no rule for it; pre-freeze wants juxtaposition with
space-separated named args and no commas (`grid rows:2 cols:6 on wall of
{ tile }`, `planar on panel normal:(0,0,1)`). `parser_postfreeze` accepts the
parenthesized form and REJECTS the juxtaposed one, so the two references are
genuinely disjoint here — this is the same split TECH_DEBT "The pre/post-freeze
parser split" tracks, not an authoring slip.

Done: the 5 pure-comment sources (`tex_channels_probe`, `tex_flow_probe`,
`tex_grain_probe`, `tex_image_probe`, `tex_patterns_probe`) are converted to
`--`. AST-verified inert (`post_parse(old)` canon == `pre_parse(new)` canon for
all 5); every golden byte-identical; `cargo test --release` unchanged; **no new
`ir_equiv` FAIL** (still 10, same ten files). Coverage moved: `ir_equiv` ref-fail
28 → 23 and PROV-ONLY 268 → 273; `oracle`/`migrate_check`/`import_check`/
`import_equiv`/`comment_preserve`/`clause_binding` 257 → 262;
`same_source_equiv` 267 → 272 sources (still 1 catalogued class, 0 novel);
`gen_conformance` preserved 28 → 23.

**Not done, and it is a DESIGN DECISION, not a chore:** converting the remaining
23 means rewriting every parenthesized call in them to juxtaposition — reordering
`planar(normal:…) on X` to `planar on X normal:…`, dropping argument commas.
That is an authoring change to 23 committed probes whose twins those probes'
byte-exact goldens hang off. The alternatives are (a) rewrite them pre-freeze,
(b) declare `aitna/eval/programs/` allowed to hold post-freeze sources and give
the pre-freeze-entry gates a documented, counted exclusion list, or (c) land the
parser cutover and delete the split. Pick one deliberately.

## Corpus diagnostic parity still FILTERS the E tier

`sem_parity::corpus_matches_sem_expect` compares only the four `SEM_CODES`
(E-SORT / E-DOF / E-CAP / E-ARG), so an over-emission of any OTHER `E-` code is
invisible to it. The W and I tiers no longer have this hole — `IMPLEMENTED_W` is
gone and `corpus_matches_w_expect` / `corpus_matches_i_expect` both compare their
whole tier, unfiltered, in both directions — but the E tier still leans on a
scatter of hand-written CORPUS-ABSENT cleanliness guards (relation hard errors,
D9 port spellings, the three `E-CONSTR` families, `E-INSTANCE`), each of which
exists only because the multiset guard cannot see its code. Widening `SEM_EXPECT`
to carry every `E-` code collapses most of them.

Cost is believed to be zero: `grammar_freeze/diag_surface.py` — which compares
EVERY diagnostic code, counted, over all 238 assets with a registered twin — is
green as of 2026-07-23, so the widening should be a pure test-side change. Run it
after touching either checker; it is the only audit that sees a code no
expectation manifest happens to mention.

Related, smaller: `sem_parity.rs` still carries hardcoded corpus footprints for
two info rows (`OVER_EXPECTED`, the 6 `I-ANIM-OVER` assets, and the absence of
`I-RIG`) that `I_EXPECT` now also pins. Two sources of truth for one fact —
delete the hardcoded halves when the E-tier widening rewrites those guards.

**A live divergence this filter hides, found 2026-08-17.** `emit` naming a
`let` instead of a `part` is `E-BIND` in the Python checker and SILENT in Rust:

```
t = shape {
  let k = 0.5
  part x = cube(0.1)
  emit [k]
}
```
`python3 -m aitna.cli` → `E-BIND: emit 'k' is a let, not a part (§4)`.
`aitna check` → `OK — no diagnostics`.

`E-BIND` is not one of the four `SEM_CODES`, so `corpus_matches_sem_expect`
cannot see it, and no corpus asset writes the mistake. The divergence is
unrelated to whatever the `let` holds — it is the `emit` target-binding check
that the port never carried. Fold the fix into the E-tier widening: the widening
is what would have caught this, which is the argument for doing it.
## FIXED — signed zero in the IR wire (`hanging_chain`) was a Rust bug

**Status: fixed.** Root-caused to a Rust formula bug (below) and fixed by routing
`linear_stamps`/`grid_stamps` through `.matmul(&Mat4::IDENT)` instead of a bare
`Mat4::translate`. The `KNOWN_DIVERGENCES` pin is removed — there are now ZERO
known divergences, FAIL still 0. History kept because the *mechanism* is a trap
any new bare-`Mat4::translate` stamp builder would fall into.

The divergence was the LAST real, non-provenance diff the typed comparator found:

    aitna/eval/programs/hanging_chain.aitna::hanging_chain
    $.parts[2].geo.a.items[0].mat.m[11]      python `0.0`   rust `-0.0`

It was invisible before because the old PROV-ONLY test was `==` on parsed JSON,
where `0.0 == -0.0`. It is a genuine **wire byte** difference: `to_wire()` is a
byte-exact contract and the two implementations do not agree on it.

**No longer undecided — it is a Rust FORMULA divergence, not an IEEE artifact.**
Traced through isolation probes (a bare `linear` stamp reproduces it; `weld`/
`move` are red herrings). The chain of custody:

1. `linear_stamps` (`rust/aitna-core/src/compile.rs`) builds each copy's map as
   `Mat4::translate([offset[0]*kf, offset[1]*kf, offset[2]*kf])`. For k=0 the z
   term is `offset[2]*0.0` = `-0.2*0.0` = **`-0.0`** (IEEE: +0 × negative = −0),
   and it lands RAW in `m[11]` because Rust pushes a **bare** translate.
2. The reference's `Frame.mat()` (`aitna/bpy/geo.py:427`) is ALWAYS
   `Mat4.translate(pos) @ rot`. Even for an identity `rot`, that matmul computes
   `m[11] = sum([0*0, 0*0, 1*0, pos_z*1]) = sum([0.0, 0.0, 0.0, -0.0])`, and a
   `+0.0`-seeded sum LAUNDERS `-0.0` -> `+0.0`.
3. Rust SKIPS the identity-rot matmul (the `th==0` stamp optimization,
   byte-equivalent for every value EXCEPT signed zero), so it never launders.

`grid_stamps` (`compile.rs`) has the identical shape. The common signed-zero
idioms — `rotz 0`, `mod(even,2)*(pi/2)`, `move(0,0,-0.0)`, `scale(1,1,0)` — do
NOT diverge (they route through paths that launder).

**FIX is Rust-side, no wire-contract change.** Launder the stamp translation
column so `-0.0`->`+0.0` (add `+0.0`, or run the now-compensated `Mat4::matmul`
the reference uses — after `319ec4d` that matmul is byte-faithful, so
`translate(pos).matmul(&IDENT)` reproduces the reference exactly). Do NOT
"normalise the wire" globally — the divergence is local to two stamp builders.

Until the fix lands it stays pinned by exact path in
`ir_equiv.KNOWN_DIVERGENCES`, which keeps FAIL at baseline while printing the
divergence in full. A pin that stops firing is a STALE PIN and fails `--gate`,
so landing the fix will require removing the pin in the same commit.

## RESOLVED (`319ec4d`) — `Mat4::matmul` is now Neumaier-compensated crate-wide

`Mat4::matmul` (`rust/aitna-core/src/mat4.rs`) used to accumulate each entry with
a naive `+=` loop while the reference's `Mat4.__matmul__` (`aitna/bpy/geo.py:137`)
sums with builtin `sum()` (Neumaier-compensated on CPython 3.12) — **87% of
`frame_mat(t) @ frame_inv(s)` products differed** over 20 000 random pairs. The
seat fold routed around it with a private compensated twin, `seat::matmul_ref`.

**Decision taken: flip the one matmul to compensated and collapse the twin.**
`Mat4::matmul` now maps `pathmath::neumaier_sum` over the k-loop, so it is
byte-identical to the old `matmul_ref`; `matmul_ref` was deleted and its two
callers (`attach_mat`, `world_attach_mat`) repointed at `.matmul()`. The old
discriminator test is now `mat4_matmul_is_compensated`, a flip-regression guard
pinning `Mat4::matmul` to the compensated reference value on a product where
naive and compensated disagree. Ratchet held byte-identical (PASS 6 / PROV-ONLY
307 / SKIP 12 / FAIL 0 / ref-fail 23); the corpus never measured the difference,
so this was a consistency + correct-comment fix, not a behaviour change any
corpus asset can observe.

**FIXED — the norm helpers.** `eval.rs fnorm3` and `compile.rs norm3` once
computed `x²+y²+z²` naively where the reference's `_norm3` (`evaluator.py:998`)
sums with a Neumaier-compensated `sum()` — 1 ULP off on ~9% of vectors. They feed
`make_frame_val{,_up}` / `frame_mat` / `frame_inv` / `make_frame`, so the naive
norm landed on the wire as anchor/joint basis vectors. No corpus asset measured it
(every authored `normal:`/`up:` was axis-aligned), so it was latent — until a
purpose-built corpus asset `tilted_mount` (an arbitrary tilt, `normal:(0.05, 0.12,
0.16)`) made it a live FAIL (11 divergent basis slots). Both helpers now go through
`neumaier_sum` (matching `pathmath::unit` and `Mat4::matmul`); FAIL back to 0,
`tilted_mount` PROV-ONLY. Guards: the asset itself (end-to-end) +
`eval::norm_tests::fnorm3_is_neumaier_compensated` (isolated, minted).

## FIXED — the doubled skip rows (reference bug, was replicated by the port)

**Status: fixed in both the reference and the port.** The reference emitted every
skip row **twice** for a shape whose body seats a part: `eval_materials` recovers
`world_attach_mats` for `_seat_plane` by re-running the whole assembly
(`evaluator.py`), and that internal re-run re-appended a second copy of every skip
to the global `EVAL_SKIPS` sink. The port replicated it (a `skips.extend` in
`compile_static`).

**Fix:** the reference snapshots the sink before the re-run and truncates its
additions (`_skip_mark` / `del EVAL_SKIPS[_skip_mark:]`); the port drops the
`skips.extend`. The instance `SUBSHAPE_EVAL_PASSES` (×3) is a SEPARATE pass and is
untouched — a `widget`/`host`/`host2` probe now reads **1 / 3 / 4** on BOTH sides
(was 2 / 6 / 14). Latent for the corpus (no shape has an attach AND a skip), so
`ir_equiv` held its baseline. Guard: `a_skip_is_not_doubled_by_a_co_occurring_attach`.

## FIXED — `_seat_plane`'s gate was on the STATEMENT, not on "seats a part"

**Status: fixed in both the reference and the port.** `eval_materials` built its
seat map under `if any(isinstance(s, A.AttachStmt) ...)` — a test for the `attach`
STATEMENT, not for "this shape seats a part". Since the joint-`by:` mount desugar,
a part can be seated with no `attach`, and the finish pass then never built the
map: a `planar on <that part>` finish reached the wire **un-seated** (`z = 0.04`
for a `by:`-mounted lid, its own top, not the seated `0.48`), so the paint missed
the moved faces and vanished from the render.

**Fix:** the gate now also fires on a joint with a `by:` mount
(`isinstance(s, A.JointStmt) and s.by is not None` in the reference;
`seats_a_part(body)` in the port), so the seat composes and the plane lands on the
seated faces. Latent for the corpus (every corpus region-finish-on-a-seated-part
also carries an `attach`). Guard: `by_joint_seat_reaches_the_finish_plane` (now
asserts the SEATED `0.48`).

## FIXED — degenerate arithmetic (÷0, 0/0, √neg, mod 0) now raises-and-skips

**Status: fixed.** All four ops now match the reference per-part-skip contract
byte-for-byte (verified on `degprobe`/`modprobe`: identical `parts` and `skips`
rows). The fix, in `eval.rs`:
- division routes through `num_or_vec_div`, which raises `ERR_DIV_ZERO`
  (`"ZeroDivisionError: float division by zero"`) on a zero divisor, per
  component, first-zero-wins — matching Python `/`;
- `sqrt`/`√` route through `sqrt_checked`, raising `ERR_SQRT_DOMAIN`
  (`"ValueError: math domain error"`) for a negative, while `√(-0.0)` still
  returns `-0.0` (−0 is not < 0, as in CPython);
- `mod`-by-zero's message changed to `"ZeroDivisionError: float modulo"`.

`ref_eval_skip` (`compile.rs`) whitelists these three exact messages, so the part
is dropped with one skip row instead of a `null` matrix slot (÷/√) or a fatal
shape abort (mod). Guards: `eval::degenerate_tests` (helpers + byte-exact
messages). Ratchet held byte-identical (no corpus asset reaches these).

The original divergence, kept for context:

The reference raises a Python exception on a degenerate float operation, and the
part/geo carrying it is caught PER PART and SKIPPED (dropped from the wire, one
row in `skips`; sibling parts survive). The Rust port diverges in TWO different
ways depending on the op. Measured through the real pipeline
(`part p = cube(...) |> move (0,0,(<expr>))`, with a sibling `keep` part):

    expr           reference (python)          rust (port)
    1.0 / 0.0      skip div0, keep survives     m[11]=null, part KEPT, keep survives
    0.0 / 0.0      skip zdz,  keep survives     m[11]=null, part KEPT, keep survives
    sqrt(0 - 1)    skip sqrtn, keep survives    m[11]=null, part KEPT, keep survives
    mod(1.0, 0.0)  skip modz, keep survives     FATAL shape error — WHOLE shape lost,
                                                keep is lost too

Three problems, none matching the reference:
1. **`÷0`, `0/0`, `√neg`** — Rust computes the IEEE non-finite result and KEEPS
   the part, serialising `inf`/`NaN` as JSON **`null`** in a numeric matrix slot.
   A `null` where the wire schema requires a float is malformed geometry that
   `serde_json` emits SILENTLY for any non-finite `f64`.
2. **`mod`-by-zero** — Rust raises a FATAL error that aborts the ENTIRE shape,
   where the reference skips only the one offending part. (An earlier single-part
   probe made this look like a match; with a sibling part present it is clearly
   worse than the reference, not equal to it.)
3. Both are STRUCTURAL divergences from the reference's per-part-skip contract.

**Invisible to the corpus** — no asset divides by zero or roots a negative — so
`ir_equiv` measures none of it (FAIL 0 holds). Related: OVERFLOW/UNDERFLOW are
unreachable from source at all, because the lexer rejects scientific notation
(`1e300` fails to parse), so a value that magnitude cannot be authored; only
arithmetic could reach `inf`, and that is the `÷0` row above.

**Resolution taken:** the reference-faithful choice — Rust raises-and-skips on
the same ops. (OVERFLOW/UNDERFLOW remain unreachable from source: the lexer
rejects scientific notation, so no literal that magnitude can be authored; only
arithmetic could reach `inf`, and division is now guarded.)

## The Python gate battery has no runner

There is no CI workflow, no Makefile and no runner script in this repo: every
`grammar_freeze` suite is invoked by hand from prose in `CONTRIBUTING.md` /
`grammar_freeze/README.md`. The ones that matter most are re-exposed as `cargo
test` integration tests (`rust/aitna-cli/tests/{same_source,import_equiv,ir_equiv}_gate.rs`),
which is the only reason they run at all — but that is a workaround, and every
suite NOT so wired (`oracle`, `structural_equiv`, `stmt_equiv`,
`canon_completeness`, `comment_preserve`, `clause_binding`, `negatives_check`,
`migrate_check`, `import_check`, `fuzz_*`) is effectively opt-in.

Exit: one runner (`make check` or a `tools/` script) that runs the battery and
returns a single status, so "the suites are green" is a claim someone can check.

## ~~`corpus_postfreeze/` is a gitignored generated input that goes stale silently~~ — CLOSED 2026-07-28

Closed by the S4 flip, which deleted the tree, its gitignore entry, and its
generator (`apply_codemod`) outright — no gate reads a generated snapshot any
more, so the stale-mirror class this tracked cannot recur. (Its readers
`migrate_check`/`import_check` had already retired in S3.) The general lesson —
a generated input silently accepted as current wants an mtime refusal, like
`grammar_freeze/rust_bin.py`'s stale-binary guard — stands wherever the next
generated input appears.

## A cross-solid selective bevel silently does nothing

`bevel`/`round`'s selective form matches the selector's edges against the subject's
bmesh by exact position. It assumes the selector came from the same solid
expression as the subject. Nothing enforces that.

`_solid_edge_ok` (`aitna/checker.py:6219-6224`) checks the selector's sort and its
`Incident` tag. It never compares the selector's source solid against the bevel
subject. That static gap is deliberate: `DEFERRED.md`'s coplanarity entry decides
against proving it in the checker, and defers the check to a build-time refusal,
the same way `_weld_coplanar_ok` handles a coplanar weld.

The build-time refusal was never written. `_bevel_selective` (`aitna/bpy/realize.py`)
computes the matched set and, when nothing matches, runs `bm.free(); return obj`.
It returns the subject unbevelled, with no error and no diagnostic. An earlier
`if not segs: return obj` has the same shape. An author who mismatches subject and
selector — a copy-paste survives a refactor, say — gets silent-wrong geometry.

No test covers it. `test_selective_bevel` selects edges from a structurally
identical re-expression of the same solid, so the mismatch path never runs.

**Exit:** raise a build-time error when the resolved edge set is empty, mirroring
`_weld_coplanar_ok`'s pattern, and add the regression test. Tightening the checker
instead is the alternative, and it reverses a decision `DEFERRED.md` already made,
so take that route only with that entry amended.

**Build it as `W-SELECT-EMPTY`, not as a bevel-local check** (ratified 2026-07-31,
see `DECISIONS.md`). An empty edge selector and an empty face selector are the same
fact, so they take one code. The severity differs by what the miss costs: a finish
that paints nothing is an advisory, and a bevel that silently returns the unmodified
solid is a refusal.

From `agent-plans/completed/2026-07-02-selective-edge-ops.md`.

## A chart's EXTENT is exact; its interior sampler still walks the polyline

Phase D3 of the resolution-invariant thread
(`agent-plans/2026-08-01-resolution-invariant-denotation.md`) moved the chart
extents to the exact curve: a swept tube's `E_v` is `2πr`, not the inscribed
48-gon's perimeter. The chart's INTERIOR samplers — `rail_at`, `sec_at`,
`mer_at` in `chart.py` / `chart.rs`, and the loft's `Walk` (`loft.py` / `loft.rs`) — still walk
the sampled polyline, with their own sampled walk totals.

This is deliberate, and it is also a gap. A sampler has to land on the REALIZED
mesh, and the realizer still tessellates at the D2 constants; making the sampler
exact today would float every mounted part off the geometry by the sagitta. So a
seat at metric offset `d` along `v` gets `v = d/E_v` from the exact extent, and
the sampler then places it at `v·perimeter_polygon` of polygon arc length — a
0.0714 % shortfall on a 48-segment circle, and proportionally less on anything
coarser-curved.

The DENOTATION is now correct and resolution-free; the evaluation approximates
it, and the approximation improves monotonically with resolution. That is the
right way round — the reverse (an exact sampler over an inexact extent) has no
convergence story at all.

**Narrowed 2026-08-02, phase D5.** D5 gave `realize.py` a resolution profile
(`Quality`, `set_quality`, `agent-plans/2026-08-01-resolution-invariant-denotation.md`)
that scales the MESH the realizer builds — a swept tube or a revolve shell now
has more or fewer facets at `--quality high` / `low`. The chart's INTERIOR
SAMPLER (`rail_at`, `sec_at`, `mer_at` in `chart.py`, and `_HOST_SEG`'s sagitta
sink for mark seating) did NOT move: it stays a DENOTATION read — a mounted
part's pose — and the hard rule this phase drew a line around is that nothing
denotation-coupled reads the profile. `_HOST_SEG`'s sagitta sink is a mark
SEATING decision (rider 4, still open), not a plumbing rename, so this phase
left it untouched by design.

One consequence worth stating plainly: before D5, the chart's approximation and
the realizer's mesh read the SAME fixed constants (48/24/8/10), so a mounted
part's computed pose and the mesh under it were built from the identical
polygon. D5 breaks that coincidence at any non-"standard" profile — the pose is
still the pre-D5 approximation, the mesh under it can now be finer or coarser.
This is not a regression: both the pose and the mesh remain within the SAME
sagitta band of the exact curve TECH_DEBT already priced in, because a finer
mesh only moves CLOSER to the exact curve the pose already approximates. But it
means raising `--quality` no longer tightens a mounted part's fit the way the
original "exit" story below assumed — the two would have to read one shared
resolution for that, and sharing it is exactly the change ruled out of reach in
D5 for the denotation side.

**Exit, restated:** rider 4 (`_HOST_SEG`'s sagitta sink — exact-surface seat vs
declared-facet seat) has to land FIRST, on its own terms as a mark-seating
decision, before the chart interior sampler can safely read a variable
resolution. Do not "fix" one of these samplers in isolation before then: the
pair has to move together or mounted parts leave the surface.

## Tier 2 reads an EXACT contact off a SAMPLED chart — the same D5 boundary

The seat inset's tier 2 (opsem §5.4) solves the contact `(r_c, z_c)` and its
meridian tangent from the profile's EXACT pieces, while the frame the part mates
onto still comes from `Chart.sample`, which walks the SAMPLED meridian
(`_meridian_pts`). The two disagree by the chord defect of today's constants,
exactly as `E_v` (exact since D2) already disagrees with `mer_at`. This is the
D5 boundary above, not a new one: the descriptor deliberately does not bind to
sample counts, because a seat that did would move under `--quality`.

**Exit:** the same one D5 names. When the chart's interior sampler reads the
exact curve, the contact and the frame land on one geometry and the residual
goes to zero. Nothing in §5.4 changes when that happens.

## The lean Rust build (`cargo build -p aitna-core`, no features) does not compile — RETIRED (2026-08-02)

**Closed by deleting the tier, not by fixing it** — the lean build had no
consumer left to serve (DECISIONS, "The lean build tier is retired"). The
original entry follows as the record.

Pre-dates the seating work — see RESEARCH.md, "`cargo build -p aitna-core`
without `--features serde` does not compile". `rigmath` is ungated and reads the
serde-gated `geo`/`curve` since wire 3.0. **Exit:** gate `Joint::path_pieces`
and its readers, or move `Piece` out of the serde tier. Until then the Cargo.toml
claim that the default build proves the front end stands alone is false, and
`cargo test` cannot catch it (the self dev-dependency unifies the feature in).

## The facets of a ball corner are fitted to Blender, not derived (2026-08-03, 2026-12-29)

Where all the edges of a corner are round, both kernels put facets on one ball of radius `w`. Each vertex of both
is on that ball (`bevel_cuts.rs` holds it for 2 to 9 steps). Two choices of the facets do not enclose one volume, so
the choice has a measured cost. Until 2026-12-29 the port used a fan, and about 18 corpus parts were outside the
tolerances. `bevel.rs::emit_blocks` now has the count of facets of Blender, in the same blocks, and one constant,
`PULL` = 0.48, for the place of the inner lines. It is FITTED to measured vertices. The volume of a corner agrees to
3e-4 of `w³`, and a vertex is up to 0.02 `w` from the one of Blender, along the ball.

**Cost:** ten entries of `KNOWN_DIVERGENCES` went. A round with a large `w` for the size of its part can still pass
1e-4 in volume.

**Exit:** none is needed while each vertex is on the ball. Do not fit further constants.

## A chamfer on a BOOLEAN result drifts from the reference (2026-08-03)

The same module's `segments = 1` path is EXACT on every measured primitive
case: a size-2 cube (24 verts, 26 faces, volume 7.562666716258), an 8-gon and
a 48-gon lathe, an L-notch's concave edge, and a selective bevel of four
edges. On a solid that came out of the CSG kernel it drifts by 1e-4 to 1e-3
relative in volume — about 15 corpus parts, listed by name in the plan.

A bisection on 2026-08-03 named the mechanism and removed one part from the
class:

* **`scan_pylon_cluster::dish` is NOT a bevel defect.** Its PRE-bevel union
  already reads 3 components and volume 0.0329343 where the reference reads 2
  and 0.0238971; the bevel moves the volume by 4e-6. `dish_bowl` is
  `shell(0.018)` of a cone — a two-component hollow skin — and the union with
  the spine and the trunnion leaves the inner skin standing. That belongs to
  the `shell`/boolean stack, not here.
* **The rest is a TERMINATION difference at the boolean's seam.** The clearest
  witness is `lib/turret::body` (an 8-gon prism unioned with a box, chamfer
  0.008): 80 reference vertices against 85, and the two meshes agree on EVERY
  vertex but two. The reference holds `(±0.048284, −0.16, 0.15)` — the original
  corner where the cheek's top face ends against the dome's side — and the port
  holds `(±0.048284, −0.16, 0.158)`, the same corner inset by the full width
  INTO the dome's side face. The other five extra vertices are the kernel's
  interior triangulation points inside a face plane; they move no surface and
  the ε metrics do not read them.

**Exit:** recover the reference's rule for terminating a bevel at a vertex
where one adjacent face ENDS against another, as the stop-point rule was
recovered for the selective cube. The port stops a bevel only when the
adjacent edge is unbeveled; the reference also stops it where the face itself
runs out.

## A 2-D boolean drops its short contour edges by a relative ε (2026-10-22)

`csg::drop_noise_vertices` deletes a contour point that lies within
`NOISE_EDGE · extent` of the previous kept point. `NOISE_EDGE` is `1e-5`, and
the extent is the bounding-box diagonal of all contours of the result. It runs
on every `csg::planar_boolean_in` result. RESEARCH ("A noise edge in a 2-D
boolean clamps the bevel of the whole part") records the cause: the f32
clipper leaves an edge of 9.5e-7 where a disc vertex lies on a turned sector
edge (`iris_hatch`, plan `2026-10-19-zfight-visibility-precision.md` §J.7.1
row 16). The bevel clamp reads the smallest `length / rate` over all edges, so
that one edge cut the bevel width of the leaf from 0.012 to 3e-7.

This is debt because the predicate is a tolerance on float output, not an
exact test. Two failure modes follow from it:

* **A real edge under the ε is deleted.** An edge shorter than `1e-5` of the
  extent is lost with no diagnostic. On a large flat part, for example 10 m
  across, that is any edge under 0.1 mm. `bevel::WIDTH_FLOOR` (`1e-4`) makes
  such a feature meaningless to the bevel, but the boolean also feeds parts
  that no bevel reads.
* **A noise edge over the ε is kept.** The measured clipper error is about
  2e-6 of the extent. The margin to `1e-5` is a factor of 5, and nobody has
  measured the error bound of the clipper.

The global bevel clamp is a second cause. A local clamp per edge does not
remove this debt, because the noise edge sits on the rim that the bevel cuts.

Exit: the 2-D boolean decides incidence exactly. Under IR 6.0 the value layer
holds the exact positions, so the incidence of the disc vertex on the sector
edge is decidable before the clipper runs. `W-ZFIGHT` Part 3 carries exact
planes through the realizer on `face_id` (plan §K, Q17–Q25), and an exact 2-D
boolean belongs on that path. When the boolean is exact, delete
`drop_noise_vertices` and keep `tests/planar_noise_edge.rs` as the guard.

## The port's provenance id is STRUCTURAL, because the wire drops the source span (2026-08-06)

The reference identifies the node behind a face by its SOURCE SPAN:
`geo.py::prov_id` hashes `(line, col, end_line, end_col)`, and `realize.py`
stamps that number onto the faces the node introduces. The span rides as a plain
attribute, never a dataclass field, so `geo_to_json` does not write it — the IR
wire the Rust port reads carries no span at all.

`rust/aitna-core/src/select.rs::prov_id` therefore hashes the NODE'S OWN
STRUCTURE and its children's. Both schemes answer the one question a resolver
asks (did this face come from THAT operand?), and the port's resolver stamps and
matches with the same function, so it is self-consistent. The divergence is
visible in one place: two structurally IDENTICAL subtrees at two source
positions carry two ids in the reference and ONE id here.

**Narrowed 2026-12-28.** A shape-wide region finish asks each part, so an equal
primitive in ANOTHER part took the paint: a lens finish of `lib/sensor` painted
the anemometer of `sensor_tower`. `finish.rs` now asks first that the part holds
the operand. Two equal operands in ONE part are still one id here.

One consumer needs more than the port can give today. A `finish` on a MARK
reaches the IR as a `region` target whose payload is an EMPTY `MeshData` stub
(`compile.rs`, `{"kind": "provenance", "geo": {"$": "MeshData", "verts": [],
"faces": [], "spans": []}}`) — the reference matches it through the stub's own
`_prov` span, which the wire does not carry. Every mark's stub is therefore the
same structure, and the port cannot tell two marks apart from the target alone.
The realizer already stamps the relief faces themselves per mark, with the
REFERENCE's own span hash (`select::prov_id_of_span` reads `MeshData.spans`,
which IS on the wire), so the information exists on the mesh; only the target
side is blind.

**Exit:** carry the target's span on the wire — either as a field of the region
target payload, or by giving `MeshData` stubs their `spans`. That is an IR-wire
change with a golden, so it belongs to the slice that consumes `ir.finishes`,
not to the substrate.

## Two realizer ops drop provenance, and the healing node claims their faces (2026-08-06)

`Mesh.prov` (`rust/aitna-core/src/realize.rs`) is carried by the boolean, the
join, the bevel, the solidify family, the weld gate, the fracture and the
bridge. Two paths cannot carry it, and each leaves its triangles UNSET for the
node's own bottom-up stamp:

* the SDF trio (`sdf::extract` — `weld … fillet:`, `smoothmin`, closed `offset`):
  a marching-cubes triangle has a field value behind it, not a source triangle.
  The reference's remesh drops the layer in the same place and for the same
  reason (`realize.py::_stamp_prov`, "remesh drops it").
* the PLANAR leg of the boolean (`csg::planar_boolean`): the 2-D set operation
  re-triangulates the whole region through the kernel's ear-clipper, so no output
  triangle has one input triangle behind it.

**Exit:** none planned — it is the honest answer, and the reference gives the same one.
(A third path, an operand with a dropped triangle, ended on 2026-12-28: such a triangle keeps
its own id, `csg::kernel_faces`.)

## RESOLVED — a material's IDENTITY now rides the wire as `mid` (2026-08-06)

The reference used to cache one backend material per `id(mdef)` — Python OBJECT
identity — and `rust/aitna-core/src/finish.rs` reconstructed that partition from
the wire's VALUES, keyed on `(instance-copy scope, canonical material JSON, uv
mode)`. Two classes of program were provably invisible to that key: a
binder-free `mirror(axis: y) of { bracket(…) }` shares ONE MaterialDef across
its copies while `linear(count: n) of { i: index -> … }` does not (the harvested
finishes are byte-identical either way), and `finish p with:<Texture>` wraps a
FRESH MaterialDef per finish statement (four identical MaterialDefs on the
wire). The cost was 58 of 1527 parts across 7 assets.

**Closed.** Wire 3.1 gives a `MaterialDef` a `mid` token: the evaluator mints one
per MaterialDef it constructs, the IR renumbers them to `m0`, `m1`, … in
first-appearance order over `finishes`, and both backends key their material
cache on `(mid, uv mode)`. See `spec/aitna_asset_ir.md` § "Material identity"
for the contract and RESEARCH.md for the one landmine the port hit on the way.
The material gate's identity class went to ZERO: no `slot names/order` failure
remains, PASS 1404 → 1460.

## `finish.rs` REFUSES three constructs rather than approximating them (2026-08-06)

Each one makes the owning part report an error, so `aitna materials --json`
records "no answer" and the differential SKIPs it instead of grading a wrong
one. None is a silent gap.

* **a flush decal** — `build_decal_material` composites a second Principled BSDF
  over the host's through a Mix Shader on a COPY of the host's node tree. glTF
  core has no shader graph, so the port would have to bake the composite to an
  image. 8 corpus files.
* **a relief-sugar finish that resolves to the WHOLE part** — see the provenance
  entry above; the port refuses when the answer claims nearly every triangle,
  because a relief raises MARKS on a host and never re-surfaces it.

**Exit:** the decal is ordinary port work. The array
cycle left this list with AF-143: `Mesh::copies` records the triangles of each copy.

## The GLB writes SCALAR PBR only; a procedural pattern rides in `extras` (2026-08-06)

`rust/aitna-wasm/src/realize.rs::gltf_material` emits `baseColorFactor`,
`metallicFactor`, `roughnessFactor`, `emissiveFactor`,
`KHR_materials_emissive_strength` and `alphaMode`. A channel the reference drives
from a `TextureDef` has no glTF-core form while the pattern is still procedural,
so the factor takes the pattern's own base tone and the FULL texture record
(kind, scale, colors, range) rides in `extras.aitna_texture.<channel>`. A
consumer can read the authored intent; nothing pretends a flat colour is the
pattern.

No UV set and no image reach the GLB. The reason is measured, not assumed: the
only glTF-representable UV mode is `uv:chart` (box projection reads Blender's
GENERATED coordinates, which glTF materials cannot sample), and NO corpus asset
pairs `image:` with `uv:chart` — the four `image:` assets are all box-projected.
A TEXCOORD_0 set with no texture bound is bytes with no information.

`finish::bake_chart_uv` DOES compute the chart UVs, per triangle corner, and
`PartMaterials.uv` carries them; only the writer drops them.

**Exit:** the pattern-rasterizing slice (ratified R1's "next slice"): bake each
procedural pattern and each box-projected image to an image texture, emit it in
the GLB buffer, and turn `PartMaterials.uv` into TEXCOORD_0.

## A named clip's KEY LAYOUT is not graded against the Blender export

**CLOSED for the writer half (2026-08-06).** `anim::bake_named_clips` bakes one
named glTF animation per `--clip NAME=chan,chan`, over that clip's own member
timebase, with a one-key rest-hold on every joint the clip does not drive.
`realize_glb` / `realize_glb_with_overlays` take an optional `clips_json`, and
`cargo run -p aitna-wasm --example emit_glb -- FILE OUT.glb --clip NAME=a,b`
drives it from a shell. The animation NAMES and the member joint sets match the
Blender export path exactly, verified GLB against GLB on `radar_sentry`,
`gantry_arm` and `welder_arm`.

What stays open is the CURVE-level differential for a clip. `anim_equiv.py`
grades the pure-math tier (member sets, per-clip timebase, rest-hold matrices,
570/570) and the wasm smoke checks the file's structure, but nothing compares
the two files' KEY VALUES. Three known differences make that comparison
non-trivial rather than merely unwritten:

- Blender keys `n` frames over `[T/n, T]`; this writer keys `n + 1` over
  `[0, T]`, with the same `n` (`clip_keys`) for one clip. The curves agree; the
  sample points do not, so a comparator must resample.
- Blender's `export_optimize_animation_size` DROPS every rest-hold track as
  constant, so the Blender file does not carry the cross-fade contract its own
  `bake_clips` docstring states. This writer keeps them (R2, always emit).
- The joint NODE names differ: `build_rig` names the empty `<joint>_joint`,
  this writer names the node `<joint>` (R4, raw ids). A comparator has to map
  one to the other.

Exit: a `grammar_freeze/anim_export_equiv.py` tier that opens both GLBs,
resamples both key sets onto a shared phase grid, and compares the poses. It
needs a Blender subprocess per asset, which is why it is not in the pure-math
tier. Trigger: a reroute asset whose in-game motion disagrees with the IDE.

## A material animation channel reaches no glTF file on a target that reads no pointer

An `animate` channel that drives a `finish … with:` material — an emission
pulse, a colour sweep, a blinking beacon — is classified (`anim::Bucket::
Material`), reported (`W-ANIM-MATERIAL` in the realize review) and then
dropped. glTF core has no material animation, and the Blender path drops it
for the same reason with the same note. 13 corpus assets carry one.

**Partly closed 2026-08-06.** The exit named here — `KHR_animation_pointer` —
is now taken for the targets that verifiably read it. `aitna-wasm`'s writer
lowers an appearance channel to a pointer channel when the TARGET CONSUMER
PROFILE says the consumer resolves one (`aitna_core::profile`; DECISIONS, "GLB
export lowers per TARGET CONSUMER PROFILE"). `babylon` and `unity` take both
the emissive channels and the flow band's UV channel; `godot` takes the
emissive ones only (its importer fails on a UV-offset track, issue #104728).

What remains debt: `generic` — the DEFAULT — plus `three`, `unreal` and
`blender` still drop the channel, because those consumers read no pointer out
of the box. For them the honest answer is unchanged: the `W-ANIM-MATERIAL`
advisory plus the rig manifest, which publishes the channel so a runtime drives
the named material itself. The full exit is the morph-target riding-geometry
tier (core glTF, plays everywhere), parked as Part 4 of
`agent-plans/2026-08-06-target-consumer-profiles.md`.

## The baked pattern is a RASTER, and four things fall out of that

`aitna_core::texbake` rasterizes a `TextureDef` to a PNG the GLB embeds.
Rasterization is the only representation glTF has for a procedural pattern, and
`P-tex-report.md` measures that it carries MORE of the author's intent than the
Blender reference GLB does. It still carries four losses, each with its own
exit:

* **Resolution.** The bake is 256 px a side with 2×2 supersampling. A `scale:`
  above roughly 60 puts fewer than 4 pixels on a cell, so the pattern softens.
  `grammar_freeze/texture_equiv.py` grades the Rust raster against a Python
  raster at the SAME resolution, so it cannot see this — both soften alike.
  Exit: a resolution that follows `scale`, once an asset needs it.
* **Voronoi dimension.** `dots` and `voronoi` run a 2-D cell field here and a
  3-D one in Blender (Blender samples the `z = 0` slice). Both are cell fields
  of the same grain; the cells do not correspond one to one.
* **`normal:` textures.** The reference wires a normal texture through a
  procedural Bump node, never a tangent-space normal map. The GLB writer now
  bakes the height to a `normalTexture` (`texbake::bake_normal` for a pattern,
  `realize.rs::normal_from_height_image` for an image), with two gaps:
  - ~~**Amplitude basis.**~~ CLOSED 2026-10-22. The slope is now per metre:
    `texbake::BUMP_RELIEF_M · dh/ds` (composed-surface-appearance plan §14.2).
    A tile path divides by the metres of one UV unit. For a chart or a box
    image the unit is the slot mean, so a slot that holds faces of different
    sizes gets the mean slope.
  - **Height precision.** The slope of an image height comes from a central
    difference over 8-bit levels: `normal_from_height_image` reads the image
    with `to_rgb8()`, so a 16-bit PNG loses its low byte as well. The per
    metre slope (above) makes the rounding visible. On a linear ramp of one
    level per texel, a texel reads slope 0.1 where the exact slope is 0.2. A
    ramp of 4 levels per texel reads 0.176 against 0.2. The mean over a row is
    correct, so the error is banding, not a bias.
    `an_image_height_ramp_gives_one_slope_at_every_image_size` therefore checks
    the mean, not each texel (PR #37). The Blender reference feeds the same
    image to a Bump node, and nobody has checked whether it bands the same way.
    A procedural height does not take this path: `texbake::bake_normal` reads
    the field in f64. Exit: decode the height at the bit depth of the file
    (16-bit PNG at least), and smooth the difference over more than two texels
    when the file is 8-bit. Grade the result with a ramp test that checks each
    texel.
  - ~~**Green-channel sign.**~~ CLOSED 2026-12-28. The green axis of a glTF normal
    map points UP the image. The atlas and the tile bakes followed that rule. The two
    others took the slope DOWN the image, so their relief read inverted along `v`:
    `normal_from_height_image` (every image height) and `texbake::bake_normal` (tests
    only). Both now negate it. A render of a ridge image in three.js confirms the sign
    on both axes, with and without `TANGENT`
    (`the_green_channel_points_up_the_image` pins it).
* **`pitch:` on a box projection — CLOSED 2026-10-19.** The bake used to write
  `1 / pitch` repeats into one cell over the part's normalized box (or chart)
  span, so the grain was right per bounding box and not per metre. Now a
  `pitch:` leaf bakes a seamless metric TILE (`texbake::metric_tile`: a whole
  number of pattern periods, the noise and voronoi lattice wrapped mod 8), and
  the GLB writer adds a metric UV set per tile length (`TEXCOORD_k` =
  box-projected metres ÷ the tile; the texture names `texCoord: k`). Core glTF
  only, so `generic` reads it. What remains:
  - ~~The metres are measured in the PLACED mesh~~ — FIXED 2026-10-19 (R18):
    the box, generated and metric UV sources read the texture-space position
    `p_tex` in both realizers (see the chart entry below for what does not).
  - A packed metallic-roughness texture holds both channels in one UV set.
    When they name different spaces (a tile and the region, or two tile
    lengths), both bake over the region and the review says `W-TEX-SPACE`.
  - `gradient` has no period, and a decal footprint must not tile, so both
    keep the region bake.
  - The bump slope on a tile is per metre (CLOSED 2026-10-22).
* **`uv:triplanar` and `uv:generated` — CLOSED 2026-10-19.** Both realizers
  now implement them. They differ from `box` only for an IMAGE leaf (a
  procedural samples one 3-D field in every mode), so only an image material
  splits by mode (`render.py::_projection_mode`, `finish.rs::projection_mode`).
  `generated` samples the image FLAT over the bbox-normalized `(x, y)`;
  `triplanar` samples BOX with `TRIPLANAR_BLEND` in Blender. glTF (and so
  GLB, its binary container) samples through one UV set and cannot blend, so
  the writer emits triplanar as the box unwrap and reports `W-UV-TRIPLANAR`.
  This stays debt until the bake to unique UVs exists (DEFERRED, "A bake to
  unique UVs"): every profile without a triplanar shader needs the bake. The Blender half (`test_geo.py::test_uv_projection_modes`)
  has not run: the cloud container has no Blender.

## The chart fit and the decal footprint read the placed positions, not `p_tex` (2026-10-19)

R18 (texture-sort plan §12.1) makes every texture mapping read the
texture-space position `p_tex`, the position with each placement `Xf` left
out. The box projection, the generated projection and the metric UV sets
read it in both realizers: the Rust GLB writer through `Mesh::texture_space`
(`aitna-core/src/realize.rs`), Blender through the `aitna_tex` point
attribute (`realize.py`, `render.py::_tex_space_coord`).

Two mappings still read the PLACED mesh:
- `uv:chart`. `finish::bake_chart_uv` (Rust) and the `aitna_chart` UV layer
  (Blender) fit the chart to the placed positions, and the chart span `E`
  comes from the placed mesh. So a stamped or scaled copy of a charted part
  shows the chart grain of its placed size, not of its object space.
- Decals. The footprint UVs (`decal::Stack::corner_uv`,
  `render.py::_decal_pixel`) are measured in the placed mesh.

Exit: the chart fit reads `Mesh::texture_space` positions (one corner array
per triangle, as the box path does), and `E` comes from `Chart.E_u`/`E_v` on
the unplaced geo (plan §12.1, R18). Two smaller gaps go with it. The Blender
2-D route of a planar boolean (`_planar_boolean`) rebuilds its mesh and takes
the identity texture space at its own level, where the Rust route gives each
output triangle the map of the operand triangle under its centroid. And an
SDF op (`weld` with a fillet, `smoothmin`, a solid `offset`) gives every
triangle the identity at its own level in both realizers, so stamped copies
inside a filleted weld lose their own maps.

## No gate reads DEFAULT_PERIOD — clip durations are ungraded

Found 2026-08-06 while ratifying `DEFAULT_PERIOD = 1.6`: the rebake produced
an EMPTY golden diff. `anim_equiv` bakes phase-normalized curves
(`sweep_value` at `(i/n)*cyc`) and never calls `rigmath.clip_duration`; the
rigmath golden pins pose math, not durations. The constant reaches real
seconds only in the two export bakers (`aitna/bpy/export.py`,
`anim.rs::build_glb`), whose emitted glTF durations no committed golden
grades. A wrong periodless duration ships silently.

**Half closed 2026-12-31:** `rust/aitna-wasm/tests/named_clips.rs` reads the key times and the duration of each animation from the GLB of
the Rust writer, for `clip_probe`. The Blender writer (`aitna/bpy/export.py`) stays without a check.

**Exit:** the Blender-baked GLB-layout tier of `anim_equiv` (specified in
the P-anim-inst report and again at the named-clip landing) grades emitted
keyframe TIMES — land it when clip work resumes, and this entry closes.

## The port's stamped Group carries an element TYPE but still no `Rigged` facet (2026-08-07)

`sem.rs::block_elem` now ports `checker.py::_block_elem`, so `place`, `ring`,
`radial`, `grid`, `linear`, `map`, `chain`, `connect` and `mirror` return a Group
whose ELEMENT type is the `of` body's type instead of `Any` (RESEARCH.md, "The
port typed EVERY stamped Group as `Group(Any)`"). The reference does one more
thing at each of those sites: `_stamp_is_rigged(e)` adds the `Rigged` facet when
the stamped body carries a joint, and the arms return
`group_of(elem, UNIFORM, RIGGED)`. The port returns `group_of(elem, UNIFORM)`
unconditionally.

Nothing in the corpus reads `Rigged` off a Group today, so `sem_parity` is green
either way (47/47, 302 corpus assets). The facet exists for the joints-in-groups
rules (§10) — a rule that refuses, or steers, on "this Group's copies each carry
a rig" cannot be ported until the facet is.

**Exit:** port `_stamp_is_rigged` when the first `Rigged`-reading rule lands, or
when a corpus asset makes the difference observable. Whichever comes first also
gives the change its test.

## The port binds `Any` to every closure parameter, so an ANNOTATED closure param loses its sort (2026-08-07)

`checker.py::_inf_Closure` (4678) binds closure parameter *i* to
`self.ann_type(pann)` — the row the parameter's own annotation names.
`sem.rs::infer_closure` binds `Type::new(ANY)` and drops the annotation. When
the closure BODY's result type depends on the parameter's sort, the two
checkers infer different element types, and the divergence reaches the surface
through any consumer of that type.

Reachable today. `double_sided(x)` returns a Surface row only when `x` is a
Surface, and returns `x` unchanged otherwise:

```
mapfaces_p2 = shape {
  let shell: Solid = cube((1, 1, 1))
  let sides: Group = map(faces(shell)) of { f: Surface -> double_sided(f) }
  let folded: Surface = weld(sides)
  part skin = folded |> thicken(0.02)
}
```

The reference is CLEAN. The port emits `E-SORT` twice — "'folded' annotated
Surface but RHS is Solid" and "thicken needs a Surface, got Solid" — because
`f` reads `Any`, so `double_sided(f)` reads `Any`, so the fold reads Solid.
Measured both ways against the release binary, and byte-identical BEFORE and
AFTER `sem.rs::block_elem` landed: `block_elem` propagates whatever element type
the body produced, and the body already produced the wrong one. This gap is
older than that fix and independent of it.

Two more pieces must land WITH the annotation binding, or fixing it makes things
worse:

* **`ann_type`.** It mints an OPTIMISTIC full capability row for an annotated
  sort, so a capability-REQUIRING check does not false-positive on an erased
  row. That row includes `Closed`.
* **`_map_faces_edges_elem` (checker.py 4696) + `_closure_elem_override`.**
  `Closed` gates the other way — its PRESENCE is the refusal — so the optimistic
  row makes `… on f` inside `map (faces s) of { f: Surface -> … }` raise a false
  `E-CAP` ("a closed shell has no single chart"). The override replaces parameter
  0 with the true single-face type, which is never `Closed`.

The port needs NEITHER piece today, and porting the override alone would be
inert: the port cannot raise that false `E-CAP`, because `Any` carries no
`Closed`. Probe `mapfaces_p3` (`ring … on f` inside a faces-map) confirms it —
reference and port both stay silent on `E-CAP`.

**Exit:** port `ann_type` for closure parameters, `_closure_elem_override` and
`_map_faces_edges_elem` as ONE change, with `mapfaces_p2` promoted from a probe
to a corpus asset at the same time. It cannot enter the corpus before then:
`corpus_matches_sem_expect` grades the port against the REFERENCE verdict, so
the file would fail the suite on the day it landed.

## `I-CARRY` still reads two hosts as riders

Two false positives survive both host guards — the box test
(`realize.py::_wraps_footprint`) and the solid test (`_lies_inside`,
`DECISIONS.md` "I-CARRY reads the rotor's solid, not its box"). Each is a real
host relation, and each fails for its own reason. Neither takes a constant this
repo is willing to ship today.

**1. `gondola_line` ride ← `cable`.** No containment measure sees a RAIL
relation. The gondola hangs from the cable and travels along it, so almost none
of the cable's solid lies in the gondola's hull — `vol_frac` is 0.0057, below
every true positive as well. The candidate clause is EXACT and carries no
constant: for a `slide` or `travel` joint, the candidate's convex hull contains
the WHOLE declared travel segment, `axis_frac == 1.0`
(`tools/measure_carry.py` measures that column). It silences this pair and costs
no true positive. It is also UNGRADED against one: the corpus holds no
slide/travel true positive at all, so the measurement cannot say what the clause
would do to the pair the rule exists for.

**Exit:** a maintainer ruling on whether an exact clause may ship on evidence
that is one-sided — a false positive removed, no true positive available to
test it against. Either the ruling lands, or the corpus gains a slide/travel
true positive and the clause is graded normally.

**2. `hanging_chain` chain_sway ← `hanger_eye`.** Interlinked rings. The chain
swings from the eye and the two are inseparable, but no volume of either lies
inside the other: `vol_frac`, `hull_frac` and `hull_area_frac` are all 0.0000.
The only column that separates the pair is `pivot_d` — the distance from the
joint pivot to the candidate's surface, over the candidate's diagonal — and it
separates by a factor of 1.33. That is the same shape of fitted constant against
a local length that the 2026-08-08 measurement killed (`RESEARCH.md`, "A
scale-relative contact ratio does not separate I-CARRY's populations"), and a
1.33 window is narrower than the 1.12 window that refusal rejected. No constant
ships for it.

**Exit:** a genuinely DIFFERENT measure — one that reads linkage rather than
containment. None is known. Until one exists this pair stays, and the advisory
prints a remedy that would invert the asset.

Grade any replacement on the same 661-pair table: it must keep all 5 true
positives. The instrument is committed — `tools/measure_carry.py` rebuilds the
table under Blender, and `tools/carry_labels.py` holds the ground-truth ruling
for every firing, read from each asset's source. The table itself is derived and
is not committed; the labels cannot be regenerated by running anything.


## `aitna-wasm` strips the virtual root off `source_ref.path` because the core cannot relativize

The Python `ir.compile_ir` takes a `source_root` and relativizes every
provenance path against it. `compile::compile_static_in_with_resolver` has no
such parameter, so a node from an IMPORTED sibling carries the resolver's
absolute path — in the browser, `/ws/lib/arm.aitna`, because the virtual
workspace root is an absolute path.

The IDE matches `source_ref.path` against the path of the buffer it has open, so
a `/ws/` prefix breaks every cross-file selection, silently.
`aitna-wasm::relativize_paths` walks the `/api/ir` envelope and strips the
prefix. It works and it is tested (`ide/test/wasm-smoke.mjs`, the imported
`source_ref.path` case), but it is a patch at the boundary: the core still
cannot express "relativize against this root", and a second consumer of the
envelope would have to repeat the walk.

EXIT: give `compile_static_in_with_resolver` the `source_root` the Python
reference has, emit relative paths at the source, and delete `relativize_paths`.
That touches a gated path (`ir_equiv` compares the wire byte for byte), so it
wants its own slice rather than a ride-along.

## `asset.source` cannot agree between the client and the server

`service.py` writes the ABSOLUTE path under its `--root`; the browser has no
filesystem and writes the workspace-relative path. The field is not read by
`ide/src/main.js`, and `rust/aitna-core/tests/ide_envelope_equiv.rs` drops it on
both sides before comparing — every other field of the asset is compared byte
for byte.

EXIT: the `source_root` work above makes both sides relative, and the field then
agrees. Until then, no consumer may treat `asset.source` as a path it can open.

## The IDE's check envelope agrees on CODES, not on `line`/`col`/`msg`

`ide_envelope_equiv.rs` grades the client's `/api/check` envelope against the
service's by per-code counts, severity, `valid`, `shapes` and `rigs` — the same
contract `sem_parity`/`check_parity` already hold the two checkers to.

Two corpus assets show the two sides placing the SAME advisory differently:
`gripper` (`I-MIRROR` at line 17 vs 24) and `chalice` (`I-DOUBLE-SIDED` at col 3 vs
48). A third one, `I-ANIM-OVER` (col 3 vs 28, and the message renders the domain as
`0.0..1.0` vs `0..1`), was seen on the `iris_hatch` of before 2026-12-28. These are PRE-EXISTING port gaps, not regressions from
the static-IDE work — they were simply invisible while the IDE only ever showed
the Python side.

They matter more now: the gutter marker in the browser is the Rust position.
EXIT: fix the three spans and the one message rendering in `sem.rs`, then tighten
the gate from code counts to full diagnostic equality.

## The whole workspace goes into the overlay map on every compile

`getOverlays()` now sends every saved design, not just the dirty ones, because
wasm has no filesystem and the map IS the file system for import resolution.
The cost is one JSON serialization of the whole workspace per compile — nothing
at today's sizes (640 kB is the entire committed corpus) and linear in a
workspace that grows.

EXIT: send only the transitive import closure of the buffer being compiled. That
needs the import graph, which needs the parse the compile is about to do anyway,
so it is a caching problem rather than a new capability.

## `wasm-opt` is skipped on a local host with binaryen below 116

`build-wasm.sh` refuses `wasm-opt` below version 116: v108 drops the growable
externref table wasm-bindgen 0.2.126 emits, and the module then dies at init
(`WebAssembly.Table.grow(): failed to grow table`). The module without `wasm-opt` is
CORRECT, and it is about 4 % larger after brotli, so a local build prints a note and
continues. The size check then does not run.

With `CI=true` the script and the size check fail in that case. Until 2026-12-29 they
skipped in CI too: `ide-ci.yml` did not install binaryen, and `deploy-ide.yml` installed
the Ubuntu package, version 108. So no size check ran in CI, and the deployed module had
no `wasm-opt`.

EXIT: none needed in the code. Install the version of `wasm-size-baseline.json`:
`npm install --global --ignore-scripts binaryen@134.0.0`.

## A synthesized statement is marked by `span.end == 0`, not by a field

Found while porting `outline` (2026-08-08). The parser fabricates one statement
kind: the `animate <dof> loop` channel `desugar_spins` appends to a bare `spin`.
It has a source POSITION (the joint that minted it) and no source EXTENT.
`crate::parser` marks that with `Span { start: <the joint's start>, end: 0 }`,
and `outline` reads `end == 0` to write the reference's `end_line: 0,
end_col: 0`.

The marker is SOUND — a parsed statement always ends after at least one token,
so no real span can carry `end == 0` — but it is implicit. A reader of
`Stmt.span` who does not know the rule sees a malformed span with `end < start`.

EXIT: an explicit `synthesized: bool` on `Stmt`, the day a SECOND consumer needs
to tell a synthesized statement from a parsed one. `probe` and `rewrite` (plan
Parts 10 and 11) are the likely trigger: both splice source text at a span, and
both must refuse a node that has none.



## The exact `W-ZFIGHT` kernel makes a DEBUG `aitna review` 10–30x slower than release (2026-08-13)

`W-ZFIGHT` now computes an exact plane per face and an exact vertical
cross-section per candidate abscissa, so the review runs
arbitrary-precision integer arithmetic per triangle
(`rust/aitna-core/src/exact2d.rs`, `aitna/coplanar.py`). Every operation is a
`Vec`-backed big integer, which the optimizer folds well and a debug build does
not. Measured over the corpus's heaviest assets:

| asset | before | debug now | RELEASE now |
|---|---|---|---|
| `raw_stamp_probe` | 0.7 s | 31 s | 4.2 s |
| `cobble_tile` | 7.3 s | 15.7 s | 2.1 s |
| `carousel_lamp` | 0.2 s | 6.3 s | 0.9 s |
| `align_probe` | 0.03 s | 0.6 s | 0.11 s |
| `tower_crane` | 11.4 s | 12.5 s | 0.8 s |

**Run `grammar_freeze/geo_review_equiv.py` against the RELEASE binary**
(`AITNA_RUST_BIN=rust/target/release/aitna`, after `cargo build --release`).
The debug sweep passes the harness's 1800 s cap on the whole corpus; the release
sweep is minutes. This is the same reason `mesh_equiv_gate` runs release.

The Python reference pays the same shape of cost: ~12 µs per face for the
plane, and 0.75 s for one region over 46 × 184 triangles (`fractions.Fraction`
is C-implemented, so it lands near the Rust DEBUG build). `_world_faces` now
runs ONCE per object so both halves of the rule share it. Expect the Blender
`geo_review` bake to take noticeably longer than the last one.

Carried on purpose. The review is a build-time lint and the IDE reviews one
design at a time in a release wasm build. Two cheap exits exist if it ever
hurts: decompose each MESH VERTEX once instead of once per triangle corner (a
~3x saving on the dyadic conversion), and add a fixed-width `i256` fast path for
the plane cross product, which covers every corpus coordinate and drops the
`Vec` allocation. Neither changes a verdict — the exact answer is the exact
answer — so either can land without a re-bake.

## ~~The geometry review reads its own mesh and its own joint list~~ — FIXED 2026-08-13, awaiting the bake

**Both fixes are in the working tree; the pins retire at the next
`aitna/golden/geo_review/` bake.** `_logical_relations` now takes `artic` from
`_full_assembly_graph(...).assembly_joints` — the list `build()` rigs from — and
maps each `part` through `E._export_graph_name`, so a hinge-driven part of an
instanced sub-rig is exempt at any nesting depth (the 42 `artic-blind` pins).
`_mesh_islands` now reads `me.loop_triangles` instead of fanning each polygon,
so the contact analysis and the renderer read ONE mesh (the 2 `fan-phantom`
pins). The `tangency` class is untouched, and stays a RULE question. The record
below is the evidence trail.

`render.py`'s `B-*` review builds a private view of the model — `_mesh_islands`
fan-triangulates `o.data`, and `_logical_relations` reads `E.eval_joints` on the
top-level shape only. Both diverge from what `build()` actually emits, and the
Rust port's differential measured the consequences: 44 false or missing
advisories over the corpus, in two classes. `RESEARCH.md`, "The geometry
review's contact analysis reads a mesh the renderer does not", holds the
evidence and the numbers.

Carried on purpose for now: the port is silent where the reference is wrong, so
the STATIC IDE already behaves correctly, and every case is pinned by name in
`grammar_freeze/geo_review_equiv.py::KNOWN_DIVERGENCES`.

**The exit.** Two fixes in `aitna/bpy/render.py`, each with its own re-bake of
`aitna/golden/geo_review/`:

1. `_logical_relations` must take its `artic` set from the assembly the build
   produced, not from `eval_joints(sd)` — the same source `ir.py` reads when it
   fills `PartNode.owner`. That deletes the 42 `artic-blind` pins.
2. `_mesh_islands` must triangulate a face the way the realizer does (ear-clip),
   or read the evaluated triangles rather than fanning the polygon. That deletes
   the 2 `fan-phantom` pins.

The third class, `tangency`, is NOT a defect to fix here: a zero-clearance
contact is undecidable between an f32 and an f64 kernel, so it is the RULE that
needs a ruling. It waits with the rest of the review ladder (`TODO.md` item 3).

## `W-ZFIGHT` decides a claim about a solid from a mesh (2026-08-13)

`realize.py::zfight_advisories` and `_doubled_face_advisories` state a claim
about a SOLID — "these two faces are coincident and both visible" — and read
three things that belong to a MESH to decide it: whether a boolean left a
doubled face, which side of a `1e-3` decimal bucket a plane offset falls on, and
one exposure probe per face. `RESEARCH.md`, "`W-ZFIGHT` reads a MESH where it
claims to read a solid", holds the measurements. Nine advisories over the corpus
disagree between the two kernels for those three reasons, each pinned by name in
`grammar_freeze/geo_review_equiv.py::KNOWN_DIVERGENCES`.

Carried on purpose: the rule is useful as it stands — it catches every
degenerate-instancing case it was written for, and 211 of its 220 corpus
advisories reproduce exactly across two kernels.

**The exit** is a ruling on the rule, not a patch on either side. Points 1 and 2
are RULED and IMPLEMENTED (2026-08-13); their pins retire at the next
`aitna/golden/geo_review/` bake. Point 3 is still open.

1. ~~The plane bucket wants … an exact coplanarity test~~ — DONE. A face carries
   the canonical exact plane `(A, B, C, D)`, so `2.5605` cannot land in two
   buckets (DECISIONS, "W-ZFIGHT coplanarity is an exact predicate";
   `aitna/coplanar.py` + `rust/aitna-core/src/exact2d.rs`). `plane-key-tie`
   (4 pins) goes with it.
2. ~~The exposure test wants to ask about the coincident REGION~~ — DONE. The
   two parts' regions in the shared plane intersect exactly, and the probes are
   the region's own canonical slab decomposition (DECISIONS, "W-ZFIGHT exposure
   reads the exact coincident region"). `probe-per-face` (1 pin) goes with it.
3. The doubled-face half wants a source that is not the kernel's triangle soup
   — the degenerate combinator is visible in the IR, which is where the rule
   was really aiming. `mesh-not-solid` (4 pins) goes with it. The IDENTITY test
   inside that half is now exact on BOTH sides — two faces are doubled when they
   carry the same vertices on the same exact plane — but that does not touch the
   root: a boolean still leaves a doubled face in one kernel and not the other.

**CORRECTION 2026-10-19.** The claim above that the rule "catches every
degenerate-instancing case it was written for" stopped being true at `ef12bf4`.
The exact identity test misses `radial` copies of a body that the rotation does
not map onto itself: the copies have no identical faces, but their caps share
one exact plane and overlap. The cross-part half also misses a flush decal in
the reference, because the reference applies each transform in float32
arithmetic, which puts two denotations of one plane one ulp apart (RESEARCH,
"`W-ZFIGHT` reads a MESH…", item 5). The decal is repaired (#13), and `test_geo.py` lists the four radial seeds as known. The diagnosis and the design
are in `agent-plans/2026-10-19-zfight-visibility-precision.md` §B.

Until then, treat a `W-ZFIGHT` that appears or disappears under a realizer
change as evidence about the rule.

## ~~`fold_union`'s accumulator can fail its own re-entry gate~~ — CLOSED 2026-08-13

**Closed the same day by the ratified exit, implemented.**
`realize::compose_same_slab_group` recognizes a weld/union group whose leaves
are extrusions over ONE shared slab and composes them as an exact 2-D
`CrossSection` union, extruded once, so the degenerate coplanar seam never
reaches the 3-D kernel. `check_operand` is unchanged, on every operand. The
record of WHY sits in DECISIONS, "A same-slab extrusion group composes in 2-D".
The survey below stands as the evidence trail — every refuted exit stays
written down, because each one is a route a later session would otherwise
re-walk.

The Rust side unions a weld-as-boolean-operand pairwise (`csg::fold_union`)
because the manifold kernel refuses self-intersecting input that Blender's
exact solver tolerates (DECISIONS, "Reject self-intersecting … BEFORE the
kernel"). On `desk_fan`'s rotor, step 0∪1 succeeds and the RESULT then fails
`check_operand` as operand `a` of step 2 — a real few-mm crossing at the thin
blade tips near the coincident ring-0 pivot (AF-22). Blast radius: one corpus
asset (full Rust realize sweep, 2026-08-13, everything else clean). Do NOT
loosen the gate — the bevel-hole precedent (DECISIONS, "A bevel's face
substitution breaks over a HOLE") shows that path yields silently wrong
volumes. **Both first-line exits are MEASURED REFUTED (2026-08-13, same
day):** re-cleaning the accumulator is a no-op (`to_kernel` already runs
`gated()` on every operand lazily, and the near-touching vertices sit 0.15 mm
apart — far outside the exact-bit-pattern weld), and all 6 fold orders fail
identically (the blades are 120° copies of one pivot; every first union makes
the same seam). The sharper root cause: the kernel's OWN union output carries
a ~1e-14 penetration at the degenerate seam, and `self_intersects`' strict
`> 0` predicate classifies that as a proper crossing (barycentric margins
1.4e-11 … 6e-18 — the noise floor, not geometry). Exact arithmetic does not
dissolve it: the float mesh genuinely crosses by 1e-14. **The remaining
design space is a RULING, not a patch:** quantize the kernel's boolean
OUTPUT at a declared quantum so noise-scale penetration collapses to
tangency (which the gate rightly admits), or pin the asset as a known
kernel divergence until robust booleans exist. Blocks a clean `mesh_equiv`
run on `desk_fan`, so it precedes the review-ladder bake wave.

**A third exit is MEASURED REFUTED (2026-08-13): "test the operand in the
kernel's f32 input domain".** The reading was that `check_operand` grades an
f64 mesh while the kernel ingests f32, so an f32 round-trip before the check
would turn the 1e-14 penetration into exact coplanarity. It does not, for two
independent reasons. First, the gate ALREADY runs on the quantized mesh:
`to_kernel` computes `gated(m)` — which applies `quantize` to every
coordinate — and hands THAT to `check_operand`. Second, the failing
accumulator is the kernel's own read-back, so its coordinates are f32-exact
before any port code touches them: all 389 vertices satisfy
`quantize1(x) == x`, and a re-quantize plus a re-weld both leave
`self_intersects` true. The noise is in the PREDICATE arithmetic over
f32-exact coordinates, not in the coordinates. A plane through three f32
points is not itself f32-representable, so a fourth f32 point sits 1e-14 off
it; no input-side rounding can move it onto the plane. All 15 crossing pairs
share one shape: one edge endpoint lies at f32-noise distance from the other
triangle's plane (2.9e-9 … 9e-10 in model units, blade radius 0.014) while
the other endpoint lies 3 mm clear, so the predicate reports a crossing at a
point that is geometrically a vertex touch. Bypassing the self-intersection
refusal does NOT recover the asset either: the fold then completes the
3-blade union and produces a 1025-vertex, 2046-triangle accumulator that is
NON-MANIFOLD (a directed edge used twice), which the next step refuses. The
kernel returns broken topology when it is fed the seam, which is the
silent-wrong-answer class the gate exists to stop.

**The differential against upstream (2026-08-13, same day) settles the
design.** Upstream C++ v3.5.2 on the identical input also emits noise-floor
crossings — crossing-freedom is not part of EITHER kernel's contract
(RESEARCH.md, "The boolean kernels guarantee topological validity, NOT
crossing-freedom") — and the crate's 3-way output additionally goes
non-manifold where upstream's stays valid (its gear-test port is
`#[ignore]`d for exactly this class). So: not a kernel swap, not an
upstream bug, not a gate tolerance. **The exit: compose a weld/union whose
leaves are SAME-AXIS, SAME-SPAN extrusions as an exact 2D polygon union
(`CrossSection`, already in the crate and in `csg.rs`'s use) extruded once
— the degenerate coplanar seam then never reaches the 3D kernel.** The
`check_operand` gate stayed as it was, on every operand, until 2026-12-28
(DECISIONS, "The kernel's own output skips the crossing test").

## The bevel kept no flat interior, so a beveled flush interface lost its advisory — CLOSED for `bench_grinder`, and the DIAGNOSIS was wrong (2026-08-13, corrected 2026-08-14)

The original entry named the mechanism as "the port's SDF fillet/smoothmin
bevel produces a continuously curved surface". **That is false.** There is no
SDF in the bevel path: `Geo::Bevel` goes to `bevel.rs`, a polygon-level bevel
built from first principles under DECISIONS ruling Q-b, and the SDF trio
(`weld fillet:`, `smoothmin`, closed-solid `offset`) never sees it. The two
pins carry two DIFFERENT causes; the entry above merged them.

**`bench_grinder` — a bevel defect, and now fixed.** The bevel moved a
boundary vertex ALONG its own region's normal by about 1e-18. The offset
`w/s·(â + b̂)` is in the region's plane in exact arithmetic; in f64 each unit
direction carries a rounding residue along the normal, and the scale `w/s`
multiplies it up. `pv[m] + 1e-18` rounds back to `pv[m]` for some vertices of
a face and up one ULP for others, so one flat face carried one plane key per
triangle. Measured: the wheel's cap at `x = 0.23` held 46 facets on 46
DISTINCT exact keys, none of them the spindle's, and `W-ZFIGHT` was silent.
`corner_points` now writes the vertex's OWN coordinate back along an AXIAL
region's normal (`AXIS_COS`), which is exact rather than approximate. The cap
now holds 21 of its 46 facets on the spindle's exact key — the same split the
UNBEVELED cylinder already had — and the advisory fires.

**`booster_tile` — NOT a bevel defect.** The port's `base_plate` is
bit-identical to the reference's: 24 vertices, 44 triangles, volume
0.056435999, the golden's own numbers. Both bevels consume the whole side
wall (the clamp lands at 0.03, half the plate's thickness), so "the port's
beveled wall is rounder than the reference's" is also false. The flush plane
the reference matches on is the TOP face at `z = 0.03`, and the port's two
sides disagree there for a different reason — see the entry below.

Residual: an OBLIQUE region gets no flat-interior guarantee, and cannot. No
rounding of `pv + delta` lands on an oblique plane exactly for every vertex.
That is the `f64-exactness` class, whose exit is the symbolic plane.

## Only kernel-touched parts are quantized to f32, so two flush faces of one asset can key to different planes (2026-08-14)

The kernel integration contract quantizes every coordinate to f32 BEFORE the
kernel (DECISIONS, "The realizer kernel is `manifold-rust`"). A part that
never reaches the kernel keeps f64. Blender has no such split: it stores every
mesh coordinate in f32, so the reference quantizes the whole scene.

MEASURED on `booster_tile`. `base_plate` is `cube |> bevel`, no kernel, so its
top face sits at `z = 0.03` in f64 and keys to `(0, 0, 2⁵⁵, 1080863910568919)`.
`border_recess` is `border_outer ∖ border_inner`, so the kernel quantized it
and its top face sits at `z = 0.029999999329447746` — f32's `0.03` — and keys
to `(0, 0, 2²⁹, 16106127)`. The two faces are flush, co-facing, and overlap
over the annulus between `±0.42` and `±0.47`. The reference sees ONE plane and
fires `W-ZFIGHT`; the port sees two and is silent. `grammar_freeze/
geo_review_equiv.py` pins this as `bevel-no-flat`, which is the wrong reason.

**The exit:** quantize the realized mesh to f32 uniformly, as the reference's
own storage does, rather than only on the kernel boundary. The blast radius is
every mesh metric in the corpus, so it is a deliberate regold, not a patch.

**Re-measure first (2026-10-19).** Part of what this entry attributes to f32
storage is the reference's float32 transform ARITHMETIC (RESEARCH, "`W-ZFIGHT`
reads a MESH…", item 5). Part 0.1 of
`agent-plans/2026-10-19-zfight-visibility-precision.md` applies the transform
in f64 in the reference. Re-measure the `mixed-precision` class after it
lands, before this ruling is taken.

**Deferred to Part 2 (Alex, 2026-10-20;** DECISIONS, "Rulings on the exact
value layer and the `W-ZFIGHT` inputs"**).** The review will read exact planes,
so the final mesh precision touches only the in-plane region residue.

## ~~The GIF capture emits identical frames for a geometry-channel design~~ FIXED

Found 2026-08-18 by the Part F design review (the full review:
`agent-plans/attachments/2026-08-18-part-f-design-review.md`, F4).
`gifBytes` (`ide/src/main.js`) varied channel phase synchronously, but a
`geom` channel only moves through the async recompile path
(`queueGeometryChannel` → worker), which `renderCaptureFrame` never
triggered. A GIF of `spectrum_ring` or `iris_hatch` was therefore 24
identical frames, with the button enabled and a success pill.

**Fixed 2026-08-18** in the Part F slice 1 capture rework. `gifBytes` is
async and AWAITS one `recompile` per frame for a geometry channel. The
choice came from measurement, not preference — one full recompile in
headless Chromium (swiftshader) costs 24 ms for `gyro_gimbal`, 56 ms for
`spectrum_ring`, 146 ms for `iris_hatch` and 333 ms for
`gear_spinner_beacon`, so a 24-frame cycle costs 0.6 s to 8 s. A capture
is an explicit one-shot action and it shows a per-frame progress pill, so
awaiting is honest where refusing would be needless. `GIF_GEOMETRY_BUDGET_MS`
(45 s) refuses in plain words for a design far heavier than any of these.
`captureGifBytesTest` reports `distinctFrames`, and the browser regression
"a geometry-channel gif records real motion, not one repeated frame" pins
`spectrum_ring` at 24 distinct frames.

## The texture-tree size bound is checked at evaluation, not in the checker

Plan section 8.3 asks the checker to refuse a composed texture deeper than a spec constant or with more nodes than a spec constant. Step 1 of the texture sort checks the bound in both evaluators (`TEXTURE_TREE_MAX_DEPTH = 16`, `TEXTURE_TREE_MAX_NODES = 256`, `mix` raises an evaluation error that names both limits), because the evaluator is where the tree exists. A tree through a `fn` or a `map` is only known after evaluation, so a static bound would be partial.

**The exit:** a static check on the tree that a literal `mix` nest forms, once step 2 adds more operations and the corpus maximum is measured. The evaluator bound stays as the backstop.

Step 2 (2026-10-20) added six operations under the same evaluator bound (`_tex_op`, `eval.rs::tex_op`), and the message names the operation's source spelling (`*: the texture tree is too large …`). The corpus maximum is not measured yet: the deepest corpus tree is `tex_ring_probe`'s roughness (a pipe of `remap` and `clamp` over a leaf, depth 3).

## A JPEG image inside a composed texture is refused by the core and the Python reference (2026-10-19)

Step 1 of the texture-sort plan (`agent-plans/2026-10-18-texture-sort-and-mapping-law.md`,
§2.6) samples an image leaf inside a texture tree. `texbake::node_from_value`
decodes a PNG with the decoder in `rust/aitna-core/src/png.rs`. The crate has
no JPEG decoder. `texbake::node_from_value` returns the error "a JPEG image
inside a composed texture is not supported yet; use a PNG" for a JPEG leaf, and
`grammar_freeze/texture_equiv.py` twins the text. The CLI's `aitna textures
--tree` (the `texture_equiv` candidate) reports that error.

The GLB realizer is NOT affected (closed 2026-10-19). `aitna-wasm` already
depends on the `image` crate, so `realize.rs::decode_jpeg` decodes the bytes and
passes them in through `texbake::node_from_value_with` (an `ImageDecoder`
closure). The core stays free of the dependency. The decoder refuses an image
over `png::MAX_DIM`, as the PNG decoder does.

A single-leaf texture is not affected. `embedded_image` still returns JPEG bytes
and the GLB writer still embeds them unchanged. Only a leaf that a tree must
SAMPLE needs the pixels.

**Exit:** a ruling on a JPEG decoder for the core and the Python reference.
Either a hand-written baseline decoder in `png.rs`'s style (a Huffman decoder,
an inverse DCT and the YCbCr conversion), or a dependency. The repo keeps its
dependencies minimal (`rust/aitna-core/Cargo.toml`), so the dependency route
needs its own entry in `DECISIONS.md`. The Python reference has no JPEG decoder
in the standard library either, so the reference needs the same ruling. Until
then, `texture_equiv` cannot grade a JPEG leaf in a tree, and the GLB is the
only consumer that samples one.

## A `pitch:` leaf inside a composed texture is not metric in the GLB (2026-10-19)

`realize.rs::gltf_material` bakes a composed texture (`TexOp`) once per
channel, over the REGION coordinate `[0, 1]²` that TEXCOORD_0 carries (box,
generated or chart). A `pitch:` leaf inside the tree therefore bakes
`1 / pitch` repeats across the region, not one repeat per `pitch` metres. A
`pitch:` leaf ALONE keeps the metric tile and its metric UV set (the
"`pitch:` on a box projection" item above). The packed metallic-roughness
texture has one grid, so a `pitch:` leaf on the other channel of a pack that
holds a tree is in the same position. The writer reports each such channel
with `W-TEX-UNITS`. Blender reads a `pitch:` leaf through the `Object`
coordinate in a tree too, so the reference grain stays metric.

**Exit:** bake the tree on a metric UV set when every leaf of the tree (and of
its pack partner) is metric: one tile length that is a whole multiple of each
leaf's period, the `MetricSets` machinery as it is. For a tree that mixes a
metric leaf and a region leaf, bake per part, with the region extent `E` of
that part (plan §2.4), so each leaf gets its own unit. In both cases the metres
and `E` come from the texture-space position `p_tex` (R18), as the metric sets
already do.

## ~~`_overlap_depth` reads zero on coincident walls — `align_probe`~~ FIXED (2026-10-19)

`align_probe`'s `stud_flat` and `stud_centred` are coaxial cylinders with the
same radius. One spans `z ∈ [−0.01, 0.11]` and the other `z ∈ [−0.06, 0.06]`.
Their volumes overlap over a length of `0.07`. Rust's `overlap_depth` reports
`0.0399`. The reference reported `3.4e-4` before the single-rounding fix and no
pair after it.

**The cause, confirmed:** the CONTACT BAND, not the depth measure. The
reference built the band from `BVHTree.overlap` (`render.py::overlap_pairs`,
`bands`), and Blender's float32 triangle test drops a contact that only
TOUCHES. Every vertex of each stud's cap lies on the other stud's wall, so each
cap triangle touches the other wall and crosses nothing. `BVHTree.overlap`
returned 12 wall-to-wall pairs and no cap triangle. Every band edge then lay on
the other wall, and `on_surface` correctly rejected each midpoint. The deep cap
diagonals never entered the midpoint term. The old `3.4e-4` was the same defect:
the f32 test happened to admit a few rim triangles of the cap, and their short
chord sits at the 48-gon's sagitta, `r · cos 3.75° · (1 − cos 7.5°) = 3.41e-4`.

**The fix:** `bands` now uses `realize.py::tris_meet`, a step-for-step port of
`review.rs::tri_tri_intersect`, behind a BVH range query. The two kernels
compute one band predicate, and a touching triangle is in the band. The
reference now reports `0.019957`. The gap to the port's `0.0399` is the
triangulation, which DECISIONS already accepts ("What still cannot agree to the
last digit"): the port fans the cap, so one diagonal runs through the axis and
its midpoint sits at the apothem `0.03991`. Blender's cap triangulation has no
such diagonal, and its deepest chord midpoint is `0.02` from the axis.
RESEARCH, "The contact band must hold the triangles that TOUCH", has the
measurement. The `coincident-wall-depth` pin and its class in
`grammar_freeze/geo_review_equiv.py` are deleted.

## The committed goldens were baked on Blender 5.2.0; the review machine runs 5.2.2 (2026-10-19)

All 298 index hashes in the three Blender-baked golden trees
(`aitna/golden/mesh_equiv/`, `geo_review/`, `geo_review_animation/`) were stale
on Blender 5.2.2, because the realize version stamp includes the Blender
version string (`grammar_freeze/bake_cache.py`, the stamp's item (c)). That is
the designed behaviour: an unknown Blender is treated as a stale-golden
generator. A re-bake of
`origin/main` on 5.2.2 reproduced the goldens almost exactly: `geo_review` 0
files changed, `geo_review_animation` 2, `mesh_equiv` 3 (largest change
`1.3e-7`). `fuel_depot`'s `genus` field also flips between two bakes of the SAME
source, so that row is bake nondeterminism, not a version effect.

**Carried:** the single-rounding regold re-baked all three trees on 5.2.2, so
the hashes are current again. **The gap:** the stamp is one coarse hash, so a
Blender version change and a realizer change look the same — 298 stale hashes
either way. **The exit:** report WHICH stamp input changed (the Blender version
string, or a realize-defining source), so a version change shows as one named
event.

## A divergence pin's class is not checked against `DIVERGENCE_REASONS` (2026-10-19)

`grammar_freeze/geo_review_equiv.py` declares the pin classes in
`DIVERGENCE_REASONS`, but no code checks that every pin names a registered
class. A misspelled class is accepted silently. Found while registering
`coincident-wall-depth`. **The exit:** one assertion at import that every
pinned class is a key of `DIVERGENCE_REASONS`.

## The Rust evaluator refuses a comparison operator the reference evaluates (2026-10-19; CLOSED 2026-10-21)

**CLOSED** by `W-ZFIGHT` Part 2 (branch `zfight/part2-exact-values`):
`eval.rs::eval_bin` evaluates `<`, `<=`, `>`, `>=`, `==`, `!=` to `1` or `0`,
on the exact values when both are exact, else on the f64. The record below is
the history.


`rust/aitna-core/src/eval.rs::eval_bin` handles `+`, `-` and `*` in its
numeric arm (division elsewhere) and returns
`unsupported binary op '<op>'` for `<`, `<=`, `>`, `>=`, `==`. The Python
evaluator returns `1.0` or `0.0` for a comparison (`evaluator.py`, `_ev_Bin`),
and the checker types it `BOOL`. Measured: a part built with
`move((p > 2, 0, 0))` realizes in Python and fails in `aitna realize` with
`unsupported binary op '>'`. The corpus uses comparisons in `where` clauses,
which the checker folds at the parameter defaults (`sem.rs` folds them too), so
no corpus asset reaches the Rust arm today. Found by the float-collapse survey
of `agent-plans/2026-10-19-zfight-visibility-precision.md` (§J.3).

**The exit:** decide whether a comparison is a value outside `where` (then Rust
evaluates it as Python does, with a conformance case) or only a `where`
predicate (then the checker refuses it elsewhere, in both kernels). **Ruled
2026-10-20 (Alex):** the first. It closes in Part 2 of the `W-ZFIGHT` plan,
where a comparison is a discrete operation on an exact value.

## The exact value layer's Part 1: four shortcuts (2026-10-20)

Part 1 of `agent-plans/2026-10-19-zfight-visibility-precision.md` ships the
number type as a standalone module (`aitna/exact*.py`,
`rust/aitna-core/src/exact*.rs`). It carries three gaps on purpose (a
fourth, the engine's recursion, is CLOSED: see item 2).

1. **A value's field is the compositum of its LEAVES' fields, not the smallest
   field that holds it.** `cospi(2/7)^2 + sinpi(2/7)^2` is `1` in
   `Q(zeta_28)`, not in `Q`. Equality is correct (both sides lift to the
   compositum), but a HASH of a canonical element needs one field per value.
   **The exit:** conductor reduction (test each prime of `N` for a subfield)
   when Part 5 groups planes by hash.
2. ~~**The engine recurses once per tree level.**~~ **CLOSED 2026-10-20:** the
   engine and every walk use explicit stacks in both kernels; the deepest
   trees measured at the cap run on a 16 KB thread (plan §J.5, "Iterative evaluation").
3. **The algebraic `sqrt` takes a rational only.** `sqrt` of an irrational
   field element is constructive, although it is often algebraic. **The
   exit:** none planned; §C.2's radicals are norms of rational vectors.
4. **The corpus measurement is a proxy.** `tools/measure_exact.py` recovers
   angles and lengths from f64 and does not see 1 093 prims under a frame
   placement (plan §J.5). **The exit:** re-run it on Part 2's exact value
   chain (DEFERRED, "The measurements that can revise the `W-ZFIGHT`
   constants").

## ~~A procedural pattern under `uv:box` is a 3-D field in Blender and a per-face 2-D field in the GLB (2026-10-20)~~ — CLOSED 2026-10-21

**Closed by steps 1–5 of `agent-plans/2026-10-21-composed-surface-appearance.md`
(§14.1).** A procedural leaf under `uv:box`, `uv:generated` and `uv:triplanar`
is SOLID in both realizers: one Aitna-owned field of the texture-space position
(operational semantics § appearance, "The pattern kernels"), baked per texel on
a unique unwrap (`aitna_core::atlas`, `aitna/bpy/bake.py`). The render-parity
gate (`aitna/bpy/test_render_parity.py`) holds every asset of its slice under
mean ΔE00 ≤ 1 and p95 ≤ 2. The text below is the record of the gap.


Found while the cheatsheet gained the `wave` direction (texture-sort plan, step 2;
round r49 asked which way the bands run). Blender samples a procedural pattern
under `uv:box` at the 3-D `Generated` coordinate (`render.py::_tex_color_socket`),
so a `wave` (`bands_direction = "X"`) depends on the part's X alone: on a face
that faces ±X, X is constant and the face shows ONE value. The GLB bakes the
pattern over a 2-D region coordinate and projects each triangle by dropping its
dominant normal axis (`texbake::box_project`): a ±X face takes `(y, z)`, so the
GLB shows bands that vary along Y there. The ±Y and ±Z faces agree, because
their projections keep X as `u`. The EEVEE render of the step-2 probe shows the
Blender half (a block whose ±X face is plain). The same split affects every
two-dimensional pattern (`checker`, `grid`, `dots`, `voronoi`, `noise`) on every
face, as a shift or a change of section: a 3-D checker on a face `z = c` is
not the 2-D checker of `(x, y)`. No gate sees it: `texture_equiv` grades the
Rust bake against a Python twin in region space, and `material_equiv` grades a
record that names the pattern, not its pixels.

**The exit:** one projection law in the spec for a procedural pattern under
`uv:box`, and both realizers on it. Either Blender samples the 2-D box
projection (a Texture Coordinate node per axis, as the image path already
does), or the GLB bakes a 3-D field per face. The plan's mapping law (§2.2)
names `box` as a pullback with one face per point, which is the 2-D reading.

**Measured 2026-10-21** (`tools/render_parity_REPORT.md`). The projection is
one of TWO visible causes. The other is the pattern function: Blender draws its
native nodes, and the GLB draws `texbake::sample`, so `noise`, `voronoi` and
`dots` differ in layout and in look on every face. Each cause alone scores ꟻLIP
0.10–0.66 where an asset has visible texture. On a curved part the 2-D box
projection is itself the defect: `box_project` maps the +X and −X groups of a
cylinder wall onto one square, so the GLB shows mirrored patches and hard seams
(`rusty_water_tank`). **The exit is revised:** the plan
`agent-plans/2026-10-21-composed-surface-appearance.md` proposes a solid
reading for a procedural leaf under `uv:box`, one Aitna-owned function in both
realizers, and a per-part bake on a unique unwrap (its steps 1–5).

## The 2-D reading under `uv:chart` repeats the unit cell (2026-10-21)

Under `uv:chart` both realizers bake ONE cell `[0, 1)²` of a procedural leaf and
repeat it (`texbake::bake_node_tile`, `bake.py::chart_socket`), so a leaf shows
`f(frac u, frac v)`. A cylinder wall closes at `u = 1`, so `u` has no seam. `v` is
scaled by the circumference and can pass 1: a whole `scale:` of `checker` or
`grid` repeats with no seam there, and `noise`, `voronoi` and `dots` show a seam
at each whole `v`, because their 2-D lattice has no period at a `scale:`. Before
2026-10-21 the Blender reference drew the unbounded field and the GLB drew the
tile; now both draw the tile, so the two agree and the seam is in both.

**CLOSED 2026-10-22.** The tile gives the random kinds a whole period and `wave` whole
cycles (`TexSpec::for_chart`). What remains: a wall taller than its circumference
repeats the cell every circumference (a taller tile would remove it), and a `checker` with
an odd count has two like squares at the wrap.

## A fine grain that is not a `wave` bakes soft when the atlas cap bites (2026-10-22)

The atlas holds at most 1024 texels a side. A `noise`, `voronoi`, `dots`, `checker` or
`grid` leaf, or a `scale:` wave, with a fine grain on a large part gets fewer than the
texels it asks for (`density_held < 1` in the review's `texture_bake.atlases`). Only a
`pitch:` wave has a strip (plan §14.2). The other kinds are 3-D fields, and no 2-D tile
holds them exactly. **Exit:** a per-profile cap above 1024, or a tile per axis-aligned
plane for the periodic kinds (`checker`, `grid`). Not built.

A `pitch:` wave with a `frame:` has no strip either, because the strip coordinate is the
object X. **Exit:** give the strip the coordinate `n̂·(p − c)` of the frame.

## The strip normal of a `wave` is too strong on a tilted face (2026-10-22)

The strip normal map holds the slope along the strip direction as if the face were
perpendicular to X. On a face with normal `n` the true slope is smaller by
`|w_∥| = √(1 − (w·n)²)`; the Blender reference is exact. A face whose normal is ±X shows a
constant tilt, not a bump. The corpus case (`brushed_steel_panel`) is exact on the face
and wrong on its 20 mm edge faces. **Exit:** none in core glTF; a profile with
`KHR_texture_transform` or a vertex-tangent attribute can carry the factor.

## A textured `emission:` reaches the GLB and not the Blender render (2026-10-21)

`render.py::_write_bsdf_channels` wires an emission COLOUR only; a texture on
`emission:` leaves the sockets at their factory default. The GLB writes the
texture as `emissiveTexture` (on a SOLID slot, from the atlas). The render-parity
slice holds no textured emission. This predates the solid bake.

**The exit:** wire a textured emission in the reference through the same baked
image (`bake.solid_socket`) and a white Emission Color, with the strength.

## The GLB ships an inward-wound `revolve` single-sided, so a glTF viewer culls it (2026-10-21)

`realize::bm_revolve` keeps the reference's winding on purpose (RESEARCH, "The
reference's `revolve` leaves the lathed body wound INWARD"). The meridian idiom
gives an INWARD winding. The GLB writer copies that winding and marks no
material `doubleSided`, so a glTF consumer culls the outer surface. The body of
`rusted_oil_drum` has signed volume −0.2304 in its GLB, and the Blender glTF
importer renders the drum see-through (`tools/render_parity_REPORT.md`,
item 5). The four corpus parts in that RESEARCH entry (`turned_vase`,
`chalice`, `turbine_intake`, `inner_rib_pipe`) take the same path; the GLB of
`turned_vase` measures −0.0159. No gate
reads the GLB's winding: `mesh_equiv` grades the realized mesh, which is
correct to keep inward.

**The exit:** the GLB writer orients each closed part outward (a negative
signed volume flips every triangle) at export, after the realizer. The realized
mesh and its goldens do not change. A part that is not closed keeps its
winding, and the writer marks its material `doubleSided`.

## `W-ANIM-MATERIAL` reads an Ease map with an animated bound as a texture (2026-10-21)

The lint walks every `let` and every `finish` material for a call whose head
is `texture`, `pattern` or one of `TEX_OP_HEADS` (`mix`, `smoothstep`, `clamp`,
`remap`), and fires when an argument refers to an animated param
(`checker.py::_check_anim_texture`, the `sem.rs` twin). It does not ask the
sort of the first argument. So `let soft: Ease = smoothstep(sine, k, 0.8)`
with an animated `k` gets a false `W-ANIM-MATERIAL`. The same was true of
`remap` on an Ease before `clamp` and `smoothstep` joined it. An `ease:`
argument written inline is not a root of the walk, so it is not affected. No
corpus asset binds an Ease map with an animated bound.

**The exit:** skip a map call whose first argument infers to `Ease` in both
checkers, with a sem boundary case that pins the silence.

## The exact value layer's Part 2: what the first scope leaves out (2026-10-21)

Part 2 of `agent-plans/2026-10-19-zfight-visibility-precision.md` ships the
exact value layer as IR 6.0 (released 2026-10-22;
`spec/aitna_operational_semantics.md` §7.1). It carries these gaps on purpose:

1. **Frame values are exact in part only.** Ruling Q15 made the stamp
   `Frame` binder, `frame(...)` / `pivot(...)` of exact inputs, and
   `solid @ center` / `about: center` exact, and the exact-joint build added
   `axis(...)`, `segment(...)` and frame selectors (spec §7.1). A chart
   coordinate (`@ (u, v)` on a prim face, the second half of Q15), a seat and
   an instance PORT still read the lowering. **The exit:** DEFERRED, "An exact
   frame for `@ (u, v)` on a prim face", for the chart; a port, when the Rust
   port record (`compile::PortRec`) carries an exact companion.
2. **An axis or a segment from a `fn` is INEXACT.** The Rust joint layer reads
   an exact axis or segment off its constructor (`eval_joint_target_both`);
   a `fn` result reaches it as a geo path, so the Python evaluator lowers it
   too (`evaluator.exact_target_expr`). `telescoping_mast` is such a case.
   **The exit:** an exact `segment` value in the Rust evaluator (`eval.rs`).
3. ~~**The IDE switch is a URL flag.**~~ CLOSED by the IR 6.0 release
   (2026-10-22): the switch, the wasm export and the flag are deleted.
4. **The IDE's JavaScript reads no exact value.** It reads a joint's
   lowering (`pivot` / `axis` / `rest`, beside the exact record `x`) and
   `part.geo.$` only; geometry goes through `aitna-wasm`, which reads the 6.0
   wire itself. A JS consumer of `Mat4.m` would meet `x` (the chain) on a 6.0
   wire. **The exit:** none until a JS consumer reads a matrix; it then calls
   into `aitna-wasm`.

## A Blender re-bake moves golden files that the change does not explain (2026-10-23)

The #38 re-bake (Blender 5.2.2 LTS, 2026-10-22) moved 21 per-asset golden
files that no change in #38 explains:

- **Last-digit changes only:** `desk_fan`, `valve_bank`, `facing_probe`,
  `dish_sensor_bowl_v2`, `revolve_seat_probe` and others. Four
  `geo_review_animation` files changed with no numeric change at all.
- **Numeric changes of about 1e-4 relative or less:** the `blade_ring` volume of
  `iris_hatch`; `tank_left` of `fuel_depot` (volume, `ref_tris` 1388 → 1392,
  `genus`); `stand` of `solar_tracker`; `plate` of `bullseye_target`.

The agent restored the 21 files from HEAD and did not commit them. The
2026-10-19 re-bake on the same Blender version moved only 5 files (the entry
"The committed goldens were baked on Blender 5.2.0"). That entry also found
the `genus` of `fuel_depot` changes between two bakes of the SAME source.
Nobody has baked one tree twice and compared the other 20 files. So "bake
nondeterminism" is the likely cause for them, but it is not shown.

**The gap.** The bake is the generator of a contract. A file that changes from
bake to bake makes each regold carry changes that nobody reviewed. Each
reviewer must also decide by hand which changes the change explains. A
`ref_tris` change is a different triangulation, not a rounding difference.

**Carried:** restore each golden file that the change does not explain, and say
so in the PR. **The exit:**
1. Bake one tree twice and compare the two results. This shows which fields
   change with no change to the source.
2. Find the cause of each such field: for example, thread count in a Blender
   modifier, or an order that depends on a hash.
3. Fix the cause, or make the bake refuse a field that differs between two
   bakes. The self-hosted runner image then holds one bake that gives the same
   result each time.

## The debug `geo_review_equiv_gate` fails when the corpus review takes more than 1800 s (2026-10-23)

`grammar_freeze/geo_review_equiv.py` reviews the whole corpus in ONE call to
`aitna review`, with `timeout=1800`. When the call times out, the instrument
marks all 306 assets SKIP. The SKIP count rises from 0, so the ratchet fails.
`grammar_freeze/mesh_equiv.py` has the same 1800 s limit, at two places.

The debug review is slow because of the exact `W-ZFIGHT` kernel (the entry "The
exact `W-ZFIGHT` kernel makes a DEBUG `aitna review` 10–30x slower than
release"). On kalliope, with other jobs on the 4 cores, the debug gate took
1770 s and 1961 s and passed on 2026-10-22. It timed out on 2026-10-23. So
`cargo test -p aitna-cli` in debug fails on a loaded machine even when the
code is correct. The release gate takes about 4 minutes and passes. The doc
comment of `rust/aitna-cli/tests/geo_review_equiv_gate.rs` says "over 10 in
debug", which is now out of date.

**Carried:** run the two equivalence gates in release only, as their doc
comments say. Treat a debug timeout as no result, not as a regression.
**The exit:** one of these, in order of preference:
1. Review the assets in batches with a limit per batch, so one slow asset
   gives one SKIP and not 306.
2. Make the limit depend on the profile of the binary.
3. Make the gate test refuse to run in a debug build, with a message that names
   the release command.
Update the doc comment in each case.

---

## The pipeline ratchet has no reference baseline and no CI job (2026-10-24)

`ide/tools/pipeline-timings.mjs --gate` compares a run against the entry of
its machine in `ide/tools/pipeline-timings.baseline.json`. The file holds no
entry: the reference machine is `phobos` (ruling P1), and nobody has run
`--update-baseline` there. So the gate is not active on any machine, and it
exits 0 with `GATE INACTIVE`. The `kalliope` numbers in the live-edit plan
§2.1 are evidence only. **Exit:** record `phobos/native` and
`phobos/browser` on `phobos`, and add a job on that self-hosted runner that
runs both modes with `--gate`.

## The browser timing report skips four programs and has no split for a timeout (2026-10-24)

The browser workspace is flat (`ide/src/workspace.js`, `safeName`), so a
program that imports `lib/x` cannot be loaded there. The report marks it
`skipped`: `idle_beacon`, `mounted_bracket`, `sensor_tower`,
`spaceship_patrol`. A build that the IDE's 30 s worker timeout stops returns
no stage record, so the report has no stage split for it and takes its heavy
classes from a native report (`--classes-from`). **Exit:** a workspace with
directories, and a build that returns the record of the stages it ran when
the worker timeout stops it. (Step 2 added the cancel between stages, but a
timeout still respawns the worker, and the record of the stage that hung is
lost with it.)


## A full bake stage cannot be interrupted, so an edit waits for one (2026-10-24)

The full bake is staged: one `BuildSession::bake_step` for each material, and
the worker checks the generation between two stages (plan §2.3). An edit
during the full bake of `solar_concentrator` now waits for ONE stage, not for
the whole bake: its first frame comes 5 s after the edit (before: 20 to 25 s).
A wasm call still cannot stop, so a single stage runs to its end. The largest
stage of `solar_concentrator` is a tile bake of 2.6 s native, about 8 s in
the browser. **Exit:** the worker pool of plan step 4, where a new edit takes
a free worker and does not wait; or a split of the largest bakes (a tile bake
by rows).

## The staged full bake repeats unmemoised work (2026-10-24)

A stage runs `gltf_material` on a scratch document, and `bake_finish` runs it
again on the real one. `TexBank::baked` memoises the tile, SOLID,
metallic-roughness and normal bakes, so those run once. The decal stack
(`decal::Stack::bake`), the flow trace (`texbake::bake_flow`) and the
decode of an author image have no memo, so they run in the stage and again in
the finish. The corpus report cannot tell this cost from its noise (the bake
after the first frame: 97.7 s before, 104.3 s and 74.5 s after). **Exit:**
memoise the three by the exact bake input, as `TexBank::baked` does; plan step
3 needs the same memo for its material cache.

## The preview bake size is chosen, not measured (2026-10-24)

The progressive render bakes its preview at 256 px (`main.js`,
`PREVIEW_BAKE_PX`). The render-parity measurement found the bake size at its
noise floor, but it compared the automatic size (at most 1024) with 2048
(`tools/render_parity_REPORT.md`, finding 2). Nobody measured 256 against
the automatic size. The preview shows for the time of one full bake, and the
full bake replaces it. **Exit:** run the render-parity variant (c) with a
256 px bake, and keep or change the constant from that number.

## A refused realize runs again on each recompile (2026-10-24)

`recompileTimed` rebuilds when the viewport does not show the full-quality
mesh of the current geometry hash (`renderedGeoHash`, `renderedFinal`). That
rule keeps a cancelled build from leaving an older mesh on screen. It also
means that after the realizer REFUSES a build, each later recompile with the
same hash (a joint edit, a comment) runs the refused realize again. Before
step 2 the hash test alone skipped it. **Exit:** remember the hash of a
refused build and skip it until the hash moves.

## The wasm bundle is large, and a ratchet guards its growth (2026-10-24, ratchet built 2026-10-25)

The IDE wasm bundle is 1,241,766 B after brotli with the `wasm-release`
profile (fat LTO, one codegen unit, `opt-level` 3). The fixed 1 MiB soft
budget of the realizer-port plan (ruling Q-f) is withdrawn; see DECISIONS,
"The fixed wasm budget is replaced by a size ratchet". The bundle is still 18 %
above 1,048,576 B. The profile benchmark (live-edit plan §2.4) shows the
options: `opt-level = "s"` gives 1,083,529 B and costs about 10 to 20 % of the
compute; `"z"` gives 937,466 B and costs about 75 %. The first frame under 1 s
at p95 has priority over the download size, so the profile keeps `opt-level` 3.
The ratchet is `rust/aitna-wasm/check-wasm-size.py`. It reads
`rust/aitna-wasm/wasm-size-baseline.json`, and `build-wasm.sh` and
`npm run wasm-size` (the first step of `npm run test:regression`) call it.
**Exit:** lower the baseline with a measured `opt-level`, or with a split of the
module (the SDF mesher and the texture bake load on first use). Record each win
with `AITNA_WASM_SIZE_UPDATE=1`.
**2026-12-28:** the bundle is 1,355,486 B (+113,720 B, +9.2 %, the same
toolchain). The IDE now calls the geometry review, so the linker keeps `review.rs`,
the exact planar kernels and the convex hull, which no export reached before. The
review worker is the one consumer, so a split of the module can move all of it out
of the first load.
**Gap:** `npm test` checks the module that the last `build-wasm.sh` left in
`ide/src/wasm`. It does not rebuild the module, so a stale module gives a stale
verdict. A rebuild takes about 3 minutes.

## `W-ANIM-MATERIAL` says an export freezes the value at the default, and the IDE does not (2026-10-25)

The text of `W-ANIM-MATERIAL` (`sem.rs`, the checker twin in `checker.py`) says
"every export freezes it at the param's default". Since PR #42 the IDE export
binds the current slider values (DECISIONS, "A clip bakes under the build's
current param values"). The CLI still binds the defaults. The text is true for
the CLI and false for the IDE.

**The exit:** change the text in both checkers to say that an export freezes the
texture at the param values of the build, and update the conformance cases that
quote it. Do it as its own small change, because the text is a diagnostic
contract.

## Non-planar faces that the split rule does not cover (2026-12-28)

The shared rule (DECISIONS, "A non-planar quad splits at the first corner of its
loop") holds for the quads that `sweep` and `loft` make. These cases can still
differ between the two realizers:

- **The corner fill of a `bevel`.** The port builds its own corner patch, with
  other vertices than Blender's grid fill. A single-segment corner of four faces is
  one quad, and the two sides start its loop at different corners
  (`lib/turret::body`, one quad, 0.43 mm between the diagonals).
- **A polygon of five or more corners that is not planar.** No constructor makes
  one on purpose. `_clean_coincident` can make one when it fuses faces that meet at
  less than 0.001 rad.
- **A non-uniform scale after the construction.** Rust splits the quad when it
  builds it, and Blender splits it at the end. The fold test can change its answer
  under such a scale. We saw no corpus part that does this.

**The exit:** align the first corner of the bevel corner fill with Blender's, and
carry polygons in `realize.rs::Mesh` if a real asset hits one of the other cases.

## Shading normals: what the first version does not cover (2026-12-28)

- **The curves are not on the wire.** `Path.pts` alone cannot say "this is a curve", so
  the realizer reads the exact pieces from memory (`PartNode::curves`). A consumer that
  starts from the IR JSON (`realize_value`) shades a `sweep` along a `catmull` as a
  polyline. Exit: put the pieces on the wire in the next major IR release.
- **The remeshing ops use an angle.** `weld fillet:`, `smoothmin` and a solid `offset`
  blend by `shade::CREASE_DEG`. Exit: read the gradient of the distance field at each
  vertex, which is the exact normal there.
- **A round corner that is not a ball.** A `round` corner of equal radii and square
  edges is part of a ball, and `shade::corner_ball` finds it from the rim of the patch.
  Another corner has no closed form here, so its inner normals are the mean of its
  facets. We measured an error of up to 0.12 on a unit vector for that mean. The strips
  and the rim of the patch do not use it.
- **Vertices are not shared across a texture corner.** A textured part writes one vertex
  per triangle corner, so `NORMAL` costs 36 bytes per triangle there. Exit: index the
  textured layout.
- **Blender and Rust differ where their MESHES differ.** The two boolean and bevel
  kernels cut some corners into other triangles, so a corner of one has no twin in the
  other, or lies in another facet. Measured: a chamfer over a dome-and-cheek seam
  (`lib__turret`, 8 corners), slivers of a boolean, and the voxel remeshes. Blender's
  bevel also made crossed quads on two parts of the old `iris_hatch`, whose normal then has
  no correct side. They were there before the normals, and the GLB does not have them.
  Exit: none planned. The GLB is the reference picture.
- **`tangents` does not split a vertex whose triangles share no edge.** The MikkTSpace
  reference code does. It needs a mesh that touches itself at one point, with the same
  normal and the same UV there.

## The exact motion checks are slow in the Blender reference (2026-12-28)

`clash_advisories` and `detach_advisories` run the exact measure in pure Python.
`tower_crane` takes about 60 s at `mechanism`. `millipede_drone` takes about 100 s,
because `W-DETACH` builds the model 9 times and its legs are an SDF. `W-LEAN` adds 22 s to
`gondola_line` and less than 5 s to each of the 44 other rail files that were timed. The bake is
offline. An IDE session with a Python service pays this cost at the two motion
tiers, and the static page does not. **Exit:** let the service call the Rust review.

## `W-CLASH` reads a lower bound in motion (2026-12-28)

The rest depth is the true one, and the depth in motion is `overlap_depth`. The rule
therefore never overstates a clash, and it can miss one that is near the threshold.
Two assets showed it: Rust missed four true pairs of the first `hexapod` at the
`animation` tier (that asset is replaced, so its pin is gone), and Python misses one of
`chain_tentacle` (`grammar_freeze/clash_divergences.json`).
**Exit:** ask `rest_depth` at each pose of a pair that overlaps at rest. It costs one
search for each pose, so it needs its own measurement of the run time.

## `W-OVERLAP` trusts one parity walk (2026-12-28)

RESEARCH, "The parity walk calls a point in the air inside", has the mechanism.
`W-CLASH` confirms its witness. `W-OVERLAP` does not, in either kernel. No corpus
row is known to be wrong. **Exit:** confirm the witness in both kernels in one change.

## A faceted wheel can clash with the ground that it rolls on (2026-12-28)

A wheel of `n` facets that rests on a facet turns a vertex down into the ground by
`r · (1 − cos(π/n))`. That is over the `mechanism` tolerance, so both kernels can
report a wheel that only rolls. No corpus asset shows it. **Exit:** the exact curve
of a turned body (agent-plans/2026-08-01-resolution-invariant-denotation.md).

## The browser review realizes each part again (2026-12-28)

The review worker compiles and realizes the design a second time, because a wasm
instance does not share its memory with the build worker. A design whose realize
or `W-ZFIGHT` takes longer than 30 s (`coral_heatsink`, `scatter_dist_probe`) gets
"review not run", and the pill says so. **Exit:** the stage caches of the live-edit
plan, step 3.

## `@ center` of a TWO-section solid loft is a point of its wall (2026-12-28)

`loft(disc(0.4), disc(0.4) |> move((0, 0, 1))) @ center` is `(-0.4, 0, 0.5)` in both
kernels. Op-sem §3.4 says that `@ center` of a Solid is its centroid. Both evaluators
call each `Loft` a surface value, and read the middle of its chart. A loft through three
or more filled sections (`LoftN`) gives the centroid. **Exit:** use the same test,
`is_solid_loft`, for `Loft` in both kernels, and review the goldens that move.

## The clip of the Blender exporter has no keys at a jump (2026-12-28)

The Rust GLB export writes two keys at a jump of a channel (DECISIONS, "A jump in an exported
clip is two keys"). `aitna/bpy/export.py --anim` does not. The glTF exporter of Blender samples
whole frames at one rate, so a jump inside a clip slides across one frame. Its clip has no
closing key, so the loop point is not wrong. It has no 30° rule either.

No test, gate or service reads this clip: `ide_worker.py`, the one importer, exports with
`anim=False`. An author gets it only from a hand-run command.

**Exit:** give the scene one frame for each moment of the timeline, and write the real times
into the GLB after the export. Do it when something reads the clip, or delete `--anim`.

## The clash sweep in Blender builds a large asset again for each size (2026-12-29)

`W-CLASH` holds one model for each size that the sweep gives a param (DECISIONS, "A pose of
the clash sweep has its own meshes"). The Rust review does the `mechanism` tier of `hexapod`
in 26 s. The Blender reference takes 1222 s, and took 462 s before the sizes, on a busy
machine with 4 cores. Only a bake of the goldens runs it, and no CI job does.
The bake stops an asset that gives no record for 900 s (`_ASSET_STALL` in
`grammar_freeze/geo_review_equiv.py`), and `portal_harbor_crane` takes 1020 s. Raise the limit
with the next change of that file: each edit of it changes the input hash of every golden.

**Exit:** share the parts of two models that have the same wire, before `realize` runs and
not after the evaluation, as `anim.rs` does with its lanes.

## The EXACT boolean of Blender loses a part of a face at a tangent (2026-12-29)

A box and a disc of the same width, with their side faces in one plane, meet at a tangent:

```
ear = box((0.019, -0.013, -0.036), (0.028, 0.013, 0)) ∪ (cyl(0.013, 0.009) |> roty(90°) |> move((0.0235, 0, 0)))
```

Blender gives `ear` an area of 0.0036507 m², as the port does. Its mirror image in `x` has
0.0033707 m²: one side face stops at the box, and the half disc is gone. There is no tilt and
no cut. A union with a web and a cut after it make the error larger, and some faces fold. The
port has one area for each of these. No gate compares an area.

**Exit:** find which input of the solver differs between the two copies. `hull([box, cyl])` in
place of the union has no tangent, and no error.

## A decal in the GLB: soft edges, `flow:`, `alpha:` and `transmission:` (2026-12-29)

On a texel that a decal covers in part, the GLB mixes the metal, the roughness and the colour one by
one, and the reference mixes the two lit results. This has no exit in glTF. The picture of
`warning_placard` is a small file with a soft edge: ΔE00 is 1.08 in the mean and 7.0 at p95 in its
close view, all on that edge, so it is not in the render gate.

A host with a texture takes the atlas, but a host with a `flow:` trace does not: the trace needs its
own UV. So a pattern of such a host is absent on a face that holds a decal. No asset has this.

`aitna export glb --decals layers` has none of these limits: it gives each decal a mesh, so an edge mixes the lit results, a
host keeps its trace and its pattern, and a decal has its own `alpha:`, `transmission:` and `flow:`. The baked file loses the light of a
`flow:` trace and the `transmission:` of a decal, and the export says so for each decal (`W-FINISH-DROPPED`). The band of a trace
runs across the mark in the GLB. In Blender it reads the active UV map of the host, so the two can differ.

**Exit:** give the trace a second UV set. `alpha:` and `transmission:` of a decal need a raster each,
because the slot has one value for each.

## The Blender mesh folds a flat face when an operand has faces on one plane (2026-12-29)

The reference builds extra triangles of zero volume on some flat faces. The mesh gate sees
them only through `closed`, `euler` and `probe_dist`, because it does not compare the area.
Measured on a fork of `stewart_platform` that was a weld of two boxes with discs, united with
a web that shares their side planes, then cut by a pin hole: the area of the reference is up
to 46 % over the area of the port at a tilt, and the volume is equal to 1e-6. The Rust mesh,
and so each export, is correct. Such a fold also makes a false `W-CLASH`, because the midpoint
of its edge lies in the pin, and the winding number confirms a point on the surface.

The same fork as one hull with a slot and a hole has no fold at each tilt, so the asset uses
that form.

A second case of the same class: `outline ∖ disc |> extrude |> bevel` moves one point of the
beveled rim by about 1 mm on a 0.4 plate, near the seam that joins the hole to the outline.
The asset bevels the plate first and cuts the window after it.

**Exit:** find whether the n-gon of the EXACT solver or its triangulation (`loop_triangles`)
is bad. Without the `dissolve_limit` of `_clean_coincident` the fold stays at most tilts, so
that step is not the only cause. Compare the area in the mesh gate.

## Two smoke scripts of the IDE are in no CI workflow, and one fails (2026-12-29)

`ide/test/static-smoke.mjs` stopped at the phone layout until the drawer of 2027-01-01, so nobody
saw the checks after it.

- `ide/test/wasm-smoke.mjs`, "counts + positions within f32 cast" on five assets: the script
  compares vertex `i` of the GLB with vertex `i` of `aitna realize --json`. Since the
  shading normals (#65) the GLB writes a vertex again at a sharp edge, so the two lists have
  different lengths. The script also needs `rust/target/release/aitna`, and without it the
  error is only `ENOENT`.

**Exit:** compare the corners through the indices in `wasm-smoke.mjs`, and then run both scripts in `ide-ci.yml`. A script that nobody runs
does not hold a contract.

## `uv:chart` in the metre tile: three gaps (2026-12-29)

- **No message when the tile does not apply.** A material with a `pitch:` leaf inside a composed
  texture, or with a `gradient` that has a `pitch:`, keeps the solid reading under `uv:chart` on a
  loft, a sweep or a revolve. The pitch is correct, but a long part loses the grain, and no message
  says so. **Exit:** the common tile of a composed texture. Then a warning when a texel of an atlas is
  larger than a `pitch:`.
- **A cycle on a plain array ignores `uv:`.** `finish bank with:[a, b]` on an array that is one mesh
  makes its materials before the finishes apply, always with the box reading (`finish.rs`, the
  pre-join materials). **Exit:** give that path the `uv:` word.
- **Roughness and metallic with two tile lengths** share one glTF texture, so the GLB bakes both over
  the region (`W-TEX-SPACE`). The Blender reference keeps both in metres.

## `--texel-size` is in the Rust exporter only (2026-12-29)

`aitna export glb --texel-size LENGTH` lays out the raster by a texel length
(`atlas::Atlas::layout_texel`). `aitna/bpy/bake.py`, the Python twin of the bake, has the
same layouts and no option for a texel length. It does not measure the loss of
`rust/aitna-core/src/raster_budget.rs`: a caller gives it the sizes of the exporter (`bake.SIZES`), and without
them a raster has at most 1024 px.
Blender renders the pattern itself and needs no raster, so its picture does not change.

**Exit:** port `density_texel` to `bake.py`, and give `texture_equiv.py` a
texel length, if the Python side gets an export that a user runs.

## No corpus gate reads the speedway (2026-12-29)

`aitna/environments/speedway.aitna` is outside each corpus glob. At the default size its wire is
800 MB: Rust needs 16 s and 3.9 GB for it, and the Python reference needs 486 s. Tests such as
`fn_memo_corpus` compile each gallery file three times in a debug build, and nobody has tried that with this asset.

So nothing compares its Blender mesh, materials, clips and review tiers with the port. Its own test
measures the wheels on the road, and a second test compares the wires of a small form. The daily workflow runs both.

**Exit:** a group that repeats becomes one definition on the wire (AF-113, AF-262). Then the wire is
small, the asset moves to `aitna/gallery`, and it gets goldens as each other asset has.

## The Python reference scans the file for each call (2026-12-29)

`_local_shape` in `aitna/bpy/evaluator.py` looks through all statements of the file, to find
whether a call names a shape. The speedway has about 800 statements. In a trial script, a table of
the names for each module took the compile of its small form from 261 s to 174 s, while other work ran.

**Exit:** that table, in a commit of its own with the Python gate.

## `cargo clippy -D warnings` fails with rustc 1.100.1 (2026-12-29)

The gate in CLAUDE.md is red with rustc 1.100.1 and clippy 0.1.100. No workflow runs clippy, so nothing
in CI shows it. There are seven errors from three lints:

| lint | where |
|---|---|
| `clippy::approx_constant` (the golden ratio as a literal) | `aitna-core`: `eval.rs:6240`, `relief.rs:957`, `sem.rs:11064`, `sem.rs:11065`, `sem.rs:11089` |
| `clippy::needless_bool` | `aitna-core`: `exact_field.rs:190` |
| `unused_must_use` (`usage()` returns an `ExitCode`, and `--help` drops it on purpose) | `aitna-cli`: `main.rs:138` |

Clippy stops at the first crate that fails, so the seventh error shows only after the first six are
gone. With the three lints allowed, the whole workspace and its tests are clean.

**Exit:** `let _ = usage();`, the boolean as one expression, and for the literals either the constant
of `std` or an `allow` with a reason. `relief.rs` has fewer digits than the constant, so a change there
can move a baked picture.

## Limits of the part motions in a clip (2026-12-29, AF-303)

- **A pattern under a scale.** A `pitch:`, the wood grain and the marble have a size in metres. A build at another
  scale gives more cells of that size. In a clip the pattern stretches with the part, because the UVs are in the
  mesh. **Exit:** none for a picture in a GLB; the review can say it.
- **A step smaller than 2 %** of the whole motion of the part can slide between two keys. The search for steps and
  quick turns looks at one point between each two keys. **Exit:** the signature of `branch.rs` for each compile.
- **A motion shorter than one key** can be lost, for example a pulse of 32 ms in a loop of 1.6 s. A joint with such
  a pulse does not reach its full height either. **Exit:** more keys (`--keys-per-second`), or the same signature.
- **Two moving steps.** `rotz(w) |> scale(…)` with a moving turn and a moving size is a shear, and the part
  loses both motions. **Exit:** two nodes, one for each step of the chain.
- **Morph targets.** The tangents of a normal map stay at rest when the shape changes. The targets are chosen
  for the points, and the normals follow with what is left: up to 1.3° in the tests. The mesh of the file is the
  one at rest, so a pose with more triangles is refused. **Exit:** a target for the tangents, a measure for the
  normals, and one mesh for all poses.
- **The live view** builds the model again for a size, at 8 frames per second. **Exit:** the same targets in the
  tables of `channel_tracks`.
- **A `fn` hides a size from the checker.** `leg(w)` with an animated `w` passes, and the export decides.

## A `weld(…, fillet:)` is too full in a slot that ends narrow (2026-12-29)

The fillet is measured from a hidden surface, which `Soft::close` extracts with a step of a fifth of the
radius. Where two grown parts meet at a small angle, the slot between them is narrower than the step near
its end, and the hidden surface stops before that end. MEASURED on the four arms of `coral_heatsink`, whose
true volume is near 0.0710: 0.0716 (+0.9 %) with the present step and 0.0713 with a half of it, when the lattice is not aligned with the form. The error is
first order in the step. The asset itself has 0.0708, because a lattice plane lies nearly in each slot. A form
that is not symmetric about the frame does not have that luck (RESEARCH, "A root search ends on the surface").

A sharp rim has the same limit. The tip of a rim of 56° that lies between two lattice planes loses up to
0.8 of a step. At a sharp corner of a blended box a triangle can turn exactly 18°, the limit of the fold rule, and
the corner is then chipped by about one step.

**Exit:** refine the hidden lattice only in the cells near such a slot, or compute the line where the grown
surfaces meet and measure the distance to it. A half step everywhere costs four times the triangles.

## Two rules still have a tolerance that grows with the scene (2026-12-29)

The contact of two parts has no share of a size now (`rust/aitna-core/src/review/contact.rs`). Two rules keep 0.003 of the
diagonal of the scene, which is 9.3 m on the speedway:

- **The ground rule of `W-FLOAT`** (`ground_top`). A part that is less than 9.3 m over the lowest point
  there counts as standing. An exact ground is wrong too: in six probe sheets the samples lie side by
  side, one of them dips 0.7 to 18 mm under the others, and 24 parts then float.
- **`W-DETACH`** (`contact_tolerance`), which asks for the parts that come apart in a geometry channel.
  On a large scene it can miss one.

**Exit:** a word for the ground (AF-273), and the contact of `rust/aitna-core/src/review/contact.rs` for `W-DETACH`. Each
needs its own measurement.

## The mean of a pattern under a `smoothstep` depends on the pitch (2026-12-29)

A pattern that a pixel cannot resolve fades to its mean. `patterns.rs::mean_of` takes the mean of a `smoothstep` or a
`clamp` from 256 points in a box of 64 cells of the SLOWEST leaf. The box is in metres. So when one pitch of
a tree with several pitches changes, the points move against the pattern, and the mean moves by noise. For
`livery_scale` of `night_runner` it was 0.186 at one value and 0.208 at another, with one distribution of
values.

The picture is right to the noise of the sample. But no program can follow the noise, so `livery_scale` is not an
instant slider, and it waits for its build.

**Exit:** sample in cells: give each `pitch:` leaf the pitch 1, and give two leaves with two pitches two
different places. The mean is then a property of the kernels alone. This was built and measured on 2026-12-29, and
`livery_scale` became instant. It changes the constants of the shaders, and with them the fixture
`ide/test/shader/kernels.json`, so it needs a ruling. It waits for one.

### The labels of the history read the program line by line (2026-12-29)

`ide/src/history/changes.js` finds the statements with a regular expression, so a label can be
vague ("changed body") or name a helper shape without its shape. The label is only text, and
the comparison shows the exact lines. Exit: the core answers a list of changed statements.


## About 80 goldens hold more digits than a bake writes now (2026-12-29)

The code that writes the review and mesh goldens rounds its numbers, and the files were baked before that. A
bake of 2026-12-29 changed `0.05000000177` to `0.05` in models that nobody changed. The gates compare with a
tolerance, so both forms pass. The files stay as they are. **Exit:** the next full bake shows them all in its
diff. Commit them alone, after a check that each number is equal within 1e-6.

## The Python `W-ZFIGHT` kernel is slow on two large faces that touch (2026-12-30)

`aitna/coplanar.py` and `exact2d.rs` cut the shared plane at each corner of both faces. Python reads
each remaining triangle at each cut, in exact fractions. The two kernels give the same probes and the
same area: `coplanar_cases.json` has 62 random pairs at the tie, and 8,900 more agreed.

The Rust kernel no longer has that cost. It reads only the triangles that reach a cut, and a float with
a proven bound decides each question that the bound cannot turn. A walnut top with an inlaid border of 14
ornaments has 40,000 triangles in one plane. Its review had no end in 10 minutes, and it takes 15 s now.

**Exit for Python:** the same sweep and the same filter (`Sweep`, `End::cmp`). The time of the Blender
review on such a part is not measured. The corpus has no such part.

**Exit for the 15 s:** most of it is the exact area of 204,000 pieces. A sum in fixed point with a bound,
as `sum_to_f64` has, can also make the terms.

## An expression and its scope are two values in the Rust kernel (2026-12-30, AF-320)

A name stands for an expression IN A SCOPE. The Rust kernel hands the two out apart, as
`(expr, Scope)` from `Env::follow`, or as the expression alone from `Env::def_expr` and
`Env::bound_def_expr`. A reader that drops the scope, or enters it for one expression too
many, gets a value from another scope with no message. AF-320 was four such readers.

**Exit.** One type `Written { expr, scope }` with private fields. `follow` and the two `def`
functions return it, and only `Env::eval_written(&w)` and `w.sub(child)` read it. An
evaluation in the wrong scope then does not compile. The change touches about 40 call sites in
`eval.rs` and `compile.rs`, so it is a PR of its own.

**Checked for AF-320,** with a program that gives one name another value in each scope:
`lookup`, `resolve_def`, `resolve_param`, the layouts of a combinator (its head, its pipes,
its elements), the frames of `place`, the arguments of an instance, `colours:`, and the curve
after `ease:`, of the file and of a module.

**Read, and not tested so:** the other callers of `Env::follow` in `eval.rs` and `compile.rs`.
Each one evaluates in the scope that it got, or reads the KIND of the expression alone.

**Checked after it (2026-12-30),** with 37 programs that give one name to the file and to the
shape, against the same programs with two names: `check`, `module-info`, `compile` (its
parameters and drivers are in it), `anim`, `materials`, and `review` in its three tiers. All are
equal, so the static walks (`relations.rs`, `texdecode.rs`, `dof_reach.rs`, `level.rs`,
`fn_memo.rs`, `sem.rs`) show no fault. The same programs with each edit of `rewrite.rs` gave
AF-321.

**Not checked:** the static walks, which hold no `Env`: `letmap` and `defmap` in
`relations.rs`, the names of a finish in `compile.rs`, `texdecode.rs`, `dof_reach.rs`,
`level.rs`, `fn_memo.rs`, and the checker (`sem.rs`). A fault there gives a wrong message, or
a clip or an edge that is absent.

## One case of `ide_envelope_equiv` takes minutes in the Python service (2026-12-30)

`tracks_envelope_matches_the_service` asks `grammar_freeze/ide_envelope_ref.py --tracks` for three assets.
`gripper` and `hinge_walker` take 1 s. `octopod_strider` takes more than 100 s, and it did so on `main` of
2026-12-29. The Rust half is fast.

**Exit:** profile the tracks of that asset in the service, or take a smaller asset with the same joints.

## Marks, decals and the pieces of a `break` have one detail at each `--geometry-detail` (2026-12-31)

`aitna export glb --geometry-detail low` or `high` gives the curves of a part other points. Three things keep the fixed counts:

- a mark of `emboss` or `engrave`, and a decal: the compile makes their points (`relief.rs`, `eval.rs`, 48 on a circle), and the IR
  holds them as a mesh. The export gets no curve to sample;
- the second file with the pieces of a `break` (`pieces.rs` realizes at `standard`).

**Exit:** the IR holds the outline of a mark and its host, and the realizer makes the mesh. That is a change of the wire. For the
pieces, `pieces.rs` takes the detail of each part from `review::export::ExportDetail`.

## Blender's `--quality` is a factor, and the export's `--geometry-detail` is an error (2026-12-31)

`low` and `high` have the same names in `render.py` and in `aitna export glb`. In Blender they multiply each fixed count by 0.5 and 2
(`realize.py::PROFILES`). The export reads the radius of each curve (`detail.rs`). So the two kernels agree at `standard` only,
and the mesh gate runs there.

**Exit:** `realize.py` takes `detail.rs`'s functions, and the gate gets one run for each detail.

## The Python reference does not search for a clash (2027-01-01)

`clash/seek.rs` moves the joints of a pair to where its two parts come nearer. `render.py` reads the samples only, and the review gates run the
port with `--clash-samples=…,0`, so they compare the same poses. Each pose that the search finds takes the test that the gates compare
(`clash.rs::measure`). `tests/clash_search.rs` holds two laws on random machines and on real programs: an independent boolean of the two parts
has a volume at the pose of each new clash, and the search loses no pair. A review in Blender can still miss a clash that `aitna review` reports.

**Exit:** the distance of two meshes in `render.py`, and the same order of the steps.

## The search for a clash holds a param that builds the parts again

`seek` keeps such a param at rest, because each value is a new mesh. The 64 samples move it, over 16 values. A program with more drivers than
`tape::MAX_PARAMS`, or with a DOF that the tape cannot follow, has no search. **Exit:** a search at each of the 16 models.

## The grain on a LARGE wall of a cut after a `bend` is straight (2026-12-31)

`(board |> bend(along: bow)) ∖ notch` has the right form. Each flat face of its walls takes ONE texture map of the bent
board (AF-487), and a bent board has one map for each triangle. So the face reads the grain of one place. The error across
the grain is 4 mm on a notch of 60 mm at a radius of 200 mm, and 386 mm on a bow with its top planed off: the lines run
across the wood there. A cut BEFORE the bend is right at each size.

**Exit:** step 2 of `agent-plans/2026-12-31-grain-that-follows-a-bend.md` §15: an entry of `Mesh::tex_maps` is a list of steps,
and the walls are cut along the steps of the path.

## A relief over a corner of a body has cells that do not end at the corner (2026-12-30, changed 2027-01-01)

The normal of the sides is exact now, and the floor of a relief goes round a corner in a mitre. The cells of the relief still have no line along
the corner. This has two effects.

- **A raised plate has a small chamfer at a sharp corner**, because one cell spans it. The chamfer is smaller than one cell.
- **1 of 1000 random programs with a mark on `tubular on` a body stops** with "boolean operand b self-intersects". They have steep corners and a mark
  that is large in relation to its side. The export stops, so nothing is wrong in silence.

**Exit:** the lines that divide the cells of a relief include the corners of the body.

## A shallow engraving on a ball does not open on each facet (2026-12-30)

`sphere(r)` has flat facets, and the middle of a facet lies up to 0.96 % of `r` below the ball. An `engrave` measures its depth
from the ball. With a `depth` less than that, the floor is above the middle of a facet, so the mark has gaps there. On
`sphere(0.2)` the limit is 1.9 mm. A wall of a cylinder has the same limit at 0.21 % of `r`. A raised mark has no such limit.

**Exit:** a finer mesh of the host below a mark.
