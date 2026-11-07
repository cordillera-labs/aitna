# rust/ — Rust compiler, geometry engine, CLI and browser realizer

The Rust workspace implements the Aitna language and geometry pipeline: parsing,
checking, compiling to the typed IR, realizing geometry and exporting GLB assets.
The native CLI does not require Blender or Python. The Python implementation in
`aitna/` remains a conformance reference.

## Workspace

- `aitna-core` — parsing, semantic checking, typed IR, geometry, materials,
  deformation and rig mathematics, shared across native and browser targets.
- `aitna-cli` — the native `aitna` command-line binary: `check`,
  `compile --json`, `realize --json`, `export glb` and other commands.
- `aitna-wasm` — the browser/WASM interface and shared GLB realizer; the CLI
  links its native library rather than running a WASM runtime. Build the browser
  bundle through `rust/aitna-wasm/build-wasm.sh`.

For an executable example, see [Getting started](../README.md#getting-started)
and [CLI packaging](../packaging/README.md).

## What's here

`aitna-core` includes the lexer and frozen-grammar parser, as well as the
compiler, typed geometry IR and realization engine.

- `src/token.rs` — `Copy` tokens borrowing `&str` from the source (so `[Tok]` is
  a valid `peg` input); operators are a closed `Op` enum.
- `src/lexer.rs` — the two lexer layers: the scannerless `lex_raw` (with the
  glued/adjacency bit) and `resolve_logical_lines` (the stateful significant-
  NEWLINE insertion of the logical-line rule, §1.6).
- `src/parser.rs` — the token-PEG (`peg` crate) over `[Tok]`, a rule-for-rule
  transcription of `grammar_freeze/grammar_peg.py`: the full expression ladder,
  statements, closures/blocks, shape defs, and the program rule.
- `src/ast.rs` — the parse tree (`Expr` / `Stmt`), mirroring the reference tags.

The **rig pose core** — the runtime animation contract:

- `src/mat4.rs` — `Mat4`, a faithful port of `aitna/bpy/geo.py`'s row-major 4×4
  (same op order, so poses match to floating precision).
- `src/pathmath.rs` — `sample_polyline`, the shared curve parameterization.
- `src/rigmath.rs` — the pose math (`joint_local` / `joint_worlds` /
  `part_worlds` / `track_z_y` / `sweep_value` / `loop_timebase`), a port of
  `aitna/rigmath.py`. Conformance-tested against `rigmath_golden.json`.

The **IR wire model** (`serde` feature):

- `src/ir.rs` — `AssetIR` and its node records, a port of the `aitna_ir` wire
  model + codec (`aitna/ir.py`). Reads and re-emits the wire byte-for-byte
  (`float_roundtrip` gives a correctly-rounded float parser; ryu + sorted maps +
  2-space indent match Python's `json.dumps`). Structural fields are typed; the
  provenance/placement long tail and the symbolic `geo` payloads ride as JSON.
- `src/geo.rs` — the typed symbolic Geo IR (`geo.py` nodes + the `geo_to_json`
  `"$"`-tag codec). The tree the evaluator builds and the realizer bakes;
  `tests/ir_wire.rs` proves it round-trips every geo payload in the goldens
  losslessly. This is the data-model half of `compile_ir`.
- `src/eval.rs` — the **Geo expression evaluator** (the value/geometry half of
  `bpy/evaluator.py`): an `Env` with `let`/`part` resolution, the primitive
  builtins, the pipe transforms (move/bevel/extrude/…), boolean set ops, and
  scalar/vector arithmetic — evaluating an expression to a typed `Geo` tree.
  `tests/eval_geo.rs` proves it reproduces every one of `beacon_tower`'s eight
  part geo trees byte-for-byte (geo trees carry no provenance, so this is exact,
  not modulo-anything).
- `src/compile.rs` — `compile_static`, the assembly slice of `compile_ir` for
  the static subset (only `let`/`part`/`anchor`): parts in declaration order
  with evaluated geo + literal-`move` placement classification, plus `point`
  anchors, into a full `AssetIR`. `tests/eval_geo.rs` reproduces `beacon_tower`'s
  *entire* IR — every part, the anchor, and all sections — matching the golden
  MODULO provenance.

Still to come (the trust/proof boundary): the rest of `compile_ir` — the
assembly-graph harvest for joints / instancing / attach / charts (the reference
`_assembly_graph_with_instances`), then params; then the checker.

Note on IR conformance: the committed `ir_wire` goldens were compiled from
*pre-freeze* source, so their `source_ref` line/col and `source` path encode
pre-freeze text positions the post-freeze parser can't reproduce. The evaluator
port's conformance target is therefore the IR *modulo* `*_source_ref`/`source`
(provenance differs legitimately; the semantic IR — geo trees, joints, edges,
finishes, channels — must match).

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

`tests/rig_golden.rs` reproduces `aitna/golden/rigmath_golden.json` — the
`track_z_y` quats, `sample_polyline` probes, and full per-binding joint/part
world matrices for the fixture assets (joint metadata replayed from the
committed IR fixtures `ide/test/fixtures/*.ir.json`, exactly as the JS port's
`pose-conformance.mjs` does). The port matches the reference to the golden's own
9-decimal rounding floor (~5e-10), i.e. to full floating precision.

`tests/ast_parity.rs` goes further than accept/reject: for every ACCEPT fixture
it compares the Rust parse *tree* against a golden canonicalization of
`grammar_peg.py`'s tuple tree (`tests/corpus_ast/<name>.json`, generated by
`grammar_freeze/gen_ast.py`). So the port is pinned to the reference tree, not
just its verdict. The canonical form is arrays / strings / null / bool (each
grammar_peg tuple → a JSON array; a call's named args → sorted `[key, value]`
pairs), so there are no object-key orderings to reconcile. Regenerate with

```sh
PYTHONPATH=. python3 grammar_freeze/gen_ast.py
```

## Build & test

```sh
cargo test --features aitna-core/serde   # full suite (incl. IR wire round-trip)
cargo clippy --workspace --all-targets --features aitna-core/serde
```

Plain `cargo test` runs the parser/pose suites; the IR-wire round-trip needs the
`serde` feature (the `ir` module is feature-gated).

## The contracts the port must meet

- `spec/GRAMMAR_SPEC.md` is the frozen grammar; `grammar_freeze/grammar_peg.py`
  is its executable token-PEG (what this parser transcribes).
- `aitna/golden/rigmath_golden.json` is the rig-math contract (reproduce to 1e-9;
  the JS port in `ide/src/pose.mjs` is a worked example).
- `aitna/golden/ir_wire/*.json` pins the `aitna_ir` wire format the port reads
  and writes.
