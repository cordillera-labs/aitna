"""Run the whole Aitna test suite — parser, checker/linter, and compiler:

    python -m aitna.tests            # all suites
    python -m aitna.tests --no-geo   # skip the Blender geometry suite
    python -m aitna.tests --lib-geo  # also Blender-build the library compat fixtures

Three layers:
  1. checker/parser  — aitna.run_tests        (type checker, diagnostics, parse)
  2. eval/parser/sup — aitna.bpy.test_eval     (AST→Geo IR, parse edges, ignores)
  3. library compat  — aitna.library_compat    (real library files + curated importers)
  3b. transcendental — aitna.test_fmath        (fmath == libm 0.2.16, bit for bit)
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

    from aitna import test_import_guard
    results.append(("import choke-point guard", test_import_guard.main([])))

    from aitna.bpy import test_arrange
    results.append(("region arrangement (§3.9)", test_arrange.main()))

    from aitna import test_fmath
    results.append(("fmath (byte-exact transcendentals)", test_fmath.main([])))

    from aitna import test_rigmath
    results.append(("rigmath (pure pose core)", test_rigmath.main()))

    from aitna import library_compat
    lib_args = ["--with-blender"] if "--lib-geo" in argv else []
    results.append(("library compatibility", library_compat.main(lib_args)))

    if "--no-geo" not in argv:
        for label, marker, script in (
                ("geometry (Blender)", "geometry (B-*) tests:", "test_geo.py"),
                ("rig parity (Blender)", "rig parity tests:", "test_rig_parity.py")):
            r = subprocess.run([BLENDER, "-b", "-P",
                                os.path.join(HERE, "bpy", script)], cwd=SKILL,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               text=True)
            line = next((l for l in r.stdout.splitlines() if marker in l),
                        f"{marker} <no output>")
            print(line)
            for l in r.stdout.splitlines():
                if l.strip().startswith("FAIL"):
                    print(l)
            results.append((label, r.returncode))
    else:
        print("Blender suites (geometry, rig parity): SKIPPED (--no-geo)")

    print("=" * 60)
    bad = [n for n, rc in results if rc != 0]
    for n, rc in results:
        print(f"  {'PASS' if rc == 0 else 'FAIL'}  {n}")
    print("ALL SUITES PASSED" if not bad else f"FAILURES: {', '.join(bad)}")
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
