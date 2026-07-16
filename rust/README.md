# rust/ — the Rust language core (in progress)

A Rust reimplementation of the Aitna language core (lexer → parser → checker →
IR → rig math), targeting wasm so the editor can compile and realize designs
client-side. The Python package in `aitna/` stays the reference implementation
until the port passes the same conformance suites.

## What's here

`aitna-core` — the **front stage**: lexer and the frozen-grammar PEG parser.

- `src/token.rs` — `Copy` tokens borrowing `&str` from the source (so `[Tok]` is
  a valid `peg` input); operators are a closed `Op` enum.
- `src/lexer.rs` — the two lexer layers: the scannerless `lex_raw` (with the
  glued/adjacency bit) and `resolve_logical_lines` (the stateful significant-
  NEWLINE insertion of the logical-line rule, §1.6).
- `src/parser.rs` — the token-PEG (`peg` crate) over `[Tok]`, a rule-for-rule
  transcription of `grammar_freeze/grammar_peg.py`: the full expression ladder,
  statements, closures/blocks, shape defs, and the program rule.
- `src/ast.rs` — the parse tree (`Expr` / `Stmt`), mirroring the reference tags.

Still to come (the trust/proof boundary): the checker, the typed IR, and the rig
math (`aitna/golden/rigmath_golden.json`, reproduce to 1e-9).

## Conformance

`tests/conformance.rs` pins the parser to the Python reference: for every
committed corpus file plus the oracle's negatives and boundary cases, the Rust
parser must agree with `grammar_freeze/grammar_peg.py` on accept/reject. The
fixtures under `tests/corpus/` (post-freeze source + the reference's verdict) are
generated from the repo root with

```sh
PYTHONPATH=. python3 grammar_freeze/gen_conformance.py
```

Regenerate them whenever the corpus or the reference grammar changes.
`tests/smoke.rs` additionally locks the load-bearing corners (parenthesized
calls, `@`/range greed, `empty(Solid)`, pipe twins, the animate domain, the
logical-line rule).

## Build & test

```sh
cargo test              # smoke + corpus conformance
cargo clippy --all-targets
```

## The contracts the port must meet

- `spec/GRAMMAR_SPEC.md` is the frozen grammar; `grammar_freeze/grammar_peg.py`
  is its executable token-PEG (what this parser transcribes).
- `aitna/golden/rigmath_golden.json` is the rig-math contract (reproduce to 1e-9;
  the JS port in `ide/src/pose.mjs` is a worked example).
- `aitna/golden/ir_wire/*.json` pins the `aitna_ir` wire format the port reads
  and writes.
