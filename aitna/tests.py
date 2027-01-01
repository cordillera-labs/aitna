"""Run the whole Aitna test suite — parser, checker/linter, and compiler:

    python -m aitna.tests            # all suites
    python -m aitna.tests --no-geo   # skip the Blender geometry suite
    python -m aitna.tests --lib-geo  # also Blender-build the library compat fixtures
    python -m aitna.tests --no-geo --suites=MODULE,…    # these suites alone
    python -m aitna.tests --no-geo --suites=-MODULE,…   # each suite but these
                                     # (for `tools/ci/python-gate.toml`, not for sign-off)

Isolation and order (the shared-state machinery):

    --isolate                 run each suite in a FRESH interpreter
    --order=reverse           run the suites back to front
    --order=shuffle           permute the suites, print the seed
    --order=shuffle:SEED      replay a permutation

The default is the historical order, in one interpreter — `DEFAULT_ORDER` below
holds it, and moving that constant to `shuffle` permutes every run. The header
line prints the order and the seed in EVERY mode, so a red log replays itself
from its own output. The within-suite equivalent is `aitna/test_order.py`.

The other modes exist
to EXPOSE cross-suite coupling — an import that a previous suite already did, a
module global a previous suite already set, a working directory a previous suite
changed. A suite that passes in the default order and fails in another order
holds shared state; that is a defect in the suite, not in the runner.

Three layers:
  0. NOTHING IS OPTIONAL. Every suite below runs in one exit code. Do not run a
     subset for sign-off — a suite left out of a session's habit is exactly how
     `test_ir` broke once (RESEARCH.md, the `_INLINE_MOUNT` entry) and how the
     post-freeze wire goldens went unguarded until 2026-08-17.
  1. checker/parser  — aitna.run_tests        (type checker, diagnostics, parse)
  2. eval/parser/sup — aitna.bpy.test_eval     (AST→Geo IR, parse edges, ignores)
  3. library compat  — aitna.library_compat    (real library files + curated importers)
  3b. transcendental — aitna.test_fmath        (fmath == libm 0.2.16, bit for bit)
  3c. W-ZFIGHT kernel — aitna.test_coplanar    (exact coplanarity + coincident
                                                region == the Rust port, case
                                                for case)
  3d. exact values   — aitna.test_exact       (EQUAL/APART/UNDECIDED == the
                                                Rust port, case for case)
  3e. exact layer    — aitna.test_exactnum    (the value layer's numbers and
                                                their lowering == the Rust
                                                port; the IR 6.0 wire)
  3f. mechanisms     — aitna.test_mechanisms  (assets/lib at many sizes: the
                                                checker, the evaluator, the ports)
  3g. naming law     — aitna.test_naming_law  (a corpus rewrite: an expression
                                                and its name give one result;
                                                the Rust half is a cargo test)
  3h. frozen grammar — grammar_freeze.oracle, .clause_binding, .fuzz_equiv (the corpus and
                                                5000 generated programs)
  4. geometry review — aitna.bpy.test_geo      (RUNS IN BLENDER: carry/zfight/hidden)
  5. render parity   — aitna.bpy.test_render_parity (RUNS IN BLENDER: the reference
                                                against the Rust GLB, ΔE00 per pixel;
                                                needs `cargo build --release -p aitna-cli`)
  6. mechanisms      — aitna.bpy.test_mechanisms (RUNS IN BLENDER: the same sizes,
                                                reviewed and probed for penetration)
Exit code is nonzero if any layer fails.
"""
import importlib
import json
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(HERE)
BLENDER = os.environ.get("BLENDER", "blender")

# THE suite table. One row per suite, in the historical order. Both the
# in-process runner and the isolated runner read this table, so a new suite is
# one row and it enters every mode at once.
#   module  — the import path of the suite
#   label   — the name in the verdict block
#   argv    — None if `main()` takes no argument, else the argument list.
#             A string element is a literal; the callable form takes the
#             runner's own argv and returns the list.
SUITES = (
    ("aitna.run_tests", "checker/parser", None),
    ("aitna.bpy.test_eval", "eval/parser/suppression", None),
    ("aitna.test_ir", "canonical asset IR", None),
    ("aitna.test_ir_wire", "IR wire contract (golden)", []),
    # The POST-FREEZE wire goldens (91 assets, ~3 s) — added to the gate
    # 2026-08-17. It was a hand-run suite until then, and a corpus rename passed
    # this gate while failing it: the goldens carry `source_ref` line numbers, so
    # editing an asset's COMMENTS moves them. That is the failure mode this
    # module's own docstring warns about, in a suite the docstring did not list.
    ("aitna.test_ir_wire_postfreeze",
     "IR wire contract, post-freeze (golden)", []),
    ("aitna.test_import_guard", "import choke-point guard", []),
    ("aitna.test_signatures", "arguments of the built-in heads", None),
    ("aitna.test_bounds", "the box of `bounds(s)`", None),
    ("aitna.test_picks", "named choices", None),
    ("aitna.test_dof_range", "exact range of a joint formula", []),
    ("aitna.test_fn_defaults", "defaults of a fn", None),
    ("aitna.test_imported_names", "imported names", []),
    ("aitna.test_double_names", "double names", []),
    ("aitna.test_declared_sorts", "declared and unknown sorts", []),
    ("aitna.bpy.test_arrange", "region arrangement (§3.9)", None),
    ("aitna.test_fmath", "fmath (byte-exact transcendentals)", []),
    ("aitna.test_rigmath", "rigmath (pure pose core)", None),
    ("aitna.test_coplanar", "W-ZFIGHT exact kernel (differential)", []),
    ("aitna.test_exact", "exact comparison API (parity fixture)", []),
    ("aitna.test_exactnum", "exact value layer + IR 6.0 wire (parity fixture)", None),
    ("aitna.test_mechanisms", "mechanism library", None),
    ("aitna.test_naming_law", "naming law (metamorphic)", []),
    # The grammar gates that no other gate ran (5 s together). The fuzz has fixed seeds. It was
    # red on `main` after a change of the parser until a session ran it by hand.
    ("grammar_freeze.oracle", "the frozen grammar reads the corpus", None),
    ("grammar_freeze.clause_binding", "a clause is no argument of a call", None),
    ("grammar_freeze.fuzz_equiv", "fuzz of the grammar (print, parse, compare)", []),
    ("grammar_freeze.test_bake_report", "the bakes of the goldens (reports, stops)", None),
    ("aitna.library_compat", "library compatibility",
     lambda argv: ["--with-blender"] if "--lib-geo" in argv else []),
)

# The child program of `--isolate`. It imports ONE suite into a fresh
# interpreter and returns that suite's exit code.
_CHILD = (
    "import importlib, json, sys\n"
    "mod = importlib.import_module(sys.argv[1])\n"
    "a = json.loads(sys.argv[2])\n"
    "sys.exit(mod.main() if a is None else mod.main(a))\n"
)


# The suite order when `--order=` is absent. `default` is the historical order.
# Move it to `shuffle` to permute every run; the header then prints the seed, so
# a red log replays itself with `--order=shuffle:SEED`.
DEFAULT_ORDER = "shuffle"


def _permute(names, spec):
    """Permute the suite table. Returns (table, header).

    The header line is NOT optional: it prints in every mode, so a failing run
    carries the order it ran in, and its seed, in its own output.
    """
    rows = list(names)
    spec = spec or DEFAULT_ORDER
    if spec == "default":
        return rows, "SUITE ORDER: default (the historical order)"
    if spec == "reverse":
        rows.reverse()
        return rows, "SUITE ORDER: reverse"
    if spec == "shuffle" or spec.startswith("shuffle:"):
        _, _, raw = spec.partition(":")
        # No seed given: take one from the entropy pool and PRINT it, so any
        # failure this permutation finds replays with --order=shuffle:SEED.
        seed = int(raw) if raw else random.SystemRandom().randrange(2 ** 32)
        random.Random(seed).shuffle(rows)
        return rows, f"SUITE ORDER: shuffle, seed {seed} " \
                     f"(replay with --order=shuffle:{seed})"
    raise SystemExit(f"aitna.tests: unknown --order={spec} (expected "
                     "default, reverse, shuffle, or shuffle:SEED)")


def _chosen(argv):
    """The rows of `SUITES` that `--suites=` names, or each row but those with `--suites=-`."""
    raw = next((a.split("=", 1)[1] for a in argv if a.startswith("--suites=")), None)
    if raw is None:
        return SUITES
    names = set(raw.removeprefix("-").split(","))
    unknown = names - {row[0] for row in SUITES}
    if unknown:
        raise SystemExit(f"aitna.tests: no suite {', '.join(sorted(unknown))}")
    return [row for row in SUITES if (row[0] in names) != raw.startswith("-")]


def _run_in_process(module, args):
    mod = importlib.import_module(module)
    return mod.main() if args is None else mod.main(args)


def _run_isolated(module, args):
    env = dict(os.environ)
    env["PYTHONPATH"] = SKILL + os.pathsep + env.get("PYTHONPATH", "")
    # PIN the within-suite case seed for the children. Each child resolves
    # `aitna.test_order` on its own, so a `fresh` mode would otherwise give
    # every suite a different seed and the run would need one number per suite
    # to replay.
    from aitna import test_order
    s = test_order.seed()
    env[test_order.MODE_ENV] = "off" if s is None else str(s)
    r = subprocess.run([sys.executable, "-c", _CHILD, module, json.dumps(args)],
                       env=env)
    return r.returncode


def main(argv):
    results = []

    spec = next((a.split("=", 1)[1] for a in argv if a.startswith("--order=")),
                None)
    isolate = "--isolate" in argv
    table, header = _permute(_chosen(argv), spec)
    # `flush=True` throughout: this header goes to a possibly block-buffered
    # pipe, while a suite's own output (an isolated child writes straight to the
    # inherited fd) does not wait for that buffer. Without the flush the header
    # lands AFTER the output it describes, which is how a reader loses the seed.
    print("=" * 60, flush=True)
    print("SUITE ISOLATION: " + ("one fresh interpreter per suite (--isolate)"
                                 if isolate else "off (one interpreter)"),
          flush=True)
    print(header, flush=True)
    print("=" * 60, flush=True)

    run = _run_isolated if isolate else _run_in_process
    for module, label, args in table:
        if callable(args):
            args = args(argv)
        results.append((label, run(module, args)))

    skipped = []
    not_run = []
    if "--no-geo" not in argv:
        for label, marker, script in (
                ("geometry (Blender)", "geometry review tests:", "test_geo.py"),
                ("rig parity (Blender)", "rig parity tests:", "test_rig_parity.py"),
                ("render parity (Blender)", "render parity tests:",
                 "test_render_parity.py"),
                ("mechanism library (Blender)", "mechanism tests:",
                 "test_mechanisms.py")):
            r = subprocess.run([BLENDER, "-b", "-P",
                                os.path.join(HERE, "bpy", script)], cwd=SKILL,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               text=True)
            marker_line = next((l for l in r.stdout.splitlines() if marker in l), None)
            if marker_line is None:
                # Blender exits 0 even when the embedded script crashes with an
                # uncaught exception (verified empirically — a bare `raise` in a
                # --python script still yields a 0 return code). A missing marker
                # line means the suite never reported a verdict, so its Blender
                # return code cannot be trusted as "passed". Report this loudly
                # and distinctly from both a clean pass and a genuine test
                # failure — a silent skip must never read as a green run.
                not_run.append(label)
                print("!" * 60)
                print(f"DID NOT RUN TO COMPLETION: {label} — no '{marker}' line "
                      f"in Blender output (Blender exit code {r.returncode}, "
                      "which is NOT a reliable pass/fail signal by itself). "
                      "Last lines of Blender output:")
                for l in r.stdout.splitlines()[-20:]:
                    print("    " + l)
                print("!" * 60)
                results.append((label, 2))  # 2 = did not run to completion
            else:
                print(marker_line)
                for l in r.stdout.splitlines():
                    if l.strip().startswith("FAIL"):
                        print(l)
                results.append((label, r.returncode))
    else:
        skipped = ["geometry (Blender)", "rig parity (Blender)", "render parity (Blender)",
                   "mechanism library (Blender)"]
        print("Blender suites (geometry, rig parity, render parity, mechanism "
              "library): SKIPPED (--no-geo)")

    print("=" * 60)
    bad = [n for n, rc in results if rc != 0]
    for n, rc in results:
        status = "PASS" if rc == 0 else ("DID NOT RUN" if rc == 2 else "FAIL")
        print(f"  {status}  {n}")
    for n in skipped:
        print(f"  SKIP  {n}")
    if skipped:
        print("!" * 60)
        print(f"NOTE: {', '.join(skipped)} SKIPPED (--no-geo) — "
              "not included in this verdict.")
        print("!" * 60)
    if not bad:
        tail = f" (Blender suites SKIPPED: {', '.join(skipped)})" if skipped else ""
        print(("ALL SUITES PASSED" if len(table) == len(SUITES)
               else f"{len(table)} OF {len(SUITES)} SUITES RAN, AND PASSED") + tail)
    else:
        print(f"FAILURES: {', '.join(bad)}")
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
