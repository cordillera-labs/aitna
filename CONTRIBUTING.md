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
