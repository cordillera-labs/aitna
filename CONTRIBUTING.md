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

## What to run

| Your change | Run | CI |
|---|---|---|
| a model in `aitna/gallery/` or `aitna/environments/` | `python3 tools/ci/models.py aitna/gallery/NAME.aitna`, with a release CLI, and `cargo test --release -p aitna-cli --test models NAME::` in `rust/`. No golden, no bake, no gate. | `models.yml` |
| the compiler: `rust/`, `aitna/*.py`, `aitna/bpy/`, `aitna/eval/programs/`, the spec | the Python gate, the Rust tests, and the gates of the fixed set below | `gates.yml`, `release-cli-deb.yml`, `blender.yml` |
| nothing: each day, on `main` | every program and model in every gate, and all Blender suites | `conformance-daily.yml` |

`grammar_freeze/corpus.py` holds the rule for which program runs where (DECISIONS, "Conformance tests the kernels and not
the models"). A new test program is in the fixed set at once. Put it into `grammar_freeze/daily_only.txt` when it is long and
tests nothing that a shorter one does not. A line can also name one golden tree, for a program that is slow in one tier. When the daily run finds a difference, write a small neutral program that shows
it, as in "Adding a differential probe".

```bash
gh workflow run conformance-daily.yml --ref BRANCH      # the full run on a branch, before a large change of a kernel
python3 grammar_freeze/daily.py run --store /tmp/store --out /tmp/verdict.json   # the same on your machine: hours
                                                                                # with an empty store
```

A test of ONE model goes to `rust/aitna-cli/tests/models`, and only the daily run and a change of that model run it. A test of the
compiler uses a small program of its own, and no showcase model. `mechanism_probe` has each kind of motion, and `paint_probe` four patterns:
take one of these before you write a new one.

A release needs a green daily run on its tree. `release-cli-deb.yml` stops without one and prints the command that starts it.

## Running the tests

The language core is **stdlib-only** — no third-party packages, nothing to install:

```bash
python3 -m aitna.tests --no-geo   # THE standard Python gate: run_tests +
                                  # test_eval + test_ir + test_ir_wire +
                                  # import_guard + test_arrange + rigmath +
                                  # signatures + picks + naming_law + library_compat, one exit code
python3 -m aitna.tests            # the full matrix — adds the two Blender
                                  # suites (test_geo, test_rig_parity)
```

Sign off on the aggregate, not on a subset. The individual modules exist for
targeted debugging:

```bash
python3 -m aitna.run_tests        # checker + diagnostics only
python3 -m aitna.test_rigmath     # pure rig math + the golden pose vectors only
python3 -m aitna.test_ir_wire     # IR wire-format golden conformance only
python3 -m aitna.test_ir          # canonical IR laws + IDE edit/rewrite only
python3 -m aitna.test_fmath       # fmath == the libm crate, bit for bit
python3 -m aitna.test_naming_law  # a `let` does not change the result (--rust, --full)
```

Both front ends compute their transcendentals with ONE algorithm: the `libm`
crate on the Rust side, its pure-Python port `aitna/fmath.py` on the reference
side (`DECISIONS.md`, ruling Q-e). `aitna/golden/fmath_golden.json` pins the
contract as bit patterns. The RUST side mints it, because the crate is the
normative algorithm:

```bash
REGOLD=1 cargo test -p aitna-core --test fmath_golden   # mint (a libm bump)
python3 -m aitna.test_fmath                             # Python must then match
```

Never regold it from Python. A disagreement means the Python port drifted.

CI runs the Rust tests with the profile `ci`: it is optimized, and it keeps the
assertions and the overflow checks of a debug build. A full run of the core tests is
faster with it, and a run of one test after a small change is faster without it:

```bash
cd rust && cargo nextest run --cargo-profile ci -p aitna-core   # all, as in CI
```

The grammar conformance harness pins the frozen grammar (see `spec/GRAMMAR_SPEC.md`).
Run from the repo root, with the root on the path so the scripts can import `aitna`:

```bash
PYTHONPATH=. python3 grammar_freeze/oracle.py             # corpus acceptance (frozen grammar reads every source)
PYTHONPATH=. python3 grammar_freeze/canon_completeness.py # canon field coverage
PYTHONPATH=. python3 grammar_freeze/clause_binding.py     # a clause never binds as a call arg
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --strict  # three-way RD/PEG/Rust on one source
PYTHONPATH=. python3 -m grammar_freeze.import_equiv       # Python↔Rust import surface
PYTHONPATH=. python3 -m grammar_freeze.juxtaposition_parity  # retired-juxtaposition parse-error MESSAGE, byte-identical
```

(The corpus is post-freeze source since the S4 flip, so every gate reads it
directly — there is no generated `corpus_postfreeze/` tree to materialize, and
the old codemod-round-trip oracles — `structural_equiv`, `stmt_equiv`,
`comment_preserve`, `apply_codemod` — are retired, subsumed by
`same_source_equiv --strict` and the committed fixtures.)

The geometry backend needs [Blender](https://www.blender.org/) (5.x) and runs
headless. It is optional — the parser, checker, IR, and rig math do not need it:

```bash
blender --background --python aitna/bpy/test_geo.py
python3 -m aitna.bpy.transpile FILE.aitna --res 640
```

A Linux container with no Blender installs one from PyPI and the Ubuntu archive:

```bash
bash tools/blender/install.sh   # root, Python 3.13; Blender 5.2.2, about 1 GB
```

The command it installs runs background scripts only, and it renders with no
GPU (RESEARCH, "Blender runs in a container that cannot download Blender").

CI runs `test_rig_parity` and `test_mechanisms` in Blender on a pull request
(`.github/workflows/blender.yml`), and `test_render_parity` on the assets whose GLB differs from the one of `main`
(`tools/ci/parity_exports.py`). `test_geo` and the render parity of each asset run in the daily run
and in a manual run of that workflow. Run `test_geo` on your machine when you change geometry, and
`test_render_parity` when you change the render or the bake in `aitna/bpy/`.

The ε **mesh** differential grades the Rust realizer against Blender-baked METRIC
goldens. The gate itself needs NO Blender — only the bake does, which is why the
goldens are metric vectors and never meshes:

```bash
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py            # the matrix (report mode)
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --gate     # the ratchet, CI contract
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --selftest # the comparator's own teeth
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens  # needs Blender 5.x
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-check    # re-bake, diff, write nothing
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens --changed --only NAME   # one new program
```

The eight gates on the fixed set cost about 3 minutes on 4 cores. Three OPT-IN
paths reduce that cost. Each one keeps the default behavior of every gate exactly
as it is: a plain `--gate` run is always a full sweep, and
`--update-baseline` always forces a full sweep, so no baseline is ever written
from cached evidence.

```bash
# per-asset cost — the evidence base; JSON for a tool, a table for a reader
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --timing-table
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --timing-json FILE

# re-grade ONLY the assets whose inputs changed (mesh_equiv today)
PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --gate --incremental

# realize the corpus ONCE and split the dump across all four gates
PYTHONPATH=. python3 grammar_freeze/shared_dump.py --gate
PYTHONPATH=. python3 grammar_freeze/shared_dump.py --prove   # equivalence proof

# serialize a sweep against other agents' sweeps (a WRAPPER — no gate takes
# the lock on its own default path)
PYTHONPATH=. python3 -m grammar_freeze.gate_lock -- \
    python3 grammar_freeze/mesh_equiv.py --gate
```

Read `grammar_freeze/incremental.py`'s module docstring before you trust
`--incremental`. Its list of hash inputs is the contract: an input the list
misses is how an incremental gate reports a PASS from before a real change.

The **texture** differential grades the Rust pattern rasterizer against a
reference raster it bakes itself, in pure Python, with an SSIM-class metric. It
needs no Blender AT ALL — and that is a finding, not a convenience: Blender's
glTF exporter drops a procedural pattern entirely, so its GLB is not the
reference for texture appearance (`RESEARCH.md`, "Blender's glTF exporter drops
a procedural texture"). The reference is the `TextureDef` on the IR wire:

```bash
PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --gate      # the ratchet
PYTHONPATH=. python3 grammar_freeze/texture_equiv.py --selftest  # the metric's own teeth
```

The language docs in `docs/language/` are small pages, and each program on them is a test. `tools/docs/pages.py`
says how a page is written. After an edit:

```bash
python3 tools/docs/check.py --update   # the index and the signature lines, then the check: 2 s,
                                       # with the release CLI (exit 2 when there is none)
python3 tools/docs/pictures.py         # the pictures whose program changed; needs Blender
node ide/tools/sync-docs.mjs           # the copies that the editor and its agent read
```

`docs/language/not-written.txt` lists the heads and the codes with no page. It can only get shorter: CI compares it
with the base branch. A new head or a new code needs its page in the same change.

The editor lives in `ide/` (see [ide/README.md](ide/README.md)):

```bash
cd ide && npm install
npm run build # the wasm core from the Rust source, then the page
npm test      # the build, the unit checks and the browser tests
npm run smoke # end-to-end browser smoke (needs chromium)
rust/aitna-wasm/build-wasm.sh   # builds the wasm bundle, then runs the size ratchet
                                # (AITNA_WASM_SIZE_UPDATE=1 records a new size).
                                # `--viewer` builds the smaller bundle of the demo pages
```

## Three rules worth knowing before you send a patch

**A verification surface reports every skip explicitly.** A missing binary, a
missing golden, a missing Blender install, an unreadable file — none of these
may exit 0, or read as a clean pass, or print a plain "0 divergences" with no
banner naming what did not run. Model: `grammar_freeze/same_source_equiv.py`
uses exit code 2 for "the check did not run to completion", distinct from 0
(ran, clean) and 1 (ran, found a real divergence), plus a loud stderr banner at
the top AND the bottom of the report — the top scrolls off in a long corpus
run. The `mesh_equiv`/`material_equiv`/`anim_equiv`/`texture_equiv` gates use
the same distinction for their PER-ASSET verdicts: a counted SKIP against a
known baseline (material 11, texture 5), never a plain PASS/FAIL number that
hides the assets they did not grade. Their `--gate` ratchet catches a whole
missing precondition (no Rust binary) as a SKIP-count regression; their
default report mode now does too, with the same exit-2 banner. A check that
did not run must never read as a check that passed — a silent skip is a false
green, and a false green is how a real divergence ships.

**The golden files are contracts, not fixtures.** `aitna/golden/rigmath_golden.json`
is what any port of the rig math (the JS one in `ide/shared/pose.mjs`, the planned
Rust/wasm core) must reproduce to 1e-9. `aitna/golden/ir_wire/*.json` pins the
`aitna_ir` wire format. `aitna/golden/travel_path_premigration.json` holds the
travel polylines the wire carried at 2.2, and is NEVER regenerated: it is the
fixed reference the D4 curve migration is measured against
(`test_ir_wire_postfreeze.py::check_path_migration` samples the wire's exact
pieces by the canonical law of opsem §3.7.1 and requires bit-equality with it).
A diff in any of these is a semantic change to a published contract and gets
reviewed as one — regenerate deliberately (`REGOLD=1`,
`--update`), never to make a red test go green.

**A new diagnostic code brings its line in the docs.** An author, or an agent, searches for the code that the checker
printed. The same change adds the code to a page of `docs/language/errors/`: a wrong line, the reason and the repair.
`python3 tools/docs/check.py` runs that line, and it is red while a code has no page.

**The spec is normative.** `spec/` holds the grammar, the operational semantics,
and the IR contract. Behaviour changes land in the spec and the conformance
suites together, not in the implementation alone.

## Adding a differential probe (the recipe, and why each step matters)

A "probe" is a small `.aitna` asset minted to pin one construct byte-exactly.
Every step below exists because skipping it has silently cost us coverage:

1. **Author it in `aitna/eval/programs/` in POST-freeze syntax** — `#` comments
   and parenthesized calls with clauses after (`grid(rows:2, cols:6) on face of
   { … }`). The corpus IS post-freeze source (the S4 flip, 2026-07-28); the
   frozen grammar must accept the exact bytes you commit, and
   `grammar_freeze/oracle.py` reddens on any file it cannot parse. (History,
   for anyone reading old commits: the corpus used to be pre-freeze and the
   post-freeze spelling lived in a generated codemod twin — a source only ONE
   dialect could read was invisible to half the gate battery, which is how a
   gap spanning 65 corpus shapes once survived a whole campaign.)
2. **Copy + register it with `gen_conformance.py`** — a DRY RUN by default: it
   reports what it would change and writes nothing, so running it bare is the
   quickest way to see corpus drift. `--update` copies the source VERBATIM to
   `rust/aitna-core/tests/corpus/<slug>` and adds its MANIFEST row (sorted);
   `--prune` deletes orphans. Both want a reviewed diff. Without the MANIFEST
   row the `conformance.rs` / `sem_parity.rs` / `gen_ast` sweeps never see the
   fixture — **read the "no MANIFEST row" bucket, not just the drift one**
   (the buckets overlap on purpose; a fixture appears in every list it
   qualifies for). The script owns only `*.aitna` + `MANIFEST` in that
   directory — the `SEM_EXPECT`/`W_EXPECT`/`I_EXPECT` manifests beside them
   belong to `gen_sem.py`.
3. **Run `python3 -m grammar_freeze.gen_ast --update` for its `corpus_ast`
   golden.** (`gen_ast` is a dry run by default too — bare it reports drift
   and writes nothing; `--update` writes, `--prune` removes orphans.)
4. **A probe that carries ANY reference diagnostic needs its `corpus/*_EXPECT`
   row** — `SEM_EXPECT` for the E-tier, `W_EXPECT` for any `W-` row, `I_EXPECT`
   for any `I-` row (with its fire COUNT). `gen_ast` will not supply them and the
   matching `sem_parity::corpus_matches_*_expect` sweep will fail. All three
   compare UNFILTERED in both directions, so an unrecorded row is a failure
   whether Rust emits it or not. Re-run `gen_sem.py` rather than hand-editing a
   manifest; prefer renaming a local (e.g. away from a constant name, which
   trips `W-NAME-CONST`) over freezing an avoidable diagnostic.
4b. **Audit the whole surface, not just the frozen tiers**:
   `PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna python3
   grammar_freeze/diag_surface.py` compares EVERY diagnostic, counted, with its line
   and column, on each `.aitna` file of the repo, and exits non-zero on any divergence.
   Run it after touching either checker — it is the only check that sees a code or a
   position that no manifest mentions. `cargo test -p aitna-cli --test
   diag_surface_gate` runs it too, with three more audits. (Set `AITNA_RUST_BIN` explicitly: it defaults to
   the debug build, which is easy to leave stale.)
5. **Add the pair to `ASSETS` in `aitna/test_ir_wire_postfreeze.py`, mint with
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

## The `generative` baseline (random programs)

`grammar_freeze/generative.py` generates 2,000 programs from fixed seeds, exports each
one with the Rust CLI, and compares the IR of the two kernels. It needs no Blender and
about one minute in release. The rule is **accepted means built**: a program that the
checkers accept builds, or the kernel refuses the geometry with a reason that `REFUSALS`
lists.

    export PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna
    python3 -m grammar_freeze.generative --gate        # the ratchet, CI contract
    python3 -m grammar_freeze.generative --seed 14     # one program and its findings

`generative_baseline.json` lists the SEEDS of each known gap. Movement is red in either
direction. A new failing seed is a regression: repair it. A seed that builds now is an
improvement: record it with `--update-baseline`, in the commit that earned it. That
command refuses to add a failing seed. An edit of the generator changes the programs, so
the old pins stop applying; `--allow-growth` records new ones, and the commit message
must say why.

A comparison of the kernels cannot find a defect that both have, so
`python3 -m grammar_freeze.generative_laws` checks laws in each kernel by itself:

- **Motion.** A move by `d` moves the result by `d`, and a turn turns it, for each sort
  that a transform accepts.
- **Pieces.** `x @ 0..1` gives the result of `x`, `(p @ a..b) @ t` is a frame of `p`, and a
  piece of `x` goes where `x` goes.
- **Built model** (`generative_mesh_laws.py`, Rust only). After each operator that has a
  selector, a direction or a side, a motion, a mirror and a scale of the result move the
  geometry and the paint, and the operator did something.
- **Cuts** (`generative_mesh_laws.py`, Rust only). A bevel or a round of two random bodies leaves no
  face that lies back on the next one and stays in the box of its solid, or the review says so.
- **Fields** (`generative_field_laws.py`). `∪`, `∩` and `∖` are `min` and `max` of the exact
  distances, a blend contains the union, and the textures obey the laws of a ring in both
  kernels. After a change to a boolean, a blend, an `offset` or a `weld` in `realize.py`, run the
  solid laws on Blender by hand: `blender -b -P aitna/bpy/test_field_laws.py`.

`KNOWN` in that file lists the laws that do not hold yet, each with its issue. An entry
that holds again is red.

Two generators write the programs. `aitna/fuzz.py` (even seeds) holds templates, and
`aitna/fuzz_sorts.py` (odd seeds) has one function for each sort, in the current spelling.
A statement that needs more than one value, such as a `clip` with its joints, is a function
with `@form` in `aitna/fuzz_forms.py`. The seeds take the forms in turn, so no form is rare.

`aitna/fuzz_coverage.py` holds what the programs must use, and it reads that from the code: the
words of the parser, and each head, option, clause and named choice of `aitna/vocab.py`. After you
add a word, `python3 -m aitna.fuzz --coverage` is red until a generator writes it. Put the word in
`EXCLUDED`, with the reason, only when no kernel can build it. A form with no word of its own has
a row in `SYNTAX`.

The nightly workflow runs seeds that the baseline does not hold, and it is
red for each finding whose key the baseline does not list. A red run on `main` opens or updates
the issue "The nightly run of new seeds is red", and a green run closes it.

## An instant slider equals the full build

The core gives a program from a slider to the numbers of the viewport (`rust/aitna-core/src/link.rs`).
The law is: at each value of the slider, these numbers are those of a new build, to 1e-6.
A param that picks a named number or a named `Vec3` is a slider here too, at each of its options.
`rust/aitna-wasm/tests/slider_link.rs` holds it. CI runs one small machine and 80 random programs. After a
change to the evaluator, a material, a pattern or a joint, also run every example and 1,200 programs:

```bash
cd rust && cargo test -p aitna-wasm --release --test slider_link -- --ignored --nocapture
```

The daily run does this too. It takes about ten minutes after the build. A failure names the slider values and the first number that
differs. Do not loosen the tolerance: make `link.rs` refuse the operation, or teach it.

`ide/shared/slider-link.mjs` is the twin of `Program::eval`. After a change to an operation, run
`REGOLD=1 cargo test -p aitna-core --lib link::tests`, and then `npm run test:unit` in `ide/`.

## The `mesh_equiv` baseline and its tolerances (the ε tier)

`ir_equiv` gates the port byte-exact up to the IR wire. Below the wire,
byte-exactness is physically unavailable: Blender stores mesh coordinates in
single precision, and a different CSG kernel triangulates the same solid
differently by design (`DECISIONS.md`, "Geometry backend: a MESH kernel"). So
`grammar_freeze/mesh_equiv.py` measures the SOLID, not its triangulation. This
holds for planar faces. Each diagonal of a NON-PLANAR quad is a different surface,
so the two realizers share one split rule, and `aitna/golden/quad_split.json` pins
it (`DECISIONS.md`, "A non-planar quad splits at the first corner of its loop").

* **The unit is a PART.** PASS / SKIP / FAIL count parts; ref-fail, partial and
  no-golden count assets.
* **The goldens are METRIC VECTORS, never meshes** — `aitna/golden/mesh_equiv/`,
  one JSON file per asset plus `index.json`. Baking needs Blender; running the
  gate does not.
* **The Rust side emits the raw mesh; Python computes the metrics.** One metric
  implementation, so a divergence can never be two metric implementations
  disagreeing. The `aitna realize --json` contract is specified in the module
  docstring.
* **Movement is red, in either direction** — the `ir_equiv` rule. The port's
  progress is the SKIP count falling, recorded with `--update-baseline` in the
  same commit as the change that earned it.
* **`rust/aitna-cli/tests/mesh_equiv_gate.rs` runs the gate under `cargo test`**,
  against the binary cargo just built, so no run can grade a stale binary. It
  skips when python3, `grammar_freeze` or the goldens are unavailable.

The tolerances (`TOL_*` in the module, pinned in the baseline JSON) are part of
the contract, not a knob: **a tolerance edit redefines every verdict**, so the
gate refuses one that is not re-pinned deliberately. The reasoning behind each
number lives in the module docstring's tolerance table. Two rules go with them:

* Do **not** loosen a tolerance to absorb one asset. A real, reviewed, per-part
  divergence goes in `KNOWN_DIVERGENCES` with its reason, exactly as `ir_equiv`
  pins its own — and a pin that stops firing is itself reported.
* A part the REFERENCE itself does not reproduce goes in `REFERENCE_UNSTABLE`,
  which excuses its INTEGER topology metrics only and keeps volume, AABB and the
  probe distances gated. Blender's EXACT boolean is nondeterministic on a tangent
  union — see `RESEARCH.md` for the measurement.
* `--bake-check` re-bakes and diffs against the committed goldens without writing.
  Run it when you touch `aitna/bpy/realize.py`: it says whether the reference
  still denotes what the goldens claim.
