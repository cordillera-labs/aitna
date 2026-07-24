# Contributing to Aitna

## Developer Certificate of Origin

Contributions are accepted under the [Developer Certificate of Origin](https://developercertificate.org/)
(DCO). There is no CLA. Sign off each commit to certify you wrote the patch or
otherwise have the right to submit it under the project's licenses:

```
git commit -s
```

which appends a line to your commit message:

```
Signed-off-by: Your Name <your.email@example.com>
```

Contributions are licensed under the project's dual `MIT OR Apache-2.0` terms
(see [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE)).

## Running the tests

The language core is **stdlib-only** — no third-party packages, nothing to install:

```bash
python3 -m aitna.run_tests        # checker + evaluator + IR suites
python3 -m aitna.test_rigmath     # pure rig math + the golden pose vectors
python3 -m aitna.test_ir_wire     # IR wire-format golden conformance
```

The grammar conformance harness pins the frozen grammar (see `spec/GRAMMAR_SPEC.md`).
Run from the repo root, with the root on the path so the scripts can import `aitna`:

```bash
PYTHONPATH=. python3 grammar_freeze/oracle.py             # corpus acceptance
PYTHONPATH=. python3 grammar_freeze/structural_equiv.py   # expression equivalence
PYTHONPATH=. python3 grammar_freeze/stmt_equiv.py         # statement equivalence
PYTHONPATH=. python3 grammar_freeze/canon_completeness.py # canon field coverage
PYTHONPATH=. python3 grammar_freeze/comment_preserve.py   # comment fidelity
PYTHONPATH=. python3 grammar_freeze/clause_binding.py     # a clause never binds as a call arg
```

Three more oracles read a GENERATED, gitignored tree (`corpus_postfreeze/`) that
does not exist in a fresh clone or a new worktree. Materialize it first, and
re-materialize it after any change to the pre-freeze parser or the emitter — a
snapshot left to rot reports drift that traces to the snapshot, not to the code:

```bash
PYTHONPATH=. python3 grammar_freeze/apply_codemod.py          # writes corpus_postfreeze/ + self-verifies
PYTHONPATH=. python3 grammar_freeze/parser_swap_ir_equiv.py   # pre- vs post-freeze front-end → identical wire IR
PYTHONPATH=. python3 grammar_freeze/import_check.py           # identical module graphs through both front-ends
```

The geometry backend needs [Blender](https://www.blender.org/) (5.x) and runs
headless. It is optional — the parser, checker, IR, and rig math do not need it:

```bash
blender --background --python aitna/bpy/test_geo.py
python3 -m aitna.bpy.transpile FILE.aitna --res 640
```

The editor lives in `ide/` (see [ide/README.md](ide/README.md)):

```bash
cd ide && npm install
npm test      # pose-conformance: the JS port vs the Python reference
npm run smoke # end-to-end browser smoke (needs chromium)
```

## Two rules worth knowing before you send a patch

**The golden files are contracts, not fixtures.** `aitna/golden/rigmath_golden.json`
is what any port of the rig math (the JS one in `ide/src/pose.mjs`, the planned
Rust/wasm core) must reproduce to 1e-9. `aitna/golden/ir_wire/*.json` pins the
`aitna_ir` wire format. A diff in either is a semantic change to a published
contract and gets reviewed as one — regenerate deliberately (`REGOLD=1`,
`--update`), never to make a red test go green.

**The spec is normative.** `spec/` holds the grammar, the operational semantics,
and the IR contract. Behaviour changes land in the spec and the conformance
suites together, not in the implementation alone.

## Adding a differential probe (the recipe, and why each step matters)

A "probe" is a small `.aitna` asset minted to pin one construct byte-exactly.
Every step below exists because skipping it has silently cost us coverage:

1. **Author it in `aitna/eval/programs/` in PRE-freeze syntax: `--` comments,
   never `#`, and juxtaposed calls (`grid rows:2 cols:6 on face of { … }`),
   never a parenthesized call followed by a clause.** `aitna/eval/programs/`
   is the *pre-freeze source* tree; the post-freeze spelling lives in the
   generated twin (`corpus_postfreeze/`, `rust/aitna-core/tests/corpus/`).
   A source the pre-freeze reference cannot read shows up in
   `grammar_freeze/ir_equiv.py` as `ref-fail parse: …` and is **invisible to
   the whole-corpus differential** — and to `oracle`, `stmt_equiv`,
   `structural_equiv`, `comment_preserve`, `clause_binding`,
   `same_source_equiv`, `parser_swap_ir_equiv`, `import_check`, `import_equiv` and
   `apply_codemod`, all of which enter through that parser. That invisibility
   is how a gap spanning 65 corpus shapes survived a campaign that believed
   the construct was fully ported.

   **The comment marker is the cheap half of this rule; the call syntax is the
   expensive half.** Measured 2026-07-23 over the 28 then-unreadable sources:
   only 5 (`tex_channels/flow/grain/image/patterns_probe`) were pure
   `#`-comment faults and converted cleanly. The other 23 (the 22 remaining
   `#`-commented probes plus `sample_probe.aitna`, which has no comments at
   all) fail on **`f(args) on X` / `f(args) of { … }` / `sweep(p) along rail`
   — a parenthesized call followed by a clause, which is a post-freeze-ONLY
   grammar shape.** Pre-freeze wants juxtaposition with space-separated named
   args and no commas (`planar on panel normal:(0,0,1)`,
   `grid rows:4 cols:3 on zone of { key }`). Converting those 23 is a real
   source rewrite, not a marker swap — see DEFERRED.md, "Registering the 38
   unregistered corpus twins".
2. **Generate the post-freeze twin with
   `grammar_freeze.apply_codemod.migrate_one(source)`** — never hand-write it.
   The codemod also rewrites juxtaposition; a hand-written twin diverges from
   what `ir_equiv` actually materializes.
3. **Register the twin in `rust/aitna-core/tests/corpus/MANIFEST`** (sorted) and
   run `python3 -m grammar_freeze.gen_ast --update` for its `corpus_ast` golden.
   (`gen_ast` is a DRY RUN by default now, like `gen_conformance` — bare it
   reports drift and writes nothing; `--update` writes, `--prune` removes
   orphans.) Without the MANIFEST row the conformance/AST sweeps never see it —
   and a later `gen_conformance.py` run, which rebuilds `tests/corpus` FROM the
   MANIFEST, **deletes the twin** and silently breaks whatever gate hangs off it.
4. **`gen_conformance.py` is a dry run by default** — it reports what it would
   change and writes nothing, so running it is safe and is in fact the quickest
   way to see whether the corpus has drifted. `--update` applies the writes and
   `--prune` deletes orphans; both want a reviewed diff. (It used to `rm` the
   whole directory on every run, which ate the `#`-syntax probe twins and the
   `SEM_EXPECT`/`W_EXPECT`/`I_EXPECT` manifests that
   `gen_sem.py` owns in the same directory. It now owns only `*.aitna` +
   `MANIFEST` and never deletes a twin it cannot regenerate.)
   **Read the "no MANIFEST row" bucket, not just the drift one.** They overlap on
   purpose — a twin appears in every list it qualifies for. A twin that is BOTH
   unregistered and text-drifted used to surface only as drift, which is how ten
   layer probes stayed invisible to `conformance.rs` / `sem_parity.rs` / `gen_ast`
   while the tool reported 28 unregistered twins instead of 38.
5. **A probe that carries ANY reference diagnostic needs its `corpus/*_EXPECT`
   row** — `SEM_EXPECT` for the E-tier, `W_EXPECT` for any `W-` row, `I_EXPECT`
   for any `I-` row (with its fire COUNT). `gen_ast` will not supply them and the
   matching `sem_parity::corpus_matches_*_expect` sweep will fail. All three
   compare UNFILTERED in both directions, so an unrecorded row is a failure
   whether Rust emits it or not. Re-run `gen_sem.py` rather than hand-editing a
   manifest; prefer renaming a local (e.g. away from an operator head, which
   trips `W-SHADOW-HEAD`) over freezing an avoidable diagnostic.
5b. **Audit the whole surface, not just the frozen tiers**:
   `PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna python3
   grammar_freeze/diag_surface.py` compares EVERY diagnostic code, counted, over
   every asset with a registered twin, and exits non-zero on any divergence. Run
   it after touching either checker — it is the only check that sees a code no
   manifest happens to mention. (Set `AITNA_RUST_BIN` explicitly: it defaults to
   the debug build, which is easy to leave stale.)
6. **Add the pair to `ASSETS` in `aitna/test_ir_wire_postfreeze.py`, mint with
   `--update`, and assert from `rust/aitna-core/tests/eval_geo.rs`.** New `Geo`
   variants also need an `ir_wire.rs` round-trip case — `Geo` deserialization
   loud-errors on an unmodeled tag.

**Normative-first, always:** author the probe → mint the golden from the
REFERENCE → eyeball the values → *then* make Rust match. Minting from Rust and
calling it green is how a port ratifies its own bugs.

**Give the gate teeth.** A gate that cannot fail is not a gate: perturb the
implementation (drop an `abs`, factor a polynomial with Horner, force a flag)
and confirm the test fails at a specific value before you trust it. Check the
**exit code**, not the printed verdict, and not through a pipe (a pipe reports the
last command's status). A tool that prints FAIL and exits 0 is documentation.

## The `ir_equiv` baseline (read this before you re-pin it)

`grammar_freeze/ir_equiv.py --gate` compares the whole-corpus Python↔Rust IR-wire
matrix against the committed ratchet `grammar_freeze/ir_equiv_baseline.json`, and
`rust/aitna-cli/tests/ir_equiv_gate.rs` runs it under `cargo test`. FAIL > 0 is
not red on its own — the ratchet is a count, and the port has historically
carried a known enumerated tail. **Movement is red, in either direction.**
(Since C4a landed the baseline FAIL is **0**, so any FAIL at all is now also a
wrong-way move.)

* **Wrong-way move** (PASS or PASS+PROV-ONLY fell; SKIP, FAIL or ref-fail rose):
  a port regression. Fix the shape the report names. Do **not** re-pin to go green.
* **Right-way move**: you improved the port. Record it:

      PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \
          python3 -m grammar_freeze.ir_equiv --update-baseline

  and commit the JSON **in the same commit as the change that earned it**. The
  moved number in the diff is the review surface — that is the entire procedure.

Two things the gate also refuses, both because they once hid a real divergence:
a **stale Rust binary** (older than `rust/**`; rebuild, or set
`AITNA_ALLOW_STALE_BIN=1` deliberately), and a **new `*source_ref` key name** that
would be excused as provenance without anyone having looked at it.
