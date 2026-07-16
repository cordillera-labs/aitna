# rust/ — reserved

This directory is reserved for the Cargo workspace: a Rust reimplementation of
the language core (lexer, parser, checker, IR, rig math), targeting wasm so the
editor can compile and realize designs client-side.

Nothing lives here yet. The Python package in `aitna/` is the reference
implementation and stays authoritative until the port passes the same
conformance suites:

- `spec/GRAMMAR_SPEC.md` is the frozen grammar the port implements, and
  `grammar_freeze/grammar_peg.py` is the token-PEG written to transcribe
  mechanically into Rust `peg`.
- `aitna/golden/rigmath_golden.json` is the rig-math contract — any port must
  reproduce it to 1e-9.
- `aitna/golden/ir_wire/*.json` pins the `aitna_ir` wire format the port must
  read and write.

The JS port in `ide/src/pose.mjs` (rig math only) is the worked example: it
conforms against the same golden via `ide/test/pose-conformance.mjs`.
