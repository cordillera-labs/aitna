#!/usr/bin/env python3
"""
diag_surface — FULL-SURFACE diagnostic parity audit: reference vs Rust, no filter.

The frozen expectation manifests (`gen_sem.py`) each gate one TIER of the
diagnostic surface, and each has historically been *narrower* than the tier it
names — the E-tier multiset compares only `SEM_CODES`, and before this audit the
W-tier projected both sides through a hand-maintained `IMPLEMENTED_W` list while
the I-tier was gated by two single-code count files. A code outside every gate is
invisible in BOTH directions: Rust can under-emit it (a missed port) or
over-emit it (a spurious fire) and every suite stays green.

This script is the check that no such blind spot exists. For each committed asset
the Python reference can read, it compares the FULL diagnostic multiset — every
E-/W-/I-/S-/N- code, counted, unfiltered — between

  * the reference `check_text` over `aitna/<path>.aitna`, and
  * `aitna check --json` over that asset's frozen post-freeze twin.

Divergence ⇒ exit 1 with a per-asset, per-code diff. This is how the
`I-LABEL-NAME` gap was found: Rust's `ARG_LABELS` had transcribed 28 of
`checker._ARG_LABELS`' 30 words, so `segments`/`cuts` never fired.

The twins live FLAT in `tests/corpus` under slugged names, so an asset that
`import`s a sibling module cannot resolve it there. The probe rebuilds a
temporary un-slugged tree (`eval__programs__lib__radar.aitna` →
`eval/programs/lib/radar.aitna`) and runs the Rust CLI inside it, so the module
resolver sees the same shape of directory the reference did.

Run from the repo root:

    PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna \\
        python3 grammar_freeze/diag_surface.py

`AITNA_RUST_BIN` defaults to the DEBUG binary; set it explicitly or you may
silently audit a stale build.
"""
from __future__ import annotations
import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile
from collections import Counter

from aitna.checker import check_text

CORPUS_DIR = os.path.join("rust", "aitna-core", "tests", "corpus")
RUST_BIN = os.environ.get("AITNA_RUST_BIN", os.path.join("rust", "target", "debug", "aitna"))


def slug(path: str) -> str:
    rel = path[len("aitna/"):] if path.startswith("aitna/") else path
    return rel.replace("/", "__")


def unslug(name: str) -> str:
    return name.replace("__", "/")


def accepted_twins() -> set[str]:
    """The ACCEPT rows of the corpus MANIFEST (the synthetic negatives excluded)."""
    out: set[str] = set()
    with open(os.path.join(CORPUS_DIR, "MANIFEST")) as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            name, verdict = line.rsplit(" ", 1)
            if verdict == "ACCEPT" and not name.startswith("_"):
                out.add(name)
    return out


def main() -> int:
    if not os.path.exists(RUST_BIN):
        print(f"rust binary not found: {RUST_BIN} "
              f"(build it, or set AITNA_RUST_BIN)")
        return 2
    twins = accepted_twins()

    # Un-slug the whole ACCEPT corpus into a scratch tree so `import "lib/…"`
    # resolves the way it does for the reference. Guarded: the mapping must
    # round-trip, or two assets would collide onto one path.
    root = tempfile.mkdtemp(prefix="aitna-diag-surface-")
    try:
        for name in twins:
            if slug(unslug(name)) != name:
                print(f"slug round-trip broken for {name!r} — probe cannot lay out "
                      f"the tree unambiguously")
                return 2
            dst = os.path.join(root, unslug(name))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copyfile(os.path.join(CORPUS_DIR, name), dst)

        compared = 0
        skipped: list[tuple[str, str]] = []
        diverged: list[tuple[str, Counter, Counter]] = []
        for path in sorted(glob.glob("aitna/**/*.aitna", recursive=True)):
            name = slug(path)
            if name not in twins:
                # No registered twin — should be impossible since the S4 flip
                # registered the whole corpus; a skip here means a new asset
                # missed its gen_conformance --update.
                skipped.append((path, "no MANIFEST row"))
                continue
            with open(path) as fh:
                res = check_text(fh.read(), name=path)
            if not res.parsed:
                skipped.append((path, "reference cannot parse it"))
                continue
            # the line too: a `# aitna-ignore` directive reads it
            ref = Counter((d.code, d.line) for d in res.diagnostics)

            twin = os.path.join(root, unslug(name))
            out = subprocess.run([RUST_BIN, "check", "--json", twin],
                                 capture_output=True, text=True)
            lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
            if not lines:
                skipped.append((path, f"rust produced no envelope: {out.stderr.strip()}"))
                continue
            env = json.loads(lines[-1])
            if not env.get("parsed"):
                skipped.append((path, "rust cannot parse the twin"))
                continue
            rust = Counter((d["code"], d["span"]["line"]) for d in env["diags"])

            compared += 1
            if ref != rust:
                diverged.append((name, ref, rust))

        print(f"full-surface diagnostic parity: {compared} asset(s) compared, "
              f"{len(skipped)} skipped, {len(diverged)} divergent")
        for path, why in skipped:
            print(f"  SKIP {path}: {why}")
        if not diverged:
            return 0
        ref_only: Counter[str] = Counter()
        rust_only: Counter[str] = Counter()
        for name, ref, rust in diverged:
            miss = {c: n - rust[c] for c, n in ref.items() if n > rust[c]}
            extra = {c: n - ref[c] for c, n in rust.items() if n > ref[c]}
            ref_only.update(miss)
            rust_only.update(extra)
            print(f"  [{name}] rust MISSING {miss} rust EXTRA {extra}")
        print(f"totals — reference-only: {dict(ref_only)}, rust-only: {dict(rust_only)}")
        return 1
    finally:
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
