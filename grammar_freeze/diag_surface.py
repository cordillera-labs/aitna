#!/usr/bin/env python3
"""
diag_surface — the two checkers give the same diagnostics on each program of the repo.

It compares EVERY diagnostic, counted and unfiltered (E-, W-, I-, S- and N-), with its line
and its COLUMN, between `check_text` and `aitna check --json --styles=all`. The program
list is each tracked `.aitna` file. The copies in `tests/corpus` are not in it, because
`gen_conformance.py` keeps them byte-equal to their sources, and neither is `ide/src`.

The frozen manifests (`gen_sem.py`) hold the codes of the corpus alone, with no position.
A code or a position that no manifest holds can differ and every suite stays green. This
script found `I-LABEL-NAME` (Rust had 28 of the 30 argument labels). Until 2026-12-30 it
compared no columns and nobody ran it, and about 30 Rust messages pointed at a whole
statement where the reference points at the argument.

It also holds one rule on the programs of `aitna/`: the checker reports no error in them.
`REFUSED` names each exception with its reason.

`cargo test -p aitna-cli --test diag_surface_gate` runs it. By hand, from the repo root:

    PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna python3 grammar_freeze/diag_surface.py

`AITNA_RUST_BIN` defaults to the DEBUG binary, which can be stale.
"""
from __future__ import annotations
import json
import multiprocessing
import os
import subprocess
import sys
from collections import Counter

from aitna.checker import check_text
from grammar_freeze.corpus import tested

RUST_BIN = os.environ.get("AITNA_RUST_BIN", os.path.join("rust", "target", "debug", "aitna"))
COPIES = ("rust/aitna-core/tests/corpus/", "ide/src/")

# The programs of `aitna/` that the checker refuses, each with its reason.
REFUSED = {
    "aitna/eval/programs/parts_drawer.aitna":
        "the output of an eval round, kept as evidence; `parts_drawer_v2` is the repair",
    "aitna/eval/programs/dish_sensor_bowl.aitna":
        "the output of an eval round, kept as evidence; `dish_sensor_bowl_v2` is the repair",
}


def programs() -> list[str]:
    # In CI another user owns the checkout, and git refuses it without `safe.directory`.
    out = subprocess.run(["git", "-c", "safe.directory=*", "ls-files", "*.aitna"], capture_output=True, text=True, check=True)
    return tested([p for p in out.stdout.splitlines() if not p.startswith(COPIES)])


def compare(path: str):
    """`(path, reference only, Rust only, errors of the reference)`, or a sentence."""
    out = subprocess.run([RUST_BIN, "check", "--json", "--styles=all", path],
                         capture_output=True, text=True)
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if not lines:
        return path, f"rust wrote no envelope: {out.stderr.strip()[:300]}", None, 0
    env = json.loads(lines[-1])
    with open(path, encoding="utf-8") as fh:
        res = check_text(fh.read(), base_dir=os.path.dirname(path), styles=["all"])
    if res.parsed != bool(env.get("parsed")):
        return path, f"parsed: reference {res.parsed}, rust {env.get('parsed')}", None, 0
    errors = 0 if res.parsed else 1
    if not res.parsed:
        return path, Counter(), Counter(), errors
    ref = Counter((d.code, d.line, d.col) for d in res.diagnostics)
    rust = Counter((d["code"], d["span"]["line"], d["span"]["col"]) for d in env["diags"])
    errors = sum(n for (code, *_), n in ref.items() if code.startswith("E-"))
    return path, ref - rust, rust - ref, errors


def main() -> int:
    if not os.path.exists(RUST_BIN):
        print(f"rust binary not found: {RUST_BIN} (build it, or set AITNA_RUST_BIN)")
        return 2
    paths = programs()
    with multiprocessing.Pool() as pool:
        rows = pool.map(compare, paths, chunksize=8)
    faults = 0
    for path, ref, rust, errors in rows:
        if rust is None:
            faults += 1
            print(f"  {path}: {ref}")
        elif ref or rust:
            faults += 1
            print(f"  {path}: reference only {sorted(ref.elements())}, "
                  f"rust only {sorted(rust.elements())}")
        if path.startswith("aitna/") and bool(errors) != (path in REFUSED):
            faults += 1
            print(f"  {path}: " + (f"{errors} error(s); repair it, or give its reason in REFUSED"
                                   if errors else "has no error now; delete its row in REFUSED"))
    for path in sorted(set(REFUSED) - set(paths)):
        faults += 1
        print(f"  {path}: REFUSED names a program that is not in the repo")
    print(f"diag_surface: {len(rows)} programs, {faults} fault(s)")
    return 1 if faults or not rows else 0


if __name__ == "__main__":
    sys.exit(main())
