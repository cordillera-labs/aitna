# Aitna Grammar Specification — POST-FREEZE TARGET (DRAFT r5)

> **STATUS: DRAFT r5 (2026-07-13) — red-team rounds 1–5 applied.**
> r5 folded a cold external review (see GRAMMAR_SPEC_REDTEAM.md "Round 5" /
> "Round 6"): block-initial `result` = marker (`expr_no_initial_result`),
> glued-`[` under the prefix-word priority, NFC scoped to identifier lexemes,
> `NEWLINE*`-frame ownership, plus horizontal-whitespace / line-ending / BOM
> and Unicode-version pinning. Some findings (the `@`-coord residual `..`, the
> formally-ambiguous-CFG-vs-prose-law question) are recorded there as open
> decisions, not yet folded.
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
> parenthesized expression calls · `rest:` DOF clause · newline rule A ·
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
have ASCII twins (policy: memory `aitna-unicode-policy`): `∪`/`union`,
`∩`/`intersect`, `∖`/`difference`, `∂`/`boundary`, `∅`/`empty`, and
`√`/`sqrt(…)` (the twin of the prefix operator is the ordinary function
head). The named constants `π`/`pi`, `τ`/`tau`, `ℯ`/`euler`, `φ`/`phi`,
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
  physical newline for rule A (§1.6). A bare `CR` not followed by `LF` is a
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
NUM       ([0-9]+ ('.' [0-9]+)? | '.' [0-9]+) '%'?  — the '%' is the GLUED
          ratio suffix (20% = 0.2). No exponent form; NO trailing dot
          (`1.` is a lexical error — zero corpus uses). '..' never folds
          into a NUM (it is the range operator), so `1..5` is NUM .. NUM.
STR       "…" or '…' — single-line, no escape sequences (import paths,
          image data). A string cannot span a newline.
LABEL     IDENT immediately followed by a GLUED ':' (no space): a named-
          argument / clause label ('height:', 'to:'). A SPACED ':' is the
          annotation colon, a separate symbol token. '::' never forms a
          LABEL (the pair is reserved for tooling ids and is not a token
          of the language).
SYM       one of:  |>  ..  ->  <=  >=  ==  !=  ∪  ∩  ∖  ∂  ∅  √  •
                   ( ) [ ] { } , : * / + - < > = @ .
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

### 1.4 Reserved words (namespace law, decided 2026-07-12)

The **only** reserved words are the structural statement keywords and block
delimiters — reserved as *binding names* (declaring them is an error), not as
argument labels:

```
shape  part  let  fn  param  anchor  surface  joint  attach  finish
animate  emboss  engrave  emit  import  where  result
```

Everything else — operation heads (`cyl`, `hull`, `sweep`, …), constants
(`pi`, `tau`, …), joint kinds (`hinge`, `spin`, `slide`, `travel`), clause
words (`on`, `of`, `in`, `over`, `as`, `along`, `from`, `with`,
`reversed`, `flip`), operator words (`union`, `intersect`, `difference`,
`boundary`, `empty`), and enum words (`x`, `y`, `z`, easing names, anim
modes) — is **unreserved**. Clause/operator/enum words are *contextual*:
they have their special meaning only in the grammatical positions given
below, and are ordinary IDENTs everywhere else. A user binding shadows any
unreserved word within its scope (declared-wins; the W-SHADOW/W-NAME-CONST/
I-LABEL-NAME lints apply style pressure but never block).

Three lexical caveats to declared-wins (rule A and the fixed word rules
are **symbol-blind** — see §1.6 and §3.6):

- A line-initial continuation word (§1.6 cond 3) always continues the
  previous line, even when a user has bound it. W-SHADOW warns at any
  binding of a cond-3 word.
- The word `boundary` in operator position reads as the prefix operator by
  the fixed lexical rule of §3.6, binding or no binding.
- The word `empty` in atom position always reads as the empty literal
  (consuming an immediately following SORT as its type), binding or no
  binding — resolving it by lookup would need the symbol-table feedback
  §6 forbids. W-SHADOW warns at any binding of `empty`.

Reserved words remain derivable as `atom ::= IDENT` in **expression**
position (only *declaring* them is reserved): `f(shape)` parses and fails
at name resolution with the E-BIND-style steer — keeping the diagnosis
loud and specific rather than a raw parse error.

> Forward-compatibility guarantee: because heads are unreserved, adding a
> new builtin can never break an existing program.

### 1.5 The `x`/`y`/`z` enum positions

`x`, `y`, `z` are ordinary identifiers. In the specific labeled positions
that consume an axis *name* (`mirror(axis: x)`, and any future axis-enum
argument), they are read as enum constants of that argument, not as
references. *(Decided: the global special-case retires; the enum reading is
scoped to the consuming argument position.)*

### 1.6 Logical lines — newline rule A (decided 2026-07-12; completed at red-team r1)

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
   `<= >= == !=`, `∪ ∩ ∖`, or the word aliases `union intersect
   difference` — or `|>`, `=`, `->`, `,`, the annotation colon `:`
   (spaced — no statement can end with one), or **any LABEL**.
   Carve-out: a trailing bare `<` or `>` does **not** continue (they
   open/close choice sets; wrap a comparison after its operand instead).
3. the first token of the **immediately next physical line** is `|>`,
   `->`, `.`, `=`, a binary operator from the cond-2 set (including the
   word aliases), **any LABEL**, or a bare clause word:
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
- **Comments are invisible to rule A.** The "last token on the line" is
  computed on the post-comment token stream (a trailing `# …` does not
  hide or become the line's last token).
- **Rule A is lexical and shadow-proof.** The token lists above are fixed;
  no binding changes them (see §1.4). "Any LABEL" is safe because no
  statement production begins with a LABEL, and it keeps the list closed
  under future clause labels (`rest:`, `period:`, `rate:`, `ease:`, named
  arguments) with no sync obligation.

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

import_stmt    ::= 'import' STR ('as' IDENT)?
shape_def      ::= IDENT '=' 'shape' '{' shape_body '}'
value_def      ::= IDENT '=' expr
```

Bare top-level expressions (the pre-freeze `ExprStmt`) are **retired** —
zero corpus uses (§7.10).

---

## 3. Shape bodies and statements

```
shape_body     ::= NEWLINE* (shape_stmt (NEWLINE+ shape_stmt)*)? NEWLINE*

shape_stmt     ::= param_stmt | where_stmt | animate_stmt
                 | let_def   | fn_def
                 | part_stmt | anchor_stmt | surface_stmt
                 | joint_stmt | attach_stmt
                 | finish_stmt | relief_stmt | emit_stmt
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
fn_param       ::= labeled_name sort_ann | binding_name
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

Note: `param x: kind = default` keeps `=` for its default — a param has no
coupled form, so no pun arises. The DOF clause is the only place `=` was
ambiguous, and it changes (§3.4).

### 3.2 Animation

```
animate_stmt   ::= 'animate' IDENT anim_item*
anim_item      ::= anim_mode
                 | 'over' range
                 | bare_range                       (* start-set restricted, below *)
                 | 'period:' postfix_or_block
                 | 'rate:'   postfix_or_block
                 | 'ease:'   postfix_or_block
anim_mode      ::= 'loop' | 'pingpong' | 'once'
bare_range     ::= add_expr '..' add_expr   (* the '..' is MANDATORY —
                                               see below; start-set restricted *)
postfix_or_block ::= closure | operand
```

Items may appear in any order. `'over' range` and `bare_range` fill the
**same** (domain) slot; slot-uniqueness ("each slot at most once") is a
**checker rule** (E-ANIM-DUP), not a parse rule — duplicate slots parse
and fail loudly at check. (The order freedom is deliberate — agents
shouldn't memorize a slot order.)

Disambiguation (lexical, symbol-blind): in item position, `loop`,
`pingpong`, `once` always read as modes; a **bare** (over-less) range item
must begin with `NUM`, `√`, or `-` — an identifier-initial or
paren-initial domain requires the explicit `over`. *(Promotes the
pre-freeze parser's unstated start-set rule to law; `(` was removed at
red-team r2 and the mandatory `..` was added at r3: without it,
`rate: base - trim` silently split into rate `base` + bare domain `-trim`
— the same spaced-token reparse mechanism as the `(` case. A scalar
"domain" was never meaningful; `-0.5..0.5` still works bare, and an
expression-valued domain is spelled `over r`.)* **Longest-extent law
(blind-greedy):** each anim item consumes the maximal token span it can
derive, *regardless of whether the remaining tokens can then derive* —
`animate j over 1 - 2..3` is one domain item `(1-2)..3`; `animate j over
0..1 - 2..3` takes the maximal range `0..(1-2)` and the leftover `..3` is
a **parse error** (never re-segmented into two items to make the parse
fit). Conformance corpus carries both examples.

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
finish_clause  ::= 'with:' operand | 'uv:' IDENT

relief_stmt    ::= ('emboss' | 'engrave') operand relief_clause*  (* depth: required *)
relief_clause  ::= 'depth:' operand | 'with:' operand

emit_stmt      ::= 'emit' expr           (* a list literal is just an expr *)
```

### 3.6 Expressions

Precedence, loosest → tightest (each rule left-associative unless noted):

```
expr           ::= range
range          ::= or_expr ('..' or_expr)?                 (* non-associative *)
or_expr        ::= and_expr (('∪' | '∖' | 'union' | 'difference') and_expr)*
and_expr       ::= cmp_expr (('∩' | 'intersect') cmp_expr)*
cmp_expr       ::= add_expr (('<'|'>'|'<='|'>='|'=='|'!=') add_expr)?
                                                            (* non-associative:
                                                               no chained comparisons *)
add_expr       ::= mul_expr (('+' | '-') mul_expr)*
mul_expr       ::= pipe_expr (('*' | '/') pipe_expr)*
pipe_expr      ::= at_expr ('|>' at_expr)*
at_expr        ::= unary ('@' at_coord)*
at_coord       ::= coord_add ('..' coord_add)?              (* a number, (u,v),
                                                               lo..hi, center *)
coord_add      ::= coord_mul (('+' | '-') coord_mul)*
coord_mul      ::= operand (('*' | '/') operand)*
                                        (* operand already carries the prefix
                                           ops, clause-free — one derivation
                                           per coord; ∂ in a coordinate is
                                           grammatical (as today) and left to
                                           the checker's sort rules *)
unary          ::= '-' unary
                 | ('∂' | 'boundary') unary
                 | '√' unary
                 | postfix
postfix        ::= atom postfix_op*
postfix_op     ::= call_args                                (* f(…) — GLUED '(' *)
                 | '[' expr ']'                             (* subscript — GLUED '[' *)
                 | '.' IDENT                                (* field / port read *)
                 | call_clause                              (* §3.7 *)
operand        ::= ('-' | '∂' | 'boundary' | '√') operand
                 | atom (call_args | '[' expr ']' | '.' IDENT)*
                                                            (* postfix WITHOUT clauses —
                                                               all clause/statement
                                                               operand positions. Prefix
                                                               ops are clause-free, so
                                                               roll: -0.25 / to: -a are
                                                               legal with no capture risk *)
atom           ::= NUM | STR | IDENT | SORT
                 | '∅' | 'empty' SORT?
                 | paren | list_lit | closure

paren          ::= '(' expr (',' expr)* ')'
                   (* one item = grouping; two+ = a vector literal (a,b,c).
                      NO trailing comma — `(a,)` would blur the line *)
list_lit       ::= '[' (expr (',' expr)* ','?)? ']'         (* trailing comma OK *)
```

`at_coord` deliberately does **not** re-enter the expression ladder: the
coordinate after `@` is plain arithmetic, an explicit `lo..hi`, or a
parenthesized expression/vector (via `coord_mul → operand → paren`).
Pipes, comparisons, and unions to the right of `@` must be parenthesized.
**Coordinate greediness law (normative, blind-greedy):** to the right of
`@`, arithmetic and `..` bind INTO the coordinate — maximal coord:
`a @ b * c` is `a @ (b*c)`; `edge @ 0.3..0.7` is the sub-path range.
Applying an outer `* / + -` to an @-value requires parens: `(a @ b) * c`.
A **residual `..` after a maximal coordinate is a parse error** —
`a @ 1..2..3` does not parse: the coord takes `1..2` (a Range), and
`Range .. scalar` is nonsense (Alex, 2026-07-14; the same reason bare
`1..2..3` fails at `range`'s non-associativity). (This matches the current
parser and what §7.9 assumes; §4's table rows for those operators govern
the operators *excluded* from coords — `|>`, comparisons, `∪ ∩ ∖` — and
parenthesized @-values.) *(Red-team B3 + r2-F1 + r3-F5.)*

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
Range ops by the checker. The bare spelling `0..1 - 2..3` is a **loud**
parse error (leftover `..`) steering "parenthesize the ranges, or bind
them to names". A whitespace rule (glued ops binding into endpoints,
spaced ops acting on ranges) was considered and REJECTED — it would
reintroduce the silent glued-vs-spaced `-` class the freeze exists to
kill. A computed Range may be reversed (lo > hi); it is a legal value,
and the existing W-RANGE domain checks fire where it is consumed.

Whitespace notes (the *only* two that remain, both at the token level):

- A call's `(` and a subscript's `[` are **glued** to their base. A spaced
  `(…)` is a parenthesized expression/vector in whatever position it
  occupies; a spaced `[…]` is a list literal. (With parenthesized calls and
  no juxtaposition this rarely matters, but it keeps `f (x, y)` — a
  stylistic space — a loud error rather than a silent vector. The error is
  verbatim-steered: "glue the paren: `f(x, y)`".) The glued rule applies
  after **any** postfix base, including a parenthesized expression —
  `(f)(x)` is a call. *(Q3 resolved: strict-with-steer.)*
- `-` is infix in `add_expr` and prefix in `unary`; with no juxtaposed
  arguments the two never compete, so **whitespace around `-` carries no
  meaning**. `√` likewise is a plain prefix operator: `√2`, `√ 2`, `√x`,
  `√(a+b)`, `√√2` — gluedness is style (S-SQRT prefers glued), not grammar.

Unary binds looser than postfix: `-deg(20)` and `√x.len` negate/root the
whole postfix value (`√(x.len)`, `-(deg(20))`).

Prefix-word rule (lexical, symbol-blind — red-team M6): the word
`boundary` reads as the prefix operator exactly when the next token can
**start an operand** (`NUM STR IDENT SORT ( [ { ∅ ∂ √` or `boundary`
itself — but NOT the word operators `union intersect difference`, which
keep their infix reading so the word and symbol twins agree); followed by
anything else — in particular `-` — it reads as an ordinary IDENT. So
`boundary - x` is subtraction on a binding named `boundary`; the
boundary-of-a-negation reading is written `∂(-x)` (and is geometrically
meaningless anyway). The prefix-word rule takes **priority over BOTH the
glued-`(` call rule and the glued-`[` subscript rule** (red-team r5/F2):
`boundary(x)` is `∂(x)` and `boundary[0]` is `∂[0]` (the boundary of the list
`[0]`), never a call/subscript on a user binding named `boundary` — a `boundary`
binding can be neither called nor subscripted, consistent with §3.6's
"`boundary` reads as the operator, binding or no binding" (W-SHADOW at the
binding site is the guard). Both spellings agree: glued `boundary[0]` and spaced
`boundary [0]` are the same `∂[0]`, because `[` starts an operand and the prefix
rule fires either way. (Without this the glued-`[` case had two derivations — the
start-set admits `[` as a prefix operand while the glued-`[` postfix law claims
it as a subscript, and the priority was stated only for `(`.)
The symbol `∂` is never ambiguous. The `empty` atom rule (§1.4) is the
same fixed-lexical pattern.

### 3.7 Calls, arguments, clauses

```
call_args      ::= '(' (call_arg (',' call_arg)* ','?)? ')' (* trailing comma OK *)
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
`of [ … ]` takes a cycle list; `of` with a bare operand is the element form
used by chart layouts.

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
§1.4's `boundary`/`empty` rules — red-team r5/F1). A `block_body` whose first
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
| range | `..` | none |
| union | `∪` `∖` (`union`, `difference`) | left |
| intersect | `∩` (`intersect`) | left |
| compare | `<` `>` `<=` `>=` `==` `!=` | none (no chains) |
| additive | `+` `-` | left |
| multiplicative | `*` `/` | left |
| pipe | `\|>` | left |
| at | `@` (coordinate side restricted & greedy, §3.6) | left |
| unary | `-` `∂`/`boundary` `√` (prefix) | right |
| postfix | `f(…)` `x[i]` `.field` clauses | left |

Notable: **`|>` binds tighter than `*`/`+`** — `a |> f() * 2` is
`(a |> f()) * 2` — and `@` binds tighter than `|>` — `s @ (u,v) |> f()`
pipes the sampled frame. Both match the current parser and the corpus's
parenthesization habits, and both are now theorems of the restricted
`at_coord` (§3.6) rather than claims.

---

## 5. Sugar that survives (desugar, not grammar)

- `spin` → `hinge` + cyclic DOF + auto-`loop` (§3.4).
- `√x` → `sqrt(x)`.
- Operator words → symbols (`union` → `∪`, etc.; `boundary` under the
  prefix-word rule of §3.6).
- `empty Sort` → typed empty literal; bare `∅` untyped.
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
2. **Whitespace-significant token rules** (regular, adjacency-only):
   glued `%` (ratio literal) and the glued LABEL colon (`name:` vs
   `name :`). These two carry MEANING. The glued `(`/`[` postfix rule
   (§3.6) DEMOTES post-freeze from disambiguation to error quality: with
   juxtaposition gone, two adjacent primaries are invalid outright, so
   gluedness only selects between "call" and a steered parse error.
   Interface note: the token stream carries adjacency flags (glued `(`,
   `[`, `%`, the LABEL colon) — the reference exposes them as `Tok.ws`,
   tree-sitter realizes them as `token.immediate`, and the Rust lexer
   needs the same bit.
3. **Non-LL(k), still context-free — closure parameters** (§3.8): params
   vs body needs the depth-0 `->` scan, bounded by the matching `}`. Not
   context-sensitivity — an implementation-strategy note (recursive
   descent: bounded scan; GLR / tree-sitter: resolved structurally).
3b. **Blind-greedy phrase laws** — the coordinate greediness law (§3.6)
   and the animate longest-extent law (§3.2). Both are maximal-munch
   tie-breaks over a formally ambiguous CFG: a recursive-descent parser
   gets them for free (greedy loops); a tree-sitter/GLR twin must resolve
   the conflicts greedily (`prec.dynamic`/conflict resolution) and must
   NOT parse-to-fit — the conformance corpus carries inputs (e.g.
   `animate j over 0..1 - 2..3`) that blind-greedy rejects and
   parse-to-fit would accept.
4. **Semantic-only** — the `x`/`y`/`z` enum positions (§1.5), the
   Q1 scalar→vector coercion (§3.7), and the first-class Range sort +
   endpoint-wise arithmetic (§3.6): the grammar parses ordinary
   arguments/operators; the CHECKER reads the enum / coerces the arity /
   sorts the range ops. Zero parser impact; listed only so spec readers
   aren't surprised.

Invariant worth stating: there is **no symbol-table feedback into the
parser** — the parse of a token stream is independent of declared names
(no C-typedef-style lexer hack), before and after the freeze. The places
this bites are stated as fixed lexical rules instead — rule A's
continuation words (§1.6), the `boundary` prefix-word rule (§3.6), the
`empty` atom rule (§1.4), and the animate mode/start-set rule (§3.2) —
all symbol-blind, with W-SHADOW pressure at the binding site where a
binding could collide. What the freeze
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
   rule A on its own output** — not on the source layout. (399 in-statement
   depth-0 newlines in the corpus are legal only because item-1's inserted
   parens enclose them; 5 statements wrap at word operators, legal only via
   rule A's word-alias entries.) Statement-boundary direction verified:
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
    top-level expressions; the `()` empty vector literal; `at world:(…)`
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
11. **Namespace**: no rewrite (reserved set ⊆ current soft-reserved set;
    corpus has zero collisions, zero `result`/`where` bindings).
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
section); none block the codemod.

---

*Cross-references: `GRAMMAR_SPEC_REDTEAM.md` (round-1 findings + corpus
counts), `DEFERRED.md` "Aitna Rust core" (the freeze batch), memory
`aitna-rust-core-plan` (decisions + rationale),
`references/aitna_operational_semantics.md` §1 (current lexer),
`aitna/parser.py` (the reference implementation this replaces at the
freeze).*
