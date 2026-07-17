#!/usr/bin/env python3
"""
gen_sem — freeze the reference checker's E-NAME verdict as committed fixtures for
the Rust *semantic* checker's parity suite (`aitna-core/src/sem.rs`).

Where `gen_check.py` pins the four AST-shape CHECKER-layer codes, this pins the
first SEMANTIC row — E-NAME (name resolution), the `classify.py` SEMANTIC row
that needs the symbol table. Two artifacts, both authoritative from the Python
reference (`check_text`):

  1. A GUARD over the whole corpus — every committed `.aitna` asset is E-NAME
     CLEAN (valid assets resolve every name). This is the invariant the Rust
     parity test leans on for its clean set (asserted on the Rust side over the
     frozen `tests/corpus`); we verify the reference honors it here and fail
     loudly if it ever breaks.

  2. The BOUNDARY positive cases — small programs that parse under BOTH front
     ends and for which the reference emits E-NAME. Written to
     `rust/aitna-core/tests/sem_cases/<slug>` with a `MANIFEST` of `<slug>
     E-NAME` lines. Each is verified to actually emit E-NAME via `check_text`.

The Rust test (`tests/sem_parity.rs`) asserts its `sem::check` agrees: clean over
the frozen corpus ACCEPT fixtures, and E-NAME on each boundary case — so the Rust
semantic checker is pinned to the Python reference without needing Python at test
time. The corpus-clean guard runs over each side's OWN corpus (the pre/post-freeze
parser split means the two file sets differ; both satisfy "valid assets are
E-NAME-clean").

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_sem.py
"""
from __future__ import annotations
import glob
import os

from aitna.checker import check_text

OUT_DIR = os.path.join("rust", "aitna-core", "tests", "sem_cases")

# Boundary E-NAME positives: (slug, source). Each must parse and the reference
# must emit E-NAME. Kept minimal + syntactically frozen-clean so both front ends
# accept them.
BOUNDARY = [
    ("unresolved_name", "d = wibble\n"),
    ("bare_builtin_head_as_value", "d = cyl\n"),
    ("unknown_head", "d = frobnicate(1)\n"),
    ("stmt_keyword_as_expr", "d = attach(x)\n"),
]


def ename_codes(src: str, name: str) -> list[str]:
    res = check_text(src, name=name)
    if not res.parsed:
        raise SystemExit(f"BOUNDARY [{name}] does not parse under the reference")
    return [e.code for e in res.errors if e.code == "E-NAME"]


def main() -> int:
    # 1. GUARD: the corpus must be E-NAME-clean.
    dirty: list[str] = []
    files = sorted(glob.glob("aitna/**/*.aitna", recursive=True))
    for path in files:
        src = open(path).read()
        res = check_text(src, name=path)
        if res.parsed and any(e.code == "E-NAME" for e in res.errors):
            dirty.append(path)
    if dirty:
        print(f"CORPUS NOT E-NAME-CLEAN — {len(dirty)} file(s):")
        for d in dirty:
            print("  ", d)
        return 1
    print(f"corpus E-NAME-clean: {len(files)} assets")

    # 2. BOUNDARY positives.
    os.makedirs(OUT_DIR, exist_ok=True)
    for f in glob.glob(os.path.join(OUT_DIR, "*")):
        os.remove(f)

    manifest: list[tuple[str, str]] = []
    for slug, src in BOUNDARY:
        name = f"{slug}.aitna"
        got = ename_codes(src, slug)
        if "E-NAME" not in got:
            print(f"BOUNDARY [{slug}]: reference did not emit E-NAME (got {got})")
            return 1
        open(os.path.join(OUT_DIR, name), "w").write(src)
        manifest.append((name, "E-NAME"))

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
