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
  hold) surfaces.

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

  Regenerate whenever the corpus or the reference grammar changes.

The Rust transcription of `grammar_peg.py` layer 3 now lives in
`rust/aitna-core/` (lexer + `peg` grammar), conformance-tested against this
harness (see `gen_conformance.py` above). Note on a **semantic/vertex** oracle:
a same-parser build
diff (build original vs build migrated, both through `pre_parse`) validates
almost nothing — geometry is a deterministic function of the AST, so it reduces
to the AST round-trip `pre_parse(emit(x)) == x`, which `structural_equiv` /
`stmt_equiv` already prove structurally (and `canon_completeness` proves that
structure is geometry-complete). A vertex oracle only earns its Blender cost when
the two builds cross DIFFERENT front-ends — i.e. build via the frozen/Rust parser
vs `pre_parse` — which belongs to the Rust-port cutover, not here.
