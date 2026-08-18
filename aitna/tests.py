"""Run the whole Aitna test suite — parser, checker/linter, and compiler:

    python -m aitna.tests            # all suites
    python -m aitna.tests --no-geo   # skip the Blender geometry suite
    python -m aitna.tests --lib-geo  # also Blender-build the library compat fixtures

Three layers:
  0. NOTHING IS OPTIONAL. Every suite below runs in one exit code. Do not run a
     subset for sign-off — a suite left out of a session's habit is exactly how
     `test_ir` broke once (RESEARCH.md, the `_INLINE_MOUNT` entry) and how the
     post-freeze wire goldens went unguarded until 2026-08-17.
  1. checker/parser  — aitna.run_tests        (type checker, diagnostics, parse)
  2. eval/parser/sup — aitna.bpy.test_eval     (AST→Geo IR, parse edges, ignores)
  3. library compat  — aitna.library_compat    (real library files + curated importers)
  3b. transcendental — aitna.test_fmath        (fmath == libm 0.2.16, bit for bit)
  3c. B-ZFIGHT kernel — aitna.test_coplanar    (exact coplanarity + coincident
                                                region == the Rust port, case
                                                for case)
  4. geometry B-*    — aitna.bpy.test_geo      (RUNS IN BLENDER: carry/zfight/hidden)
Exit code is nonzero if any layer fails.
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(HERE)
BLENDER = os.environ.get("BLENDER", "blender")


def main(argv):
    results = []

    from aitna import run_tests
    results.append(("checker/parser", run_tests.main()))

    from aitna.bpy import test_eval
    results.append(("eval/parser/suppression", test_eval.main()))

    from aitna import test_ir
    results.append(("canonical asset IR", test_ir.main()))

    from aitna import test_ir_wire
    results.append(("IR wire contract (golden)", test_ir_wire.main([])))

    # The POST-FREEZE wire goldens (91 assets, ~3 s) — added to the gate
    # 2026-08-17. It was a hand-run suite until then, and a corpus rename passed
    # this gate while failing it: the goldens carry `source_ref` line numbers, so
    # editing an asset's COMMENTS moves them. That is the failure mode this
    # module's own docstring warns about, in a suite the docstring did not list.
    from aitna import test_ir_wire_postfreeze
    results.append(("IR wire contract, post-freeze (golden)",
                    test_ir_wire_postfreeze.main([])))

    from aitna import test_import_guard
    results.append(("import choke-point guard", test_import_guard.main([])))

    from aitna.bpy import test_arrange
    results.append(("region arrangement (§3.9)", test_arrange.main()))

    from aitna import test_fmath
    results.append(("fmath (byte-exact transcendentals)", test_fmath.main([])))

    from aitna import test_rigmath
    results.append(("rigmath (pure pose core)", test_rigmath.main()))

    from aitna import test_coplanar
    results.append(("B-ZFIGHT exact kernel (differential)", test_coplanar.main([])))

    from aitna import library_compat
    lib_args = ["--with-blender"] if "--lib-geo" in argv else []
    results.append(("library compatibility", library_compat.main(lib_args)))

    skipped = []
    not_run = []
    if "--no-geo" not in argv:
        for label, marker, script in (
                ("geometry (Blender)", "geometry (B-*) tests:", "test_geo.py"),
                ("rig parity (Blender)", "rig parity tests:", "test_rig_parity.py")):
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
        skipped = ["geometry (Blender)", "rig parity (Blender)"]
        print("Blender suites (geometry, rig parity): SKIPPED (--no-geo)")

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
        print("ALL SUITES PASSED" + tail)
    else:
        print(f"FAILURES: {', '.join(bad)}")
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
