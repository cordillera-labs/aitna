# GRAMMAR_SPEC.md — red-team findings (round 1)

> **DISPOSITION (2026-07-13): APPLIED.** All blockers + majors folded into
> GRAMMAR_SPEC.md r2 (same-day commit); Q1/Q2 ratified per the
> recommendations below; comment syntax moved to `#` and identifiers to
> UAX-31 XID in the same pass (Alex's calls, superseding the M3 `--`
> carve-out fix). Minors: all addressed in r2 except the checker-side steer
> items, which land with the codemod. This file stays as the evidence
> record (corpus counts, counterexamples).

2026-07-13. Four independent adversarial reviewers, distinct lenses: language-lawyer
(ambiguity hunt), parser implementer (tree-sitter twin + Rust RD feasibility),
migration/codemod (full-corpus audit, 209 files), author experience (LLM-author
hazards vs eval FINDINGS history). Q1–Q6 were declared known; reviewers gathered
new evidence only. Convergence was strong: all four found blocker B1 independently;
three of four found B2, B3, and M1. Top claims re-verified against the spec text
by the orchestrator before this write-up.

Verdict: **the spec is not implementable as written** — three internal
contradictions (B1–B3) make its own EBNF unable to derive the corpus (or, for B1,
any multi-statement shape at all). None is architecturally deep; each has a local
fix. Separately: the freeze's core claims held up under attack — no silently
ambiguous statement boundary was constructible outside the blockers (0 absorption
sites in 5,177 measured corpus boundaries), and the freeze verifiably kills every
silent error class in the eval FINDINGS history (E-CALL spaced-minus, nested-call
misparse `rotz deg(-35)`, named-arg value extent).

## BLOCKERS

**B1 — §1.6 rule 1 counts `{}`; §2/§3 separate statements by NEWLINE inside `{}`.**
Found by 4/4. Rule A suppresses newlines at bracket depth > 0 including `{…}`,
but `shape_body ::= NEWLINE* (shape_stmt (NEWLINE+ shape_stmt)*)?` lives entirely
inside `shape { … }` — jointly unsatisfiable; no shape with two statements parses.
Measured: 4,927/5,177 corpus statement boundaries depend on `{}` being
newline-transparent. Worse, as written `part a = x` ⏎ `- y` inside a body glues
**silently** — the exact class rule A exists to kill.
*Fix:* track depth for `( )` `[ ]` only; `{` is newline-transparent. Knock-on
(mandatory, 140 real corpus sites): `block_body` and `closure` currently contain
no NEWLINE terminals — amend to
`block_body ::= NEWLINE* ((let_def|fn_def) NEWLINE+)* ('result')? expr NEWLINE*`
and allow NEWLINE after `{` / after `params ->` / before `}`.

**B2 — glued annotation colon lexes as LABEL; declaration productions demand IDENT `':'`.**
Found by 4/4. §1.3: `name:` glued = LABEL. But `param_stmt`, `let_def`,
`fn_param`, `closure_param`, `dof_spec` are written against IDENT + `':'` — which
only the *spaced* form produces. Corpus: ~2,453 glued annotation sites
(1,809 let + 535 param + 63 DOF + 25 closure + 21 fn) vs exactly 1 spaced site.
As spec'd, the spec cannot parse its own cheatsheet. (Ghost behavior: parser.py's
KEYARG branches at all five sites.)
*Fix:* `labeled_name ::= LABEL | IDENT ':'` — a LABEL token in a
binding/annotation position reads as IDENT + `':'`; use at all five sites and
state it in §1.3.

**B3 — `at_coord ::= range` re-enters the full expression ladder under `@`.**
Found by 3/4. `range → … → pipe_expr`, so `s @ t |> f()` derives BOTH ways —
§4's own worked example ("`@` binds tighter than `|>`") is false under the
written production; likewise `a @ 1 + 2`, `a @ b @ c`, and
`edge @ 0.3..0.7` vs `(edge @ 0.3)..0.7`. The one place a loosest-level
production sits undelimited under the tightest binary operator.
*Fix:* restricted coord production — arithmetic yes, pipes/comparisons/unions no:
`at_coord ::= coord_add ('..' coord_add)? | '(' expr (',' expr)* ')'` with
`coord_add ::= coord_mul (('+'|'-') coord_mul)*`, `coord_mul ::= unary (('*'|'/') unary)*`.
Note behavior change for bare coords in §7; drop stale `axis` from the comment (§7.5 retires it).

**B4 — the unicode constants are unlexable.**
Found by 2/4. §1.1 promises `π τ ℯ φ ϖ`, but IDENT is `[a-z_][A-Za-z0-9_]*`
(ASCII) and none are SYMs — `let r = τ/4` has no lexical derivation. Ghost
policy: today ANY unicode letter is an identifier char (Python `isalpha()`),
SORT-vs-IDENT by `isupper()` (caseless scripts → IDENT).
*Fix:* specify the identifier unicode class (or enumerate the blessed constant
codepoints as IDENT lexemes) + the case-classification rule for non-bicameral chars.

## MAJOR

**M1 — clause capture: `postfix_op` includes `call_clause`, so statement operands
steal statement clauses.** Found by 3/4; this is the answer key for Q5 (and
feeds Q2). `joint tilt = hinge head on pan to:head.tilt_ax` (verbatim cheatsheet
idiom): greedy subject postfix eats `on pan` as a chart-host clause on `head`,
leaving the joint's parent-`on` empty — different rig. Same mechanism:
`attach cap on lid to:rim`, `finish panel on base with:steel`, and nested
`on (…) of {…}` clause chains. §3.3's "clause boundaries are always delimited"
and §3.7's prose ("clauses attach to a call, after the closing paren") are both
false against the EBNF.
*Fix:* define `clause_operand ::= atom (call_args | '[' expr ']' | '.' IDENT)*`
(postfix WITHOUT call_clause) and use it for every clause operand and for
statement operand positions (joint subject, attach subject, finish region);
parenthesize to nest. Reconcile §3.7 prose with the EBNF. Q5 → resolved by this.

**M2 — rule A completeness package.** Found by 4/4 in pieces. The cond-3 list is
closed and already incomplete, and several edge policies are unstated:
- Missing continuation tokens: `rest:` `period:` `rate:` `ease:` (and named-arg
  labels generally), bare `with` (connect-clause), the word operators
  `union/difference/intersect` (5 real corpus statements split without them:
  parts_drawer ×2 files, tuned_silo), and `..` / `@` / leading `=`.
  *Fix:* generalize — ANY line-initial LABEL continues (no statement production
  begins with a LABEL, so this is unambiguous), plus the word-operator aliases
  in both cond 2 and cond 3; sync obligation with §3's clause inventory.
- "Next line" undefined across blank/comment-only lines — unbounded lookahead,
  retroactive joins. *Fix:* cond 3 applies to the immediately next physical
  line; blank line = hard terminator; rule A reads the post-comment token stream.
- Clause-words-as-bindings: `flip = b` / `on = 3` are legal value_defs (§1.4
  namespace law) but line-initially ALWAYS join (cond 3 is symbol-blind).
  *Fix:* state rule A is lexical and shadow-proof; extend W-SHADOW to lint
  binding a cond-3 word.
- Choice-set-final `>` (defaultless `param n: count in <3,4,6>`) triggers cond 2's
  trailing-comparison continuation. Zero corpus sites (all have defaults) but
  latent. *Fix:* carve out — trailing `>` `<` do not continue.
- §6.1's "standard external scanner" claim is inaccurate as written: tree-sitter's
  scanner can't see bracket depth or the last internal token. The real twin is
  the tree-sitter-python pattern (NEWLINE external; conds 1–2 via valid_symbols;
  cond 3 via raw-char lookahead re-implementing IDENT/LABEL scanning + the word
  list + comment/blank skipping). Implementable, serialized state ~empty, but a
  DIFFERENT algorithm. *Fix:* restate rule A in parse-state terms or add an
  explicit equivalence obligation to the conformance plan; "bounded arrow scan"
  → "bounded by the matching `}`" (unterminated `{` scans to EOF).

**M3 — glued `--` comment silently truncates expressions.** `let d = h --0.3`
lexes a comment → statement silently becomes `let d = h`. The one genuinely
SILENT lexical hazard left post-freeze (Haskell/SQL/Lua footgun).
*Fix:* `--` immediately followed by a digit or `.` is not a comment; plus
W-COMMENT-GLUED when `--` abuts a preceding non-space char. State comments are
recognized outside STR only; STR is double-quoted, single-line.

**M4 — `{`-overlap ambiguities.** `fn f() = { 5 }`: fn block body vs fn returning
a param-less closure — different semantics, no tie-break stated. Also
`block_body`'s bare-expr tail after locals contradicts the prose ("result
required when locals declared") and silently splits `{ let a = b - c }` into
`let a = b` + result `-c`. Same overlap: `emit [a,b]` (list_lit ⊂ expr),
`of [a,b]` (cycle-list vs element).
*Fix:* `block_body ::= (let_def|fn_def)+ 'result' expr | expr`; state `{` after
`fn … =` always begins a block (return a closure via `= ({ … })`); state `[`
after `emit`/`of` is always items/cycle; drop `emit`'s redundant list_lit alternative.

**M5 — `animate` grammar holes.** `postfix_or_block` (used by `period:/rate:/ease:`)
is never defined; bare `anim_item ::= ('over')? range` collides with the
unreserved mode words (`animate hub loop` — mode or IDENT-range?).
*Fix:* `postfix_or_block ::= closure | postfix`; adopt parser.py's ghost start-set
rule — a bare over-less domain may only start with NUM `(` `√` `-`; IDENT-initial
domains require `over`; `loop|pingpong|once` in item position always parse as modes.

**M6 — `∂`/`boundary` twin issues.** (a) Word alias in `unary` is ambiguous
against the unreserved IDENT `boundary` (`boundary - x`: ∂(-x) vs subtraction).
(b) Operand-extent change: today `∂ p @ 0.2` parses as `∂(p @ 0.2)` (application-
level operand incl. `@`); spec's `unary ::= '∂' unary` makes it `(∂p) @ 0.2` —
edge-selection corpus territory, absent from §7.
*Fix:* head-position rule or demote the word alias; add the operand-extent
rewrite (parenthesize existing operands) to §7 + the vertex-hash diff.

**M7 — chained comparisons parse.** `where 0.1 < r < 0.5` (Python muscle memory)
parses as `(0.1 < r) < 0.5` — silent until the checker.
*Fix:* make cmp non-associative (`(op add_expr)?`) with steer "no chained
comparisons — split into two `where` statements".

**M8 — codemod contract (§7.3) must own layout.** 399 in-statement depth-0
newlines fail rule A on the ORIGINAL layout and become safe only via §7.1's
inserted parens — so the codemod re-serializes statements and re-verifies rule A
on its OUTPUT, not the source. Also: `designs/robot_penny.aitna` doesn't parse
today (retired `spin of tire` form) — exclude/hand-port before the sweep.

## MINOR (logged, fix opportunistically in the same pass)

- Trailing commas: allow one in `list_lit` and `call_args` (LLM authors emit them
  near-universally); keep disallowed in `paren`.
- `%` law wording: "a `%` immediately FOLLOWING the final digit of a NUM" (current
  text admits `%20`); NUM regex must be exact (trailing-dot `1.`? no exponent form).
- `•` is referenced but absent from the SYM list; `::` LABEL carve-out (IDE id
  bridge) unstated; maximal-munch rule unstated (`<3,4,6>= 4` lexes `>=`).
- Clause operands are `postfix` while call args are full `expr` (`emboss m depth: r/2`
  errors) — either `add_expr` operands or a parenthesize steer.
- Bare top-level expressions (ExprStmt) absent from `toplevel`; `()` empty-VecLit
  dropped; in-shape `x = expr` loses its clean E-BIND — all fine if intentional,
  but each needs a §7 line (parse-for-diagnosis production for the E-BIND case).
- `(f)(x)` becomes callable via `atom ::= paren` + glued call_args — bless or
  restrict.
- `at world:(0,0,1)` (cheatsheet bindings table) has no production — retire in §7
  or add grammar.
- `..` vs `.` typo (`body..top`) parses as a range — checker E-SORT should append
  "did you mean `.top`?".
- Canned steers for Python-isms (all loud, verified): `radius=0.3` → "named args
  are `radius: 0.3`"; `#` → "comments are `--`"; `fn f(x) -> Solid` → "`fn f(x): Solid = …`".
  Param/DOF cross-contamination steers both ways (`=` after DOF domain → "use rest:";
  `rest:` in param → "params default with `=`").

## Q1 / Q2 recommendations (corpus-quantified)

**Q1 — vector args: adopt (b), scalar-run → vector coercion** (checker-level, for
vector-typed callee slots). Counts: 1,434 calls carry ≥1 spaced-vector positional
arg (move 762, box 504, segment 294, cube 182, …); 1,005 are single-vector calls
that under (a) bake `move((0,0,1))` double-paren spellings into the corpus
forever. (b) is purely additive (explicit `f((a,b,c))` stays valid), converts the
dominant post-freeze muscle-memory error into the intended program, and the
codemod runs unattended either way (flatten the 1,005; keep explicit literals in
the 429 multi-positional calls). Both the author-lens and migration reviewers
independently recommended (b).

**Q2 — selector heads: adopt (a), uniform `head(named…) on host`.** 154 selector
sites (planar 104, cylindrical 18, cap 15, faces 8, tubular 3, edges 3, conical 2,
spherical 1). Against (b): the EBNF cannot derive (b) spellings today (no
LABEL-arg postfix_op); (b)'s trailing labels collide with statement clause labels
(`to: planar on A normal:N at:(u,v)` swallows attach's `at:` — the one place a
SILENT boundary shift could return); `normal:/axis:/facing:` aren't rule-3 tokens
so multi-line (b) splits. Argless heads stay bare (`tubular on pipe`,
`faces from peg` — grammar already derives atom+clause). NEW evidence: `cap on
body at:end` (kit-pattern idiom, corpus-wide) must be covered by whatever Q2
decides — under (a) it becomes `cap(at: end) on body`. Pure tree rewrite,
unattended.

**Q3 corroboration:** zero corpus sites use a spaced `(` where a call was meant —
keep strict-glued; the adjacency error's message should be verbatim
("`move (0,0,1)` — glue the paren: `move((0,0,1))`"). Note the coupling: Q3-relax
+ Q1(b) would make old muscle-memory `move (0,0,1)` parse AND coerce correctly —
strictness is an error-quality choice, not a soundness one.

**Q6 confirmed:** zero reserved-set collisions, zero `result`/`where` bindings in
209 files. **§7.2 DOF migration fully syntactic:** 76 independent DOFs (45 `= 0`
drop, 17 nonzero literal, 1 constant expr, 13 omitted), 180 coupled unchanged,
zero E-CONSTR-biting sites. **§7.5 `@ axis`:** 12 live sites (not 13; the 13th is
stale robot_penny), ALL parenthesized joint anchors `to:(X @ axis)` — the
"semantic knowledge" reduces to a syntactic rewrite for this corpus.

## Rule A: the teachable model (post-fix)

1. A newline ends the statement unless it is visibly unfinished: inside an open
   `(…)`/`[…]`, or the line ends with something demanding a right-hand side
   (binary operator incl. word aliases, `|>`, `=`, `->`, `,`, or any label).
2. Equivalently, break BEFORE the glue: a line starting with `|>`, an operator,
   `->`, any label, or a clause word continues.
3. Anywhere else the break ends the statement — never split between a callee and
   its `(`, never start a line with a bare `(`.

Honest only after B1 + M2 land. Under attack, no silently-gluing split was
constructible outside B1/M3 — rule A's failure profile is loud-on-the-wrong-line,
not silent.

## Disposition

Fix order: B1–B4 + M1 + M2 are one spec-editing batch (they interlock: B1's brace
policy feeds M2's scanner restatement; M1 answers Q5 and shapes Q2). M3–M8 ride
the same pass. Q1/Q2 decisions unblock §7's checklist to "runs unattended"
(migration reviewer's verdict, conditional on exactly this list).
