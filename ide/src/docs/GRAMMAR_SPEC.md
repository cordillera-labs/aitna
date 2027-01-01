# Aitna Grammar Specification — POST-FREEZE TARGET (DRAFT r7)

> **STATUS: DRAFT r7 (2026-07-14) — `|>` re-seated as the loosest binary
> operator above `..` (Alex): every infix chain on either side binds before
> the pipe, so `a ∪ b |> f` pipes the WHOLE union. Rationale: corpus
> evidence showed the old tight binding mis-parsed whole-chain intent
> SILENTLY (three shipped files carried the bug undetected — the natural
> "union these, then transform" reading split off the last operand), while
> the loose binding's failure mode — an unparenthesized piped operand puts
> the trailing chain inside the pipe's RHS — is rejected LOUDLY by the
> checker (E-ARG/E-SORT). All six freeze validators re-run green; 213/218
> corpus files parse identically, 2 re-parenthesized (semantics preserved),
> 3 now mean what their authors intended. Ladder change in §4.**
> **STATUS (prior): DRAFT r6 (2026-07-13) — red-team rounds 1–6 applied; B1 + F12
> ratified and the adjacency/greedy laws FORMALIZED for parser generation
> (Alex, 2026-07-13).** The grammar is now specified as a **PEG over a token
> stream that carries the adjacency and contextual-word distinctions as
> distinct terminals** (`IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK`,
> `EMPTY_LIT`) — so the previously prose-only
> disambiguations (glued call/subscript, the `empty` word rule,
> the blind-greedy coord/animate laws) are now grammar/lexer facts a
> generator can consume directly, not side conditions. This is the
> **Category-C resolution (§9)**: the spec is the input to an auto-generated
> parser (validated by the PEG spikes in `grammar_freeze/`), which may
> itself be the shipped parser subject to performance.
> **B1** (`a @ 1..2..3` and bare `1..2..3`): ratified **permissive parse +
> checker reject** — `..` is syntactically left-associative and the checker
> rejects a `Range`-left-operand `..` (E-RANGE-CHAIN), so recursive-descent
> and a GLR/tree-sitter twin accept the same tree (no error-forcing greed).
> **F12**: the typed empty literal is `empty(Solid)` (parenthesized), folding
> into the parenthesized-calls batch and removing the last juxtaposition from
> `atom`.
> r5 folded a cold external review (GRAMMAR_SPEC_REDTEAM.md "Round 5"/"Round
> 6"): block-initial `result` = marker (`expr_no_initial_result`), glued-`[`
> under the prefix-word priority, NFC scoped to identifier lexemes,
> `NEWLINE*`-frame ownership, horizontal-whitespace / line-ending / BOM and
> Unicode-version pinning.
> **STATUS (prior): DRAFT r4 (2026-07-14) — red-team rounds 1–3 applied.**
> Round 3 (single deep reviewer vs r3) reconciled two colliding r2 repairs
> (the coord ladder now bottoms in `operand`), closed the `-`-initial
> animate silent-reparse seam (bare domains require `..`), pinned the two
> greedy laws as blind-greedy with checker-level slot rules, made the
> bracket recovery rule total, and recorded ride-alongs. r4 also adds the
> **first-class Range** decision (Alex, 2026-07-14): Range is a value
> sort with endpoint-wise arithmetic; `..` stays the loosest operator
> (endpoint arithmetic like `0..π/2` is untouched); `Range .. scalar` is
> nonsense, which is WHY `1..2..3` and a residual `..` after an
> @-coordinate are parse errors. Findings log: `GRAMMAR_SPEC_REDTEAM.md`.
> This describes the language **after** the mandatory freeze batch
> (`DEFERRED.md` "Aitna Rust core", memory `aitna-rust-core-plan`):
> parenthesized expression calls · `rest:` DOF clause · the logical-line rule ·
> namespace law · `.axis`/`frame(<axis>)` · `√` as a prefix operator ·
> `#` comments · UAX-31 identifiers.
> It does NOT describe the current Python parser; §7 lists the delta.
>
> Red-team round 1 (four adversarial lenses, findings + corpus counts in
> `GRAMMAR_SPEC_REDTEAM.md`) resolved all §8 questions and fixed four
> blockers: `{}` is now newline-transparent, LABEL fuses to `IDENT ':'` in
> declaration positions, `@`-coordinates are a restricted production, and
> identifiers are unicode by class. Comment syntax moved `--` → `#`
> (decided 2026-07-13: a comment opener must not be built from an
> expression operator).
>
> Execution plan: migration codemod targets this document → a tree-sitter
> grammar is derived from it (corpus-tested, the executable twin) → the
> Rust parser implements it, conformance-diffed against the Python parser
> over the migrated corpus (the parser analog of the rigmath golden
> vectors).
>
> Notation: W3C-style EBNF. `::=` defines; `|` alternates; `?` optional;
> `*`/`+` repetition; `(…)` groups; terminals in single quotes; token
> classes in CAPS. All rules operate on the token stream of §1 (after
> logical-line assembly), never on raw characters.

---

## 1. Lexical structure

### 1.1 Source

UTF-8 text. Identifiers are unicode by class (§1.3). The operator symbols
have ASCII twins (policy: memory `aitna-unicode-policy`): `∅`/`empty`, and a function for each
operator: `∪`/`union(a, b)`, `∩`/`intersect(a, b)`, `∖`/`difference(a, b)`, `∂`/`boundary(a)`
(§3.6), `√`/`sqrt(…)`, `°`/`deg(…)` and `◌`/`turns(…)`. No word is an infix or a prefix
operator. The named constants `π`/`pi`, `τ`/`tau`, `ℯ`/`euler`, `φ`/`phi`,
`ϖ`/`varpi` are **ordinary identifiers** resolved in CONSTS — they need no
lexical special case (see §1.3, identifiers law).

**Whitespace, line endings, BOM** (red-team r5/F10 — pinned so gluedness and
line-termination are implementation-independent):

- **Horizontal whitespace** skipped between tokens is exactly ASCII space
  `U+0020` and tab `U+0009`. No other Unicode space (NBSP `U+00A0`, form feed
  `U+000C`, vertical tab, `U+2000…` etc.) is whitespace outside strings/comments
  — a stray one is a lexical error. (This keeps the glued-`(`/`[`/`%`/LABEL-colon
  adjacency rules of §3.6 exact: only a `U+0020`/`U+0009` gap un-glues.)
- A **physical newline** is `LF` (`U+000A`) or `CRLF` (`U+000D U+000A`), each one
  physical newline for the logical-line rule (§1.6). A bare `CR` not followed by `LF` is a
  lexical error (no silent classic-Mac line ending).
- A single **BOM** (`U+FEFF`) at the start of the file is permitted and skipped;
  a `U+FEFF` anywhere else is a lexical error (never zero-width whitespace).

**Unicode version pin** (red-team r5/F11): the UAX-31 `XID_Start`/`XID_Continue`
tables (§1.3) and the NFC normalization data (§1.1/F3) are pinned to a **single
Unicode version embedded by every implementation** — target **Unicode 16.0** at
freeze — so a codepoint's identifier-legality and normalization are identical
across the tree-sitter twin, the Rust parser, and the reference (whose
runtime-provided tables are conformance-checked against the pinned version, with
table-version tests in the corpus). Without the pin, a codepoint added in a newer
release (e.g. `U+1C89`, Unicode 16.0) is an identifier start in one implementation
and unassigned in another.

### 1.2 Comments

`#` begins a comment that runs to end of line. It is the only comment form.
Comments are recognized **outside string literals only**. Suppression
directives (`# aitna-ignore: …`) are comments with meaning to the
*diagnostic* layer only; the grammar does not see them.

> Decided 2026-07-13 (red-team M3): the previous `--` opener was built from
> the subtraction operator, so `h --0.3` silently truncated an expression
> into a comment. `#` is not a token of the language and can never legally
> abut an expression — comment start is unambiguous with zero extra rules
> (and it matches the dominant author prior). Migration: §7.3.

### 1.3 Tokens

```
NEWLINE   end of a LOGICAL line (§1.6) — a statement terminator
IDENT     an XID_Start character or '_' followed by XID_Continue*, where
          the first character is NOT an ASCII uppercase letter.
          Names, heads, keywords. `π`, `τ`, `θ`, `Δh`, `radius` are IDENTs.
SORT      an ASCII uppercase letter [A-Z] followed by XID_Continue*:
          sort/type names ONLY (Solid, Surface, Path, Frame, Axis, …)
NUM       ([0-9]+ ('.' [0-9]+)? | '.' [0-9]+) ([eE] [+-]? [0-9]+)? '%'?
          — the exponent and the '%' are GLUED. `1e-05` is the same exact
          number as `0.00001`. The exponent goes from -300 to 300; one that
          is larger, has no digits (`1e`, `1e-`) or has a point (`1e2.5`) is
          a lexical error. A longer name after the digits is no exponent:
          `1ease` is NUM IDENT. The '%' is the ratio suffix (20% = 0.2). NO
          trailing dot (`1.` is a lexical error — zero corpus uses). '..'
          never folds into a NUM (it is the range operator), so `1..5` is
          NUM .. NUM.
STR       "…" or '…' — single-line, no escape sequences (import paths,
          image data). A string cannot span a newline.
LABEL     IDENT immediately followed by a GLUED ':' (no space): a named-
          argument / clause label ('height:', 'to:'). A SPACED ':' is the
          annotation colon, a separate symbol token. '::' never forms a
          LABEL (the pair is reserved for tooling ids and is not a token
          of the language).
IMMEDIATE_LPAREN / IMMEDIATE_LBRACK
          a '(' / '[' GLUED to the preceding token (no whitespace and no
          NEWLINE since it): the call-argument and subscript openers
          (§3.6/§3.7). Formalizes the glued-postfix law as a terminal
          (Category-C, 2026-07-13).
LPAREN / LBRACK
          a '(' / '[' that is NOT glued — preceded by whitespace, a NEWLINE,
          an operator, a comma, a label, or the start of input: the
          grouping/vector and list-literal openers.
EMPTY_LIT
          the word `empty` (the ∅ twin, §1.4) — emitted for the lexeme
          unconditionally, so the typed-empty rule `empty(Solid)` is
          grammatical; a user `empty` binding warns (W-SHADOW) but the word
          still reads as the literal.
UNIT      one of:  °  ◌  — the postfix angle units, U+00B0 (degrees) and
          U+25CC (turns). Each is exactly ONE code point.
IMMEDIATE_UNIT
          a UNIT GLUED to the preceding token (no whitespace and no NEWLINE
          since it). The grammar takes only this form (§3.6).
PREFIX_MINUS
          a '-' GLUED to the token after it (no whitespace, no comment and no
          NEWLINE between them). A prefix minus needs this form (§3.6). An
          infix '-' takes each form.
SYM       one of:  |>  ..  ->  <=  >=  ==  !=  ∪  ∩  ∖  ∂  ∅  √  •
                   ) ] { } , : * / + - < > = @ .
          ( and [ are NOT bare SYM: they always tokenize as the
          (IMMEDIATE_)LPAREN / (IMMEDIATE_)LBRACK terminals above.
EOF       end of input — a synthetic terminal the parser matches to close
          `program` (§2). Not produced from source text; emitted once.
```

Lexical laws:

- **Identifiers are UAX #31.** The identifier class is `XID_Start`/
  `XID_Continue` (plus `_`), with two carve-outs: `U+00B7 ·` and
  `U+0387 ·` are excluded from XID_Continue (they are XID-legal by
  default, which would let `a·b` lex as ONE identifier; here a bare `·`
  outside comments/strings is a lexical error — `•` is the reserved
  dot-product symbol). **IDENT / SORT / LABEL lexemes are NFC-normalized
  at lex time** (red-team r5/F3 — NOT the whole source: STR contents and
  comment text are preserved byte-for-byte, or an import path / embedded
  datum whose name is in decomposed form would be silently recomposed into
  a *different* string, a silent mutation the freeze forbids). NFC applies
  for BOTH identity and classification: SORT/IDENT classification runs on
  the normalized form (so a combining-sequence capital classifies the same
  as its composed spelling); LABEL identity and the rule-A cond-3 scan use
  the same normalized names. Deliberate divergence from Python: Python normalizes
  identifiers with NFKC, which folds `ℯ` (U+212F) to `e` — that would
  destroy the ℯ/`euler`-vs-bare-`e` distinction. Aitna uses NFC; do not
  "align" this with Python later. The operator codepoints (`∂ √ ∪ ∩ ∖ ∅
  •`) are symbol-category and not XID_Start, so the class excludes them
  automatically — `√θ` is operator-then-identifier with no extra rule.
  (A W-CONFUSABLE homoglyph lint slot is reserved; not part of the
  grammar.)
- **Capitalization is lexical class — ASCII only.** A SORT begins with an
  ASCII `[A-Z]`; **every other letter starts an IDENT**, including
  non-ASCII capitals (`Δh` is a user name, not a sort). Sorts are
  language-defined names and all ASCII; user names get full unicode.
  *(Decided 2026-07-13; replaces the old `isupper()` rule.)*
- **`%` glues.** A `%` immediately following the final digit of a NUM is
  that literal's ratio suffix. A `%` anywhere else is a lexical error
  steering to `mod(x, n)`. There is no infix modulo. *(Decided permanent,
  2026-07-12.)*
- **An angle unit is its own token.** `°` and `◌` are postfix operators of the
  grammar (§3.6), not a part of the NUM token as `%` is, because a unit also
  follows a parenthesized expression: `(1/7)◌`. A unit glues to its operand.
  *(Ratified 2026-10-20, DECISIONS Q6.)*
- **A stray combining mark is a lexical error.** No token takes a combining
  mark outside an identifier. A font draws a dotted circle under a mark that
  has no base character, so the screen can show a `◌` that the source does not
  hold. The error message for a mark at the start of the file or after
  whitespace says this.
- **Labels glue, and fuse in declaration positions.** `name:` with no
  space is a LABEL; `name :` is an IDENT followed by the annotation colon.
  In **declaration positions** (`param`/`let`/`fn` params/closure params/
  the DOF clause) a LABEL token satisfies `binding_name ':'` — the grammar
  writes this as `labeled_name ::= LABEL | IDENT ':'` (§3.1) — so the
  universal glued corpus style (`let r: Solid`) and the spaced form are
  equivalent there. Everywhere else the two spellings remain distinct
  (labels are atoms, annotations are punctuation).
- **Maximal munch.** Tokenization is longest-match (with the stated NUM
  exception for `..`). Consequence: in a choice set, `<3,4,6>= 4` lexes
  `>=` and does not close the set — the space before `=` is required (the
  parse error steers).
- **Three or more consecutive dots are a lexical error.** With trailing-dot
  NUMs banned and leading-dot NUMs legal, `1...5` would otherwise silently
  lex as `1 .. .5` — the *reversed* range (Ruby/Swift `...` muscle memory,
  same footgun family as the retired `--` comment). Spaced `.. .5` stays
  legal.
- **`::` lexes as two annotation colons.** The pair never forms a LABEL
  and is not a token; `a::b` lexes IDENT `:` `:` IDENT — a guaranteed,
  loud downstream parse error (the spelling stays reserved for tooling
  ids).
- **`•` is reserved** (lexes as a symbol, no grammar rule consumes it) for
  a future dot product.
- **Glued `(`/`[` are distinct terminals** (Category-C formalization,
  2026-07-13). A `(` or `[` with no whitespace and no NEWLINE since the
  previous token lexes as `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK`; otherwise as
  `LPAREN`/`LBRACK`. This makes the call/subscript-vs-grouping/list decision a
  terminal the CFG branches on (§3.6/§3.7), not a `Tok.ws` side lookup — the
  reference's adjacency bit, tree-sitter's `token.immediate`, and the Rust
  lexer's glued-open flag all realize the SAME two-terminal split. `call_args`
  and `subscript` require the IMMEDIATE form; atom-position grouping/list take
  either.
- **`empty` is a contextual terminal** (Category-C formalization). The lexer emits
  `EMPTY_LIT` for the lexeme `empty`, the way a tree-sitter external scanner resolves a
  contextual keyword. This keeps the parser free of symbol-table feedback (§6).

### 1.4 Reserved words (namespace law, decided 2026-07-12; F17 folded 2026-07-13)

Three sets of words are **reserved as binding names** — declaring one (as a
`value_def`, `let`, `part`/`anchor`/`surface`, `param`, `fn`, or parameter
name) is an **E-BIND** error. No set is reserved as an argument *label*,
and each of the first two keeps its role in expression/operator/clause position — where a word
would be a bare reference it fails at name resolution with a specific steer,
not a raw parse error.

1. The structural **statement keywords** and block delimiters:

```
shape  part  let  fn  param  anchor  surface  joint  attach  finish  break
animate  emboss  engrave  emit  import  where  result
```

2. The **line-initial continuation words** — the logical-line rule's cond-3 set (§1.6): the
   clause words `on of along from over in as reversed flip with` (10 total). Forbidden as
   binding names because a line-initial occurrence has a FIXED grammatical
   meaning — it continues the previous logical line (§1.6) — that a binding
   cannot override, so a value named `on` would be *layout-dependent* (silently
   glued onto the preceding line depending on what came before it). Forbidding
   them removes that wart (F17, decided 2026-07-13); none is a good identifier
   anyway, and the corpus binds none of them (sweep confirms at freeze). They
   keep their contextual clause meaning unchanged.

3. The words of the language that **no kernel builds yet** (`vocab.py::UNBUILT`): today
   `superfrustum` and `mesh`. A use is `E-UNBUILT`. The name `superfrustum` stays free for
   the construct, so a program cannot take it. A program can bind `mesh` as a value.

Everything else — operation heads (`cyl`, `hull`, `sweep`, …), constants
(`pi`, `tau`, …), joint kinds (`hinge`, `spin`, `slide`, `travel`), the
words of the operators (`union`, `intersect`, `difference`, `boundary`), `empty`, and enum words (`x`, `y`, `z`, easing
names, anim modes) — is **unreserved**. These contextual words have their
special meaning only in the grammatical positions given below and are ordinary
IDENTs everywhere else; a user binding shadows any unreserved word within its
scope (declared-wins; the W-SHADOW/W-NAME-CONST/I-LABEL-NAME lints apply style
pressure but never block) — with one exception for operation heads, below.

**A callable binding may not take a head's name** (`E-SHADOW-HEAD`, RATIFIED by
Alex 2026-10-21). The callable binding forms are a `fn` at any scope, a file-scope
`shape`, a `let` whose value is a fn, and a fn or closure parameter that receives
a fn. Each is an error at its binding site when its name is an operation head
(`vocab.OPERATOR_HEADS`, `sem.rs::OPERATOR_HEADS`). Both evaluators refuse the
same bindings, so a call `h(…)` and a pipe `x |> h` always mean the built-in. The
rule fires in an imported module too, where it reaches the importer as
`E-IMPORT`. A `part`, `let` of a value, param, anchor, surface, joint, joint DOF
or import alias is not callable: it keeps the head's name, with no diagnostic, and
a call `h(…)` in its scope is still the built-in. This holds for `cap`/`caps`
too: `cap … on X` is the selector beside a `part cap`. The one position where a
bound head word is the binding is the operand of `faces from h(normal: …)` (or
`axis:`): that operand is the NAME `h` with a face filter, for every head.

One fixed word rule stays **symbol-blind** (it fires binding or no binding, and it warns
W-SHADOW at a binding site; the word is not cond-3, so it remains bindable):

- The word `empty` in atom position always reads as the empty literal
  (`EMPTY_LIT`; it takes an optional parenthesized sort — `empty(Solid)`, F12),
  because resolving it by lookup would need the symbol-table feedback §6
  forbids.

A third word rule is symbol-blind in one position (RATIFIED by Alex
2026-10-21): an **easing-family word** (`linear`, `sine`, `quad`, … and its
`.in`/`.out`/`.inOut` view) at an **Ease position** always names its curve. The
Ease positions are the root of an `animate … ease:` value and, inside it, the
base of a variant view, the Ease operand of `reverse`/`remap`/`clamp`/
`smoothstep` (the first argument), both operands of `then`, and the subject of a
pipe into one of the three maps. A `let` hop is not an Ease position: `ease: tame`
reads the binding `tame`, and its value scopes as usual. A binding of an easing
word stays legal; when one is in scope at an Ease position, `W-EASE-WORD` names
it, because the word does not read it there. `easing.py::ease_position_words`
and `anim.rs::ease_position_words` hold the walk.

Reserved words remain derivable as `atom ::= IDENT` in **expression**
position (only *declaring* them is reserved): `f(shape)` parses and fails
at name resolution with the E-BIND-style steer — keeping the diagnosis
loud and specific rather than a raw parse error.

> Forward-compatibility guarantee: because heads are unreserved, adding a
> new builtin can never break a program at the PARSE. It can break one at the
> CHECK: a `fn` or `shape` named like the new head becomes `E-SHADOW-HEAD`.
> A release that adds a head adds it to `OPERATOR_HEADS` and sweeps the corpus
> for a callable of that name.

### 1.5 The `x`/`y`/`z` enum positions

`x`, `y`, `z` are ordinary identifiers. In the specific labeled positions
that consume an axis *name* (`mirror(axis: x)`, and any future axis-enum
argument), they are read as enum constants of that argument, not as
references. *(Decided: the global special-case retires; the enum reading is
scoped to the consuming argument position.)*

### 1.6 Logical lines — the logical-line rule (formerly "rule A"; decided 2026-07-12; completed at red-team r1)

The lexer keeps a **stack of all three** bracket families, but only an
innermost `(` or `[` **suppresses** newlines; `{ }` is
**newline-transparent** — a `{` pushes a *newline-significant* frame (so a
block nested in parens, `fn f() = ({ … })`, keeps its statement separators,
cond 1). Braces delimit statement bodies (`shape { … }`, closures, blocks),
and newlines inside them separate the statements/locals of the body.
*(Red-team B1: counting `{}` as newline-**suppressing** contradicted every
NEWLINE-separated body production; but `{` must still be on the stack so an
innermost brace overrides an outer paren — r5/F6.)*

A physical newline produces a `NEWLINE` token **unless** a continuation
context holds, in which case it is whitespace:

1. the **innermost unclosed bracket** is a `(` or `[` (bracket context is a
   stack: `{` pushes a newline-significant context, so a multi-line block
   nested inside parens — `fn f() = ({ … })` — keeps its statement
   separators), or
2. the last token on the line is a binary operator — `+ - * / .. @`,
   `<= >= == !=`, `∪ ∩ ∖` — or `|>`, `=`, `->`, `,`, the annotation colon `:`
   (spaced — no statement can end with one), or **any LABEL**.
   Carve-out: a trailing bare `<` or `>` does **not** continue (they
   open/close choice sets; wrap a comparison after its operand instead).
3. the first token of the **immediately next physical line** is `|>`,
   `->`, `.`, `=`, a binary operator from the cond-2 set, **any LABEL**, or a bare clause word:
   `on  of  along  from  over  in  as  reversed  flip  with`.

Policies (all decided at red-team r1):

- **Locality.** Cond 3 examines only the immediately next physical line
  (after stripping its comment). For cond 2, "the line" is the physical
  line just ended; a physical line whose post-comment token stream is
  empty satisfies **no** cond-2/cond-3 continuation — so a blank or
  comment-only line defeats operator-continuation and terminates the
  statement, even mid-expression after a trailing operator, **provided
  cond 1 does not hold** (inside an unclosed `(`/`[` the innermost-bracket
  rule still suppresses the newline — a blank line does not break out of an
  open paren group; r5/F16). There are no retroactive joins across gaps.
- **Comments are invisible to the logical-line rule.** The "last token on the line" is
  computed on the post-comment token stream (a trailing `# …` does not
  hide or become the line's last token).
- **The logical-line rule is lexical and shadow-proof.** The token lists above are fixed;
  no binding changes them (see §1.4). The bare cond-3 continuation words are
  additionally **unbindable** (E-BIND, §1.4/F17), so no binding can even
  collide with them. "Any LABEL" is safe because no statement production
  begins with a LABEL, and it keeps the list closed under future clause labels
  (`rest:`, `period:`, `rate:`, `ease:`, named arguments) with no sync
  obligation.

Consecutive NEWLINEs collapse to one (normatively: the lexer emits at
most one NEWLINE per gap; the grammar's `NEWLINE+` is belt-and-braces).
A NEWLINE terminates the current statement. There are no semicolons, and
no two statements share a physical line.

**Error recovery (normative — the lexer twin must match it, stated as a
total rule):** a closing bracket that does not match the innermost open
frame is a lexical error and **pops nothing** — with the single exception
of `}`, which pops (force-closing) every `(`/`[` frame down to the
nearest open `{` and closes it, or down to the empty stack when no `{` is
open. Force-closed frames emit **no synthetic closer tokens**; the `}`
itself (and, when the resulting depth permits it, a preceding NEWLINE)
is emitted normally. So a stray `(` glues everything up to the next `}`
into one logical line, and statement boundaries resume from that brace
onward instead of the rest of the file silently re-tokenizing. `(`/`[`
frames still open at EOF are reported at the opener (the §3.8 precedent).
These cases are part of the lexer-equivalence corpus (§6 item 1).

> This retires the pre-freeze heuristics entirely: statement keywords are no
> longer parser stop-words, the `IDENT =` lookahead is gone, and whitespace
> around `-` carries no meaning (see §3.6).

### 1.7 Depth limits (AF-146, 2026-12-28)

A front end refuses a program over either limit with `E-PARSE`, before it builds a
tree. The message states the depth and the limit, and the location is the first token
over the limit.

| Limit | Value | What counts |
|---|---|---|
| open brackets | 64 | the `(`, `[` and `{` that are open at one token |
| operators | 500 | the greatest operator depth of one expression |

The **operator depth** of a stretch of tokens between two separators (`,` or a `NEWLINE`)
is the number of its operators plus the depth of its deepest operand. An operator is each
operator token of §1.3 except `:` and `=`, and each of the words `of`, `on`, `along`,
`from` and `with`. In the call form of a
boolean (§3.6) each `,` is an operator too, because `union(a, b, c)` is `(a ∪ b) ∪ c`. A bracket pair adds one
level to its operand, plus the depth of what it holds, and each further pair on the same
operand adds one more. So the depth is an upper bound of the depth of the tree.

Every pass over a tree recurses once per level, so a front end without a limit ends with
a stack overflow. The deepest corpus program has 12 open brackets and 24 operators.
Both kernels must run each pass on a program AT both limits.

---

## 2. Compilation units

```
program        ::= NEWLINE* (toplevel (NEWLINE+ toplevel)*)? NEWLINE* EOF
                                       (* empty/comment-only files parse —
                                          the web IDE's first buffer state *)

toplevel       ::= import_stmt
                 | fn_def
                 | let_def
                 | shape_def
                 | value_def                 (* name = expr — a top-level let *)

import_stmt    ::= 'import' 'std'? STR ('as' IDENT)?       (* 'std' only here: the word is
                                                               no keyword (op-sem §4.1) *)
shape_def      ::= IDENT '=' 'shape' '{' shape_body '}'
value_def      ::= IDENT '=' expr
```

Bare top-level expressions (the pre-freeze `ExprStmt`) are **retired** —
zero corpus uses (§7.10).

---

## 3. Shape bodies and statements

```
shape_body     ::= NEWLINE* (shape_stmt (NEWLINE+ shape_stmt)*)? NEWLINE*

shape_stmt     ::= param_stmt | where_stmt | animate_stmt | clip_stmt | sequence_stmt | rangeset_stmt | loadout_stmt
                 | let_def   | fn_def
                 | part_stmt | anchor_stmt | surface_stmt
                 | joint_stmt | attach_stmt
                 | finish_stmt | break_stmt | relief_stmt | emit_stmt
```

### 3.1 Declarations

```
labeled_name   ::= LABEL | IDENT ':'          (* the §1.3 fusion law:
                                                 `x:` ≡ `x :` when declaring *)

param_stmt     ::= 'param' labeled_name kind_name
                   ('in' domain)? ('=' expr)?
kind_name      ::= IDENT | SORT                (* distance, angle, ratio, count, … —
                                                  sort names are case-insensitive, so
                                                  `param r: Distance` is legal *)
domain         ::= range
                 | '<' add_expr (',' add_expr)* '>'      (* choice set *)

let_def        ::= 'let' (labeled_name sort_ann | binding_name) '=' expr
fn_def         ::= 'fn' IDENT '(' fn_params? ')' (':' sort_ann)? '=' fn_body
fn_params      ::= fn_param (',' fn_param)*
fn_param       ::= (labeled_name sort_ann | binding_name) ('=' expr)?
fn_body        ::= '{' block_body '}' | expr

part_stmt      ::= 'part'    IDENT '=' expr
anchor_stmt    ::= 'anchor'  IDENT '=' expr
surface_stmt   ::= 'surface' IDENT '=' expr

binding_name   ::= IDENT                      (* not a reserved word, §1.4 *)
sort_ann       ::= SORT | IDENT               (* Solid, Frame, Material, distance… *)

where_stmt     ::= 'where' expr
```

Alternative priority: in `fn_body`, a `{` **always** begins a block body —
a fn that returns a closure value parenthesizes it (`fn f() = ({ … })`).

The `expr` of a `fn_param` is the default value of the param. It ends at the `,` or the `)` of the
list. Meaning: operational semantics §4.3.

A **pick** is a `param_stmt` whose `kind_name` is `Material`, `Vec3`, `Solid` or `Shape` (no
new syntax: `kind_name` admits a SORT and the choice set admits expressions). The checker, not
the grammar, asks for the choice set, the default, and a name for each option: an option is an
`IDENT`, a member `a.b`, or a call. Its NAME is its text with one space after each `,` and `:`,
so `rod( 2,h:3 )` has the name `rod(2, h: 3)`. Meaning: operational semantics §4.2.

Note: `param x: kind = default` keeps `=` for its default — a param has no
coupled form, so no pun arises. The DOF clause is the only place `=` was
ambiguous, and it changes (§3.4).

### 3.2 Animation

```
animate_stmt   ::= 'animate' axis_name anim_item*
axis_name      ::= IDENT ( '.' IDENT )*      # `lift`, or `left.swing`: a joint of the shape in the part `left`
anim_item      ::= anim_mode
                 | 'over' range
                 | bare_range                       (* start-set restricted, below *)
                 | 'period:' postfix_or_block
                 | 'rate:'   postfix_or_block
                 | 'ease:'   postfix_or_block
anim_mode      ::= 'loop' | 'pingpong' | 'once'
bare_range     ::= bare_dom_add '..' add_expr        (* '..' MANDATORY; the
                                                        FIRST endpoint's lead
                                                        token is restricted so
                                                        ordered choice picks
                                                        bare_range only on a
                                                        NUM/-/√ lead *)
bare_dom_add   ::= bare_dom_mul (('+' | '-') mul_expr)*
bare_dom_mul   ::= bare_dom_un  (('*' | '/') at_expr)*
bare_dom_un    ::= PREFIX_MINUS unary | '√' unary | NUM postfix_op*
                                            (* the leading atom of a BARE
                                               animate domain is exactly
                                               NUM / '-' / '√'; an IDENT- or
                                               paren-initial domain requires
                                               explicit `over`. Only the FIRST
                                               token is restricted — every
                                               endpoint/term after it is a full
                                               expression. This factors the
                                               §3.2 start-set INTO the grammar
                                               (Category-C, 2026-07-13). *)
postfix_or_block ::= closure | operand
```

```
clip_stmt      ::= 'clip' IDENT '=' '{' NEWLINE*
                   animate_stmt (NEWLINE+ animate_stmt)* NEWLINE* '}'
```

**`clip` is not a reserved word** (§1.4): it starts a statement only at the start of a line of a shape
body, before an IDENT. `part clip = …` stays legal. The block holds `animate` statements only, and at
least one. In the AST the body of a shape stays FLAT: each line of the block is an `animate_stmt` of the
body that also has the name of its clip. `clip NAME {`, an empty block and any other statement in the
block are `E-PARSE`, and the message gives the form. Meaning: operational semantics §9.3.1.

```
sequence_stmt  ::= 'sequence' IDENT '=' '[' step (',' step)* ','? ']'
step           ::= IDENT | '{' NEWLINE* animate_stmt (NEWLINE+ animate_stmt)* NEWLINE* '}'
```

**`sequence` is not a reserved word** either: it starts a statement at the start of a line of a shape body,
before an IDENT. In the AST the lines of a step with no name stand in the body before the statement, and their
clip has the name `step K of NAME`, which no source can write. Meaning: operational semantics §9.3.3.

```
rangeset_stmt  ::= 'rangeset' IDENT '=' '[' rangeset_axis (',' rangeset_axis)* ','? ']'
rangeset_axis  ::= axis_name ( 'over' range | '=' expr )?
```

**`rangeset` is not a reserved word** either: it starts a statement at the start of a line of a shape body, before
an IDENT. An empty list and an entry that does not start with a name are `E-PARSE`. Meaning: operational
semantics §9.3.2.

```
loadout_stmt   ::= 'loadout' IDENT '=' '[' rangeset_axis (',' rangeset_axis)* ','? ']'
```

**`loadout` is not a reserved word** either. Its list has the form of a `rangeset`, so that the parsers have one rule. An entry with
no value, or with `over`, parses, and the checker refuses it (`E-ARG`). Meaning: operational semantics §4.4.

Items may appear in any order. `'over' range` and `bare_range` fill the
**same** (domain) slot; slot-uniqueness ("each slot at most once") is a
**checker rule** (E-ANIM-DUP), not a parse rule — duplicate slots parse
and fail loudly at check. (The order freedom is deliberate — agents
shouldn't memorize a slot order.)

Disambiguation (now GRAMMATICAL, symbol-blind): in item position, `loop`,
`pingpong`, `once` always read as modes; a **bare** (over-less) range item
must begin with `NUM`, `√`, or `-` — an identifier-initial or paren-initial
domain requires the explicit `over`. This start-set is factored into the
grammar as `bare_dom_add`/`bare_dom_mul`/`bare_dom_un` above (Category-C,
2026-07-13), so PEG ordered choice selects `bare_range` only on a NUM/-/√
lead rather than by a prose lexical rule. *(Promotes the pre-freeze parser's
unstated start-set rule to grammar; `(` was removed at red-team r2 and the
mandatory `..` was added at r3: without it, `rate: base - trim` silently
split into rate `base` + bare domain `-trim` — the same spaced-token reparse
mechanism as the `(` case. A scalar "domain" was never meaningful;
`-0.5..0.5` still works bare, and an expression-valued domain is spelled
`over r`.)* **Longest-extent law (PEG-greedy):** each anim item consumes the
maximal token span it can derive — this is the greedy `*`/`?` of the
productions under PEG semantics (§9), *not a separate prose tie-break*.
`animate j over 1 - 2..3` is one domain item `(1-2)..3`; `animate j over
0..1 - 2..3` takes the maximal range `0..(1-2)` and the leftover `..3` has
no complete parse — a **parse error** (never re-segmented to fit).
Conformance corpus carries both examples.

### 3.3 Relations: attach

```
attach_stmt    ::= 'attach' operand attach_clause*
attach_clause  ::= 'to:'   operand
                 | 'by:'   operand
                 | 'at:'   operand
                 | 'roll:' operand
                 | 'flip'
```

Clause operands — and every statement subject/operand position in
§§3.3–3.5 — are `operand` (§3.6): a postfix **without clause suffixes**.
An operand therefore can never capture the following clause or the
statement's own clause words; clause chains always attach left-to-right to
the statement (or call) head. An operand that is itself piped, composed, or
clause-bearing must be parenthesized — parens make it an atom, and inside
parens the full expression grammar (clauses included) is available.
*(Red-team M1; this is what makes clause boundaries actually delimited.)*

### 3.4 Relations: joints, and the DOF clause (`rest:` — decided 2026-07-12)

```
joint_stmt     ::= 'joint' IDENT '=' joint_kind operand
                   ('on' operand)? joint_clause* dof_clause?
joint_kind     ::= 'hinge' | 'spin' | 'slide' | 'travel'
joint_clause   ::= 'to:' operand | 'by:' operand | 'reversed'

dof_clause     ::= '->' (labeled_name dof_dom | IDENT '=' expr)
dof_dom        ::= kind_name ('in' domain)? ('rest:' expr)?   (* independent *)
                                            (* IDENT '=' expr — coupled *)
```

The joint subject is an `operand`, so in
`joint tilt = hinge head on pan to:head.tilt_ax` the `on pan` belongs to
the joint (parent clause), never to the subject as a chart clause — the
Q5 resolution (§8).

The default/coupling pun is unwritable: `=` after a domain does not parse.
Omitted `rest:` means the authored pose (0) and is legal **only when 0 lies
in the domain**; a 0-excluding domain requires an explicit `rest:`
(E-CONSTR names the bound nearest 0). A `rest:` expression must be constant
(param-referencing rests are E-DOF, steering to the coupled form).

Semantics preserved from today (desugar, not grammar): `spin` is a hinge
with DOF defaulting to `angle in 0..tau` and an auto-`loop` when nothing
animates it; `travel`'s independent DOF defaults to `ratio in 0..1`.

### 3.5 Appearance

```
finish_stmt    ::= 'finish' operand finish_clause*         (* with: required *)
finish_clause  ::= 'with:' operand | 'inside:' operand | 'uv:' IDENT

break_stmt     ::= 'break' operand 'with:' operand         (* a part, a list of parts, or `all`; then `fracture(…)` *)

relief_stmt    ::= ('emboss' | 'engrave') operand relief_clause*  (* depth: required *)
relief_clause  ::= 'depth:' operand | 'with:' operand

emit_stmt      ::= 'emit' expr           (* a list literal is just an expr *)
```

### 3.6 Expressions

Precedence, loosest → tightest (each rule left-associative unless noted):

```
expr           ::= range
range          ::= pipe_expr ('..' pipe_expr)*             (* left-associative;
                                                              chained '..' PARSES
                                                              as (a..b)..c — the
                                                              checker rejects a
                                                              Range-left '..'
                                                              (E-RANGE-CHAIN), B1 *)
pipe_expr      ::= or_expr ('|>' or_expr)*                 (* r7: loosest binary
                                                              above '..' — every
                                                              infix chain binds
                                                              before the pipe *)
or_expr        ::= and_expr (('∪' | '∖') and_expr)*
and_expr       ::= cmp_expr ('∩' cmp_expr)*
cmp_expr       ::= add_expr (('<'|'>'|'<='|'>='|'=='|'!=') add_expr)?
                                                            (* non-associative:
                                                               no chained comparisons *)
add_expr       ::= mul_expr (('+' | '-') mul_expr)*
mul_expr       ::= at_expr (('*' | '/') at_expr)*
at_expr        ::= unary ('@' at_coord)*
at_coord       ::= coord_add ('..' coord_add)*              (* a number, (u,v),
                                                               lo..hi, center;
                                                               greedy '..' binds
                                                               INTO the coord
                                                               (maximal-coord law),
                                                               chained '..' rejected
                                                               by the checker (B1) *)
coord_add      ::= coord_mul (('+' | '-') coord_mul)*
coord_mul      ::= operand (('*' | '/') operand)*
                                        (* operand already carries the prefix
                                           ops, clause-free — one derivation
                                           per coord; ∂ in a coordinate is
                                           grammatical (as today) and left to
                                           the checker's sort rules *)
unary          ::= PREFIX_MINUS unary
                 | '∂' unary
                 | '√' unary
                 | postfix
postfix        ::= atom postfix_op*
postfix_op     ::= call_args                                (* f(…) — IMMEDIATE_LPAREN *)
                 | subscript                                (* x[i] — IMMEDIATE_LBRACK *)
                 | '.' IDENT                                (* field / port read *)
                 | call_clause                              (* §3.7 *)
subscript      ::= IMMEDIATE_LBRACK expr ']'
operand        ::= (PREFIX_MINUS | '∂' | '√') operand
                 | atom (call_args | subscript | '.' IDENT)*
                                                            (* postfix WITHOUT clauses —
                                                               all clause/statement
                                                               operand positions. Prefix
                                                               ops are clause-free, so
                                                               roll: -0.25 / to: -a are
                                                               legal with no capture risk *)
atom           ::= NUM IMMEDIATE_UNIT? | STR | IDENT | SORT
                 | '∅' | empty_lit
                 | paren | list_lit | closure
                 | sign_call
sign_call      ::= ('union' | 'difference' | 'intersect') call_args
                                                            (* two or more positional
                                                               arguments *)
                 | 'boundary' call_args                     (* one positional argument *)
empty_lit      ::= EMPTY_LIT (IMMEDIATE_LPAREN SORT ')')?   (* bare `empty` = ∅ twin
                                                               (untyped); `empty(Solid)`
                                                               = typed empty — F12,
                                                               ratified 2026-07-13 *)

paren          ::= (LPAREN | IMMEDIATE_LPAREN) expr ')' IMMEDIATE_UNIT?
                 | (LPAREN | IMMEDIATE_LPAREN) expr (',' expr)+ ')'
                   (* atom position takes either opener — `-(x)` and `- (x)`
                      both group; only call_args REQUIRES IMMEDIATE_LPAREN.
                      one item = grouping; two+ = a vector literal (a,b,c).
                      Only a grouping takes a unit.
                      NO trailing comma — `(a,)` would blur the line *)
list_lit       ::= (LBRACK | IMMEDIATE_LBRACK) (expr (',' expr)* ','?)? ']'
                                                            (* trailing comma OK;
                                                               atom position takes
                                                               either — subscript
                                                               REQUIRES IMMEDIATE_LBRACK *)
```

**The call form of the operator signs** (ratified 2026-12-29). `union(a, b, …)` denotes
`a ∪ b ∪ …`, `difference(a, b, …)` denotes `a ∖ b ∖ …`, `intersect(a, b, …)` denotes
`a ∩ b ∩ …`, and `boundary(a)` denotes `∂ a`. A fold goes from the left. The form has no
meaning of its own: the parser lowers it to the tree of the sign, so the wire is equal and
every rule of the sign holds.

- **The words are function heads, and nothing else.** The infix forms `a union b`,
  `a difference b` and `a intersect b` and the prefix form `boundary a` retired with this
  rule. The parser rejects each one, and the message shows the two forms that stay: "write
  `union(a, b)` or `a ∪ b`". So each sign has one written twin, and it is a function.
- **A word starts no continuation** (§1.6). A line that starts or ends with `union` follows
  the rules of any other name.
- **The names are not reserved** (§1.4). A value can have one, as with each other head. A
  callable binding can not (`E-SHADOW-HEAD`), so `union(…)` always means the operator.
- **A pipe puts its left side first**, as for each other head: `body |> difference(hole)`
  is `body ∖ hole`, and `top |> boundary` is `∂ top`. The call must be the complete right
  side. In `body |> difference(hole) ∪ rib` the `∪` binds first, so the parser rejects it;
  the spelling is `(body |> difference(hole)) ∪ rib`.
- **The form is a value**, as `(a ∪ b)` is: it takes no clause and no second argument list.
- **The parser rejects** a form with a named argument, a boolean with fewer than two
  values, and a `boundary` with a count other than one. The left side of a pipe counts.
- **Each node of the fold has the source span of the whole form** (of the whole pipe, when
  a pipe supplies the first value), because a part of `union(a, b, c)` is no expression.

**The postfix angle units** (ratified 2026-10-20). `x°` denotes `deg(x)` and
`x◌` denotes `turns(x)`: degrees and full turns, in radians. The operand is a
NUM or a grouping. The unit is part of the `atom`, so it binds tighter than
every other operator: `-0.25◌` is `-(0.25◌)`, `√4°` is `√(4°)`, and `2*45°` is
`2*(45°)`. The parser rejects every other form:

- A spaced unit (`0.25 ◌`, `(1/7) ◌`). The message names the glued form.
- A unit on a name (`frac◌`). The message names `turns(frac)` and `(frac)◌`.
- A unit on a call, a field, a subscript, a vector, a list, or a value that has
  a unit (`45°°`).
- A unit with no operand, and an argument list glued to a unit (`45°(3)`).

A unit **inside a divisor** parses, and the checker rejects it (E-UNIT-DIV).
`1/7◌` is the complete tree `1/(7◌)`, with a value that no author means. The rule
covers a unit at any depth of the right operand of `/`: `1/(2 + 45°)` and
`1/cos(30°)` are errors too. The message names `(a/b)◌`, and it names the function
(`1/cos(deg(30))`) for a divisor that needs an angle.

`at_coord` deliberately does **not** re-enter the full expression ladder: the
coordinate after `@` is plain arithmetic, an explicit `lo..hi`, or a
parenthesized expression/vector (via `coord_mul → operand → paren`).
Pipes, comparisons, and unions to the right of `@` must be parenthesized.
**Coordinate greediness law (PEG-greedy):** to the right of `@`, arithmetic
and `..` bind INTO the coordinate — maximal coord: `a @ b * c` is `a @ (b*c)`;
`edge @ 0.3..0.7` is the sub-path range. This is the greedy `*`/`?` of
`at_coord`/`coord_add` under PEG semantics (§9), not a separate prose
tie-break. Applying an outer `* / + -` to an @-value requires parens:
`(a @ b) * c`.
**B1 — chained `..` (ratified 2026-07-13: permissive parse + checker
reject).** `a @ 1..2..3` and bare `1..2..3` both **parse** — `..` is
syntactically left-associative (`range`/`at_coord` use `('..' …)*`) so
`1..2..3` derives `(1..2)..3`. The **checker** rejects any `..` whose left
operand is already a `Range` (E-RANGE-CHAIN: a Range has no further endpoint;
`Range .. scalar` is nonsense). Both parsers — recursive-descent and a
GLR/tree-sitter twin — accept the same tree and the *shared* checker rejects
it, so there is no error-forcing greed where the two could diverge. This is
the reason B1 moved from a parse error to a checker rule; it **supersedes**
the r4 "does not parse" framing (which relied on `range`'s non-associativity
and left `a @ 1..2..3` derivable via the OUTER range rule anyway — the
EBNF-vs-prose contradiction the Round-6 review surfaced). §4's table rows
govern the operators *excluded* from coords — `|>`, comparisons, `∪ ∩ ∖` —
and parenthesized @-values. *(Red-team B3 + r2-F1 + r3-F5 + r6-B1.)*

Chained comparisons do not parse (`0.1 < r < 0.5` errors, steering: split
into two `where` statements). *(Red-team M7 — Python muscle memory would
otherwise silently compare a Bool to a NUM.)*

**Ranges are first-class values** (decided 2026-07-14; sort rules are
checker-level, like the Q1 coercion — the grammar above is unchanged).
`Range` is a value sort carrying its element kind (a distance-range, an
angle-range, …): `let dom = 0..π/2` binds one, and every range-consuming
position (`in` domains, `over`, `@ lo..hi`) accepts a Range-sorted
expression as well as a literal. Endpoint-wise arithmetic:

```
R + R,  R - R    →  (lo₁ ± lo₂)..(hi₁ ± hi₂)     (kinds must match)
R * k,  k * R    →  (lo·k)..(hi·k)               (k scalar; kind algebra
R / k            →  (lo/k)..(hi/k)                as for scalars)
```

Because `..` is the loosest operator (deliberately — endpoint arithmetic
like `0..tau/2` and `-r..r*2` is the every-program case), inline
range-on-range arithmetic parenthesizes its literals: `(0..1) - (2..3)`.
In practice the operands are named and no parens are needed — `dom - trim`
and `dom * 0.5` are plain `add_expr`/`mul_expr` on identifiers, sorted as
Range ops by the checker. The bare spelling `0..1 - 2..3` **parses** (as the
chained range `(0..(1-2))..3`) and the checker **rejects** it — E-RANGE-CHAIN,
the B1 rule — steering "parenthesize the ranges, or bind them to names".
(Pre-r6 this was described as a parse error via `range`'s non-associativity;
B1's ratified permissive-parse-plus-checker-reject keeps the grammar
unambiguous for the generated parser and makes RD and the GLR twin agree —
§9.) A whitespace rule (glued ops binding into endpoints, spaced ops acting
on ranges) was considered and REJECTED — it would reintroduce the silent
glued-vs-spaced `-` class the freeze exists to kill. A computed Range may be
reversed (lo > hi); it is a legal value, and the existing W-RANGE domain
checks fire where it is consumed.

Whitespace notes (the *only* two that remain, both at the token level):

- **What a value takes.** `postfix ::= atom postfix_op*` is generic, and three
  combinations are parse errors, because no evaluator can build one: an argument
  list on anything that is no name, member or subscript (`cube(1)(2)`,
  `(a / b)(1)`); a field of a number (`0.y`); and a clause on anything that is no
  call, name or member (`1 of { … }`, `cube(1) + 1 on b`). One case has a
  meaning: `on` after a `∪`, a `∩`, a `∖` or a pipe in parentheses, as in
  `(disc(2) ∖ disc(1)) on face`, which is a mark (op-sem §3.9).
- A call's `(` and a subscript's `[` are **glued** to their base — the lexer
  emits them as `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK` (§1.3), distinct from
  the spaced `LPAREN`/`LBRACK`, so `call_args`/`subscript` vs
  grouping/list-literal is a terminal the grammar branches on, not a `Tok.ws`
  side lookup (Category-C formalization). A spaced `(…)` is a parenthesized
  expression/vector; a spaced `[…]` is a list literal. This keeps `f (x, y)`
  — a stylistic space — a loud error (`f` then a `LPAREN` vector, two adjacent
  primaries, unrepresentable without juxtaposition) rather than a silent
  parse, verbatim-steered "glue the paren: `f(x, y)`". The glued rule fires
  after **any** postfix base, including a parenthesized expression — `(f)(x)`
  is `)` then `IMMEDIATE_LPAREN`, a call. *(Q3 resolved: strict-with-steer.)*
- `-` is infix in `add_expr` and prefix in `unary`; with no juxtaposed
  arguments the two never compete. So whitespace never selects between them:
  `a - b`, `a -b` and `a-b` are one subtraction. **A prefix `-` is glued to its
  operand** (ruled 2026-12-30): the parser refuses `- x`, and the message says
  "write `-x`". This does not bring back the glued-against-spaced class that the
  freeze removed. There, one text had two meanings and a space selected one. Here a
  spaced prefix `-` has no meaning at all, so a space can cause a refusal and never
  another result. `--x` is two prefix signs, and each is glued. `√` stays a plain
  prefix operator: `√2`, `√ 2`, `√x`,
  `√(a+b)`, `√√2` — gluedness is style (S-SQRT prefers glued), not grammar.

Unary binds looser than postfix: `-deg(20)` and `√x.len` negate/root the
whole postfix value (`√(x.len)`, `-(deg(20))`).

**`-x` denotes `x * -1`** (ruled 2026-12-30), on each sort that `*` scales by a number:
the numeric sorts, `Vec`, `Range` and `Texture`. It has no rule of its own. Another sort
parses, and the checker refuses it (`E-SORT`).

### 3.7 Calls, arguments, clauses

```
call_args      ::= IMMEDIATE_LPAREN (call_arg (',' call_arg)* ','?)? ')'
                                                            (* trailing comma OK;
                                                               the GLUED '(' is the
                                                               call opener — §1.3 *)
call_arg       ::= LABEL expr                               (* named:  height: h *)
                 | expr                                     (* positional *)

call_clause    ::= 'of' (closure | of_list | operand)       (* body / cycle / element *)
                 | 'on' operand                             (* chart/layout host *)
                 | 'along' operand
                 | 'from' operand
                 | 'with' operand                           (* connect … with strut *)
of_list        ::= list_lit                                 (* of [a, b] — a cycle *)
```

Alternative priority: after `of`, a `{` is **always** the closure and a `[`
is **always** the cycle list (never an element operand that happens to be a
closure/list literal).

Clauses are postfix suffixes that attach **left-to-right to the call/atom
head** — a clause operand is an `operand` (clause-free, §3.6), so one
clause can never swallow the next:

```aitna
part bank   = place(ring(count: tanks, radius: 0.9)) of { tank }
part plate  = sweep(disc(0.05)) along rail
surface sh  = planar(normal: (0,0,1)) on base       # Q2: args in parens, clauses after
anchor top  = (cap(at: end) on body) @ center       # selector heads are uniform
part grid   = faces from peg                        # argless heads stay bare
```

An operand that is itself piped or composed must be parenthesized
(`along (rail |> r)`), exactly as today. `of { … }` takes a closure;
`of [ … ]` takes a cycle list. `of` with a bare operand is the element of a `scatter`. For each other
head the checker refuses it (`E-ARG`): write `of { e }`.

Vector arguments (Q1, resolved — checker-level, not grammar): two or more
positional scalars filling a single vector-typed parameter coerce to a
vector — `move(0, 0, 1)` ≡ `move((0, 0, 1))`. Explicit vector literals stay
valid everywhere; multi-vector heads (`box(corner, corner)`) still take
explicit literals. The parse is identical either way; only the checker's
arity/sort rule knows.

### 3.8 Closures and blocks

```
closure        ::= '{' (closure_params '->')? block_body '}'
                   (* no leading NEWLINE* here — block_body's own leading
                      NEWLINE* owns newlines after `{`, r5/F4 *)
closure_params ::= closure_param (',' closure_param)* ','?
closure_param  ::= labeled_name sort_ann | binding_name

block_body     ::= NEWLINE* ( (local NEWLINE+)* 'result' expr
                            | expr_no_initial_result ) NEWLINE*
local          ::= let_def | fn_def
expr_no_initial_result
               ::= expr        (* = `expr` constrained so the leftmost token of the
                                  derivation is not the bare word `result`; a
                                  parenthesized `(result …)` is unaffected (its first
                                  token is `(`). See the realization note below. *)
```

**Block-initial `result` is always the marker** (symbol-blind fixed rule, like
§1.4's `empty` rule — red-team r5/F1). A `block_body` whose first
significant token is `result` ALWAYS takes the return-marker arm; the bare arm
(`expr_no_initial_result`) is `expr` forbidden from *beginning* with the token
`result`. Without this the zero-local form is ambiguous at the one operator that
is both prefix and infix, `-`: `{ result -x }` derives BOTH `'result' (-x)` (return
`-x`) and `expr` = `result - x` (subtraction, since a reserved word is a legal
`atom ::= IDENT` in expression position, §1.4). This is the exact unary/binary `-`
seam the M4 repair closed for the *locals* case (mandatory `result`); the same
seam reopened at the zero-local `result` the same repair permitted. Resolving it
toward the marker loses nothing — `result` is reserved and unbindable (§1.4), so
`result - x` ("subtract from a variable `result`") is never a meaningful reading.
The marker arm then reads `- x` as a prefix minus with a space, so the parser refuses
`{ result - x }` and says "write `-x`" (§3.6). `{ result -x }` returns `-x`.
(`-` is the only operator affected: `+ * / .. |> ∪ …` are infix-only, so the bare
arm can't start with them after `result`; `∂ √` are prefix-only, so only the
marker arm applies.) The `expr_no_initial_result` production above defines the bare
arm formally. Its realization is a **static** first-token decision (not the dynamic
maximal-munch of §6 item 3b): RD peeks and, on a leading `result`, commits to the
marker arm before entering `expr`; a GLR/tree-sitter twin gives the `'result' expr`
alternative higher static `prec` than the bare arm, so the shared `result`-first
conflict resolves toward the marker. `{ result.x }` (and any block-initial
`result <postfix/operator>`) therefore takes the marker arm and — since `result`
is unbindable — fails loudly rather than parsing as a field read on a nonexistent
`result` binding.

Closure params are comma-separated (the pre-freeze optional comma was the
last surviving juxtaposition; zero corpus sites omit it), with a trailing
comma allowed, matching `call_args`.

`result` is **required** when the block declares locals — the grammar
encodes it (a locals-then-bare-expr tail would silently split
`{ let a = b - c }` at the unary/binary `-` seam; red-team M4) — and is
**permitted** with zero locals: `fn f() = { result compute(x) }` is the
natural return-style idiom and parses. `result` is a reserved word
(§1.4), so the pre-freeze block-depth scoping of `result` is gone.
Shape-level statements (`part`, `emit`, …) are not permitted in a block: a
block denotes a value.

The `->` params-vs-body decision requires a lookahead scan to the first
`->` at brace depth 0, **bounded by the matching `}`** (an unterminated `{`
is an error reported at the `{`, not an unbounded scan). A tree-sitter/GLR
implementation resolves it structurally. *(Q4 resolved: accept the scan.)*

---

## 4. Precedence and associativity summary

| level (loose → tight) | operators | assoc |
|---|---|---|
| range | `..` | left (syntactic); chained `Range..X` rejected by checker — B1 |
| pipe | `\|>` | left *(r7: loosest binary above `..`)* |
| union | `∪` `∖` | left |
| intersect | `∩` | left |
| compare | `<` `>` `<=` `>=` `==` `!=` | none (no chains) |
| additive | `+` `-` | left |
| multiplicative | `*` `/` | left |
| at | `@` (coordinate side restricted & greedy, §3.6) | left |
| unary | `-` `∂` `√` (prefix) | right |
| postfix | `f(…)` `x[i]` `.field` clauses | left |
| postfix unit | `°` `◌` (glued, on a NUM or a grouping) | none (one unit) |

Notable (r7): **`|>` binds looser than every other infix operator** —
`a ∪ b |> f` pipes the whole union and `a + b |> f` pipes the whole sum:
the pipe reads as "take everything built so far, then transform it". A
piped OPERAND inside a chain needs parens (`a ∪ (b |> f)`), and forgetting
them is a LOUD failure — the trailing chain lands inside the pipe's RHS,
where the checker rejects a non-transform target (E-ARG/E-SORT). This is
the deliberate asymmetry that motivated the r7 flip: under the old
tighter-than-`*` binding the natural whole-chain reading mis-parsed
SILENTLY (only the last operand transformed — three shipped corpus files
carried exactly that bug undetected). `@` still binds tighter than `|>` —
`s @ (u,v) |> f()` pipes the sampled frame — a theorem of the restricted
`at_coord` (§3.6).

---

## 5. Sugar that survives (desugar, not grammar)

- `spin` → `hinge` + cyclic DOF + auto-`loop` (§3.4).
- `√x` → `sqrt(x)`.
- `x°` → `deg(x)`; `x◌` → `turns(x)`.
- The call form of an operator → its sign: `union(a, b)` → `a ∪ b`, `boundary(a)` → `∂ a`
  (§3.6).
- `empty(Sort)` → typed empty literal; bare `empty`/`∅` untyped (F12).
- LABEL clause words on statements (`to:`/`by:`/…) are statement grammar,
  not call arguments.
- N-scalar → vector coercion in a vector-typed call slot (Q1) is a checker
  rule, not a parse rule.

---

## 6. What is (and is not) context-sensitive

Post-freeze the language is **context-free with a stateful lexer**. The
precise inventory, by kind:

1. **Stateful lexer — logical-line assembly** (§1.6): NEWLINE-vs-whitespace
   needs paren/bracket depth, the line-edge tokens, and one line of
   lookahead. The parser sees a clean token stream. The tree-sitter twin
   implements it as the **tree-sitter-python pattern**, which is a
   *different algorithm* with the same observable stream: NEWLINE is an
   external-scanner token; conds 1–2 fall out of `valid_symbols` (the
   parser cannot accept a NEWLINE mid-bracket or after a trailing-glue
   token); cond 3 is a raw-character lookahead in the scanner
   (re-implementing IDENT/LABEL scanning, the fixed word list, and
   comment/blank skipping — the scanner embeds the UAX-31 XID tables AND
   the NFC normalization tables (§1.1/F3: IDENT/SORT/LABEL are normalized
   for identity and classification *before* SORT-vs-IDENT is decided, so
   the twin cannot classify from raw codepoints — it needs an NFC-aware
   external identifier scanner; STR/comment bytes are never normalized),
   and re-implements first-token maximal munch: line-initial `.5`
   is a NUM ⇒ terminator, `..` ⇒ continuation, `.x` ⇒ continuation). The
   serialized scanner state is empty (position-independent — resumable
   anywhere). **Equivalence obligation** (part of the conformance plan,
   rescoped at r2): identical NEWLINE decisions between the reference
   lexer and the twin **over programs the reference accepts** (the
   migrated corpus + accepted fuzzer output). On *invalid* input the twin
   is deliberately lenient — `valid_symbols` suppression accepts a strict
   superset of conds 1–2 (e.g. it glues a mid-statement break the
   reference rejects loudly) — which is the standard tree-sitter posture;
   equivalence is not claimed there, and the §1.6 error-recovery cases
   are conformance-tested against the reference only.
1b. **NEWLINE ownership in `NEWLINE* … NEWLINE*` frames** (r5/F4): where a
   production brackets an optional body between two NEWLINE repetitions —
   `program` and `shape_body` — a run of NEWLINEs on an empty/comment-only
   input could be claimed by either repetition (two CST derivations of the
   same trivia). Normative tie-break: **the leftmost `NEWLINE*` is greedy**
   — it owns every NEWLINE up to the next significant token (or EOF/`}`),
   and a trailing `NEWLINE*` matches only what remains after the body. RD
   gets this free (the leading loop runs first). NEWLINE is **not** a
   tree-sitter `extra` — it is a significant token (it terminates statements,
   item 1; `extras` may be dropped between arbitrary symbols and would rejoin
   `x = 1 ⏎ + 2`). The twin instead relies on the scanner emitting **at most
   one NEWLINE per gap** (§1.6) fed to greedy `NEWLINE*` loops, so ownership
   is deterministic while NEWLINE stays in the token stream. (The adjacent
   `NEWLINE*` at a `{`…block seam was also removed structurally — `closure`
   drops its leading `NEWLINE*` so `block_body` owns post-`{` newlines, §3.8.)
2. **Whitespace-significant token rules** (regular, adjacency-only) — all
   resolved **in the lexer**, so the parser sees ordinary terminals: glued
   `%` (ratio literal), the glued angle unit (`IMMEDIATE_UNIT`: `45°`,
   `(1/7)◌`), the glued LABEL colon (`name:` vs `name :`), and the
   glued `(`/`[` which the lexer emits as the distinct terminals
   `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK` vs `LPAREN`/`LBRACK` (§1.3,
   Category-C formalization). The grammar branches on those terminals
   (§3.6/§3.7) — `call_args`/`subscript` require the IMMEDIATE form, atom
   grouping/list take either — so gluedness is a token distinction, not a
   `Tok.ws` side lookup. With juxtaposition gone a spaced `(`/`[` after a
   base is two adjacent primaries, invalid outright (the steered error).
   Interface note: the reference exposes the adjacency as `Tok.ws`,
   tree-sitter as `token.immediate`, the Rust lexer as a glued-open flag;
   all three realize the SAME two-terminal split.
3. **Non-LL(k), still context-free — closure parameters** (§3.8): params
   vs body needs the depth-0 `->` scan, bounded by the matching `}`. Not
   context-sensitivity — an implementation-strategy note (recursive
   descent: bounded scan; GLR / tree-sitter: resolved structurally).
3b. **Blind-greedy phrase laws** — the coordinate greediness law (§3.6)
   and the animate longest-extent law (§3.2). These are the greedy `*`/`?`
   of the `at_coord`/`coord_add`/`range`/`bare_range` productions under
   **PEG semantics** (§9): PEG repetition is greedy and ordered choice is
   committed, so "consume the maximal span, never re-segment to fit" is the
   generator's default, not a side condition. The former error-FORCING cases
   (a greedy parse that should be *rejected*, which a GLR twin cannot prefer)
   are eliminated: B1's chained-`..` now parses and the checker rejects it
   (item 4), and the animate bare-domain start-set is factored into the
   grammar (`bare_dom_*`, §3.2) so ordered choice selects `bare_range` only
   on a NUM/-/√ lead. The conformance corpus still carries the witnesses
   (e.g. `animate j over 0..1 - 2..3`, which has no complete parse).
4. **Semantic-only** — the `x`/`y`/`z` enum positions (§1.5), the
   Q1 scalar→vector coercion (§3.7), the first-class Range sort +
   endpoint-wise arithmetic, and the **B1 chained-`..` rejection**
   (E-RANGE-CHAIN, §3.6): the grammar parses ordinary arguments/operators;
   the CHECKER reads the enum / coerces the arity / sorts the range ops /
   rejects a `Range`-left `..`. Zero parser impact. B1 is deliberately here
   rather than in the grammar so the CFG stays unambiguous and RD/GLR agree
   (§9) — the shared checker is the single rejection site.

Invariant worth stating: there is **no symbol-table feedback into the
parser** — the parse of a token stream is independent of declared names
(no C-typedef-style lexer hack), before and after the freeze. The places
this bites are resolved in the **lexer** as fixed symbol-blind rules that
emit ordinary or contextual terminals — the logical-line rule's continuation words (§1.6),
the `empty` literal (the `EMPTY_LIT` terminal, §1.4), and the animate
mode/start-set rule (now the `bare_dom_*` factoring, §3.2) — all
symbol-blind, with W-SHADOW pressure at the binding site where a binding
could collide — except the cond-3 continuation words, which are unbindable
outright (E-BIND, §1.4/F17), so their line-initial meaning can never be
shadowed. What the freeze
removes is the heuristic layer, which was symbol-independent but
unspecifiable: statement-keyword stop-words, the `IDENT =` lookahead,
spaced-minus arg splitting, greedy juxtaposed argument gathering,
block-scoped `result`, and the `√` operand-class restriction.

---

## 7. Delta from the pre-freeze grammar (the migration codemod's checklist)

Corpus baseline (measured at red-team r1): 209 `.aitna` files; 208 parse
today. `designs/robot_penny.aitna` uses the retired `spin of tire` form —
**exclude or hand-port before the sweep**.

1. **Calls**: juxtaposed arguments → parenthesized argument lists.
   `cyl 0.05 0.2` → `cyl(0.05, 0.2)`; `box (-1,-1,0) (1,1,2)` →
   `box((-1,-1,0), (1,1,2))`; `place (ring count:6 radius:0.4) of { bolt }`
   → `place(ring(count: 6, radius: 0.4)) of { bolt }`. Includes
   qualified-member calls (`hw.flange 0.4 4` → `hw.flange(0.4, 4)`) and
   clause-operand calls (`with strut box 0.10` → `with strut(box, 0.10)`).
   ~3,904 argful call sites; fully decidable from the old parse tree.
   Statement clause spellings (`attach … to:… by:…`) are unchanged.
2. **DOF clause**: `-> a: kind in lo..hi = d` → `… rest: d` (drop `rest:`
   when d = 0); coupled `-> a = expr` unchanged. Corpus: 76 independent
   DOFs (45 `= 0` → drop, 17 nonzero literal, 1 constant expr, 13 already
   omitted), 180 coupled unchanged; zero 0-excluding-domain sites, so
   E-CONSTR bites nothing retroactively.
3. **Comments**: `--` → `#`, including `-- aitna-ignore:` directives.
   3,305 comment lines across 195 files; purely lexical (the old lexer
   knows every comment span).
4. **Newlines**: the codemod **re-serializes each statement and re-verifies
   the logical-line rule on its own output** — not on the source layout. (399 in-statement
   depth-0 newlines in the corpus are legal only because item-1's inserted
   parens enclose them; 5 statements wrap at word operators, legal only via
   the logical-line rule's word-alias entries.) Statement-boundary direction verified:
   0 absorption sites in 5,177 boundaries — no silent meaning changes.
   Re-verified at r2 with a full rule-A simulation over the tokenized
   corpus: all 16 join sites are closure-internal and parse identically
   joined or split; all 55 split sites are the juxtaposed-args class that
   re-serialization rewrites; 0 blank/comment lines inside statements.
   Re-serialization also covers inserting NEWLINEs into any single-line
   multi-local block (`{ let a = …  let b = …  result … }` needs one local
   per line post-freeze).
5. **`√`**: no rewrite (all corpus uses are glued and stay valid); any
   juxtaposed `sqrt x` becomes `sqrt(x)` under item 1.
6. **`.axis` / `@ axis`**: `p @ axis` → `p.axis` — 12 live sites, all
   parenthesized joint anchors `to:(X @ axis)`, so the rewrite is uniform
   and syntactic (the Frame-consuming case does not occur in the corpus);
   rig-identity proof required.
7. **Selector heads (Q2)**: named args move into parens, clauses stay
   bare — `planar … normal:(0,0,1) on base` → `planar(normal: (0,0,1)) on
   base`; `cap on body at:end` → `cap(at: end) on body`. 154 sites
   (planar 104, cylindrical 18, cap 15, faces 8, tubular 3, edges 3,
   conical 2, spherical 1); argless heads (`tubular on pipe`, `faces from
   peg`) are unchanged. Pure tree rewrite.
8. **Vector args (Q1)**: single-vector calls flatten to the coerced form
   (`move (0,0,1)` → `move(0, 0, 1)`, 1,005 sites); multi-positional heads
   keep explicit literals (`box((-1,-1,0), (1,1,2))`, 429 sites).
9. **Operand-extent changes at `∂` and `@`**: pre-freeze `∂ p @ t` parsed
   as `∂(p @ t)`; post-freeze `unary` makes it `(∂p) @ t` — the codemod
   parenthesizes existing `∂`/`boundary` operands that carry `@` or postfix
   chains (edge-selection corpus). Likewise the pre-freeze parser's bare
   `@`-coordinate was greedy-loose (`parse_at_coord → parse_range`); the
   restricted `at_coord` (§3.6) narrows it — the codemod parenthesizes any
   bare coord that used the looser extent. Both covered by the vertex-hash
   diff.
10. **Retired forms** (each verified zero/near-zero corpus uses): bare
    top-level expressions; the `()` empty vector literal; the spaced
    typed-empty `empty Solid` → `empty(Solid)` (F12 — glued paren, so
    `f(empty, Solid)` stays two args and `f(empty(Solid))` is one; bare
    `empty`/`∅` unchanged); `at world:(…)`
    respells head-based as `at:(world(0,0,1))` (`world` is already a head;
    cheatsheet scope table updates); spaced subscripts (`x [0]` was a
    subscript pre-freeze via the comma-scan — post-freeze `[` glues, the
    spaced form is a list literal in an invalid position → steered error;
    ~0 corpus); trailing-dot NUMs (`1.` — zero corpus); the in-shape
    `x = expr` E-BIND diagnosis moves from a parsed-then-checked form to a
    parse error — the implementation should keep a parse-for-diagnosis
    production so the E-BIND steer ("did you mean `let x = …`/`part x =
    …`?") survives. Also retired with zero corpus uses: paren-initial
    bare animate domains (`animate j (a+b)..c` — post-freeze needs
    `over`), and `...`-runs (now a lexical error, §1.3). Deliberate
    asymmetry, for the record: trailing prefix ops (`√` `∂`) are NOT
    rule-A continuations while trailing `-` is (as a binary operator) —
    a line ending in a prefix op errors loudly.
11. **Namespace**: no rewrite (the reserved-as-binding set — the 15 statement
    keywords plus the 13 cond-3 continuation words, F17 — ⊆ the current
    soft-reserved set; corpus has zero collisions, zero `result`/`where`
    bindings, and zero bindings of any cond-3 word — sweep confirms at freeze).
12. Proof obligations: corpus-wide vertex-hash + rig-identity equality
    pre/post migration (the Axis-sort/of-drop precedent), the §6 item 1 lexer
    equivalence obligation, cheatsheet rewritten against this spec, fuzzer
    generators re-targeted, goldens unchanged.

---

## 8. Red-team questions — ALL RESOLVED (round 1, 2026-07-13)

- **Q1 — vector arguments. RESOLVED: (b), scalar→vector coercion** at the
  checker for vector-typed params (§3.7). Corpus: 1,434 calls carry spaced
  vector args; option (a) would have baked 1,005 `move((0,0,1))`
  double-paren spellings into the corpus. Explicit literals remain valid;
  the codemod flattens single-vector calls (§7.8).
- **Q2 — selector heads. RESOLVED: uniform `head(named: …) on host`**;
  argless heads stay bare (`tubular on pipe`, `faces from peg`); the kit
  idiom becomes `cap(at: end) on body`. The trailing-label alternative was
  rejected: the EBNF cannot derive it without a new LABEL-arg postfix, its
  labels collide with statement clause labels (the one place a *silent*
  boundary shift could return), and `normal:`-style wraps would need
  cond-3 entries. §7.7 carries the 154-site rewrite.
- **Q3 — glued `(` for calls. RESOLVED: strict-with-steer.** Zero corpus
  sites depend on tolerance; the verbatim steer ("glue the paren:
  `f(x, y)`") carries the fix. Noted coupling: relaxing later + Q1(b)
  would make legacy `move (0,0,1)` parse and coerce — strictness is an
  error-quality choice, not a soundness one, and can be revisited without
  breaking programs.
- **Q4 — closure params. RESOLVED: accept the bounded scan**, spec'd as
  bounded by the matching `}` (§3.8). No sigil.
- **Q5 — `on` in three roles. RESOLVED via `operand`** (§3.3/§3.6): the
  red team produced a real capture (`joint tilt = hinge head on pan to:…`
  — the subject's chart-clause `on` stole the joint's parent). Statement
  and clause operand positions are clause-free; the three `on` roles can
  no longer collide. The counterexample goes into the tree-sitter corpus
  tests.
- **Q6 — reserved-word set. RESOLVED** (2026-07-12): zero bindings named
  `result` or `where` across the corpus — both reserved globally.

Residual open items are tracked in `GRAMMAR_SPEC_REDTEAM.md` (minor
section); none block the codemod. The Round-6 majors are now **resolved**
(Alex, 2026-07-13): B1 (chained `..`) = permissive parse + checker reject;
F12 = `empty(Solid)`; Category-C = formalize the adjacency/greedy laws into
the grammar as a PEG with contextual terminals (§9). The remaining Round-6
minors (F13/F14/F15/F17) stay in the redteam log.

---

## 9. Formalization for parser generation (Category-C — Alex, 2026-07-13)

The freeze target is not "an ambiguous CFG disambiguated by prose." It is a
**Parsing Expression Grammar (PEG) over a token stream** whose stateful lexer
(§1.6 + §1.3) has already resolved every adjacency and contextual-word
decision into a distinct terminal. Under PEG semantics the remaining prose
laws become the generator's defaults, so the spec can be transcribed to a
parser generator with no side conditions:

- **Ordered choice + greedy repetition ⇒ the blind-greedy laws.** PEG `/` is
  committed (first match wins, no backtrack-to-fit) and `*`/`?`/`+` are
  greedy. The coordinate-greediness law and the animate longest-extent law
  (§3.2/§3.6) are exactly this — no `prec.dynamic`, no "maximal-munch
  tie-break" prose. A GLR/tree-sitter twin must be configured to match
  (greedy conflict resolution); the token-PEG spike is the reference
  behaviour.
- **Contextual terminals ⇒ no symbol-table feedback.** The lexer emits
  `IMMEDIATE_LPAREN`/`IMMEDIATE_LBRACK` (glued call/subscript vs spaced
  grouping/list), and `EMPTY_LIT`
  (the `∅` word), plus the LABEL colon and glued `%`. Every place the parse
  "depends on context" is a place the lexer produced a different terminal —
  the parser itself is a pure function of the token stream (§6).
- **Permissive grammar + shared checker ⇒ no error-forcing greed.** Where a
  greedy parse should be *rejected* (chained `..`, B1), the grammar accepts
  it and the shared checker rejects it (E-RANGE-CHAIN). A generator cannot be
  asked to "prefer the error"; making rejection a checker rule keeps the
  grammar an unambiguous CFG/PEG and makes the recursive-descent parser and
  the GLR/tree-sitter twin accept the same trees. Same architecture as the Q1
  coercion and the Range sort rules (§6 item 4).

**Executable evidence** (`grammar_freeze/`): `peg_spike.py` (a char
PEG) proves the `@`/range greediness law falls out of PEG greed for free and
that the B1 disposition is a one-line tree predicate shared by parser and
checker; `token_peg_spike.py` implements the three-layer architecture this
spec assumes — `lex_raw` (adjacency bit) → `resolve_logical_lines` (the stateful
NEWLINE/bracket layer, §1.6) → a pure token-PEG `p_program` — and passes the
@/range greed, glued-call (`cyl(..)` = call, `cyl (..)` = reject),
`empty(Solid)` (`f(empty, Solid)` = 2 args vs `f(empty(Solid))` = 1), animate
blind-greedy, and rule-A multi-statement cases.

### 9.1 Pass classification — which rejection lives in which pass

Every rejectable rule belongs to exactly one pass, and the choice is not free —
it follows from three properties. This is the contract the Python reference and
the generated Rust/tree-sitter parser both align to; the machine-readable table
is `grammar_freeze/classify.py` and it is enforced across `grammar_peg`, the
Python `parser_postfreeze`, and the shared checker by
`grammar_freeze/align_audit.py`.

- **GRAMMAR layer** — rejected at *parse* by **both** front-ends. Admissible
  **only** when the rule is (1) locally decidable from the token stream, (2)
  **non-error-forcing** — there is no competing *valid* parse a generator would
  prefer (so the RD parser and the GLR/tree-sitter twin fail on the same input),
  and (3) safe to reject mid-edit. Examples: retired juxtaposition (`cyl 0.3
  0.2`), spaced call paren, non-associative comparison, `empty Solid` (vs
  `empty(Solid)`), the `=` DOF default, the animate bare-domain start-set,
  the operand and the gluedness of an angle unit (`frac◌`, `0.25 ◌`), a prefix `-`
  with a space (`- x`), and the one-statement-per-line rule (§1.6).

- **CHECKER layer** — the grammar parses **permissively** and the *shared*
  checker rejects with a named code. Required when the rule is any of:
  - **error-forcing** — a generator prefers the complete parse over the error,
    so pushing it into the grammar breaks RD≡GLR (chained `..` → E-RANGE-CHAIN;
    an angle unit inside a divisor → E-UNIT-DIV; a reserved cond-3 word as a binding name → E-BIND);
  - **semantic** — undecidable at parse (needs name resolution, sorts, or
    evaluated coordinates): planar-weld coplanarity, DOF-unit consistency,
    name resolution, dimension-by-sort. No parser, generated or hand-written,
    can express these — they are inherently a later pass;
  - **recovery-sensitive** — grammar-*expressible*, but the editor should keep a
    live node mid-edit so it can still offer completion. A missing required
    clause is the case: `finish g` parses to a `FinishStmt` with `material=None`
    (E-FINISH-NOWITH), `emboss m` to a `ReliefStmt` with `depth=None`
    (E-RELIEF-NODEPTH). The checker owns the rejection on the `None` field — a
    real typed rule, not a classification of the parse-error string.

The recovery case is where a hand-RD parser is *tempted* to reject early (it can
express the rule) but should not: early rejection destroys the subtree on the
incomplete input every keystroke produces, which is hostile to the incremental
web-IDE front-end. Keeping the node and letting the checker refine it is the
"parse into the typed IR, don't validate the loose one" discipline applied to
the editor's real workload.

The first slice of the Rust checker (`rust/aitna-core/src/checker.rs`) owns
exactly the five **AST-shape** CHECKER rows — the error-forcing three
(E-RANGE-CHAIN, E-UNIT-DIV, E-BIND) and the recovery-sensitive pair (E-FINISH-NOWITH,
E-RELIEF-NODEPTH) — decidable from the parse tree with no symbol table. It is a
faithful transcription of the reference's `_walk_range_chains` / `_walk_unit_divisors` / `_reserved_bind`
/ `check_finish` / `check_relief`, and its verdict is pinned to `check_text` over
the corpus + BOUNDARY cases by `grammar_freeze/gen_check.py` →
`tests/check_parity.rs`.

The four **semantic** rows above are the deeper slice — they need the typed IR
(name resolution, sorts, evaluated coordinates). That slice lives in
`rust/aitna-core/src/sem.rs`, built on the `types.rs` sort/facet foundation: a
symbol table + sort-inference `infer` engine (a port of the reference's `run` /
`check_shape` / `check_member` / `infer` / `_inf_Call`). Three of the four
SEMANTIC rows are landed, plus the capability-facet and argument-shape companions:

- **E-NAME** (name resolution),
- **E-SORT** (dimension-by-sort + arg-sort — each build op infers an exact result
  sort and every guarded arg slot rejects a wrong sort),
- **E-DOF** (dof-unit consistency `check_dof_units` + the joint-kind ↔ anchor-sort
  law and attach DOF-by-dimension accounting),
- **E-CAP** (the facet companion to E-SORT — right sort, wrong capability facet:
  `extrude`/`round` of a non-`Planar` Surface, `bevel`/`faces` of a smoothed
  solid, `fill` of an open Path, `weld` of curved surfaces, …), and
- **E-ARG** (argument shape — arity, unknown named channel, positional-where-
  named, enum-word slots: `_check_prim_args`, the frame-combinator + named-only
  pipe-op key sets, transform/scalar-math/bezier/steps arities, the
  `material`/`texture` channel vocabularies incl. the inline `data:` image-URI
  shape + base64 magic, `facing`/`at`/pattern enum words, `chain`'s single-body
  fold, the charted-mark point-anchor rule, `polyline`/`catmull` single-list).

Plus the **module system** (`sem::check_in` + `src/modules.rs`, a port of
`modules.py` + `_resolve_import`): with a filesystem root an `import` resolves
relative to the importing file, loads + recursively checks the imported module,
and types qualified member accesses (`p.tank`) against its export surface —
`E-IMPORT` for a missing file / parse error / import cycle / a module carrying a
hard error, an unknown member is `E-NAME`. Because a shape's **authoring
signature** (params + independent joint DOFs — the `shape_sigs` set) crosses the
module boundary alongside its export types, an imported instance's driver keys
(`r.scanner(az:…)`) validate against it: a bad key is `E-NAME`, symmetric with a
local instance. (This is the *authoring* interface — distinct from the runtime
rig manifest, which carries only joint DOF handles; a param is the authored
modification knob and so must cross, whereas a rig handle is a runtime axis.)
`sem::check_in_with` additionally takes a `modules::Resolver` for **import-root
confinement** (a resolved path escaping the root is `E-IMPORT` — a hosted server
confines each request to its workspace) and **source overlays** (in-memory source
served before disk, for an editor's unsaved buffers or a virtual workspace). The
static-only `sem::check` has no root, so an alias binds to `Any` and member
accesses degrade (matching the reference with `base_dir=None`).

**Planar-weld coplanarity** is *not* a static row: the reference treats
coplanarity as a build-time side-condition the checker cannot see (it needs
symbolic coordinate evaluation), so neither engine emits a static code for it.

The landed rows are pinned to `check_text` by `grammar_freeze/gen_sem.py` →
`tests/sem_parity.rs`: corpus E-NAME-clean, the reference's per-asset
E-SORT/E-DOF/E-CAP/E-ARG verdict (`tests/corpus/SEM_EXPECT`) reproduced file for
file across the pre/post-freeze parser split, each BOUNDARY fixture emitting its
target code, and each `tests/sem_modules/` entry program reproducing the
reference's module verdict via `check_in` (a real multi-file tree — including a
good/bad imported driver key — whose common-subset syntax parses under both front
ends). Confinement and overlays are unit-pinned in both engines (Rust
`modules::tests` + `sem::tests`; Python `test_import_guard`).

**Generator target: the Rust `peg` crate** (a PEG over `&[Token]`), matching
this spec's lexer/parser split — everything a stateless PEG cannot do lives in
the rule-A lexer layer, so the port is mechanical: reuse the token stream,
transcribe the productions of §§2–3 as `peg` rules. `pest` is scannerless
(would force the logical-line rule into a source pre-pass); a tree-sitter grammar remains
valuable for the web-IDE's incremental reparse and is conformance-diffed
against the token-PEG. The auto-generated PEG both **validates the grammar**
(the codemod→PEG oracle: the migrated corpus must parse, negatives must
reject, vertex-hash goldens confirm semantics) and — subject to performance —
may be the **shipped** parser.

---

*Cross-references: `GRAMMAR_SPEC_REDTEAM.md` (round-1 findings + corpus
counts), `DEFERRED.md` "Aitna Rust core" (the freeze batch), memory
`aitna-rust-core-plan` (decisions + rationale),
`spec/aitna_operational_semantics.md` §1 (current lexer),
`aitna/parser.py` (the reference implementation this replaces at the
freeze).*
