# Grammar-freeze analysis harness

Logical-line-rule (GRAMMAR_SPEC.md §1.6, formerly "rule A") corpus simulator,
recovered from red-team round 2 (2026-07-13). `harness.py` tokenizes every
corpus .aitna file and models the bracket-kind stack + statement units against
the current parser. Baseline result recorded in GRAMMAR_SPEC_REDTEAM.md
round 2 ("Empirics"): residue = 16 benign closure-internal joins + 55
juxtaposed-args splits (re-serialized by the §7 codemod) + 0 gap sites.

Every module here imports `aitna`, so run them from the REPO ROOT with the root
on the path:

    PYTHONPATH=. python3 grammar_freeze/oracle.py

## PEG formalization spike (r6, 2026-07-13)

`peg_spike.py` — a zero-dependency packrat PEG over the `@`-coordinate / `..`-range
corner (GRAMMAR_SPEC §3.6, the B1/F5 case), spiked to test whether a mechanically
**generatable** grammar can carry the spec's disambiguation instead of prose. It can:
PEG's greedy `?`/`*` + ordered choice reproduce the coordinate-greediness law with
zero extra machinery (`a @ 1..2` = `a @ (1..2)`, `a @ b*c` = `a @ (b*c)`, `(a@b)*c`
needs parens), and the subtle bare-`1..2..3`-rejects / `a@1..2..3`-parses distinction
falls out for free (PEG never re-segments to fit). The B1 residual-`..` disposition
is shown both ways: **permissive** (parse `(a@(1..2))..3`, then a one-line tree
predicate `b1_nonsense()` rejects it in the shared checker) vs **error-forcing**
(`p_range_strict` — the *same* predicate relocated into the parser, which stops the
grammar being a clean CFG). Conclusion feeding the Category-C decision: formalize as a
permissive PEG + push semantic rejection into the shared checker.

    python3 peg_spike.py

`token_peg_spike.py` — the next ring: the **three-layer architecture the spec assumes**
(§6 item 1, "stateful lexer -> clean token stream -> parser"), in the shape that ports to
the Rust `peg` crate (a PEG over `&[Token]`). Targeting `peg` for now (token-based,
matches the lexer/parser split; pest is scannerless and would fight it).

  1. `lex_raw` — scannerless lexer; every token carries a `glued` bit (the adjacency flag
     the spec calls `Tok.ws` / tree-sitter's `token.immediate`).
  2. `resolve_logical_lines` — the STATEFUL layer: inserts significant NEWLINE tokens per
     the logical-line rule (§1.6) — bracket-depth suppression (cond 1), trailing-operator (cond 2) /
     leading-continuation (cond 3), blank-line termination. After it the parser is stateless.
  3. `p_program` — a pure token-PEG covering: the @/range greed corner; parenthesized calls
     with GLUED `(` (juxtaposition gone — `cyl(0.3,0.2)` is a call, `cyl (0.3,0.2)` is a
     loud reject); `empty(Solid)` (F12 fix — `f(empty, Solid)` = 2 args vs
     `f(empty(Solid))` = 1); and the animate corner (blind-greedy `over 0..1 - 2..3`
     rejects on the residual `..`; `rate: base - trim` rejects — parenthesize).

  The logical-line-rule layer is exercised on multi-statement programs (newline suppressed inside
  `()`, trailing `+` and leading `|>` continue, blank line breaks continuation into a loud
  dangling-operator error). Everything a stateless PEG can't do lives in layer 2, so the
  Rust port is: reuse this lexer's token stream, transcribe layer 3 into a `peg` grammar.

    python3 token_peg_spike.py

## The codemod->PEG oracle (2026-07-13)

Grown from the spike into a real corpus-coverage oracle for the frozen grammar
(GRAMMAR_SPEC.md r6). Three modules, run from the repo root:

- **`grammar_peg.py`** — the frozen grammar as a full token-PEG (the spike's
  three layers grown to cover §§2-3: all statements — shape/part/let/fn/param/
  where/animate/joint/attach/finish/relief/emit/import — the full expression
  ladder, calls with named args + clauses, closures/blocks, choice sets,
  subscripts, `empty(Solid)`, B1 permissive `..`). Ports to Rust `peg`
  mechanically. `python3 grammar_peg.py <file.aitna>` parses one post-freeze
  file.
- **`emit_postfreeze.py`** — the migration codemod's RE-EMIT half: the shipping
  pre-freeze `aitna.parser` already destructures juxtaposed calls into
  `Call(head, pos, named, …)`, so a precedence-aware AST printer emits
  post-freeze source (`cyl 0.05 0.2` -> `cyl(0.05, 0.2)`, named args inside
  parens, clauses bare after, `∂`/`empty(Solid)`) essentially for free.
  `emit_program`/`emit`/`emit_stmt` drop comments and are byte-stable (the
  oracles depend on that); `emit_program_with_comments(stmts, src)` is the
  SOURCE-FAITHFUL entry point — it re-scans the source for `--` comments,
  converts them to the frozen `#`, and weaves them back by line (header/leading
  above their statement, trailing after it, dangling before a `}`). Comments live
  in exactly three statement sequences (program / shape body / block body;
  measured: 0 inside expression-level constructs), so a module-global weaver
  active only for that entry point threads them through and leaves the default
  path untouched. `python3 -m grammar_freeze.emit_postfreeze <file>`
  prints the comment-preserving migration (`--no-comments` for the bare form).
- **`oracle.py`** — for every corpus `.aitna`: pre-parse -> re-emit -> the
  token-PEG MUST accept; plus a NEGATIVES list the grammar must reject (spaced
  call paren, chained compare, blind-greedy leftover `..`, `rate:` spaced
  reparse, `empty Solid`, juxtaposition, `= `-default DOF, …).

      python3 -m grammar_freeze.oracle        # coverage + negatives
      python3 -m grammar_freeze.oracle -v      # + a re-emit sample

  **Current result: 212/212 parseable corpus files accept, 8/8 negatives
  reject** (`designs/robot_penny.aitna` is the pre-freeze `spin of tire`
  exclusion — doesn't parse pre-freeze either). This validates that the frozen
  r6 grammar covers every construct the real corpus uses.

- **`structural_equiv.py`** — the blind-spot guard. The coverage oracle proves
  the grammar ACCEPTS the corpus, but the re-emitter and PEG are both authored
  to the same spec and could share a wrong assumption. This uses the pre-freeze
  AST as an INDEPENDENT third party: for every expression node E in the corpus,
  `emit(E)` -> `grammar_peg.parse_expr` -> assert `canon(E) == canon(peg)`.
  `canon` normalizes both to a common S-expr (word-ops -> symbols, `Range` ==
  `..`-Bin, ratio nums -> floats, the call/clause postfix spine -> a flat CALL
  record, zero-local block == its result) so only genuine STRUCTURAL
  disagreement (a precedence/associativity/greed mismatch the two might jointly
  hold) surfaces. The `canon` itself lives in **`ast_canon.py`** (shared with
  `stmt_equiv`, the `fuzz_equiv` keeper, and `canon_completeness`); this file is
  only the expression-corpus walk around it. As a GATE it is subsumed by
  `same_source_equiv --strict` (lossless three-way, strictly stronger) and loses
  its `__main__` at the S4 flip — the canon was extracted first so that stays a
  leaf deletion (TECH_DEBT, "S3 BLOCKER … canon-extraction refactor").

      python3 -m grammar_freeze.structural_equiv
      python3 -m grammar_freeze.structural_equiv -v   # mismatches in full

  **Current result: 30592 expressions, 0 mismatch, 0 error** — the frozen
  grammar parses every corpus expression into the SAME structure the
  independent AST has. Building this caught a real emitter bug: a zero-arg
  INVOCATION (`Call(head='blade')`, no args/clauses) must re-emit as `blade()`,
  not bare `blade` (which is a Name *reference*) — the `()` keeps the call/
  reference distinction the frozen grammar draws.

- **`stmt_equiv.py`** — the STATEMENT-level lift of the equivalence guard. The
  expression oracle proves every expression re-emits into the same structure;
  this proves every STATEMENT does. It compares the WHOLE program tree
  (`pre_parse -> emit_program -> grammar_peg.parse`, then `canon_ast_stmt` vs
  `canon_peg_stmt` per top-level statement, recursing into shape bodies). Catches
  clause-binding / greed bugs that live at statement scope (which expression a
  `with:` / `to:` / `by:` / `on` / `over` lands in). To make this possible the
  frozen PEG's statement rules were enriched to RETAIN their payloads (import
  path/alias, param domain+default, choice-set items, animate domain/mode/
  period/rate/ease, finish material+uv, relief depth+material, attach to/by/at/
  roll/flip, joint of/on/to/by/reversed + the DOF `-> n = expr` derived vs
  `-> n: k in d rest: v` param form) — accept/reject behaviour is unchanged,
  only the returned tree is richer.

      python3 -m grammar_freeze.stmt_equiv
      python3 -m grammar_freeze.stmt_equiv -v   # first-divergence path per site

  **Current result: 463 statements, 0 mismatch, 0 error.** Building it surfaced
  one normalization: a paramless braced value (`fn f(x) = { … }`, a joint body)
  is a bare `Block` in the pre-freeze AST but a paramless `Closure` in the frozen
  grammar — semantically the same thing, so `canon` now collapses a paramless
  closure to its block body (symmetric, both oracles stay green).

- **`fuzz_equiv.py`** — the randomized agreement fuzzer. The corpus oracles cover
  the 212 real files; this generates RANDOM structurally-valid ASTs (the AST is
  the independent ground truth — no parser produced it), emits each to
  post-freeze source, parses with the frozen grammar, and asserts per-statement
  canon equality. Any disagreement is a real emitter or grammar bug on a
  construct/precedence-nesting the corpus never contained. Seeded, so every
  failure prints a replayable seed. Carries a `_regressions()` list of
  hand-built ASTs pinning bugs it already found (RNG-independent).

      python3 -m grammar_freeze.fuzz_equiv            # 5000 iters
      python3 -m grammar_freeze.fuzz_equiv 20000
      python3 -m grammar_freeze.fuzz_equiv --seed 24530   # replay one seed, verbose

  **Current result: 20000 programs, 0 disagreement.** Building it caught a real
  emitter bug the corpus never exercised: the `@`-coordinate ladder greedily
  absorbs a trailing `+ - * / ..` into the coordinate (`a @ b + c` = `a @ (b+c)`,
  §3.6), so an AST `(a @ 0) .. c` was emitting as the ambiguous `a @ 0..c` and
  re-parsing as `a @ (0..c)`. Fix (emit_postfreeze.py `_ends_open_at` /
  `_emit_coord_left`): parenthesize an operand whose RIGHT SPINE ends in an open
  @-coord when it sits left of a coord-absorbing operator. The corpus oracles
  stayed green through the fix — precisely why a fuzzer was needed.

- **`canon_completeness.py`** — the geometry-completeness audit for `canon`. The
  equivalence oracles only guarantee as much as `canon` is COMPLETE: a field it
  silently drops could be mangled by the emitter and the oracle would stay green
  (a false all-clear). This makes that assumption enforced. (1) An INVENTORY test:
  every AST field carries an explicit disposition — `canon` (reflected in canon)
  or `eval-ignored` (dropped, but the geometry evaluator provably never reads it,
  with the evaluator.py site cited). Grow the AST and the test fails until the new
  field is classified. (2) A SENSITIVITY test: perturb each classified field and
  assert canon moves iff it is `canon`. Building this caught a real hole —
  `ParamStmt.kind` and `JointStmt.dof_kind` are geometry-affecting (they drive the
  evaluator's DOF unit/cyclicity decision: hinge `ratio`→radians, slide
  `fraction`→distance, cyclic wrap) yet `canon` and the frozen PEG's payload both
  dropped them. Fixed: `grammar_peg` now retains the param/DOF kind (`_binding_ann`
  returns the sort), and both canons compare it. `emit` already preserved the kind,
  so the fix stayed green — the oracle simply couldn't *prove* it before.

      python3 -m grammar_freeze.canon_completeness

  **Current result: 89 AST fields classified (85 canon, 4 eval-ignored), 8/8
  sensitivity cases pass.**

- **`comment_preserve.py`** — the source-faithful-migration oracle for
  `emit_program_with_comments`. Per corpus file, three guarantees: (1) ACCEPT —
  the frozen grammar parses the commented output; (2) TREE-IDENTICAL — the
  commented output parses to the EXACT same statement tree as the comment-free
  `emit_program` (comments must be inert, so the structural/stmt equivalence
  already proven carries over); (3) NO LOSS — the multiset of `#` comments in the
  output equals the multiset of `--` comments scanned from the source (every
  comment converted, none dropped or duplicated).

      python3 -m grammar_freeze.comment_preserve

  **Current result: 212/212 files, 3346 comments preserved (tree-identical, zero
  loss).** Building it caught the smear bug: a multi-line statement the emitter
  reflows to one line (e.g. a per-vertex-commented `polyline [...]`) has several
  trailing comments on its continuation lines; taking only one per statement
  smeared them onto later statements and starved the standalone comments behind
  them (dropped). Fixed by having each statement claim EVERY comment on its own
  line span (`within`); a reflowed statement's interior comments follow it as a
  block (preserved, if relocated to just after the statement — the honest outcome
  when the line they annotated no longer exists).

- **`clause_binding.py`** — a CLAUSE keyword binds as a clause, never as a call
  argument. `rest:` is the DOF-default clause (§3.4), so a call whose named-arg
  map holds `rest` is a mis-parse by construction. Checked in the pre-freeze AST,
  in the frozen grammar's parse of the post-freeze re-emit, and against pinned
  source→binding probes run through BOTH reference parsers plus the emitter.

      python3 -m grammar_freeze.clause_binding
      python3 -m grammar_freeze.clause_binding -v

  **Current result: 248/248 files, 4/4 probes.** It exists because `stmt_equiv`
  is STRUCTURALLY BLIND to this class: that oracle round-trips
  `pre_parse → emit → grammar_peg.parse`, and when the FIRST parse mis-binds,
  the emitter re-emits the mis-bound tree and the PEG re-parses it identically —
  the round trip closes green on the wrong tree. Re-parsing your own output
  cannot catch a mis-parse of the input; only an invariant anchored to what the
  SOURCE spells can. The bug it pins: `0..tau rest: 0` juxtaposed into
  `0..tau(rest: 0)` in `aitna/parser.py` (no `rest:` stop in `_gather_args`),
  which `gen_conformance --update` would have committed to the corpus as a
  silent semantic change.

The oracle's **BOUNDARY** section (oracle.py) locks the permissive-parse
contract: tier-2 strings that must PARSE (grammar accepts) yet be REJECTED by the
checker — `finish` with no `with:` (E-FINISH-NOWITH), `emboss`/`engrave` with no
`depth:` (E-RELIEF-NODEPTH), B1 bare `1..2..3` range chain (E-RANGE-CHAIN), and
F17 reserved cond-3-word bind (E-BIND). All four are now full asserts (grammar
accepts + exact checker code); the two once-PENDING semantic rejects
(E-RANGE-CHAIN, F17 E-BIND) are wired into the reference checker.

- **`gen_conformance.py`** — freezes the reference verdict as committed Rust
  fixtures. Per corpus file: pre-parse -> `emit_program_with_comments` ->
  `grammar_peg` accept/reject, written (with the oracle's negatives + boundary
  cases) to `rust/aitna-core/tests/corpus/` + a `MANIFEST`. The Rust parser's
  `tests/conformance.rs` asserts identical accept/reject, so the port is pinned
  to this reference without needing Python at test time.

      PYTHONPATH=. python3 grammar_freeze/gen_conformance.py

  Regenerate whenever the corpus or the reference grammar changes. **A DRY RUN
  by default** — a plain invocation writes nothing and is the quickest way to see
  corpus drift. Its buckets deliberately OVERLAP (a twin appears in every list it
  qualifies for) and each is complete on its own: unregistered twins, text drift,
  new fixtures, orphans, and an itemised MANIFEST diff (rows added / removed /
  verdict flipped). They did not always: "unregistered" used to be computed only
  in the branch that preserves a NON-regenerable post-freeze twin, so the ten
  twins with a readable pre-freeze source — the C1/C3/C5/C6 layer probes
  (`anchor_probe`, `joint_probe`, `travel_probe`, …) — were reported, if at all,
  as mere formatting drift. That under-reported the unregistered count as 28 when
  it is 38, and hid exactly the probes that matter.

- **`gen_check.py`** — freezes the reference CHECKER's verdict on the four
  CHECKER-layer codes (`classify.py`) as fixtures for the Rust checker's first
  slice. Two contracts: (a) a GUARD that every corpus asset is checker-CLEAN on
  those four codes (they are valid, buildable assets), verified against
  `check_text`; (b) the oracle's BOUNDARY positives written to
  `rust/aitna-core/tests/check_cases/` + a `MANIFEST` of `<slug> <CODE>`, the
  CODE recorded from `check_text` (cross-checked against the oracle). The Rust
  `tests/check_parity.rs` asserts `checker::check` agrees — clean over the corpus
  ACCEPT fixtures, exact code over each boundary case.

      PYTHONPATH=. python3 grammar_freeze/gen_check.py

  Regenerate whenever the corpus or the reference checker changes.

- **`gen_sem.py`** — freezes the reference CHECKER's E-NAME verdict as fixtures
  for the Rust SEMANTIC checker (`sem.rs`). Same two-contract shape as
  `gen_check.py`: (a) a GUARD that every corpus asset is E-NAME-CLEAN (valid
  assets resolve every name); (b) BOUNDARY E-NAME positives written to
  `rust/aitna-core/tests/sem_cases/` + a `MANIFEST`, each verified via
  `check_text`. The Rust `tests/sem_parity.rs` asserts `sem::check` agrees —
  clean over the frozen corpus ACCEPT fixtures, E-NAME over each boundary case.
  (The corpus-clean guard runs over each side's own corpus; the pre/post-freeze
  parser split means the file sets differ, but both satisfy the invariant.)

      PYTHONPATH=. python3 grammar_freeze/gen_sem.py

  Regenerate whenever the corpus or the reference checker changes.

The Rust transcription of `grammar_peg.py` layer 3 now lives in
`rust/aitna-core/` (lexer + `peg` grammar), conformance-tested against this
harness (see `gen_conformance.py` above). The CHECKER is in two layers:
`rust/aitna-core/src/checker.rs` owns the four AST-shape CHECKER-layer rules — a
faithful transcription of `_walk_range_chains` / `_reserved_bind` /
`check_finish` / `check_relief`, pinned by `gen_check.py`. The SEMANTIC layer,
`rust/aitna-core/src/sem.rs`, is built on the `types.rs` sort/facet foundation:
a symbol table + sort-inference `infer` engine (a port of the reference's
`run` / `check_shape` / `check_member` / `infer` machinery) whose first row is
E-NAME (name resolution), pinned by `gen_sem.py`. The remaining SEMANTIC rows of
`classify.py` (coplanarity, dof-units, dimension-by-sort) extend the same
engine — a later slice.

## The Python post-freeze migration (2026-07-16)

The pre-freeze front-end (`aitna.parser` / `aitna.lexer`) stays live and
untouched — the main suite + all the oracles above keep running on it. The
route-A hand-migration of that RD parser to the frozen grammar lives in the
sibling modules `aitna.parser_postfreeze` / `aitna.lexer_postfreeze`, driven +
gated by two new modules here, and sealed by a third. At the atomic cutover the
`*_postfreeze` modules become `aitna.parser` / `aitna.lexer`, the corpus is
migrated in place, and the pre-freeze parser is kept as `aitna.parser_prefreeze`
for the vertex oracle.

- **`apply_codemod.py`** — materializes the codemod (`emit_program_with_comments`)
  for every corpus file into a parallel `corpus_postfreeze/` tree (gitignored;
  regenerate any time), then re-reads each from disk and re-verifies it
  (grammar accepts + tree-identical to the source AST). This is the post-freeze
  corpus the migrated front-end consumes.

      PYTHONPATH=. python3 grammar_freeze/apply_codemod.py         # write + verify
      PYTHONPATH=. python3 grammar_freeze/apply_codemod.py --check # verify only

  **Result (2026-07-23): 262/262 files migrated faithfully**, out of 285 corpus
  files. The other 23 are post-freeze-AUTHORED probes under
  `aitna/eval/programs/` (22 still `#`-commented, plus `sample_probe.aitna`):
  the codemod's INPUT is the pre-freeze AST, so a post-freeze-authored source is
  not migratable and gets no counterpart, deliberately. The blocking construct
  is `f(args) on X` / `f(args) of { … }` / `sweep(p) along rail` — a
  parenthesized call followed by a clause, which the pre-freeze RD parser has no
  rule for (it wants juxtaposition). The comment marker is only the symptom; the
  five sources whose ONLY fault was `#` were converted 2026-07-23
  (`tex_channels/flow/grain/image/patterns_probe`), moving the count 28 → 23.
  `apply_codemod.out_of_scope()`
  is the single source of truth for that rule — the consuming gates ask it rather
  than treating an absent file as a stale tree.

  **The tree is gitignored, so it does not exist in a fresh clone or a new
  worktree.** Run this before the front-end gates that still read it
  (`structural_equiv`, `stmt_equiv`, `comment_preserve`), and re-run it after any
  change to the pre-freeze parser or the emitter; a snapshot left to rot reports
  drift that traces to the snapshot, not the codemod.

- **`migrate_check.py`** — RETIRED 2026-07-24 (S3). It was the AST-level
  construction gate — `parse_old(original)` (pre-freeze `aitna.parser`) vs
  `parse_new(corpus_postfreeze/…)` (`aitna.parser_postfreeze`), canon-equal per
  top-level statement, the migration worklist (last: 262/262, EXIT 0). Its job was
  proving the twins we generated match the pre-freeze sources — a one-time
  construction proof, now spent: the twins are committed and guarded ongoing by
  `ir_equiv` (twin↔Rust, byte-exact) + `test_ir_wire_postfreeze` (each twin compiles
  byte-exact to its golden). No code imported it; no CI wiring.

- **`vertex_oracle.py`** — RETIRED 2026-07-24. It cross-checked
  `compile_ir(parse_old(original))` vs `compile_ir(parse_new(migrated))` (pre-freeze
  IR vs post-freeze-twin IR). At retirement its coverage was subsumed by
  `parser_swap_ir_equiv` (wire-level pre↔post) + `ir_equiv` (twin↔Rust); with
  `parser_swap` now also retired (below), the pre↔post half is spent construction
  scaffolding and the live half is `ir_equiv` (351/351) + `test_ir_wire_postfreeze`.

- **`parser_swap_ir_equiv.py`** — RETIRED 2026-07-24 (S3). It was the stage-1
  proof that the `parse_any` shim renders BOTH dialects identically: for every
  corpus shape, pre-freeze source and post-freeze twin compile to identical wire IR
  (322/322, provenance-only diffs), plus a compile smoke-check of the 23 post-freeze-
  native probes. The pre↔post IR identity was construction scaffolding — spent now
  that the twins are committed and authoritative. The 23-probe compile check is
  subsumed byte-exact (stronger) by `test_ir_wire_postfreeze` — all 23 carry a
  postfreeze golden. Ongoing guards: `ir_equiv` (twin↔Rust) + `test_ir_wire_postfreeze`
  (twin↔golden) + `same_source_equiv` (RD/PEG/Rust on one source). No code imported
  it; no CI/Rust wiring. NOTE: the `is_prov`/`_canon_spans` provenance helpers stay
  in `ir_equiv.py` — an earlier note expected to remove them here, but `ir_equiv`
  still uses them internally (its own PROV-ONLY partition), so they are live code,
  not parser_swap scaffolding.

- **`import_check.py`** — RETIRED 2026-07-24 (S3). It was the py-vs-py IMPORT
  construction gate: `modules.load` resolves + recursively parses each corpus
  file's whole import graph through BOTH front-ends, asserted identical (same
  exported symbols, same recursively-resolved imports; last 257/257, EXIT 0). The
  pre↔post graph-identity was construction scaffolding — proving the post-freeze
  front-end resolves imports the same as pre-freeze. That is spent now that
  post-freeze is authoritative, and **`import_equiv`** subsumes the live coverage:
  it exercises the SAME import-resolution machinery over a superset of the corpus
  (288 files, 13 import-edge files vs 5) and asserts the ongoing contract — the
  Python post-freeze import SURFACE matches the Rust port's `module-info`. No code
  imported it; no CI/Rust wiring.

- **`negatives_check.py`** — the REJECTION gate (the acceptance side is the
  the retired construction gates `migrate_check` / `parser_swap_ir_equiv`; the
  ongoing acceptance guard is the twins' own golden gates + `ir_equiv`). The frozen
  grammar KILLS a family of pre-freeze spellings;
  this asserts `aitna.parser_postfreeze` PARSE-rejects each. Reuses `oracle.py`'s
  own NEGATIVES + BOUNDARY lists so the references can't drift. NEGATIVES must be
  rejected; BOUNDARY strings must PARSE (the shared checker rejects them) and are
  reported separately.

      PYTHONPATH=. python3 grammar_freeze/negatives_check.py

  **Result: 8/8 pre-freeze spellings rejected** (juxtaposition `cyl 0.3 0.2`,
  spaced-call-paren `cyl (…)`, chained compare `a < b < c`, `empty Solid`, `=`
  DOF default, the two animate greedy-`..` cases, and cross-line absorption).
  The migrating parser adds, on top of the acceptance work (proven during the
  migration by the now-retired `parser_swap_ir_equiv`, frozen in the committed twins):
  parenthesised-only calls (juxtaposition retired → a bare NUM/SORT or spaced
  `(`/`[` after an operand is a loud error), non-associative comparison,
  `empty(Solid)`, significant NEWLINE (the logical-line rule — a statement ends
  at its line unless a bracket/trailing-op/leading-continuation carries it), and
  a whitespace-insensitive `√` prefix + NFC / ASCII-only-SORT identifiers.
  BOUNDARY is 4/4: after reconciliation `finish`-no-`with:` / `emboss`-no-`depth:`
  parse permissively and the shared checker rejects them (E-FINISH-NOWITH /
  E-RELIEF-NODEPTH) — see `align_audit` below.

- **`diag_surface.py`** — the FULL-SURFACE DIAGNOSTIC PARITY audit. The frozen
  `*_EXPECT` manifests each gate one tier, and each has historically been narrower
  than the tier it names, so a code outside every gate is invisible in BOTH
  directions (Rust can under- or over-emit it and every suite stays green). This
  compares the whole diagnostic multiset — every E-/W-/I-/S-/N- code, counted,
  unfiltered — between the reference `check_text` over `aitna/**/*.aitna` and
  `aitna check --json` over each asset's registered post-freeze twin. It rebuilds
  an un-slugged temp tree first, so `import "lib/…"` resolves the way it does for
  the reference (the twins are flat in `tests/corpus`). Exits non-zero on any
  divergence.

      PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna \
          python3 grammar_freeze/diag_surface.py

  `AITNA_RUST_BIN` defaults to the DEBUG binary — set it, or audit a stale build.
  **Result 2026-07-23: 238 assets compared, 0 divergent** (38 skipped for want of
  a MANIFEST row — DEFERRED.md, "Registering the … unregistered corpus twins").
  This is what found `I-LABEL-NAME`: `sem.rs`'s `ARG_LABELS` had transcribed 28 of
  `checker._ARG_LABELS`' 30 words, so `segments`/`cuts` never fired.

- **`classify.py`** — the authoritative RULE-CLASSIFICATION TABLE
  (GRAMMAR_SPEC §9.1): every rejectable rule assigned to the GRAMMAR layer (both
  front-ends parse-reject) or the CHECKER layer (permissive parse + a named
  checker code), with the rationale (local/non-error-forcing/recovery-tolerant →
  grammar; error-forcing/semantic/recovery-sensitive → checker). This is the
  single target the Python and Rust parsers align to, and the data
  `align_audit.py` enforces. Not run directly.

- **`align_audit.py`** — enforces `classify.py` across the three artifacts that
  must agree: `grammar_peg` (the authority the Rust parser is GENERATED from, so
  its grammar-layer verdict stands in for Rust), the Python `parser_postfreeze`,
  and the shared checker (driven through `parser_postfreeze`). GRAMMAR rows →
  both must parse-reject; CHECKER rows → both must permissive-parse AND the
  checker must emit the row's code.

      PYTHONPATH=. python3 grammar_freeze/align_audit.py

  **Result: aligned — grammar_peg ≡ parser_postfreeze at the grammar layer (7
  rules reject/reject); the shared checker owns every checker-layer rule (4 rows
  parse/parse/code); 4 semantic rows documented (parse-undecidable).** The
  reconciliation that made this green: `finish`/`emboss` missing-clause moved
  from parse-reject to permissive-parse + real checker rules on the `None` field
  (replacing the old parse-error-string classification — the exact "parse, don't
  validate" refactor the classification prescribes).

## Cross-language differentials (Python reference ↔ Rust port)

Two whole-corpus gates diff the Python reference against the Rust `aitna` CLI by
materializing post-freeze twins on the fly and batch-running one subprocess:

- **`import_equiv.py`** — the IMPORT SURFACE (`aitna module-info --json`): every
  corpus file's typed export map + drivable signatures must agree.

      PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \
          python3 -m grammar_freeze.import_equiv

- **`ir_equiv.py`** — the IR WIRE (`aitna compile --json`): for every asset under
  `aitna/eval/programs/` + `aitna/gallery/` (~264 files, ~301 shapes), each
  top-level shape's `compile_ir` wire is compared PASS (byte-exact) / PROV-ONLY
  (differs only in provenance) / SKIP (Rust errored on an unported construct,
  grouped) / FAIL (a non-provenance difference — a real byte-exactness bug the ~36
  curated goldens missed) / ref-fail (the reference itself could not compile it).

      PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \
          python3 -m grammar_freeze.ir_equiv [--verbose]        # report
      PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --gate            # ratchet
      PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --update-baseline # re-pin
      PYTHONPATH=. python3 -m grammar_freeze.ir_equiv --selftest  # comparator only

  **PROV-ONLY is the correct steady state, not a bug bucket.** The reference
  compiles PRE-freeze source while Rust compiles the codemod twin, so line/col
  provenance *must* differ; PASS can only ever be a handful. Nothing here is
  premised on driving PROV-ONLY to zero.

  Three properties this gate depends on, each of which was once absent:

  1. **The comparator is typed.** PASS/PROV-ONLY used to be decided by
     `strip_prov(json.loads(a)) == strip_prov(json.loads(b))` — Python `==` over
     parsed JSON, which cannot see int-vs-float, bool-vs-int, signed zero, or two
     float SPELLINGS that round-trip to the same double (`1e-05` vs `0.00001`).
     A formatting-only divergence therefore demoted PASS→PROV-ONLY *silently* and
     never reddened the exit code. `typed_diffs` walks with the raw number token
     text and json type retained, and classifies each residual leaf as provenance
     or REAL. `--selftest` (10 cases, run automatically before every measurement)
     is that comparator's own gate.

     Provenance is NOT decided purely by key name. `source` is excused only at the
     asset ROOT (measured: that is its only occurrence corpus-wide), so a future
     IR field named `source` FAILs instead of vanishing. `*source_ref` stays
     name-matched — it is a naming convention, not a schema — but the observed set
     is pinned in the baseline, so a NEW one is a reviewed change. `spans` are
     canonicalised by `_canon_spans` BEFORE the walk, which drops the shifting
     line/col but keeps face count + face→statement partition, so a real span bug
     still FAILs.

  2. **The counts are a committed ratchet** (`ir_equiv_baseline.json`). Without it
     SKIP could grow 37→150, PASS collapse 6→0 and ref-fail grow, all exiting 0 —
     the tool only ever exited non-zero on FAIL. PASS and PASS+PROV-ONLY may not
     fall; SKIP, FAIL and ref-fail may not rise. `prov_only` alone is recorded but
     never gated (it is the steady state and moves with corpus size). FAIL>0 is
     **not** itself red: the port has a known enumerated tail. *Movement* is red.

     **If you legitimately improve the numbers** (`--gate` says IMPROVEMENT), run
     `python3 -m grammar_freeze.ir_equiv --update-baseline` and commit the JSON in
     the same commit as the change that earned it. That is the whole procedure —
     the moved number in the diff is the review surface.

  3. **The binary must not be stale.** Both this and `same_source_equiv` resolve
     their binary through `rust_bin.py`, which refuses (exit 2) one older than the
     newest Rust source. A stale debug binary once produced *identical bucket
     totals* — invisible in the headline — while the PROV-ONLY contents carried 16
     real divergences. It does not rebuild for you (`cd rust && cargo build`);
     `AITNA_ALLOW_STALE_BIN=1` downgrades the refusal to a warning.

  `--gate` is wired to `cargo test` by `rust/aitna-cli/tests/ir_equiv_gate.rs`
  (~36 s), the twin of `import_equiv_gate.rs`. Real, non-provenance divergences
  that are an OPEN DESIGN QUESTION rather than a port bug are pinned individually
  in `KNOWN_DIVERGENCES` so they cannot hide in the FAIL count; a pin that stops
  firing is reported as STALE PIN and fails `--gate`.
