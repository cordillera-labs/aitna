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
Found by 4/4. The logical-line rule suppresses newlines at bracket depth > 0 including `{…}`,
but `shape_body ::= NEWLINE* (shape_stmt (NEWLINE+ shape_stmt)*)?` lives entirely
inside `shape { … }` — jointly unsatisfiable; no shape with two statements parses.
Measured: 4,927/5,177 corpus statement boundaries depend on `{}` being
newline-transparent. Worse, as written `part a = x` ⏎ `- y` inside a body glues
**silently** — the exact class the logical-line rule exists to kill.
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

**M2 — the logical-line rule completeness package.** Found by 4/4 in pieces. The cond-3 list is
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
  line; blank line = hard terminator; the logical-line rule reads the post-comment token stream.
- Clause-words-as-bindings: `flip = b` / `on = 3` are legal value_defs (§1.4
  namespace law) but line-initially ALWAYS join (cond 3 is symbol-blind).
  *Fix:* state the logical-line rule is lexical and shadow-proof; extend W-SHADOW to lint
  binding a cond-3 word.
- Choice-set-final `>` (defaultless `param n: count in <3,4,6>`) triggers cond 2's
  trailing-comparison continuation. Zero corpus sites (all have defaults) but
  latent. *Fix:* carve out — trailing `>` `<` do not continue.
- §6.1's "standard external scanner" claim is inaccurate as written: tree-sitter's
  scanner can't see bracket depth or the last internal token. The real twin is
  the tree-sitter-python pattern (NEWLINE external; conds 1–2 via valid_symbols;
  cond 3 via raw-char lookahead re-implementing IDENT/LABEL scanning + the word
  list + comment/blank skipping). Implementable, serialized state ~empty, but a
  DIFFERENT algorithm. *Fix:* restate the logical-line rule in parse-state terms or add an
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
newlines fail the logical-line rule on the ORIGINAL layout and become safe only via §7.1's
inserted parens — so the codemod re-serializes statements and re-verifies the logical-line rule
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

## The logical-line rule (formerly "rule A"): the teachable model (post-fix)

1. A newline ends the statement unless it is visibly unfinished: inside an open
   `(…)`/`[…]`, or the line ends with something demanding a right-hand side
   (binary operator incl. word aliases, `|>`, `=`, `->`, `,`, or any label).
2. Equivalently, break BEFORE the glue: a line starting with `|>`, an operator,
   `->`, any label, or a clause word continues.
3. Anywhere else the break ends the statement — never split between a callee and
   its `(`, never start a line with a bare `(`.

Honest only after B1 + M2 land. Under attack, no silently-gluing split was
constructible outside B1/M3 — the logical-line rule's failure profile is loud-on-the-wrong-line,
not silent.

## Disposition

Fix order: B1–B4 + M1 + M2 are one spec-editing batch (they interlock: B1's brace
policy feeds M2's scanner restatement; M1 answers Q5 and shapes Q2). M3–M8 ride
the same pass. Q1/Q2 decisions unblock §7's checklist to "runs unattended"
(migration reviewer's verdict, conditional on exactly this list).

---

# Round 2 (2026-07-13) — four fresh lenses vs DRAFT r2

Lenses: fix-regression hunter (attack the r1 repairs), cold ambiguity hunt,
implementer re-check, corpus retro-parse (agent died to session limit after
building its harness; the orchestrator recovered the scratchpad scripts and ran
the rule-A simulation directly — no findings lost).

**Verdict: the r1 repairs held.** No clause capture, `@`/`|>` reassociation, or
silent statement-boundary shift was reconstructible through the repaired
machinery; the full corpus derives post-codemod (all 536 finish selector sites
already parenthesized; every `@` coordinate derives); rule-A empirical residue
= 0 (16 join sites all closure-internal and parse-identical; 55 splits all in
the re-serialized juxtaposed-args class; 0 blank/comment lines inside
statements). New findings were one under-specified corner per subsystem.

## Majors (all APPLIED in r3, same day)

- **at_coord vs mul/add/range still formally ambiguous** (implementer,
  blocker-for-conformance): `a @ b * c` derivable both ways; §4's table picked
  one, the coord ladder the other. → Normative **coordinate greediness law**
  (maximal coord, matching the ghost parser and §7.9), §4 scoped.
- **Bracket-kind stack error behavior undefined** (two lenses independently):
  stray `}` / unclosed `(` silently re-tokenizes the rest of the file; web-IDE
  mid-edit states hit this constantly. → §1.6 recovery paragraph: mismatched
  closer = lexical error; `}` force-closes `(`/`[` above the nearest `{`; stray
  closer pops nothing; EOF reports at the opener; cases join the equivalence
  corpus.
- **`empty` = unhandled third symbol-blind word**: derivable as IDENT and as
  the ∅ literal; declared-wins would need symbol feedback. → Fixed lexical rule
  (always the literal in atom position, consuming a following SORT), W-SHADOW,
  §1.4 caveat list now three + reserved-words-parse-as-IDENT sentence.
- **§6.1 equivalence obligation unsatisfiable on invalid input**: tree-sitter
  valid_symbols accepts a strict superset of conds 1–2 (glues mid-statement
  breaks the reference rejects). On accepted programs the algorithms agree. →
  Rescoped to reference-accepted programs; twin leniency documented; scanner
  XID-table + first-token-munch obligations added.
- **`operand` couldn't start with `-`/`√`/`∂`** — `roll: -0.25` unwritable. →
  operand admits prefix ops (clause-free, no capture risk); coord ladder
  rebased on `coord_unary ::= ('-'|'√') coord_unary | operand` (also kills the
  `s @ 0.3 on h` derivable-nonsense).
- **block_body forbade zero-local `result`** (`fn f() = { result compute(x) }`
  — the dominant author idiom — mis-parsed as juxtaposition). → `(local
  NEWLINE+)*`; prose states required-with-locals AND permitted-always.
- **Animate items: the last silent-reparse class** — `animate lamp period:
  pulse (0..2)` re-parsed the spaced paren as a separate bare domain item;
  plus expression bleed across items (`over 1 - 2..3`). → `(` dropped from the
  bare-range start set; longest-extent law; over-range/bare-range share one
  slot; postfix_or_block → closure | operand.

## Minors (APPLIED in r3 unless noted)

cond-2 defined for token-less lines (blank/comment terminates under BOTH
conds); leading `=` restored to cond 3 + trailing spaced `:` added to cond 2
(fusion equivalence now holds across line breaks); `kind_name ::= IDENT |
SORT`; exact NUM regex, trailing dot banned (0 corpus); NFC at lex time +
classify-normalized + deliberate NFC≠Python-NFKC note (NFKC folds ℯ→e);
`·` U+00B7/U+0387 carved out of XID_Continue (it IS XID_Continue by default —
`a·b` would lex as one identifier; corpus uses are comment-only); `::` lexes
as two annotation colons; boundary prefix-word rule excludes the infix word
aliases + takes priority over glued-`(` (`boundary(x)` = ∂(x)); closure params
comma-required + trailing comma (0 commaless corpus sites); NEWLINE-collapse
normativity; §3.7 example block's own `--` comments → `#`; §7 lines for
single-line multi-local blocks, spaced subscripts, trailing-dot NUMs;
adjacency-flags interface note (Tok.ws / token.immediate). NOT applied
(checker-side, ride the codemod): steer texts for `rest:`-vs-`=`
cross-contamination, `body..top` did-you-mean, colon-vs-bare clause words.

## Empirics (recovered harness, runnable at
`/tmp/claude-1000/…/scratchpad/{harness,task1_logical_lines,task1b_detail}.py`)

6,357 inter-codeline boundaries / 1,025 in-statement joins measured; residue
after r2 rules = 16 benign joins + 55 re-serialized splits + 0 policy-sensitive
gap sites + 0 same-line statements. `--` inside strings: 0 (comment codemod
trivially safe). Trailing-dot NUMs: 0. Commaless multi-param closures: 0.
`#` in corpus: 0.

---

# Round 3 (2026-07-14) — single deep reviewer vs DRAFT r3

Brief: attack the r3 repairs (newest text), hunt layered-edit contradictions,
one systematic sweep (chose: rule-A simulator extended to the r3 token lists —
`:` cond-2, `=` cond-3 — zero new corpus sites; plus a full cheatsheet
derivation sweep, all families derive).

**Verdict: structurally sound, one more batch (r4) needed.** All APPLIED
2026-07-14:

- **F1 (MAJOR, layered-edit collision):** `coord_unary` said `(* no ∂ *)` but
  bottoms in `operand`, which the SAME round gave prefix `∂` — the annotation
  was false and every prefixed coord derived twice. → `coord_mul ::= operand
  (('*'|'/') operand)*`; ∂-in-coord explicitly grammatical (matches ghost),
  left to sort rules.
- **F2 (MAJOR, surviving silent-reparse):** `rate: base - trim` — operand
  maximally takes `base`, `-` was still in the bare-range start set → `-trim`
  silently became a domain item. → `bare_range ::= add_expr '..' add_expr`
  (mandatory `..`; zero corpus bare domains exist, so free).
- **F3 (MAJOR):** longest-extent law ambiguous between blind-greedy and
  parse-to-fit (`over 0..1 - 2..3`: error vs two-items). → blind-greedy stated
  normative (leftover tokens error; never re-segment); slot-uniqueness =
  checker rule (E-ANIM-DUP).
- **F4 (MAJOR):** recovery rule not total (mismatched closer at non-empty
  stack; `}` with no `{`; emitted stream unspecified). → total rule: any
  mismatched closer errors + pops nothing, EXCEPT `}` which pops `(`/`[` to
  the nearest `{` or to empty; no synthetic closers emitted; "immediately"
  softened.
- **F5:** `a @ 1..2..3` — law's two sentences disagreed (parens-required vs
  residual-`..`-attaches-at-range). → RESOLVED as parse error per Alex's sort
  rule: the coord takes `1..2` (a Range) and `Range .. scalar` is nonsense.
- **F6:** stale `at` dropped from §1.4's clause-word list. **F7:** `program`
  now derives empty/comment-only files (web-IDE first state). **F8:** 3+
  consecutive dots = lexical error (`1...5` would silently lex as the
  REVERSED range `1 .. .5` under the exact NUM rules — `--`-class footgun).
  **F9:** both blind-greedy laws added to §6 (item 3b) with the
  tree-sitter `prec.dynamic`/no-parse-to-fit obligation. **F10:** §7 lines
  for the animate-`(` retirement + the deliberate trailing-prefix-op
  asymmetry.

## Decided at r4 (Alex, 2026-07-14) — first-class Range

Range becomes a value sort (element-kind-carrying) with endpoint-wise
arithmetic: R±R (kinds match), R*k / k*R / R/k. `..` stays the LOOSEST
operator — endpoint arithmetic (`0..π/2`, `-r..r*2`) is the every-program
case and is untouched; inline range-on-range parenthesizes literals
(`(0..1) - (2..3)`), and the common case is named operands (`dom - trim`,
`dom * 0.5` — no parens needed). Bare `0..1 - 2..3` = loud parse error with
a steer. A glued-vs-spaced whitespace rule (glued ops bind endpoints, spaced
ops act on ranges) was considered and REJECTED — it re-arms the silent
spaced-minus class the freeze kills. `1..2..3` = parse error everywhere
(non-assoc `..`; at-coord residual banned) because `Range .. scalar` is
nonsense. Checker/evaluator implementation of the RANGE sort is queued as
the next work item (today `_inf_Range` returns a SCALAR placeholder and
domain positions match the syntactic node only).

## First-class Range SHIPPED + reviewed (2026-07-13) — EBNF unchanged

The RANGE sort landed (commits c1331f3, 8cdc3d1, 23d8b81) and was reviewed
by four adversarial lenses. **No EBNF production changed** — the r4 grammar
already covers everything the sort work made valid, and this was verified
against the parser on the boundary cases:

- `domain ::= range` with `range ::= or_expr ('..' or_expr)?` (optional `..`)
  already admits a bound-range domain (`param x in dom`) and range arithmetic
  (`in dom * 0.5`) — a bare `or_expr` IS a domain. `'over' range` likewise.
- `bare_range`'s MANDATORY `..` already rejects a bare-name over-less domain
  (`animate x dom` → parse error; must write `over dom`), and `range`
  non-associativity already rejects `1..2..3`.
- point-vs-sub-rect, mixed-coord rejection, and region-vs-seat are all
  SEMANTIC (checker sort rules), correctly outside the grammar.

**The review validated the freeze rather than challenging it.** A HIGH
finding — the current RD parser silently swallowed a trailing mode word /
keyarg after a bound `over` domain (`animate x pingpong over dom period: 2`
lost the period), because bare juxtaposition let `dom period: 2` gather into
a call — is a PURELY PRE-FREEZE artifact. The frozen grammar has no bare
juxtaposition (a call needs glued parens), so `over dom loop` parses as
`over dom` + mode `loop` BY CONSTRUCTION; the frozen twin cannot exhibit the
bug. Had the tree-sitter twin existed, the conformance diff would have caught
it as a divergence.

**Migration note (bridge, delete at freeze):** the fix is a parser flag
`Parser._no_juxt` that suppresses bare Name/FieldAcc application while parsing
an `animate over` range-domain (`aitna/parser.py` `_domain_expr`), so today's
RD parser AGREES with the frozen grammar on `over dom <clause>`. It exists
only to bridge pre-freeze juxtaposition; **at the freeze it is deleted** — the
frozen grammar suppresses juxtaposition globally, so the flag is redundant.
The checker also gained sort-guards on the two never-checked domain positions
(`animate over`, joint DOF `in`) — those are semantic (E-SORT), not grammar.

# Round 4 (2026-07-13) — single deep reviewer vs §3.2 under first-class Range

Brief: first-class Range now pushes real authoring traffic onto the loosest-`..`
domain slot (`over <bound-name>`, `over dom * 0.5`, bare `-r..r`) interleaved with
modes + `period:`/`rate:`/`ease:` keyargs in any order. Re-attack the `animate`
segmentation for silent-mutation or clause-order holes the Range work newly
exercises. (This is the NEXT the "First-class Range SHIPPED" note queued.)

**Verdict: the frozen §3.2 EBNF is SOUND as written — the defect was a
reference-parser divergence, now fixed.** One MAJOR, everything else held.

- **MAJOR (parser/spec divergence, silent instance) — F2's mandatory-`..` was
  never enforced on the BARE path.** `bare_range ::= add_expr '..' add_expr`
  (§3.2, r3/F2) makes the `..` mandatory, but `parser.py::_starts_domain(False)`
  fired on any leading `NUM`/`√`/`-`/`(` without a `..` and `_domain_expr` called
  the full `parse_expr` (`..` optional). So the reference silently accepted every
  string F2 was written to reject — `animate x 5`, `animate x -trim`,
  `animate x loop 5`, and the F2 target `rate: base - trim` → **`rate = base`,
  phantom domain `-trim`**. Worst case is fully silent: when the leftover is
  Range-sorted (`let trim = 0..1`), even the checker's `_check_over_domain`
  backstop accepts the fabricated `-trim` domain → **zero diagnostics**, the
  author's `rate` expression silently truncated. This is the exact spaced-token
  reparse class (E-CALL / F2) the freeze exists to kill, alive in the reference —
  a tree-sitter twin built to §3.2 would have diffed against it. The SPEC was
  right; the parser hadn't caught up. *Fix (parser, applied):* two disjoint
  start-sets in `_starts_domain` — the `over` path stays permissive (NUM/√/-/(
  or a bound NAME, scalars caught semantically), the BARE path is NUM/√/- only
  (drops `(`, retired §7.10) and `_domain_expr(bare=True)` rejects a non-`Range`
  result with a steer ("write `lo..hi`, or for an expression domain use
  `over <range>`"). Zero corpus/bpy bare domains exist (F2's audit re-confirmed),
  so the tightening is free. 10 conformance cases locked in `run_tests.py`
  (5 must-reject F2 strings + 5 must-accept legit bare/`over` forms, incl. the
  parenthesized-keyarg spelling `rate: (base - trim)` a compound keyarg now
  requires — a keyarg value is a single `operand`, §3.2/§3.3). Checker 449→459.

- **Attacked but held (parser agrees with frozen §3.2):** keyarg capture after a
  bound `over` domain (`over dom period: 2` — `_no_juxt` bridge works, LABEL is
  unabsorbable across `..`); range arithmetic on the right endpoint then a keyarg
  (`over dom - trim period: 2` — `add_expr` stops at the LABEL, no bleed across
  the loosest `..`); blind-greedy leftover `..` (`over 0..1 - 2..3` → parse
  error, F3's normative answer, never re-segmented); bare named domain without
  `over` (parse error); prefix-minus bare range (`-r..r` = one `bare_range`);
  full mode/keyarg/domain ordering freedom; `postfix_or_block` operand extent in
  the well-formed cases; newline/rule-A (single-line, no `{}`/paren-depth trap).
  No novel grammar-level defect surfaced — the round validated the freeze and
  repaired the reference to match it.

# Round 5 (2026-07-13) — cold external reviewer (gpt-5.6-sol, high effort) vs the frozen spec

Brief: an independent, non-Claude adversarial reviewer (OpenAI gpt-5.6-sol, cold —
no prior session context) attacked the WHOLE frozen GRAMMAR_SPEC.md for novel
defects only (rounds 1–4 disposition given as off-limits). It correctly left the
already-hardened surface alone (animate segmentation, `@`-coords, NUM boundaries,
operand-capture, word/symbol booleans — all in its "attacked but held" list) and
surfaced FOUR novel, spec-level issues (the freeze isn't cast into tree-sitter/Rust
yet, so these are pre-implementation spec fixes). All claims re-verified by the
orchestrator against the spec text + reference parser/lexer before applying. **All
four APPLIED to GRAMMAR_SPEC.md the same day.**

- **F1 (BLOCKER — parse ambiguity) `{ result -x }` has two derivations.**
  `block_body`'s zero-local arm is `'result' expr`, and a reserved word is a legal
  `atom ::= IDENT` in expression position (§1.4 line 178), so the bare arm derives
  `result - x` too. Orchestrator sharpened it: `-` is the ONLY operator that is
  both prefix and infix, so the seam is *specifically* `result -x` — the exact
  unary/binary `-` seam the M4 repair closed for the locals case, reopened at the
  zero-local `result` the same repair permitted. The reference doesn't even
  implement the frozen marker yet (it reads `result -x` as the pre-freeze
  juxtaposition call `result(-x)`), so this is purely a frozen-spec fix. *Applied:*
  bare arm is now `expr_no_initial_result` + a symbol-blind fixed rule ("block-initial
  `result` ALWAYS takes the marker arm"); lossless because `result` is unbindable.
- **F2 (MAJOR — spec-internal contradiction) `boundary[0]`.** The prefix-word
  start-set (§3.6) admits `[` (a list literal is a valid operand) while the glued-`[`
  postfix law claims the same `[` as a subscript, and the priority override was
  stated ONLY for `(`. Reference check: it already reads BOTH `boundary[0]` and
  `boundary [0]` as `∂([0])` — matching the spec's "`boundary` is the operator,
  binding or no binding" (§3.6) and the parallel `boundary(x)` = `∂(x)`. So the fix
  is the reviewer's *alternative* (keep `[` and `(` parallel), not its primary
  (make `[` a subscript, which would contradict §3.6). *Applied:* priority prose
  now covers "BOTH the glued-`(` call the logical-line ruleND the glued-`[` subscript rule";
  `boundary[0]` ≡ `boundary [0]` ≡ `∂[0]`. No reference change (already conformant).
- **F3 (MAJOR — silent string mutation + tree-sitter gap) NFC scope.** §1.1 said
  "**Sources** are NFC-normalized at lex time" — the whole buffer, which recomposes
  STR contents: a decomposed `import "Å.aitna"` becomes a *different* filesystem
  name. The surrounding prose was clearly identifier-only. Verified facts:
  NFC(`A`+U+030A)=`Å`(U+00C5), and NFC leaves `ℯ`(U+212F) alone where NFKC folds it
  to `e` (why NFC not NFKC — preserves ℯ/euler vs bare `e`). Reference does NO
  normalization at all (raw `str.isalpha()`/`isupper()`), so NFC is freeze-execution
  work regardless. *Applied:* scoped to "IDENT/SORT/LABEL lexemes are NFC-normalized
  … STR contents and comment text preserved byte-for-byte"; §6 item 1 now states the
  twin needs an NFC-aware external identifier scanner (classification runs post-NFC).
- **F4 (MINOR — trivia ambiguity / tree-sitter conflicts) overlapping `NEWLINE*`.**
  `NEWLINE* body? NEWLINE*` (`program`, `shape_body`) and the abutting `closure`
  `NEWLINE*`/`block_body` `NEWLINE*` let a lone NEWLINE be owned by either
  repetition — harmless semantically, but avoidable tree-sitter conflicts + unstable
  CST. *Applied:* `closure` drops its leading `NEWLINE*` (block_body owns post-`{`);
  new §6 item 1b makes the leftmost `NEWLINE*` greedy in any such frame (RD-free;
  twin models NEWLINE as `extras`).

Conformance corpus to add at freeze (tree-sitter/Rust twin, not the pre-freeze
reference): `{ result -x }` ⇒ return `-x`; `boundary[0]` ⇒ `∂[0]`; decomposed
`import "Å.aitna"` ⇒ path bytes unchanged; `Å = 1` (composed) ⇒ IDENT not SORT;
empty/comment-only file ⇒ single derivation. **Spec edits only — no reference-parser
change (F2 already conformant; F1/F3/F4 are frozen-grammar features the pre-freeze
reference does not yet implement).**

# Round 6 (2026-07-13) — TOTALLY COLD external reviewer (gpt-5.6-sol) vs the whole spec

Brief: a second gpt-5.6-sol pass, deliberately given **zero** priming — no red-team
history, no "what's fixed/decided," not even the reference code. It was sandboxed to
a directory containing ONLY a copy of GRAMMAR_SPEC.md and asked to critique
everything with fresh eyes. It returned 4 blockers, 11 majors, 4 minors. Every claim
re-verified by the orchestrator against the spec text + reference parser before
disposition. Notably it independently caught **two defects introduced in the r5 edits
hours earlier** (B3, B4 below) and re-confirmed the r1–5 hardened surface holds
(clause-free operands, non-assoc ranges/compares, LABEL fusion, `...`/`--` kills).

> **Framing (Alex, 2026-07-13) — the Python parser is a LAGGING BASELINE, not the
> authority.** The `aitna/` Python impl is pre-freeze and trails the frozen spec by
> the whole planned migration: parenthesized-only calls (juxtaposition removed — a
> change made *specifically* to make the incremental/tree-sitter parser clean), the
> `rest:` DOF clause, the `result` block marker, NFC, and more. It is the conformance
> baseline for the freeze diff ONLY over surface the freeze does not intentionally
> change, and ONLY over programs it accepts. Where the spec deliberately LEADS it,
> "the reference accepts/rejects X" is **not** evidence of spec-correctness — the twin
> and the migrated Python parser must both meet the SPEC, not the current parser.
> So findings below are judged on **spec-internal** grounds (EBNF-vs-prose, from-scratch
> twin behavior); the "reference does X" lines are context on the migration gap, never
> the disposition. In particular B1 stands as an EBNF-vs-prose contradiction regardless
> of what today's Python parser does, and Category C (F5/F8/F9) is the same track as the
> already-decided parenthesized-calls prerequisite — finish formalizing the
> adjacency/greedy laws into grammar notation — not a fresh, separate decision.

**APPLIED (straightforward, this round):**
- **B3 (BLOCKER, r5 self-defect):** `expr_no_initial_result` was used in `block_body`
  but never defined — prose "peek" isn't a production. → Added a formal production
  (`= expr` constrained so its leftmost token isn't the bare word `result`;
  `(result…)` unaffected) + realization note: it's a **static** first-token decision
  (RD peek / tree-sitter `prec`), NOT the dynamic maximal-munch of §6 3b. Also fixes
  `{ result.x }` (marker arm → loud fail, not a phantom field read).
- **B4 (BLOCKER, r5 self-defect):** the F4 note said "tree-sitter models NEWLINE as
  `extras`/trivia" — wrong: `extras` may be dropped between any symbols and would
  rejoin `x = 1 ⏎ + 2`; it also contradicts §6 item 1 (NEWLINE is a *significant*
  external token). → Rewrote: NEWLINE stays significant; the twin relies on the
  scanner emitting ≤1 NEWLINE/gap fed to greedy `NEWLINE*` loops. Fixed §3.1→§3.8.
- **F10 (MAJOR):** horizontal whitespace / line endings / BOM were undefined (CRLF,
  NBSP-before-`(`, leading BOM all implementation-divergent). → §1.1 now pins: skip
  only `U+0020`/`U+0009`; newline = LF or CRLF, bare CR is an error; one leading BOM
  skipped, elsewhere an error; no other Unicode space un-glues.
- **F11 (MAJOR):** UAX-31 XID + NFC tables are versioned but unpinned. → §1.1 pins a
  single Unicode version (target 16.0) embedded by all impls, reference tables
  conformance-checked, table-version tests in the corpus.
- **F6 (MINOR, wording):** line-200 "tracks `()`/`[]` **only**" read as "`{` off the
  stack," contradicting cond-1's "`{` pushes a context." Model was already correct
  (cond-1 handles `({…})`); reworded to "stack of all three; only innermost `(`/`[`
  suppresses; `{` is newline-significant." Downgraded from the reviewer's MAJOR.
- **F16 (MINOR, wording):** "a blank line **always** terminates" overstated — cond-1
  still governs inside an open `(`/`[`. → "defeats cond-2/3 … provided cond 1 does
  not hold."
- **F18 (MINOR, stale refs):** title/status bumped DRAFT r4 → r5; `coord_unary` →
  `coord_mul` (renamed r3/F1); `boundary` added to the unary precedence row; two
  `§6.1` → `§6 item 1`. (`R*k` paren was actually balanced across two lines —
  reviewer per-line false positive.)
- **F19 (MINOR):** `EOF` added to the §1.3 token inventory (was referenced by
  `program`, undefined). The mismatched-closer *emission* half is left open (recovery
  path, needs a reference check) — see below.

**OPEN — deferred to Alex (design decisions, NOT folded):**
- **B1 (BLOCKER, verified real — SPEC-INTERNAL):** the spec's own EBNF derives
  `a @ 1..2..3` as `(edge @ (1..2))..3` (at_coord's `..` + the outer `range`'s `..`
  are different productions, so the "same as bare `1..2..3` non-associativity" analogy
  in §3.6 is false), while the prose says it "does not parse." That is an
  EBNF-vs-prose contradiction that a from-scratch twin would resolve toward *accept*.
  It stands **independent of the Python parser** (which also happens to accept it, as
  `(edge@(1..2))..3` — but that's migration-gap context, not the reason it's a
  finding). Decision needed: enforce the parse-error (formal "no outer `..` after a
  ranged `@`-coord") vs accept + checker-reject (`Range..scalar`).
- **Category C = B2 + F5/F7/F8/F9 (the deep one) — largely ALREADY-DECIDED track:**
  the EBNF is a formally-ambiguous CFG whose disambiguation lives in prose laws
  (blind-greedy, glued-adjacency, contextual words, priority); the spec is written for
  the post-juxtaposition world (`call_args` = glued `(…)`, "two adjacent primaries are
  invalid outright"), so these are about **finishing the formalization of the
  adjacency/greedy laws into grammar notation** — the same track as the already-decided
  parenthesized-calls prerequisite, NOT a fresh separate decision. The sharp new point
  is the **error-forcing** greedy cases (`a@1..2..3`; `animate over 0..1 - 2..3`): a
  GLR twin prefers the complete parse and can't "prefer the error," so it would accept
  strings a committed RD parser rejects — a latent twin-vs-twin divergence to design
  out. Remedy = formalize into the grammar: `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK`
  terminals (F5), restricted `bare_range` left-endpoint (F9), contextual
  `BOUNDARY_PREFIX`/`EMPTY_LIT` tokens (F8), reduce `postfix_or_block`→`operand` /
  committed-brace `fn_body` (F7). Architectural choice: formalize (fold into the
  parenthesized-calls freeze batch) vs keep prose + conformance-corpus.
- **F12 (MAJOR, verified real):** `empty SORT?` consumes a **spaced** SORT, so
  `f(empty Solid)` = ONE typed-empty arg vs `f(empty, Solid)` = TWO — a forgotten
  comma silently changes arity (the freeze's own silent-reparse class). Fix touches
  surface syntax (`empty(Solid)` / `empty:Solid` / require glued SORT) — Alex's call.
- **F13/F14/F15/F17:** empty's `SORT`-only vs case-insensitive sort names (moot if
  F12 changes empty); finish/relief "required" clause enforcement needs real E-codes;
  `}` force-close preceding-NEWLINE timing (recovery policy, needs reference check);
  cond-3 words as bare top-level `value_def` names (`on = 2` layout-dependence) —
  forbid vs document.

**Reference suite unaffected (459 green): all r6 folds are spec/redteam text.**

---

## Round 6 dispositions — RATIFIED (Alex, 2026-07-13) → GRAMMAR_SPEC r6

Alex ratified the three Round-6 majors and directed formalizing the
adjacency/greedy laws into the grammar so it can drive an auto-generated
parser (which may become the shipped parser subject to performance). All
folded into GRAMMAR_SPEC.md §9 (new) + §§1.3/3.2/3.6/3.7/4/6/7:

- **B1 — RESOLVED: permissive parse + checker reject.** `range` and `at_coord`
  are now syntactically left-associative (`('..' …)*`); `a @ 1..2..3` and bare
  `1..2..3` PARSE as `(1..2)..3`, and the shared checker rejects any `..` whose
  left operand is already a `Range` (E-RANGE-CHAIN). This kills the
  EBNF-vs-prose contradiction (the EBNF derived the string anyway via the outer
  `range` rule) and — the deciding reason — makes RD and a GLR/tree-sitter twin
  accept the SAME tree, with rejection at the single shared checker site.
  Supersedes the r4 "does not parse" framing. Peg spike `peg_spike.py` already
  demonstrated the permissive-parse-plus-1-line-predicate vs the awkward
  error-forcing relocation into the parser.
- **F12 — RESOLVED: `empty(Solid)`.** The typed empty literal is parenthesized
  (`empty_lit ::= EMPTY_LIT (IMMEDIATE_LPAREN SORT ')')?`), folding into the
  parenthesized-calls batch and removing the last juxtaposition from `atom`.
  `f(empty, Solid)` = 2 args, `f(empty(Solid))` = 1; bare `empty`/`∅` unchanged.
  F13 (empty's SORT-only vs case-insensitive) is moot under this spelling.
- **Category C — RESOLVED: formalize into the grammar as a PEG with contextual
  terminals.** The prose disambiguation laws become grammar/lexer facts:
  `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK` terminals (F5), restricted `bare_range`
  left-endpoint via the `bare_dom_add`/`bare_dom_mul`/`bare_dom_un` factoring
  (F9), contextual `BOUNDARY_PREFIX`/`EMPTY_LIT` tokens (F8). The blind-greedy
  laws are now the greedy `*`/`?` of PEG semantics (no `prec.dynamic` prose);
  the error-forcing cases are eliminated (B1 → checker; bare-domain start-set →
  grammar). Executable evidence: `scripts/grammar_freeze/` (char-PEG +
  token-PEG). Generator target = Rust `peg` (token-based); tree-sitter twin for
  the web-IDE, conformance-diffed. Written up in GRAMMAR_SPEC §9.

STILL OPEN (minors, redteam log only): F15 (`}` force-close preceding-NEWLINE
timing — reference check).

**F14 — RESOLVED (2026-07-13, Sonnet subagent).** `finish` missing `with:` and
`emboss`/`engrave` missing `depth:` were already PARSE errors (parser.py
`parse_finish`/`parse_relief`), but collapsed into the generic `E-PARSE`/`E-DELIM`
bucket. Added named codes `E-FINISH-NOWITH` / `E-RELIEF-NODEPTH` (HARD set,
severity=error) with "add `with:`/`depth:`" steers, dispatched in `check_text`'s
parse-error handler; 3 NEG + 2 POS conformance tests (suite 462→467 green). Code
change on the CURRENT parser (not a freeze-only item). Files: parser.py (message
steers), checker.py (codes + dispatch), run_tests.py (tests).

**F17 — RESOLVED: forbid (Alex, 2026-07-13).** The 13 cond-3 continuation words
(clause words `on of along from over in as reversed flip with` + word-operator
aliases `union intersect difference`) are now **reserved as binding names**
(E-BIND) — a second reserved tier alongside the 15 statement keywords (§1.4).
Rationale: a line-initial occurrence has a fixed grammatical meaning (continues
the previous line) a binding can't override, so binding one would be
layout-dependent; and none is a good identifier. They keep their contextual
clause/operator meaning. Spec-text (frozen surface); expected zero corpus
fallout (§7.11 sweep at freeze). `boundary`/`empty` are NOT cond-3 and stay
bindable-with-W-SHADOW.
