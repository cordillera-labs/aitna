#!/usr/bin/env python3
"""
gen_check — freeze the reference checker's verdict on the five AST-shape CHECKER-layer
codes as committed fixtures for the Rust checker's parity suite.

`gen_conformance.py` pins parse accept/reject; `gen_ast.py` pins the tree; this
pins the first slice of the CHECKER — the five AST-shape rules of
`grammar_freeze/classify.py` (E-RANGE-CHAIN, E-UNIT-DIV, E-BIND, E-FINISH-NOWITH,
E-RELIEF-NODEPTH) that the grammar parses permissively and the shared checker
owns.

Two artifacts, both authoritative from the Python reference (`check_text`):

  1. A GUARD over the whole corpus — every committed `.aitna` asset is
     checker-CLEAN w.r.t. these five codes (they are valid, buildable assets).
     This is the invariant the Rust parity test leans on for its clean set, so
     we verify it here against the reference and fail loudly if it ever breaks.

  2. The BOUNDARY positive cases (`grammar_freeze/oracle.py`) — each program
     parses permissively and the checker emits exactly one of the five codes.
     A BOUNDARY row with another code (E-SHADOW-HEAD) belongs to a later slice and
     gets no fixture here.
     Written to `rust/aitna-core/tests/check_cases/<slug>` with a `MANIFEST` of
     `<slug> <CODE>` lines, the CODE recorded by actually running `check_text`
     (and cross-checked against the oracle's declared code).

The Rust test (`tests/check_parity.rs`) asserts its `checker::check` agrees:
clean over the corpus ACCEPT fixtures, and the recorded code over each boundary
case — so the Rust checker is pinned to the Python reference without needing
Python at test time.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_check.py
"""
from __future__ import annotations
import glob
import os

from aitna.checker import check_text
from grammar_freeze import corpus as programs
from grammar_freeze.oracle import BOUNDARY

# The five codes this slice of the checker owns. Anything outside this set is a
# deeper (semantic / typed-IR) rule the Rust checker does not implement yet, so
# it is filtered out of the parity contract.
OWNED = {"E-RANGE-CHAIN", "E-UNIT-DIV", "E-BIND", "E-FINISH-NOWITH", "E-RELIEF-NODEPTH"}

OUT_DIR = os.path.join("rust", "aitna-core", "tests", "check_cases")


def owned_codes(src: str, name: str) -> set[str]:
    """The OWNED checker codes the reference emits for `src` (as errors)."""
    res = check_text(src, name=name)
    return {d.code for d in res.errors} & OWNED


def main() -> int:
    # 1. GUARD: the corpus must be clean on the five owned codes.
    dirty: list[str] = []
    files = programs.tested(sorted(glob.glob("aitna/**/*.aitna", recursive=True)), everything=False)
    for path in files:
        src = open(path).read()
        codes = owned_codes(src, path)
        if codes:
            dirty.append(f"{path}: {sorted(codes)}")
    if dirty:
        print(f"CORPUS NOT CLEAN — {len(dirty)} file(s) emit an owned checker code:")
        for d in dirty:
            print("  ", d)
        return 1
    print(f"corpus clean: {len(files)} assets emit none of {sorted(OWNED)}")

    # 2. BOUNDARY positives: record the reference's code per case.
    os.makedirs(OUT_DIR, exist_ok=True)
    for f in glob.glob(os.path.join(OUT_DIR, "*")):
        os.remove(f)

    manifest: list[tuple[str, str]] = []
    for i, (label, src, declared) in enumerate(BOUNDARY):
        if declared not in OWNED:
            continue
        name = f"boundary_{i:02d}.aitna"
        got = owned_codes(src, label)
        if declared is not None and (len(got) != 1 or declared not in got):
            print(f"BOUNDARY mismatch [{label}]: oracle declares {declared}, "
                  f"reference emits {sorted(got)}")
            return 1
        if len(got) != 1:
            print(f"BOUNDARY [{label}]: expected exactly one owned code, got {sorted(got)}")
            return 1
        code = next(iter(got))
        open(os.path.join(OUT_DIR, name), "w").write(src + "\n")
        manifest.append((name, code))

    manifest.sort()
    with open(os.path.join(OUT_DIR, "MANIFEST"), "w") as fh:
        for name, code in manifest:
            fh.write(f"{name} {code}\n")

    print(f"wrote {len(manifest)} boundary fixtures to {OUT_DIR}")
    for name, code in manifest:
        print(f"  {name} -> {code}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
