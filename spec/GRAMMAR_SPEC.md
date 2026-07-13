# Aitna Grammar Specification — POST-FREEZE TARGET (DRAFT)

> **STATUS: DRAFT (2026-07-12) — the red-team target for the grammar freeze.**
> This describes the language **after** the mandatory freeze batch
> (`DEFERRED.md` "Aitna Rust core", memory `aitna-rust-core-plan`):
> parenthesized expression calls · `rest:` DOF clause · newline rule A ·
> namespace law · `.axis`/`frame(<axis>)` · `√` as a prefix operator.
> It does NOT describe the current Python parser; §7 lists the delta.
> The current grammar is deliberately not formalized — its heuristic stop
> rules and whitespace sensitivities do not fit EBNF, which is the point of
> the freeze.
>
> Execution plan: red-team this document → the migration codemod targets it →
> a tree-sitter grammar is derived from it (corpus-tested, the executable
> twin) → the Rust parser implements it, conformance-diffed against the
> Python parser over the migrated corpus (the parser analog of the rigmath
> golden vectors).
>
> Notation: W3C-style EBNF. `::=` defines; `|` alternates; `?` optional;
> `*`/`+` repetition; `(…)` groups; terminals in single quotes; token
> classes in CAPS. All rules operate on the token stream of §1 (after
> logical-line assembly), never on raw characters.

---

## 1. Lexical structure

### 1.1 Source

UTF-8 text. The language uses a small set of unicode operator symbols; every
unicode spelling has an ASCII twin (policy: memory `aitna-unicode-policy`):
`∪`/`union`, `∩`/`intersect`, `∖`/`difference`, `∂`/`boundary`, `∅`/`empty`,
`√`/`sqrt`, and the named constants (`π`/`pi`, `τ`/`tau`, `ℯ`/`euler`,
`φ`/`phi`, `ϖ`/`varpi`).

### 1.2 Comments

`--` begins a comment that runs to end of line. It is the only comment form.
Suppression directives (`-- aitna-ignore: …`) are comments with meaning to
the *diagnostic* layer only; the grammar does not see them.

### 1.3 Tokens

```
NEWLINE   end of a LOGICAL line (§1.6) — a statement terminator
IDENT     [a-z_][A-Za-z0-9_]*          lowercase-initial: names, heads, keywords
SORT      [A-Z][A-Za-z0-9_]*           uppercase-initial: sort/type names ONLY
NUM       digits with one optional '.', optionally leading '.', optionally a
          GLUED '%' suffix (a ratio literal: 20% = 0.2). '..' never folds
          into a NUM (it is the range operator).
STR       '"…"' or '…'  — no escape sequences (import paths, image data)
LABEL     IDENT immediately followed by a GLUED ':' (no space): a named-
          argument / clause label ('height:', 'to:'). A SPACED ':' is the
          annotation colon, a separate symbol token.
SYM       one of:  |>  ..  ->  <=  >=  ==  !=  ∪  ∩  ∖  ∂  ∅  √
                   ( ) [ ] { } , : * / + - < > = @ .
```

Lexical laws:

- **Capitalization is lexical class.** An uppercase-initial word is a `SORT`
  token; binding positions require `IDENT`, so user names are lowercase-
  initial by construction. (This is today's behavior, promoted to law.)
- **`%` glues.** A `%` adjacent to digits is part of the NUM (ratio
  literal). A free-standing `%` is a lexical error steering to `mod(x, n)`.
  There is no infix modulo. *(Decided permanent, 2026-07-12.)*
- **Labels glue.** `name:` with no space is a LABEL; `name :` is an IDENT
  followed by the annotation colon. This is the one deliberate whitespace
  sensitivity that survives the freeze — labels are atoms, annotations are
  punctuation, and the corpus style already never spaces a label.
- **`•` is reserved** (lexes as a symbol, no grammar rule consumes it) for a
  future dot product.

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
words (`on`, `of`, `in`, `over`, `as`, `along`, `from`, `with`, `at`,
`reversed`, `flip`), operator words (`union`, `intersect`, `difference`,
`boundary`, `empty`), and enum words (`x`, `y`, `z`, easing names, anim
modes) — is **unreserved**. Clause/operator/enum words are *contextual*:
they have their special meaning only in the grammatical positions given
below, and are ordinary IDENTs everywhere else. A user binding shadows any
unreserved word within its scope (declared-wins; the W-SHADOW/W-NAME-CONST/
I-LABEL-NAME lints apply style pressure but never block).

> Forward-compatibility guarantee: because heads are unreserved, adding a
> new builtin can never break an existing program.

### 1.5 The `x`/`y`/`z` enum positions

`x`, `y`, `z` are ordinary identifiers. In the specific labeled positions
that consume an axis *name* (`mirror(axis: x)`, and any future axis-enum
argument), they are read as enum constants of that argument, not as
references. *(Decided: the global special-case retires; the enum reading is
scoped to the consuming argument position.)*

### 1.6 Logical lines — newline rule A (decided 2026-07-12)

The lexer tracks bracket depth across `( ) [ ] { }`. A physical newline
produces a `NEWLINE` token **unless** a continuation context holds, in which
case it is whitespace:

1. bracket depth > 0 (inside any unclosed `(…)`, `[…]`, `{…}`), or
2. the last token on the line is a binary operator (`+ - * / ∪ ∩ ∖`, the
   comparison operators), `|>`, `=`, `->`, `,`, or a LABEL, or
3. the first token of the next line is `|>`, a binary operator, `->`, or a
   clause LABEL/word (`to:` `by:` `at:` `roll:` `with:` `uv:` `depth:`
   `on` `of` `along` `from` `over` `in` `as` `reversed` `flip`).

Consecutive NEWLINEs collapse to one. A NEWLINE terminates the current
statement; statements may also be separated by `}` closing a body. There are
no semicolons.

> This retires the pre-freeze heuristics entirely: statement keywords are no
> longer parser stop-words, the `IDENT =` lookahead is gone, and whitespace
> around `-` carries no meaning (see §3.6).

---

## 2. Compilation units

```
program        ::= NEWLINE* toplevel (NEWLINE+ toplevel)* NEWLINE* EOF

toplevel       ::= import_stmt
                 | fn_def
                 | let_def
                 | shape_def
                 | value_def                 (* name = expr — a top-level let *)

import_stmt    ::= 'import' STR ('as' IDENT)?
shape_def      ::= IDENT '=' 'shape' '{' shape_body '}'
value_def      ::= IDENT '=' expr
```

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
param_stmt     ::= 'param' binding_name ':' kind_name
                   ('in' domain)? ('=' expr)?
kind_name      ::= IDENT                       (* distance, angle, ratio, count, … *)
domain         ::= range
                 | '<' add_expr (',' add_expr)* '>'      (* choice set *)

let_def        ::= 'let' binding_name (':' sort_ann)? '=' expr
fn_def         ::= 'fn' IDENT '(' fn_params? ')' (':' sort_ann)? '=' fn_body
fn_params      ::= fn_param (',' fn_param)*
fn_param       ::= binding_name (':' sort_ann)?
fn_body        ::= expr | '{' block_body '}'

part_stmt      ::= 'part'    IDENT '=' expr
anchor_stmt    ::= 'anchor'  IDENT '=' expr
surface_stmt   ::= 'surface' IDENT '=' expr

binding_name   ::= IDENT                      (* not a reserved word, §1.4 *)
sort_ann       ::= SORT | IDENT               (* Solid, Frame, Material, distance… *)

where_stmt     ::= 'where' expr
```

Note: `param x: kind = default` keeps `=` for its default — a param has no
coupled form, so no pun arises. The DOF clause is the only place `=` was
ambiguous, and it changes (§3.4).

### 3.2 Animation

```
animate_stmt   ::= 'animate' IDENT anim_item*
anim_item      ::= anim_mode
                 | ('over')? range
                 | 'period:' postfix_or_block
                 | 'rate:'   postfix_or_block
                 | 'ease:'   postfix_or_block
anim_mode      ::= 'loop' | 'pingpong' | 'once'
```

Items may appear in any order; each slot at most once. (The order freedom is
deliberate — agents shouldn't memorize a slot order.)

### 3.3 Relations: attach

```
attach_stmt    ::= 'attach' postfix attach_clause*
attach_clause  ::= 'to:'   postfix
                 | 'by:'   postfix
                 | 'at:'   postfix
                 | 'roll:' postfix
                 | 'flip'
```

Clause operands are `postfix` (a name, port read, or parenthesized
expression) — never a bare operator expression — so clause boundaries are
always delimited.

### 3.4 Relations: joints, and the DOF clause (`rest:` — decided 2026-07-12)

```
joint_stmt     ::= 'joint' IDENT '=' joint_kind postfix
                   ('on' postfix)? joint_clause* dof_clause?
joint_kind     ::= 'hinge' | 'spin' | 'slide' | 'travel'
joint_clause   ::= 'to:' postfix | 'by:' postfix | 'reversed'

dof_clause     ::= '->' IDENT dof_spec
dof_spec       ::= ':' kind_name ('in' domain)? ('rest:' expr)?   (* independent *)
                 | '=' expr                                        (* coupled *)
```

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
finish_stmt    ::= 'finish' postfix finish_clause*         (* with: required *)
finish_clause  ::= 'with:' postfix | 'uv:' IDENT

relief_stmt    ::= ('emboss' | 'engrave') postfix relief_clause*  (* depth: required *)
relief_clause  ::= 'depth:' postfix | 'with:' postfix

emit_stmt      ::= 'emit' (list_lit | expr)
```

### 3.6 Expressions

Precedence, loosest → tightest (each rule left-associative unless noted):

```
expr           ::= range
range          ::= or_expr ('..' or_expr)?                 (* non-associative *)
or_expr        ::= and_expr (('∪' | '∖' | 'union' | 'difference') and_expr)*
and_expr       ::= cmp_expr (('∩' | 'intersect') cmp_expr)*
cmp_expr       ::= add_expr (('<'|'>'|'<='|'>='|'=='|'!=') add_expr)*
add_expr       ::= mul_expr (('+' | '-') mul_expr)*
mul_expr       ::= pipe_expr (('*' | '/') pipe_expr)*
pipe_expr      ::= at_expr ('|>' at_expr)*
at_expr        ::= unary ('@' at_coord)*
at_coord       ::= range                                    (* a number, (u,v), lo..hi, center, axis *)
unary          ::= '-' unary
                 | ('∂' | 'boundary') unary
                 | '√' unary
                 | postfix
postfix        ::= atom postfix_op*
postfix_op     ::= call_args                                (* f(…) — GLUED '(' *)
                 | '[' expr ']'                             (* subscript — GLUED '[' *)
                 | '.' IDENT                                (* field / port read *)
                 | call_clause                              (* §3.7 *)
atom           ::= NUM | STR | IDENT | SORT
                 | '∅' | 'empty' SORT?
                 | paren | list_lit | closure

paren          ::= '(' expr (',' expr)* ')'
                   (* one item = grouping; two+ = a vector literal (a,b,c) *)
list_lit       ::= '[' (expr (',' expr)*)? ']'
```

Whitespace notes (the *only* two that remain, both at the token level):

- A call's `(` and a subscript's `[` are **glued** to their base. A spaced
  `(…)` is a parenthesized expression/vector in whatever position it
  occupies; a spaced `[…]` is a list literal. (With parenthesized calls and
  no juxtaposition this rarely matters, but it keeps `f (x, y)` — a
  stylistic space — a loud error rather than a silent vector.)
  *Red-team: alternatively allow the spaced form for calls; see §8-Q3.*
- `-` is infix in `add_expr` and prefix in `unary`; with no juxtaposed
  arguments the two never compete, so **whitespace around `-` carries no
  meaning**. `√` likewise is a plain prefix operator: `√2`, `√ 2`, `√x`,
  `√(a+b)`, `√√2` — gluedness is style (S-SQRT prefers glued), not grammar.

Unary binds looser than postfix: `-deg(20)` and `√x.len` negate/root the
whole postfix value (`√(x.len)`, `-(deg(20))`).

### 3.7 Calls, arguments, clauses

```
call_args      ::= '(' (call_arg (',' call_arg)*)? ')'
call_arg       ::= LABEL expr                               (* named:  height: h *)
                 | expr                                     (* positional *)

call_clause    ::= 'of' (closure | of_list)                 (* the body clause *)
                 | 'of' postfix
                 | 'on' postfix                             (* chart/layout host *)
                 | 'along' postfix
                 | 'from' postfix
                 | 'with' postfix                           (* connect … with strut *)
of_list        ::= list_lit                                 (* of [a, b] — a cycle *)
```

Clauses are **postfix suffixes on a call**, after the closing paren:

```aitna
part bank  = place(ring(count: tanks, radius: 0.9)) of { tank }
part plate = sweep(disc(0.05)) along rail
surface sh = planar on base normal:(0,0,1)        -- ← see red-team Q2
```

A clause operand is a `postfix` (or the `of` block/list) — an operand that is
itself piped or composed must be parenthesized (`along (rail |> r)`), exactly
as today. `of { … }` takes a closure; `of [ … ]` takes a cycle list; `of`
with a bare postfix is the element form used by chart layouts.

### 3.8 Closures and blocks

```
closure        ::= '{' (closure_params '->')? block_body '}'
closure_params ::= closure_param ((',')? closure_param)*
closure_param  ::= binding_name (':' sort_ann)?

block_body     ::= (let_def | fn_def)* ('result' expr | expr)
```

`result` is required when the block declares locals (the result expression
is otherwise ambiguous against the last binding's RHS) and is a reserved
word (§1.4), so the pre-freeze block-depth scoping of `result` is gone.
Shape-level statements (`part`, `emit`, …) are not permitted in a block: a
block denotes a value.

The `->` params-vs-body decision requires bounded lookahead to the first
`->` at brace depth 0 (as today); a tree-sitter/GLR implementation resolves
it structurally. *(Red-team Q4 offers an LL(k)-friendly alternative.)*

---

## 4. Precedence and associativity summary

| level (loose → tight) | operators | assoc |
|---|---|---|
| range | `..` | none |
| union | `∪` `∖` (`union`, `difference`) | left |
| intersect | `∩` (`intersect`) | left |
| compare | `<` `>` `<=` `>=` `==` `!=` | left |
| additive | `+` `-` | left |
| multiplicative | `*` `/` | left |
| pipe | `\|>` | left |
| at | `@` | left |
| unary | `-` `∂` `√` (prefix) | right |
| postfix | `f(…)` `x[i]` `.field` clauses | left |

Notable (inherited from today, worth confirming at red-team): **`|>` binds
tighter than `*`/`+`** — `a |> f() * 2` is `(a |> f()) * 2` — and `@` binds
tighter than `|>` — `s @ (u,v) |> f()` pipes the sampled frame. Both match
the current parser and the corpus's parenthesization habits.

---

## 5. Sugar that survives (desugar, not grammar)

- `spin` → `hinge` + cyclic DOF + auto-`loop` (§3.4).
- `√x` → `sqrt(x)`.
- Operator words → symbols (`union` → `∪`, etc.).
- `empty Sort` → typed empty literal; bare `∅` untyped.
- LABEL clause words on statements (`to:`/`by:`/…) are statement grammar,
  not call arguments.

---

## 6. What is (and is not) context-sensitive

Post-freeze the language is **context-free with a stateful lexer**. The
precise inventory, by kind:

1. **Stateful lexer — logical-line assembly** (§1.6): NEWLINE-vs-whitespace
   needs bracket depth + the line-edge tokens. The Python
   implicit-line-joining class; the parser sees a clean token stream;
   tree-sitter implements it as a standard external scanner.
2. **Whitespace-significant token rules** (regular, adjacency-only):
   glued `%` (ratio literal) and the glued LABEL colon (`name:` vs
   `name :`). These two carry MEANING. The glued `(`/`[` postfix rule
   (§3.6) DEMOTES post-freeze from disambiguation to error quality: with
   juxtaposition gone, two adjacent primaries are invalid outright, so
   gluedness only selects between "call" and a steered parse error.
3. **Non-LL(k), still context-free — closure parameters** (§3.8): params
   vs body needs the depth-0 `->` scan. Not context-sensitivity — an
   implementation-strategy note (recursive descent: bounded scan; GLR /
   tree-sitter: resolved structurally).
4. **Semantic-only — `x`/`y`/`z` enum positions** (§1.5): the grammar
   parses an ordinary named argument; the CHECKER reads the enum. Zero
   parser impact; listed only so spec readers aren't surprised.

Invariant worth stating: there is **no symbol-table feedback into the
parser** — the parse of a token stream is independent of declared names
(no C-typedef-style lexer hack), before and after the freeze. What the
freeze removes is the heuristic layer, which was symbol-independent but
unspecifiable: statement-keyword stop-words, the `IDENT =` lookahead,
spaced-minus arg splitting, greedy juxtaposed argument gathering,
block-scoped `result`, and the `√` operand-class restriction.

---

## 7. Delta from the pre-freeze grammar (the migration codemod's checklist)

1. **Calls**: juxtaposed arguments → parenthesized argument lists.
   `cyl 0.05 0.2` → `cyl(0.05, 0.2)`; `box (-1,-1,0) (1,1,2)` →
   `box((-1,-1,0), (1,1,2))`; `place (ring count:6 radius:0.4) of { bolt }`
   → `place(ring(count: 6, radius: 0.4)) of { bolt }`. Statement clause
   spellings (`attach … to:… by:…`) are unchanged.
2. **DOF clause**: `-> a: kind in lo..hi = d` → `-> a: kind in lo..hi
   rest: d` (drop `rest:` when d = 0); coupled `-> a = expr` unchanged.
3. **Newlines**: insert nothing — verify every statement boundary in the
   corpus coincides with rule A (expected: 100%; any exception is a
   hand-fix + a note here).
4. **`√`**: no rewrite (all corpus uses are glued and stay valid).
5. **`.axis` / `@ axis`**: `p @ axis` → `frame(p.axis)` where a Frame is
   consumed, `p.axis` where an Axis is (13 sites, all joint targets —
   expect `p.axis` everywhere; rig-identity proof required).
6. **Namespace**: no rewrite (reserved set ⊆ current soft-reserved set).
7. Proof obligations: corpus-wide vertex-hash + rig-identity equality
   pre/post migration (the Axis-sort/of-drop precedent), cheatsheet
   rewritten against this spec, fuzzer generators re-targeted, goldens
   unchanged.

---

## 8. Red-team questions (resolve before the codemod)

- **Q1 — vector arguments.** Post-parens, is `move(0, 0, 1)` three scalars
  (arity error today's `move` takes one vector) or sugar for `move((0,0,1))`?
  Options: (a) keep vectors explicit — codemod writes `move((0, 0, 1))`;
  (b) allow N-scalar → vector coercion at the checker for vector-typed
  params. (b) reads better and is agent-friendly; (a) is simpler. Leaning
  (b), decided at red-team.
- **Q2 — selector heads.** `planar on base normal:(0,0,1)` today is a call
  head with an `on` clause and a named arg, no positional args. Post-parens,
  is it `planar(normal: (0,0,1)) on base` (uniform: args in parens, clauses
  after) or does the argless-paren form allow omission (`planar on base
  normal:(0,0,1)` as pure clause/label suffixes)? Uniformity says the
  former; the corpus reads like the latter. Must pick one; the codemod
  depends on it.
- **Q3 — glued `(` for calls.** With juxtaposition gone, is the glued-`(`
  rule still load-bearing, or can `f (x)` be tolerated as a call? Keeping it
  strict preserves one error class (accidental vector where a call was
  meant); relaxing it removes the last call-site whitespace rule. Leaning
  strict-with-steer.
- **Q4 — closure params without lookahead.** `{ i: index -> … }` needs the
  arrow scan. Alternative: require a sigil (`{ |i| … }`-style) — rejected on
  aesthetics? Or accept the bounded scan as spec (tree-sitter and recursive
  descent both handle it). Leaning: accept the scan, document it.
- **Q5 — `on` in three roles** (chart host / layout host / joint parent).
  All three are clause positions and never ambiguous grammatically;
  confirm no rule in this spec makes them collide (they attach to different
  productions). Believed fine; verify with the tree-sitter corpus tests.
- **Q6 — reserved-word set.** Is reserving `result` globally (vs today's
  block-scoped) acceptable? Corpus checked (2026-07-12): zero bindings named
  `result` or `where` across programs/assets/lib/showcase — RESOLVED, reserve
  both globally.

---

*Cross-references: `DEFERRED.md` "Aitna Rust core" (the freeze batch),
memory `aitna-rust-core-plan` (decisions + rationale),
`references/aitna_operational_semantics.md` §1 (current lexer),
`aitna/parser.py` (the reference implementation this replaces at the
freeze).*
