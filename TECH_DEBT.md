# Aitna — Technical Debt

Known shortcuts, coverage gaps, and things that work today but should be cleaned
up. Distinct from `TODO.md` (planned features), `DEFERRED.md` (decisions NOT to do
something), and `RESEARCH.md` (surprising-but-correct behaviour). An entry here is
debt we are carrying on purpose, with the reason and the eventual exit.

---

## The pre/post-freeze parser split (Python reference vs Rust core)

The Python reference parser is **pre-freeze** (`--` line comments, the richer
hand-rolled RD grammar); the Rust core is **post-freeze** (`#` comments, the frozen
grammar). The two cannot parse each other's corpus, so the whole conformance
apparatus is built around the split: `gen_sem.py` writes per-asset verdicts from the
Python side that Rust's `sem_parity.rs` reproduces over the post-freeze twins, and
boundary fixtures must be common-subset. This is a deliberate transitional state,
not the end state.

**The remaining prerequisite to closing it is a Python-reference migration codemod**
— porting the reference (and its corpus) onto the post-freeze grammar so a single
parser is authoritative. Until that runs, expect: two comment syntaxes, twin
corpora, and parser-disjoint forms (E-CALL, W-REL-STAMP, E-INSTANCE, E-PORT
variants, glued-vs-spaced `place(X) of {…}`) unit-tested against reference twins
rather than exercised by the shared corpus.

## `structural_equiv` is being retired in favour of `same_source_equiv`

The old parser-equivalence oracle `structural_equiv` compares through `canon_ast`
(which erased the very fields the parsers disagreed on) and is EXPRESSION-ONLY
(statement-level fields like `ReliefStmt.kind` / `AttachStmt.flip` are never
compared there). `same_source_equiv` (lossless whole-statement schema) is the
replacement and is wired as a `--strict --probes-only` gate in
`rust/aitna-cli/tests/same_source_gate.rs`. `structural_equiv` / `stmt_equiv`
survive only as the PRECEDENCE oracles; the debt is the two-oracle overlap until the
precedence checks are folded in or clearly scoped.

## `Num.ratio` representation residue in the same-source ALLOW list

All five load-bearing parser-divergence classes (param sorts, first-class range, let
annotation, unary op-spelling, √/sqrt sugar) are reconciled and removed from ALLOW,
so `--strict` fails on any revert. `Num.ratio` (`num`/`ratio` spelling of a numeric
literal) is the one remaining representation-class residue still in ALLOW — tiny and
benign, but it is un-gated divergence that should eventually be reconciled or
audit-justified like the others.

## No Python↔Rust IMPORT differential in the gate battery

`import_check.py` is py-vs-py (`parser` vs `parser_postfreeze`) only; Rust import
parity rests on unit tests + inspection. The import layer is fully ported, but the
gate coverage has a hole here. (Adding the gate is tracked in `TODO.md`.)

## `harbor_crane` — a known-broken corpus rig

The `harbor_crane` asset has an unbound `slew` driver; it is a pre-existing broken
rig, now LOUD rather than silent. Left in the corpus as-is; either bind the driver or
retire the asset.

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

## `geo_aabb` is missing the `Geo::Group` arm

`evaluator.py:1358` shares ONE union arm between `G.Group` and `G.Weld`; only
the `Weld` half was ported. A bare `Group` host is unmeasurable in Rust where
the reference measures it.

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

## `IR_DIFFERENTIAL_TRIAGE.md` is stale

It documents the 60-FAIL state. At least one row is known wrong: the
`bullseye_target` REAL-BUG entry (`:88`, RC4a finish-target host-part) is fixed —
that asset's only remaining divergence was the two `ztol` float-format lines, now
also fixed. Either re-triage against the current 10 FAILs or retire the file.

## The conformance corpus is inconsistent with itself (surfaced by making `gen_conformance` safe)

Fixing `gen_conformance.py`'s destructive regeneration turned it into an honest
reporter, and it immediately reported three pre-existing problems. None is
caused by the fix; all were previously masked by the fact that nobody dared run
the script.

1. **28 twins on disk have no `MANIFEST` row.** They are gated by `eval_geo.rs`
   and `test_ir_wire_postfreeze.py` (which reference paths directly) but are
   invisible to `conformance.rs`, `sem_parity.rs` and `gen_ast.py`, which all
   read the MANIFEST. Registering them is a real coverage win — `conformance`
   passes with them added — but it also widens the sem-parity sweep, and they
   currently lack `SEM_EXPECT`/`W_EXPECT` rows, so both sweeps fail until those
   are generated. Deliberate follow-up, not a regeneration side effect.
2. **13 committed twins differ from what `emit_postfreeze` now produces**, and
   the difference is an EMITTER BUG, not staleness: juxtaposed clause syntax is
   mis-emitted, `0..tau rest: 0` → `0..tau(rest: 0)`, which rebinds `rest:` from
   a joint clause to a call argument. A blind `--update` would corrupt all 13.
   Fix the emitter before accepting that drift. (Independently hit while
   authoring `where_probe` during the tail-port campaign, and worked around
   there by dropping `rest:`.)
3. **The oracle has grown a negative (`_neg_08`, `cube(1)`) that was never
   committed** — so one "must reject" case has no fixture.

Exit: fix the emitter (2), then regenerate with `--update` and review the diff,
then decide on (1) with the EXPECT rows generated alongside.
